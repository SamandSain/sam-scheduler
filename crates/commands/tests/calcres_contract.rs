//! Run 7 calcres: The standard values for three Finish Milestone shapes the 475 and coverage development cases show
//! (fixtures/calcres/expected.json, each input pinned by SHA-256 with the 25.12 release export it is compared against).
//! - A not started Finish Milestone with a Mandatory Start constraint is written back Completed with no dates, no
//!   float and its Planned dates kept. Counter-case: a Finish
//!   Milestone with a Mandatory Finish stays Not Started with its dates.
//! - A Finish Milestone In Progress on input is read as Not Started without an actual start and with no remaining
//!   duration.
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
    format!("{}/tests/fixtures/calcres", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn finish_milestone_with_mandatory_start_is_completed_without_dates() {
    check(&dir(), &["finish_milestone_mandatory_start"]);
}

#[test]
fn finish_milestone_with_mandatory_finish_stays_not_started() {
    check(&dir(), &["finish_milestone_mandatory_finish_counter"]);
}

#[test]
fn finish_milestone_in_progress_is_read_as_not_started() {
    check(&dir(), &["finish_milestone_in_progress"]);
}

/// The 25.12 release behaviour: a successor-free LOE with a completed FF predecessor is finished at that
/// predecessor's actual finish (2027-03-12 17:00), not at the data date (03-15 10:00); its actual start is its SS predecessor's.
#[test]
fn loe_with_completed_ff_predecessor_finishes_at_its_actual_finish() {
    check(&dir(), &["loe_ff_predecessor_finish"]);
}

/// Counter-case, same capture family: with an in progress SS predecessor and a completed FS predecessor and no finish-targeting
/// predecessor the LOE is finished at the data date (2027-03-10 10:00).
#[test]
fn loe_without_finish_predecessor_finishes_at_the_data_date() {
    check(&dir(), &["loe_ss_active_fs_complete"]);
}

/// An In Progress LOE whose only start predecessor is Not Started is read as Not Started without its actual start (capture c5).
#[test]
fn loe_with_only_a_not_started_start_predecessor_is_not_started() {
    check(&dir(), &["loe_only_start_predecessor_not_started"]);
}

/// The 25.12 release behaviour: two projects scheduled together over a cross-project link use ONE option set, the first
/// (default) project's Retained Logic / Progress Override, whatever the second project's own options say. The Early dates of both
/// projects' activity 1020 in both captures (opt-yn-ny: first project Retained Logic, second Progress Override; opt-ny-yn: the
/// reverse).
#[test]
fn projects_scheduled_together_use_the_default_projects_option_set() {
    let expected: Value = serde_json::from_slice(&std::fs::read(format!("{}/two_projects_expected.json", dir())).unwrap()).unwrap();
    for (name, e) in expected.as_object().unwrap() {
        let bytes = std::fs::read(format!("{}/{name}.xer", dir())).unwrap();
        assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), e["input_sha256"].as_str().unwrap(), "{name} input pin");
        let file = std::env::temp_dir().join(format!("{name}-{}.xer", std::process::id()));
        std::fs::write(&file, &bytes).unwrap();
        let context: project_import::ImportContext = serde_json::from_value(serde_json::json!({
            "automatic_scheduling": false, "level_during_scheduling": false,
            "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
        })).unwrap();
        let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context).unwrap();
        let mut sessions: Vec<sam_commands::Session> = previews.into_iter().map(|p| sam_commands::Session::new(p.document).unwrap()).collect();
        let source = sessions[0].document().input.project.id.clone();
        {
            let mut members: Vec<&mut sam_commands::Session> = sessions.iter_mut().collect();
            sam_commands::project_group::schedule_reviewed(&mut members, &source, None).unwrap();
        }
        let projects = e["projects"].as_object().unwrap();
        for (key, dates) in e["tasks"].as_object().unwrap() {
            if !key.ends_with("1020") { continue; }
            let (pid, code) = key.split_once('/').unwrap();
            let short = projects[pid].as_str().unwrap();
            let session = sessions.iter().find(|s| s.document().input.project.id == short).unwrap();
            let calc = session.state().calculation.as_ref().unwrap();
            let activity = calc.activities.iter().find(|a| a.key.activity == code).unwrap();
            assert_eq!(activity.values["early_start_date"], dates[0].as_str().unwrap(), "{name} {key} early start");
            assert_eq!(activity.values["early_end_date"], dates[1].as_str().unwrap(), "{name} {key} early end");
        }
        std::fs::remove_file(&file).ok();
    }
}

/// Round 4: the resource's own calendar reaches the engine on import even when the resource has no rate row (RSRC.clndr_id), so a
/// Resource Dependent activity placed by its Expected Finish ends on the resource calendar (c3 capture: crew Monday to Thursday
/// 08:00-19:00, activity calendar Monday to Friday 8 h, Expected Finish Fri 12 Mar 17:00: early 03-08 08:00 to Thu 03-11 19:00,
/// remaining 32 h).
#[test]
fn resource_dependent_expected_finish_ends_on_the_resource_calendar() {
    check(&dir(), &["rd_expected_finish_on_resource_calendar"]);
}

/// A Level of Effort the Schedule completes gets Planned Finish = target start + Planned Duration in elapsed hours under Retained Logic
/// (q5-gfs-start A1200, 2027-01-21 19:00) and keeps the working-time one under Actual Dates: the
/// schedule options stored in the two input XERs separate them.
#[test]
fn loe_planned_finish_elapsed_under_retained_logic_only() {
    check(&dir(), &["loe_planned_finish_elapsed_retained_logic", "loe_planned_finish_kept_under_actual_dates"]);
}

/// A milestone completed with no Planned dates holds its actual date as both (steps-update-progress-cycle-ad compat-export-p1, the 25.12 release: A1000
/// finished by Update Progress, Planned 2027-03-15 08:00; the same in -ad final and -rl p1 and p2). The input is that export with A1000's
/// Planned dates blanked.
#[test]
fn completed_milestone_without_planned_dates_holds_its_actual_date() {
    check(&dir(), &["milestone_completed_without_planned_dates"]);
}
