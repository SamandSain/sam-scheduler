//! Run 7 calcfix: what SAM's calculated XER export writes for activities whose source cells SAM
//! (fixtures/calculated-model-calcfix/expected.json, with both file pins).
//!   Started by SAM and by the standard behaviour (A1000 in both inputs); the standard behaviour exports it TK_NotStart with no actual
//!   start, Planned and remaining dates from the schedule (dd-mixed-calendars-02 A1000: Planned
//!   Start and Finish and the remaining start and finish 2027-03-29 08:00).
//!   as Planned Start and Planned Start plus Planned Duration as Planned Finish, in progress or
//!   2027-02-05 11:00 where its actual finish is 17:00).
//!   target_qty, remain_qty and act_reg_qty plus act_ot_qty (dd-mixed-calendars-02 A1010:
//!   actual 24 where the input row has 0).
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::Value;

fn dir() -> String {
    format!("{}/tests/fixtures/calculated-model-calcfix", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn calculated_export_writes_compat_progress_planned_dates_and_work_quantities() {
    let expected: Value = serde_json::from_slice(&std::fs::read(format!("{}/expected.json", dir())).unwrap()).unwrap();
    for (name, e) in expected.as_object().unwrap() {
        let context = project_import::ImportContext {
            automatic_scheduling: false,
            level_during_scheduling: false,
            recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        };
        let bytes = std::fs::read(format!("{}/{name}.xer", dir())).unwrap();
        assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), e["input_sha256"].as_str().unwrap(), "{name} input pin");
        let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
        let mut session = sam_commands::Session::new(preview.document).unwrap();
        session.schedule().unwrap();
        let calc = session.state().calculation.as_ref().unwrap();
        let export = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap();
        let (xer, _) = XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap();
        let task = xer.table("TASK").unwrap();
        let cell = |row: &[String], field: &str| row[task.field(field).unwrap()].clone();
        let activities = e["activities"].as_object().unwrap();
        assert!(!activities.is_empty(), "{name}");
        for (id, compat) in activities {
            let row = task.rows.iter().find(|r| cell(r, "task_code") == *id).unwrap_or_else(|| panic!("{name} {id}"));
            for (field, value) in compat.as_object().unwrap() {
                assert_eq!(cell(row, field), value.as_str().unwrap(), "{name} {id} {field}");
            }
        }
    }
}
