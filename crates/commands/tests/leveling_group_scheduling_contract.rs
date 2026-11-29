//! LEV-3A (SCHEDULE-006, part 2): Level resources during scheduling for an open-project group
//! follows the options source project; the group is leveled together after every member is
//! calculated. Group Schedule of projects holding hour assignments is refused by the existing
//! review gate, so the placement itself is covered by the unit tests in
//! crates/commands/src/leveling_group.rs. Written to be run at the end of the whole build.
use sam_commands::{Session, new_document, project_group};

const DATA_DATE: &str = "2026-11-09 08:00";

fn member(id: &str, level: bool, scope: &str) -> Session {
    let mut doc = new_document(id, id, DATA_DATE).unwrap();
    doc.settings.level_during_scheduling = level;
    doc.settings.float_end_date = scope.into();
    let mut s = Session::new(doc).unwrap();
    // The engine schedules 1 to 10000 activities: each member holds one task.
    s.execute(serde_json::from_value(serde_json::json!({"command":"upsert_typed_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8,"activity_type":"task_dependent"})).unwrap()).unwrap();
    s
}

#[test]
fn the_options_source_turns_group_leveling_on_and_every_member_saves_a_group_scenario() {
    let (mut a, mut b) = (member("P1", true, "each_project"), member("P2", false, "each_project"));
    project_group::schedule(&mut [&mut a, &mut b], "P1", None).unwrap();
    for s in [&a, &b] {
        let scenario = s.state().accepted_leveling.as_ref().expect("a scenario");
        assert!(scenario.proposal.open_group.is_some(), "a group scenario");
        assert!(s.state().calculation.is_some(), "ordinary Schedule results stay");
    }
    // The log line comes from the project whose own option is on (the options source here).
    assert!(a.notices().iter().any(|n| n.starts_with("Resources leveled during scheduling across 2 projects")), "{:?}", a.notices());
    // The group scenario is the same for both and lists both projects.
    let group = a.state().accepted_leveling.as_ref().unwrap().proposal.open_group.as_ref().unwrap();
    assert_eq!(group.request.projects.len(), 2);
    assert_eq!(a.state().accepted_leveling.as_ref().unwrap().proposal.open_group, b.state().accepted_leveling.as_ref().unwrap().proposal.open_group);
}

#[test]
fn a_member_with_the_option_on_does_not_level_when_the_options_source_has_it_off() {
    let (mut a, mut b) = (member("P1", false, "each_project"), member("P2", true, "each_project"));
    project_group::schedule(&mut [&mut a, &mut b], "P1", None).unwrap();
    assert!(a.state().accepted_leveling.is_none());
    assert!(b.state().accepted_leveling.is_none(), "the group follows its options source, not each member");
}

#[test]
fn latest_finish_of_all_projects_with_the_option_refuses_before_changing_anything() {
    let (mut a, mut b) = (member("P1", true, "all_projects"), member("P2", true, "all_projects"));
    let before = (serde_json::to_string(a.state()).unwrap(), serde_json::to_string(b.state()).unwrap());
    let error = project_group::schedule(&mut [&mut a, &mut b], "P1", None).unwrap_err();
    assert!(error.contains("latest-finish-of-all-projects"), "{error}");
    assert_eq!((serde_json::to_string(a.state()).unwrap(), serde_json::to_string(b.state()).unwrap()), before);
}

#[test]
fn a_group_without_the_option_schedules_as_before() {
    let (mut a, mut b) = (member("P1", false, "each_project"), member("P2", false, "each_project"));
    project_group::schedule(&mut [&mut a, &mut b], "P1", None).unwrap();
    assert!(a.state().accepted_leveling.is_none() && b.state().accepted_leveling.is_none());
}
