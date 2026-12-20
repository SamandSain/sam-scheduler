// Project XML and MPX, XLSX, CPP, IPMDAR, SDEF, UN/CEFACT, send project, the reviewed resource copy). Written
// during the build; run once at the end. Each
// The synthetic files below are the ones the contract tests of each row build (xer_role_admission_contract.rs,
// xml_import_contract.rs, msp_xml_contract.rs, sdef_contract.rs, external_links_contract.rs), here imported and
// exported through the reviewed File > Import / Export routes of a workspace instead of the library calls.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::{Command, Session, resource_copy, xer_export::Mode, xer_import_actions::ImportAction};
use sam_domain::resource_details::Record;
use sam_exchange::{Table, TextEncoding, XerDocument};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------------------------------------------
// Files and helpers
// ---------------------------------------------------------------------------------------------------------------

fn fixture_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join(relative)
}

/// Write `bytes` into the bench's folder as a new file (the file a user picks in File > Import).
fn put(bench: &Bench, stem: &str, extension: &str, bytes: &[u8]) -> PathBuf {
    let path = bench.fresh_path(stem, extension);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// File > Import of these bytes as an XER into the bench, the bench's project then being the imported one.
fn import_bytes(bench: &mut Bench, bytes: &[u8]) -> Vec<String> {
    let path = put(bench, "import", "xer", bytes);
    let ids = bench.import_xer(&path);
    bench.id = ids.first().cloned().unwrap_or_else(|| panic!("the file imported no project"));
    ids
}

/// A bench with one project imported from `bytes` through File > Import.
fn imported(bytes: &[u8]) -> Bench {
    let mut bench = Bench::empty();
    import_bytes(&mut bench, bytes);
    bench
}

/// File > Import with an Import Action per project (Create New Project, Replace Project, Exclude from import).
fn import_with(bench: &Bench, file: &Path, choices: &BTreeMap<String, ImportAction>) -> Result<Vec<String>, String> {
    use sam_commands::xer_import_actions::{commit_reviewed_at_with_policy, review_with_policy};
    let store = bench.read();
    let globals = sam_commands::workspace_global_data(&store)?;
    let previews = sam_commands::preview_workspace_xer_into(file, TextEncoding::Windows1252, context(), &globals)?;
    let policy = store.admin_preferences()?.settings.xer_responsible_manager;
    let review = review_with_policy(&store, &previews, choices, policy)?;
    drop(store);
    let outcome = commit_reviewed_at_with_policy(&bench.db, previews, choices, policy, &review.preview_sha256)?;
    Ok(outcome.imported.into_iter().map(|p| p.project_id).collect())
}

/// The rows of a table of an XER as field -> text.
fn rows_of(x: &XerDocument, table: &str) -> Vec<BTreeMap<String, String>> {
    x.table(table).map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()).unwrap_or_default()
}

/// Sorted chosen columns of every row of a table.
fn columns(x: &XerDocument, table: &str, fields: &[&str]) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = rows_of(x, table).into_iter()
.map(|r| fields.iter().map(|f| r.get(*f).cloned().unwrap_or_default()).collect()).collect();
    rows.sort();
    rows
}

fn parse(bytes: &[u8]) -> XerDocument {
    XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap_or_else(|e| panic!("the XER does not parse: {e}"))
}

/// Lines of `b` that differ from the same line of `a` (files of the same line count).
fn changed_lines(a: &[u8], b: &[u8]) -> Vec<(String, String)> {
    let (a, b) = (String::from_utf8_lossy(a).into_owned(), String::from_utf8_lossy(b).into_owned());
    let (left, right): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    assert_eq!(left.len(), right.len(), "the edited export has another line count");
    left.iter().zip(&right).filter(|(x, y)| x != y).map(|(x, y)| (x.to_string(), y.to_string())).collect()
}

/// The values the Activities table shows after Schedule, per activity.
fn shown(session: &Session) -> BTreeMap<String, (String, String, String)> {
    session.state().displayed_calculation().expect("Schedule's results are shown").activities.iter()
.map(|r| (r.key.activity.clone(), (
            r.values.get("early_start_date").cloned().unwrap_or_default(),
            r.values.get("early_end_date").cloned().unwrap_or_default(),
            r.values.get("total_float_hr_cnt").cloned().unwrap_or_default(),
))).collect()
}

/// An edit of one activity's name through the network route (Activity Details > General > Activity Name).
fn rename(session: &Session, id: &str, name: &str) -> Command {
    let a = activity(session, id);
    Command::UpsertActivityPrecise {
        previous_id: Some(id.into()), id: id.into(), name: name.into(), wbs: a.wbs.clone(), duration_hours: a.duration_hours, activity_type: None,
    }
}

/// File > Import's approval safety for one XER file: the review twice gives one approval and writes nothing; a
/// different approval refuses with nothing written; the same approved import sent twice is refused the second time
/// (the project exists); the import writes nothing else.
fn import_safety(bench: &Bench, file: &Path) {
    use sam_commands::xer_import_actions::{commit_reviewed_at_with_policy, review_with_policy};
    let choices = BTreeMap::new();
    let previews = |db: &Path| -> Result<(Vec<sam_exchange::project_import::Preview>, sam_domain::obs::ImportPolicy), String> {
        let store = Workspace::open_read_only(db)?;
        let globals = sam_commands::workspace_global_data(&store)?;
        let previews = sam_commands::preview_workspace_xer_into(file, TextEncoding::Windows1252, context(), &globals)?;
        Ok((previews, store.admin_preferences()?.settings.xer_responsible_manager))
    };
    bench.approval_safety("File > Import (XER)",
        |db| {
            let (p, policy) = previews(db)?;
            review_with_policy(&Workspace::open_read_only(db)?, &p, &choices, policy).map(|r| r.preview_sha256)
        },
        |db, sha| {
            let (p, policy) = previews(db)?;
            commit_reviewed_at_with_policy(db, p, &choices, policy, sha).map(|_| ())
        },
        None, false);
}

// ---------------------------------------------------------------------------------------------------------------
// The synthetic resource and role file of xer_role_admission_contract.rs: a native export (A1000 16 h, A1010 24 h,
// TASK ids 10001 and 10002, PROJECT 1000, Fixed Duration), Labor CREW (primary role FOREMAN) and Nonlabor CRANE,
// roles FOREMAN (two dated rates) and WELDER, CREW holding both roles and CRANE WELDER, one assignment by role.
// ---------------------------------------------------------------------------------------------------------------

const ROLE_ROOT: &str = "Role admission";

fn table(name: &str, fields: &[&str], rows: &[&[&str]]) -> Table {
    Table {
        name: name.into(),
        fields: fields.iter().map(|f| (*f).into()).collect(),
        rows: rows.iter().map(|r| r.iter().map(|c| (*c).into()).collect()).collect(),
    }
}

fn native_xer() -> XerDocument {
    let d = sam_commands::new_document("RES-1", ROLE_ROOT, "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
    let col = t.field("duration_type").unwrap();
    for row in &mut t.rows {
        row[col] = "DT_FixedDrtn".into();
    }
    x
}

const RSRC: &[&str] = &["rsrc_id", "parent_rsrc_id", "clndr_id", "role_id", "shift_id", "rsrc_name", "rsrc_short_name", "def_qty_per_hr", "cost_qty_type", "ot_factor", "active_flag", "ot_flag", "curr_id", "unit_id", "rsrc_type"];
const RATE: &[&str] = &["rsrc_rate_id", "rsrc_id", "max_qty_per_hr", "cost_per_qty", "start_date", "shift_period_id", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"];
const TASKRSRC: &[&str] = &["taskrsrc_id", "task_id", "proj_id", "cost_qty_link_flag", "role_id", "acct_id", "rsrc_id", "skill_level", "remain_qty", "target_qty", "remain_qty_per_hr", "target_qty_per_hr", "act_ot_qty", "act_reg_qty", "cost_per_qty", "target_cost", "act_reg_cost", "act_ot_cost", "remain_cost", "rollup_dates_flag", "rate_type", "rsrc_type", "cost_per_qty_source_type"];
const ROLES: &[&str] = &["role_id", "parent_role_id", "seq_num", "role_name", "role_short_name", "pobs_id", "def_cost_qty_link_flag", "cost_qty_type", "role_descr"];
const ROLERATE: &[&str] = &["role_rate_id", "role_id", "max_qty_per_hr", "cost_per_qty", "start_date", "shift_period_id", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"];

fn role_xer(edit: impl FnOnce(&mut XerDocument)) -> Vec<u8> {
    let mut x = native_xer();
    // The base currency, as the standard new-database dictionary has it: a source in another currency (CAD at 1.10573) cannot
    // be divided exactly, and the role copy refuses it (xerformat3's 17 currencies).
    x.tables.insert(0, table("CURRTYPE", &["curr_id", "curr_short_name", "curr_type"], &[&["1", "USD", "US Dollar"]]));
    x.tables.push(table("ROLES", ROLES, &[
        &["5", "", "1", "Foreman", "FORE", "", "Y", "QT_Hour", "Leads a crew"],
        &["6", "", "2", "Welder", "WELD", "", "Y", "QT_Hour", ""],
    ]));
    x.tables.push(table("ROLERATE", ROLERATE, &[
        &["51", "5", "1", "40.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["52", "5", "2", "45.5000", "2026-12-01 06:30", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["61", "6", "", "38.2500", "2025-03-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
    ]));
    x.tables.push(table("RSRC", RSRC, &[
        &["1", "", "", "5", "", "Crew", "CREW", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Labor"],
        &["2", "", "", "", "", "Crane", "CRANE", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Equip"],
    ]));
    x.tables.push(table("RSRCROLE", &["rsrc_id", "role_id", "skill_level"], &[&["1", "5", "2"], &["1", "6", "4"], &["2", "6", "3"]]));
    x.tables.push(table("RSRCRATE", RATE, &[
        &["11", "1", "1", "10.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["21", "2", "1", "25.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
    ]));
    x.tables.push(table("TASKRSRC", TASKRSRC, &[
        &["101", "10001", "1000", "Y", "5", "", "1", "3", "16", "16", "1", "1", "0", "0", "10.0000", "160.0000", "0.0000", "0.0000", "160.0000", "Y", "COST_PER_QTY", "RT_Labor", "ST_Rsrc"],
        &["102", "10002", "1000", "Y", "", "", "2", "", "24", "24", "1", "1", "0", "0", "25.0000", "600.0000", "0.0000", "0.0000", "600.0000", "Y", "COST_PER_QTY", "RT_Equip", "ST_Rsrc"],
    ]));
    edit(&mut x);
    serialize(x)
}

fn serialize(x: XerDocument) -> Vec<u8> {
    let mut text = x.header.join("\t");
    text.push_str("\r\n");
    for t in x.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows {
            text += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    text.push_str("%E\r\n");
    text.into_bytes()
}

fn find<'a>(x: &'a mut XerDocument, name: &str) -> &'a mut Table {
    x.tables.iter_mut().find(|t| t.name == name).unwrap_or_else(|| panic!("no table {name}"))
}

/// Set one cell of the row whose first cell is `key`, adding the column when absent.
fn set(x: &mut XerDocument, name: &str, key: &str, field: &str, value: &str) {
    let t = find(x, name);
    let col = match t.field(field) {
        Ok(c) => c,
        Err(_) => {
            t.fields.push(field.into());
            for row in &mut t.rows {
                row.push(String::new());
            }
            t.fields.len() - 1
        }
    };
    let row = t.rows.iter_mut().find(|r| r[0] == key).unwrap_or_else(|| panic!("no row {key} in {name}"));
    row[col] = value.into();
}

/// The reviewed copy's mapping (prepare-resource-copy MAPPING_JSON) for `role_xer`.
fn role_map() -> Value {
    json!({
        "source_revision": 1, "xer_sha256": "", "source_project_id": "1000",
        "destination_id": "ROLE-COPY", "destination_name": ROLE_ROOT,
        "resources": {
            "1": {"source_rate_id": "11", "source_currency_id": "1", "target_resource_id": "CREW"},
            "2": {"source_rate_id": "21", "source_currency_id": "1", "target_resource_id": "CRANE"}
        },
        "assignments": {
            "101": {"source_task_id": "10001", "source_resource_id": "1", "target_activity_id": "A1000"},
            "102": {"source_task_id": "10002", "source_resource_id": "2", "target_activity_id": "A1010"}
        },
        "roles": {
            "5": {"target_role_id": "FOREMAN", "rate_ids": ["51", "52"]},
            "6": {"target_role_id": "WELDER", "rate_ids": ["61"]}
        }
    })
}

/// A reviewed mapping for a file SAM's writer produced (IDs are the writer's own numbers).
fn map_for_written(x: &XerDocument, destination: &str) -> Value {
    let get = |table: &str| x.table(table).map(|t| t.rows.clone()).unwrap_or_default();
    let field = |table: &str, name: &str| x.table(table).unwrap().field(name).unwrap();
    let tasks: BTreeMap<String, String> = get("TASK").iter().map(|r| (r[field("TASK", "task_id")].clone(), r[field("TASK", "task_code")].clone())).collect();
    let mut resources = serde_json::Map::new();
    for r in get("RSRC") {
        let id = r[field("RSRC", "rsrc_id")].clone();
        let mut own: Vec<(String, String)> = get("RSRCRATE").iter().filter(|rate| rate[field("RSRCRATE", "rsrc_id")] == id)
.map(|rate| (rate[field("RSRCRATE", "start_date")].clone(), rate[field("RSRCRATE", "rsrc_rate_id")].clone())).collect();
        own.sort();
        let mut entry = json!({"source_rate_id": own[0].1, "source_currency_id": "1", "target_resource_id": r[field("RSRC", "rsrc_short_name")]});
        if own.len() > 1 {
            entry["later_rate_ids"] = json!(own[1..].iter().map(|o| o.1.clone()).collect::<Vec<_>>());
        }
        let unit = r[field("RSRC", "unit_id")].clone();
        if !unit.is_empty() {
            let abbrev = get("UMEASURE").iter().find(|u| u[0] == unit).map(|u| u[field("UMEASURE", "unit_abbrev")].clone()).unwrap();
            entry["source_unit_id"] = json!(unit);
            entry["target_unit_id"] = json!(abbrev);
        }
        resources.insert(id, entry);
    }
    let mut assignments = serde_json::Map::new();
    for r in get("TASKRSRC") {
        assignments.insert(r[field("TASKRSRC", "taskrsrc_id")].clone(), json!({
            "source_task_id": r[field("TASKRSRC", "task_id")], "source_resource_id": r[field("TASKRSRC", "rsrc_id")],
            "target_activity_id": tasks[&r[field("TASKRSRC", "task_id")]]}));
    }
    let mut roles = serde_json::Map::new();
    for r in get("ROLES") {
        let id = r[field("ROLES", "role_id")].clone();
        let mut own: Vec<(String, String)> = get("ROLERATE").iter().filter(|rate| rate[field("ROLERATE", "role_id")] == id)
.map(|rate| (rate[field("ROLERATE", "start_date")].clone(), rate[field("ROLERATE", "role_rate_id")].clone())).collect();
        own.sort();
        roles.insert(id, json!({"target_role_id": r[field("ROLES", "role_short_name")], "rate_ids": own.into_iter().map(|o| o.1).collect::<Vec<_>>()}));
    }
    let project = x.table("PROJECT").unwrap();
    let mut curves = serde_json::Map::new();
    for r in get("RSRCCURVDATA") {
        // A SAM ID: letters, numbers, dots, underscores and hyphens (the curve keeps its file name).
        let name: String = r[field("RSRCCURVDATA", "curv_name")].to_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '-' }).take(40).collect();
        curves.insert(r[field("RSRCCURVDATA", "curv_id")].clone(), json!({"target_curve_id": name}));
    }
    let mut out = json!({"source_revision": 1, "xer_sha256": "", "source_project_id": project.rows[0][project.field("proj_id").unwrap()],
           "destination_id": destination, "destination_name": ROLE_ROOT, "resources": resources, "assignments": assignments, "roles": roles});
    if !curves.is_empty() {
        out["curves"] = curves.into();
    }
    out
}

/// The reviewed resource copy of the bench's imported project (workspace prepare-resource-copy, then
/// apply-resource-copy): the review twice is byte-identical and writes nothing; a wrong digest writes nothing; the
/// approved review creates the copy; the same review again is refused (the destination exists). The bench's project
/// becomes the copy.
fn admit(bench: &mut Bench, source_bytes: &[u8], mut mapping: Value) -> resource_copy::Receipt {
    let source = bench.id.clone();
    mapping["xer_sha256"] = sam_domain::sha256(source_bytes).into();
    mapping["source_revision"] = json!(bench.head());
    let destination = mapping["destination_id"].as_str().unwrap().to_owned();
    let before = bench.fingerprint();
    let source_payload = bench.read().revision_payload(&source, bench.head()).unwrap();
    let plan = resource_copy::prepare(&bench.read(), &source, serde_json::from_value(mapping.clone()).unwrap())
.unwrap_or_else(|e| panic!("prepare-resource-copy: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    let again = resource_copy::prepare(&bench.read(), &source, serde_json::from_value(mapping).unwrap()).unwrap();
    assert_eq!(review, serde_json::to_vec(&again).unwrap(), "a repeat review is byte-identical");
    assert_eq!(bench.fingerprint(), before, "the review wrote to the workspace");
    assert!(resource_copy::apply(&mut bench.write(), &source, &review, "0000").is_err(), "a wrong digest was applied");
    assert_eq!(bench.fingerprint(), before, "a wrong digest wrote to the workspace");
    let receipt = resource_copy::apply(&mut bench.write(), &source, &review, &sam_domain::sha256(&review))
.unwrap_or_else(|e| panic!("apply-resource-copy: {e}"));
    assert_eq!(receipt.project_id, destination);
    let after = bench.fingerprint();
    assert!(resource_copy::apply(&mut bench.write(), &source, &review, &sam_domain::sha256(&review)).is_err(), "an existing destination was replaced");
    assert_eq!(bench.fingerprint(), after, "the refused second copy wrote");
    assert_eq!(bench.read().revision_payload(&source, bench.read().load(&source).unwrap().revision).unwrap(), source_payload, "the archive project stays intact");
    bench.id = destination;
    receipt
}

fn details(session: &Session) -> Vec<Record> {
    sam_domain::resource_details::read(session.document()).unwrap()
}

fn sorted_details(session: &Session) -> Vec<String> {
    let mut rows: Vec<String> = session.document().resource_details.iter().map(|v| v.to_string()).collect();
    rows.sort();
    rows
}

/// Export the copy (File > Export > XER, inputs), import the written file into a new workspace and admit it again
/// with the writer's IDs: the same resource records come back.
fn resource_round_trip(bench: &Bench) -> (Exported, Bench) {
    let exported = bench.xer(Mode::Inputs);
    let mut back = imported(&exported.bytes);
    let mapping = map_for_written(&exported.doc, "COPY-AGAIN");
    admit(&mut back, &exported.bytes, mapping);
    assert_eq!(sorted_details(&bench.open()), sorted_details(&back.open()), "the written file admits to the same records");
    // A calendar read from a file is named "calendar <its ID>: <its name>"; the written file numbers it again, so the second
    // import names it with the new number in front of the first name. The calendar is the same one: compare by its own name.
    let directory = |b: &Bench| {
        let mut value = serde_json::to_value(&b.open().document().resource_directory).unwrap();
        for resource in value.as_array_mut().into_iter().flatten() {
            if let Some(name) = resource["calendar_id"].as_str().map(|n| n.rsplit(": ").next().unwrap_or(n).to_owned()) {
                resource["calendar_id"] = serde_json::Value::String(name);
            }
        }
        value
    };
    assert_eq!(directory(bench), directory(&back), "the same resources");
    (exported, back)
}

/// A reviewed edit of one resource-detail record (Enterprise > Roles, Resources > Units & Prices).
fn detail_edit(record: Value) -> Command {
    cmd(json!({"command": "edit_resource_details", "edit": {"operation": "save", "record": record, "replace": true}}))
}

// ---------------------------------------------------------------------------------------------------------------
// XML of the supported task profile (xml_origin_guard.rs / xml_import_contract.rs): project SYN-001 with one
// calendar, one WBS, A1000 (16 h) -> A1010 (24 h) Finish to Start, the schedule options the standard behaviour writes.
// ---------------------------------------------------------------------------------------------------------------

fn xml_week() -> String {
    let mut out = String::from("      <StandardWorkWeek>\n");
    for day in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] {
        out.push_str(&format!("        <StandardWorkHours>\n          <DayOfWeek>{day}</DayOfWeek>\n"));
        if (day != "Sunday") && (day != "Saturday") {
            out.push_str("          <WorkTime>\n            <Start>08:00:00</Start>\n            <Finish>11:59:00</Finish>\n          </WorkTime>\n          <WorkTime>\n            <Start>13:00:00</Start>\n            <Finish>16:59:00</Finish>\n          </WorkTime>\n");
        } else {
            out.push_str("          <WorkTime xsi:nil=\"true\" />\n");
        }
        out.push_str("        </StandardWorkHours>\n");
    }
    out.push_str("      </StandardWorkWeek>\n");
    out
}

fn xml_activity(id: &str, object: u32, name: &str, hours: &str, finish: &str) -> String {
    format!(
        "    <Activity>
      <ActualDuration>0</ActualDuration>
      <ActualLaborCost>0</ActualLaborCost>
      <AtCompletionDuration>{hours}</AtCompletionDuration>
      <CalendarObjectId>639</CalendarObjectId>
      <DurationType>Fixed Duration and Units</DurationType>
      <ExpectedFinishDate xsi:nil=\"true\" />
      <FinishDate>{finish}</FinishDate>
      <GUID>{{C421F4C1-7162-447F-878A-{object:012}}}</GUID>
      <Id>{id}</Id>
      <Name>{name}</Name>
      <ObjectId>{object}</ObjectId>
      <PercentComplete>0</PercentComplete>
      <PercentCompleteType>Duration</PercentCompleteType>
      <PlannedDuration>{hours}</PlannedDuration>
      <PlannedFinishDate>{finish}</PlannedFinishDate>
      <PrimaryConstraintType xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <RemainingDuration>{hours}</RemainingDuration>
      <Status>Not Started</Status>
      <Type>Task Dependent</Type>
      <WBSObjectId>3683</WBSObjectId>
    </Activity>
"
)
}

fn task_profile_xml() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>
<APIBusinessObjects xmlns=\"{ns}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">
  <Currency>
    <Id>CAD</Id>
    <ObjectId>1</ObjectId>
  </Currency>
  <Project>
    <ActivityDefaultCalendarObjectId>639</ActivityDefaultCalendarObjectId>
    <ActivityIdIncrement>10</ActivityIdIncrement>
    <ActivityIdPrefix>A</ActivityIdPrefix>
    <ActivityIdSuffix>1000</ActivityIdSuffix>
    <CriticalActivityFloatLimit>0</CriticalActivityFloatLimit>
    <CriticalActivityPathType>Critical Float</CriticalActivityPathType>
    <CurrentBaselineProjectObjectId xsi:nil=\"true\" />
    <DataDate>2026-11-09T08:00:00</DataDate>
    <GUID>{{64CEBD3C-C7FE-4C21-92D4-A236AF4BC214}}</GUID>
    <Id><![CDATA[SYN-001]]></Id>
    <Name><![CDATA[Synthetic XML project]]></Name>
    <ObjectId>369</ObjectId>
    <ParentEPSObjectId>3667</ParentEPSObjectId>
    <PlannedStartDate>2026-11-09T08:00:00</PlannedStartDate>
    <WBSObjectId>3682</WBSObjectId>
    <Calendar>
      <BaseCalendarObjectId xsi:nil=\"true\" />
      <HoursPerDay>8</HoursPerDay>
      <HoursPerMonth>160</HoursPerMonth>
      <HoursPerWeek>40</HoursPerWeek>
      <HoursPerYear>1920</HoursPerYear>
      <IsDefault>0</IsDefault>
      <IsPersonal>0</IsPersonal>
      <Name>SYN-5D</Name>
      <ObjectId>639</ObjectId>
      <ProjectObjectId>369</ProjectObjectId>
      <Type>Project</Type>
{week}    </Calendar>
    <WBS>
      <Code>WORK</Code>
      <Name>Synthetic work</Name>
      <ObjectId>3683</ObjectId>
      <ParentObjectId xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>1</SequenceNumber>
    </WBS>
{a1}{a2}    <Relationship>
      <Lag>0</Lag>
      <ObjectId>1232</ObjectId>
      <PredecessorActivityObjectId>35847</PredecessorActivityObjectId>
      <PredecessorProjectObjectId>369</PredecessorProjectObjectId>
      <SuccessorActivityObjectId>35848</SuccessorActivityObjectId>
      <SuccessorProjectObjectId>369</SuccessorProjectObjectId>
      <Type>Finish to Start</Type>
    </Relationship>
    <ScheduleOptions>
      <CalculateFloatBasedOnFinishDate>1</CalculateFloatBasedOnFinishDate>
      <ComputeTotalFloatType>Smallest of Start Float and Finish Float</ComputeTotalFloatType>
      <IgnoreOtherProjectRelationships>0</IgnoreOtherProjectRelationships>
      <MakeOpenEndedActivitiesCritical>0</MakeOpenEndedActivitiesCritical>
      <MultipleFloatPathsEnabled>0</MultipleFloatPathsEnabled>
      <OutOfSequenceScheduleType>Retained Logic</OutOfSequenceScheduleType>
      <ProjectObjectId>369</ProjectObjectId>
      <RelationshipLagCalendar>Predecessor Activity Calendar</RelationshipLagCalendar>
      <StartToStartLagCalculationType>0</StartToStartLagCalculationType>
      <UseExpectedFinishDates>1</UseExpectedFinishDates>
    </ScheduleOptions>
  </Project>
</APIBusinessObjects>
",
        ns = sam_exchange::xml::COMPAT_NAMESPACE,
        week = xml_week(),
        a1 = xml_activity("A1000", 35847, "Prepare test work", "16", "2026-11-10T17:00:00"),
        a2 = xml_activity("A1010", 35848, "Complete test work", "24", "2026-11-13T17:00:00"),
)
}

/// Replace `from` with `to` once inside the `n`-th Activity element.
fn in_activity(xml: &str, n: usize, from: &str, to: &str) -> String {
    let starts: Vec<usize> = xml.match_indices("<Activity>").map(|(i, _)| i).collect();
    let s = starts[n];
    let e = xml[s..].find("</Activity>").unwrap() + s;
    let block = &xml[s..e];
    assert!(block.contains(from), "{from} is not in activity {n}");
    format!("{}{}{}", &xml[..s], block.replacen(from, to, 1), &xml[e..])
}

/// The task profile widened (EXCHANGE-004-XML-ACTIVITY-PROFILE): A1000 Completed, A1010 In Progress
/// with 8 h left and a Finish On or Before constraint, the link a Start to Start with an 8 h lag.
fn activity_profile_xml() -> String {
    let x = task_profile_xml();
    let x = in_activity(&x, 0, "<ActualDuration>0</ActualDuration>", "<ActualDuration>16</ActualDuration>\n      <ActualFinishDate>2026-11-10T17:00:00</ActualFinishDate>\n      <ActualStartDate>2026-11-09T08:00:00</ActualStartDate>");
    let x = in_activity(&x, 0, "<PercentComplete>0</PercentComplete>", "<PercentComplete>100</PercentComplete>\n      <DurationPercentComplete>100</DurationPercentComplete>");
    let x = in_activity(&x, 0, "<RemainingDuration>16</RemainingDuration>", "<RemainingDuration>0</RemainingDuration>");
    let x = in_activity(&x, 0, "<Status>Not Started</Status>", "<Status>Completed</Status>");
    let x = in_activity(&x, 1, "<ActualDuration>0</ActualDuration>", "<ActualDuration>16</ActualDuration>\n      <ActualStartDate>2026-11-11T08:00:00</ActualStartDate>");
    let x = in_activity(&x, 1, "<PercentComplete>0</PercentComplete>", "<PercentComplete>33.333333</PercentComplete>");
    let x = in_activity(&x, 1, "<RemainingDuration>24</RemainingDuration>", "<RemainingDuration>8</RemainingDuration>");
    let x = in_activity(&x, 1, "<Status>Not Started</Status>", "<Status>In Progress</Status>");
    let x = in_activity(&x, 1, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintDate>2026-11-30T17:00:00</PrimaryConstraintDate><PrimaryConstraintType>Finish On or Before</PrimaryConstraintType>");
    x.replace("<Type>Finish to Start</Type>", "<Type>Start to Start</Type>").replacen("<Lag>0</Lag>", "<Lag>8</Lag>", 1)
}

const XML_RESOURCES: &str = "  <UnitOfMeasure>
    <Abbreviation>m3</Abbreviation>
    <Name>Cubic metre</Name>
    <ObjectId>7</ObjectId>
  </UnitOfMeasure>
  <Resource>
    <AutoComputeActuals>1</AutoComputeActuals>
    <CalculateCostFromUnits>1</CalculateCostFromUnits>
    <CurrencyObjectId>1</CurrencyObjectId>
    <DefaultUnitsPerTime>1</DefaultUnitsPerTime>
    <Id>ENG</Id>
    <IsActive>1</IsActive>
    <Name>Engineer</Name>
    <ObjectId>501</ObjectId>
    <ResourceType>Labor</ResourceType>
  </Resource>
  <Resource>
    <CurrencyObjectId>1</CurrencyObjectId>
    <Id>SAND</Id>
    <IsActive>1</IsActive>
    <Name>Sand</Name>
    <ObjectId>502</ObjectId>
    <ResourceType>Material</ResourceType>
    <UnitOfMeasureObjectId>7</UnitOfMeasureObjectId>
  </Resource>
  <ResourceRate>
    <EffectiveDate>2026-01-01T00:00:00</EffectiveDate>
    <MaxUnitsPerTime>1</MaxUnitsPerTime>
    <ObjectId>601</ObjectId>
    <PricePerUnit>50</PricePerUnit>
    <ResourceObjectId>501</ResourceObjectId>
  </ResourceRate>
  <ResourceRate>
    <EffectiveDate>2026-01-01T00:00:00</EffectiveDate>
    <ObjectId>602</ObjectId>
    <PricePerUnit>12.5</PricePerUnit>
    <ResourceObjectId>502</ResourceObjectId>
  </ResourceRate>
";
const XML_ASSIGNMENTS: &str = "    <ResourceAssignment>
      <ActivityObjectId>35847</ActivityObjectId>
      <ObjectId>701</ObjectId>
      <PlannedCost>800.0000</PlannedCost>
      <PlannedUnits>16</PlannedUnits>
      <PlannedUnitsPerTime>1</PlannedUnitsPerTime>
      <ProjectObjectId>369</ProjectObjectId>
      <RateType>Price / Unit</RateType>
      <RemainingCost>800.0000</RemainingCost>
      <RemainingUnits>16</RemainingUnits>
      <RemainingUnitsPerTime>1</RemainingUnitsPerTime>
      <ResourceObjectId>501</ResourceObjectId>
    </ResourceAssignment>
    <ResourceAssignment>
      <ActivityObjectId>35848</ActivityObjectId>
      <ObjectId>702</ObjectId>
      <PlannedCost>25.0000</PlannedCost>
      <PlannedUnits>2</PlannedUnits>
      <ProjectObjectId>369</ProjectObjectId>
      <RateType>Price / Unit</RateType>
      <RemainingCost>25.0000</RemainingCost>
      <RemainingUnits>2</RemainingUnits>
      <ResourceObjectId>502</ResourceObjectId>
    </ResourceAssignment>
";

fn resources_xml() -> String {
    task_profile_xml().replacen("  <Project>\n", &format!("{XML_RESOURCES}  <Project>\n"), 1)
.replacen("    <ScheduleOptions>\n", &format!("{XML_ASSIGNMENTS}    <ScheduleOptions>\n"), 1)
}

/// A bench with the XML file imported through File > Import > XML (a plain.xml or a one-entry.zip).
fn xml_imported(text: &str, extension: &str) -> (Bench, PathBuf) {
    let mut bench = Bench::empty();
    let bytes = if extension == "zip" {
        sam_exchange::xml_zip::pack("project.xml", text.as_bytes()).unwrap()
    } else {
        text.as_bytes().to_vec()
    };
    let path = put(&bench, "import", extension, &bytes);
    let ids = bench.import_xml(&path);
    bench.id = ids[0].clone();
    (bench, path)
}

/// File > Export > XML of the bench's project to a new file (zipped when the name ends.zip).
fn export_xml_to(bench: &Bench, extension: &str) -> (PathBuf, sam_exchange::xml_export::XmlExportReport) {
    let path = bench.fresh_path("export", extension);
    let report = bench.open().export_xml(&path).unwrap_or_else(|e| panic!("File > Export > XML: {e}"));
    (path, report)
}

// ---------------------------------------------------------------------------------------------------------------
// Microsoft Project XML (MSPDI) and MPX (msp_xml_contract.rs), SDEF (sdef_contract.rs)
// ---------------------------------------------------------------------------------------------------------------

fn msp_week() -> String {
    let mut x = String::from("<WeekDays>");
    for day in 1..=7 {
        if (2..=6).contains(&day) {
            x.push_str(&format!("<WeekDay><DayType>{day}</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>08:00:00</FromTime><ToTime>12:00:00</ToTime></WorkingTime><WorkingTime><FromTime>13:00:00</FromTime><ToTime>17:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>"));
        } else {
            x.push_str(&format!("<WeekDay><DayType>{day}</DayType><DayWorking>0</DayWorking></WeekDay>"));
        }
    }
    x.push_str("</WeekDays>");
    x
}

const MSP_TASKS: &str = "<Task><UID>0</UID><ID>0</ID><Name>Tower</Name><OutlineLevel>0</OutlineLevel><Summary>1</Summary></Task>\
<Task><UID>1</UID><ID>1</ID><Name>Structure</Name><WBS>1</WBS><OutlineLevel>1</OutlineLevel><Summary>1</Summary></Task>\
<Task><UID>2</UID><ID>2</ID><Name>Dig</Name><WBS>1.1</WBS><OutlineLevel>2</OutlineLevel><Duration>PT40H0M0S</Duration><RemainingDuration>PT40H0M0S</RemainingDuration><Type>1</Type></Task>\
<Task><UID>3</UID><ID>3</ID><Name>Pour</Name><WBS>1.2</WBS><OutlineLevel>2</OutlineLevel><Duration>PT24H0M0S</Duration><RemainingDuration>PT24H0M0S</RemainingDuration><ConstraintType>4</ConstraintType><ConstraintDate>2026-11-09T08:00:00</ConstraintDate><PredecessorLink><PredecessorUID>2</PredecessorUID><Type>1</Type><LinkLag>4800</LinkLag><LagFormat>5</LagFormat></PredecessorLink></Task>\
<Task><UID>4</UID><ID>4</ID><Name>Topped out</Name><WBS>2</WBS><OutlineLevel>1</OutlineLevel><Milestone>1</Milestone><Duration>PT0H0M0S</Duration><PredecessorLink><PredecessorUID>3</PredecessorUID><Type>3</Type><LinkLag>0</LinkLag><LagFormat>7</LagFormat></PredecessorLink></Task>";

fn mspdi() -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Project xmlns=\"http://schemas.microsoft.com/project\"><SaveVersion>14</SaveVersion><Name>Tower</Name><ScheduleFromStart>1</ScheduleFromStart><StartDate>2026-11-02T08:00:00</StartDate><MinutesPerDay>480</MinutesPerDay><MinutesPerWeek>2400</MinutesPerWeek><DaysPerMonth>20</DaysPerMonth><CalendarUID>1</CalendarUID><Calendars><Calendar><UID>1</UID><Name>Standard</Name><IsBaseCalendar>1</IsBaseCalendar><BaseCalendarUID>-1</BaseCalendarUID>{}</Calendar></Calendars><Tasks>{MSP_TASKS}</Tasks></Project>",
        msp_week()
)
.into_bytes()
}

const MPX: &str = "MPX,Microsoft Project for Windows,4.0,ANSI\r\n\
10,Tower\r\n\
20,Standard,0,1,1,1,1,1,0\r\n\
60,ID,Unique_ID,Outline_Level,Name,Duration,Start,Predecessors,Milestone\r\n\
70,1,1,1,Structure,,11/02/2026 08:00,,No\r\n\
70,2,2,2,Dig,5d,11/02/2026 08:00,,No\r\n\
70,3,3,2,Pour,3d,11/09/2026 08:00,\"2FS+1d\",No\r\n\
70,4,4,1,Topped out,0d,11/12/2026 17:00,\"3SS\",Yes\r\n";

const X11_HEAD: &str = "MPX,Microsoft Project for Windows,4.0,ANSI\r\n\
20,Standard,0,1,1,1,1,1,0\r\n\
30,Plant,,,Standard,2026-11-02 08:00,,0,2026-11-02 08:00\r\n";
const X11_RESOURCE_NAMES: &str = "40,Name,Initials,ID,Max Units,Standard Rate,Unique ID\r\n";
const X11_RESOURCE_CODES: &str = "41,1,2,40,41,42,49\r\n";
const X11_RESOURCES: &str = "50,Crew,CR,1,100%,10.00/h,1\r\n51,Crew notes\r\n";
const X11_TASK_NAMES: &str = "60,Name,WBS,Outline Level,Duration,% Complete,Start,Predecessors,Milestone,ID,Unique ID,Summary\r\n";
const X11_TASK_CODES: &str = "61,1,2,3,40,44,50,70,81,90,98,120\r\n";
const X11_TASKS: &str = "70,Plant,1,1,,0%,2026-11-02 08:00,,No,1,1,Yes\r\n\
71,Summary note\r\n\
70,Dig,1.1,2,5d,0%,2026-11-02 08:00,,No,2,2,No\r\n\
71,\"Dig carefully, slowly\"\r\n\
75,1,1,40h,0h,0h,0h,,,,,,0d,1\r\n\
76,0,0,0,NA,NA\r\n\
70,Pour,1.2,2,3d,0%,2026-11-09 08:00,\"2FS+1d\",No,3,3,No\r\n";

fn x11_mpx(names: bool, codes: bool) -> String {
    let mut s = String::from(X11_HEAD);
    if names { s.push_str(X11_RESOURCE_NAMES); }
    if codes { s.push_str(X11_RESOURCE_CODES); }
    s.push_str(X11_RESOURCES);
    if names { s.push_str(X11_TASK_NAMES); }
    if codes { s.push_str(X11_TASK_CODES); }
    s.push_str(X11_TASKS);
    s
}

fn sdef_rec(id: &str, fields: &[(usize, &str)]) -> String {
    let body: Vec<String> = fields.iter().map(|(w, v)| format!("{v:<w$}", w = *w)).collect();
    format!("{id:<4} {}\r\n", body.join(" "))
}

fn sdef_file() -> Vec<u8> {
    let actv = |id: &str, name: &str, days: &str, cdate: &str, ctype: &str| sdef_rec("ACTV", &[(10, id), (30, name), (3, days), (7, cdate), (2, ctype), (1, "A"), (1, ""), (3, ""), (4, ""), (4, ""), (6, ""), (6, ""), (2, ""), (1, ""), (30, "")]);
    let pred = |succ: &str, before: &str, kind: &str, lag: &str| sdef_rec("PRED", &[(10, succ), (10, before), (1, kind), (4, lag)]);
    let mut s = String::from("VOLM  1\r\n");
    s.push_str(&sdef_rec("PROJ", &[(7, "04NOV26"), (4, "TWR"), (48, "Tower"), (36, ""), (1, "P"), (6, ""), (7, "02NOV26"), (7, "")]));
    s.push_str(&sdef_rec("CLDR", &[(1, "A"), (7, "NYYYYYN"), (30, "Standard")]));
    s.push_str(&sdef_rec("HOLI", &[(1, "A"), (7, "26NOV26")]));
    s.push_str(&actv("A100", "Dig", "5", "", ""));
    s.push_str(&actv("A200", "Pour", "3", "09NOV26", "ES"));
    s.push_str(&actv("A300", "Topped out", "0", "", ""));
    s.push_str(&pred("A200", "A100", "C", "1"));
    s.push_str(&pred("A300", "A200", "S", "0"));
    s.push_str(&sdef_rec("PROG", &[(10, "A100"), (7, "02NOV26"), (7, ""), (3, "3")]));
    s.push_str("END\r\n");
    s.into_bytes()
}

/// A Microsoft Project XML, MPX or SDEF file through its File > Import page: the check (writes nothing), the
/// Preview approval twice the same, then the save (one new project). Returns the bench and the import report.
fn msp_imported(format: sam_exchange::msp_xml::Format, bytes: Vec<u8>) -> (Bench, sam_exchange::msp_xml::MspPreview) {
    let mut bench = Bench::empty();
    let sdef = matches!(format, sam_exchange::msp_xml::Format::Sdef);
    let checked = |b: Vec<u8>| if sdef {
        sam_commands::sdef_exchange::import_check(b, context())
    } else {
        sam_commands::msp_exchange::import_check(format, b, context())
    };
    let (preview, session) = checked(bytes.clone()).unwrap_or_else(|e| panic!("the import check refused: {e}"));
    let approval = sam_commands::msp_exchange::approval(&preview, &session).unwrap();
    let (again, session_again) = checked(bytes).unwrap();
    assert_eq!(sam_commands::msp_exchange::approval(&again, &session_again).unwrap(), approval, "the same file gives one approval");
    let before = bench.fingerprint();
    let mut session = session;
    let revision = session.save(&mut bench.write()).unwrap_or_else(|e| panic!("the import save refused: {e}"));
    assert_eq!(revision, 1);
    assert_ne!(bench.fingerprint(), before);
    bench.id = session.document().input.project.id.clone();
    (bench, preview)
}

// ---------------------------------------------------------------------------------------------------------------
// The external-links packet of external_links_contract.rs (compat-mcp/ext-links): QC-ext-links (C1-C8 into E1) and
// QC-ext-links-H (H1-H4), carried only for its relationships unless `both_full`.
// ---------------------------------------------------------------------------------------------------------------

fn xer_table(out: &mut String, name: &str, fields: &str, rows: &[Vec<&str>]) {
    out.push_str(&format!("%T\t{name}\r\n%F\t{}\r\n", fields.split_whitespace().collect::<Vec<_>>().join("\t")));
    for row in rows {
        out.push_str(&format!("%R\t{}\r\n", row.join("\t")));
    }
}

fn five_day() -> String {
    let work = "((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)()))";
    let day = |d: u8| if (2..=6).contains(&d) { format!("(0||{d}(){work})") } else { format!("(0||{d}()())") };
    format!("(0||CalendarData()((0||DaysOfWeek()({}))(0||Exceptions()())))", (1..=7).map(day).collect::<String>())
}

const X_CURRTYPE: &str = "curr_id decimal_digit_cnt curr_symbol decimal_symbol digit_group_symbol pos_curr_fmt_type neg_curr_fmt_type curr_type curr_short_name group_digit_cnt base_exch_rate";
const X_CALENDAR: &str = "clndr_id default_flag clndr_name proj_id base_clndr_id last_chng_date clndr_type day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt rsrc_private clndr_data";
const X_PROJECT: &str = "proj_id fy_start_month_num allow_complete_flag project_flag rsrc_self_add_flag allow_neg_act_flag proj_short_name clndr_id plan_start_date plan_end_date scd_end_date last_recalc_date critical_path_type critical_drtn_hr_cnt def_duration_type def_task_type def_complete_pct_type task_code_base task_code_step task_code_prefix task_code_prefix_flag sum_base_proj_id add_act_remain_flag act_this_per_link_flag def_rate_type def_qty_type cost_qty_recalc_flag rsrc_multi_assign_flag loaded_scope_level";
const X_SCHEDOPTIONS: &str = "schedoptions_id proj_id sched_outer_depend_type sched_open_critical_flag sched_use_expect_end_flag sched_retained_logic sched_progress_override sched_lag_early_start_flag sched_use_project_end_date_for_float sched_float_type sched_calendar_on_relationship_lag enable_multiple_longest_path_calc sched_setplantoforecast level_all_rsrc_flag level_within_float_flag level_keep_sched_date_flag level_over_alloc_pct";
const X_PROJWBS: &str = "wbs_id proj_id obs_id seq_num est_wt proj_node_flag sum_data_flag status_code wbs_short_name wbs_name parent_wbs_id";
const X_TASK: &str = "task_id proj_id wbs_id clndr_id phys_complete_pct rev_fdbk_flag est_wt lock_plan_flag auto_compute_act_flag complete_pct_type task_type duration_type status_code task_code task_name rsrc_id remain_drtn_hr_cnt act_work_qty remain_work_qty target_work_qty target_drtn_hr_cnt target_equip_qty act_equip_qty remain_equip_qty cstr_date act_start_date act_end_date expect_end_date cstr_type priority_type external_early_start_date external_late_end_date";
const X_TASKPRED: &str = "task_pred_id task_id pred_task_id proj_id pred_proj_id pred_type lag_hr_cnt aref arls";

fn x_project_row<'a>(id: &'a str, code: &'a str, start: &'a str, level: &'a str) -> Vec<&'a str> {
    vec![id, "1", "Y", "Y", "Y", "N", code, "100", start, "", "", start, "CT_TotFloat", "0", "DT_FixedDUR2", "TT_Task", "CP_Drtn",
        "1000", "10", "A", "Y", "", "N", "Y", "COST_PER_QTY", "QT_Hour", "N", "Y", level]
}
fn x_options_row<'a>(key: &'a str, id: &'a str) -> Vec<&'a str> {
    vec![key, id, "SD_Both", "N", "Y", "Y", "N", "Y", "Y", "FT_FF", "rcal_Predecessor", "N", "N", "Y", "N", "Y", "25"]
}
fn x_wbs_row<'a>(id: &'a str, project: &'a str, code: &'a str) -> Vec<&'a str> {
    vec![id, project, "", "0", "1", "Y", "N", "WS_Open", code, code, ""]
}
fn x_task_row<'a>(id: &'a str, project: &'a str, wbs: &'a str, code: &'a str, hours: &'a str) -> Vec<&'a str> {
    vec![id, project, wbs, "100", "0", "N", "1", "N", "N", "CP_Drtn", "TT_Task", "DT_FixedDUR2", "TK_NotStart", code, "Activity",
        "", hours, "0", "0", "0", hours, "0", "0", "0", "", "", "", "", "", "PT_Normal", "", ""]
}

/// ext-links: `both_full` false carries QC-ext-links-H only for its relationships (the standard behaviour imports QC-ext-links alone and
/// writes External Early Start / Late Finish); true makes both full projects with one cross-project FS link (C1
/// after H1: the linked admission pair).
fn ext_links(both_full: bool) -> Vec<u8> {
    let mut x = String::from("ERMHDR\t25.12\t2026-11-03\tProject\tadmin\tSynthetic\tdbxDatabaseNoName\tProject Management\tUSD\r\n");
    xer_table(&mut x, "CURRTYPE", X_CURRTYPE, &[vec!["1", "2", "$", ".", ",", "#1.1", "(#1.1)", "US Dollar", "USD", "3", "1"]]);
    let five = five_day();
    xer_table(&mut x, "CALENDAR", X_CALENDAR, &[vec!["100", "Y", "Five day", "", "", "2026-01-01 00:00", "CA_Base", "8", "40", "172", "2000", "N", &five]]);
    xer_table(&mut x, "PROJECT", X_PROJECT, &[
        x_project_row("4748", "QC-ext-links", "2026-03-02 08:00", "7"),
        x_project_row("4749", "QC-ext-links-H", "2026-03-02 08:00", if both_full { "7" } else { "1" }),
    ]);
    let mut options = vec![x_options_row("1", "4748")];
    if both_full {
        options.push(x_options_row("2", "4749"));
    }
    xer_table(&mut x, "SCHEDOPTIONS", X_SCHEDOPTIONS, &options);
    xer_table(&mut x, "PROJWBS", X_PROJWBS, &[x_wbs_row("102306", "4748", "QC-ext-links"), x_wbs_row("102307", "4749", "QC-ext-links-H")]);
    let mut tasks: Vec<Vec<&str>> = [("416306", "C1"), ("416307", "C2"), ("416308", "C3"), ("416309", "C4"), ("416310", "C5"),
        ("416311", "C6"), ("416312", "C7"), ("416313", "C8")]
.into_iter().map(|(id, code)| x_task_row(id, "4748", "102306", code, "16")).collect();
    tasks.push(x_task_row("416314", "4748", "102306", "E1", "8"));
    for (id, code) in [("416315", "H1"), ("416316", "H2"), ("416317", "H3"), ("416318", "H4")] {
        tasks.push(x_task_row(id, "4749", "102307", code, "16"));
    }
    xer_table(&mut x, "TASK", X_TASK, &tasks);
    let mut links = vec![
        vec!["709835", "416314", "416306", "4748", "4748", "PR_FS", "0", "2026-03-09 17:00", "2026-03-10 08:00"],
        vec!["709836", "416314", "416307", "4748", "4748", "PR_FS", "0", "2026-03-06 17:00", "2026-03-10 08:00"],
        vec!["709837", "416314", "416308", "4748", "4748", "PR_FS", "0", "2026-03-04 17:00", "2026-03-10 08:00"],
        vec!["709838", "416314", "416309", "4748", "4748", "PR_FS", "0", "2026-03-03 17:00", "2026-03-10 08:00"],
        vec!["709839", "416314", "416310", "4748", "4748", "PR_FS", "0", "2026-03-03 17:00", "2026-03-10 08:00"],
        vec!["709840", "416314", "416311", "4748", "4748", "PR_FS", "0", "2026-03-03 17:00", "2026-03-10 08:00"],
        vec!["709841", "416314", "416312", "4748", "4748", "PR_FS", "0", "2026-03-03 17:00", "2026-03-10 08:00"],
        vec!["709842", "416314", "416313", "4748", "4748", "PR_FS", "0", "2026-03-03 17:00", "2026-03-10 08:00"],
        vec!["709843", "416306", "416315", "4748", "4749", "PR_FS", "0", "2026-03-05 17:00", "2026-03-06 08:00"],
    ];
    if !both_full {
        links.extend([
            vec!["709844", "416307", "416315", "4748", "4749", "PR_SS", "8", "2026-03-04 17:00", "2026-03-03 08:00"],
            vec!["709845", "416308", "416316", "4748", "4749", "PR_FF", "0", "2026-03-03 08:00", "2026-03-09 17:00"],
            vec!["709846", "416309", "416316", "4748", "4749", "PR_SF", "0", "2026-02-27 08:00", "2026-03-06 08:00"],
            vec!["709847", "416317", "416310", "4749", "4748", "PR_FS", "0", "2026-03-03 17:00", "2026-03-09 08:00"],
            vec!["709848", "416317", "416311", "4749", "4748", "PR_SS", "-8", "2026-02-27 08:00", "2026-03-06 08:00"],
            vec!["709849", "416318", "416312", "4749", "4748", "PR_FF", "0", "2026-03-02 08:00", "2026-03-04 17:00"],
            vec!["709850", "416318", "416313", "4749", "4748", "PR_SF", "0", "2026-02-26 08:00", "2026-03-03 08:00"],
        ]);
    }
    xer_table(&mut x, "TASKPRED", X_TASKPRED, &links);
    x.push_str("%E\r\n");
    x.into_bytes()
}

/// A calculated-export receipt check (the calcfix contracts' expected.json): import the fixture through File >
/// Import, Schedule, File > Export > XER (calculated), then every pinned cell equals the 25.12 release's; then reopen and
/// the export imported again schedules to the same dates. Returns the number of cells compared.
fn calcfix_receipts(dir: &str) -> usize {
    let dir = fixture_path(dir);
    let expected: Value = serde_json::from_slice(&std::fs::read(dir.join("expected.json")).unwrap()).unwrap();
    let mut compared = 0;
    for (name, e) in expected.as_object().unwrap() {
        let bytes = std::fs::read(dir.join(format!("{name}.xer"))).unwrap();
        assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), e["input_sha256"].as_str().unwrap(), "{name} input pin");
        let bench = imported(&bytes);
        let scheduled = bench.schedule(None);
        let exported = bench.xer(Mode::Calculated);
        let tasks = exported.rows("TASK");
        let codes: BTreeMap<String, String> = tasks.iter().map(|r| (r["task_id"].clone(), r["task_code"].clone())).collect();
        let resources: BTreeMap<String, String> = exported.rows("RSRC").iter().map(|r| (r["rsrc_id"].clone(), r["rsrc_short_name"].clone())).collect();
        let mut keyed: BTreeMap<(String, String), BTreeMap<String, String>> = BTreeMap::new();
        for r in &tasks {
            keyed.insert(("TASK".into(), r["task_code"].clone()), r.clone());
        }
        for r in exported.rows("TASKRSRC") {
            let key = format!("{}|{}", codes.get(&r["task_id"]).cloned().unwrap_or_default(), resources.get(&r["rsrc_id"]).cloned().unwrap_or_default());
            keyed.insert(("TASKRSRC".into(), key), r);
        }
        let mut check = |table: &str, key: &str, fields: &Value| {
            let row = keyed.get(&(table.to_owned(), key.to_owned())).unwrap_or_else(|| panic!("{name} {table} {key}"));
            for (field, value) in fields.as_object().unwrap() {
                let (sam, compat) = (row.get(field).map(String::as_str).unwrap_or(""), value.as_str().unwrap());
                let numeric = ["_cost", "_qty", "_hr_cnt"].iter().any(|s| field.ends_with(s));
                match (numeric, sam.parse::<f64>(), compat.parse::<f64>()) {
                    (true, Ok(a), Ok(b)) => assert!((a - b).abs() < 1e-6, "{name} {table} {key} {field}: SAM {sam}, the standard behaviour {compat}"),
                    _ => assert_eq!(sam, compat, "{name} {table} {key} {field}"),
                }
                compared += 1;
            }
        };
        if let Some(tables) = e.get("tables").and_then(Value::as_object) {
            for (table, rows) in tables {
                for (key, fields) in rows.as_object().unwrap() {
                    check(table, key, fields);
                }
            }
        }
        if let Some(activities) = e.get("activities").and_then(Value::as_object) {
            for (key, fields) in activities {
                check("TASK", key, fields);
            }
        }
        bench.reopen(&scheduled);
        let (_, back) = bench.xer_back();
        assert_eq!(shown(&back.schedule(None)), shown(&scheduled), "{name}: the calculated export imports and schedules to the same dates");
    }
    compared
}

// ---------------------------------------------------------------------------------------------------------------
// Shared comparison helpers of the workflows below
// ---------------------------------------------------------------------------------------------------------------

fn read_file(path: PathBuf) -> Vec<u8> {
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn same_text(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if (x - y).abs() < 1e-6)
}

fn no_diffs(what: &str, diffs: Vec<String>) {
    assert!(diffs.is_empty(), "{what}: {} differences, first {:#?}", diffs.len(), &diffs[..diffs.len().min(15)]);
}

/// Compare `fields` of every row of `table` in the standard file with SAM's row of the same `keys`; returns the number of
/// cells compared and the differences.
/// The rows of `table` in `doc`. An assignment's task, resource and role are named by Activity ID, resource short name and role
/// short name: numbers a file's records afresh on import (its database's next numbers, 35846 for the first activity), so
/// the IDs of the standard file and SAM's export never agree and only the names identify a row (xer_tables_compat_contract keys the same way).
fn named_rows(doc: &XerDocument, table: &str) -> Vec<BTreeMap<String, String>> {
    let mut rows = rows_of(doc, table);
    if table == "TASKRSRC" {
        let names = |t: &str, id: &str, name: &str| -> BTreeMap<String, String> {
            rows_of(doc, t).into_iter().filter_map(|r| Some((r.get(id)?.clone(), r.get(name)?.clone()))).collect()
        };
        let (tasks, resources, roles) = (names("TASK", "task_id", "task_code"), names("RSRC", "rsrc_id", "rsrc_short_name"), names("ROLES", "role_id", "role_short_name"));
        let mut seen = BTreeMap::<String, usize>::new();
        for row in &mut rows {
            for (field, map) in [("task_id", &tasks), ("rsrc_id", &resources), ("role_id", &roles)] {
                if let Some(v) = row.get_mut(field) {
                    if !v.is_empty() {
                        *v = map.get(v.as_str()).cloned().unwrap_or_else(|| v.clone());
                    }
                }
            }
            let base = ["task_id", "rsrc_id", "role_id"].iter().map(|k| row.get(*k).cloned().unwrap_or_default()).collect::<Vec<_>>().join("|");
            let n = seen.entry(base).or_default();
            *n += 1;
            row.insert("occurrence".into(), n.to_string());
        }
    }
    rows
}

fn compare_compat(label: &str, sam: &Exported, compat: &XerDocument, table: &str, keys: &[&str], fields: &[&str]) -> (usize, Vec<String>) {
    let occurrence = table == "TASKRSRC";
    let key_of = |r: &BTreeMap<String, String>| keys.iter().copied().chain(occurrence.then_some("occurrence")).map(|k| r.get(k).cloned().unwrap_or_default()).collect::<Vec<_>>().join("|");
    let sam_rows: BTreeMap<String, BTreeMap<String, String>> = named_rows(&sam.doc, table).into_iter().map(|r| (key_of(&r), r)).collect();
    let (mut compared, mut diffs) = (0, Vec::new());
    for row in named_rows(compat, table) {
        let key = key_of(&row);
        match sam_rows.get(&key) {
            None => diffs.push(format!("{label} {table} {key}: SAM has no such row")),
            Some(mine) => {
                for field in fields {
                    let (a, b) = (mine.get(*field).cloned().unwrap_or_default(), row.get(*field).cloned().unwrap_or_default());
                    compared += 1;
                    if !same_text(&a, &b) {
                        diffs.push(format!("{label} {table} {key} {field}: SAM {a:?}, the standard behaviour {b:?}"));
                    }
                }
            }
        }
    }
    (compared, diffs)
}

const TASK_RESULTS: &[&str] = &["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt",
    "free_float_hr_cnt", "act_start_date", "act_end_date", "remain_drtn_hr_cnt", "target_drtn_hr_cnt", "status_code"];
const ASSIGNMENT_RESULTS: &[&str] = &["remain_qty", "target_qty", "act_reg_qty", "target_cost", "remain_cost", "act_reg_cost",
    "target_start_date", "target_end_date", "role_id", "rsrc_id"];

/// The names of the `.input.xer` cases of a captured fixture folder.
fn compat_case_names(dir: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(fixture_path(dir)).unwrap().filter_map(|e| {
        let name = e.unwrap().file_name().to_string_lossy().into_owned();
        name.strip_suffix(".input.xer").map(str::to_owned)
    }).collect();
    names.sort();
    assert!(!names.is_empty(), "{dir} holds no cases");
    names
}

/// One captured the 25.12 release case: File > Import of the exact input the standard behaviour saw, Schedule, File > Export > XER
/// (calculated), and the standard export of the same project.
fn compat_case(dir: &str, name: &str) -> (Bench, Exported, XerDocument) {
    let folder = fixture_path(dir);
    let input = read_file(folder.join(format!("{name}.input.xer")));
    let compat = parse(&read_file(folder.join(format!("{name}.compat-25.12.xer"))));
    // These cases are compared with the 25.12 release's own exports of the same inputs, so the run behaves as the 25.12 release whatever the file's
    // stamp says.
    sam_domain::compat_version::set_release_override(Some(sam_domain::compat_version::P25_12));
    let bench = imported(&input);
    bench.schedule(None);
    let sam = bench.xer(Mode::Calculated);
    (bench, sam, compat)
}

/// SAM's calculated TASK and TASKRSRC cells against the standard, over every case of a fixture folder.
fn compat_results_match(dir: &str) -> usize {
    let (mut compared, mut diffs) = (0, Vec::new());
    for name in compat_case_names(dir) {
        let (_, sam, compat) = compat_case(dir, &name);
        let (n, d) = compare_compat(&name, &sam, &compat, "TASK", &["task_code"], TASK_RESULTS);
        compared += n;
        diffs.extend(d);
        let (n, d) = compare_compat(&name, &sam, &compat, "TASKRSRC", &["task_id", "rsrc_id", "role_id"], ASSIGNMENT_RESULTS);
        compared += n;
        diffs.extend(d);
    }
    no_diffs(dir, diffs);
    compared
}

/// Export (inputs), import the written file into a new workspace and export again: the chosen columns of `table`
/// are the same in both files (SAM against itself across the round trip). Returns the number of rows.
fn table_survives_round_trip(bench: &Bench, table: &str, fields: &[&str]) -> usize {
    let first = bench.xer(Mode::Inputs);
    let back = imported(&first.bytes);
    let second = back.xer(Mode::Inputs);
    let (a, b) = (columns(&first.doc, table, fields), columns(&second.doc, table, fields));
    assert!(!a.is_empty(), "the first export has no {table} rows");
    assert_eq!(a, b, "{table}: the written file imports and exports as other rows");
    a.len()
}

fn original() -> XerDocument {
    parse(&read_file(PathBuf::from(RICH_XER)))
}

fn activity_ids(bench: &Bench) -> Vec<String> {
    shown(&bench.schedule(None)).into_keys().collect()
}

// ---------------------------------------------------------------------------------------------------------------
// XER: projects, resources, roles
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn integration_exchange_001() {
    let bench = Bench::rich();
    let scheduled = bench.schedule(None);
    bench.reopen(&scheduled);
    let (exported, back) = bench.xer_back();
    let wrote: Vec<String> = columns(&exported.doc, "TASK", &["task_code"]).into_iter().flatten().collect();
    let first: Vec<String> = columns(&original(), "TASK", &["task_code"]).into_iter().flatten().collect();
    assert_eq!(wrote, first, "the written file holds the activities the file had");
    assert_eq!(shown(&back.schedule(None)), shown(&scheduled), "the exported file imports and schedules to the same dates");
}

#[test]
fn integration_exchange_002() {
    let bench = Bench::rich();
    let rows = table_survives_round_trip(&bench, "RSRC", &["rsrc_short_name", "rsrc_name", "rsrc_type"]);
    assert_eq!(rows, rows_of(&original(), "RSRC").len(), "every resource of the file is written back");
    table_survives_round_trip(&bench, "RSRCRATE", &["cost_per_qty", "start_date", "max_qty_per_hr"]);
}

#[test]
fn integration_exchange_003() {
    let mut bench = imported(&role_xer(|_| {}));
    let source_bytes = role_xer(|_| {});
    admit(&mut bench, &source_bytes, role_map());
    let (exported, _) = resource_round_trip(&bench);
    assert_eq!(exported.rows("ROLES").len(), 2, "both roles are written");
    assert_eq!(exported.rows("ROLERATE").len(), 3, "the three dated role rates are written");
}

#[test]
fn integration_exchange_003_roles() {
    let source_bytes = role_xer(|_| {});
    let mut bench = imported(&source_bytes);
    let receipt = admit(&mut bench, &source_bytes, role_map());
    assert_eq!(receipt.project_id, "ROLE-COPY");
    let saved = bench.open();
    bench.reopen(&saved);
    let before = sorted_details(&saved);
    assert!(!before.is_empty(), "the reviewed copy holds the role and resource records");
    let (_, back) = resource_round_trip(&bench);
    assert_eq!(sorted_details(&back.open()), before);
    let roles = details(&saved).into_iter().filter(|r| matches!(r, Record::Role { .. })).count();
    assert!(roles >= 2, "both roles are in the copy, found {roles}");
}

#[test]
fn integration_exchange_003_role_only_assignment() {
    // The 25.12 release's own export of a project whose activities are assigned to a role only.
    let name = "dd-role-only-assignments-04";
    let (_, sam, compat) = compat_case("xer-tables-compat", name);
    let (n, diffs) = compare_compat(name, &sam, &compat, "TASKRSRC", &["task_id", "rsrc_id", "role_id"], ASSIGNMENT_RESULTS);
    assert!(n > 0, "the case holds no role assignment");
    no_diffs(name, diffs);
    assert!(sam.rows("TASKRSRC").iter().any(|r| r["rsrc_id"].is_empty() && !r["role_id"].is_empty()), "no role-only assignment is written");
}

#[test]
fn integration_exchange_003_role_hierarchy() {
    let source = role_xer(|x| set(x, "ROLES", "6", "parent_role_id", "5"));
    let mut bench = imported(&source);
    admit(&mut bench, &source, role_map());
    let (exported, _) = resource_round_trip(&bench);
    let foreman = exported.cell("ROLES", "role_short_name", "FOREMAN", "role_id");
    assert_eq!(exported.cell("ROLES", "role_short_name", "WELDER", "parent_role_id"), foreman, "the Welder stays under the Foreman");
    assert_eq!(exported.cell("ROLES", "role_short_name", "FOREMAN", "parent_role_id"), "");
}

#[test]
fn integration_exchange_003_role_prices() {
    let source = role_xer(|x| {
        for (field, value) in [("cost_per_qty2", "41.0000"), ("cost_per_qty3", "42.0000"), ("cost_per_qty4", "43.0000"), ("cost_per_qty5", "44.0000")] {
            set(x, "ROLERATE", "51", field, value);
        }
    });
    let mut bench = imported(&source);
    admit(&mut bench, &source, role_map());
    let (exported, _) = resource_round_trip(&bench);
    let mut prices: Vec<Vec<String>> = columns(&exported.doc, "ROLERATE", &["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"]);
    prices.iter_mut().for_each(|row| row.iter_mut().for_each(|c| *c = c.parse::<f64>().map(|v| format!("{v:.4}")).unwrap_or_default()));
    assert!(prices.contains(&vec!["40.0000".into(), "41.0000".into(), "42.0000".into(), "43.0000".into(), "44.0000".into()]), "the five price types of the Foreman's first rate: {prices:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// XML
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn integration_exchange_004() {
    let bench = Bench::rich();
    let scheduled = bench.schedule(None);
    let (path, back) = bench.xml_back();
    assert!(std::fs::metadata(&path).unwrap().len() > 0);
    assert_eq!(activity_ids(&back), shown(&scheduled).into_keys().collect::<Vec<_>>(), "the XML carries the same activities");
    let again = back.xml_text();
    assert!(again.contains("APIBusinessObjects"));
}

#[test]
fn integration_exchange_004_xml_task_profile() {
    let (bench, _) = xml_imported(&task_profile_xml(), "xml");
    let scheduled = bench.schedule(None);
    let dates = shown(&scheduled);
    // The dates the standard behaviour wrote in the file's FinishDate elements.
    assert!(dates["A1000"].1.starts_with("2026-11-10"), "A1000 finishes {:?}", dates["A1000"].1);
    assert!(dates["A1010"].1.starts_with("2026-11-13"), "A1010 finishes {:?}", dates["A1010"].1);
    bench.reopen(&scheduled);
    let (_, back) = bench.xml_back();
    assert_eq!(shown(&back.schedule(None)), dates, "the exported XML imports and schedules to the same dates");
}

#[test]
fn integration_exchange_004_xml_activity_profile() {
    let (bench, _) = xml_imported(&activity_profile_xml(), "xml");
    let scheduled = bench.schedule(None);
    bench.reopen(&scheduled);
    assert_eq!(activity(&scheduled, "A1010").id, "A1010", "A1010 imported");
    let text = bench.xml_text();
    for expected in ["Start to Start", "Finish On or Before", "<Status>Completed</Status>", "<Status>In Progress</Status>"] {
        assert!(text.contains(expected), "the exported XML lacks {expected}");
    }
    let (_, back) = bench.xml_back();
    assert_eq!(shown(&back.schedule(None)), shown(&scheduled));
}

#[test]
fn integration_exchange_004_xml_compat_writer() {
    let bench = Bench::native_network("XML-W");
    let scheduled = bench.schedule(None);
    let text = bench.xml_text();
    assert!(text.contains(sam_exchange::compat_xml::NAMESPACE), "the source namespace");
    assert_eq!(text.matches("<Activity>").count(), 4);
    assert_eq!(text.matches("<Relationship>").count(), 4);
    let (_, back) = bench.xml_back();
    assert_eq!(shown(&back.schedule(None)), shown(&scheduled), "a native project survives the XML round trip");
}

#[test]
fn integration_exchange_004_xml_resources() {
    let (bench, _) = xml_imported(&resources_xml(), "xml");
    let before = serde_json::to_value(&bench.open().document().resource_directory).unwrap();
    let text = bench.xml_text();
    assert_eq!(text.matches("<Resource>").count(), 2);
    assert_eq!(text.matches("<ResourceAssignment>").count(), 2);
    assert!(text.contains("<PlannedUnits>16"), "the Engineer's 16 hours");
    let (_, back) = bench.xml_back();
    assert_eq!(serde_json::to_value(&back.open().document().resource_directory).unwrap(), before, "the same resources after the round trip");
}

#[test]
fn integration_exchange_004_xml_zip_desktop() {
    let (bench, _) = xml_imported(&task_profile_xml(), "zip");
    let scheduled = bench.schedule(None);
    let (path, _report) = export_xml_to(&bench, "zip");
    let bytes = read_file(path.clone());
    assert!(bytes.starts_with(b"PK"), "the .zip export is an archive");
    let mut back = Bench::empty();
    let ids = back.import_xml(&path);
    back.id = ids[0].clone();
    assert_eq!(shown(&back.schedule(None)), shown(&scheduled), "the zipped XML imports to the same dates");
}

// ---------------------------------------------------------------------------------------------------------------
// Microsoft Project XML and MPX, SDEF
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn integration_exchange_005() {
    let bench = Bench::native_network("MSP-N");
    let scheduled = bench.schedule(None);
    let file = bench.fresh_path("export", "xml");
    bench.open().export_msp(&file).unwrap();
    let (back, _) = msp_imported(sam_exchange::msp_xml::Format::Xml, read_file(file));
    assert_eq!(shown(&back.schedule(None)).into_keys().count(), shown(&scheduled).len(), "the Microsoft Project file holds the same activities");
}

#[test]
fn integration_exchange_005_msp_xml_profile() {
    let (bench, preview) = msp_imported(sam_exchange::msp_xml::Format::Xml, mspdi());
    let _ = preview;
    let scheduled = bench.schedule(None);
    let dates = shown(&scheduled);
    assert!(dates.len() >= 3, "Dig, Pour and Topped out import: {:?}", dates.keys());
    bench.reopen(&scheduled);
    let file = bench.fresh_path("export", "xml");
    bench.open().export_msp(&file).unwrap();
    let (back, _) = msp_imported(sam_exchange::msp_xml::Format::Xml, read_file(file));
    // The exported file numbers its tasks in outline order (task UIDs are SAM's, as msp_compat.rs's header says), so the imported
    // Activity IDs follow the export's UIDs; the dates, per activity, are the same.
    let by_dates = |m: &BTreeMap<String, (String, String, String)>| { let mut v: Vec<_> = m.values().cloned().collect(); v.sort(); v };
    assert_eq!(by_dates(&shown(&back.schedule(None))), by_dates(&dates), "the exported file imports to the same dates");
}

#[test]
fn integration_exchange_006() {
    let bench = Bench::native_network("MPX-N");
    bench.schedule(None);
    let file = bench.fresh_path("export", "mpx");
    bench.open().export_mpx(&file, false).unwrap();
    let text = String::from_utf8_lossy(&read_file(file.clone())).into_owned();
    assert!(text.starts_with("MPX,"), "an MPX header");
    let (back, _) = msp_imported(sam_exchange::msp_xml::Format::Mpx, read_file(file));
    assert!(activity_ids(&back).len() >= 4);
}

#[test]
fn integration_exchange_006_mpx_reader() {
    let (bench, _) = msp_imported(sam_exchange::msp_xml::Format::Mpx, MPX.as_bytes().to_vec());
    let scheduled = bench.schedule(None);
    bench.reopen(&scheduled);
    let dates = shown(&scheduled);
    assert!(dates.len() >= 3, "Dig, Pour and Topped out: {:?}", dates.keys());
}

#[test]
fn integration_exchange_006_mpx_numeric_notes() {
    // The same project in three field-model spellings (names, numeric codes, both) reads as the same activities.
    let sets: Vec<Vec<String>> = [(true, false), (false, true), (true, true)].into_iter().map(|(names, codes)| {
        let (bench, _) = msp_imported(sam_exchange::msp_xml::Format::Mpx, x11_mpx(names, codes).into_bytes());
        activity_ids(&bench)
    }).collect();
    assert!(!sets[0].is_empty());
    assert_eq!(sets[0], sets[1], "numeric field codes read as the named fields");
    assert_eq!(sets[0], sets[2]);
}

#[test]
fn integration_exchange_009() {
    let (bench, _) = msp_imported(sam_exchange::msp_xml::Format::Sdef, sdef_file());
    let scheduled = bench.schedule(None);
    let dates = shown(&scheduled);
    assert_eq!(dates.keys().cloned().collect::<Vec<_>>(), ["A100", "A200", "A300"]);
    bench.reopen(&scheduled);
    let file = bench.fresh_path("export", "sdef");
    bench.open().export_sdef(&file).unwrap();
    let (back, _) = msp_imported(sam_exchange::msp_xml::Format::Sdef, read_file(file));
    assert_eq!(activity_ids(&back), dates.into_keys().collect::<Vec<_>>(), "the SDEF written imports as the same activities");
}

// ---------------------------------------------------------------------------------------------------------------
// XLSX, CPP, IPMDAR, UN/CEFACT
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn integration_exchange_007() {
    let bench = Bench::rich();
    bench.schedule(None);
    let source = imported(&serialize(native_xer()));
    let held = source.open();
    assert!(held.export_xlsx_bytes("2027-02-30", CURRENCY).is_err());
    assert!(held.export_xlsx_subjects_bytes(EXPORT_DATE, "usd").is_err());
    let (_, report) = held.export_xlsx_bytes(EXPORT_DATE, CURRENCY).unwrap();
    assert!(report.notes.iter().any(|note| note.contains("not used")));
    let (table_file, subject_file) = (bench.fresh_path("export", "xlsx"), bench.fresh_path("subjects", "xlsx"));
    let session = bench.open();
    let table_report = session.export_xlsx(&table_file, EXPORT_DATE, CURRENCY).unwrap();
    session.export_xlsx_subjects(&subject_file, EXPORT_DATE, CURRENCY).unwrap();
    assert_eq!(table_report.sha256, sam_domain::sha256(&read_file(table_file.clone())));
    let (previews, report) = sam_commands::xlsx_exchange::preview_workspace_xlsx(&read_file(table_file), context()).unwrap();
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0].document.input.project.id, RICH, "the workbook imports as the project it was written from");
    assert!(report.sheets.len() > 1);
    let (subject_previews, _) = sam_commands::xlsx_exchange::preview_workspace_xlsx(&read_file(subject_file), context()).unwrap();
    assert_eq!(subject_previews[0].document.input.activities.len(), previews[0].document.input.activities.len(), "both workbook styles hold the same activities");
}

fn summarized(bench: &Bench) -> Session {
    bench.schedule(None);
    let session = bench.open();
    let current = sam_commands::lan::ProjectRevision { revision: session.revision(), state: session.state().clone() };
    let mut summarized = sam_commands::summaries::stage(current, &serde_json::from_value(json!({
        "expected_revision": session.revision(), "changes": [{"command": "summarize"}]
    })).unwrap()).unwrap();
    summarized.save(&mut bench.write()).unwrap();
    summarized
}

fn cpp_template() -> sam_domain::cpp::Template {
    use sam_domain::cpp::{Field, Mapping};
    let mut template = sam_domain::cpp::Template::draft("2026-11-16".into());
    template.name = "Weekly CPP".into();
    template.parsid = "PARS-01".into();
    template.fields.insert(Field::Cam, Mapping::Constant { value: "Doe Jane".into() });
    // CPP needs every assignment's Element of Cost from a mapping; one constant covers the crew's labor assignments.
    template.fields.insert(Field::Eoc, Mapping::Constant { value: "labor".into() });
    template
}

/// The CPP package of a summarized project: the Preview writes nothing, a different approval is refused, the same
/// approval writes one create-only archive.
fn cpp_package(bench: &Bench, template: sam_domain::cpp::Template) -> sam_exchange::cpp::Report {
    let session = summarized(bench);
    let request = sam_commands::cpp_export::Request { expected_revision: session.revision(), baseline_id: None, template };
    let plan = session.plan_cpp(&request).unwrap_or_else(|e| panic!("CPP Preview: {e}"));
    let again = session.plan_cpp(&request).unwrap();
    assert_eq!(plan.preview.preview_sha256, again.preview.preview_sha256, "one Preview, one approval");
    let path = bench.fresh_path("cpp", "zip");
    assert!(plan.approved_bytes("different").is_err());
    assert!(!path.exists());
    let bytes = plan.approved_bytes(&plan.preview.preview_sha256).unwrap();
    sam_commands::cpp_export::publish(&path, bytes).unwrap();
    assert_eq!(sam_domain::sha256(&read_file(path.clone())), plan.preview.report.sha256, "the file is the Preview");
    assert!(sam_commands::cpp_export::publish(&path, b"replace").is_err(), "the export never replaces a file");
    let reopened = bench.open();
    assert_eq!(reopened.plan_cpp(&sam_commands::cpp_export::Request { expected_revision: reopened.revision(), baseline_id: None, template: request.template.clone() }).unwrap().preview.preview_sha256,
        plan.preview.preview_sha256, "a reopened project gives the same package");
    plan.preview.report.clone()
}

#[test]
fn integration_n21() {
    let bench = Bench::native_network("CPP-N");
    let report = cpp_package(&bench, cpp_template());
    assert_eq!(report.datasets.len(), 6, "the six CPP datasets");
    assert_eq!(report.datasets["DS04_schedule"], 4, "one row per activity");
    assert_eq!(report.datasets["DS05_schedule_logic"], 4, "one row per link");
}

#[test]
fn integration_n13() {
    let bench = Bench::native_crew("CPP-R");
    let report = cpp_package(&bench, cpp_template());
    assert_eq!(report.assignment_inputs, 3, "the three assignments are the input");
    assert!(report.assignment_groups <= report.assignment_inputs && report.assignment_groups == report.datasets["DS06_schedule_resources"]);
}

#[test]
fn integration_n27() {
    let bench = Bench::rich();
    // An imported project keeps its activity codes in its retained file (read at view time, typed on the first edit), so the
    // codes CPP can map are the ones the exporter itself offers for the project.
    // The WBS ID must have a value on every activity (CPP refuses an activity with none), and the rich project's activity codes
    // are not on every activity, so the full code path goes to the WBS justification, which may be empty.
    let candidates: Vec<String> = sam_exchange::cpp::candidates(bench.open().document()).unwrap().into_iter()
.filter_map(|c| match c.mapping { sam_domain::cpp::Mapping::ActivityCode { id, .. } => Some(id), _ => None }).collect();
    assert!(!candidates.is_empty(), "CAPDB-RICH-01 has an activity code");
    let template_for = |code: &String| {
        let mut template = cpp_template();
        template.fields.insert(sam_domain::cpp::Field::WbsId, sam_domain::cpp::Mapping::Constant { value: "1.1".into() });
        template.fields.insert(sam_domain::cpp::Field::JustificationWbs, sam_domain::cpp::Mapping::ActivityCode { id: code.clone(), full_path: true });
        template
    };
    let session = summarized(&bench);
    let code = candidates.iter().find(|code| {
        let request = sam_commands::cpp_export::Request { expected_revision: session.revision(), baseline_id: None, template: template_for(code) };
        session.plan_cpp(&request).is_ok()
    }).unwrap_or_else(|| {
        let request = sam_commands::cpp_export::Request { expected_revision: session.revision(), baseline_id: None, template: template_for(&candidates[0]) };
        panic!("no offered activity code maps the WBS ID: {candidates:?}: {:?}", session.plan_cpp(&request).err())
    });
    let template = template_for(code);
    let report = cpp_package(&bench, template);
    assert_eq!(report.code_path_mappings, 1, "the full code path is mapped");
}

/// The standard behaviour refuses an IPMDAR export without a Contractor ID Code, so every SPD export here names one.
fn spd_metadata() -> sam_exchange::ipmdar::Metadata {
    sam_exchange::ipmdar::Metadata { contractor_id_code: Some("123456789".into()), contractor_id_code_type: Some("DUNS".into()), ..Default::default() }
}

#[test]
fn integration_exchange_008() {
    let bench = Bench::rich();
    bench.schedule(None);
    let session = bench.open();
    let file = bench.fresh_path("spd", "zip");
    session.export_ipmdar_spd(&file, sam_exchange::ipmdar::Units::Days, &spd_metadata()).unwrap();
    sam_exchange::ipmdar::validate(&read_file(file)).unwrap_or_else(|e| panic!("the IPMDAR SPD does not validate: {e}"));
}

#[test]
fn integration_exchange_008_ipmdar_spd() {
    let bench = Bench::rich();
    bench.schedule(None);
    let session = bench.open();
    let mut shas = Vec::new();
    for units in [sam_exchange::ipmdar::Units::Days, sam_exchange::ipmdar::Units::Hours] {
        let file = bench.fresh_path("spd", "zip");
        let report = session.export_ipmdar_spd(&file, units, &spd_metadata()).unwrap();
        let bytes = read_file(file.clone());
        assert_eq!(report.sha256, sam_domain::sha256(&bytes));
        let summary = sam_exchange::ipmdar::validate(&bytes).unwrap_or_else(|e| panic!("SPD does not validate: {e}"));
        assert!(!summary.rows.is_empty());
        assert!(session.export_ipmdar_spd(&file, units, &spd_metadata()).is_err(), "the export never replaces a file");
        shas.push(report.sha256);
    }
    assert_ne!(shas[0], shas[1], "days and hours are different files");
    let again = bench.fresh_path("spd", "zip");
    assert_eq!(session.export_ipmdar_spd(&again, sam_exchange::ipmdar::Units::Days, &spd_metadata()).unwrap().sha256, shas[0], "the same schedule gives the same file");
}

#[test]
fn integration_exchange_008_ipmdar_cpd() {
    // The CPD is written from saved performance inputs (earned value) against a frozen baseline, so the project is one with a
    // priced resource assignment, a captured baseline and saved inputs (the earned-value contracts' fixture); the export
    // refuses a project with none ("No saved performance inputs"), and the standard behaviour refuses a file without a Contractor ID Code.
    let bench = Bench::native("ES-CPD");
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Task".into(), wbs: "ROOT".into(), duration_hours: 8 },
        cmd(json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"1","remaining_units_hours":"1"})),
        cmd(json!({"command":"set_resource_price","resource_id":"R","price":{"currency": CURRENCY, "amount": "0.01"}})),
    ]);
    bench.schedule(None);
    let captured = bench.commit(|s| s.capture_baseline("Frozen").map(|_| ()));
    let baseline = captured.state().baselines.keys().next().cloned().expect("the Frozen baseline is captured");
    // The baseline is captured Not Started (a baseline with progress has no planned value); A then starts and holds an actual cost.
    bench.apply_all(vec![
        // The CPD needs an actual cost as well (budget, planned value, earned value and actual cost make a complete set), and a
        // Not Started activity holds none: A has started.
        cmd(json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":NATIVE_START,"actual_finish":null,"remaining_duration_hours":4,"assignments":[{"resource_id":"R","actual_units_hours":"0","remaining_units_hours":"1"}]})),
        cmd(json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"currency": CURRENCY, "amount": "0.005"}})),
    ]);
    bench.apply(cmd(json!({"command":"project_details","name":"Endsuite native project","planned_start":NATIVE_START,"data_date":"2027-01-04 12:00"})));
    let request: sam_domain::earned_value::EarnedValueRequest = serde_json::from_value(json!({"baseline_id":baseline,"expected_revision":bench.head(),"data_date":"2027-01-04 12:00","performance":[{"activity_id":"A","percent":"50"}]})).unwrap();
    bench.commit(|s| s.stage_performance_inputs(&request, false));
    let session = bench.open();
    let file = bench.fresh_path("cpd", "zip");
    let report = session.export_ipmdar_cpd(&file, &spd_metadata()).unwrap_or_else(|e| {
        let earned = session.saved_earned_value().map(|r| serde_json::to_string(&r.rows).unwrap()).unwrap_or_else(|e| e);
        let planned = session.saved_earned_value().ok().and_then(|r| session.planned_value(&sam_domain::planned_value::PlannedValueRequest {
            baseline_id: r.baseline_id.clone(), expected_revision: session.revision(), data_date: r.request.data_date.clone() }).ok())
.map(|p| serde_json::to_string(&p.rows).unwrap()).unwrap_or_default();
        panic!("IPMDAR CPD export: {e}; earned rows {earned}; planned rows {planned}")
    });
    let bytes = read_file(file);
    let _ = report;
    let summary = sam_exchange::ipmdar_cpd::validate(&bytes).unwrap_or_else(|e| panic!("CPD does not validate: {e}"));
    assert!(!summary.rows.is_empty());
}

#[test]
fn integration_exchange_010() {
    let bench = Bench::rich();
    bench.schedule(None);
    let session = bench.open();
    let file = bench.fresh_path("uncefact", "xml");
    session.export_uncefact(&file, &Default::default(), &sam_commands::uncefact_exchange::now_stamp().unwrap()).unwrap();
    let bytes = read_file(file.clone());
    // The 25.12 release's layout: a CostSchedule with its CostScheduleReportDocument, not SAM's earlier
    // urn:sam-scheduler namespace that `uncefact::validate` checks.
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("<rsm:CostSchedule ") && text.contains("urn:un:unece:uncefact:data:standard:CostSchedule:3"), "The standard CostSchedule root");
    assert!(text.contains("<rsm:CostScheduleReportDocument>"), "the report document");
    assert!(session.export_uncefact(&file, &Default::default(), "2026-11-23T10:00:00Z").is_err(), "the export never replaces a file");
    assert_eq!(read_file(file), bytes);
}


// ---------------------------------------------------------------------------------------------------------------
// XER: unsupported records, precision, layout, versions
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn integration_exchange_012() {
    let bench = Bench::rich();
    let wrote = bench.xer(Mode::Inputs);
    let had = original();
    let missing: Vec<String> = had.tables.iter().filter(|t| !t.rows.is_empty() && !wrote.has_table(&t.name)).map(|t| t.name.clone()).collect();
    assert!(missing.is_empty(), "tables of the original file that the write-back dropped: {missing:?}");
    let source = bench.fresh_path("source", "xer");
    bench.open().export_original_xer(&source).unwrap();
    assert_eq!(read_file(source), read_file(PathBuf::from(RICH_XER)), "the unchanged original is written byte for byte");
}

#[test]
fn integration_exchange_012_xer_unchanged_records() {
    let bench = Bench::rich();
    let before = bench.fresh_path("names", "xer");
    bench.open().export_xer_names(&before).unwrap();
    assert_eq!(read_file(before.clone()), read_file(PathBuf::from(RICH_XER)), "with no edit the names export is the original file");
    let saved = bench.apply(rename(&bench.open(), RICH_IN_PROGRESS, "Renamed in the workflow"));
    bench.reopen(&saved);
    let after = bench.fresh_path("names", "xer");
    bench.open().export_xer_names(&after).unwrap();
    let changed = changed_lines(&read_file(before), &read_file(after));
    assert_eq!(changed.len(), 1, "exactly the renamed activity's record changes: {changed:?}");
    assert!(changed[0].1.contains("Renamed in the workflow"));
}

#[test]
fn integration_exchange_012_xer_codes_accounts() {
    let bench = Bench::rich();
    let wrote = bench.xer(Mode::Inputs);
    let had = original();
    for table in ["ACTVTYPE", "ACTVCODE", "TASKACTV", "ACCOUNT", "TASKRSRC"] {
        assert_eq!(wrote.rows(table).len(), rows_of(&had, table).len(), "{table} rows written");
    }
    table_survives_round_trip(&bench, "ACTVCODE", &["short_name", "actv_code_name"]);
}

#[test]
fn integration_exchange_013() {
    let bench = Bench::rich();
    let wrote = bench.xer(Mode::Inputs);
    let had = original();
    let (n, diffs) = compare_compat("CAPDB-RICH-01", &wrote, &had, "TASK", &["task_code"],
        &["target_drtn_hr_cnt", "remain_drtn_hr_cnt", "act_start_date", "act_end_date", "cstr_date", "cstr_type"]);
    assert!(n > 0);
    no_diffs("the written hours and dates are the file's", diffs);
}

#[test]
fn integration_exchange_013_xer_precision() {
    let name = "x12-full-precision-hours-01";
    let (_, sam, compat) = compat_case("xer-compat-layout", name);
    let (n, diffs) = compare_compat(name, &sam, &compat, "TASK", &["task_code"], &["target_drtn_hr_cnt", "remain_drtn_hr_cnt", "act_work_qty", "remain_work_qty", "target_work_qty", "total_float_hr_cnt"]);
    assert!(n > 0);
    no_diffs(name, diffs);
    let (n, diffs) = compare_compat(name, &sam, &compat, "TASKRSRC", &["task_id", "rsrc_id", "role_id"], &["target_qty", "remain_qty", "act_reg_qty"]);
    // The captured file has no assignments (no TASKRSRC table), so there is nothing to compare for them.
    assert!(n > 0 || compat.table("TASKRSRC").is_err());
    no_diffs(name, diffs);
}

#[test]
fn integration_exchange_013_xer_compat_layout() {
    let mut diffs = Vec::new();
    for name in compat_case_names("xer-compat-layout") {
        let (_, sam, compat) = compat_case("xer-compat-layout", &name);
        for table in ["TASK", "TASKRSRC", "PROJECT", "CALENDAR"] {
            let theirs = compat.table(table).map(|t| t.fields.clone()).unwrap_or_default();
            let mine = sam.doc.table(table).map(|t| t.fields.clone()).unwrap_or_default();
            if theirs != mine {
                diffs.push(format!("{name} {table}: columns differ (SAM {} columns, the standard behaviour {})", mine.len(), theirs.len()));
            }
        }
        diffs.extend(compare_compat(&name, &sam, &compat, "TASK", &["task_code"], TASK_RESULTS).1);
    }
    no_diffs("xer-compat-layout", diffs);
}

#[test]
fn integration_exchange_013_xer_tables_compat() {
    let compared = compat_results_match("xer-tables-compat");
    assert!(compared > 0);
    let mut diffs = Vec::new();
    for name in compat_case_names("xer-tables-compat") {
        let (_, sam, compat) = compat_case("xer-tables-compat", &name);
        for table in &compat.tables {
            if let Ok(mine) = sam.doc.table(&table.name) {
                if mine.fields != table.fields {
                    let (extra, missing): (Vec<_>, Vec<_>) = (mine.fields.iter().filter(|f| !table.fields.contains(f)).collect(), table.fields.iter().filter(|f| !mine.fields.contains(f)).collect());
                    diffs.push(format!("{name} {}: columns differ (SAM only {extra:?}, the standard behaviour only {missing:?}, SAM {} the standard behaviour {})", table.name, mine.fields.len(), table.fields.len()));
                }
            }
        }
    }
    no_diffs("table columns", diffs);
}


#[test]
fn integration_exchange_013_xml_precision() {
    // Half an hour is written exactly as expected, and survives import, export and import.
    let text = in_activity(&task_profile_xml(), 0, "<PlannedDuration>16</PlannedDuration>", "<PlannedDuration>16.5</PlannedDuration>");
    let text = in_activity(&text, 0, "<RemainingDuration>16</RemainingDuration>", "<RemainingDuration>16.5</RemainingDuration>");
    let (bench, _) = xml_imported(&text, "xml");
    assert!(bench.xml_text().contains("<PlannedDuration>16.5</PlannedDuration>"), "16.5 hours is written as the standard behaviour writes it");
    let (_, back) = bench.xml_back();
    assert!(back.xml_text().contains("<PlannedDuration>16.5</PlannedDuration>"));
    // A duration in another spelling is refused in words, not read as something else.
    let bad = in_activity(&task_profile_xml(), 0, "<PlannedDuration>16</PlannedDuration>", "<PlannedDuration>16 hours</PlannedDuration>");
    let bench = Bench::empty();
    let path = put(&bench, "bad", "xml", bad.as_bytes());
    let error = sam_commands::xml_exchange::import_check(&path, context()).err().expect("an unusual duration spelling was admitted");
    assert!(!error.trim().is_empty());
}

#[test]
fn integration_exchange_014() {
    let bench = Bench::rich();
    let scheduled = bench.schedule(None);
    let (_, back) = bench.xer_back();
    let edited = back.apply(rename(&back.open(), RICH_NOT_STARTED, "Edited after the round trip"));
    back.reopen(&edited);
    let rescheduled = back.schedule(None);
    assert_eq!(shown(&rescheduled), shown(&scheduled), "a rename does not move a date");
    let (exported, again) = back.xer_back();
    assert_eq!(exported.task(RICH_NOT_STARTED)["task_name"], "Edited after the round trip");
    assert_eq!(shown(&again.schedule(None)), shown(&rescheduled));
}

#[test]
fn integration_exchange_xer_external_links() {
    let mut bench = Bench::empty();
    let path = put(&bench, "ext", "xer", &ext_links(false));
    let ids = bench.import_xer(&path);
    assert_eq!(ids, ["QC-ext-links"], "only the project the file carries in full imports");
    bench.id = ids[0].clone();
    let scheduled = bench.schedule(None);
    bench.reopen(&scheduled);
    let exported = bench.xer(Mode::Calculated);
    let external: Vec<_> = exported.rows("TASK").into_iter()
.filter(|r| !r.get("external_early_start_date").map(String::as_str).unwrap_or("").is_empty() || !r.get("external_late_end_date").map(String::as_str).unwrap_or("").is_empty())
.map(|r| r["task_code"].clone()).collect();
    assert!(!external.is_empty(), "no External Early Start or External Late Finish is written");
}

#[test]
fn integration_exchange_001_linked_admission() {
    let mut bench = Bench::empty();
    let path = put(&bench, "both", "xer", &ext_links(true));
    let ids = bench.import_xer(&path);
    assert_eq!(ids.len(), 2, "both full projects import: {ids:?}");
    bench.id = ids[0].clone();
    let exported = bench.xer(Mode::Inputs);
    let cross = exported.rows("TASKPRED").into_iter().filter(|r| r["proj_id"] != r["pred_proj_id"]).count();
    assert!(cross >= 1, "the cross-project link is written");
}

#[test]
fn integration_exchange_002_hourly_labor() {
    let source = role_xer(|_| {});
    let mut bench = imported(&source);
    admit(&mut bench, &source, role_map());
    let (exported, _) = resource_round_trip(&bench);
    let crew = exported.row("RSRC", "rsrc_short_name", "CREW");
    assert_eq!(crew["rsrc_type"], "RT_Labor");
    let prices: Vec<f64> = exported.rows("RSRCRATE").iter().filter(|r| r["rsrc_id"] == crew["rsrc_id"]).filter_map(|r| r["cost_per_qty"].parse().ok()).collect();
    assert!(prices.iter().any(|p| (p - 10.0).abs() < 1e-9), "the Crew's 10 an hour is written: {prices:?}");
}

#[test]
fn integration_exchange_002_rates_material() {
    // Material and Nonlabor against the standard export.
    let name = "cov-rs-nonlabor-material-01";
    let (_, sam, compat) = compat_case("xer-tables-compat", name);
    let (n, diffs) = compare_compat(name, &sam, &compat, "RSRC", &["rsrc_short_name"], &["rsrc_type", "unit_id", "rsrc_name"]);
    assert!(n > 0);
    no_diffs(name, diffs);
    no_diffs(name, compare_compat(name, &sam, &compat, "TASKRSRC", &["task_id", "rsrc_id", "role_id"], ASSIGNMENT_RESULTS).1);
    // Several effective-dated rates through the reviewed copy.
    let source = role_xer(|_| {});
    let mut bench = imported(&source);
    admit(&mut bench, &source, role_map());
    let (exported, _) = resource_round_trip(&bench);
    assert_eq!(exported.rows("ROLERATE").len(), 3, "the Foreman's two dated rates and the Welder's one");
}

#[test]
fn integration_exchange_002_resource_export() {
    let bench = Bench::native_crew("RES-X");
    bench.apply(cmd(json!({"command":"set_resource_price","resource_id":"R","price":{"currency": CURRENCY, "amount": "40"}})));
    bench.schedule(None);
    let exported = bench.xer(Mode::Inputs);
    assert_eq!(exported.rows("RSRC").len(), 1);
    let rate: f64 = exported.only("RSRCRATE")["cost_per_qty"].parse().unwrap();
    assert!((rate - 40.0).abs() < 1e-9, "the price is written: {rate}");
    assert_eq!(exported.rows("TASKRSRC").len(), 3, "three assignments");
    let rows = table_survives_round_trip(&bench, "TASKRSRC", &["target_qty", "remain_qty"]);
    assert_eq!(rows, 3);
}

#[test]
fn integration_exchange_002_curve_export() {
    // The 25.12 release's own export of a project with catalog and per-assignment curves.
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("exchange").join("tests").join("fixtures").join("xchgacct").join("xv-curves.compat-25.12.xer");
    let bytes = read_file(file);
    let compat = parse(&bytes);
    let bench = imported(&bytes);
    let wrote = bench.xer(Mode::Inputs);
    assert!(!rows_of(&compat, "RSRCCURVDATA").is_empty(), "the capture holds curves");
    assert_eq!(columns(&wrote.doc, "RSRCCURVDATA", &["curv_name"]), columns(&compat, "RSRCCURVDATA", &["curv_name"]), "the curve catalog");
    assert_eq!(columns(&wrote.doc, "TASKRSRC", &["curv_id"]).len(), rows_of(&compat, "TASKRSRC").len());
}

#[test]
fn integration_exchange_002_curve_admission() {
    let bytes = read_file(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("exchange").join("tests").join("fixtures").join("xchgacct").join("xv-curves.compat-25.12.xer"));
    let mut bench = imported(&bytes);
    let exported = bench.xer(Mode::Inputs);
    // The reviewed copy is bound to the exact retained file (its checksum is the file's), which is the file imported: an export of
    // it carries the export day in its header and so is another file.
    let mapping = map_for_written(&parse(&bytes), "CURVE-COPY");
    let receipt = admit(&mut bench, &bytes, mapping);
    assert_eq!(receipt.project_id, "CURVE-COPY");
    let saved = bench.open();
    bench.reopen(&saved);
    let (again, _) = resource_round_trip(&bench);
    assert_eq!(columns(&again.doc, "RSRCCURVDATA", &["curv_name"]), columns(&exported.doc, "RSRCCURVDATA", &["curv_name"]), "the admitted curves are written back");
}

#[test]
fn integration_exchange_002_resource_calendar_export() {
    let bench = Bench::native_crew("RES-CAL");
    bench.schedule(None);
    let exported = bench.xer(Mode::Inputs);
    let resource_calendar = exported.only("RSRC")["clndr_id"].clone();
    assert!(!resource_calendar.is_empty(), "the resource's calendar is written");
    let calendar = exported.row("CALENDAR", "clndr_id", &resource_calendar);
    assert!(!calendar["clndr_data"].is_empty());
    table_survives_round_trip(&bench, "CALENDAR", &["clndr_name", "day_hr_cnt", "week_hr_cnt"]);
}

// ---------------------------------------------------------------------------------------------------------------
// Batch, Send Project, wizard, XER write, ZIP, actions, calculated, versions
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn integration_exchange_015() {
    let bench = Bench::empty();
    let folder = bench.dir.path().to_path_buf();
    std::fs::copy(RICH_XER, folder.join("in.xer")).unwrap();
    let context = r#"{"automatic_scheduling":false,"level_during_scheduling":false,"recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true}"#;
    let config = format!(r#"{{"schema":"sam_xer_batch_v1","workspace":"batch.db","jobs":[
        {{"action":"import-xer","id":"in","file":"in.xer","encoding":"windows1252","context":{context}}},
        {{"action":"export-xer","id":"out","project":"{RICH}","route":"inputs","export_date":"{EXPORT_DATE}","currency":"{CURRENCY}","file":"out.xer"}}]}}"#);
    let parsed = sam_commands::xer_batch::parse(config.as_bytes()).unwrap();
    let mut store = Workspace::create(&folder.join("batch.db")).unwrap();
    let report = sam_commands::xer_batch::run(&parsed, config.as_bytes(), &folder, &mut store);
    assert_eq!((report.succeeded, report.failed, report.skipped, report.exit_code), (2, 0, 0, 0));
    drop(store);
    let approved = report.jobs[1].export_preview_sha256.clone().expect("the export job gives its approval");
    assert!(!folder.join("out.xer").exists(), "without the approval nothing is written");
    // The second run is the export alone with its approval: the import job again would be refused, as File > Import is, because the
    // workspace already holds the project ("Choose Replace Project or Exclude from import").
    let commit = format!(r#"{{"schema":"sam_xer_batch_v1","workspace":"batch.db","jobs":[
        {{"action":"export-xer","id":"out","project":"{RICH}","route":"inputs","export_date":"{EXPORT_DATE}","currency":"{CURRENCY}","file":"out.xer","preview_sha256":"{approved}"}}]}}"#);
    let parsed = sam_commands::xer_batch::parse(commit.as_bytes()).unwrap();
    let mut store = Workspace::open(&folder.join("batch.db")).unwrap();
    let committed = sam_commands::xer_batch::run(&parsed, commit.as_bytes(), &folder, &mut store);
    assert_eq!(committed.failed, 0, "{:?}", committed.jobs.iter().map(|j| j.error.clone()).collect::<Vec<_>>());
    // The unattended export is the file File > Export writes for the same project.
    let mut menu = Bench::empty();
    menu.import_xer(Path::new(RICH_XER));
    menu.id = RICH.into();
    let by_menu = menu.xer(Mode::Inputs);
    assert_eq!(columns(&parse(&read_file(folder.join("out.xer"))), "TASK", &["task_code", "target_drtn_hr_cnt"]), columns(&by_menu.doc, "TASK", &["task_code", "target_drtn_hr_cnt"]));
}

#[test]
fn integration_exchange_016() {
    let bench = Bench::rich();
    let session = bench.open();
    assert!(sam_commands::send_project::check_recipient("not an address").is_err());
    sam_commands::send_project::check_recipient("planner@example.com").unwrap();
    let draft = sam_commands::send_project::build(&session, "planner@example.com", Some(EXPORT_DATE), Some(CURRENCY)).unwrap();
    assert!(draft.attachment_name.ends_with(".xer"), "{}", draft.attachment_name);
    assert!(String::from_utf8_lossy(&draft.eml).contains("planner@example.com"));
    assert!(!draft.subject.is_empty());
    let before = bench.fingerprint();
    let folder = bench.dir.path().join("drafts");
    std::fs::create_dir_all(&folder).unwrap();
    let file = sam_commands::send_project::write_draft(&folder, RICH, &draft).unwrap();
    assert!(file.exists(), "the unsent draft is a file");
    assert_eq!(bench.fingerprint(), before, "drafting a message writes nothing to the workspace");
    assert_eq!(draft.attachment_sha256, sam_domain::sha256(&bench.xer_auto().bytes), "the attachment is the XER File > Export writes");
}


#[test]
fn integration_exchange_001_xer_write_progress_constraints_calendars() {
    let bench = Bench::rich();
    let wrote = bench.xer(Mode::Inputs);
    let had = original();
    let (n, diffs) = compare_compat("CAPDB-RICH-01", &wrote, &had, "TASK", &["task_code"],
        &["status_code", "act_start_date", "act_end_date", "cstr_type", "cstr_date", "cstr_type2", "cstr_date2", "phys_complete_pct", "complete_pct_type"]);
    assert!(n > 0);
    no_diffs("progress and constraints", diffs);
    assert_eq!(columns(&wrote.doc, "CALENDAR", &["clndr_name"]), columns(&had, "CALENDAR", &["clndr_name"]), "every calendar is written");
}

#[test]
fn integration_exchange_001_xer_zip() {
    let plain = Bench::rich();
    let bytes = read_file(PathBuf::from(RICH_XER));
    let packed = sam_exchange::xer_zip::pack("capdb.xer", &bytes).unwrap();
    assert!(sam_exchange::xer_zip::is_zip(&packed));
    let mut zipped = Bench::empty();
    let path = put(&zipped, "import", "zip", &packed);
    let ids = zipped.import_xer(&path);
    assert!(ids.iter().any(|id| id == RICH));
    zipped.id = RICH.into();
    assert_eq!(shown(&zipped.schedule(None)), shown(&plain.schedule(None)), "a zipped file imports as the plain one does");
}

#[test]
fn integration_exchange_001_xer_import_actions() {
    let source = serialize(native_xer());
    let bench = imported(&source);
    let file = put(&bench, "again", "xer", &source);
    let choose = |action: ImportAction| BTreeMap::from([(bench.id.clone(), action)]);
    let before = bench.fingerprint();
    assert!(import_with(&bench, &file, &BTreeMap::new()).is_err(), "a stored project with no choice is refused");
    assert_eq!(bench.fingerprint(), before, "a refusal writes nothing");
    let excluded = import_with(&bench, &file, &choose(ImportAction::Exclude)).unwrap_or_default();
    assert!(excluded.is_empty(), "an excluded project is not imported");
    assert_eq!(bench.fingerprint(), before, "Exclude writes nothing");
    assert_eq!(import_with(&bench, &file, &choose(ImportAction::Replace)).unwrap(), [bench.id.clone()]);
    assert_eq!(bench.head(), 2, "Replace Project saves the next revision");
    assert_eq!(bench.read().history(&bench.id).unwrap(), vec![2, 1], "the earlier revision is kept");
    // Create New Project over a stored project adds a copy under the next free ID; the stored project is untouched.
    let copy = format!("{}-1", bench.id);
    assert_eq!(import_with(&bench, &file, &choose(ImportAction::CreateNew)).unwrap(), [copy.clone()]);
    assert_eq!(bench.head(), 2, "the stored project keeps its revision");
    assert_eq!(bench.read().history(&copy).unwrap(), vec![1], "the copy is revision 1 of its own project");
}

#[test]
fn integration_exchange_001_calculated_planned_dates() {
    assert!(calcfix_receipts("planned-dates-calcfix") > 0);
}

#[test]
fn integration_exchange_001_calculated_assignment_costs() {
    assert!(calcfix_receipts("assignment-costs-calcfix") > 0);
}

#[test]
fn integration_exchange_compat_versions() {
    // The standard exports of one project in every release (xer-versions/xv-roles2) against SAM's export for each.
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("exchange").join("tests").join("fixtures").join("xer-versions").join("xv-roles2");
    let bench = imported(&read_file(folder.join("v2512.xer")));
    let session = bench.open();
    let mut diffs = Vec::new();
    for (file, version) in [("v50", "5.0"), ("v60", "6.0"), ("v61", "6.1"), ("v62", "6.2"), ("v70", "7.0"), ("v80", "8.0"), ("v81", "8.1"), ("v82", "8.2"), ("v151", "15.1"), ("v152", "15.2")] {
        let compat = parse(&read_file(folder.join(format!("{file}.xer"))));
        let path = bench.fresh_path(file, "xer");
        let preview = session.preview_xer_export_version(&path, EXPORT_DATE, CURRENCY, None, Mode::Inputs, version).unwrap_or_else(|e| panic!("{version}: {e}"));
        session.commit_xer_export_version(&path, EXPORT_DATE, CURRENCY, None, Mode::Inputs, version, &preview.approval_sha256).unwrap_or_else(|e| panic!("{version}: {e}"));
        let mine = parse(&read_file(path));
        if mine.header.get(1) != compat.header.get(1) {
            diffs.push(format!("{version}: header version {:?}, the standard behaviour {:?}", mine.header.get(1), compat.header.get(1)));
        }
        let (a, b): (Vec<&str>, Vec<&str>) = (mine.tables.iter().map(|t| t.name.as_str()).collect(), compat.tables.iter().map(|t| t.name.as_str()).collect());
        for name in &b {
            if !a.contains(name) && !rows_of(&compat, name).is_empty() {
                diffs.push(format!("{version}: SAM writes no {name} table"));
            }
        }
        for table in ["ROLES", "RSRC", "TASK"] {
            let (m, p) = (mine.table(table).map(|t| t.fields.clone()).unwrap_or_default(), compat.table(table).map(|t| t.fields.clone()).unwrap_or_default());
            if m != p {
                diffs.push(format!("{version} {table}: columns differ"));
            }
        }
    }
    no_diffs("release versions", diffs);
}

