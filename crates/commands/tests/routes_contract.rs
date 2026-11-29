//! (1) a Project Details change (the name) has its own reviewed route and the WBS refusal names it;
//! (2) weekly_calendar is accepted by the reviewed calendars route;
//! (3) a resource nothing uses keeps the saved calculation, a used one still clears it;
//! (5) the distribution refusal names preview-distribution / commit-distribution.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, calendars::{self, Change}, lan::ProjectRevision, new_document, project_record, resource_network};
use sam_domain::schedule::Hours;
use serde_json::json;

fn scheduled() -> Session {
    let mut s = Session::new(new_document("RT", "Routes", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    s.schedule().unwrap();
    s
}
/// A saved and reopened project: the generic route enforces the reviewed families there (a fresh Session edits directly).
fn reopened_from_disk() -> (test_temp::TempDir, Session) {
    let mut s = scheduled();
    let tmp = test_temp::TempDir::new();
    let mut db = sam_storage::Workspace::create(&tmp.path().join("r.db")).unwrap();
    s.save(&mut db).unwrap();
    let opened = Session::open(&db, "RT").unwrap();
    (tmp, opened)
}
fn current(s: &Session) -> ProjectRevision { ProjectRevision { revision: 3, state: s.state().clone() } }

#[test]
fn a_project_name_change_refuses_on_the_generic_route_naming_the_project_record_route_and_stages_there() {
    let (_tmp, mut s) = reopened_from_disk();
    let mut details = project_record::Details::of(s.document());
    details.name = "Routes renamed".into();
    let error = s.execute(Command::EditProjectRecord { details: details.clone() }).unwrap_err();
    assert!(error.contains("preview-project-record / commit-project-record") && error.contains("Nothing was written"), "{error}");
    let request: project_record::Request = serde_json::from_value(json!({
        "expected_revision": 3, "changes": [{"command": "edit_project_record", "details": details}]})).unwrap();
    let staged = project_record::stage(ProjectRevision { revision: 3, state: s.state().clone() }, &request).unwrap();
    assert_eq!(staged.document().name, "Routes renamed");
    assert!(project_record::preview(&staged).unwrap().preview_sha256.len() == 64);
}

#[test]
fn the_calendars_route_takes_weekly_calendar_and_the_generic_route_refuses_it_naming_that_route() {
    let (_tmp, mut s) = reopened_from_disk();
    let change = Change::WeeklyCalendar { working_weekdays: vec![1, 2, 3, 4], work_intervals: vec![["07:00".into(), "12:00".into()], ["13:00".into(), "16:00".into()]],
        hours_per_day: Hours::from_whole(8), hours_per_week: Hours::from_whole(32), hours_per_month: Hours::from_whole(140), hours_per_year: Hours::from_whole(1700) };
    let staged = calendars::stage(current(&s), &calendars::Request { expected_revision: 3, changes: vec![change], schedule: false }).unwrap();
    assert_eq!(staged.document().input.calendar.working_weekdays, vec![1, 2, 3, 4]);
    let error = s.execute(Command::WeeklyCalendar { working_weekdays: vec![1, 2, 3, 4], work_intervals: vec![["07:00".into(), "12:00".into()]],
        hours_per_day: Hours::from_whole(5), hours_per_week: Hours::from_whole(20), hours_per_month: Hours::from_whole(87), hours_per_year: Hours::from_whole(1000) }).unwrap_err();
    assert!(error.contains("preview-calendars / commit-calendars"), "{error}");
}

#[test]
fn adding_an_unassigned_resource_keeps_the_saved_calculation_and_an_assigned_one_changes_it() {
    let mut s = scheduled();
    let before = s.state().calculation.clone().expect("scheduled");
    let reopened = |s: &Session| Session::from_persisted_state(s.state().clone(), 4).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"R1","name":"Crew","resource_type":"labor"}));
    let after = s.state().calculation.clone().expect("a resource nothing is assigned to leaves the calculation");
    assert_eq!(after.activities, before.activities);
    assert!(reopened(&s).state().calculation.is_some(), "and it survives a reopen, which re-checks the input fingerprint");
    reviewed_seed::run(&mut s, json!({"command":"edit_resource","id":"R1","name":"Crew 2","resource_type":"labor"}));
    assert!(reopened(&s).state().calculation.is_some());
    reviewed_seed::run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R1","planned_units_hours":"8","remaining_units_hours":"8"}));
    assert!(s.state().calculation.is_none(), "an assignment changes the scheduling input");
    let _ = resource_network::preview; // the reviewed route stages through the same session commands
}

#[test]
fn the_distribution_refusal_names_the_route_that_takes_it() {
    assert!(sam_commands::resource_distribution::REVIEW_REQUIRED.contains("preview-distribution / commit-distribution"));
}

#[test]
fn the_project_record_route_takes_the_older_project_details_command() {
    let (_tmp, s) = reopened_from_disk();
    let request: project_record::Request = serde_json::from_value(json!({"expected_revision": 3, "changes": [
        {"command": "project_details", "name": "Renamed by details", "planned_start": "2025-01-06 08:00", "data_date": "2025-01-06 08:00"}]})).unwrap();
    let staged = project_record::stage(current(&s), &request).unwrap();
    assert_eq!(staged.document().name, "Renamed by details");
}
