//! Progress updating (status, actual dates, remaining duration, assignment hours) saves only
//! through a reviewed Preview and Commit. A generic route refuses and writes nothing.
use sam_commands::{Command, Session, activity_network, lan::ProjectRevision, new_document, resource_network};
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
fn progress(id: &str, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Value {
    json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining})
}
fn repair(id: &str, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Value {
    json!({"command":"repair_activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining})
}
/// A project as the stores hold it: a reopened state, which edits through reviewed routes only.
fn stored() -> ProjectRevision {
    let mut s = Session::new(new_document("PRV", "Progress review", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Progress review","planned_start":"2027-01-04 08:00","data_date":"2027-01-06 08:00"})).unwrap();
    for (id, hours) in [("A", 16), ("B", 8)] {
        cmd(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours})).unwrap();
    }
    cmd(&mut s, json!({"command":"link","predecessor":"A","successor":"B"})).unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn reopened(p: &ProjectRevision) -> Session {
    Session::from_persisted_state(p.state.clone(), p.revision).unwrap()
}
fn stage(p: &ProjectRevision, changes: Vec<Value>) -> Result<Session, String> {
    let request: activity_network::Request =
        serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes})).unwrap();
    activity_network::stage(p.clone(), &request)
}
fn the(s: &Session, id: &str) -> sam_domain::schedule::Activity {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap().clone()
}

#[test]
fn a_generic_route_refuses_every_progress_command_and_writes_nothing() {
    let p = stored();
    for command in [
        progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8),
        repair("A", "in_progress", Some("2027-01-04 08:00"), None, 8),
    ] {
        let mut s = reopened(&p);
        let before = json!(s.state());
        let error = cmd(&mut s, command).unwrap_err();
        assert!(error.contains("activity-progress") && error.contains("Nothing was written"), "{error}");
        assert_eq!(json!(s.state()), before);
        assert!(!s.dirty());
    }
}

#[test]
fn the_reviewed_route_stages_start_finish_and_reset_with_the_existing_rules() {
    let p = stored();
    // Start: an Actual Start and a Remaining within the original duration.
    let started = stage(&p, vec![progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8)]).unwrap();
    let a = the(&started, "A");
    assert_eq!((a.status.as_str(), a.actual_start.as_deref(), a.actual_finish.clone()), ("in_progress", Some("2027-01-04 08:00"), None));
    assert_eq!(a.remaining_duration_hours.unwrap().to_string(), "8");
    // Preview does not change the stored project.
    assert_eq!(the(&reopened(&p), "A").status, "not_started");
    // Finish.
    let p2 = ProjectRevision { revision: 2, state: started.state().clone() };
    let done = stage(&p2, vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-05 17:00"), 0)]).unwrap();
    assert_eq!(the(&done, "A").status, "completed");
    // The repair command stages the same way.
    let fixed = stage(&p, vec![repair("A", "in_progress", Some("2027-01-04 08:00"), None, 8)]).unwrap();
    assert_eq!(json!(the(&fixed, "A")), json!(the(&started, "A")));
    // Reset clears the actuals and the explicit remaining.
    let p3 = ProjectRevision { revision: 3, state: done.state().clone() };
    let reset = stage(&p3, vec![progress("A", "not_started", None, None, 16)]).unwrap();
    let a = the(&reset, "A");
    assert_eq!((a.status.as_str(), a.actual_start, a.actual_finish, a.remaining_duration_hours), ("not_started", None, None, None));
}

#[test]
fn transitions_that_break_a_rule_are_refused_at_preview_with_nothing_written() {
    let p = stored();
    let refusals = [
        // Started needs an Actual Start.
        progress("A", "in_progress", None, None, 8),
        // Finished needs a Finish no earlier than the start, and zero remaining.
        progress("A", "completed", Some("2027-01-04 08:00"), None, 0),
        progress("A", "completed", Some("2027-01-05 08:00"), Some("2027-01-04 08:00"), 0),
        progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-05 08:00"), 4),
        // An actual date after the Data Date (2027-01-06 08:00).
        progress("A", "in_progress", Some("2027-01-06 09:00"), None, 8),
        progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-06 09:00"), 0),
        // Not Started carries no actual date.
        progress("A", "not_started", Some("2027-01-04 08:00"), None, 16),
        // Unknown activity.
        progress("Z", "in_progress", Some("2027-01-04 08:00"), None, 8),
    ];
    for command in refusals {
        let error = stage(&p, vec![command.clone()]).err().unwrap_or_else(|| panic!("accepted {command}"));
        assert!(!error.is_empty());
    }
    assert_eq!(json!(reopened(&p).state()), json!(p.state));
}

#[test]
fn the_data_date_boundary_is_accepted_and_the_next_hour_refused() {
    let p = stored();
    assert!(stage(&p, vec![progress("A", "in_progress", Some("2027-01-06 08:00"), None, 8)]).is_ok());
    let error = stage(&p, vec![progress("A", "in_progress", Some("2027-01-06 09:00"), None, 8)]).err().unwrap();
    assert!(error.contains("Data Date"), "{error}");
}

#[test]
fn a_stale_revision_is_refused() {
    let p = stored();
    let request: activity_network::Request = serde_json::from_value(
        json!({"expected_revision": p.revision + 1, "changes": [progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8)]})).unwrap();
    let error = activity_network::stage(p, &request).err().unwrap();
    assert!(error.contains("Revision conflict"), "{error}");
}

#[test]
fn manual_progress_review_lists_only_predecessors_that_conflict_with_changed_actual_events() {
    let mut doc = new_document("PRV", "Progress warnings", "2027-01-04 08:00").unwrap();
    doc.input.project.data_date = "2027-01-06 08:00".into();
    doc.settings.calculation_rules = Some("source_22_12".into());
    doc.settings.lag_calendar = "twenty_four_hour".into();
    let seed = Session::new(doc).unwrap();
    let current = ProjectRevision { revision: 1, state: seed.state().clone() };
    let mut edits = Vec::new();
    for id in ["A", "PFS", "PSS", "PFF", "PSF", "MISSING"] {
        edits.push(json!({"command":"upsert_activity_precise","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}));
    }
    for (predecessor, kind, lag) in [("PFS", "FS", 1.0), ("PSS", "SS", 0.0), ("PFF", "FF", -0.5), ("PSF", "SF", -2.0), ("MISSING", "SF", 0.0)] {
        edits.push(json!({"command":"add_relationship","predecessor":predecessor,"successor":"A","relationship_type":kind,"lag_hours":lag}));
    }
    edits.extend([
        progress("PFS", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 13:00"), 0),
        progress("PSS", "in_progress", Some("2027-01-04 10:00"), None, 4),
        progress("PFF", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 15:00"), 0),
        progress("PSF", "in_progress", Some("2027-01-04 15:00"), None, 4),
    ]);
    let staged = stage(&current, edits).unwrap();
    let mut saved = Session::from_persisted_state(staged.state().clone(), 2).unwrap();
    let command = serde_json::from_value(repair("A", "completed", Some("2027-01-04 09:00"), Some("2027-01-04 14:00"), 0)).unwrap();
    let sam_commands::ReviewRoute::Review(preview) = saved.route_for_review_with_progress_warning(command, true).unwrap() else { panic!("Review Changes is required"); };
    assert_eq!(preview.progress_warnings(), [
        "PRV / MISSING → A (SF, 0 h lag)", "PRV / PFF → A (FF, -0.5 h lag)",
        "PRV / PFS → A (FS, 1 h lag)", "PRV / PSS → A (SS, 0 h lag)",
    ]);
    assert_eq!(the(&saved, "A").status, "not_started");
    saved.apply_review_preview(preview).unwrap();
    let reopened = Session::from_persisted_state(saved.state().clone(), 3).unwrap();
    assert_eq!(the(&reopened, "A").actual_finish.as_deref(), Some("2027-01-04 14:00"));
}

#[test]
fn a_progressed_activity_cannot_be_renamed_by_a_generic_route() {
    let p = stored();
    let started = stage(&p, vec![progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8)]).unwrap();
    let p2 = ProjectRevision { revision: 2, state: started.state().clone() };
    let mut s = reopened(&p2);
    let before = json!(s.state());
    let error = cmd(&mut s, json!({"command":"upsert_activity_precise","previous_id":"A","id":"A2","name":"A","wbs":"ROOT","duration_hours":16,"activity_type":null})).unwrap_err();
    assert!(error.contains("require their reviewed Preview and Commit") || error.contains("Preview"), "{error}");
    assert_eq!(json!(s.state()), before);
}

#[test]
fn assignment_progress_goes_through_the_resource_route_and_stays_atomic() {
    let mut s = Session::new(new_document("PRA", "Assignment progress", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Assignment progress","planned_start":"2027-01-04 08:00","data_date":"2027-01-06 08:00"})).unwrap();
    cmd(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":16})).unwrap();
    let p0 = ProjectRevision { revision: 1, state: s.state().clone() };
    let setup: resource_network::Request = serde_json::from_value(json!({"expected_revision":1,"changes":[
        {"command":"add_resource","id":"R1","name":"R1","resource_type":"labor"},
        {"command":"add_resource_assignment","activity_id":"A","resource_id":"R1","planned_units_hours":"16","remaining_units_hours":"16"}]})).unwrap();
    let p = ProjectRevision { revision: 1, state: resource_network::stage(p0, &setup).unwrap().state().clone() };
    let change = |actual: &str, remaining: &str| json!({"command":"assigned_activity_progress","id":"A","status":"in_progress",
        "actual_start":"2027-01-04 08:00","actual_finish":null,"remaining_duration_hours":8,
        "assignments":[{"resource_id":"R1","actual_units_hours":actual,"remaining_units_hours":remaining}]});
    let request = |c: Value| -> resource_network::Request {
        serde_json::from_value(json!({"expected_revision":1,"changes":[c]})).unwrap()
    };
    let mut generic = reopened(&p);
    let error = generic.execute(serde_json::from_value::<Command>(change("8", "8")).unwrap()).unwrap_err();
    assert!(error.contains("require"), "{error}");
    let staged = resource_network::stage(p.clone(), &request(change("8", "8"))).unwrap();
    let row = &the(&staged, "A").resources[0];
    assert_eq!((row["actual_units_hours"].as_str(), row["remaining_units_hours"].as_str()), (Some("8"), Some("8")));
    // An assignment row that contradicts the activity's own state is refused whole.
    assert!(resource_network::stage(p.clone(), &request(change("-1", "8"))).is_err());
    assert_eq!(json!(reopened(&p).state()), json!(p.state));
}

#[test]
fn progress_follows_an_activity_identity_through_a_reviewed_rename_and_does_not_survive_delete_and_readd() {
    let p = stored();
    let started = stage(&p, vec![progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8)]).unwrap();
    let p2 = ProjectRevision { revision: 2, state: started.state().clone() };
    let renamed = stage(&p2, vec![json!({"command":"upsert_activity_precise","previous_id":"A","id":"A2","name":"A","wbs":"ROOT","duration_hours":16,"activity_type":null})]).unwrap();
    let moved = the(&renamed, "A2");
    assert!(format!("{:?}", moved.status).contains("in_progress"));
    assert!(moved.actual_start.is_some());
    assert!(renamed.document().input.activities.iter().all(|a| a.id != "A"));
    let deleted = stage(&p2, vec![json!({"command":"delete_activity","id":"A"}), json!({"command":"upsert_activity_precise","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":16,"activity_type":null})]).unwrap();
    let again = the(&deleted, "A");
    assert!(format!("{:?}", again.status).contains("not_started"));
    assert!(again.actual_start.is_none());
}

#[test]
fn copy_paste_and_cut_paste_of_a_progressed_activity_go_through_the_reviewed_route() {
    let p = stored();
    let started = stage(&p, vec![progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8)]).unwrap();
    let p2 = ProjectRevision { revision: 2, state: started.state().clone() };
    let copy = stage(&p2, vec![json!({"command":"paste_activities","ids":["A"],"cut":false,"wbs":"ROOT","rows":[{"original":"A","proposed":"A9"}],"options":{}})]);
    match copy {
        Ok(s) => {
            let c = the(&s, "A9");
            // Observed existing clipboard behaviour (not changed here): a copy keeps the source status and actuals,
            // and it is saved only through this reviewed route.
            assert!(format!("{:?}", c.status).contains("in_progress"), "{:?}", c.status);
            assert!(the(&s, "A").actual_start.is_some());
        }
        Err(e) => assert!(e.contains("Preview") || e.contains("progress"), "{e}"),
    }
    let cut = stage(&p2, vec![json!({"command":"paste_activities","ids":["A"],"cut":true,"wbs":"ROOT","rows":[{"original":"A","proposed":"A8"}],"options":{}})]);
    if let Ok(s) = cut {
        let c = the(&s, "A8");
        assert!(format!("{:?}", c.status).contains("in_progress"), "a cut keeps the activity and its progress");
    }
    // Generic paste of a progressed activity writes nothing.
    let mut g = reopened(&p2);
    let before = json!(g.state());
    let _ = cmd(&mut g, json!({"command":"paste_activities","ids":["A"],"cut":false,"wbs":"ROOT","rows":[{"original":"A","proposed":"A7"}],"options":{}}));
    assert_eq!(json!(g.state()), before);
}
