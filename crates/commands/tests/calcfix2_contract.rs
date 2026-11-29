//! Run 7 calcfix2: The 25.12 release's values for the rules read from the 348 development cases of the H2
//! comparison (fixtures/calcfix2/expected.json, each input pinned by SHA-256 with the export it is
//! compared against; values the standard behaviour writes that SAM still differs on are listed under
//! excluded_still_different, not asserted).
//! - Longest Path under Actual Dates: a link into a started activity drives when the date it holds the
//!   successor to is not before the successor's actual date (ties and out-of-sequence links), with or
//!   variants of a reference case and a reference case, the nomand variant of a reference case); a predecessor with a Mandatory
//!   constraint and no actual date stays off.
//! - An LOE predecessor whose endpoint is past its successor's date drives it.
//! - An In Progress LOE under Actual Dates with a start-targeting predecessor: late start = its actual
//!   start on the next working time.
//! - An In Progress LOE under Retained Logic whose predecessors have finished, whose FF successors have
//!   all finished and whose other successors are start links into not-started work is finished at their
//!   latest date, its Planned dates by its calendar; the LOEs next to
//!   that shape stay open as the standard behaviour leaves them (calcfix3 counter-cases).
//! - A not-started task's Expected Finish ahead of its early start holds against FF predecessors
//! and the late dates and floats follow,
//!   unless restoring its original duration back from the FF bound starts it after its start bound
//!.
//! - A WBS Summary's float follows its status after Schedule (q4-wbs-actualdates S1320: -90 h).
//! - A started Resource Dependent assignment's planned Units/Time is its planned units over its
//!   resource calendar's hours between the Planned dates.
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::Value;
use std::collections::BTreeMap;

fn check(dir: &str, only: &[&str]) {
    let expected: Value = serde_json::from_slice(&std::fs::read(format!("{dir}/expected.json")).unwrap()).unwrap();
    let mut seen = 0;
    for (name, e) in expected.as_object().unwrap() {
        if !only.contains(&name.as_str()) {
            continue;
        }
        seen += 1;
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
                    let numeric = ["_cost", "_qty", "_hr_cnt", "_per_hr"].iter().any(|s| field.ends_with(s));
                    match (numeric, sam.parse::<f64>(), compat.parse::<f64>()) {
                        (true, Ok(a), Ok(b)) => assert!((a - b).abs() < 1e-9, "{name} {table} {key} {field}: SAM {sam}, the standard behaviour {compat}"),
                        _ => assert_eq!(sam, compat, "{name} {table} {key} {field}"),
                    }
                    compared += 1;
                }
            }
        }
        assert!(compared > 0, "{name}");
    }
    assert_eq!(seen, only.len(), "fixtures named in the test are in expected.json");
}

fn dir() -> String {
    format!("{}/tests/fixtures/calcfix2", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn longest_path_under_actual_dates_follows_ties_and_out_of_sequence_links() {
    check(&dir(), &["actual_dates_completed_chain", "actual_dates_out_of_sequence_plain", "actual_dates_tie_plain", "actual_dates_nomand_chain", "actual_dates_mandatory_predecessor_off"]);
}

#[test]
fn loe_predecessor_past_its_successor_drives_it() {
    check(&dir(), &["loe_past_successor"]);
}

#[test]
fn loe_late_start_under_actual_dates_is_its_actual_start() {
    check(&dir(), &["loe_late_start_actual_dates"]);
}

#[test]
fn loe_finished_by_its_finish_successors() {
    check(&dir(), &["loe_finished_by_successors"]);
}

/// Run 7 calcfix3 counter-cases: LOEs next to that rule that release leaves open, with only some FF successors
/// finished or not started with all
/// FF successors finished: no actual finish, their floats kept.
#[test]
fn loe_next_to_that_shape_stays_open() {
    check(&dir(), &[
        "loe_some_ff_successors_open_actual_dates",
        "loe_some_ff_successors_open_progress_override",
        "loe_not_started_ff_successors_finished_actual_dates",
        "loe_not_started_ff_successors_finished_progress_override",
    ]);
}

#[test]
fn expected_finish_ahead_holds_against_ff_predecessors() {
    check(&dir(), &["expected_finish_ahead_of_start", "expected_finish_restored_by_ff"]);
}

#[test]
fn wbs_summary_float_follows_its_status_after_schedule() {
    check(&dir(), &["wbs_summary_not_started_float"]);
}

#[test]
fn started_resource_dependent_planned_units_per_time() {
    check(&dir(), &["rd_started_planned_rate", "rd_reopened_planned_rate"]);
}
