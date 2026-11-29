//! LEV-3A-2 (SCHEDULE-006): group Schedule with Level resources during scheduling over projects that
//! hold resource hours goes through a reviewed Preview and Commit, not the direct route. Written to be
//! run at the end of the whole build; each project shares one unit-per-hour crew R with 16 h of
//! work, so the second project's activity must start later than its Schedule date.
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, group_schedule_review as review, new_document, project_group};
use serde_json::json;

const DATA_DATE: &str = "2026-11-09 08:00";

fn member(id: &str, activity: &str, level: bool, scope: &str) -> Session {
    let mut doc = new_document(id, id, DATA_DATE).unwrap();
    doc.settings.level_during_scheduling = level;
    doc.settings.float_end_date = scope.into();
    let mut s = Session::new(doc).unwrap();
    for v in [
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}),
        json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":activity,"wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource_assignment","activity_id":activity,"resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}),
    ] {
        reviewed_seed::run(&mut s, v);
    }
    s
}

fn pair(level: bool) -> (Session, Session) {
    (member("P1", "A", level, "each_project"), member("P2", "B", level, "each_project"))
}

fn snapshot(a: &Session, b: &Session) -> String {
    serde_json::to_string(&(a.state(), b.state(), a.revision(), b.revision(), a.dirty(), b.dirty())).unwrap()
}

#[test]
fn the_direct_route_still_refuses_hours_and_names_the_reviewed_route() {
    let (mut a, mut b) = pair(true);
    let before = snapshot(&a, &b);
    let error = project_group::schedule(&mut [&mut a, &mut b], "P1", None).unwrap_err();
    assert_eq!(error, project_group::GROUP_LEVELING_REVIEW_REQUIRED);
    assert_eq!(snapshot(&a, &b), before, "nothing changes on a refusal");
}

#[test]
fn hours_without_group_leveling_keep_the_original_review_refusal_on_every_route() {
    // Since E3 (7cff2905) every Group Schedule with assignment hours goes through the reviewed Group Schedule,
    // with or without leveling: the direct route names it, and its Preview changes nothing.
    let (mut a, mut b) = pair(false);
    let before = snapshot(&a, &b);
    assert_eq!(project_group::schedule(&mut [&mut a, &mut b], "P1", None).unwrap_err(), project_group::GROUP_LEVELING_REVIEW_REQUIRED);
    assert_eq!(snapshot(&a, &b), before);
    review::preview(&[&a, &b], "P1", None).unwrap();
    assert_eq!(snapshot(&a, &b), before);
}

#[test]
fn the_preview_lists_the_accepted_scenarios_and_changes_nothing() {
    let (a, b) = pair(true);
    let before = snapshot(&a, &b);
    let preview = review::preview(&[&a, &b], "P1", None).unwrap();
    assert_eq!(snapshot(&a, &b), before, "a Preview never changes an open project");
    assert_eq!(preview.projects(), vec!["P1", "P2"]);
    let summary: Vec<_> = preview.lines().iter().filter(|l| l.subject == "Leveling scenario").collect();
    assert_eq!(summary.len(), 2, "one scenario row for each member");
    assert!(summary.iter().all(|l| l.after.starts_with("Group scenario of 2 projects")));
    let moved = preview.lines().iter().find(|l| l.project == "P2" && l.subject == "Leveled B" && l.field == "Start").expect("B starts later");
    assert!(moved.after > moved.before, "{moved:?}");
    assert!(!preview.lines().iter().any(|l| l.project == "P1" && l.subject == "Leveled A"), "A does not move");
    assert_eq!(preview.preview_sha256().len(), 64);
}

#[test]
fn route_asks_for_review_only_when_the_plain_route_refuses_for_want_of_it() {
    let (a, b) = pair(true);
    assert!(matches!(review::route(&[&a, &b], "P1", None).unwrap(), review::GroupRoute::Review(_)));
    // No hours: the ordinary route accepts, so nothing is reviewed.
    let doc = |id: &str| {
        // One task each: the engine schedules 1 to 10000 activities.
        let mut s = Session::new(new_document(id, id, DATA_DATE).unwrap()).unwrap();
        s.execute(serde_json::from_value(serde_json::json!({"command":"upsert_typed_activity","previous_id":null,"id":"T","name":"T","wbs":"ROOT","duration_hours":8,"activity_type":"task_dependent"})).unwrap()).unwrap();
        s
    };
    let (c, d) = (doc("P3"), doc("P4"));
    assert!(matches!(review::route(&[&c, &d], "P3", None).unwrap(), review::GroupRoute::Direct));
    // Any other refusal comes back unchanged.
    let (e, f) = (member("P5", "A", true, "all_projects"), member("The standard behaviour", "B", true, "all_projects"));
    let error = review::route(&[&e, &f], "P5", None).unwrap_err();
    assert!(error.contains("latest-finish-of-all-projects"), "{error}");
}

#[test]
fn confirm_applies_exactly_the_previewed_result_and_the_scenarios_reopen() {
    let (mut a, mut b) = pair(true);
    let preview = review::preview(&[&a, &b], "P1", None).unwrap();
    preview.apply(&mut [&mut a, &mut b]).unwrap();
    for s in [&a, &b] {
        let scenario = s.state().accepted_leveling.as_ref().expect("a scenario");
        assert!(scenario.proposal.open_group.is_some(), "a group scenario");
        assert!(s.state().calculation.is_some(), "ordinary Schedule results stay");
    }
    let row = |s: &Session, id: &str| s.state().accepted_leveling.as_ref().unwrap().proposal.report.activities.iter().find(|r| r.activity_id == id).unwrap().delay_elapsed_hours;
    assert_eq!(row(&a, "A"), 0);
    assert!(row(&b, "B") > 0);
    assert!(a.notices().iter().any(|n| n.starts_with("Resources leveled during scheduling across 2 projects")), "{:?}", a.notices());
}

#[test]
fn a_member_whose_own_option_is_off_gets_a_group_log_line() {
    // P1 (the options source) has the option on; P2's own is off. The group follows the source.
    let (mut a, mut b) = (member("P1", "A", true, "each_project"), member("P2", "B", false, "each_project"));
    let preview = review::preview(&[&a, &b], "P1", None).unwrap();
    preview.apply(&mut [&mut a, &mut b]).unwrap();
    assert!(b.state().accepted_leveling.is_some(), "P2 is leveled with the group");
    assert!(b.notices().iter().any(|n| n.contains("Level resources during scheduling is off in this project; the group follows the options source P1")), "{:?}", b.notices());
}

#[test]
fn a_changed_project_refuses_a_stale_preview_and_nothing_changes() {
    let (mut a, mut b) = pair(true);
    let preview = review::preview(&[&a, &b], "P1", None).unwrap();
    // A resource edit changes P2's working copy after the Preview was made.
    reviewed_seed::run(&mut b, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"2"}));
    let before = snapshot(&a, &b);
    let error = preview.apply(&mut [&mut a, &mut b]).unwrap_err();
    assert!(error.contains("changed since the Preview"), "{error}");
    assert_eq!(snapshot(&a, &b), before);
}

#[test]
fn a_saved_group_commits_only_the_previewed_result() {
    let temp = test_temp::TempDir::new();
    let mut db = sam_storage::Workspace::create(&temp.path().join("groups.db")).unwrap();
    let (mut a, mut b) = pair(true);
    a.save(&mut db).unwrap();
    b.save(&mut db).unwrap();
    let request = || project_group::Request {
        projects: vec![
            project_group::ExpectedProject { id: "P1".into(), revision: 1 },
            project_group::ExpectedProject { id: "P2".into(), revision: 1 },
        ],
        options_from: "P1".into(),
        data_date: None,
    };
    // The ordinary saved Schedule still refuses.
    assert_eq!(project_group::schedule_saved(&mut db, request()).err().unwrap(), project_group::GROUP_LEVELING_REVIEW_REQUIRED);
    assert_eq!((db.history("P1").unwrap(), db.history("P2").unwrap()), (vec![1], vec![1]));
    // Preview is read-only.
    let preview = review::preview_saved(&db, request()).unwrap();
    assert_eq!((db.history("P1").unwrap(), db.history("P2").unwrap()), (vec![1], vec![1]));
    // A wrong identity saves nothing; the previewed one saves both members in one commit.
    let wrong = "0".repeat(64);
    assert!(review::commit_saved(&mut db, request(), &wrong).is_err());
    assert_eq!((db.history("P1").unwrap(), db.history("P2").unwrap()), (vec![1], vec![1]));
    let saved = review::commit_saved(&mut db, request(), preview.preview_sha256()).unwrap();
    assert_eq!(saved.len(), 2);
    for id in ["P1", "P2"] {
        assert_eq!(db.history(id).unwrap(), vec![2, 1], "history lists the newest revision first");
        assert!(db.load(id).unwrap().state.accepted_leveling.as_ref().unwrap().proposal.open_group.is_some());
    }
    let _ = (&mut a, &mut b);
}
