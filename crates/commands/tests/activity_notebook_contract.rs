#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};

fn run(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value::<Command>(v).unwrap())
}

#[test]
fn reserved_two_activity_notebook_consumer() {
    let _test_temp = test_temp::TempDir::new();
    let dir = _test_temp.path()

.join(format!(
            "consumer-{}",
            std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("workspace.db");
    let backup = dir.join("original-backup.db");
    let mut store = Workspace::create(&path).unwrap();
    let mut s =
        Session::new(new_document("RESERVED45", "Two activities", "2157-03-12 08:00").unwrap())
.unwrap();
    for id in ["A45", "B45"] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8})).unwrap();
    }
    s.save(&mut store).unwrap();
    store.backup(&backup).unwrap();
    let backup_bytes = std::fs::read(&backup).unwrap();
    let mut stale = Session::open(&store, "RESERVED45").unwrap();
    // Setup: this stale session replays the family edit to prove the revision conflict; the generic route no longer admits it.
    stale.allow_direct_family_editing();
    let original_input = json!(s.document().input);
    let a = json!({"activity_id":"A45","topic_id":"safety","topic":"Safety","text":"First line\nÉtage two"});
    let b = json!({"activity_id":"B45","topic_id":"safety","topic":"Notes","text":"مرحبا\nSecond line"});
    run(
        &mut s,
        json!({"command":"save_note","note":a,"replace":false}),
)
.unwrap();
    run(
        &mut s,
        json!({"command":"save_note","note":b,"replace":false}),
)
.unwrap();
    let first_revision = s.save(&mut store).unwrap();
    let first_rows = s.document().activity_notes.clone();
    let replacement =
        json!({"activity_id":"A45","topic_id":"safety","topic":"Updated","text":"Changed\n✓"});
    run(
        &mut s,
        json!({"command":"save_note","note":replacement,"replace":true}),
)
.unwrap();
    run(
        &mut s,
        json!({"command":"remove_note","activity_id":"B45","topic_id":"SAFETY"}),
)
.unwrap();
    let final_rows = s.document().activity_notes.clone();
    assert_eq!(final_rows.len(), 1);
    assert!(s.undo());
    assert_eq!(s.document().activity_notes.len(), 2);
    assert!(s.undo());
    assert_eq!(s.document().activity_notes, first_rows);
    assert!(s.redo());
    assert!(s.redo());
    assert_eq!(s.document().activity_notes, final_rows);
    s.save(&mut store).unwrap();
    run(
        &mut stale,
        json!({"command":"save_note","note":a,"replace":false}),
)
.unwrap();
    assert!(stale.save(&mut store).is_err());
    let reopened = Session::open(&store, "RESERVED45").unwrap();
    assert_eq!(reopened.document().activity_notes, final_rows);
    assert_eq!(json!(reopened.document().input), original_input);
    assert_eq!(
        Session::recover(&store, "RESERVED45", first_revision)
.unwrap()
.document()
.activity_notes,
        first_rows
);
    assert_eq!(std::fs::read(&backup).unwrap(), backup_bytes);
    let backed_up = Workspace::open(&backup).unwrap();
    assert!(
        Session::open(&backed_up, "RESERVED45")
.unwrap()
.document()
.activity_notes
.is_empty()
);
}

#[test]
fn opaque_notes_survive_storage_and_refuse_edits_after_reopen() {
    let mut s =
        Session::new(new_document("OPAQUE44", "Notes", "2150-01-01 08:00").unwrap()).unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    let mut doc = s.document().clone();
    let opaque = json!({"kind":"future_note", "refs":["A"], "payload":{"version":9}});
    doc.activity_notes.push(opaque.clone());
    let mut s = Session::new(doc).unwrap();
    let _test_temp = test_temp::TempDir::new();
    let path = _test_temp.path()

.join(format!(
            "opaque-{}.db",
            std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut db = Workspace::create(&path).unwrap();
    let revision = s.save(&mut db).unwrap();
    let mut reopened = Session::open(&db, "OPAQUE44").unwrap();
    let before = json!(reopened.state());
    for cmd in [
        json!({"command":"save_note","note":{"activity_id":"A","topic_id":"x","topic":"X","text":"text"},"replace":false}),
        json!({"command":"delete_activity","id":"A"}),
    ] {
        assert!(run(&mut reopened, cmd).is_err());
        assert_eq!(json!(reopened.state()), before);
    }
    assert_eq!(reopened.document().activity_notes, vec![opaque.clone()]);
    assert_eq!(
        Session::recover(&db, "OPAQUE44", revision)
.unwrap()
.document()
.activity_notes,
        vec![opaque]
);
    assert!(
        sam_exchange::project_export::export(reopened.document(), "2150-01-01", "USD").is_err()
);
}

#[test]
fn source_backed_note_edits_adopt_without_changing_original() {
    let mut native =
        Session::new(new_document("SOURCE44", "Source", "2150-01-01 08:00").unwrap()).unwrap();
    run(&mut native, json!({"command":"upsert_activity","previous_id":null,"id":"T1","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    let source = sam_exchange::project_export::export(native.document(), "2150-01-01", "USD")
.unwrap()
.bytes;
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let doc = sam_exchange::project_import::preview(
        source.clone(),
        sam_exchange::TextEncoding::Windows1252,
        context,
)
.unwrap()
.document;
    let id = doc.input.activities[0].id.clone();
    let mut s = Session::new(doc).unwrap();
    // refused; what stays is the original source, byte for byte.
    for cmd in [
        json!({"command":"save_note","note":{"activity_id":id,"topic_id":"x","topic":"X","text":"text"},"replace":false}),
        json!({"command":"remove_note","activity_id":id,"topic_id":"x"}),
    ] {
        run(&mut s, cmd).unwrap_or_else(|e| panic!("note edit: {e}"));
        assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, source);
    }
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, source);
    let mut invalid = s.document().clone();
    invalid
.activity_notes
.push(json!({"kind":"future","ref":id}));
    assert!(Session::new(invalid.clone()).is_ok());
    assert!(sam_exchange::source_names::export(&invalid).is_err());
    assert!(sam_exchange::source_codes::export(&invalid).is_err());
    assert!(sam_exchange::project_export::export(&invalid, "2150-01-01", "USD").is_err());
}

#[test]
fn notes_block_lossy_changes_and_opaque_rows_remain_intact() {
    let mut s = Session::new(new_document("NOTE43", "Notes", "2150-01-01 08:00").unwrap()).unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    let note = json!({"activity_id":"A","topic_id":"safety","topic":"Safety","text":"First"});
    run(
        &mut s,
        json!({"command":"save_note","note":note,"replace":false}),
)
.unwrap();
    let before = json!(s.state());
    for command in [
        json!({"command":"save_note","note":note,"replace":false}),
        json!({"command":"delete_activity","id":"A"}),
    ] {
        assert!(run(&mut s, command).is_err());
        assert_eq!(json!(s.state()), before);
    }
    // A single Activity ID edit carries the activity's notes with it, as a renumber does.
    let mut edited = Session::new(s.document().clone()).unwrap();
    run(&mut edited, json!({"command":"upsert_activity","previous_id":"A","id":"C","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    assert_eq!(edited.document().activity_notes[0]["activity_id"], "C");
    assert_eq!(edited.document().activity_notes[0]["text"], "First");
    // Activity notes are written (TASKMEMO) since A11.
    assert!(sam_exchange::project_export::export(s.document(), "2150-01-01", "USD").is_ok());
    let mut doc = s.document().clone();
    let opaque = json!({"kind":"future","refs":["A"]});
    doc.activity_notes.push(opaque.clone());
    let mut s = Session::new(doc).unwrap();
    let before = json!(s.state());
    assert!(
        run(
            &mut s,
            json!({"command":"remove_note","activity_id":"A","topic_id":"safety"})
)
.is_err()
);
    assert!(run(&mut s, json!({"command":"delete_activity","id":"A"})).is_err());
    assert_eq!(json!(s.state()), before);
    assert_eq!(s.document().activity_notes[1], opaque);
}
