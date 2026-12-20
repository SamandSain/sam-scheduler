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

#[test]
fn imported_names_can_be_replaced_singly_or_together_without_editing_the_source() {
    let mut local = Session::new(new_document("NAMES", "Names", "2026-11-09 08:00").unwrap()).unwrap();
    for id in ["A1000", "A1010"] {
        local.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Old {id}"), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(local.document(), "2026-11-09", "CAD").unwrap().bytes;
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false, level_during_scheduling: false,
        recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true,
    };
    let imported = sam_exchange::project_import::preview(bytes.clone(), sam_exchange::TextEncoding::Utf8, context).unwrap();
    let mut session = Session::new(imported.document).unwrap();
    for count in [1, 2] {
        let rows = ["A1000", "A1010"].into_iter().take(count).map(|id| GlobalNameChange {
            activity_id: id.into(), old_name: format!("Old {id}"), new_name: format!("New {id}"),
        }).collect();
        let approved = session.preview_global_names(rows).unwrap();
        session.apply_global_names_preview(approved).unwrap();
        assert_eq!(session.document().activity_names["A1000"], "New A1000");
        assert_eq!(session.document().activity_names["A1010"], if count == 1 { "Old A1010" } else { "New A1010" });
        assert_eq!(session.document().source_xer.as_ref().unwrap().bytes, bytes);
        assert!(session.undo());
        assert_eq!(session.document().activity_names["A1000"], "Old A1000");
    }
}
