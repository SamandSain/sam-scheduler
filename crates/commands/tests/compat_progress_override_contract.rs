//! Progress Override on a project made in Sam on the rules, progressed out of sequence through
//! the reviewed progress route (C3c, row SCHEDULE-009-PROGRESS-OVERRIDE-CONVERTED). Since Run 7 E1
//! a new project starts on the rules with the defaults these values assume (Early Start lag
//! origin, Finish Float), so no conversion step precedes the progress; the reviewed conversion of
//! legacy projects is covered by compat_conversion_contract and compat_adoption_contract.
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
    let mut s = Session::new(new_document("PO", "Progress override", "2027-01-04 08:00").unwrap()).unwrap();
    assert!(sam_commands::uses_compat_rules(s.document()));
    assert_eq!((s.document().settings.start_to_start_lag_from.as_str(), s.document().settings.total_float_method.as_str()), ("early_start", "finish_float"));
    cmd(&mut s, json!({"command":"project_details","name":"Progress override","planned_start":"2027-01-04 08:00","data_date":"2027-01-05 08:00"}));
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
fn tf(s: &Session, id: &str) -> String {
    row(s, id, "total_float_hr_cnt")
}
/// The project with Progress Override saved through the reviewed options save.
fn overridden(p: &ProjectRevision) -> ProjectRevision {
    let mut options: ScheduleSettings = p.state.document.settings.clone();
    options.progress_mode = "progress_override".into();
    let set = stage(p, vec![json!({"command":"save_schedule_options","settings":options})]).expect("Progress Override is admitted on the source rules");
    assert_eq!(set.document().settings.progress_mode, "progress_override");
    ProjectRevision { revision: p.revision + 1, state: set.state().clone() }
}
/// Schedule the same progress under Retained Logic and under Progress Override.
fn both(tasks: &[(&str, u32)], links: &[(&str, &str, &str, i32)], progress: Vec<Value>) -> (Session, Session) {
    let p = on_compat_rules(tasks, links);
    let retained = scheduled(&p, progress.clone());
    (retained, scheduled(&overridden(&p), progress))
}

#[test]
fn a_started_successor_ignores_its_unfinished_predecessors_start_link_and_every_float_follows() {
    // A (16 h) -FS-> B (16 h), plus a free task C (8 h). A was started Monday with 8 h left; B was
    // started Tuesday (before A finished) with 8 h left. Retained Logic keeps B behind A (Wednesday).
    // Progress Override drops the link into the started B: B's remaining work restarts at the Data
    // Date beside A's, and the project ends Tuesday with no float anywhere.
    let (retained, over) = both(&[("A", 16), ("B", 16), ("C", 8)], &[("A", "B", "FS", 0)], vec![started("A", "2027-01-04 08:00", 8), started("B", "2027-01-05 08:00", 8)]);
    assert_eq!(span(&retained, "B"), at("2027-01-06 08:00", "2027-01-06 17:00"));
    for id in ["A", "B", "C"] {
        assert_eq!(span(&over, id), at("2027-01-05 08:00", "2027-01-05 17:00"), "{id}");
        assert_eq!(tf(&over, id), "0", "{id}");
    }
    // The stored actuals and remaining work are not moved by the calculation.
    let doc = over.document();
    let b = doc.input.activities.iter().find(|a| a.id == "B").unwrap();
    assert_eq!((b.actual_start.as_deref(), b.status.as_str()), (Some("2027-01-05 08:00"), "in_progress"));
    assert_eq!(serde_json::to_value(b.remaining_duration_hours).unwrap().as_f64(), Some(8.0));
}

#[test]
fn a_started_successor_ignores_a_start_to_start_link_from_work_that_has_not_started() {
    // X (32 h) -> A (8 h) -SS-> B (16 h). X is running (24 h left), so A cannot start before Friday
    // 8 January. B was started Monday out of sequence with 8 h left: Progress Override restarts it
    // at the Data Date (Retained Logic holds it to Friday).
    let (retained, over) = both(&[("X", 32), ("A", 8), ("B", 16)], &[("X", "A", "FS", 0), ("A", "B", "SS", 0)], vec![started("X", "2027-01-04 08:00", 24), started("B", "2027-01-04 08:00", 8)]);
    assert_eq!(span(&retained, "B"), at("2027-01-08 08:00", "2027-01-08 17:00"));
    assert_eq!(span(&over, "A"), at("2027-01-08 08:00", "2027-01-08 17:00"));
    assert_eq!(span(&over, "B"), at("2027-01-05 08:00", "2027-01-05 17:00"));
}

#[test]
fn a_finished_predecessor_releases_a_not_started_successor_after_the_lag_still_to_elapse_and_a_started_one_ignores_it() {
    // A (8 h) -FS 16 h-> B (16 h). A finished Monday; the Data Date is Tuesday 08:00, so the whole
    // 16 h of lag is still to run: B starts Thursday (the same as under Retained Logic).
    let (_, over) = both(&[("A", 8), ("B", 16)], &[("A", "B", "FS", 16)], vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0)]);
    assert_eq!(span(&over, "B"), at("2027-01-07 08:00", "2027-01-08 17:00"));
    // A finished activity has no forecast dates and no float under Progress Override.
    assert_eq!((row(&over, "A", "early_start_date"), row(&over, "A", "early_end_date"), tf(&over, "A")), ("".into(), "".into(), "".into()));
    // The same B started Tuesday with 8 h left ignores the link's lag still to elapse.
    let (retained, over) = both(&[("A", 8), ("B", 16)], &[("A", "B", "FS", 16)], vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0), started("B", "2027-01-05 08:00", 8)]);
    assert_eq!(span(&retained, "B"), at("2027-01-07 08:00", "2027-01-07 17:00"));
    assert_eq!(span(&over, "B"), at("2027-01-05 08:00", "2027-01-05 17:00"));
}

#[test]
fn a_finish_link_still_holds_a_started_successors_finish() {
    // A and B both started Monday, 8 h left each (Tuesday). FF 8 h: B cannot finish before
    // Wednesday 17:00, so its remaining work runs Wednesday (Progress Override keeps finish links).
    let (retained, over) = both(&[("A", 16), ("B", 16)], &[("A", "B", "FF", 8)], vec![started("A", "2027-01-04 08:00", 8), started("B", "2027-01-04 08:00", 8)]);
    for s in [&retained, &over] {
        assert_eq!(span(s, "A"), at("2027-01-05 08:00", "2027-01-05 17:00"));
        assert_eq!(span(s, "B"), at("2027-01-06 08:00", "2027-01-06 17:00"));
    }
}

#[test]
fn a_start_to_start_link_from_a_started_predecessor_no_longer_holds_its_free_float() {
    // A (16 h) started Monday, 8 h left; B (16 h) not started, SS 8 h from A. 8 h of the lag have
    // passed since A's actual start, so B starts with A's remaining work on Tuesday and ends
    // Wednesday, in both methods, and A's total float is 0 (B's start bounds A's late start).
    // Free float is what differs: Retained Logic counts the link (0 h of room before B's start);
    // Progress Override ignores a start link out of an in-progress predecessor, so A's free float
    // runs to the project's end, 8 h (the rules file's Free float line, seen in P20).
    let (retained, over) = both(&[("A", 16), ("B", 16)], &[("A", "B", "SS", 8)], vec![started("A", "2027-01-04 08:00", 8)]);
    for s in [&retained, &over] {
        assert_eq!(span(s, "A"), at("2027-01-05 08:00", "2027-01-05 17:00"));
        assert_eq!(span(s, "B"), at("2027-01-05 08:00", "2027-01-06 17:00"));
        assert_eq!((tf(s, "A"), tf(s, "B")), ("0".into(), "0".into()));
    }
    assert_eq!(row(&retained, "A", "free_float_hr_cnt"), "0");
    assert_eq!(row(&over, "A", "free_float_hr_cnt"), "8");
}

#[test]
fn a_start_to_finish_link_from_a_started_predecessor_counts_the_lag_less_the_work_already_done() {
    // A started Monday with 8 h left. B (8 h, not started) SF 32 h from A: 8 h of the lag have
    // passed since A's actual start, 24 h remain from A's remaining start (Tuesday 08:00), so B
    // finishes Thursday 17:00 and starts Thursday 08:00 (as under Retained Logic).
    let (retained, over) = both(&[("A", 16), ("B", 8)], &[("A", "B", "SF", 32)], vec![started("A", "2027-01-04 08:00", 8)]);
    for s in [&retained, &over] {
        assert_eq!(span(s, "B"), at("2027-01-07 08:00", "2027-01-07 17:00"));
    }
}

#[test]
fn a_lead_on_a_finish_to_start_link_works_the_same_in_both_methods() {
    // A (16 h) started Monday, 8 h left (Tuesday). B (16 h) FS -8 h from A: it may start 8 working
    // hours before A finishes, Tuesday 08:00.
    let (retained, over) = both(&[("A", 16), ("B", 16)], &[("A", "B", "FS", -8)], vec![started("A", "2027-01-04 08:00", 8)]);
    for s in [&retained, &over] {
        assert_eq!(span(s, "B"), at("2027-01-05 08:00", "2027-01-06 17:00"));
    }
}

#[test]
fn a_finished_predecessor_with_no_lag_releases_its_successor_at_the_data_date() {
    let (_, over) = both(&[("A", 8), ("B", 8)], &[("A", "B", "FS", 0)], vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0)]);
    assert_eq!(span(&over, "B"), at("2027-01-05 08:00", "2027-01-05 17:00"));
    assert_eq!(tf(&over, "B"), "0");
}

#[test]
fn the_saved_method_is_kept_by_a_later_progress_step_and_schedules_under_it() {
    let p = overridden(&on_compat_rules(&[("A", 16), ("B", 16)], &[("A", "B", "FS", 0)]));
    let s = scheduled(&p, vec![started("A", "2027-01-04 08:00", 8), started("B", "2027-01-05 08:00", 8)]);
    assert_eq!(s.document().settings.progress_mode, "progress_override");
    assert_eq!(span(&s, "B"), at("2027-01-05 08:00", "2027-01-05 17:00"));
}

#[test]
fn a_schedule_that_carries_progress_override_takes_it_and_a_stale_or_still_refused_save_writes_nothing() {
    use sam_commands::lan;
    let p = on_compat_rules(&[("A", 16), ("B", 16)], &[("A", "B", "FS", 0)]);
    let staged = stage(&p, vec![started("A", "2027-01-04 08:00", 8), started("B", "2027-01-05 08:00", 8)]).unwrap();
    let progressed = ProjectRevision { revision: 3, state: staged.state().clone() };
    let mut options: ScheduleSettings = progressed.state.document.settings.clone();
    options.progress_mode = "progress_override".into();
    let request = lan::ScheduleRequest { expected_revision: 3, edit: None, data_date: None, options: Some(options.clone()) };
    let scheduled = lan::schedule_project(progressed.clone(), request, Default::default()).unwrap();
    let b = scheduled.calculation.as_ref().unwrap().activities.iter().find(|r| r.key.activity == "B").unwrap();
    assert_eq!((b.values["early_start_date"].as_str(), b.values["early_end_date"].as_str()), ("2027-01-05 08:00", "2027-01-05 17:00"));
    assert_eq!(scheduled.document.settings.progress_mode, "progress_override");
    let stale = lan::ScheduleRequest { expected_revision: 2, edit: None, data_date: None, options: Some(options.clone()) };
    assert!(lan::schedule_project(progressed.clone(), stale, Default::default()).unwrap_err().contains("has changed"));
    options.progress_mode = "bad_mode".into();
    let refused = lan::ScheduleRequest { expected_revision: 3, edit: None, data_date: None, options: Some(options) };
    assert!(lan::schedule_project(progressed, refused, Default::default()).unwrap_err().contains("When scheduling progressed activities use"));
}

#[test]
fn an_unknown_progress_option_is_refused_on_the_compat_rules_and_writes_nothing() {
    let p = on_compat_rules(&[("A", 16), ("B", 16)], &[("A", "B", "FS", 0)]);
    let mut options = p.state.document.settings.clone();
    options.progress_mode = "bad_mode".into();
    let error = stage(&p, vec![json!({"command":"save_schedule_options","settings":options})]).err().unwrap();
    assert!(error.contains("When scheduling progressed activities use") && error.contains("Nothing was saved"), "{error}");
    let o = overridden(&p);
    let mut options = o.state.document.settings.clone();
    options.progress_mode = "bad_mode".into();
    assert!(stage(&o, vec![json!({"command":"save_schedule_options","settings":options})]).is_err());
}

#[test]
fn a_project_may_go_back_to_retained_logic_and_a_new_project_takes_progress_override_on_the_compat_rules() {
    let o = overridden(&on_compat_rules(&[("A", 16), ("B", 16)], &[("A", "B", "FS", 0)]));
    let mut options = o.state.document.settings.clone();
    options.progress_mode = "retained_logic".into();
    let back = stage(&o, vec![json!({"command":"save_schedule_options","settings":options})]).unwrap();
    assert_eq!(back.document().settings.progress_mode, "retained_logic");
    // Run 7 E1: a new project starts on the rules, so it takes Progress Override like an imported
    // project (the refusal "Sam's built-in scheduling rules" belonged to the retired engine, E3).
    let mut s = Session::new(new_document("RL", "Native", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8,"activity_type":"task_dependent"}));
    s.schedule().unwrap();
    let native = ProjectRevision { revision: 1, state: s.state().clone() };
    let mut settings = native.state.document.settings.clone();
    settings.progress_mode = "progress_override".into();
    let saved = stage(&native, vec![json!({"command":"save_schedule_options","settings":settings})]).unwrap();
    assert_eq!(saved.document().settings.progress_mode, "progress_override");
    assert_eq!(json!(saved.document().input), json!(native.state.document.input));
}

#[test]
fn the_start_to_start_lag_origin_saves_beside_progress_override_and_agrees_where_the_predecessor_runs_straight_on() {
    // X (32 h) -> A (16 h) -SS 40 h-> B (16 h). A was started Monday out of sequence with 8 h left; under
    // Progress Override the link from X into the started A is dropped, so A's remaining work runs
    // Tuesday. Early Start: 8 h of the lag have passed, 32 h remain from Tuesday 08:00 (Monday 11 January
    // 08:00). Actual Start: 40 h from Monday 4 January 08:00 is the same minute. B runs Monday and Tuesday.
    let p = on_compat_rules(&[("X", 32), ("A", 16), ("B", 16)], &[("X", "A", "FS", 0), ("A", "B", "SS", 40)]);
    let progress = vec![started("X", "2027-01-04 08:00", 24), started("A", "2027-01-04 08:00", 8)];
    for origin in ["early_start", "actual_start"] {
        let mut options: ScheduleSettings = p.state.document.settings.clone();
        options.progress_mode = "progress_override".into();
        options.start_to_start_lag_from = origin.into();
        let set = stage(&p, vec![json!({"command":"save_schedule_options","settings":options})]).expect("both options are admitted together");
        let s = scheduled(&ProjectRevision { revision: 3, state: set.state().clone() }, progress.clone());
        assert_eq!(span(&s, "A"), at("2027-01-05 08:00", "2027-01-05 17:00"), "{origin}");
        assert_eq!(span(&s, "B"), at("2027-01-11 08:00", "2027-01-12 17:00"), "{origin}");
    }
}
