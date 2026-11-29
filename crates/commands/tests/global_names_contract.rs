use sam_commands::{new_document, preview_global_names, Command, GlobalNameChange, Session};
use serde_json::json;

#[test]
fn preview_and_atomic_stale_batch() {
    let mut session = Session::new(new_document("GLOBAL", "Project", "2159-01-01 08:00").unwrap()).unwrap();
    for id in ["A", "B", "C"] {
        session.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Old {id}"), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    let rows = vec![
        GlobalNameChange { activity_id: "A".into(), old_name: "Old A".into(), new_name: "New A".into() },
        GlobalNameChange { activity_id: "B".into(), old_name: "Old B".into(), new_name: "New B".into() },
    ];
    let before = json!(session.state());
    preview_global_names(session.document(), &rows).unwrap();
    assert_eq!(json!(session.state()), before);
    let mut stale = rows.clone();
    stale[1].old_name = "wrong".into();
    assert!(session.execute(Command::GlobalNames { changes: stale }).is_err());
    assert_eq!(json!(session.state()), before);
    session.execute(Command::GlobalNames { changes: rows.clone() }).unwrap();
    assert_eq!(session.document().activity_names["A"], "New A");
    assert_eq!(session.document().activity_names["C"], "Old C");
    assert!(session.undo());
    assert_eq!(json!(session.state()), before);
    assert!(session.redo());
    assert!(session.execute(Command::GlobalNames { changes: rows }).is_err());
}

#[test]
fn preview_receipt_cancels_and_rejects_uncommitted_intervening_edit() {
    let mut session = Session::new(new_document("PREVIEW", "Project", "2161-01-01 08:00").unwrap()).unwrap();
    for id in ["X", "Y", "Z"] {
        session.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Old {id}"), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    let rows = vec![
        GlobalNameChange { activity_id: "X".into(), old_name: "Old X".into(), new_name: "New X".into() },
        GlobalNameChange { activity_id: "Y".into(), old_name: "Old Y".into(), new_name: "New Y".into() },
    ];
    let original = json!(session.state());
    let cancelled = session.preview_global_names(rows.clone()).unwrap();
    assert_eq!(cancelled.rows().len(), 2);
    drop(cancelled);
    assert_eq!(json!(session.state()), original);
    let stale = session.preview_global_names(rows.clone()).unwrap();
    let revision = session.revision();
    session.execute(Command::UpsertActivity { previous_id: Some("Z".into()), id: "Z".into(), name: "Changed Z".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    assert_eq!(session.revision(), revision);
    let intervening = json!(session.state());
    assert!(session.apply_global_names_preview(stale).is_err());
    assert_eq!(json!(session.state()), intervening);
    let fresh = session.preview_global_names(rows).unwrap();
    session.apply_global_names_preview(fresh).unwrap();
    assert_eq!(session.document().activity_names["X"], "New X");
    assert_eq!(session.document().activity_names["Y"], "New Y");
    assert_eq!(session.document().activity_names["Z"], "Changed Z");
    assert!(session.undo());
    assert_eq!(json!(session.state()), intervening);
}
