//! Tools > Update Progress (CONTROLS-013): Apply Actuals' progress limited to the selected
//! activities or applied to all due ones, through the reviewed progress route.
use sam_commands::{Command, ReviewRoute, Session, activity_network, apply_actuals, lan::ProjectRevision, new_document, update_progress};
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
fn request(revision: i64, date: &str, ids: Option<Vec<&str>>) -> activity_network::Request {
    let mut change = json!({"command": "update_progress", "data_date": date});
    if let Some(ids) = ids {
        change["activity_ids"] = json!(ids);
    }
    serde_json::from_value(json!({"expected_revision": revision, "changes": [change]})).unwrap()
}
/// Monday 2027-01-04 08:00 Data Date. A (16h) -> B (16h) -> C (8h) and an independent E (8h).
fn stored() -> ProjectRevision {
    let mut s = Session::new(new_document("UP", "Update progress", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Update progress","planned_start":"2027-01-04 08:00","data_date":"2027-01-04 08:00"})).unwrap();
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
fn staged(p: &ProjectRevision, date: &str, ids: Option<Vec<&str>>) -> Result<Session, String> {
    activity_network::stage(p.clone(), &request(p.revision, date, ids))
}

#[test]
fn a_generic_route_refuses_update_progress_and_writes_nothing() {
    let p = stored();
    let mut s = Session::from_persisted_state(p.state.clone(), p.revision).unwrap();
    let before = json!(s.state());
    let error = cmd(&mut s, json!({"command":"update_progress","data_date":"2027-01-06 12:00"})).unwrap_err();
    assert!(error.contains("preview-network") && error.contains("Nothing was changed"), "{error}");
    assert_eq!(json!(s.state()), before);
}

#[test]
fn all_activities_scope_equals_apply_actuals() {
    let p = stored();
    let all = update_progress::plan(&p.state, "2027-01-06 12:00", None).unwrap();
    let apply = apply_actuals::plan(&p.state, "2027-01-06 12:00").unwrap();
    assert_eq!(json!(all), json!(apply));
    assert_eq!(all.not_selected, 0);
    let mut from_update = staged(&p, "2027-01-06 12:00", None).unwrap();
    // The 25.12 release (row 61): Update Progress leaves the early and late dates as they were, so no calculation is saved until
    // Schedule. Schedule it, and it equals the project Apply Actuals leaves (which schedules itself).
    assert!(from_update.state().calculation.is_none(), "Update Progress does not publish a calculation");
    from_update.schedule().unwrap();
    let from_apply = activity_network::stage(p.clone(), &serde_json::from_value(json!({"expected_revision": 1, "changes": [{"command":"apply_actuals","data_date":"2027-01-06 12:00"}]})).unwrap()).unwrap();
    // The one difference: Apply Actuals prices every assignment on its scheduled dates, Update Progress only those of the
    // activities that start by the new Data Date.
    let mut applied = json!(from_apply.state());
    assert_eq!(applied["document"]["assignment_pricing"]["on_schedule"], true);
    applied["document"].as_object_mut().unwrap().remove("assignment_pricing");
    assert_eq!(json!(from_update.state()), applied);
}

#[test]
fn selected_only_changes_the_selection_and_leaves_the_rest_untouched() {
    let p = stored();
    let plan = update_progress::plan(&p.state, "2027-01-06 12:00", Some(&["A".to_string(), "E".to_string()])).unwrap();
    let rows: Vec<_> = plan.rows.iter().map(|r| (r.activity_id.as_str(), r.outcome)).collect();
    assert_eq!(rows, [("A", "Finished"), ("E", "Finished")]);
    assert_eq!(plan.not_selected, 2, "B and C are not selected");
    let s = staged(&p, "2027-01-06 12:00", Some(vec!["A", "E"])).unwrap();
    assert_eq!(s.document().input.project.data_date, "2027-01-06 12:00");
    assert_eq!(the(&s, "A").status, "completed");
    assert_eq!(the(&s, "E").status, "completed");
    let b = the(&s, "B");
    assert_eq!((b.status.as_str(), b.actual_start.clone()), ("not_started", None));
    // Preview wrote nothing to the stored project.
    assert_eq!(json!(Session::from_persisted_state(p.state.clone(), 1).unwrap().state()), json!(p.state));
}

#[test]
fn an_unselected_activity_cannot_cause_a_refusal_and_a_selection_the_route_refuses_names_it() {
    let p = stored();
    // B alone was refused because its predecessor A is not finished: that was Sam's own progress-sequence rule. Since
    // E1/E3 new projects use the rules, which take out-of-sequence progress, so B alone is started and the
    // unselected A stays as it was.
    let s = staged(&p, "2027-01-06 12:00", Some(vec!["B"])).unwrap();
    assert_eq!(the(&s, "B").status, "in_progress");
    assert_eq!(the(&s, "A").status, "not_started");
    // At 14:30 B spans the Data Date with 10.5 hours left, which the route refuses (its progress must be whole hours),
    // naming B and writing nothing; E alone at the same date is not refused on account of the unselected B.
    let error = staged(&p, "2027-01-06 14:30", Some(vec!["B"])).err().unwrap();
    assert!(error.contains("Activity B") && error.contains("Nothing was"), "{error}");
    let e = staged(&p, "2027-01-06 14:30", Some(vec!["E"])).unwrap();
    assert_eq!(the(&e, "E").status, "completed");
    assert_eq!(json!(Session::from_persisted_state(p.state.clone(), 1).unwrap().state()), json!(p.state), "the Previews wrote nothing");
}

#[test]
fn a_bad_selection_is_refused_in_words() {
    let p = stored();
    for (ids, words) in [(vec![], "Select at least one"), (vec!["Z"], "does not exist"), (vec!["A", "A"], "listed twice")] {
        let owned: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        let error = update_progress::plan(&p.state, "2027-01-06 12:00", Some(&owned)).err().unwrap();
        assert!(error.contains(words) && error.contains("Nothing was changed"), "{error}");
    }
}

#[test]
fn a_selection_with_nothing_due_and_the_same_date_is_refused() {
    let p = stored();
    let mut first = staged(&p, "2027-01-06 12:00", Some(vec!["A", "E"])).unwrap();
    // Update Progress saves no calculation (the 25.12 release): Schedule it, as the user would, before the next Update Progress.
    first.schedule().unwrap();
    let p2 = ProjectRevision { revision: 2, state: first.state().clone() };
    let error = staged(&p2, "2027-01-06 12:00", Some(vec!["C"])).err().unwrap();
    assert!(error.contains("Nothing to update") && error.contains("Nothing was changed"), "{error}");
}

#[test]
fn update_progress_is_its_own_change_and_the_desktop_review_applies_the_preview() {
    let p = stored();
    let mixed: activity_network::Request = serde_json::from_value(json!({"expected_revision": 1, "changes": [
        {"command":"update_progress","data_date":"2027-01-06 12:00"},
        {"command":"apply_actuals","data_date":"2027-01-06 12:00"}]})).unwrap();
    let error = activity_network::stage(p.clone(), &mixed).err().unwrap();
    assert!(error.contains("its own change"), "{error}");
    let mut s = Session::from_persisted_state(p.state.clone(), 1).unwrap();
    s.allow_direct_family_editing();
    let before = json!(s.state());
    let command = Command::UpdateProgress { data_date: "2027-01-06 12:00".into(), activity_ids: Some(vec!["A".into()]) };
    let ReviewRoute::Review(preview) = s.route_for_review(command).unwrap() else { panic!("not reviewed") };
    assert!(!preview.lines().is_empty());
    assert_eq!(json!(s.state()), before, "review wrote nothing");
    s.apply_review_preview(preview).unwrap();
    assert_eq!(the(&s, "A").status, "completed");
    assert_eq!(the(&s, "E").status, "not_started");
    assert_eq!(json!(s.state()), json!(staged(&p, "2027-01-06 12:00", Some(vec!["A"])).unwrap().state()));
    assert!(s.undo());
    assert_eq!(json!(s.state()), before, "one Undo restores the prior state exactly");
    assert!(!s.undo(), "Update Progress was one step");
}

/// The 25.12 release: Update Progress finishes a due start milestone at its date, where Apply Actuals leaves it
/// Not Started (counter-case: apply_actuals_contract on_the_compat_rules_a_due_milestone...).
#[test]
fn update_progress_finishes_a_due_milestone_which_apply_actuals_leaves_alone() {
    let mut s = Session::from_persisted_state(stored().state, 1).unwrap();
    let mut state = s.state().clone();
    state.calculation = None;
    s = Session::from_persisted_state(state, 1).unwrap();
    cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"M","name":"M","wbs":"ROOT","activity_type":"start_milestone","duration_hours":0})).unwrap();
    s.schedule().unwrap();
    let p = ProjectRevision { revision: 2, state: s.state().clone() };
    let updated = staged(&p, "2027-01-06 08:00", None).unwrap();
    assert_eq!(the(&updated, "M").status, "completed");
    assert_eq!(the(&updated, "A").status, "completed");
}
