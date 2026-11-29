//! N32 / N33 standalone: a session opened with large text deferred shows the project but refuses every edit,
#[allow(dead_code)]
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{project_payload::NOT_LOADED, Command, Session, new_document};
use sam_storage::Workspace;
use serde_json::json;

#[test]
fn a_deferred_session_refuses_edits_and_saves_and_the_stored_project_keeps_its_text() {
    let temp = test_temp::TempDir::new();
    let mut workspace = Workspace::create(&temp.path().join("w.db")).unwrap();
    let mut whole = Session::new(new_document("DEF", "Deferred", "2025-01-06 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut whole, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    reviewed_seed::run(&mut whole, json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"T","topic":"Topic","text":"The real note"}}));
    whole.save(&mut workspace).unwrap();
    let stored_before = workspace.load("DEF").unwrap();

    let mut deferred = Session::open_deferred(&workspace, "DEF").unwrap();
    assert!(deferred.deferral().is_some_and(|d| !d.objects.is_empty()));
    assert!(serde_json::to_string(deferred.state()).unwrap().contains(NOT_LOADED));
    let revision = deferred.revision();
    // Every way to change or keep the project is refused with the same words, and nothing moves.
    let edit = Command::UpsertActivity { previous_id: None, id: "B".into(), name: "B".into(), wbs: "ROOT".into(), duration_hours: 8 };
    assert!(deferred.execute(edit).unwrap_err().contains("on demand"));
    assert!(deferred.schedule().unwrap_err().contains("on demand"));
    assert!(deferred.save(&mut workspace).unwrap_err().contains("on demand"));
    assert!(!deferred.undo() && !deferred.redo());
    assert_eq!(deferred.revision(), revision);
    let stored_after = workspace.load("DEF").unwrap();
    assert_eq!(stored_after.revision, stored_before.revision);
    assert!(!serde_json::to_string(&stored_after.state).unwrap().contains(NOT_LOADED));

    // The whole read has no deferral and edits again.
    let mut opened = Session::open(&workspace, "DEF").unwrap();
    assert!(opened.deferral().is_none());
    opened.execute(Command::UpsertActivity { previous_id: None, id: "B".into(), name: "B".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
}

type Write = Box<dyn Fn(&mut Session, &mut Workspace) -> Result<(), String>>;

fn every_write() -> Vec<(&'static str, Write)> {
    let mut all: Vec<(&'static str, Write)> = Vec::new();
    macro_rules! write {
        ($name:expr, |$s:ident, $w:ident| $body:expr) => {
            all.push(($name, Box::new(|$s: &mut Session, $w: &mut Workspace| { let _ = &$w; $body })));
        };
    }
    write!("execute", |s, w| s.execute(Command::UpsertActivity { previous_id: None, id: "B".into(), name: "B".into(), wbs: "ROOT".into(), duration_hours: 8 }));
    write!("execute_all", |s, w| s.execute_all(vec![Command::ClearSummary, Command::ClearGlobalChangeHistory]));
    write!("summarize", |s, w| s.execute(Command::Summarize { period: None }));
    write!("recalculate assignment costs", |s, w| s.execute(Command::RecalculateAssignmentCosts { synchronize_overtime_factor: false }));
    write!("auto compute actuals", |s, w| s.execute(Command::SetActivityAutoComputeActuals { id: "A".into(), enabled: true }));
    write!("schedule", |s, w| s.schedule());
    write!("schedule_at", |s, w| s.schedule_at("2025-01-06 08:00"));
    write!("schedule_in_workspace", |s, w| s.schedule_in_workspace(Some(&*w), None));
    write!("in_one_step", |s, w| s.in_one_step(|_| Ok(())));
    write!("save", |s, w| s.save(w).map(|_| ()));
    write!("save_with_export_base", |s, w| s.save_with_export_base(w, None).map(|_| ()));
    write!("restore", |s, w| s.restore(w, 1));
    write!("rename_project", |s, w| s.rename_project("DEF2"));
    write!("capture_baseline", |s, w| s.capture_baseline("B1").map(|_| ()));
    write!("copy_baseline", |s, w| s.copy_baseline("none", None).map(|_| ()));
    write!("update_baseline", |s, w| s.update_baseline("none").map(|_| ()));
    write!("rename_baseline", |s, w| s.rename_baseline("none", "x").map(|_| ()));
    write!("assign_baseline", |s, w| s.assign_baseline(sam_domain::baselines::BaselineSlot::Primary, None));
    write!("remove_baseline", |s, w| s.remove_baseline("none"));
    write!("import baselines from source", |s, w| s.import_baselines_from_source().map(|_| ()));
    write!("clear performance inputs", |s, w| s.clear_performance_inputs());
    write!("save report", |s, w| s.save_report_definition("R", sam_domain::reports::ReportDefinition::new("R", sam_domain::layouts::ActivityLayout::default()), false));
    write!("delete report", |s, w| s.delete_report_definition("R"));
    write!("save batch", |s, w| s.save_report_batch("Bt", Default::default(), false));
    write!("delete batch", |s, w| s.delete_report_batch("Bt"));
    write!("select layout", |s, w| s.select_activity_layout(None));
    write!("import layouts", |s, w| s.import_layouts_plf(b"", false).map(|_| ()));
    write!("import global change file", |s, w| s.import_global_change_file("", sam_commands::global_change::PcfCollision::Replace).map(|_| ()));
    write!("clear leveling", |s, w| if s.clear_leveling() { Ok(()) } else { Err("refused".into()) });
    all
}

#[test]
fn every_write_path_refuses_on_a_deferred_session_and_the_store_refuses_a_placeholder_whatever_built_it() {
    let temp = test_temp::TempDir::new();
    let mut workspace = Workspace::create(&temp.path().join("w.db")).unwrap();
    let mut whole = Session::new(new_document("ALL", "Every write", "2025-01-06 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut whole, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    reviewed_seed::run(&mut whole, json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"T","topic":"Topic","text":"The real note"}}));
    whole.save(&mut workspace).unwrap();
    let before = workspace.load("ALL").unwrap();
    let writes = every_write();
    println!("write paths swept: {}", writes.len());
    for (name, write) in &writes {
        let mut deferred = Session::open_deferred(&workspace, "ALL").unwrap();
        let state_before = serde_json::to_string(deferred.state()).unwrap();
        let outcome = write(&mut deferred, &mut workspace);
        assert!(outcome.is_err(), "{name}: a deferred session accepted a write");
        assert_eq!(serde_json::to_string(deferred.state()).unwrap(), state_before, "{name}: the deferred state changed");
        assert_eq!(workspace.load("ALL").unwrap().revision, before.revision, "{name}: the store moved");
    }
    // The class, not the list: a state that still holds a placeholder is refused by the store itself, even when a
    // fresh session, a reviewed route or any other code built it.
    let deferred = Session::open_deferred(&workspace, "ALL").unwrap();
    let mut disguised = Session::from_persisted_state(deferred.state().clone(), deferred.revision()).unwrap();
    assert!(disguised.deferral().is_none());
    reviewed_seed::run(&mut disguised, json!({"command":"upsert_activity","previous_id":null,"id":"C","name":"C","wbs":"ROOT","duration_hours":8}));
    let refused = disguised.save(&mut workspace).unwrap_err();
    assert!(refused.contains("placeholders"), "{refused}");
    let after = workspace.load("ALL").unwrap();
    assert_eq!(after.revision, before.revision);
    assert!(!serde_json::to_string(&after.state).unwrap().contains(NOT_LOADED));
}
