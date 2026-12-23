// LEV-1 (SCHEDULE-006, part 1): "Level resources during scheduling" on Sam's own rules, one project.
// Dates are written by hand from the STANDARD-5D calendar (Monday to Friday, 08:00 to 12:00 and
// 13:00 to 17:00): A and B need 16 h each of one unit-per-hour crew and L is a 40 h driver with no
// resource, so ties at priority 0 level A first, then B (Activity ID order). SAM-only reading of the
// option: no retained case runs it. Written to be run at the end of the whole build.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::leveling::LevelingActivity;
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn setup() -> Session {
    let mut s = Session::new(new_document("LDS1", "Level during scheduling", "2026-11-09 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    apply(&mut s, json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}));
    apply(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}));
    for (id, hours) in [("A", 16), ("B", 16), ("L", 40)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}));
    }
    for id in ["A", "B"] {
        apply(&mut s, json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}));
    }
    s
}
fn with_option(s: &mut Session, on: bool) {
    let mut settings = s.document().settings.clone();
    settings.level_during_scheduling = on;
    s.stage_schedule_options(settings).unwrap();
}
fn row<'a>(s: &'a Session, id: &str) -> &'a LevelingActivity {
    s.state().accepted_leveling.as_ref().unwrap().proposal.report.activities.iter().find(|a| a.activity_id == id).unwrap()
}

#[test]
fn schedule_with_the_option_saves_a_leveling_scenario_and_keeps_the_schedule_dates() {
    let mut s = setup();
    with_option(&mut s, true);
    s.schedule_at("2026-11-09 08:00").unwrap();
    assert!(s.state().calculation.is_some(), "the ordinary Schedule results are still saved");
    assert_eq!((row(&s, "A").proposed_start.as_str(), row(&s, "A").proposed_finish.as_str()), ("2026-11-09 08:00", "2026-11-10 17:00"));
    assert_eq!((row(&s, "B").proposed_start.as_str(), row(&s, "B").proposed_finish.as_str()), ("2026-11-11 08:00", "2026-11-12 17:00"));
    // The Schedule's own dates for B are the unleveled ones.
    assert_eq!(row(&s, "B").baseline_start, "2026-11-09 08:00");
    assert!(s.notices().iter().any(|n| n.starts_with("Resources leveled during scheduling: 1 of 3 activities")), "{:?}", s.notices());
}

#[test]
fn a_second_schedule_keeps_priorities_the_first_scenario_held() {
    let mut s = setup();
    with_option(&mut s, true);
    s.schedule_at("2026-11-09 08:00").unwrap();
    // Same inputs scheduled again: the scenario is rebuilt from its own request and does not change.
    let before = s.state().accepted_leveling.clone();
    s.schedule_at("2026-11-09 08:00").unwrap();
    // The first run saved its results, so only the state hash the scenario was built on moves.
    let strip = |a: Option<sam_domain::leveling::AcceptedLeveling>| a.map(|mut a| { a.proposal.state_sha256.clear(); a });
    assert_eq!(strip(s.state().accepted_leveling.clone()), strip(before));
}

#[test]
fn clearing_the_option_and_scheduling_sets_the_scenario_aside() {
    let mut s = setup();
    with_option(&mut s, true);
    s.schedule_at("2026-11-09 08:00").unwrap();
    with_option(&mut s, false);
    s.schedule_at("2026-11-09 08:00").unwrap();
    assert!(s.state().accepted_leveling.is_none());
    assert!(s.notices().iter().any(|n| n.starts_with("Accepted leveling scenario removed")), "{:?}", s.notices());
}

/// Since 0.4.6 (Mark's CO360 schedules) every link type is leveled; a start-to-start link used to be refused here.
#[test]
fn a_start_to_start_link_is_leveled_during_scheduling() {
    let mut s = setup();
    apply(&mut s, json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"SS","lag_hours":0}));
    with_option(&mut s, true);
    s.schedule_at("2026-11-09 08:00").unwrap();
    // B may start with A, but the one crew is A's until Tuesday evening.
    assert_eq!((row(&s, "A").proposed_start.as_str(), row(&s, "A").proposed_finish.as_str()), ("2026-11-09 08:00", "2026-11-10 17:00"));
    assert_eq!((row(&s, "B").proposed_start.as_str(), row(&s, "B").proposed_finish.as_str()), ("2026-11-11 08:00", "2026-11-12 17:00"));
}

#[test]
fn a_project_on_the_compat_rules_takes_the_option_and_an_options_save_never_changes_the_rules() {
    // Run 7 E1 puts this new project on the rules, and E2 admitted the option there (BUILT-03:
    // inline leveling runs in the command workflow after the CPM pass), as the tests above
    // schedule it. The refusal belonged to the time those projects held no assignments.
    let s = setup();
    let saved = s.document().settings.clone();
    assert_eq!(saved.calculation_rules.as_deref(), Some(sam_engine::compat::RULES));
    let mut settings = saved.clone();
    settings.level_during_scheduling = true;
    sam_commands::schedule_options::admit(&settings, &saved, "LDS1").unwrap();
    // Saving options still never changes how the project is calculated.
    settings.calculation_rules = None;
    let error = sam_commands::schedule_options::admit(&settings, &saved, "LDS1").unwrap_err();
    assert!(error.contains("does not change how this project is calculated"), "{error}");
}
