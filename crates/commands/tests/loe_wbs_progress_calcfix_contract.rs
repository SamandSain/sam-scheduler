//! Run 7 calcfix: Level of Effort and WBS Summary progress and dates on Schedule, against the
//! values the 22.12 release wrote for the same retained development inputs
//! (fixtures/loe-wbs-progress-calcfix/expected.json, with both file pins).
//! - A predecessor-free LOE with successors starts at an SS successor's actual start (a reference case
//!   A1120: 2027-03-22 08:00) or an SF successor's actual finish (a reference case: 2026-09-25
//!   09:00), stays unstarted while its only started successor is an FF one, and
//!   keeps its recorded start once in progress (a reference case re-export A1190: 2026-09-25 09:00,
//!   not the data date).
//! - A WBS Summary's status and actual dates come from its members (q4-wbs-base S1320: Not Started
//!   without an actual start over unstarted members, where the input had it in progress).
//! - An in-progress LOE with an FS predecessor and only FS successors has its late start at its
//!   actual start.
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::Value;

fn dir() -> String {
    format!("{}/tests/fixtures/loe-wbs-progress-calcfix", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn loe_and_wbs_summary_progress_and_dates_match_compat() {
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
            let saved = session.document().input.activities.iter().find(|a| a.id == *id).unwrap();
            for (field, value) in compat.as_object().unwrap() {
                let value = value.as_str().unwrap();
                match field.as_str() {
                    // The saved document carries the progress the schedule gave the activity.
                    "act_start_date" => assert_eq!(saved.actual_start.as_deref().unwrap_or(""), value, "{name} {id} saved actual start"),
                    "act_end_date" => assert_eq!(saved.actual_finish.as_deref().unwrap_or(""), value, "{name} {id} saved actual finish"),
                    _ => {}
                }
                if (field == "total_float_hr_cnt" || field == "free_float_hr_cnt") && !value.is_empty() {
                    let (sam, compat): (f64, f64) = (cell(row, field).parse().unwrap(), value.parse().unwrap());
                    assert!((sam - compat).abs() < 1e-6, "{name} {id} {field}: SAM {sam}, the standard behaviour {compat}");
                } else {
                    assert_eq!(cell(row, field), value, "{name} {id} {field}");
                }
            }
        }
    }
}
