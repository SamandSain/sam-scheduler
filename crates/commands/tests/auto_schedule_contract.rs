//! Schedule automatically when a change affects dates (AUTO-1, SCHEDULE-005). With the option
//! selected a reviewed activity-network edit that can move dates is followed by a Schedule in the
//! same staged Preview; with it cleared the edit stays unscheduled. The Preview never commits.
use sam_commands::{Session, activity_network, lan::ProjectRevision, new_document};
use serde_json::{Value, json};

/// A stored, scheduled project: A (16h) then B (8h), with Schedule automatically as given.
fn stored(compat: bool, automatic: bool) -> ProjectRevision {
    let mut doc = new_document("AUT", "Automatic", "2027-01-04 08:00").unwrap();
    if compat {
        doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    }
    doc.settings.automatic_scheduling = automatic;
    let mut s = Session::new(doc).unwrap();
    for (id, hours) in [("A", 16), ("B", 8)] {
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours})).unwrap()).unwrap();
    }
    s.execute(serde_json::from_value(json!({"command":"link","predecessor":"A","successor":"B"})).unwrap()).unwrap();
    s.schedule().unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn stage(p: &ProjectRevision, changes: Value, schedule: bool) -> Result<Session, String> {
    let request: activity_network::Request =
        serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes, "schedule": schedule})).unwrap();
    activity_network::stage(p.clone(), &request)
}
fn lengthen_a() -> Value {
    json!([{"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"A","wbs":"ROOT","duration_hours":32,"activity_type":null}])
}

#[test]
fn an_edit_that_moves_dates_is_followed_by_a_schedule_in_the_same_preview() {
    for compat in [false, true] {
        let p = stored(compat, true);
        let before = json!(p.state.calculation.clone().unwrap());
        let staged = stage(&p, lengthen_a(), false).unwrap();
        // The calculation is current for the edited network, so B starts later than it did.
        let after = json!(staged.state().calculation.clone().expect("scheduled with the edit"));
        assert_ne!(after, before, "compat {compat}");
        // It is the calculation an explicit Schedule with the same edit gives.
        let explicit = stage(&stored(compat, false), lengthen_a(), true).unwrap();
        // Compare the activity results: the calculation also records the option settings it ran under,
        // and the explicit run is staged on a project with the option off.
        assert_eq!(after["activities"], json!(explicit.state().calculation.clone().unwrap())["activities"], "compat {compat}");
        // Staging only: the stored project is as it was, and the option is still selected.
        assert_eq!(json!(p.state.calculation.clone().unwrap()), before);
        assert!(staged.state().document.settings.automatic_scheduling);
    }
}

#[test]
fn with_the_option_cleared_the_edit_stays_unscheduled() {
    for compat in [false, true] {
        let staged = stage(&stored(compat, false), lengthen_a(), false).unwrap();
        assert!(staged.state().calculation.is_none(), "compat {compat}");
    }
}

#[test]
fn a_change_that_cannot_move_dates_does_not_trigger_a_schedule() {
    use activity_network::{Change, affects_dates};
    assert!(!affects_dates(&Change::RemoveNote { activity_id: "A".into(), topic_id: "T".into() }));
    assert!(!affects_dates(&Change::RemoveStep { activity_id: "A".into(), id: "S".into() }));
    assert!(!affects_dates(&Change::RenumberActivities { rows: vec![] }));
    assert!(affects_dates(&Change::Unlink { predecessor: "A".into(), successor: "B".into() }));
    assert!(affects_dates(&Change::DeleteActivity { id: "B".into() }));
}

#[test]
fn a_failed_automatic_schedule_stages_nothing() {
    // Deleting A removes its relationship; scheduling still works. An unknown activity refuses
    // the edit itself, so no earlier change in the request is staged.
    let p = stored(false, true);
    let changes = json!([
        {"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"A","wbs":"ROOT","duration_hours":32,"activity_type":null},
        {"command":"delete_activity","id":"NOPE"}
    ]);
    assert!(stage(&p, changes, false).is_err());
    assert_eq!(json!(Session::from_persisted_state(p.state.clone(), 1).unwrap().state()), json!(p.state));
}

#[test]
fn the_option_saves_on_its_own_on_either_set_of_rules() {
    for compat in [false, true] {
        let p = stored(compat, false);
        let mut settings = p.state.document.settings.clone();
        settings.automatic_scheduling = true;
        let staged = stage(&p, json!([{"command":"save_schedule_options","settings":settings}]), false).unwrap();
        assert!(staged.state().document.settings.automatic_scheduling, "compat {compat}");
        assert!(staged.state().calculation.is_none(), "options save without a calculation, compat {compat}");
    }
}

// AUTO-2: the WBS and calendar routes schedule automatically too. After an edit the stored
// calculation is dropped, so a fresh one in the staged Preview means a Schedule ran.
#[test]
fn a_calendar_edit_is_followed_by_a_schedule_only_when_the_option_is_on() {
    use sam_commands::calendars;
    for automatic in [true, false] {
        let p = stored(false, automatic);
        let mut c = p.state.document.input.calendars().next().unwrap().clone();
        // A real edit: re-saving the same calendar changes nothing, so the calculation rightly stays.
        c.working_weekdays.push(6);
        let request: calendars::Request = serde_json::from_value(json!({
            "expected_revision": p.revision,
            "changes": [{"command": "calendar_update", "calendar": c}],
            "schedule": false
        })).unwrap();
        let staged = calendars::stage(p, &request).unwrap();
        assert_eq!(staged.state().calculation.is_some(), automatic, "automatic {automatic}");
    }
}

#[test]
fn a_wbs_change_is_followed_by_a_schedule_only_when_the_option_is_on() {
    use sam_commands::wbs;
    for automatic in [true, false] {
        let p = stored(false, automatic);
        let request: wbs::Request = serde_json::from_value(json!({
            "expected_revision": p.revision,
            "changes": [{"command": "add_wbs", "id": "W2", "name": "Second", "parent": "ROOT"}],
            "schedule": false
        })).unwrap();
        let staged = wbs::stage(p, &request).unwrap();
        assert_eq!(staged.state().calculation.is_some(), automatic, "automatic {automatic}");
    }
}

#[test]
fn resource_changes_that_move_no_date_do_not_trigger_a_schedule() {
    use sam_commands::resource_network::{Change, affects_dates};
    assert!(!affects_dates(&Change::SetResourcePrice { resource_id: "R".into(), price: None }));
    assert!(!affects_dates(&Change::RemoveExpense { id: "E".into() }));
    assert!(!affects_dates(&Change::RecalculateAssignmentCosts { synchronize_overtime_factor: false }));
    assert!(affects_dates(&Change::DeleteResource { id: "R".into() }));
    assert!(affects_dates(&Change::RemoveResourceAssignment { activity_id: "A".into(), resource_id: "R".into() }));
}
