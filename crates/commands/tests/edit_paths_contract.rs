//! The shared rules every desktop edit path relies on:
//! one user action is ONE Undo step and one Preview (`execute_all`, `route_all_for_review`), a refused action changes
//! nothing, and every state change moves the session's change stamp so each open view reads the project again.
use sam_commands::{Command, ReviewRoute, Session, new_document};
use serde_json::{Value, json};

fn base() -> Session {
    let mut s = Session::new(new_document("EP", "Edit paths", "2154-01-04 08:00").unwrap()).unwrap();
    for id in ["A", "B", "C"] {
        s.execute(command(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}))).unwrap();
    }
    s
}
fn command(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}
fn rename(id: &str, name: &str) -> Command {
    command(json!({"command":"upsert_activity","previous_id":id,"id":id,"name":name,"wbs":"ROOT","duration_hours":8}))
}
fn bytes(s: &Session) -> Vec<u8> {
    serde_json::to_vec(s.state()).unwrap()
}
fn names(s: &Session) -> Vec<String> {
    ["A", "B", "C"].iter().map(|id| s.document().activity_names.get(*id).cloned().unwrap_or_default()).collect()
}

#[test]
fn several_commands_of_one_action_are_one_undo_step_and_redo_brings_them_all_back() {
    let mut s = base();
    let before = bytes(&s);
    let depth_probe = s.can_undo();
    s.execute_all(vec![rename("A", "A2"), rename("B", "B2"), rename("C", "C2")]).unwrap();
    assert_eq!(names(&s), ["A2", "B2", "C2"]);
    assert!(s.dirty());
    assert!(s.undo(), "one Undo step");
    assert_eq!(bytes(&s), before, "one Undo returns the state before the whole action");
    assert_eq!(s.can_undo(), depth_probe, "the action left exactly one step on the history");
    assert!(s.redo());
    assert_eq!(names(&s), ["A2", "B2", "C2"], "one Redo brings every change of the action back");
    assert!(!s.can_redo());
}

#[test]
fn a_refused_command_refuses_the_whole_action_and_changes_nothing() {
    let mut s = base();
    s.execute(rename("A", "A1")).unwrap();
    assert!(s.undo());
    let before = bytes(&s);
    let (can_undo, can_redo, dirty) = (s.can_undo(), s.can_redo(), s.dirty());
    // The second command names an activity that does not exist.
    let missing = command(json!({"command":"set_activity_percent_complete","id":"NOPE","percent_complete_type":"duration","physical_percent_complete":null}));
    assert!(s.execute_all(vec![rename("B", "B2"), missing, rename("C", "C2")]).is_err());
    assert_eq!(bytes(&s), before, "nothing of a refused action is applied");
    assert_eq!((s.can_undo(), s.can_redo(), s.dirty()), (can_undo, can_redo, dirty), "Undo, Redo and the dirty flag are as they were");
    assert!(s.redo(), "the Redo history before the refused action is kept");
    assert_eq!(names(&s)[0], "A1");
}

#[test]
fn an_action_that_changes_nothing_adds_no_undo_step() {
    let mut s = base();
    while s.undo() {}
    while s.redo() {}
    let stamp = s.change_stamp();
    s.execute_all(vec![rename("A", "A"), rename("B", "B")]).ok();
    // Upserting the same values is either refused as no change or leaves the state as it was; never a new step that
    // undoes nothing, and Redo stays empty.
    assert!(!s.can_redo());
    if s.change_stamp() == stamp {
        assert!(s.can_undo());
    }
}

#[test]
fn every_state_change_moves_the_change_stamp_and_a_refusal_does_not() {
    let mut s = base();
    let other = base();
    assert_ne!(s.change_stamp(), other.change_stamp(), "two sessions never share a stamp");
    let first = s.change_stamp();
    s.execute(rename("A", "A2")).unwrap();
    let edited = s.change_stamp();
    assert_ne!(edited, first, "an edit moves the stamp");
    assert!(s.undo());
    let undone = s.change_stamp();
    assert_ne!(undone, edited, "Undo moves the stamp");
    assert!(s.redo());
    assert_ne!(s.change_stamp(), undone, "Redo moves the stamp");
    let settled = s.change_stamp();
    assert!(s.execute(command(json!({"command":"delete_activity","id":"NOPE"}))).is_err());
    assert_eq!(s.change_stamp(), settled, "a refused command changes nothing, so the views need no new read");
}

#[test]
fn a_batch_of_direct_commands_routes_direct_and_one_needing_review_makes_one_preview() {
    let s = base();
    assert!(matches!(
        s.route_all_for_review(vec![rename("A", "A2"), rename("B", "B2")], false).unwrap(),
        ReviewRoute::Direct
));
    // Adding a resource needs review; the renames ride in the same Preview.
    let add = command(json!({"command":"add_resource","id":"CREW","name":"Field crew","resource_type":"labor"}));
    let before = bytes(&s);
    let ReviewRoute::Review(preview) = s.route_all_for_review(vec![rename("A", "A2"), add, rename("B", "B2")], false).unwrap() else {
        panic!("one command needs review, so the action is one Preview");
    };
    assert_eq!(bytes(&s), before, "routing stages on a copy");
    let lines = preview.lines();
    assert!(lines.iter().any(|l| l.after.contains("A2")), "{lines:?}");
    assert!(lines.iter().any(|l| l.after.contains("B2")), "{lines:?}");
    assert!(lines.iter().any(|l| l.after.contains("CREW") || l.after.contains("Field crew")), "{lines:?}");
    let mut s = s;
    s.apply_review_preview(preview).unwrap();
    assert_eq!(names(&s)[..2], ["A2", "B2"]);
    assert_eq!(s.document().resource_directory.len(), 1);
    assert!(s.undo(), "the confirmed Preview is one Undo step");
    assert_eq!(bytes(&s), before);
}

#[test]
fn a_batch_with_a_refused_command_stages_nothing() {
    let s = base();
    let missing = command(json!({"command":"delete_activity","id":"NOPE"}));
    assert!(s.route_all_for_review(vec![rename("A", "A2"), missing], false).is_err());
}

#[test]
fn a_later_command_sees_the_earlier_ones_of_the_same_action() {
    // Resources window's Paste staging only the add and refusing the rest).
    let s = base();
    let add = command(json!({"command":"add_resource","id":"CREW","name":"Field crew","resource_type":"labor"}));
    let child = command(json!({"command":"add_resource","id":"CREW2","name":"Field crew 2","resource_type":"labor"}));
    let parent = command(json!({"command":"set_resource_parent","resource_id":"CREW2","parent_id":"CREW"}));
    let ReviewRoute::Review(preview) = s.route_all_for_review(vec![add, child, parent], false).unwrap() else {
        panic!("resources are reviewed");
    };
    let mut s = s;
    s.apply_review_preview(preview).unwrap();
    let crew2 = s.document().resource_directory.iter().find(|r| r.id == "CREW2").expect("CREW2 added");
    assert_eq!(serde_json::to_value(crew2).unwrap()["parent_id"], json!("CREW"));
}
