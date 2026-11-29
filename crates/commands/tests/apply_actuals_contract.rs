//! Apply Actuals (CONTROLS-012-APPLY-ACTUALS): planned work up to a new Data Date becomes
//! progress through the reviewed progress route, then the project is scheduled at that date.
use sam_commands::{Command, ReviewRoute, Session, activity_network, apply_actuals, lan::ProjectRevision, new_document, resource_network};
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
fn apply_request(revision: i64, date: &str) -> activity_network::Request {
    serde_json::from_value(json!({"expected_revision": revision, "changes": [{"command":"apply_actuals","data_date":date}]})).unwrap()
}
/// Monday 2027-01-04 08:00 is the Data Date. A (16h) -> B (16h) -> C (8h) and an independent E (8h).
/// Calendar 08:00-12:00 and 13:00-17:00, Monday to Friday. Scheduled, then stored.
fn stored() -> ProjectRevision {
    let mut s = Session::new(new_document("AA", "Apply actuals", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Apply actuals","planned_start":"2027-01-04 08:00","data_date":"2027-01-04 08:00"})).unwrap();
    for (id, hours) in [("A", 16), ("B", 16), ("C", 8), ("E", 8)] {
        cmd(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours})).unwrap();
    }
    cmd(&mut s, json!({"command":"link","predecessor":"A","successor":"B"})).unwrap();
    cmd(&mut s, json!({"command":"link","predecessor":"B","successor":"C"})).unwrap();
    s.schedule().unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn the(s: &Session, id: &str) -> sam_domain::schedule::Activity {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap().clone()
}
fn dates(s: &Session, id: &str) -> (String, String) {
    let r = s.state().calculation.as_ref().unwrap().activities.iter().find(|r| r.key.activity == id).unwrap();
    (r.values["early_start_date"].clone(), r.values["early_end_date"].clone())
}
fn staged(p: &ProjectRevision, date: &str) -> Result<Session, String> {
    activity_network::stage(p.clone(), &apply_request(p.revision, date))
}
fn next(s: &Session, revision: i64) -> ProjectRevision {
    ProjectRevision { revision, state: s.state().clone() }
}

#[test]
fn a_generic_route_refuses_apply_actuals_and_writes_nothing() {
    let p = stored();
    let mut s = Session::from_persisted_state(p.state.clone(), p.revision).unwrap();
    let before = json!(s.state());
    let error = cmd(&mut s, json!({"command":"apply_actuals","data_date":"2027-01-06 12:00"})).unwrap_err();
    assert!(error.contains("preview-network") && error.contains("Nothing was changed"), "{error}");
    assert_eq!(json!(s.state()), before);
}

#[test]
fn the_plan_lists_each_activity_state_and_the_preview_writes_nothing() {
    let p = stored();
    let plan = apply_actuals::plan(&p.state, "2027-01-06 12:00").unwrap();
    assert_eq!((plan.data_date_before.as_str(), plan.data_date_after.as_str()), ("2027-01-04 08:00", "2027-01-06 12:00"));
    let rows: Vec<_> = plan.rows.iter().map(|r| (r.activity_id.as_str(), r.outcome)).collect();
    assert_eq!(rows, [("A", "Finished"), ("B", "Started"), ("E", "Finished")]);
    assert_eq!(plan.unchanged, 1, "C is not due");
    let a = &plan.rows[0];
    assert_eq!((a.after.actual_start.as_deref(), a.after.actual_finish.as_deref(), a.after.remaining_duration_hours), (Some("2027-01-04 08:00"), Some("2027-01-05 17:00"), Some(0)));
    // B spans the date: it started at its planned start and has 4 + 8 hours left.
    let b = &plan.rows[1];
    assert_eq!((b.after.status.as_str(), b.after.actual_start.as_deref(), b.after.actual_finish.clone(), b.after.remaining_duration_hours), ("in_progress", Some("2027-01-06 08:00"), None, Some(12)));
    // Reading the plan changed nothing.
    assert_eq!(json!(Session::from_persisted_state(p.state.clone(), 1).unwrap().state()), json!(p.state));
}

#[test]
fn the_staged_change_equals_the_plan_and_schedules_at_the_new_date() {
    let p = stored();
    let planned_b = dates(&Session::from_persisted_state(p.state.clone(), 1).unwrap(), "B");
    let s = staged(&p, "2027-01-06 12:00").unwrap();
    assert_eq!(s.document().input.project.data_date, "2027-01-06 12:00");
    let (a, b, c, e) = (the(&s, "A"), the(&s, "B"), the(&s, "C"), the(&s, "E"));
    assert_eq!((a.status.as_str(), a.actual_start.as_deref(), a.actual_finish.as_deref()), ("completed", Some("2027-01-04 08:00"), Some("2027-01-05 17:00")));
    assert_eq!((e.status.as_str(), e.actual_finish.as_deref()), ("completed", Some("2027-01-04 17:00")));
    assert_eq!((b.status.as_str(), b.actual_start.as_deref(), b.remaining_duration_hours.unwrap().to_string()), ("in_progress", Some("2027-01-06 08:00"), "12".into()));
    assert_eq!((c.status.as_str(), c.actual_start.clone()), ("not_started", None));
    // The calculation after it is current, and B still finishes when it was planned to.
    assert_eq!(dates(&s, "B").1, planned_b.1);
    assert_eq!(dates(&s, "C"), ("2027-01-08 08:00".into(), "2027-01-08 17:00".into()));
    // Preview left the stored project alone, and the same request gives the same state.
    assert_eq!(json!(Session::from_persisted_state(p.state.clone(), 1).unwrap().state()), json!(p.state));
    assert_eq!(json!(staged(&p, "2027-01-06 12:00").unwrap().state()), json!(s.state()));
}

#[test]
fn a_repeat_with_nothing_to_apply_is_refused_and_a_later_date_advances_in_progress_work() {
    let p = stored();
    let first = staged(&p, "2027-01-06 12:00").unwrap();
    let p2 = next(&first, 2);
    let error = staged(&p2, "2027-01-06 12:00").err().unwrap();
    assert!(error.contains("Nothing to apply") && error.contains("Nothing was changed"), "{error}");
    // 2027-01-07 10:00: B (in progress, remaining start 01-06 13:00) has 2 + 4 hours left to 17:00 on 01-07.
    let second = staged(&p2, "2027-01-07 10:00").unwrap();
    let b = the(&second, "B");
    assert_eq!((b.status.as_str(), b.actual_start.as_deref(), b.remaining_duration_hours.unwrap().to_string()), ("in_progress", Some("2027-01-06 08:00"), "6".into()));
    // Past B's planned finish it completes at that planned finish.
    let third = staged(&p2, "2027-01-08 09:00").unwrap();
    let (b, c) = (the(&third, "B"), the(&third, "C"));
    assert_eq!((b.status.as_str(), b.actual_finish.as_deref()), ("completed", Some("2027-01-07 17:00")));
    assert_eq!((c.status.as_str(), c.actual_start.as_deref(), c.remaining_duration_hours.unwrap().to_string()), ("in_progress", Some("2027-01-08 08:00"), "7".into()));
}

#[test]
fn a_date_the_route_cannot_apply_is_refused_in_words_with_nothing_written() {
    let p = stored();
    // A new project is on the rules (Run 7 E1), which take a Data Date to the minute (B09); the
    // whole-hour refusal belongs to Sam's own rules, whose legacy projects take no Apply Actuals
    // until their reviewed conversion. What the route still cannot write is refused: here B's
    // remaining work after 09:30 is 14.5 hours, not whole hours.
    let cases = [
        ("2027-01-03 08:00", "earlier than the project's Data Date"),
        ("2027-01-06 09:30", "not whole hours"),
        ("2027-01-06", "YYYY-MM-DD HH:MM"),
        ("2027-02-30 08:00", "Invalid date"),
    ];
    for (date, words) in cases {
        let error = staged(&p, date).err().unwrap_or_else(|| panic!("accepted {date}"));
        assert!(error.contains(words) && error.contains("Nothing was changed"), "{date}: {error}");
    }
    // 12:30 falls in the lunch break, so B's remaining work (13:00 to Thursday 17:00) is 12 whole hours.
    let minute = staged(&p, "2027-01-06 12:30").unwrap();
    assert_eq!(minute.document().input.project.data_date, "2027-01-06 12:30");
    assert_eq!(the(&minute, "B").remaining_duration_hours.unwrap().to_string(), "12");
    // Same date as the Data Date and nothing started yet: nothing to apply.
    assert!(staged(&p, "2027-01-04 08:00").err().unwrap().contains("Nothing to apply"));
    // No calculation, or a stale one.
    let mut unscheduled = p.clone();
    unscheduled.state.calculation = None;
    assert!(staged(&unscheduled, "2027-01-06 12:00").err().unwrap().contains("Schedule the project first"));
    let mut stale = p.clone();
    stale.state.document.input.activities[0].duration_hours = sam_domain::schedule::Hours::from_whole(24);
    // A stored state whose input moved after its calculation is not a saved state: the route refuses it before any plan.
    assert!(staged(&stale, "2027-01-06 12:00").is_err());
    // A request that carries other changes, or a schedule of its own, is refused.
    let mixed: activity_network::Request = serde_json::from_value(json!({"expected_revision":1,"changes":[
        {"command":"apply_actuals","data_date":"2027-01-06 12:00"},
        {"command":"activity_progress","id":"A","status":"not_started","actual_start":null,"actual_finish":null,"remaining_duration_hours":16}]})).unwrap();
    assert!(activity_network::stage(p.clone(), &mixed).err().unwrap().contains("its own change"));
    let stale_revision = apply_request(2, "2027-01-06 12:00");
    assert!(activity_network::stage(p.clone(), &stale_revision).err().unwrap().contains("Revision conflict"));
    assert_eq!(json!(Session::from_persisted_state(p.state.clone(), 1).unwrap().state()), json!(p.state));
}

#[test]
fn what_the_progress_route_refuses_is_refused_at_preview_and_names_the_activity() {
    // Sam's own rules refused progress on a constrained activity and on a due milestone. Since E1/E3 new projects
    // use the rules and a legacy project cannot be scheduled (so Apply Actuals, which needs a current
    // calculation, never reaches those refusals). On the rules both are progressed.
    let mut s = Session::from_persisted_state(stored().state, 1).unwrap();
    let mut state = s.state().clone();
    state.calculation = None;
    s = Session::from_persisted_state(state, 1).unwrap();
    cmd(&mut s, json!({"command":"start_on_or_after","id":"E","date":"2027-01-04 08:00"})).unwrap();
    s.schedule().unwrap();
    let p = next(&s, 2);
    let applied = staged(&p, "2027-01-06 12:00").unwrap();
    assert_eq!(the(&applied, "E").status, "completed");
    assert_eq!(json!(Session::from_persisted_state(p.state.clone(), 2).unwrap().state()), json!(p.state), "the Preview wrote nothing");
    // A milestone that is due is left Not Started by Apply Actuals (the 25.12 release behaviour); Update Progress finishes it.
    let mut s = Session::from_persisted_state(stored().state, 1).unwrap();
    let mut state = s.state().clone();
    state.calculation = None;
    s = Session::from_persisted_state(state, 1).unwrap();
    cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"M","name":"M","wbs":"ROOT","activity_type":"start_milestone","duration_hours":0})).unwrap();
    s.schedule().unwrap();
    let applied = staged(&next(&s, 2), "2027-01-06 12:00").unwrap();
    assert_eq!(the(&applied, "M").status, "not_started");
    // What the route still refuses is refused at Preview, names the activity and changes nothing: at 09:30 B has
    // 14.5 hours left, which the route cannot write as whole hours; a Data Date before the project's is refused too.
    let error = staged(&p, "2027-01-06 09:30").err().unwrap();
    assert!(error.contains("Activity B:") && error.contains("not whole hours") && error.contains("Nothing was changed"), "{error}");
    let error = staged(&p, "2027-01-01 08:00").err().unwrap();
    assert!(error.contains("earlier than the project's Data Date") && error.contains("Nothing was changed"), "{error}");
    assert_eq!(json!(Session::from_persisted_state(p.state.clone(), 2).unwrap().state()), json!(p.state), "the refusals wrote nothing");
}

fn assigned(planned: &str, hours: u32) -> ProjectRevision {
    let mut s = Session::new(new_document("AS", "Apply actuals assigned", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Apply actuals assigned","planned_start":"2027-01-04 08:00","data_date":"2027-01-04 08:00"})).unwrap();
    cmd(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":hours})).unwrap();
    let p0 = ProjectRevision { revision: 1, state: s.state().clone() };
    let setup: resource_network::Request = serde_json::from_value(json!({"expected_revision":1,"changes":[
        {"command":"add_resource","id":"R1","name":"R1","resource_type":"labor"},
        {"command":"add_resource_assignment","activity_id":"A","resource_id":"R1","planned_units_hours":planned,"remaining_units_hours":planned}],"schedule":true})).unwrap();
    let staged = resource_network::stage(p0, &setup).unwrap();
    ProjectRevision { revision: 1, state: staged.state().clone() }
}

#[test]
fn assignment_hours_move_from_remaining_to_actual_by_the_work_done() {
    let p = assigned("16", 16);
    // 2027-01-05 08:00: one of two days is behind it.
    let plan = apply_actuals::plan(&p.state, "2027-01-05 08:00").unwrap();
    let row = &plan.rows[0];
    assert_eq!((row.outcome, row.after.remaining_duration_hours), ("Started", Some(8)));
    let r = &row.assignments[0];
    assert_eq!((r.actual_hours_before.as_str(), r.actual_hours_after.as_str(), r.remaining_hours_before.as_str(), r.remaining_hours_after.as_str()), ("0", "8", "16", "8"));
    let s = staged(&p, "2027-01-05 08:00").unwrap();
    let a = the(&s, "A");
    let value = sam_domain::assignments::ResourceAssignment::read(&a.resources[0]).unwrap();
    assert_eq!((value.actual_units_hours.as_deref(), value.remaining_units_hours.as_str(), value.planned_units_hours.as_str()), (Some("8"), "8", "16"));
    // Finished: everything remaining becomes actual.
    let done = staged(&p, "2027-01-06 08:00").unwrap();
    let value = sam_domain::assignments::ResourceAssignment::read(&the(&done, "A").resources[0]).unwrap();
    assert_eq!((the(&done, "A").status.as_str(), value.actual_units_hours.as_deref(), value.remaining_units_hours.as_str()), ("completed", Some("16"), "0"));
}

#[test]
fn assignment_hours_that_do_not_split_exactly_are_refused_naming_the_resource() {
    // A third of the work is done: 10 hours do not divide into thirds.
    let p = assigned("10", 24);
    let error = staged(&p, "2027-01-05 08:00").err().unwrap();
    assert!(error.contains("Activity A") && error.contains("R1") && error.contains("do not split exactly"), "{error}");
}

#[test]
fn the_standalone_desktop_review_applies_exactly_the_preview_as_one_undo_step() {
    let p = stored();
    let mut s = Session::from_persisted_state(p.state.clone(), 1).unwrap();
    s.allow_direct_family_editing();
    let before = json!(s.state());
    let ReviewRoute::Review(preview) = s.route_for_review(Command::ApplyActuals { data_date: "2027-01-06 12:00".into() }).unwrap() else { panic!("not reviewed") };
    assert!(!preview.lines().is_empty());
    // Review wrote nothing.
    assert_eq!(json!(s.state()), before);
    s.apply_review_preview(preview).unwrap();
    assert_eq!(the(&s, "B").status, "in_progress");
    assert_eq!(json!(s.state()), json!(staged(&p, "2027-01-06 12:00").unwrap().state()).clone());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before, "one Undo restores the prior state exactly");
    assert!(!s.undo(), "Apply Actuals was one step");
}

/// The same project with a start milestone M. A new project starts on the rules (Run 7 E1), so
/// no conversion step is needed (or admitted: conversion is for legacy projects only).
fn on_compat_rules() -> ProjectRevision {
    let mut s = Session::from_persisted_state(stored().state, 1).unwrap();
    let mut state = s.state().clone();
    state.calculation = None;
    s = Session::from_persisted_state(state, 1).unwrap();
    cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"M","name":"M","wbs":"ROOT","activity_type":"start_milestone","duration_hours":0})).unwrap();
    s.schedule().unwrap();
    assert!(sam_commands::uses_compat_rules(s.document()));
    next(&s, 2)
}

#[test]
fn on_the_compat_rules_a_due_milestone_is_finished_at_its_date_and_a_spanning_activity_is_refused() {
    let p = on_compat_rules();
    // Everything planned up to Wednesday 08:00 is behind the date: A, E and the milestone; B starts then.
    let s = staged(&p, "2027-01-06 08:00").unwrap();
    let m = the(&s, "M");
    assert_eq!((m.status.as_str(), m.actual_start.as_deref(), m.actual_finish.as_deref()), ("not_started", None, None), "Apply Actuals does not progress a milestone");
    assert_eq!(the(&s, "A").status, "completed");
    assert_eq!(the(&s, "B").status, "not_started");
    assert_eq!(s.document().input.project.data_date, "2027-01-06 08:00");
    // no longer refused).
    let spanning = staged(&p, "2027-01-06 12:00").unwrap();
    assert_eq!(the(&spanning, "B").status, "in_progress");
    // Minute actual dates are kept as the plan has them.
    assert_eq!(the(&s, "E").actual_finish.as_deref(), Some("2027-01-04 17:00"));
}

/// The 25.12 release recapture: the same Apply Actuals leaves a due milestone Not Started
/// without Auto Compute Actuals and completes it at its date with it; the other activities progress either way.
#[test]
fn a_due_milestone_is_finished_by_apply_actuals_only_with_auto_compute_actuals() {
    let p = on_compat_rules();
    let mut s = Session::from_persisted_state(p.state.clone(), p.revision).unwrap();
    cmd(&mut s, json!({"command":"set_activity_auto_compute_actuals","id":"M","enabled":true})).unwrap();
    s.schedule().unwrap();
    let p = next(&s, 3);
    let done = staged(&p, "2027-01-06 08:00").unwrap();
    let m = the(&done, "M");
    assert_eq!((m.status.as_str(), m.actual_finish.is_some()), ("completed", true), "Auto Compute Actuals: the due milestone is completed");
    assert_eq!(the(&done, "A").status, "completed");
    assert_eq!(the(&done, "B").status, "not_started");
}
