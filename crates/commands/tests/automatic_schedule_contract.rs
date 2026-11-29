//! Schedule automatically: with "Schedule automatically when a change affects dates" on, every
//! date-moving edit routed for review (the desktop's route) is followed by a Schedule in its own Preview, and the result
//! equals the edit plus an explicit Schedule; with the option off the edit leaves the saved results stale; an edit that
use sam_commands::{Command, ReviewRoute, Session, activity_network, lan::ProjectRevision, new_document, resource_network};
use serde_json::{Value, json};

fn network(automatic: bool) -> Session {
    let mut doc = new_document("AUTO", "Automatic schedule", "2025-01-06 08:00").unwrap();
    doc.settings.automatic_scheduling = automatic;
    let mut s = Session::new(doc).unwrap();
    for (id, hours) in [("A", 40), ("B", 16), ("C", 24), ("D", 8), ("Z", 8)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Activity {id}"), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    for (p, q) in [("A", "B"), ("B", "C"), ("A", "D")] {
        s.execute(Command::AddRelationship { predecessor: p.into(), successor: q.into(), relationship_type: "FS".into(), lag_hours: 0 }).unwrap();
    }
    s.schedule().unwrap();
    s
}
fn cmd(v: Value) -> Command { serde_json::from_value(v).unwrap() }
/// The desktop's own step: route for review, then apply the Preview or execute directly.
fn desktop_edit(s: &mut Session, command: Command) -> Result<(), String> {
    match s.route_for_review(command.clone())? {
        ReviewRoute::Review(preview) => s.apply_review_preview(preview),
        ReviewRoute::Direct => s.execute(command),
    }
}
fn date_edits() -> Vec<(&'static str, Command)> {
    vec![
        ("lengthen", cmd(json!({"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"Activity A","wbs":"ROOT","duration_hours":80,"activity_type":null}))),
        ("new activity", Command::UpsertActivity { previous_id: None, id: "E".into(), name: "E".into(), wbs: "ROOT".into(), duration_hours: 8 }),
        ("new link", Command::AddRelationship { predecessor: "D".into(), successor: "C".into(), relationship_type: "FS".into(), lag_hours: 0 }),
        ("delete activity", cmd(json!({"command":"delete_activity","id":"D"}))),
        ("progress", cmd(json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":24}))),
    ]
}

#[test]
fn every_date_moving_edit_is_scheduled_through_the_desktop_route_when_the_option_is_on() {
    let edits = date_edits();
    println!("edit kinds swept: {}", edits.len());
    for (name, command) in edits {
        let mut automatic = network(true);
        desktop_edit(&mut automatic, command.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(automatic.state().calculation.is_some(), "{name}: the edit was not scheduled with the option on");
        // The same edit and an explicit Schedule give the same dates.
        let mut explicit = network(true);
        explicit.execute(command.clone()).unwrap();
        explicit.schedule().unwrap();
        assert_eq!(
            serde_json::to_value(automatic.state().displayed_calculation()).unwrap(),
            serde_json::to_value(explicit.state().displayed_calculation()).unwrap(),
            "{name}: automatic schedule differs from an explicit Schedule"
);
        // Option off: the edit is accepted and the saved results are not recalculated.
        let mut off = network(false);
        desktop_edit(&mut off, command).unwrap_or_else(|e| panic!("{name} (option off): {e}"));
        assert!(off.state().calculation.is_none(), "{name}: scheduled with the option off");
    }
}

/// The CLI / LAN route: the same edit as a staged request (activity route, else the resource route).
/// None when neither route has that edit (the CLI stages an activity edit as upsert_activity_precise only).
fn cli_edit(s: &Session, command: &Command) -> Option<Result<Session, String>> {
    let value = serde_json::to_value(command).unwrap();
    let current = ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let body = json!({"expected_revision": s.revision(), "changes": [value], "schedule": false});
    if let Ok(request) = serde_json::from_value::<activity_network::Request>(body.clone()) {
        return Some(activity_network::stage(current, &request));
    }
    serde_json::from_value::<resource_network::Request>(body).ok().map(|request| resource_network::stage(current, &request))
}

#[test]
fn the_cli_route_schedules_the_same_edits_from_the_same_list() {
    let mut covered = 0;
    for (name, command) in date_edits() {
        let Some(staged) = cli_edit(&network(true), &command) else { continue };
        covered += 1;
        let staged = staged.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(staged.state().calculation.is_some(), "{name}: the CLI route did not schedule with the option on");
        let off = cli_edit(&network(false), &command).unwrap().unwrap_or_else(|e| panic!("{name} (option off): {e}"));
        assert!(off.state().calculation.is_none(), "{name}: the CLI route scheduled with the option off");
        // One list: the route's own answer is the shared one.
        assert!(activity_network::command_affects_dates(&command), "{name}");
    }
    assert!(covered >= 3, "the CLI route covered only {covered} edit kinds");
    println!("cli edit kinds swept: {covered}");
}

#[test]
fn an_edit_that_cannot_move_dates_is_never_followed_by_a_schedule() {
    let mut s = network(true);
    let note = cmd(json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"T","topic":"Topic","text":"a note"}}));
    assert!(matches!(s.route_for_review(note.clone()), Ok(ReviewRoute::Direct) | Ok(ReviewRoute::Review(_))));
    let before = s.state().calculation.clone();
    desktop_edit(&mut s, note).unwrap();
    assert_eq!(serde_json::to_value(&s.state().calculation).unwrap(), serde_json::to_value(&before).unwrap());
}
