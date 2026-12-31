//! A project taken out of a scheduling database comes in like the file its owner would have exported. No such database is at hand in a test, so
//! one is made of real exchange files: every table with its rows, in the forms a database keeps them (dates with seconds, numbers as numbers),
//! and beside them what other projects of the company would have there.
use rusqlite::{Connection, types::Value};
use sam_commands::{bring, compat_database};
use sam_exchange::XerDocument;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const LIFE: [&str; 6] = ["create_date", "create_user", "update_date", "update_user", "delete_session_id", "delete_date"];

struct Database(PathBuf);
impl Drop for Database { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }

/// The column as a database has it. Some of the made-up files here have a column no release writes in place of the one it stands for.
fn column(field: &str) -> String {
    match field { "limit_multiple_longest_path" => "limit_multiple_longest_path_calc".into(), _ => field.to_lowercase() }
}

fn number(field: &str) -> bool { ["_cnt", "_qty", "_cost", "_pct", "_per_hr"].iter().any(|end| field.ends_with(end)) || field.starts_with("cost_per_qty") }

fn database(name: &str, xer: &XerDocument) -> Database {
    let path = std::env::temp_dir().join(format!("sam-compat-file-{}-{}.db", std::process::id(), name.replace(['.', '/', ' '], "-")));
    let _ = std::fs::remove_file(&path);
    let mut db = Connection::open(&path).unwrap();
    // The columns SAM asks for, and those of the file.
    let mut columns: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in sam_storage::compat_sqlite::minimal_core_schema_sql().lines() {
        let (table, fields) = line.trim_start_matches("CREATE TABLE ").trim_end_matches(");").split_once(" (").unwrap();
        columns.insert(table.to_owned(), fields.split(',').map(str::to_owned).collect());
    }
    for table in &xer.tables {
        let have = columns.entry(table.name.clone()).or_default();
        for field in table.fields.iter().map(|f| column(f)).chain(LIFE.map(str::to_owned)) { if !have.contains(&field) { have.push(field); } }
    }
    let quoted = |fields: &[String]| fields.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(",");
    db.execute_batch("CREATE TABLE NEXTKEY(key_name, key_seq_num); CREATE TABLE SETTINGS(namespace, setting_name, setting_value);").unwrap();
    for (table, fields) in &columns { db.execute_batch(&format!("CREATE TABLE {table} ({});", quoted(fields))).unwrap(); }
    let tx = db.transaction().unwrap();
    for table in &xer.tables {
        let mut put = tx.prepare(&format!("INSERT INTO {} ({}) VALUES ({})", table.name, quoted(&table.fields.iter().map(|f| column(f)).collect::<Vec<_>>()), vec!["?"; table.fields.len()].join(","))).unwrap();
        for row in &table.rows {
            put.execute(rusqlite::params_from_iter(row.iter().zip(&table.fields).map(|(cell, field)| {
                let day = cell.len() == 16 && cell.as_bytes()[4] == b'-' && cell.as_bytes()[13] == b':';
                if cell.is_empty() { Value::Null }
                    else if day { Value::Text(format!("{cell}:00")) }
                    else if field.ends_with("_id") && let Ok(n) = cell.parse::<i64>() { Value::Integer(n) }
                    else if number(field) && let Ok(n) = cell.parse::<f64>() { Value::Real(n) }
                    else if field.ends_with("_memo") { Value::Blob(cell.replace("\u{7f}\u{7f}", "\r\n").into_bytes()) }
                    else { Value::Text(cell.replace("\u{7f}\u{7f}", "\r\n")) }
            }))).unwrap();
        }
    }
    // What the rest of the company has there.
    tx.execute_batch("INSERT INTO RSRC (rsrc_id, rsrc_short_name, rsrc_name, rsrc_type) VALUES (990001, 'ELSEWHERE', 'Somebody of another project', 'RT_Labor');
        INSERT INTO RSRCRATE (rsrc_rate_id, rsrc_id, start_date) VALUES (990002, 990001, '2020-01-01 00:00:00');
        INSERT INTO ACTVTYPE (actv_code_type_id, actv_code_type, actv_code_type_scope) VALUES (990003, 'Of another project', 'AS_Global');
        INSERT INTO ACTVCODE (actv_code_id, actv_code_type_id, short_name, actv_code_name) VALUES (990004, 990003, 'X', 'Not used here');
        INSERT INTO PROJECT (proj_id, proj_short_name, project_flag) VALUES (990005, 'OTHER', 'Y');
        INSERT INTO PROJWBS (proj_id, wbs_id, wbs_short_name, wbs_name, proj_node_flag) VALUES (990005, 990006, 'OTHER', 'Another project', 'Y');
        INSERT INTO TASK (proj_id, task_id, task_code, task_name, wbs_id) VALUES (990005, 990007, 'Z', 'Its activity', 990006);").unwrap();
    tx.commit().unwrap();
    drop(db);
    Database(path)
}

/// The project without the file it came in.
fn plain(found: &bring::Found) -> serde_json::Value {
    let mut doc = serde_json::to_value(found.session.document()).unwrap();
    for own in ["source_xer", "original_source_xer"] { doc.as_object_mut().unwrap().remove(own); }
    // The number SAM makes out of the file itself.
    doc["input"].as_object_mut().unwrap().remove("case_id");
    // A file made by hand may hold calendars nothing uses; out of a database come those in use.
    let used = doc.to_string();
    if let Some(calendars) = doc["input"]["additional_calendars"].as_array_mut() {
        calendars.retain(|c| used.matches(&format!("\"{}\"", c["id"].as_str().unwrap())).count() > 1);
        if calendars.is_empty() { doc["input"].as_object_mut().unwrap().remove("additional_calendars"); }
    }
    sorted(&mut doc);
    doc
}

/// A database has no order of its own.
fn sorted(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Array(rows) => { rows.iter_mut().for_each(sorted); if rows.iter().all(serde_json::Value::is_object) { rows.sort_by_cached_key(ToString::to_string); } }
        serde_json::Value::Object(fields) => fields.values_mut().for_each(sorted),
        _ => {}
    }
}

fn differ(a: &serde_json::Value, b: &serde_json::Value, at: &str, out: &mut Vec<String>) {
    use serde_json::Value::{Array, Object};
    match (a, b) {
        (Object(x), Object(y)) => for key in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) { differ(x.get(key).unwrap_or(&serde_json::Value::Null), y.get(key).unwrap_or(&serde_json::Value::Null), &format!("{at}.{key}"), out); },
        (Array(x), Array(y)) if x.len() == y.len() => for (i, (x, y)) in x.iter().zip(y).enumerate() { differ(x, y, &format!("{at}[{i}]"), out); },
        _ if a != b => out.push(format!("{at}: {} / {}", a.to_string().chars().take(90).collect::<String>(), b.to_string().chars().take(90).collect::<String>())),
        _ => {}
    }
}

#[test]
fn a_project_out_of_a_database_is_the_project_of_its_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut open = vec![root.clone(), root.join("../../../../apps/desktop/tests/fixtures")];
    let mut files = vec![];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() { open.push(path); } else if path.extension().is_some_and(|e| e == "xer") { files.push(path); }
        }
    }
    files.sort();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<(usize, Option<String>)> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..6).map(|_| std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(scope, || {
            let mut mine = vec![];
            while let Some(path) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) { if let Some(result) = one(path) { mine.push(result); } }
            mine
        }).unwrap()).collect();
        hands.into_iter().flat_map(|hand| hand.join().unwrap()).collect()
    });
    let tried = results.len();
    let wrong: Vec<String> = results.into_iter().filter_map(|r| r.1).collect();
    assert!(tried > 20, "{tried}");
    assert!(wrong.is_empty(), "{} of {tried} are not the same:\n{}", wrong.len(), wrong.join("\n"));
}

/// None when the file says nothing about the database: it does not come in as a file, or not as one project.
fn one(path: &Path) -> Option<(usize, Option<String>)> {
    let name = format!("{}-{}", path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy(), path.file_name().unwrap().to_string_lossy());
    let bytes = std::fs::read(path).unwrap();
    let first = bring::read(&name, bytes.clone(), None, false).ok()?;
    let (xer, _) = XerDocument::parse_detected(bytes).ok()?;
    let projects = xer.table("PROJECT").unwrap();
    // Every database says whether a row is a project or a folder; an old file may not.
    if first.len() != 1 || projects.rows.len() != 1 || projects.field("project_flag").is_err() { return None; }
    let id: i64 = projects.rows[0][projects.field("proj_id").unwrap()].parse().unwrap();
    let db = database(&name, &xer);
    let source = compat_database::Sqlite { path: &db.0, settings: Default::default() };
    // The list beside the project: its activities, counted by the database.
    let list = compat_database::list(&source).unwrap();
    let row = list.projects.iter().find(|p| p.source_id == id).unwrap();
    assert_eq!((row.activities, list.projects.iter().find(|p| p.code == "OTHER").unwrap().activities), (Some(xer.table("TASK").map_or(0, |t| t.rows.len()) as u64), Some(1)), "{name}");
    let result = compat_database::take_out(&source, &[id]).and_then(|(file, _)| {
        // A real database shows its release in its tables; this one has none, so the file's own is said.
        let text = String::from_utf8(file).unwrap();
        let rest = text.split_once('\n').unwrap().1;
        let header = [xer.header.iter().take(2).map(String::as_str).collect::<Vec<_>>().join("\t"), text.lines().next().unwrap().split('\t').skip(2).collect::<Vec<_>>().join("\t")].join("\t");
        bring::read("out.xer", format!("{header}\r\n{rest}").into_bytes(), None, false)
    });
    Some((1, match result {
        Err(why) => Some(format!("{name}: {why}")),
        Ok(found) => {
            let mut other = vec![];
            differ(&plain(&first[0]), &plain(&found[0]), "", &mut other);
            let (a, b) = (first[0].line(), found[0].line());
            if a != b { other.insert(0, format!("LINE {a:?} / {b:?}")); }
            (!other.is_empty()).then(|| format!("{name}: {} differences, {}", other.len(), other.iter().take(6).cloned().collect::<Vec<_>>().join(" | ")))
        }
    }))
}

/// Such a database keeps a baseline as a project of its own, which names the one it belongs to.
#[test]
fn a_projects_baselines_come_out_of_the_database_with_it() {
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/tests/fixtures/maple-grove-1-march.xer")).unwrap();
    let (mut xer, _) = XerDocument::parse_detected(bytes).unwrap();
    // A second project with the same rows under other numbers.
    const OWN: [&str; 9] = ["proj_id", "wbs_id", "parent_wbs_id", "task_id", "task_pred_id", "pred_task_id", "pred_proj_id", "taskrsrc_id", "schedoptions_id"];
    let id: i64 = { let t = xer.table("PROJECT").unwrap(); t.rows[0][t.field("proj_id").unwrap()].parse().unwrap() };
    for table in &mut xer.tables {
        if !["PROJECT", "PROJWBS", "TASK", "TASKPRED", "TASKRSRC", "SCHEDOPTIONS"].contains(&table.name.as_str()) { continue; }
        let project = table.name == "PROJECT";
        if project { for field in ["orig_proj_id", "sum_base_proj_id"] { if table.field(field).is_err() { table.fields.push(field.into()); for row in &mut table.rows { row.push(String::new()); } } } }
        let fields: Vec<String> = table.fields.iter().map(ToString::to_string).collect();
        let at = |name: &str| fields.iter().position(|f| f == name).unwrap();
        let mut more = table.rows.clone();
        for row in &mut more {
            for (field, cell) in fields.iter().zip(row.iter_mut()) { if OWN.contains(&field.as_str()) && let Ok(n) = cell.parse::<i64>() { *cell = (n + 500_000).to_string(); } }
            if project { row[at("orig_proj_id")] = id.to_string(); row[at("proj_short_name")] = "First plan".into(); }
        }
        if project { for row in &mut table.rows { row[at("sum_base_proj_id")] = (id + 500_000).to_string(); } }
        table.rows.extend(more);
    }
    let db = database("with-a-baseline", &xer);
    let source = compat_database::Sqlite { path: &db.0, settings: Default::default() };
    let list = compat_database::list(&source).unwrap();
    let ids = compat_database::with_baselines(&list, &[id]);
    assert_eq!(ids, [id, id + 500_000]);
    let (file, _) = compat_database::take_out(&source, &ids).unwrap();
    let found = bring::read("out.xer", file, None, false).unwrap();
    let line = found[0].line();
    assert_eq!((found.len(), line.baselines, line.notes.len()), (1, 1, 0), "{line:?}");
    let state = found[0].session.state();
    let own = &state.baselines[&state.baseline_assignments[&sam_domain::baselines::BaselineSlot::Project]];
    assert_eq!(own.raw_name().as_deref(), Some("First plan"));
}
