//! Run 7 calcfix: Planned dates of WBS Summary and Level of Effort activities in SAM's calculated
//! XER export, against the values the 22.12 release wrote for the same retained development inputs
//! (fixtures/planned-dates-calcfix/expected.json, with both file pins; the 25.12 release writes the same).
//! A WBS Summary's Planned Start and Finish are the earliest and latest Planned dates of the
//! activities under its WBS element, its Planned Duration the working time between them on its
//! calendar (a reference case S1330 and S1340: start 04:30 to 06:00 and 660.5 h to 662.5 h; a reference case S1110:
//! finish 2026-07-03 14:45 to 2026-08-05 06:15 and 247 h to 450 h). A started Level of Effort's
//! Planned Start moves onto its next working time and its Planned Finish is that plus its Planned
//! Duration on its calendar (a reference case; a reference case: 129 h from 2026-03-13 04:00 on its
//! 24-hour calendar ends 2026-03-18 13:00, not the input's 08:45; a reference case and A1140,
//! completed before this schedule).
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::Value;

fn dir() -> String {
    format!("{}/tests/fixtures/planned-dates-calcfix", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn wbs_summary_and_level_of_effort_planned_dates_match_compat() {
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
            assert_eq!(cell(row, "task_type"), compat["task_type"].as_str().unwrap(), "{name} {id}");
            for field in ["target_start_date", "target_end_date", "target_drtn_hr_cnt"] {
                assert_eq!(cell(row, field), compat[field].as_str().unwrap(), "{name} {id} {field}");
            }
        }
    }
}
