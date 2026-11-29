//! Retained Logic on a project made in Sam on the rules, progressed out of sequence through the
//! reviewed progress route, and the start-to-start lag origin (C3b). Since Run 7 E1 a new project
//! starts on the rules with the defaults these values assume (Early Start lag origin, Finish
//! Float), so no conversion step precedes the progress; a legacy project takes no Schedule until its
//! reviewed conversion (last test).
//! Each expected value is worked by hand from the rules.
//! Calendar: Monday to Friday, 08:00-12:00 and 13:00-17:00 (8 working hours a day).
//! Data Date: Tuesday 5 January 2027 08:00. Planned start: Monday 4 January 2027 08:00.
use sam_commands::{Session, activity_network, lan::ProjectRevision, new_document};
use sam_domain::schedule::ScheduleSettings;
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn progress(id: &str, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Value {
    json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining})
}
fn started(id: &str, start: &str, remaining: u32) -> Value {
    progress(id, "in_progress", Some(start), None, remaining)
}
fn stage(p: &ProjectRevision, changes: Vec<Value>) -> Result<Session, String> {
    let request: activity_network::Request = serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes})).unwrap();
    activity_network::stage(p.clone(), &request)
}
/// A new project of tasks and links (type, lag in hours), unprogressed, scheduled on the rules
/// it starts on.
fn on_compat_rules(tasks: &[(&str, u32)], links: &[(&str, &str, &str, i32)]) -> ProjectRevision {
    let mut s = Session::new(new_document("RL", "Retained logic", "2027-01-04 08:00").unwrap()).unwrap();
    assert!(sam_commands::uses_compat_rules(s.document()));
    cmd(&mut s, json!({"command":"project_details","name":"Retained logic","planned_start":"2027-01-04 08:00","data_date":"2027-01-05 08:00"}));
    for (id, hours) in tasks {
        cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours,"activity_type":"task_dependent"}));
    }
    for (p, q, kind, lag) in links {
        cmd(&mut s, json!({"command":"add_relationship","predecessor":p,"successor":q,"relationship_type":kind,"lag_hours":lag}));
    }
    s.schedule().unwrap();
    ProjectRevision { revision: 2, state: s.state().clone() }
}
/// Progress through the reviewed route, then one Schedule under the rules.
fn scheduled(p: &ProjectRevision, changes: Vec<Value>) -> Session {
    let mut s = stage(p, changes).unwrap();
    s.schedule().unwrap();
    s
}
fn row(s: &Session, id: &str, field: &str) -> String {
    s.state().displayed_calculation().unwrap().activities.iter().find(|r| r.key.activity == id).unwrap().values.get(field).cloned().unwrap_or_default()
}
fn span(s: &Session, id: &str) -> (String, String) {
    (row(s, id, "early_start_date"), row(s, id, "early_end_date"))
}
fn at(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

#[test]
fn a_started_successor_waits_for_its_unfinished_predecessor_and_the_floats_follow() {
    // A (16 h) -> B (16 h), plus a free task C (8 h). A was started Monday with 8 h left; B was
    // started Tuesday (before A finished) with 8 h left. Retained Logic keeps B behind A.
    let p = on_compat_rules(&[("A", 16), ("B", 16), ("C", 8)], &[("A", "B", "FS", 0)]);
    let s = scheduled(&p, vec![started("A", "2027-01-04 08:00", 8), started("B", "2027-01-05 08:00", 8)]);
    assert_eq!(span(&s, "A"), at("2027-01-05 08:00", "2027-01-05 17:00"));
    assert_eq!(span(&s, "B"), at("2027-01-06 08:00", "2027-01-06 17:00"));
    assert_eq!((row(&s, "A", "total_float_hr_cnt"), row(&s, "B", "total_float_hr_cnt")), ("0".into(), "0".into()));
    // The free task finishes Tuesday and the project ends Wednesday: 8 h of float.
    assert_eq!(span(&s, "C"), at("2027-01-05 08:00", "2027-01-05 17:00"));
    assert_eq!(row(&s, "C", "total_float_hr_cnt"), "8");
    // The actuals and the stored remaining work are not moved by the calculation.
    let doc = s.document();
    let b = doc.input.activities.iter().find(|a| a.id == "B").unwrap();
    assert_eq!((b.actual_start.as_deref(), b.status.as_str()), (Some("2027-01-05 08:00"), "in_progress"));
}

#[test]
fn a_finished_predecessor_releases_the_successor_after_the_lag_still_to_elapse() {
    // A (8 h) -FS 16 h-> B (16 h). A finished Monday; the Data Date is Tuesday 08:00, so no work
    // time has passed since it finished and the whole 16 h of lag is still to run: Tuesday and
    // Wednesday. B starts Thursday.
    let p = on_compat_rules(&[("A", 8), ("B", 16)], &[("A", "B", "FS", 16)]);
    let s = scheduled(&p, vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0)]);
    assert_eq!(span(&s, "B"), at("2027-01-07 08:00", "2027-01-08 17:00"));
    assert_eq!((row(&s, "A", "total_float_hr_cnt"), row(&s, "A", "early_start_date")), ("".into(), "2027-01-05 08:00".into()));
}

#[test]
fn a_started_successor_of_a_start_link_waits_for_a_predecessor_that_has_not_started() {
    // X (24 h) -> A (8 h) -SS 0-> B (8 h). X is running (24 h left) so A cannot start before
    // Friday 8 January; B was started Monday out of sequence and waits for A's start.
    let p = on_compat_rules(&[("X", 32), ("A", 8), ("B", 16)], &[("X", "A", "FS", 0), ("A", "B", "SS", 0)]);
    let s = scheduled(&p, vec![started("X", "2027-01-04 08:00", 24), started("B", "2027-01-04 08:00", 8)]);
    assert_eq!(span(&s, "A"), at("2027-01-08 08:00", "2027-01-08 17:00"));
    assert_eq!(span(&s, "B"), at("2027-01-08 08:00", "2027-01-08 17:00"));
}

#[test]
fn a_finish_link_holds_a_started_successors_finish_after_the_predecessors_finish_plus_lag() {
    // A and B both started Monday, 8 h left each (Tuesday). FF 8 h: B cannot finish before
    // Wednesday 17:00, so its remaining work runs Wednesday.
    let p = on_compat_rules(&[("A", 16), ("B", 16)], &[("A", "B", "FF", 8)]);
    let s = scheduled(&p, vec![started("A", "2027-01-04 08:00", 8), started("B", "2027-01-04 08:00", 8)]);
    assert_eq!(span(&s, "A"), at("2027-01-05 08:00", "2027-01-05 17:00"));
    assert_eq!(span(&s, "B").1, "2027-01-06 17:00");
}

#[test]
fn a_start_to_finish_link_from_a_started_predecessor_counts_the_lag_less_the_work_already_done() {
    // A started Monday with 8 h left. B (8 h, not started) SF 32 h from A: 8 h of the lag have
    // passed since A's actual start, 24 h remain from A's remaining start (Tuesday 08:00), so B
    // finishes Thursday 17:00 and starts Thursday 08:00.
    let p = on_compat_rules(&[("A", 16), ("B", 8)], &[("A", "B", "SF", 32)]);
    let s = scheduled(&p, vec![started("A", "2027-01-04 08:00", 8)]);
    assert_eq!(span(&s, "B"), at("2027-01-07 08:00", "2027-01-07 17:00"));
}

/// X (32 h) -> A (16 h) -SS 24 h-> B (16 h). X runs (24 h left from Tuesday: ends Thursday), so
/// A's remaining 8 h cannot start before Friday 8 January; B has not started.
fn lag_origin_network() -> (ProjectRevision, Vec<Value>) {
    let p = on_compat_rules(&[("X", 32), ("A", 16), ("B", 16)], &[("X", "A", "FS", 0), ("A", "B", "SS", 24)]);
    (p, vec![started("X", "2027-01-04 08:00", 24), started("A", "2027-01-04 08:00", 8)])
}

#[test]
fn the_early_start_origin_counts_the_start_to_start_lag_from_the_predecessors_remaining_start() {
    let (p, progress) = lag_origin_network();
    let s = scheduled(&p, progress);
    assert_eq!(p.state.document.settings.start_to_start_lag_from, "early_start");
    // 8 h of the 24 h lag have passed since A's actual start; 16 h remain from Friday 08:00,
    // so B starts Tuesday 12 January 08:00 (Friday, Monday).
    assert_eq!(span(&s, "A"), at("2027-01-08 08:00", "2027-01-08 17:00"));
    assert_eq!(span(&s, "B"), at("2027-01-12 08:00", "2027-01-13 17:00"));
}

#[test]
fn the_actual_start_origin_counts_the_full_lag_from_the_predecessors_actual_start() {
    let (p, progress) = lag_origin_network();
    let mut options: ScheduleSettings = p.state.document.settings.clone();
    options.start_to_start_lag_from = "actual_start".into();
    let set = stage(&p, vec![json!({"command":"save_schedule_options","settings":options})]).expect("the lag origin is admitted on the source rules");
    assert_eq!(set.document().settings.start_to_start_lag_from, "actual_start");
    let p2 = ProjectRevision { revision: 3, state: set.state().clone() };
    let s = scheduled(&p2, progress);
    // 24 h from A's actual start Monday 4 January 08:00 is Thursday 7 January 08:00, which is
    // after the Data Date: B starts then, before A's remaining work.
    assert_eq!(span(&s, "A"), at("2027-01-08 08:00", "2027-01-08 17:00"));
    assert_eq!(span(&s, "B"), at("2027-01-07 08:00", "2027-01-08 17:00"));
}

#[test]
fn the_default_progress_option_stays_retained_logic_and_an_unknown_progress_option_is_refused() {
    let (p, _) = lag_origin_network();
    assert_eq!(p.state.document.settings.progress_mode, "retained_logic");
    for mode in ["bad_mode"] {
        let mut options = p.state.document.settings.clone();
        options.progress_mode = mode.into();
        let error = stage(&p, vec![json!({"command":"save_schedule_options","settings":options})]).err().unwrap();
        assert!(error.contains("When scheduling progressed activities use") && error.contains("Nothing was saved"), "{error}");
    }
}

#[test]
fn the_lag_origin_decides_a_start_to_finish_link_from_a_predecessor_held_past_the_data_date() {
    // X (32 h) -> A (16 h) -SF 40 h-> B (8 h). A started Monday and is held to Friday 8 January
    // by X (24 h left from Tuesday). Early Start: 8 h of lag have passed, 32 h remain from A's
    // remaining start (Friday 08:00): B finishes Wednesday 13 January 17:00. Actual Start: a
    // Start-to-Finish link from a started predecessor whose remaining work is held past the Data
    // Date counts the full 40 h from that delayed start (the engine's rule from the retained
    // a reference case; no Retained Logic case shows it): Friday 8 January 08:00 plus 40 h is
    // Thursday 14 January 17:00.
    let p = on_compat_rules(&[("X", 32), ("A", 16), ("B", 8)], &[("X", "A", "FS", 0), ("A", "B", "SF", 40)]);
    let progress = vec![started("X", "2027-01-04 08:00", 24), started("A", "2027-01-04 08:00", 8)];
    let early = scheduled(&p, progress.clone());
    assert_eq!(span(&early, "B"), at("2027-01-13 08:00", "2027-01-13 17:00"));
    let mut options: ScheduleSettings = p.state.document.settings.clone();
    options.start_to_start_lag_from = "actual_start".into();
    let set = stage(&p, vec![json!({"command":"save_schedule_options","settings":options})]).unwrap();
    let actual = scheduled(&ProjectRevision { revision: 3, state: set.state().clone() }, progress);
    assert_eq!(span(&actual, "B"), at("2027-01-14 08:00", "2027-01-14 17:00"));
}

#[test]
fn a_schedule_that_carries_the_lag_origin_and_a_stale_or_refused_save_follow_the_same_table() {
    use sam_commands::lan;
    let (p, progress) = lag_origin_network();
    let staged = stage(&p, progress).unwrap();
    let progressed = ProjectRevision { revision: 3, state: staged.state().clone() };
    let mut options: ScheduleSettings = progressed.state.document.settings.clone();
    options.start_to_start_lag_from = "actual_start".into();
    // The server's Schedule route that carries options takes the admitted origin and uses it.
    let request = lan::ScheduleRequest { expected_revision: 3, edit: None, data_date: None, options: Some(options.clone()) };
    let scheduled = lan::schedule_project(progressed.clone(), request, Default::default()).unwrap();
    let b = scheduled.calculation.as_ref().unwrap().activities.iter().find(|r| r.key.activity == "B").unwrap();
    assert_eq!((b.values["early_start_date"].as_str(), b.values["early_end_date"].as_str()), ("2027-01-07 08:00", "2027-01-08 17:00"));
    assert_eq!(scheduled.document.settings.start_to_start_lag_from, "actual_start");
    // A stale revision writes nothing and a still-refused option is refused whatever carries it.
    let stale = lan::ScheduleRequest { expected_revision: 2, edit: None, data_date: None, options: Some(options.clone()) };
    assert!(lan::schedule_project(progressed.clone(), stale, Default::default()).unwrap_err().contains("has changed"));
    options.progress_mode = "bad_mode".into();
    let refused = lan::ScheduleRequest { expected_revision: 3, edit: None, data_date: None, options: Some(options) };
    assert!(lan::schedule_project(progressed, refused, Default::default()).unwrap_err().contains("When scheduling progressed activities use"));
}

/// A legacy copy of the lag-origin network: a project an earlier build saved on Sam's own rules
/// (no rules identifier, no native provenance record), the state compat_adoption_contract also uses.
fn legacy_lag_network() -> ProjectRevision {
    let mut s = Session::new(new_document("RL", "Retained logic", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Retained logic","planned_start":"2027-01-04 08:00","data_date":"2027-01-05 08:00"}));
    for (id, hours) in [("X", 32), ("A", 16), ("B", 16)] {
        cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours,"activity_type":"task_dependent"}));
    }
    cmd(&mut s, json!({"command":"add_relationship","predecessor":"X","successor":"A","relationship_type":"FS","lag_hours":0}));
    cmd(&mut s, json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"SS","lag_hours":24}));
    let mut state = s.state().clone();
    state.document.native_compat = None;
    state.document.settings = sam_commands::default_settings("RL");
    ProjectRevision { revision: 1, state }
}

/// Sam's own engine was retired in Run 7 E3 (its out-of-sequence refusals and its narrower option
/// table went with it). A legacy project keeps its progress and takes no Schedule until its
/// reviewed conversion (E2), which carries the progress forward to the rules.
#[test]
fn a_legacy_project_keeps_its_progress_and_takes_no_schedule_until_its_reviewed_conversion() {
    let n = legacy_lag_network();
    assert!(sam_commands::compat_conversion::is_legacy(&n.state.document));
    let mut s = stage(&n, vec![started("X", "2027-01-04 08:00", 24)]).unwrap();
    let before = serde_json::to_value(s.state()).unwrap();
    let error = s.schedule().unwrap_err();
    assert!(error.contains("Convert to Source Rules"), "{error}");
    assert_eq!(serde_json::to_value(s.state()).unwrap(), before, "a refused Schedule writes nothing");
    let progressed = ProjectRevision { revision: 2, state: s.state().clone() };
    let mut converted = stage(&progressed, vec![json!({"command":"convert_to_source_rules"})]).unwrap();
    assert!(sam_commands::uses_compat_rules(converted.document()));
    assert_eq!(json!(converted.document().input), json!(progressed.state.document.input), "progress is carried verbatim");
    converted.schedule().unwrap();
    assert_eq!(span(&converted, "X"), at("2027-01-05 08:00", "2027-01-07 17:00"));
}
