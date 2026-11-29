//! Row 92: the Duration Type through an Activity
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Command, Session, new_document, supported_work_type};
use serde_json::{Value, json};

fn cmd(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}

fn session() -> Session {
    let mut s = Session::new(new_document("UNIT-TYPE", "Unit type", "2095-02-10 17:00").unwrap()).unwrap();
    s.execute(cmd(json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}))).unwrap();
    s
}

/// The activity with the Duration Type given. A saved Activity/Duration Type pair changes only through Preview and Commit
/// (`REVIEW_REQUIRED`), so the fixture sets it on the document, as an opened project holds it.
fn with_duration_type(duration: &str) -> Session {
    let mut d = session().document().clone();
    d.input.activities[0].duration_type = duration.into();
    Session::new(d).unwrap()
}

fn kind_of(s: &Session) -> (String, String) {
    let a = &s.document().input.activities[0];
    (a.activity_type.clone(), a.duration_type.clone())
}

fn retype(s: &mut Session, kind: &str) -> Result<(), String> {
    s.execute(cmd(json!({"command":"upsert_typed_activity","previous_id":"A","id":"A","name":"Task","wbs":"ROOT",
        "duration_hours": if kind.ends_with("milestone") { 0 } else { 16 },"activity_type":kind})))
}

#[test]
fn every_duration_type_pairs_with_task_resource_loe_and_wbs_summary() {
    for kind in ["task_dependent", "resource_dependent", "level_of_effort", "wbs_summary"] {
        for duration in ["fixed_duration_and_units", "fixed_units", "fixed_duration", "fixed_units_per_time"] {
            assert!(supported_work_type(kind, duration), "{kind} with {duration}");
        }
    }
}

#[test]
fn the_duration_type_is_kept_when_the_activity_type_changes_among_task_loe_and_wbs_summary() {
    for duration in ["fixed_duration_and_units", "fixed_units", "fixed_duration", "fixed_units_per_time"] {
        let mut s = with_duration_type(duration);
        for kind in ["level_of_effort", "wbs_summary", "task_dependent"] {
            retype(&mut s, kind).unwrap_or_else(|e| panic!("{duration}: change to {kind}: {e}"));
            assert_eq!(kind_of(&s), (kind.to_owned(), duration.to_owned()), "{duration} kept through {kind}");
        }
    }
}

#[test]
fn a_milestone_sets_fixed_duration_and_units_time_and_keeps_it_when_changed_back() {
    let mut s = with_duration_type("fixed_units");
    retype(&mut s, "start_milestone").unwrap();
    assert_eq!(kind_of(&s), ("start_milestone".to_owned(), "fixed_duration".to_owned()));
    retype(&mut s, "finish_milestone").unwrap();
    assert_eq!(kind_of(&s).1, "fixed_duration", "milestone to milestone keeps it");
    retype(&mut s, "task_dependent").unwrap();
    assert_eq!(kind_of(&s), ("task_dependent".to_owned(), "fixed_duration".to_owned()), "changed back, the value stays");
}

#[test]
fn a_change_to_a_milestone_is_refused_with_compat_s_texts_for_resources_and_actuals() {
    let mut with_actuals = session();
    let mut d = with_actuals.document().clone();
    d.input.activities[0].status = "in_progress".into();
    d.input.activities[0].actual_start = Some("2095-02-08 08:00".into());
    let mut with_actuals = Session::new(d).unwrap();
    assert_eq!(retype(&mut with_actuals, "start_milestone").unwrap_err(), "Cannot set to Milestone because activity has actuals.");

    let mut with_resources = session();
    for c in [
        json!({"command":"add_resource","id":"R1","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R1","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R1","planned_units_hours":"16","remaining_units_hours":"16"}),
    ] {
        reviewed_seed::run(&mut with_resources, c);
    }
    assert_eq!(retype(&mut with_resources, "finish_milestone").unwrap_err(), "Cannot set to Milestone because activity has resources.");
}
