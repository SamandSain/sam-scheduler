//! input is the case's own input pinned by SHA-256, the values are those of 25.12 release export named by compat_export_sha256).
//! - Multiple float paths break ties in the standard documented order (the standard Cloud help, "Multiple Float Paths Overview"):
//!   Free Float by the activity's free float, the later early finish, the earlier early start, then the Activity ID;
//!   Total Float by the activity's total float, its free float, the later early finish, the later early start (the 25.12 release,
//!   a reference case path 1), then the Activity ID.
//! - A not started task whose remaining duration comes from its Expected Finish keeps that finish against a Finish On or
//!   After date (pub-compat-mcp-flt-type-start X1).
//! - Two global calendars of one name in one file: the later one takes the first one's data under Keep Existing
//!.
use sam_exchange::project_import::{self, GlobalData};
use sam_exchange::{TextEncoding, XerDocument};
use serde_json::Value;
use std::collections::BTreeMap;

fn dir() -> String {
    format!("{}/tests/fixtures/calc7", env!("CARGO_MANIFEST_DIR"))
}

fn expected(name: &str) -> Value {
    let all: Value = serde_json::from_slice(&std::fs::read(format!("{}/expected.json", dir())).unwrap()).unwrap();
    all[name].clone()
}

fn context() -> project_import::ImportContext {
    serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap()
}

fn input(name: &str, e: &Value) -> Vec<u8> {
    // An entry may name a fixture already in the tree (relative to tests/fixtures) instead of its own copy.
    let path = match e["fixture"].as_str() {
        Some(shared) => format!("{}/tests/fixtures/{shared}", env!("CARGO_MANIFEST_DIR")),
        None => format!("{}/{name}.xer", dir()),
    };
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), e["input_sha256"].as_str().unwrap(), "{name} input pin");
    bytes
}

fn same(name: &str, key: &str, field: &str, sam: &str, compat: &str) {
    let numeric = ["_hr_cnt", "_qty", "_per_hr"].iter().any(|s| field.ends_with(s));
    match (numeric, sam.parse::<f64>(), compat.parse::<f64>()) {
        (true, Ok(a), Ok(b)) => assert!((a - b).abs() < 1e-9, "{name} {key} {field}: SAM {sam}, the standard behaviour {compat}"),
        _ => assert_eq!(sam, compat, "{name} {key} {field}"),
    }
}

/// One project: import, Schedule, the calculated XER export, every expected TASK field.
fn check_single(name: &str) {
    let e = expected(name);
    let bytes = input(name, &e);
    let globals = GlobalData::compat_new_database();
    let _scope = project_import::enter_global_data(&globals);
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context()).unwrap();
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let calc = session.state().calculation.as_ref().unwrap();
    let export = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap();
    let (xer, _) = XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap();
    let rows = |table: &str| -> Vec<BTreeMap<String, String>> {
        xer.table(table).map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()).unwrap_or_default()
    };
    let tasks = rows("TASK");
    let codes: BTreeMap<String, String> = tasks.iter().map(|r| (r["task_id"].clone(), r["task_code"].clone())).collect();
    let resources: BTreeMap<String, String> = rows("RSRC").iter().map(|r| (r["rsrc_id"].clone(), r["rsrc_short_name"].clone())).collect();
    let mut keyed: BTreeMap<(&str, String), BTreeMap<String, String>> = BTreeMap::new();
    for r in tasks {
        keyed.insert(("TASK", r["task_code"].clone()), r);
    }
    for r in rows("TASKRSRC") {
        let key = format!("{}|{}", codes.get(&r["task_id"]).cloned().unwrap_or_default(), resources.get(&r["rsrc_id"]).cloned().unwrap_or_default());
        keyed.insert(("TASKRSRC", key), r);
    }
    let mut compared = 0;
    for (table, table_rows) in e["tables"].as_object().unwrap() {
        for (key, fields) in table_rows.as_object().unwrap() {
            let row = keyed.get(&(table.as_str(), key.clone())).unwrap_or_else(|| panic!("{name} {table} {key}"));
            for (field, value) in fields.as_object().unwrap() {
                same(name, key, field, row.get(field).map(String::as_str).unwrap_or(""), value.as_str().unwrap());
                compared += 1;
            }
        }
    }
    assert!(compared > 0, "{name}");
}

fn check_group(name: &str) {
    let e = expected(name);
    let bytes = input(name, &e);
    let file = std::env::temp_dir().join(format!("calc7-{name}-{}.xer", std::process::id()));
    std::fs::write(&file, &bytes).unwrap();
    let globals = GlobalData::compat_new_database();
    let previews = project_import::with_global_data(&globals, || sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context())).unwrap();
    std::fs::remove_file(&file).ok();
    let mut sessions: Vec<sam_commands::Session> = previews.into_iter().map(|p| sam_commands::Session::new(p.document).unwrap()).collect();
    let source = sessions[0].document().input.project.id.clone();
    {
        let mut members: Vec<&mut sam_commands::Session> = sessions.iter_mut().collect();
        sam_commands::project_group::schedule_reviewed(&mut members, &source, None).unwrap();
    }
    let mut compared = 0;
    for (key, fields) in e["tables"]["TASK"].as_object().unwrap() {
        let (project, code) = key.split_once('/').unwrap();
        let session = sessions.iter().find(|s| s.document().input.project.id == project).unwrap_or_else(|| panic!("{name} project {project}"));
        let calc = session.state().calculation.as_ref().unwrap();
        let activity = calc.activities.iter().find(|a| a.key.activity == code).unwrap_or_else(|| panic!("{name} {key}"));
        for (field, value) in fields.as_object().unwrap() {
            same(name, key, field, activity.values.get(field).map(String::as_str).unwrap_or(""), value.as_str().unwrap());
            compared += 1;
        }
    }
    assert!(compared > 0, "{name}");
}

/// Total Float paths: path 1 runs through A1130, not A1090 (equal total float, free float and early finish; the later
/// early start), path 2 is A1080-A1090 (the later early finish), path 3 A1060-A1070-A1140.
#[test]
fn total_float_paths_break_ties_by_the_later_early_finish_then_the_later_start() {
    check_single("float_paths_total_float_max3");
}

/// Free Float paths: A1090 and A1130 both reach A1010 with 48 h of relationship free float, the same free float and early
/// finish; A1130 starts earlier, so its chain A1120-A1130 is path 5 and A1080-A1090 path 6.
#[test]
fn free_float_paths_break_ties_by_the_earlier_early_start() {
    check_single("float_paths_free_float_ten");
}

/// Total Float paths at equal total float (48 h): A1040 (free float 0) before A1090 (free float 48 h, later early finish),
/// so A1040-A1050 is path 6 and A1090 path 7.
#[test]
fn total_float_paths_break_ties_by_free_float_before_the_early_finish() {
    check_single("float_paths_total_float_ties");
}

/// X1 (Finish On or After 2026-03-16 17:00, Expected Finish 03-12 17:00, Use Expected Finish Dates): early 03-05 08:00 to
/// 03-12 17:00, total float 72 h (pub-compat-mcp-flt-type-start).
#[test]
fn expected_finish_placement_stands_against_a_later_finish_on_or_after() {
    check_single("expected_finish_finish_on_or_after");
}

/// Project B's calendar (ID 40100, holidays 2027-03-16 and 04-30) has the name of project A's (ID 100): The standard behaviour schedules B on
/// A's calendar data, so B's late dates do not skip 03-16 and its early dates do not skip 03-24
///.
#[test]
fn a_later_global_calendar_of_the_same_name_takes_the_first_ones_data() {
    check_group("same_name_calendars_01");
    check_group("same_name_calendars_02");
}

/// Front Loaded curve on In Progress activities (Duration % Complete 66.67 and 85.71): actual units 9.2 and 25.2,
/// remaining 2.8, Units/Time 0.35, the activities' labor units following.
#[test]
fn a_resource_curve_sets_in_progress_units_by_duration_percent_complete() {
    check_single("curve_progress");
}

/// One TASKRSRC row of `raw` (by taskrsrc_id) with the given cells changed, as the capture variants changed them.
fn with_assignment_cells(raw: &[u8], id: &str, cells: &[(&str, &str)]) -> Vec<u8> {
    let text = String::from_utf8_lossy(raw).into_owned();
    let mut fields: Vec<String> = vec![];
    let mut table = String::new();
    let mut out = vec![];
    for line in text.split('\n') {
        let cr = line.ends_with('\r');
        let parts: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        match parts[0] {
            "%T" => table = parts.get(1).unwrap_or(&"").to_string(),
            "%F" => fields = parts[1..].iter().map(|s| s.to_string()).collect(),
            "%R" if table == "TASKRSRC" && parts.get(1) == Some(&id) => {
                let mut row: Vec<String> = parts.iter().map(|s| s.to_string()).collect();
                for (name, value) in cells {
                    let at = fields.iter().position(|f| f == name).unwrap() + 1;
                    row[at] = value.to_string();
                }
                out.push(row.join("\t") + if cr { "\r" } else { "" });
                continue;
            }
            _ => {}
        }
        out.push(line.to_owned());
    }
    out.join("\n").into_bytes()
}

/// `raw` with its ERMHDR version stamp replaced.
fn stamped(raw: &[u8], version: &str) -> Vec<u8> {
    let text = String::from_utf8_lossy(raw).into_owned();
    let (first, rest) = text.split_once('\n').unwrap();
    let mut cells: Vec<&str> = first.split('\t').collect();
    cells[1] = version;
    format!("{}\n{rest}", cells.join("\t")).into_bytes()
}

fn assignment_rows(raw: Vec<u8>) -> Vec<BTreeMap<String, String>> {
    let (xer, _) = XerDocument::parse_as_compat_loads(raw, TextEncoding::Windows1252).unwrap();
    let t = xer.table("TASKRSRC").unwrap();
    t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()
}

/// The 25.12 release loads one assignment of a resource to an activity per role, cost account and price: pub-xernative-wk2 loads
/// 554 of its 596 rows (activity 110 keeps LB1's first row, 5 units) and keeps the second LB1 row once it has its own price
///; pub-mpxj-resource-rates-test keeps its five R1 rows of five prices
/// and drops row 6643 once it has row 6639's price.
#[test]
fn a_repeated_assignment_of_one_resource_role_account_and_price_is_not_loaded() {
    let base = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let wk2 = std::fs::read(format!("{base}/coverage-covfix/pub-xernative-wk2.xer")).unwrap();
    assert_eq!(sam_domain::sha256(&wk2).to_uppercase(), "EAD9BB86613E55FC4992AD458852240EA06160191B342EEAB4FD453E7AFFB1DE");
    let rows = assignment_rows(wk2.clone());
    assert_eq!(rows.len(), 554);
    let lb1: Vec<_> = rows.iter().filter(|r| r["task_id"] == "106231" && r["rsrc_id"] == "10603").collect();
    assert_eq!(lb1.len(), 1);
    assert_eq!(lb1[0]["taskrsrc_id"], "89487");
    let own_price = with_assignment_cells(&wk2, "89489", &[("cost_per_qty_source_type", "ST_Custom"), ("cost_per_qty", "5.00")]);
    assert_eq!(assignment_rows(own_price).len(), 555);
    // The 20.12 file read with the 25.12 release's rules (the captures ran in the 25.12 release).
    let mpxj = stamped(&std::fs::read(format!("{base}/xer-tables-compat/pub-mpxj-resource-rates-test.input.xer")).unwrap(), "25.12");
    assert_eq!(assignment_rows(mpxj.clone()).len(), 5);
    let same_price = with_assignment_cells(&mpxj, "6643", &[("cost_per_qty", "1.0000")]);
    let rows = assignment_rows(same_price);
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|r| r["taskrsrc_id"] != "6643"));
    // A file calculated on the 22.12 release's rules keeps them: The 19.12 release's own exports hold such rows.
    assert_eq!(assignment_rows(stamped(&wk2, "19.12")).len(), 596);
}

/// pub-xernative-wk2 as the 25.12 release schedules it: the repeated assignments are not loaded (activity 110 work 75, not 79), and
/// the rows whose file already starts them after their lag keep the file's dates (activity 10: E02 from 2013-09-19 08:00,
/// E03 from 09-21 10:00, both to 09-30 16:00).
#[test]
fn repeated_assignments_are_not_loaded_and_file_applied_lags_keep_their_dates() {
    check_single("repeated_assignments_wk2");
}

/// Calc8: an assignment whose Actual Overtime Units cell is blank in the file is written 0 after Schedule, as the 25.12 release
/// exports it (pub-compat-mcp-typ-rd-lag-ss R1 on b4-086-R1 and b4-086-R2; the same in -min).
#[test]
fn a_blank_actual_overtime_units_cell_is_written_zero_after_schedule() {
    check_single("blank_overtime_units");
}

/// Calc8: of the activities tied at the latest early finish, an In Progress Resource Dependent activity whose remaining
/// early start is the data date seeds the Longest Path alone (the 25.12 release): a reference case with its driving
/// A1010 and A1000, not A1080 or the finish milestone A1090 (all three at 2027-04-29 17:00); a reference case
/// A1030 alone, not A1070 or A1090 (2027-03-23 17:00).
#[test]
fn an_in_progress_resource_dependent_activity_at_the_data_date_seeds_the_longest_path_alone() {
    check_single("longest_path_rd_at_data_date_01");
    check_single("longest_path_rd_at_data_date_02");
}

/// Retained Logic with lags from actual starts: the completed A1120 holds A1130 through its SF 0 at its retained early date,
/// as with lags from early starts.
#[test]
fn a_completed_predecessor_keeps_its_retained_date_when_lags_count_from_actual_starts() {
    check_single("sf_from_completed_lag_from_actual");
}
