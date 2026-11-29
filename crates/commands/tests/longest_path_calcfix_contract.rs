//! Run 7 calcfix: Longest Path membership against the 25.12 release's driving-path flags on development
//! cases (fixtures/longest-path-calcfix/expected.json, with both file pins).
//! - Under Retained Logic a completed activity sits at its latest bound as a plain civil time, so a
//!   link holding it there drives at that time (dd-mixed-calendars-01: the reset start milestone
//!   A1000 and completed A1010 are on the path through FS 8 h into A1020 at 2027-02-22 17:00).
//! - A network with Resource Dependent activities and Mandatory constraints is traced like any
//!   other, where SAM wrote "not calculated" before.
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::Value;
use std::collections::BTreeMap;

fn check(dir: &str) {
    let expected: Value = serde_json::from_slice(&std::fs::read(format!("{dir}/expected.json")).unwrap()).unwrap();
    for (name, e) in expected.as_object().unwrap() {
        let context = project_import::ImportContext {
            automatic_scheduling: false,
            level_during_scheduling: false,
            recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        };
        let bytes = std::fs::read(format!("{dir}/{name}.xer")).unwrap();
        assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), e["input_sha256"].as_str().unwrap(), "{name} input pin");
        let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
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
        for r in &tasks {
            keyed.insert(("TASK", r["task_code"].clone()), r.clone());
        }
        for r in rows("TASKRSRC") {
            let key = format!("{}|{}", codes.get(&r["task_id"]).cloned().unwrap_or_default(), resources.get(&r["rsrc_id"]).cloned().unwrap_or_default());
            keyed.insert(("TASKRSRC", key), r);
        }
        for r in rows("PROJECT") {
            keyed.insert(("PROJECT", "$project".into()), r);
        }
        let mut compared = 0;
        for (table, table_rows) in e["tables"].as_object().unwrap() {
            for (key, fields) in table_rows.as_object().unwrap() {
                let row = keyed.get(&(table.as_str(), key.clone())).unwrap_or_else(|| panic!("{name} {table} {key}"));
                for (field, value) in fields.as_object().unwrap() {
                    let (sam, compat) = (row.get(field).map(String::as_str).unwrap_or(""), value.as_str().unwrap());
                    let numeric = ["_cost", "_qty", "_hr_cnt"].iter().any(|s| field.ends_with(s));
                    match (numeric, sam.parse::<f64>(), compat.parse::<f64>()) {
                        (true, Ok(a), Ok(b)) => assert!((a - b).abs() < 1e-6, "{name} {table} {key} {field}: SAM {sam}, the standard behaviour {compat}"),
                        _ => assert_eq!(sam, compat, "{name} {table} {key} {field}"),
                    }
                    compared += 1;
                }
            }
        }
        assert!(compared > 0, "{name}");
    }
}

#[test]
fn longest_path_flags_match_compat() {
    check(&format!("{}/tests/fixtures/longest-path-calcfix", env!("CARGO_MANIFEST_DIR")));
}
