//! values the standard behaviour wrote in its export.
//! a reference case: a Mandatory Finish after the project's must-finish-by takes its late finish from the
//! deadline. a reference case: a WBS Summary successor keeps its predecessor from being open-ended.
use sam_exchange::{TextEncoding, project_import};
use serde_json::Value;

fn dir() -> String {
    format!("{}/tests/fixtures/late-dates", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn late_dates_and_total_float_match_the_retained_compat_export() {
    let expected: Value = serde_json::from_slice(&std::fs::read(format!("{}/expected.json", dir())).unwrap()).unwrap();
    for (name, e) in expected.as_object().unwrap() {
        let context = project_import::ImportContext {
            automatic_scheduling: false,
            level_during_scheduling: false,
            recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        };
        let bytes = std::fs::read(format!("{}/{name}.xer", dir())).unwrap();
        let document = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap().document;
        let rows = sam_engine::calculate(&document.input, &document.settings).unwrap();
        for (id, compat) in e["activities"].as_object().unwrap() {
            let row = rows.iter().find(|r| r.key.activity == *id).unwrap_or_else(|| panic!("{name} {id}"));
            for field in ["late_start_date", "late_end_date"] {
                assert_eq!(row.values[field], compat[field].as_str().unwrap(), "{name} {id} {field}");
            }
            let sam: f64 = row.values["total_float_hr_cnt"].parse().unwrap();
            let compat: f64 = compat["total_float_hr_cnt"].as_str().unwrap().parse().unwrap();
            assert!((sam - compat).abs() < 1e-6, "{name} {id} total float: SAM {sam}, the standard behaviour {compat}");
        }
    }
}
