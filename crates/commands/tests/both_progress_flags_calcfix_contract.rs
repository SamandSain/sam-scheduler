//! Run 7 calcfix G5: a file whose SCHEDOPTIONS has both sched_retained_logic and
//! sched_progress_override set to Y. The 22.12 release's schedule log names Retained Logic, and SAM keeps
//! progress_mode Retained Logic, but the standard dates drop start links into started activities in the
//! forward pass and free float, as Progress Override does (gentrial1-04 A1150, FS0 after
//! in-progress A1120: early start at the data date 2026-08-19 08:00, where Retained Logic gives
//! 2026-08-21 13:00). Checked against the standard exports of the three development receipts of that shape
//! (fixtures/both-progress-flags-calcfix/expected.json, with both file pins): every early, late
//! and remaining date and both floats of every activity.
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::Value;

fn dir() -> String {
    format!("{}/tests/fixtures/both-progress-flags-calcfix", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn both_progress_flags_schedule_as_compat_does() {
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
        assert_eq!(preview.document.settings.progress_mode, "retained_logic", "{name}");
        assert!(preview.document.settings.progress_override_flag, "{name}");
        let mut session = sam_commands::Session::new(preview.document).unwrap();
        session.schedule().unwrap();
        let calc = session.state().calculation.as_ref().unwrap();
        let export = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap();
        let (xer, _) = XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap();
        let options = xer.table("SCHEDOPTIONS").unwrap();
        for flag in ["sched_retained_logic", "sched_progress_override"] {
            assert_eq!(options.rows[0][options.field(flag).unwrap()], "Y", "{name} {flag}");
        }
        let task = xer.table("TASK").unwrap();
        let cell = |row: &[String], field: &str| row[task.field(field).unwrap()].clone();
        let activities = e["activities"].as_object().unwrap();
        assert!(!activities.is_empty(), "{name}");
        for (id, compat) in activities {
            let row = task.rows.iter().find(|r| cell(r, "task_code") == *id).unwrap_or_else(|| panic!("{name} {id}"));
            for (field, value) in compat.as_object().unwrap() {
                let value = value.as_str().unwrap();
                if field.ends_with("_hr_cnt") && !value.is_empty() {
                    let (sam, compat): (f64, f64) = (cell(row, field).parse().unwrap(), value.parse().unwrap());
                    assert!((sam - compat).abs() < 1e-6, "{name} {id} {field}: SAM {sam}, the standard behaviour {compat}");
                } else {
                    assert_eq!(cell(row, field), value, "{name} {id} {field}");
                }
            }
        }
    }
}
