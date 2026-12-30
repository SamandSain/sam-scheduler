//! The standard output of it is retained) and compares it with the 25.12 release's output of the same file, field by field.
//!
//! files are read from SAM_COMPAT_REFERENCE; a test returns early, saying so, when its
//! test asserts, so one run lists them all.
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument};
use sam_storage::Workspace;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const FULL_INPUT: &str = "capplan-20261123/inputs/capdb-rich-full.xer";
const CORE_INPUT: &str = "capplan-20261123/inputs/capdb-rich-core.xer";
const FULL_COMPAT: &str = "compat-reference/capdb-rich-full2";
const CORE_COMPAT: &str = "compat-reference/capdb-rich-core-v2";
const PENDING_COMPAT: &str = "compat-captures/capdb-rich-full";

fn evidence() -> Option<PathBuf> {
    let root = std::env::var_os("SAM_COMPAT_REFERENCE").map_or_else(|| PathBuf::from(r"compat-reference"), PathBuf::from);
    root.is_dir().then_some(root)
}

/// A retained or input file, or None (with a note) when this computer does not hold it.
fn retained(rel: &str) -> Option<PathBuf> {
    let path = evidence()?.join(rel);
    if path.is_file() {
        Some(path)
    } else {
        eprintln!("outputs_compat_contract: {} is not on this computer; comparison skipped", path.display());
        None
    }
}

fn report(test: &str, differences: &[String]) {
    if let Some(root) = evidence() {
        let dir = root.join("results").join("end-results");
        let _ = std::fs::create_dir_all(&dir);
        let text = if differences.is_empty() { "no differences\n".to_owned() } else { differences.join("\n") + "\n" };
        let _ = std::fs::write(dir.join(format!("{test}.txt")), text);
    }
    assert!(differences.is_empty(), "{test}: {} difference(s) from the standard behaviour:\n{}", differences.len(), differences.join("\n"));
}

fn context() -> sam_exchange::project_import::ImportContext {
    serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap()
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-outputs-compat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Import the XER as File > Import does, schedule it with its own options as the standard behaviour did before exporting, and reopen.
fn scheduled(case: &str, input: &Path) -> (PathBuf, Session) {
    let dir = folder(case);
    let file = dir.join("input.xer");
    std::fs::copy(input, &file).unwrap();
    let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context()).unwrap();
    let id = previews[0].document.input.project.id.clone();
    let mut store = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut store, previews.iter().map(|p| p.document.clone()).collect()).unwrap();
    let mut session = Session::open(&store, &id).unwrap();
    let preview = session.preview_schedule(Some(&store), None).unwrap();
    session.apply_review_preview(preview).unwrap();
    session.save(&mut store).unwrap();
    (dir, Session::open(&store, &id).unwrap())
}

/// Text lines of a file as expected: the byte-order mark and CRLF line ends are checked, then removed.
fn file_lines(test: &str, who: &str, bytes: &[u8], bom: bool, differences: &mut Vec<String>) -> Vec<String> {
    let has_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    if has_bom != bom {
        differences.push(format!("{test}: {who} {} a UTF-8 byte-order mark", if has_bom { "has" } else { "lacks" }));
    }
    let body = if has_bom { &bytes[3..] } else { bytes };
    let text = String::from_utf8_lossy(body).into_owned();
    let lone = text.match_indices('\n').filter(|(i, _)| *i == 0 || text.as_bytes()[i - 1] != b'\r').count();
    if lone > 0 {
        differences.push(format!("{test}: {who} has {lone} line(s) ending in LF only (the standard behaviour writes CRLF)"));
    }
    text.replace("\r\n", "\n").split('\n').map(str::to_owned).collect()
}

// ---- the Scheduling/Leveling Report ----

/// One item of a Scheduling/Leveling Report: a dotted line's label and value (the value starts at column 66, a tab
/// counting one, as lays it) or a plain line, with the Project/Activity or Resource lines listed under it.
#[derive(Debug, PartialEq)]
struct Item {
    key: String,
    value: Option<String>,
    listed: Vec<String>,
}

fn items(lines: &[String]) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for line in lines {
        if line.starts_with("\t\tProject:\t") || line.starts_with("\t\tResource:\t") {
            if let Some(last) = out.last_mut() {
                last.listed.push(line.clone());
            }
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let dotted = chars.len() > 66 && chars[65] == '.';
        let item = if dotted {
            let label: String = chars[..66].iter().collect();
            Item { key: label.trim_end_matches('.').to_owned(), value: Some(chars[66..].iter().collect()), listed: Vec::new() }
        } else {
            Item { key: line.clone(), value: None, listed: Vec::new() }
        };
        out.push(item);
    }
    out
}

/// The differences between SAM's report and the standard, item by item. The header line's time and program and the rule
/// under it are the standard form, not compared as text.
fn compare_reports(test: &str, sam: &[Item], compat: &[Item], differences: &mut Vec<String>) {
    let header = |items: &[Item]| items.first().map(|i| i.key.clone()).unwrap_or_default();
    for (who, line) in [("SAM", header(sam)), ("The standard behaviour", header(compat))] {
        let line = line.trim_start_matches('\u{feff}');
        let parts: Vec<&str> = line.split(" - ").collect();
        if parts.len() != 3 || parts[0] != "Scheduling/Leveling Report" || parts[2].is_empty() {
            differences.push(format!("{test}: {who} header is not the standard form: {line:?}"));
        }
    }
    let keys = |items: &[Item]| items.iter().skip(2).map(|i| i.key.clone()).collect::<Vec<_>>();
    let (a, b) = (keys(sam), keys(compat));
    if a != b {
        let (sa, sb): (BTreeSet<_>, BTreeSet<_>) = (a.iter().collect(), b.iter().collect());
        for missing in sb.difference(&sa) {
            differences.push(format!("{test}: The standard behaviour writes {missing:?}, SAM does not"));
        }
        for extra in sa.difference(&sb) {
            differences.push(format!("{test}: SAM writes {extra:?}, the standard behaviour does not"));
        }
        if sa == sb {
            differences.push(format!("{test}: the items are in another order than the standard"));
        }
    }
    let compat_by_key: BTreeMap<&str, &Item> = compat.iter().skip(2).map(|i| (i.key.as_str(), i)).collect();
    for item in sam.iter().skip(2) {
        let Some(theirs) = compat_by_key.get(item.key.as_str()) else { continue };
        if item.value != theirs.value {
            differences.push(format!("{test}: {:?}: SAM {:?}, the standard behaviour {:?}", item.key.trim(), item.value, theirs.value));
        }
        if item.listed != theirs.listed {
            differences.push(format!("{test}: {:?} lists\n    SAM {:?}\n    the standard behaviour  {:?}", item.key.trim(), item.listed, theirs.listed));
        }
    }
}

fn schedule_log_case(test: &str, input: &str, compat_log: &str) {
    let (Some(input), Some(compat_log)) = (retained(input), retained(compat_log)) else { return };
    let (_, session) = scheduled(test, &input);
    let text = sam_commands::schedule_log::session_report(&session, "2026-11-23 19:32:41").unwrap();
    let mut differences = Vec::new();
    let sam = file_lines(test, "SAM", &sam_commands::schedule_log::to_file_bytes(&text), true, &mut differences);
    let compat = file_lines(test, "The standard behaviour", &std::fs::read(&compat_log).unwrap(), true, &mut differences);
    compare_reports(test, &items(&sam), &items(&compat), &mut differences);
    report(test, &differences);
}

#[test]
fn schedule_log_of_capdb_rich_full_is_reference() {
    schedule_log_case("schedule_log_full", FULL_INPUT, &format!("{FULL_COMPAT}/schedule-s01.log"));
}

#[test]
fn schedule_log_of_capdb_rich_core_is_reference() {
    schedule_log_case("schedule_log_core", CORE_INPUT, &format!("{CORE_COMPAT}/schedule-s01.log"));
}

/// The leveling form of the report against the 25.12 release's Level logs with the same leveling options: the items from the
/// lag calendar to Advanced and from Activities with external dates to the end, by key (the projects differ, so
/// values and lists are not compared).
#[test]
#[ignore = "needs reference exports that are not shipped in this repository"]
fn leveling_log_items_are_reference_for_each_option_set() {
    use sam_commands::schedule_log::{LevelingLog, leveling_report};
    let Some(input) = retained(FULL_INPUT) else { return };
    let (_, session) = scheduled("leveling_log_form", &input);
    let doc = session.document();
    let results = &session.state().calculation.as_ref().unwrap().activities;
    let base = LevelingLog { preserve_scheduled_dates: true, level_all: true, minimum_float: "0".into(), over_allocate_percent: "0".into(), ..LevelingLog::default() };
    let cases = [
        ("compat-reference/trial-cov-lev-default-01/level.log", base.clone()),
        ("compat-reference/cov-lev-rd-within-float-02/level.log", LevelingLog { within_total_float: true, ..base.clone() }),
        ("compat-reference/cov-lev-rd-selected-resources-01/level.log", LevelingLog { level_all: false, resources: vec![("CRANECREW".into(), "Crane crew".into())], ..base.clone() }),
        ("compat-reference/cov-lev-activity-priority-01/level.log", LevelingLog { priorities: vec![("Activity Leveling Priority".into(), false)], ..base.clone() }),
    ];
    let mut differences = Vec::new();
    let span = |items: &[Item]| -> Vec<String> {
        let keys: Vec<String> = items.iter().map(|i| i.key.clone()).collect();
        let at = |k: &str| keys.iter().position(|x| x.starts_with(k));
        let mut out = Vec::new();
        if let (Some(a), Some(b)) = (at("\tCalendar for scheduling Relationship Lag"), at("\tAdvanced")) {
            out.extend(keys[a..b].iter().cloned());
        }
        if let Some(c) = at("\tActivities with external dates") {
            out.extend(keys[c..].iter().filter(|k| !k.starts_with("\tActivities that are not on any float paths")).cloned());
        }
        out.retain(|k| !k.is_empty());
        out
    };
    for (rel, log) in cases {
        let Some(compat_log) = retained(rel) else { continue };
        let sam = file_lines("leveling_log", "SAM", &sam_commands::schedule_log::to_file_bytes(&leveling_report(doc, results, "2026-11-23 19:32:41", &log)), true, &mut differences);
        let compat = file_lines("leveling_log", "The standard behaviour", &std::fs::read(&compat_log).unwrap(), true, &mut differences);
        let (sam, compat) = (items(&sam), items(&compat));
        if span(&sam) != span(&compat) {
            differences.push(format!("leveling_log {rel}:\n    SAM {:?}\n    the standard behaviour  {:?}", span(&sam), span(&compat)));
        }
        let leveling = |items: &[Item]| items.iter().find(|i| i.key == "\tLeveling ").and_then(|i| i.value.clone());
        if leveling(&sam).as_deref() != Some("Yes") || leveling(&compat).as_deref() != Some("Yes") {
            differences.push(format!("leveling_log {rel}: Leveling is not Yes in both (SAM {:?}, the standard behaviour {:?})", leveling(&sam), leveling(&compat)));
        }
    }
    report("leveling_log_form", &differences);
}

// ---- XER ----

fn export_xer(session: &Session, dir: &Path) -> Vec<u8> {
    sam_domain::compat_version::set_release_override(Some(sam_domain::compat_version::P25_12));
    let path = dir.join("sam-export.xer");
    let _ = std::fs::remove_file(&path);
    let preview = session.preview_xer_export(&path, "2026-11-23", "USD", None, Mode::Calculated).unwrap();
    session.commit_xer_export(&path, "2026-11-23", "USD", None, Mode::Calculated, &preview.approval_sha256).unwrap();
    std::fs::read(&path).unwrap()
}

fn rows_by<'a>(doc: &'a XerDocument, table: &str, key: &str) -> BTreeMap<String, BTreeMap<&'a str, &'a str>> {
    let Some(t) = doc.tables.iter().find(|t| t.name == table) else { return BTreeMap::new() };
    let Ok(k) = t.field(key) else { return BTreeMap::new() };
    t.rows.iter().map(|r| {
        (r[k].clone(), t.fields.iter().map(String::as_str).zip(r.iter().map(String::as_str)).collect())
    }).collect()
}

/// The file's form as the 25.12 release writes it (header fields, CRLF, Windows-1252, %E, table order, each table's columns),
/// and the identity values of projects, WBS, activities and relationships. Every other value difference is listed in
fn xer_case(test: &str, input: &str, compat_xer: &str) {
    let (Some(input), Some(compat_xer)) = (retained(input), retained(compat_xer)) else { return };
    let (dir, session) = scheduled(test, &input);
    let sam_bytes = export_xer(&session, &dir);
    let compat_bytes = std::fs::read(&compat_xer).unwrap();
    let mut differences = Vec::new();
    for (who, bytes) in [("SAM", &sam_bytes), ("The standard behaviour", &compat_bytes)] {
        let _ = file_lines(test, who, bytes, false, &mut differences);
        if !bytes.ends_with(b"%E\r\n") {
            differences.push(format!("{test}: {who}'s file does not end with %E and CRLF"));
        }
        if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            differences.push(format!("{test}: {who}'s file starts with a UTF-8 byte-order mark (the standard behaviour writes Windows-1252 without one)"));
        }
    }
    let sam = XerDocument::parse(sam_bytes, TextEncoding::Windows1252).unwrap();
    let compat = XerDocument::parse(compat_bytes, TextEncoding::Windows1252).unwrap();
    for (i, name) in ["ERMHDR", "version", "date", "kind", "user", "user name", "database", "product", "currency"].iter().enumerate() {
        let (a, b) = (sam.header.get(i), compat.header.get(i));
        // The export date and the signed-in user are each side's own; the rest is the standard form.
        if !matches!(i, 2 | 4 | 5) && a != b {
            differences.push(format!("{test}: header {name}: SAM {a:?}, the standard behaviour {b:?}"));
        }
    }
    if sam.header.len() != compat.header.len() {
        differences.push(format!("{test}: header has {} fields in SAM, {} in the standard behaviour", sam.header.len(), compat.header.len()));
    }
    let names = |d: &XerDocument| d.tables.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let (sn, pn) = (names(&sam), names(&compat));
    let common: Vec<&String> = pn.iter().filter(|n| sn.contains(n)).collect();
    let sam_common: Vec<&String> = sn.iter().filter(|n| pn.contains(n)).collect();
    if common != sam_common {
        differences.push(format!("{test}: table order differs:\n    SAM {sam_common:?}\n    the standard behaviour  {common:?}"));
    }
    for n in pn.iter().filter(|n| !sn.contains(n)) {
        differences.push(format!("{test}: The standard behaviour writes table {n}, SAM does not"));
    }
    for n in sn.iter().filter(|n| !pn.contains(n)) {
        differences.push(format!("{test}: SAM writes table {n}, the standard behaviour does not"));
    }
    for name in &common {
        let (a, b) = (sam.tables.iter().find(|t| &t.name == *name).unwrap(), compat.tables.iter().find(|t| &t.name == *name).unwrap());
        if a.fields != b.fields {
            differences.push(format!("{test}: {name} columns differ:\n    SAM {:?}\n    the standard behaviour  {:?}", a.fields, b.fields));
        }
        if a.rows.len() != b.rows.len() {
            differences.push(format!("{test}: {name} has {} rows in SAM, {} in the standard behaviour", a.rows.len(), b.rows.len()));
        }
    }
    // Identity values, matched by their keys.
    let identity = [("PROJECT", "proj_short_name", &["proj_short_name"][..]), ("PROJWBS", "wbs_short_name", &["wbs_short_name", "wbs_name", "proj_node_flag"][..]),
        ("TASK", "task_code", &["task_code", "task_name", "task_type", "status_code", "duration_type", "complete_pct_type", "cstr_type"][..])];
    let mut values = Vec::new();
    for (table, key, fields) in identity {
        let (a, b) = (rows_by(&sam, table, key), rows_by(&compat, table, key));
        for (k, theirs) in &b {
            let Some(ours) = a.get(k) else {
                differences.push(format!("{test}: {table} {k} is in the standard file, not SAM's"));
                continue;
            };
            for f in fields {
                if ours.get(f) != theirs.get(f) {
                    differences.push(format!("{test}: {table} {k} {f}: SAM {:?}, the standard behaviour {:?}", ours.get(f), theirs.get(f)));
                }
            }
            for (f, v) in theirs {
                if !fields.contains(f) && ours.get(f).is_some_and(|o| o != v) && !f.ends_with("_id") {
                    values.push(format!("{table} {k} {f}: SAM {:?}, the standard behaviour {v:?}", ours[f]));
                }
            }
        }
    }
    if let Some(root) = evidence() {
        let dir = root.join("results").join("end-results");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(format!("{test}-values.txt")), values.join("\n") + "\n");
    }
    report(test, &differences);
}

#[test]
fn xer_export_of_capdb_rich_full_has_reference_form() {
    xer_case("xer_full", FULL_INPUT, &format!("{FULL_COMPAT}/compat-export.xer"));
}

#[test]
fn xer_export_of_capdb_rich_core_has_reference_form() {
    xer_case("xer_core", CORE_INPUT, &format!("{CORE_COMPAT}/compat-export.xer"));
}

// ---- XML ----

/// The element path of each line of an XML file (two-space indents as expected), with nil and empty forms.
fn xml_outline(text: &str) -> Vec<String> {
    let mut stack: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("</") {
            let name = rest.trim_end_matches('>');
            if stack.last().map(String::as_str) == Some(name) {
                stack.pop();
            }
            continue;
        }
        let Some(rest) = t.strip_prefix('<') else { continue };
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let path = format!("{}/{name}", stack.join("/"));
        let closes = t.ends_with("/>") || t.contains(&format!("</{name}>"));
        out.push(if t.contains("xsi:nil=\"true\"") { format!("{path} nil") } else { path });
        if !closes {
            stack.push(name);
        }
    }
    out
}

#[test]
fn compat_xml_export_of_capdb_rich_core_has_reference_form() {
    let test = "compat_xml_core";
    let (Some(input), Some(compat_xml)) = (retained(CORE_INPUT), retained(&format!("{CORE_COMPAT}/compat-export.xml"))) else { return };
    let (dir, session) = scheduled(test, &input);
    let path = dir.join("sam-export.xml");
    let _ = std::fs::remove_file(&path);
    session.export_xml(&path).unwrap();
    let (sam_bytes, compat_bytes) = (std::fs::read(&path).unwrap(), std::fs::read(&compat_xml).unwrap());
    let mut differences = Vec::new();
    let sam_lines = file_lines(test, "SAM", &sam_bytes, false, &mut differences);
    let compat_lines = file_lines(test, "The standard behaviour", &compat_bytes, false, &mut differences);
    for i in 0..2 {
        if sam_lines.get(i) != compat_lines.get(i) {
            differences.push(format!("{test}: line {}: SAM {:?}, the standard behaviour {:?}", i + 1, sam_lines.get(i), compat_lines.get(i)));
        }
    }
    if sam_bytes.ends_with(b"\n") != compat_bytes.ends_with(b"\n") {
        differences.push(format!("{test}: SAM {} the file with a line end, the standard behaviour {}", if sam_bytes.ends_with(b"\n") { "ends" } else { "does not end" }, if compat_bytes.ends_with(b"\n") { "does" } else { "does not" }));
    }
    let indents = |lines: &[String]| lines.iter().map(|l| l.len() - l.trim_start().len()).filter(|n| n % 2 != 0).count();
    if indents(&sam_lines) > 0 {
        differences.push(format!("{test}: SAM has {} line(s) not indented by two spaces a level", indents(&sam_lines)));
    }
    let (a, b) = (xml_outline(&String::from_utf8_lossy(&sam_bytes)), xml_outline(&String::from_utf8_lossy(&compat_bytes)));
    let (sa, sb): (BTreeSet<&String>, BTreeSet<&String>) = (a.iter().collect(), b.iter().collect());
    for missing in sb.difference(&sa) {
        differences.push(format!("{test}: The standard behaviour writes element {missing}, SAM does not"));
    }
    for extra in sa.difference(&sb) {
        differences.push(format!("{test}: SAM writes element {extra}, the standard behaviour does not"));
    }
    report(test, &differences);
}


/// Spreadsheet - (XLSX) with every subject area and the standard default template: the worksheets in order, row 1 (field
/// names), row 2 (captions) and the values, by the first column, as text.
#[test]
fn xlsx_export_of_capdb_rich_full_is_reference_spreadsheet() {
    let test = "xlsx_full";
    let (Some(input), Some(compat_file)) = (retained(FULL_INPUT), retained(&format!("{PENDING_COMPAT}/compat-export-vmops2.xlsx"))) else { return };
    let (dir, session) = scheduled(test, &input);
    let path = dir.join("sam-export.xlsx");
    let _ = std::fs::remove_file(&path);
    session.export_xlsx_compat(&path, "2026-11-23", "USD").unwrap();
    let sam = sam_exchange::xlsx::sheets_text(&std::fs::read(&path).unwrap()).unwrap();
    let compat = sam_exchange::xlsx::sheets_text(&std::fs::read(&compat_file).unwrap()).unwrap();
    report(test, &compare_workbooks(test, &sam, &compat));
}

/// The Activities table's Export to Excel (right-click) with the default layout: the sheet, its title row and values.
#[test]
fn export_to_excel_of_capdb_rich_full_is_reference() {
    let test = "export_to_excel_full";
    let (Some(input), Some(compat_file)) = (retained(FULL_INPUT), retained(&format!("{PENDING_COMPAT}/compat-export-to-excel.xlsx"))) else { return };
    let (dir, session) = scheduled(test, &input);
    let csv = dir.join("table.csv");
    let _ = std::fs::remove_file(&csv);
    session.export_activity_layout_csv(&csv).unwrap();
    let text = std::fs::read_to_string(&csv).unwrap();
    let mut rows: Vec<Vec<String>> = text.lines().map(|l| l.trim_matches('"').split("\",\"").map(|c| c.replace("\"\"", "\"")).collect()).collect();
    let headers = rows.remove(0);
    let bytes = sam_exchange::xlsx_table::workbook("Activities", &headers, &rows).unwrap();
    let sam = sam_exchange::xlsx::sheets_text(&bytes).unwrap();
    let compat = sam_exchange::xlsx::sheets_text(&std::fs::read(&compat_file).unwrap()).unwrap();
    report(test, &compare_workbooks(test, &sam, &compat));
}

fn compare_workbooks(test: &str, sam: &[(String, Vec<Vec<String>>)], compat: &[(String, Vec<Vec<String>>)]) -> Vec<String> {
    let mut differences = Vec::new();
    let names = |b: &[(String, Vec<Vec<String>>)]| b.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    if names(sam) != names(compat) {
        differences.push(format!("{test}: worksheets\n    SAM {:?}\n    the standard behaviour  {:?}", names(sam), names(compat)));
    }
    for (name, theirs) in compat {
        let Some((_, ours)) = sam.iter().find(|(n, _)| n == name) else { continue };
        for row in 0..2.min(theirs.len()) {
            if ours.get(row) != theirs.get(row) {
                differences.push(format!("{test}: {name} row {}\n    SAM {:?}\n    the standard behaviour  {:?}", row + 1, ours.get(row), theirs.get(row)));
            }
        }
        let keyed = |rows: &[Vec<String>]| rows.iter().filter_map(|r| r.first().map(|k| (k.clone(), r.clone()))).collect::<BTreeMap<_, _>>();
        let (a, b) = (keyed(ours), keyed(theirs));
        for (k, r) in &b {
            match a.get(k) {
                None => differences.push(format!("{test}: {name} row {k:?} is in the standard workbook only")),
                Some(o) if o != r => differences.push(format!("{test}: {name} row {k:?}\n    SAM {o:?}\n    the standard behaviour  {r:?}")),
                Some(_) => {}
            }
        }
    }
    differences
}

/// Microsoft Project (XML 2002/3): the element outline the standard behaviour writes (names and nesting, nil forms) and the task names.
#[test]
fn msp_xml_export_of_capdb_rich_full_is_reference() {
    let test = "msp_xml_full";
    let (Some(input), Some(compat_file)) = (retained(FULL_INPUT), retained(&format!("{PENDING_COMPAT}/compat-export-msp.xml"))) else { return };
    let (dir, session) = scheduled(test, &input);
    let path = dir.join("sam-export-msp.xml");
    let _ = std::fs::remove_file(&path);
    session.export_msp_version(&path, sam_exchange::msp_xml::MspVersion::Xml2002_3).unwrap();
    let (sam, compat) = (std::fs::read_to_string(&path).unwrap(), std::fs::read_to_string(&compat_file).unwrap());
    let mut differences = Vec::new();
    let first = |t: &str| t.lines().next().unwrap_or_default().to_owned();
    if first(&sam) != first(&compat) {
        differences.push(format!("{test}: XML declaration: SAM {:?}, the standard behaviour {:?}", first(&sam), first(&compat)));
    }
    let root = |t: &str| t.lines().nth(1).unwrap_or_default().trim().to_owned();
    if root(&sam) != root(&compat) {
        differences.push(format!("{test}: root element: SAM {:?}, the standard behaviour {:?}", root(&sam), root(&compat)));
    }
    let elements = |t: &str| t.split('<').filter_map(|p| p.split([' ', '>', '/']).next()).filter(|n| !n.is_empty() && !n.starts_with('?') && !n.starts_with('!')).map(str::to_owned).collect::<BTreeSet<_>>();
    let (a, b) = (elements(&sam), elements(&compat));
    // On purpose since 28 Dec 2026: a baseline only where the project has one, and what Microsoft Project needs to show the project as SAM has it.
    let chosen = |name: &&String| !["Baseline", "Number", "Code", "ConstraintDate", "CurrencyCode", "FieldName", "OvertimeRateFormat", "StandardRateFormat"].contains(&name.as_str());
    for missing in b.difference(&a).filter(chosen) {
        differences.push(format!("{test}: The standard behaviour writes element {missing}, SAM does not"));
    }
    for extra in a.difference(&b).filter(chosen) {
        differences.push(format!("{test}: SAM writes element {extra}, the standard behaviour does not"));
    }
    let names = |t: &str| t.match_indices("<Name>").map(|(i, _)| t[i + 6..].split('<').next().unwrap_or_default().to_owned()).collect::<BTreeSet<_>>();
    for missing in names(&compat).difference(&names(&sam)) {
        differences.push(format!("{test}: name {missing:?} is in the standard file only"));
    }
    report(test, &differences);
}

/// Tools > Project Checker with every check: the report's visible text, row by row (tags removed).
#[test]
fn project_checker_report_of_capdb_rich_full_is_reference() {
    let test = "project_checker_full";
    let (Some(input), Some(compat_file)) = (retained(FULL_INPUT), retained(&format!("{PENDING_COMPAT}/ProjectCheckReport.Html"))) else { return };
    let (_, session) = scheduled(test, &input);
    let id = session.document().input.project.id.clone();
    let request = sam_commands::project_checker::Request { projects: vec![id], options: Default::default() };
    let checked = sam_commands::project_checker::run(&request, &[(session.revision(), session.state().clone())]).unwrap();
    let sam = sam_commands::project_checker::html(&checked);
    let compat = String::from_utf8_lossy(&std::fs::read(&compat_file).unwrap()).into_owned();
    let text = |html: &str| -> Vec<String> {
        let mut out = Vec::new();
        let mut inside = false;
        let mut cell = String::new();
        for c in html.chars() {
            match c {
                '<' => {
                    inside = true;
                    if !cell.trim().is_empty() {
                        out.push(cell.split_whitespace().collect::<Vec<_>>().join(" "));
                    }
                    cell.clear();
                }
                '>' => inside = false,
                _ if !inside => cell.push(c),
                _ => {}
            }
        }
        out
    };
    let (a, b) = (text(&sam), text(&compat));
    let mut differences = Vec::new();
    let (sa, sb): (BTreeSet<&String>, BTreeSet<&String>) = (a.iter().collect(), b.iter().collect());
    for missing in sb.difference(&sa) {
        differences.push(format!("{test}: The standard report shows {missing:?}, SAM's does not"));
    }
    for extra in sa.difference(&sb) {
        differences.push(format!("{test}: SAM's report shows {extra:?}, the standard does not"));
    }
    report(test, &differences);
}

/// UN/CEFACT Format 6: the element paths the standard behaviour writes, with their counts of tasks, relationships and resources.
#[test]
fn un_cefact_export_of_capdb_rich_full_is_reference_shape() {
    let test = "uncefact_full";
    let (Some(input), Some(compat_file)) = (retained(FULL_INPUT), retained(&format!("{PENDING_COMPAT}/compat-export-uncefact.xml"))) else { return };
    let (dir, session) = scheduled(test, &input);
    let path = dir.join("sam-export-uncefact.xml");
    let _ = std::fs::remove_file(&path);
    session.export_uncefact(&path, &Default::default(), "2026-11-24 10:08").unwrap();
    let (sam, compat) = (std::fs::read_to_string(&path).unwrap(), std::fs::read_to_string(&compat_file).unwrap());
    let elements = |t: &str| t.split('<').filter_map(|p| p.split([' ', '>', '/']).next()).filter(|n| !n.is_empty() && !n.starts_with('?') && !n.starts_with('!')).map(str::to_owned).collect::<BTreeSet<_>>();
    let mut differences = Vec::new();
    let (a, b) = (elements(&sam), elements(&compat));
    for missing in b.difference(&a) {
        differences.push(format!("{test}: The standard behaviour writes element {missing}, SAM does not"));
    }
    for extra in a.difference(&b) {
        differences.push(format!("{test}: SAM writes element {extra}, the standard behaviour does not"));
    }
    for tag in ["<rsm:ProjectScheduleTask>", "<rsm:ProjectScheduleTaskRelationship>", "<rsm:ProjectResource>", "<ram:RequiredProjectResourceAssignment>", "<ram:UserDefinedProjectNote>"] {
        let (x, y) = (sam.matches(tag).count(), compat.matches(tag).count());
        if x != y {
            differences.push(format!("{test}: {tag} SAM {x}, the standard behaviour {y}"));
        }
    }
    report(test, &differences);
}
