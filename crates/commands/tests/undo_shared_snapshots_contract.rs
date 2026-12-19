// r30-speed: Undo and Redo give back exactly the earlier state when the steps leave out the retained file they share with the
// neighbouring state, and the saved bytes of every state are the ones it had before.
use sam_commands::{Command, Session, new_document};

fn add(id: &str) -> Command {
    serde_json::from_value(serde_json::json!({
        "command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": 8
    })).unwrap()
}

fn bytes_of(session: &Session) -> Vec<u8> {
    serde_json::to_vec(session.state()).unwrap()
}

fn walk(mut session: Session) {
    // The state after each edit, as saved bytes.
    let mut states = vec![bytes_of(&session)];
    for id in ["W1", "W2", "W3", "W4"] {
        session.execute(add(id)).unwrap();
        states.push(bytes_of(&session));
    }
    // Undo walks back through every one of them, then Redo forward again.
    for expected in states.iter().rev().skip(1) {
        assert!(session.undo());
        assert_eq!(&bytes_of(&session), expected, "Undo gave back a different state");
    }
    assert!(!session.undo());
    for expected in states.iter().skip(1) {
        assert!(session.redo());
        assert_eq!(&bytes_of(&session), expected, "Redo gave back a different state");
    }
    assert!(!session.redo());
    // Part way back, a new edit drops the steps ahead; Undo then still walks back exactly.
    assert!(session.undo());
    assert!(session.undo());
    session.execute(add("W5")).unwrap();
    assert!(!session.redo());
    let with_e = bytes_of(&session);
    assert!(session.undo());
    assert_eq!(bytes_of(&session), states[2], "Undo after a new edit gave back a different state");
    assert!(session.redo());
    assert_eq!(bytes_of(&session), with_e);
}

#[test]
fn undo_and_redo_restore_the_exact_state_of_a_project_without_a_retained_file() {
    let doc = new_document("UNDOSH1", "Development", "2150-01-01 08:00").unwrap();
    walk(Session::new(doc).unwrap());
}

#[test]
fn undo_and_redo_restore_the_exact_state_and_the_retained_file_of_a_project_with_one() {
    let mut doc = new_document("UNDOSH2", "Development", "2150-01-01 08:00").unwrap();
    // A real retained file: the project's own schedule file, as an import keeps it (the project rules read it).
    let bytes = sam_exchange::project_export::export(&doc, "2150-01-01", "USD").unwrap().bytes;
    doc.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.clone(),
    });
    doc.original_source_xer = doc.source_xer.clone();
    let mut session = Session::new(doc.clone()).unwrap();
    session.execute(add("A")).unwrap();
    assert!(session.undo());
    let source = session.document().source_xer.as_ref().unwrap();
    assert_eq!(source.bytes, bytes);
    assert_eq!(session.document().original_source_xer.as_ref().unwrap().bytes, bytes);
    assert!(session.redo());
    assert_eq!(session.document().source_xer.as_ref().unwrap().bytes, bytes);
    // The whole walk on a fresh session of the same project (it starts with no history).
    walk(Session::new(doc).unwrap());
}
