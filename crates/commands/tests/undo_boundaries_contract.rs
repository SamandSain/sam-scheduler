//! Edit > Undo / Redo boundaries (INTERFACE-028): the 50-edit history, redo cleared by a
//! new edit, and a grouped command undoing as one step. SAM's own behaviour (NATIVE-WORKFLOW.md);
//! the comparison for Commit and project-change boundaries is a capture, not asserted here.

use sam_commands::{new_document, Command, GlobalNameChange, Session};

fn add(s: &mut Session, id: &str, name: &str) {
    s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
}

fn rename(s: &mut Session, id: &str, name: &str) {
    s.execute(Command::UpsertActivity { previous_id: Some(id.into()), id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
}

#[test]
fn history_keeps_the_newest_fifty_edits() {
    let mut s = Session::new(new_document("UB", "Undo bounds", "2153-01-01 08:00").unwrap()).unwrap();
    add(&mut s, "A", "v0");
    for n in 1..=54 { rename(&mut s, "A", &format!("v{n}")); }
    let mut undone = 0;
    while s.undo() { undone += 1; }
    assert_eq!(undone, 50, "55 edits leave exactly the newest 50 undoable");
    // From v54, fifty undos reach v4.
    assert_eq!(s.document().activity_names["A"], "v4", "the oldest five edits fell off the history");
    assert!(!s.can_undo());
    let mut redone = 0;
    while s.redo() { redone += 1; }
    assert_eq!(redone, 50);
    assert_eq!(s.document().activity_names["A"], "v54");
}

#[test]
fn a_new_edit_clears_redo() {
    let mut s = Session::new(new_document("UB", "Undo bounds", "2153-01-01 08:00").unwrap()).unwrap();
    add(&mut s, "A", "one");
    rename(&mut s, "A", "two");
    assert!(s.undo());
    assert!(s.can_redo());
    rename(&mut s, "A", "three");
    assert!(!s.can_redo(), "an edit after Undo drops the redo history");
    assert!(!s.redo());
    assert_eq!(s.document().activity_names["A"], "three");
}

#[test]
fn a_grouped_command_is_one_undo_step() {
    let mut s = Session::new(new_document("UB", "Undo bounds", "2153-01-01 08:00").unwrap()).unwrap();
    add(&mut s, "A", "a");
    add(&mut s, "B", "b");
    s.execute(Command::GlobalNames { changes: vec![
        GlobalNameChange { activity_id: "A".into(), old_name: "a".into(), new_name: "A2".into() },
        GlobalNameChange { activity_id: "B".into(), old_name: "b".into(), new_name: "B2".into() },
    ] }).unwrap();
    assert!(s.undo());
    assert_eq!(s.document().activity_names["A"], "a");
    assert_eq!(s.document().activity_names["B"], "b");
    assert!(s.redo());
    assert_eq!(s.document().activity_names["B"], "B2");
}

#[test]
fn a_refused_edit_leaves_history_unchanged() {
    let mut s = Session::new(new_document("UB", "Undo bounds", "2153-01-01 08:00").unwrap()).unwrap();
    add(&mut s, "A", "a");
    assert!(s.undo());
    assert!(s.can_redo());
    assert!(s.execute(Command::DeleteActivity { id: "MISSING".into() }).is_err());
    assert!(s.can_redo(), "a refused command neither adds an undo step nor clears redo");
}
