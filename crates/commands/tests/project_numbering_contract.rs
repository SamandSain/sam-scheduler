use sam_commands::{Command, Session, new_document, next_activity_id};
use sam_domain::workspace::ActivityNumbering;

#[test]
fn project_numbering_drives_new_ids_and_is_undoable() {
    let mut session = Session::new(new_document("PN", "Numbering", "2026-11-09 08:00").unwrap()).unwrap();
    let defaults = ActivityNumbering { prefix:"JOB-".into(), base:"0010".into(), step:"5.0".into() };
    session.execute(Command::SetActivityNumbering { numbering: defaults }).unwrap();
    assert_eq!(next_activity_id(session.document()).unwrap(), "JOB-0010");
    session.execute(Command::UpsertActivity { previous_id: None, id:"job-0010".into(), name:"First".into(), wbs:"ROOT".into(), duration_hours:8 }).unwrap();
    assert_eq!(next_activity_id(session.document()).unwrap(), "JOB-0015");
    assert!(session.undo());
    assert_eq!(next_activity_id(session.document()).unwrap(), "JOB-0010");
    assert!(session.undo());
    assert_eq!(next_activity_id(session.document()).unwrap(), "A1000");
    let invalid = ActivityNumbering { prefix:"BAD/".into(), base:"10".into(), step:"0".into() };
    assert!(session.execute(Command::SetActivityNumbering { numbering: invalid }).is_err());
    let limit = ActivityNumbering { prefix:"X".into(), base:u64::MAX.to_string(), step:"1".into() };
    session.execute(Command::SetActivityNumbering { numbering: limit }).unwrap();
    let id = next_activity_id(session.document()).unwrap();
    session.execute(Command::UpsertActivity { previous_id:None, id, name:"Last number".into(), wbs:"ROOT".into(), duration_hours:8 }).unwrap();
    assert!(next_activity_id(session.document()).is_err());
}

#[test]
fn edited_imported_defaults_roundtrip_through_xer() {
    let mut original = Session::new(new_document("PNX", "Numbering export", "2026-11-09 08:00").unwrap()).unwrap();
    original.execute(Command::UpsertActivity { previous_id:None, id:"A1000".into(), name:"Work".into(), wbs:"ROOT".into(), duration_hours:8 }).unwrap();
    let bytes = sam_exchange::project_export::export(original.document(), "2026-11-09", "CAD").unwrap().bytes;
    let context = sam_exchange::project_import::ImportContext::from_settings(&original.document().settings);
    let imported = sam_exchange::project_import::preview(bytes.clone(), sam_exchange::TextEncoding::Windows1252, context.clone()).unwrap().document;
    let mut session = Session::new(imported).unwrap();
    session.execute(Command::SetActivityNumbering { numbering: ActivityNumbering { prefix:"B-".into(), base:"0020".into(), step:"4".into() } }).unwrap();
    assert_eq!(next_activity_id(session.document()).unwrap(), "B-0020");
    let edited = sam_exchange::source_codes::export(session.document()).unwrap().bytes;
    let reread = sam_exchange::project_import::preview(edited, sam_exchange::TextEncoding::Windows1252, context).unwrap().document;
    assert_eq!(reread.activity_numbering.as_ref().unwrap().prefix, "B-");
    assert_eq!(reread.activity_numbering.as_ref().unwrap().base, "0020");
    assert_eq!(reread.activity_numbering.as_ref().unwrap().step, "4");
    assert_eq!(session.document().source_xer.as_ref().unwrap().bytes, bytes);
}

#[test]
fn project_finish_edit_roundtrips_and_undo_restores_original_bytes() {
    let mut original = Session::new(new_document("PF", "Finish export", "2026-11-09 08:00").unwrap()).unwrap();
    original.execute(Command::UpsertActivity { previous_id:None, id:"A1000".into(), name:"Work".into(), wbs:"ROOT".into(), duration_hours:8 }).unwrap();
    let bytes = sam_exchange::project_export::export(original.document(), "2026-11-09", "CAD").unwrap().bytes;
    let context = sam_exchange::project_import::ImportContext::from_settings(&original.document().settings);
    let imported = sam_exchange::project_import::preview(bytes.clone(), sam_exchange::TextEncoding::Windows1252, context.clone()).unwrap().document;
    let mut session = Session::new(imported).unwrap();
    session.execute(Command::SetProjectMustFinishBy { date:Some("2026-11-30 17:00".into()) }).unwrap();
    let edited = sam_exchange::source_codes::export(session.document()).unwrap().bytes;
    let reread = sam_exchange::project_import::preview(edited, sam_exchange::TextEncoding::Windows1252, context).unwrap().document;
    assert_eq!(reread.input.project.must_finish_by.as_deref(), Some("2026-11-30 17:00"));
    assert!(session.undo());
    assert_eq!(sam_exchange::source_codes::export(session.document()).unwrap().bytes, bytes);
}
