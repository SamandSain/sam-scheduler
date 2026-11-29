use sam_commands::{Command, Session};
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
#[path = "support/header_date.rs"]
mod header_date;
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "sam-import-{}-{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        ext
))
}
fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

#[test]
fn fixed_duration_without_assignments_schedules_with_its_original_duration() {
    let baseline = project_import::preview(source(), TextEncoding::Windows1252, context()).unwrap();
    let changed = project_import::preview(alter(source(), "TASK", "duration_type", "DT_FixedDrtn"), TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(changed.document.input.activities[0].duration_type, "fixed_duration");
    let original = sam_engine::calculate(&baseline.document.input, &baseline.document.settings).unwrap();
    let fixed = sam_engine::calculate(&changed.document.input, &changed.document.settings).unwrap();
    assert_eq!(serde_json::to_value(original).unwrap(), serde_json::to_value(fixed).unwrap());
}

#[test]
fn planned_finish_import_retains_exact_untouched_source_export() {
    let bytes = alter(source(), "TASK", "target_end_date", "2027-04-05 17:00");
    let preview = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(preview.document.activity_planned_finishes["A1000"], "2027-04-05 17:00");
    assert_eq!(sam_exchange::source_names::export(&preview.document).unwrap().bytes, bytes);
}

#[test]
fn date_only_planned_finish_imports_and_preserves_original_xer() {
    let bytes = alter(source(), "TASK", "target_end_date", "2026-09-27");
    let preview = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(preview.document.activity_planned_finishes["A1000"], "2026-09-27 00:00");
    Session::new(preview.document.clone()).unwrap();
    assert_eq!(sam_exchange::source_names::export(&preview.document).unwrap().bytes, bytes);
}

#[test]
fn previously_unread_planned_finish_cannot_block_import() {
    for value in ["27-Sep-2026", "0000-01-01", "2026-9-27 08:00"] {
        let bytes = alter(source(), "TASK", "target_end_date", value);
        let preview = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
        assert!(!preview.document.activity_planned_finishes.contains_key("A1000"));
        assert!(preview.report.notes.iter().any(|note| note.contains("unrecognized planned finish")));
        Session::new(preview.document.clone()).unwrap();
        assert_eq!(sam_exchange::source_names::export(&preview.document).unwrap().bytes, bytes);
    }
}

#[test]
fn original_source_export_survives_a_working_source_snapshot() {
    let original = source();
    let mut doc = project_import::preview(original.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    doc.original_source_xer = doc.source_xer.clone();
    let working = alter(original.clone(), "TASK", "target_end_date", "2026-09-27");
    doc.source_xer.as_mut().unwrap().sha256 = sam_domain::sha256(&working);
    doc.source_xer.as_mut().unwrap().bytes = working;
    let session = Session::new(doc).unwrap();
    let output = path("xer");
    session.export_original_xer(&output).unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), original);
}

#[test]
fn imported_activity_copy_keeps_source_records_and_undo() {
    let original = source();
    let doc = project_import::preview(original.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let wbs = session.document().input.wbs[0].id.clone();
    let ids = vec!["A1000".to_owned(), "A1010".to_owned()];
    let clipboard = session.copy_activities(ids, false).unwrap();
    let rows = [
        sam_commands::RenumberRow { original: "A1000".into(), proposed: "NEW100".into() },
        sam_commands::RenumberRow { original: "A1010".into(), proposed: "NEW110".into() },
    ];
    let opts = sam_commands::CopyOptions { relationships: true, only_between: true, ..Default::default() };
    session.paste_activities(&clipboard, &wbs, &rows, &opts).unwrap();
    assert!(session.document().input.relationships.iter().any(|r| r.predecessor == "NEW100" && r.successor == "NEW110"));
    let active = session.document().source_xer.as_ref().unwrap();
    let xer = XerDocument::parse(active.bytes.clone(), TextEncoding::Windows1252).unwrap();
    let tasks = xer.table("TASK").unwrap();
    let key = tasks.field("task_id").unwrap();
    assert_eq!(tasks.rows.len(), 4);
    assert_eq!(tasks.rows.iter().map(|r| &r[key]).collect::<std::collections::BTreeSet<_>>().len(), 4);
    assert_eq!(session.document().original_source_xer.as_ref().unwrap().bytes, original);
    assert!(session.undo());
    assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
    let cut = session.copy_activities(vec!["A1000".into(), "A1010".into()], true).unwrap();
    session.paste_activities(&cut, &wbs, &rows, &opts).unwrap();
    assert_eq!(session.document().input.activities.len(), 2);
    assert!(session.document().input.activities.iter().any(|a| a.id == "NEW100"));
    assert!(session.document().input.relationships.iter().any(|r| r.predecessor == "NEW100" && r.successor == "NEW110"));
    assert!(session.undo());
    assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn activity_copy_accepts_lenient_original_xer() {
    let bytes = source();
    let text = String::from_utf8(bytes).unwrap().replace("%E\r\n", "");
    let bytes = text.into_bytes();
    let doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(sam_exchange::source_codes::export(&doc).unwrap().bytes, bytes);
    let mut session = Session::new(doc).unwrap();
    let wbs = session.document().input.wbs[0].id.clone();
    let clip = session.copy_activities(vec!["A1000".into()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: "A1000".into(), proposed: "NEW100".into() }];
    session.paste_activities(&clip, &wbs, &rows, &Default::default()).unwrap();
    assert!(session.document().input.activities.iter().any(|a| a.id == "NEW100"));
    assert_eq!(session.document().original_source_xer.as_ref().unwrap().bytes, bytes);
}

#[test]
fn activity_copy_preserves_a_pending_source_duration_edit() {
    let doc = project_import::preview(source(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let activity = session.document().input.activities.iter().find(|a| a.id == "A1000").unwrap().clone();
    let name = session.document().activity_names[&activity.id].clone();
    session.execute(Command::UpsertActivity { previous_id: Some(activity.id.clone()), id: activity.id.clone(), name, wbs: activity.wbs.clone(), duration_hours: 32 }).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let case_id = session.document().input.case_id.clone();
    let clip = session.copy_activities(vec![activity.id.clone()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: activity.id, proposed: "NEW100".into() }];
    session.paste_activities(&clip, &activity.wbs, &rows, &Default::default()).unwrap();
    assert_eq!(session.document().input.activities.iter().find(|a| a.id == "NEW100").unwrap().duration_hours.whole(), Some(32));
    assert_eq!(session.document().input.case_id, case_id);
    let output = path("xer"); session.export_xer_source_edits(&output).unwrap();
    assert!(session.undo()); assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn activity_copy_preserves_pending_edits_in_lenient_source() {
    let bytes = String::from_utf8(source()).unwrap().replace("%E\r\n", "").into_bytes();
    let doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let activity = session.document().input.activities.iter().find(|a| a.id == "A1000").unwrap().clone();
    let name = session.document().activity_names[&activity.id].clone();
    session.execute(Command::UpsertActivity { previous_id: Some(activity.id.clone()), id: activity.id.clone(), name, wbs: activity.wbs.clone(), duration_hours: 32 }).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let clip = session.copy_activities(vec![activity.id.clone()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: activity.id, proposed: "NEW100".into() }];
    session.paste_activities(&clip, &activity.wbs, &rows, &Default::default()).unwrap();
    assert_eq!(session.document().input.activities.iter().find(|a| a.id == "NEW100").unwrap().duration_hours.whole(), Some(32));
    assert_eq!(session.document().original_source_xer.as_ref().unwrap().bytes, bytes);
    assert!(session.undo()); assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn activity_copy_preserves_combined_source_id_name_and_duration_edits() {
    let doc = project_import::preview(source(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let activity = session.document().input.activities.iter().find(|a| a.id == "A1000").unwrap().clone();
    session.execute(Command::UpsertActivity { previous_id: Some(activity.id), id: "REN1000".into(), name: "Renamed".into(), wbs: activity.wbs.clone(), duration_hours: 32 }).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let clip = session.copy_activities(vec!["REN1000".into()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: "REN1000".into(), proposed: "NEW100".into() }];
    session.paste_activities(&clip, &activity.wbs, &rows, &Default::default()).unwrap();
    assert_eq!(session.document().activity_names["NEW100"], "Renamed");
    assert_eq!(session.document().input.activities.iter().find(|a| a.id == "NEW100").unwrap().duration_hours.whole(), Some(32));
    let output = path("xer"); session.export_xer_source_edits(&output).unwrap();
    assert!(session.undo()); assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn activity_copy_preserves_progress_not_supported_by_source_writer() {
    let doc = project_import::preview(source(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let activity = session.document().input.activities.iter().find(|a| a.id == "A1000").unwrap().clone();
    session.execute(Command::ActivityProgress {
        id: activity.id.clone(), status: "in_progress".into(),
        actual_start: Some("2026-11-09 08:00".into()), actual_finish: None,
        remaining_duration_hours: sam_domain::schedule::Hours::from_whole(8),
    }).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let clip = session.copy_activities(vec![activity.id.clone()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: activity.id, proposed: "NEW100".into() }];
    session.paste_activities(&clip, &activity.wbs, &rows, &Default::default()).unwrap();
    let copied = session.document().input.activities.iter().find(|a| a.id == "NEW100").unwrap();
    assert_eq!(copied.status, "in_progress");
    assert_eq!(copied.actual_start.as_deref(), Some("2026-11-09 08:00"));
    assert_eq!(copied.remaining_duration_hours.unwrap().whole(), Some(8));
    let source = session.document().source_xer.as_ref().unwrap();
    let raw = XerDocument::parse(source.bytes.clone(), TextEncoding::Windows1252).unwrap();
    let task = raw.table("TASK").unwrap();
    let code = task.field("task_code").unwrap();
    assert!(task.rows.iter().any(|row| row[code] == "NEW100"));
    // The source writer refused copied progress until X3. Since X3 the paste first writes the supported edits into
    // the retained packet (activity_clipboard materialize_supported_edits, through the X3 schedule writer), so the
    // exported file must carry the copy's progress exactly; losing it would be silent.
    let output = path("xer");
    session.export_xer_source_edits(&output).unwrap();
    let written = project_import::preview(std::fs::read(&output).unwrap(), TextEncoding::Windows1252, context()).unwrap().document;
    for id in ["A1000", "NEW100"] {
        let row = written.input.activities.iter().find(|a| a.id == id).unwrap();
        assert_eq!((row.status.as_str(), row.actual_start.as_deref()), ("in_progress", Some("2026-11-09 08:00")), "{id}");
        assert_eq!(row.remaining_duration_hours.unwrap().whole(), Some(8), "{id}");
    }
    assert!(session.undo()); assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn imported_project_can_copy_and_cut_locally_added_activities() {
    let doc = project_import::preview(source(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let wbs = session.document().input.wbs[0].id.clone();
    session.execute(Command::UpsertActivity { previous_id: None, id: "LOCAL".into(), name: "Local task".into(), wbs: wbs.clone(), duration_hours: 8 }).unwrap();
    session.execute(Command::Link { predecessor: "A1000".into(), successor: "LOCAL".into() }).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let clipboard = session.copy_activities(vec!["A1000".into(), "LOCAL".into()], false).unwrap();
    let rows = [
        sam_commands::RenumberRow { original: "A1000".into(), proposed: "NEW100".into() },
        sam_commands::RenumberRow { original: "LOCAL".into(), proposed: "NEW200".into() },
    ];
    let opts = sam_commands::CopyOptions { relationships: true, only_between: true, ..Default::default() };
    session.paste_activities(&clipboard, &wbs, &rows, &opts).unwrap();
    assert_eq!(session.document().activity_names["NEW200"], "Local task");
    assert!(session.document().input.relationships.iter().any(|r| r.predecessor == "NEW100" && r.successor == "NEW200"));
    // Locally added activities were refused by the source writer until X3, which writes new activities and links
    // into the retained packet; the export must carry the local activity, both copies and the copied link
    //.
    let output = path("xer");
    session.export_xer_source_edits(&output).unwrap();
    let written = project_import::preview(std::fs::read(&output).unwrap(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(written.activity_names["LOCAL"], "Local task");
    assert_eq!(written.activity_names["NEW200"], "Local task");
    assert!(written.input.activities.iter().any(|a| a.id == "NEW100"));
    assert!(written.input.relationships.iter().any(|r| r.predecessor == "A1000" && r.successor == "LOCAL"));
    assert!(written.input.relationships.iter().any(|r| r.predecessor == "NEW100" && r.successor == "NEW200"));
    assert!(session.undo()); assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
    let cut = session.copy_activities(vec!["LOCAL".into()], true).unwrap();
    session.paste_activities(&cut, &wbs, &rows[1..], &opts).unwrap();
    assert!(!session.document().input.activities.iter().any(|a| a.id == "LOCAL"));
    assert!(session.document().input.activities.iter().any(|a| a.id == "NEW200"));
    assert!(session.undo()); assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn imported_project_can_paste_into_locally_added_wbs() {
    let original = source();
    let doc = project_import::preview(original.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let root = session.document().input.wbs[0].id.clone();
    session.execute(Command::AddWbs { id: "TARGET".into(), name: "New target".into(), parent: root }).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let clip = session.copy_activities(vec!["A1000".into()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: "A1000".into(), proposed: "NEW100".into() }];
    session.paste_activities(&clip, "TARGET", &rows, &Default::default()).unwrap();
    assert_eq!(session.document().input.activities.iter().find(|a| a.id == "NEW100").unwrap().wbs, "TARGET");
    let raw = XerDocument::parse(session.document().source_xer.as_ref().unwrap().bytes.clone(), TextEncoding::Windows1252).unwrap();
    let wbs = raw.table("PROJWBS").unwrap();
    let source_id = &wbs.rows.iter().find(|r| r[wbs.field("wbs_short_name").unwrap()] == "TARGET").unwrap()[wbs.field("wbs_id").unwrap()];
    let tasks = raw.table("TASK").unwrap();
    let copied = tasks.rows.iter().find(|r| r[tasks.field("task_code").unwrap()] == "NEW100").unwrap();
    assert_eq!(&copied[tasks.field("wbs_id").unwrap()], source_id);
    let output = path("xer"); session.export_xer_source_edits(&output).unwrap();
    let reopened = project_import::preview(std::fs::read(&output).unwrap(), TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(reopened.document.input.activities.iter().find(|a| a.id == "NEW100").unwrap().wbs, "TARGET");
    assert_eq!(session.document().original_source_xer.as_ref().unwrap().bytes, original);
    assert!(session.undo()); assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn imported_project_paste_creates_missing_wbs_ancestor_chain() {
    let doc = project_import::preview(source(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let root = session.document().input.wbs[0].id.clone();
    session.execute(Command::AddWbs { id: "PARENT".into(), name: "New parent".into(), parent: root }).unwrap();
    session.execute(Command::AddWbs { id: "CHILD".into(), name: "New child".into(), parent: "PARENT".into() }).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let clip = session.copy_activities(vec!["A1000".into()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: "A1000".into(), proposed: "NEW100".into() }];
    session.paste_activities(&clip, "CHILD", &rows, &Default::default()).unwrap();
    let output = path("xer"); session.export_xer_source_edits(&output).unwrap();
    let reopened = project_import::preview(std::fs::read(&output).unwrap(), TextEncoding::Windows1252, context()).unwrap();
    assert!(reopened.document.input.wbs.iter().any(|w| w.id == "CHILD" && w.parent.as_deref() == Some("PARENT")));
    assert_eq!(reopened.document.input.activities.iter().find(|a| a.id == "NEW100").unwrap().wbs, "CHILD");
    assert!(session.undo()); assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn new_wbs_paste_accepts_source_without_wbs_code_column() {
    let mut xer = XerDocument::parse(source(), TextEncoding::Windows1252).unwrap();
    let wbs = xer.tables.iter_mut().find(|t| t.name == "PROJWBS").unwrap();
    let column = wbs.field("wbs_short_name").unwrap();
    wbs.fields.remove(column);
    for row in &mut wbs.rows { row.remove(column); }
    let mut text = xer.header.join("\t") + "\r\n";
    for t in xer.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows { text += &format!("%R\t{}\r\n", row.join("\t")); }
    }
    text += "%E\r\n";
    let original = text.into_bytes();
    let doc = project_import::preview(original.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(sam_exchange::source_codes::export(&doc).unwrap().bytes, original);
    let mut renamed = doc.clone();
    renamed.activity_names.insert("A1000".into(), "Renamed task".into());
    let changed = sam_exchange::source_codes::export(&renamed).unwrap().bytes;
    let reopened = project_import::preview(changed, TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(reopened.document.activity_names["A1000"], "Renamed task");
    let mut session = Session::new(doc).unwrap();
    let root = session.document().input.wbs[0].id.clone();
    session.execute(Command::AddWbs { id: "TARGET".into(), name: "New target".into(), parent: root }).unwrap();
    let clip = session.copy_activities(vec!["A1000".into()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: "A1000".into(), proposed: "NEW100".into() }];
    session.paste_activities(&clip, "TARGET", &rows, &Default::default()).unwrap();
    assert_eq!(session.document().input.activities.iter().find(|a| a.id == "NEW100").unwrap().wbs, "TARGET");
    assert_eq!(session.document().original_source_xer.as_ref().unwrap().bytes, original);
}

#[test]
fn imported_copy_preserves_selected_child_records_with_new_ids() {
    let original = source();
    let parsed = XerDocument::parse(original.clone(), TextEncoding::Windows1252).unwrap();
    let task = parsed.table("TASK").unwrap();
    let task_id = task.rows[0][task.field("task_id").unwrap()].clone();
    let mut text = String::from_utf8(original).unwrap();
    let end = text.rfind("%E").unwrap();
    let additions = format!(concat!(
        "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\ttask_id\trsrc_id\r\n%R\t900\t{}\t5\r\n",
        // The standard behaviour loads no assignment whose code the file does not define (exchange lib.rs drop_unknown_activity_code_assignments).
        "%T\tACTVTYPE\r\n%F\tactv_code_type_id\tactv_code_type_scope\tactv_code_type\r\n%R\t5\tAS_Global\tPhase\r\n",
        "%T\tACTVCODE\r\n%F\tactv_code_id\tactv_code_type_id\tactv_code_name\tshort_name\r\n%R\t8\t5\tDesign\tDSN\r\n",
        "%T\tTASKACTV\r\n%F\ttask_id\tproj_id\tactv_code_type_id\tactv_code_id\r\n%R\t{}\t{}\t5\t8\r\n",
        "%T\tTASKMEMO\r\n%F\ttask_id\tmemo_type_id\ttask_memo\r\n%R\t{}\t9\tNote\r\n",
        "%T\tTASKPROC\r\n%F\tproc_id\ttask_id\tproc_name\r\n%R\t901\t{}\tStep\r\n",
        "%T\tPROJCOST\r\n%F\tcost_item_id\ttask_id\tcost_name\r\n%R\t902\t{}\tCost\r\n"
), task_id, task_id, task.rows[0][task.field("proj_id").unwrap()].clone(), task_id, task_id, task_id);
    text.insert_str(end, &additions);
    let bytes = text.into_bytes();
    let doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    let before = serde_json::to_value(session.state()).unwrap();
    let wbs = session.document().input.wbs[0].id.clone();
    let clip = session.copy_activities(vec!["A1000".into()], false).unwrap();
    let rows = [sam_commands::RenumberRow { original: "A1000".into(), proposed: "NEW100".into() }];
    let opts = sam_commands::CopyOptions { resources: true, activity_codes: true, specifications: true, steps: true, expenses: true, ..Default::default() };
    session.paste_activities(&clip, &wbs, &rows, &opts).unwrap();
    let working = session.document().source_xer.as_ref().unwrap();
    let copied = XerDocument::parse(working.bytes.clone(), TextEncoding::Windows1252).unwrap();
    let task = copied.table("TASK").unwrap();
    let id_col = task.field("task_id").unwrap();
    let code_col = task.field("task_code").unwrap();
    let new_id = &task.rows.iter().find(|r| r[code_col] == "NEW100").unwrap()[id_col];
    assert_ne!(new_id, &task_id);
    for table in ["TASKRSRC", "TASKACTV", "TASKMEMO", "TASKPROC", "PROJCOST"] {
        let t = copied.table(table).unwrap();
        let owner = t.field("task_id").unwrap();
        assert_eq!(t.rows.iter().filter(|r| &r[owner] == new_id).count(), 1, "{table}");
        assert_eq!(t.rows.iter().filter(|r| r[owner] == task_id).count(), 1, "{table}");
    }
    for (table, id_field) in [("TASKRSRC", "taskrsrc_id"), ("TASKPROC", "proc_id"), ("PROJCOST", "cost_item_id")] {
        let t = copied.table(table).unwrap();
        let id = t.field(id_field).unwrap();
        assert_ne!(t.rows[0][id], t.rows[1][id], "{table}");
    }
    let edited = path("xer");
    session.export_xer_source_edits(&edited).unwrap();
    let reopened = project_import::preview(std::fs::read(&edited).unwrap(), TextEncoding::Windows1252, context()).unwrap();
    assert!(reopened.document.input.activities.iter().any(|a| a.id == "NEW100"));
    assert_eq!(session.document().original_source_xer.as_ref().unwrap().bytes, bytes);
    let mut store = sam_storage::Workspace::create(&path("db")).unwrap();
    let mut saved = Session::new(session.document().clone()).unwrap();
    saved.save(&mut store).unwrap();
    let reopened = Session::open(&store, &session.document().input.project.id).unwrap();
    assert_eq!(reopened.document().original_source_xer.as_ref().unwrap().bytes, bytes);
    let persisted = path("xer"); reopened.export_xer_source_edits(&persisted).unwrap();
    assert!(project_import::preview(std::fs::read(&persisted).unwrap(), TextEncoding::Windows1252, context()).unwrap().document.input.activities.iter().any(|a| a.id == "NEW100"));
    assert!(session.undo());
    assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
}

#[test]
fn numbering_defaults_recover_from_legacy_saved_source() {
    let mut document = project_import::preview(source(),TextEncoding::Windows1252,context()).unwrap().document;
    let expected = document.activity_numbering.clone().unwrap();
    document.activity_numbering = None;
    assert_eq!(sam_commands::activity_numbering_defaults(&document).unwrap(),expected);
}

#[test]
fn simultaneous_renumber_keeps_imported_source_identities_and_undo() {
    let document=project_import::preview(source(),TextEncoding::Windows1252,context()).unwrap().document;
    let mut session=Session::new(document).unwrap();
    let before=serde_json::to_value(session.state()).unwrap();
    let old=session.document().input.activities[0].id.clone();
    let rows=[sam_commands::RenumberRow {original:old.clone(),proposed:"REN100".into()}];
    session.renumber_activities(&rows).unwrap();
    assert_eq!(session.document().activity_source_codes["REN100"],old);
    let exported=sam_exchange::source_codes::export(session.document()).unwrap();
    let reread=project_import::preview(exported.bytes,TextEncoding::Windows1252,context()).unwrap();
    assert!(reread.document.input.activities.iter().any(|a|a.id=="REN100"));
    assert!(session.undo());assert_eq!(serde_json::to_value(session.state()).unwrap(),before);
}

#[test]
fn import_maps_each_calendar_and_reports_an_unused_unsupported_calendar() {
    let mut xer = XerDocument::parse(source(), TextEncoding::Windows1252).unwrap();
    let calendar = xer.tables.iter_mut().find(|t| t.name == "CALENDAR").unwrap();
    let id = calendar.field("clndr_id").unwrap();
    let name = calendar.field("clndr_name").unwrap();
    let data = calendar.field("clndr_data").unwrap();
    let mut second = calendar.rows[0].clone();
    second[id] = "99".into();
    second[name] = "Second".into();
    let mut unused = second.clone();
    unused[id] = "100".into();
    unused[name] = "Unused".into();
    // Empty CalendarData is the standard default week now; unreadable data stays unsupported.
    unused[data] = "(0||CalendarData()(".into();
    calendar.rows.extend([second, unused]);
    let tasks = xer.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
    let task_calendar = tasks.field("clndr_id").unwrap();
    tasks.rows[1][task_calendar] = "99".into();
    let mut text = format!("{}\r\n", xer.header.join("\t"));
    for table in xer.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", table.name, table.fields.join("\t"));
        for row in table.rows { text += &format!("%R\t{}\r\n", row.join("\t")); }
    }
    text += "%E\r\n";
    let preview = project_import::preview(text.into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    let input = &preview.document.input;
    assert_eq!(input.additional_calendars.len(), 1);
    assert_eq!(input.activities[0].calendar, input.calendar.id);
    assert_eq!(input.activities[1].calendar, input.additional_calendars[0].id);
    assert!(preview.report.notes.iter().any(|n| n.contains("Unused") && n.contains("100")));
    assert!(sam_engine::calculate(input, &preview.document.settings).is_ok());
}

fn rename(s: &mut Session, old: &str, new: &str) {
    let a = s
.document()
.input
.activities
.iter()
.find(|a| a.id == old)
.unwrap();
    s.execute(Command::UpsertActivity {
        previous_id: Some(old.into()),
        id: new.into(),
        name: s.document().activity_names[old].clone(),
        wbs: a.wbs.clone(),
        duration_hours: a.duration_hours.whole().unwrap(),
    })
.unwrap();
}

#[test]
fn unchanged_id_preserves_explicit_source_identity_mapping() {
    let mut doc = project_import::preview(source(), TextEncoding::Windows1252, context()).unwrap().document;
    doc.activity_source_codes.insert("A1000".into(), "A1000".into());
    let mut s = Session::new(doc).unwrap();
    let before = serde_json::to_value(s.state()).unwrap();
    let dirty = s.dirty();
    rename(&mut s, "A1000", "A1000");
    assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
    assert_eq!(s.dirty(), dirty);
    let a = &s.document().input.activities[0];
    let cmd = Command::UpsertActivity { previous_id: Some("A1000".into()), id: "A1000".into(), name: "Changed name".into(), wbs: a.wbs.clone(), duration_hours: a.duration_hours.whole().unwrap() };
    s.execute(cmd).unwrap();
    assert_eq!(s.document().activity_source_codes["A1000"], "A1000");
    assert!(s.undo());
    assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
}

#[test]
fn code_export_preserves_keys_dates_links_and_provenance_through_reopen_and_undo() {
    let bytes = alter(source(), "TASK", "early_end_date", "2099-01-01 17:00");
    let doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    let mut s = Session::new(doc).unwrap();
    rename(&mut s, "A1000", "TEMP");
    rename(&mut s, "TEMP", "SITE-010");
    assert_eq!(s.document().activity_source_codes["SITE-010"], "A1000");
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    let expected = String::from_utf8(bytes.clone())
.unwrap()
.replace("\tA1000\t", "\tSITE-010\t")
.into_bytes();
    let out = sam_exchange::source_codes::export(s.document()).unwrap();
    assert_eq!(out.bytes, expected);
    assert_eq!(out.report.edits.len(), 1);
    assert!(s.undo());
    assert!(s.document().activity_source_codes.contains_key("TEMP"));
    assert!(s.redo());
    let mut db = sam_storage::Workspace::create(&path("db")).unwrap();
    s.save(&mut db).unwrap();
    let s = Session::open(&db, "IMPORT-1").unwrap();
    let file = path("xer");
    s.export_xer_source_edits(&file).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), expected);
    assert!(s.export_xer_source_edits(&file).is_err());
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, bytes);
    assert!(s.state().calculation.is_none());
    let fresh = project_import::preview(expected, TextEncoding::Windows1252, context())
.unwrap()
.document;
    assert_eq!(fresh.input.relationships[0].predecessor, "SITE-010");
}

#[test]
fn code_export_fails_closed_for_unknown_schema_provenance_and_other_edits() {
    let mut unknown = source();
    unknown.truncate(unknown.len() - b"%E\r\n".len());
    unknown.extend_from_slice(b"%T\tFUTURE\r\n%F\tref_code\r\n%R\tA1000\r\n%E\r\n");
    let mut extra_column = String::from_utf8(source()).unwrap();
    // Add an empty unknown column to TASK only; emptiness is not proof of safety.
    let start = extra_column.find("%T\tTASK\r\n").unwrap();
    let end = extra_column[start..].find("%T\tTASKPRED").unwrap() + start;
    let changed = extra_column[start..end]
.lines()
.map(|line| {
            if line.starts_with("%F") {
                format!("{line}\tunknown_ref\r\n")
            } else if line.starts_with("%R") {
                format!("{line}\t\r\n")
            } else {
                format!("{line}\r\n")
            }
        })
.collect::<String>();
    extra_column.replace_range(start..end, &changed);
    for bytes in [unknown, extra_column.into_bytes()] {
        let d = project_import::preview(bytes, TextEncoding::Windows1252, context())
.unwrap()
.document;
        let mut s = Session::new(d).unwrap();
        rename(&mut s, "A1000", "SITE-010");
        assert!(
            matches!(sam_exchange::source_codes::export(s.document()), Err(e) if e.contains("unproved references"))
);
    }
    let d = project_import::preview(source(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    let mut s = Session::new(d).unwrap();
    rename(&mut s, "A1000", "SITE-010");
    let good = s.document().clone();
    let mut bad = good.clone();
    bad.activity_source_codes.clear();
    assert!(sam_exchange::source_codes::export(&bad).is_err());
    let mut bad = good.clone();
    bad.activity_source_codes
.insert("A1010".into(), "A1000".into());
    assert!(sam_exchange::source_codes::export(&bad).is_err());
    let mut bad = good.clone();
    bad.activity_source_codes
.insert("ABSENT".into(), "GONE".into());
    assert!(sam_exchange::source_codes::export(&bad).is_err());
    let mut bad = good.clone();
    bad.input.activities[0].duration_hours = sam_domain::schedule::Hours::from_minutes(bad.input.activities[0].duration_hours.minutes() + 60);
    assert!(
        matches!(sam_exchange::source_codes::export(&bad), Err(e) if e.contains("Changed input sections: activities") && !e.contains("SITE-010") && !e.contains("16h") && !e.contains("17h"))
);
    let mut bad = good.clone();
    bad.input.relationships.clear();
    assert!(sam_exchange::source_codes::export(&bad).is_err());
    let mut bad = good;
    bad.settings.make_open_ended_critical = true;
    let error = match sam_exchange::source_codes::export(&bad) {
        Err(error) => error,
        Ok(_) => panic!("changed scheduling options must be refused"),
    };
    assert_eq!(error, "This export allows only names and Activity IDs. Scheduling options changed. Export SAM project (.sam.json) to keep all edits.");
}

#[test]
fn code_export_swaps_visible_codes_but_keeps_numeric_keys_and_rejects_case_collisions() {
    let bytes = source();
    let d = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    let mut s = Session::new(d).unwrap();
    assert!(
        s.execute(Command::UpsertActivity {
            previous_id: Some("A1000".into()),
            id: "a1010".into(),
            name: "Task A1000".into(),
            wbs: "IMPORT-1".into(),
            duration_hours: 16
        })
.is_err()
);
    rename(&mut s, "A1000", "TEMP");
    rename(&mut s, "A1010", "A1000");
    rename(&mut s, "TEMP", "A1010");
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    let out = sam_exchange::source_codes::export(s.document()).unwrap();
    let expected = String::from_utf8(bytes)
.unwrap()
.replace("\tA1000\t", "\tTEMP\t")
.replace("\tA1010\t", "\tA1000\t")
.replace("\tTEMP\t", "\tA1010\t");
    assert_eq!(out.bytes, expected.as_bytes());
    assert_eq!(out.report.edits.len(), 2);
}

#[test]
fn code_export_forecast_exception_is_empty_only_and_id_limits_apply_before_save() {
    for value in ["", "2026-11-10 08:00"] {
        let mut in_project = false;
        let text = String::from_utf8(source())
.unwrap()
.lines()
.map(|line| {
                if line.starts_with("%T\t") {
                    in_project = line == "%T\tPROJECT";
                }
                if in_project && line.starts_with("%F\t") {
                    format!("{line}\tfcst_start_date\r\n")
                } else if in_project && line.starts_with("%R\t") {
                    format!("{line}\t{value}\r\n")
                } else {
                    format!("{line}\r\n")
                }
            })
.collect::<String>();
        let d = project_import::preview(text.into_bytes(), TextEncoding::Windows1252, context())
.unwrap()
.document;
        let mut s = Session::new(d).unwrap();
        rename(&mut s, "A1000", &"X".repeat(40));
        // A Forecast Start is read since B01 SCHED-DATADATE-2, so the export carries it either way.
        assert!(sam_exchange::source_codes::export(s.document()).is_ok(), "{value}");
        let before = serde_json::to_value(s.document()).unwrap();
        assert!(
            s.execute(Command::UpsertActivity {
                previous_id: Some("X".repeat(40)),
                id: "X".repeat(41),
                name: "Task A1000".into(),
                wbs: "IMPORT-1".into(),
                duration_hours: 16
            })
.is_err()
);
        assert_eq!(serde_json::to_value(s.document()).unwrap(), before);
    }
}

#[test]
fn code_export_provenance_does_not_claim_added_activities_came_from_source() {
    let d = project_import::preview(source(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    let mut s = Session::new(d).unwrap();
    rename(&mut s, "A1000", "A1000");
    assert!(s.document().activity_source_codes.is_empty());
    s.execute(Command::UpsertActivity {
        previous_id: None,
        id: "NEW".into(),
        name: "New activity".into(),
        wbs: "IMPORT-1".into(),
        duration_hours: 8,
    })
.unwrap();
    rename(&mut s, "NEW", "NEW-2");
    assert!(s.document().activity_source_codes.is_empty());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
    // Reusing a source code now owned by a renamed activity must not give a
    // newly added row a second claim to that same numeric source task.
    rename(&mut s, "A1000", "TEMP");
    s.execute(Command::UpsertActivity {
        previous_id: None,
        id: "A1000".into(),
        name: "Added replacement label".into(),
        wbs: "IMPORT-1".into(),
        duration_hours: 8,
    })
.unwrap();
    rename(&mut s, "A1000", "Y");
    assert_eq!(s.document().activity_source_codes["TEMP"], "A1000");
    assert!(!s.document().activity_source_codes.contains_key("Y"));
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
}

#[test]
fn name_export_preserves_every_other_byte_and_survives_reopen() {
    let mut bytes = alter(source(), "TASK", "early_end_date", "2099-01-01 17:00");
    let tail = b"%T\tFUTURE\r\n%F\topaque\r\n%R\tTask A1000\r\n%E";
    bytes.truncate(bytes.len() - b"%E\r\n".len());
    bytes.extend_from_slice(tail);
    let original = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    let unchanged = sam_exchange::source_names::export(&original).unwrap();
    assert_eq!(unchanged.bytes, bytes);
    assert!(unchanged.report.edits.is_empty());
    let mut s = Session::new(original).unwrap();
    s.execute(Command::ProjectDetails {
        name: "Renamed project".into(),
        planned_start: "2026-11-09 08:00".into(),
        data_date: "2026-11-09 08:00".into(),
    })
.unwrap();
    s.execute(Command::UpsertActivity {
        previous_id: Some("A1000".into()),
        id: "A1000".into(),
        name: "Caf\u{e9} \u{2013} foundations".into(),
        wbs: "IMPORT-1".into(),
        duration_hours: 16,
    })
.unwrap();
    let mut db = sam_storage::Workspace::create(&path("db")).unwrap();
    s.save(&mut db).unwrap();
    let s = Session::open(&db, "IMPORT-1").unwrap();
    assert!(s.state().calculation.is_none());
    let output = path("xer");
    let report = s.export_xer_names(&output).unwrap();
    let mut expected = String::from_utf8(bytes.clone())
.unwrap()
.replacen("Original import case", "Renamed project", 1)
.into_bytes();
    let start = expected
.windows(b"Task A1000".len())
.position(|s| s == b"Task A1000")
.unwrap();
    expected.splice(
        start..start + b"Task A1000".len(),
        b"Caf\xe9 \x96 foundations".iter().copied(),
);
    assert_eq!(std::fs::read(&output).unwrap(), expected);
    assert_eq!(report.edits.len(), 2);
    assert_eq!(report.source_sha256, sam_domain::sha256(&bytes));
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, bytes);
    assert!(s.export_xer_names(&output).is_err());
    // The archived table contains the old name verbatim, and original output
    // dates remain reference data even though they deliberately disagree.
    assert!(std::fs::read(&output).unwrap().ends_with(tail));
}

#[test]
fn source_wbs_reparent_roundtrips_in_all_three_xer_exports() {
    let mut seed = Session::new(sam_commands::new_document("TREE", "Tree", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, parent) in [("LEFT", "ROOT"), ("RIGHT", "ROOT"), ("CHILD", "LEFT")] {
        seed.execute(Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
    }
    seed.execute(Command::UpsertActivity { previous_id: None, id: "A1".into(), name: "Activity".into(), wbs: "CHILD".into(), duration_hours: 8 }).unwrap();
    seed.execute(Command::UpsertActivity { previous_id: None, id: "B1".into(), name: "Second activity".into(), wbs: "RIGHT".into(), duration_hours: 8 }).unwrap();
    let mut bytes = sam_exchange::project_export::export(seed.document(), "2026-11-07", "CAD").unwrap().bytes;
    for field in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
        bytes = alter(bytes, "TASK", field, "");
    }
    let original = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(sam_exchange::source_names::export(&original).unwrap().bytes, bytes);
    let mut session = Session::new(original).unwrap();
    session.execute(Command::EditWbs { id: "CHILD".into(), name: "Name CHILD".into(), parent: Some("RIGHT".into()) }).unwrap();
    let output = sam_exchange::source_names::export(session.document()).unwrap();
    assert_eq!(output.report.edits.len(), 1);
    assert_eq!(output.report.edits[0].field, "parent_wbs_id");
    let before = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
    let after = XerDocument::parse(output.bytes.clone(), TextEncoding::Windows1252).unwrap();
    for (a, b) in before.tables.iter().zip(&after.tables) {
        assert_eq!(a.fields, b.fields);
        if a.name != "PROJWBS" { assert_eq!(a.rows, b.rows); }
        else {
            let col = a.field("parent_wbs_id").unwrap();
            let diffs: Vec<_> = a.rows.iter().zip(&b.rows).flat_map(|(a,b)| a.iter().zip(b).enumerate().filter(|(_, (x,y))| x != y).map(|(i,_)| i)).collect();
            assert_eq!(diffs, [col]);
        }
    }
    let reopened = project_import::preview(output.bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(reopened.input.wbs.iter().find(|w| w.id == "CHILD").unwrap().parent.as_deref(), Some("RIGHT"));
    assert_eq!(reopened.input.activities[0].wbs, "CHILD");
    let ids_output = sam_exchange::source_codes::export(session.document()).unwrap();
    assert_eq!(ids_output.bytes, output.bytes);
    let schedule_output = sam_exchange::source_schedule::export(session.document(), None).unwrap();
    // The two exports agree but for the export date and the sequence number the Schedule export gives a moved WBS element (it
    // numbers the element among its new siblings; the names export keeps the file's number).
    let (left, right) = (String::from_utf8_lossy(&schedule_output.bytes).into_owned(), String::from_utf8_lossy(&output.bytes).into_owned());
    assert_eq!(left.lines().count(), right.lines().count());
    for (a, b) in left.lines().zip(right.lines()).filter(|(a, b)| a != b && !a.starts_with("ERMHDR")) {
        let without_seq = |line: &str| line.split('\t').enumerate().filter(|(i, _)| *i != 4).map(|(_, f)| f.to_owned()).collect::<Vec<_>>();
        assert!(a.contains("Name CHILD") && without_seq(a) == without_seq(b), "{a:?} vs {b:?}");
    }
    let mut scheduled_edits = Session::new(session.document().clone()).unwrap();
    scheduled_edits.execute(Command::UpsertActivity { previous_id: Some("A1".into()), id: "A1".into(), name: "Activity".into(), wbs: "CHILD".into(), duration_hours: 16 }).unwrap();
    let schedule_output = sam_exchange::source_schedule::export(scheduled_edits.document(), None).unwrap();
    let scheduled_reimport = project_import::preview(schedule_output.bytes, TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(scheduled_reimport.input.wbs.iter().find(|w| w.id == "CHILD").unwrap().parent.as_deref(), Some("RIGHT"));
    assert_eq!(scheduled_reimport.input.activities[0].duration_hours, sam_domain::schedule::Hours::from_whole(16));
    scheduled_edits.schedule().unwrap();
    let calculated = sam_exchange::source_schedule::export(scheduled_edits.document(), scheduled_edits.state().calculation.as_ref()).unwrap();
    let calculated_reimport = project_import::preview(calculated.bytes, TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(calculated_reimport.input.wbs.iter().find(|w| w.id == "CHILD").unwrap().parent.as_deref(), Some("RIGHT"));
    assert_eq!(calculated_reimport.input.activities.len(), 2);
    let mut combined = Session::new(session.document().clone()).unwrap();
    combined.execute(Command::UpsertActivity { previous_id: Some("A1".into()), id: "A2".into(), name: "New activity name".into(), wbs: "CHILD".into(), duration_hours: 8 }).unwrap();
    combined.execute(Command::ProjectDetails { name: "New project name".into(), planned_start: "2026-11-10 08:00".into(), data_date: "2026-11-10 08:00".into() }).unwrap();
    let edited = sam_exchange::source_codes::export(combined.document()).unwrap();
    let reimported = project_import::preview(edited.bytes, TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(reimported.input.wbs.iter().find(|w| w.id == "CHILD").unwrap().parent.as_deref(), Some("RIGHT"));
    assert_eq!(reimported.input.activities[0].id, "A2");
    assert_eq!(reimported.activity_names["A2"], "New activity name");
    assert_eq!(reimported.input.project.planned_start, "2026-11-10 08:00");
    for terminal in ["ERMTAIL\r\n", ""] {
        let mut text = String::from_utf8(bytes.clone()).unwrap().replace("%E\r\n", terminal);
        if terminal.is_empty() { text = text.trim_end_matches(['\r', '\n']).to_owned(); }
        let mut moved = project_import::preview(text.into_bytes(), TextEncoding::Windows1252, context()).unwrap().document;
        moved.input.wbs.iter_mut().find(|w| w.id == "CHILD").unwrap().parent = Some("RIGHT".into());
        moved.input.relationships.push(sam_domain::schedule::Relationship { predecessor: "A1".into(), successor: "B1".into(), relationship_type: "FS".into(), lag_hours: sam_domain::schedule::SignedHours::ZERO });
        let output = sam_exchange::source_schedule::export(&moved, None).unwrap();
        let reimport = project_import::preview(output.bytes, TextEncoding::Windows1252, context()).unwrap().document;
        assert_eq!(reimport.input.wbs.iter().find(|w| w.id == "CHILD").unwrap().parent.as_deref(), Some("RIGHT"));
        assert!(reimport.input.relationships.iter().any(|r| r.predecessor == "A1" && r.successor == "B1"));
    }
    assert!(session.undo());
    assert_eq!(sam_exchange::source_names::export(session.document()).unwrap().bytes, bytes);
}

#[test]
fn source_wbs_reparent_rejects_duplicate_siblings_and_cycles() {
    let mut seed = Session::new(sam_commands::new_document("TREE", "Tree", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, parent) in [("LEFT", "ROOT"), ("RIGHT", "ROOT"), ("OTHER", "ROOT"), ("ALEFT", "LEFT"), ("ARIGHT", "RIGHT")] {
        seed.execute(Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
    }
    seed.execute(Command::UpsertActivity { previous_id: None, id: "A1".into(), name: "Activity".into(), wbs: "ALEFT".into(), duration_hours: 8 }).unwrap();
    let bytes = sam_exchange::project_export::export(seed.document(), "2026-11-07", "CAD").unwrap().bytes;
    let text = String::from_utf8(bytes).unwrap().replace("\tALEFT\t", "\tA\t").replace("\tARIGHT\t", "\tA\t");
    let bytes = text.into_bytes();
    let original = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(sam_exchange::source_names::export(&original).unwrap().bytes, bytes);
    let mut valid = original.clone();
    valid.input.wbs.iter_mut().find(|w| w.id == "LEFT.A").unwrap().parent = Some("OTHER".into());
    let moved = sam_exchange::source_names::export(&valid).unwrap();
    let reimported = project_import::preview(moved.bytes, TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(reimported.input.wbs.iter().find(|w| w.id == "OTHER.A").unwrap().parent.as_deref(), Some("OTHER"));
    assert_eq!(reimported.input.activities[0].wbs, "OTHER.A");
    let mut collision = original.clone();
    collision.input.wbs.iter_mut().find(|w| w.id == "LEFT.A").unwrap().parent = Some("RIGHT".into());
    let error = sam_exchange::source_names::export(&collision).err().unwrap();
    assert!(error.contains("sibling WBS codes"), "{error}");
    let mut cycle = original;
    cycle.input.wbs.iter_mut().find(|w| w.id == "LEFT").unwrap().parent = Some("LEFT.A".into());
    let error = sam_exchange::source_names::export(&cycle).err().unwrap();
    assert!(error.contains("cycle"), "{error}");
    // A valid generated path can equal a different, literal WBS code.
    // Keep the numeric identity distinct instead of refusing that move.
    seed.execute(Command::AddWbs { id: "OTHER.A".into(), name: "Literal code".into(), parent: "ROOT".into() }).unwrap();
    let bytes = sam_exchange::project_export::export(seed.document(), "2026-11-07", "CAD").unwrap().bytes;
    let text = String::from_utf8(bytes).unwrap().replace("\tALEFT\t", "\tA\t").replace("\tARIGHT\t", "\tA\t");
    let preview = project_import::preview(text.into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    let source_id = preview.report.identity_maps["PROJWBS"].iter().find(|(_, sam)| sam.as_str() == "LEFT.A").unwrap().0.clone();
    let mut moved = preview.document;
    moved.input.wbs.iter_mut().find(|w| w.id == "LEFT.A").unwrap().parent = Some("OTHER".into());
    let output = sam_exchange::source_names::export(&moved).unwrap();
    let imported = project_import::preview(output.bytes, TextEncoding::Windows1252, context()).unwrap();
    let alias = &imported.report.identity_maps["PROJWBS"][&source_id];
    assert!(alias.starts_with("WBS-"));
    assert_eq!(&imported.document.input.activities[0].wbs, alias);
    assert_eq!(imported.document.input.wbs.iter().find(|w| &w.id == alias).unwrap().parent.as_deref(), Some("OTHER"));
    assert!(imported.document.input.wbs.iter().any(|w| w.id == "OTHER.A"));
}

#[test]
fn source_name_refusal_identifies_changed_sections_and_keeps_source() {
    let mut doc = project_import::preview(source(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    let original = doc.source_xer.as_ref().unwrap().bytes.clone();
    doc.input.activities[0].duration_hours = sam_domain::schedule::Hours::from_minutes(doc.input.activities[0].duration_hours.minutes() + 60);
    doc.input.project.data_date = "2027-02-03 08:00".into();
    let err = match sam_exchange::source_names::export(&doc) {
        Ok(_) => panic!("changed scheduling inputs must be refused"),
        Err(err) => err,
    };
    assert!(err.contains("Changed unsupported input sections: activities."), "{err}");
    assert!(!err.contains("2027-02-03"));
    assert_eq!(doc.source_xer.as_ref().unwrap().bytes, original);
}

#[test]
fn name_export_rejects_non_name_changes_and_unencodable_names_before_writing() {
    let doc = project_import::preview(source(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    let mut cases = vec![];
    let mut d = doc.clone();
    d.input.activities[0].duration_hours = sam_domain::schedule::Hours::from_minutes(d.input.activities[0].duration_hours.minutes() + 60);
    cases.push(d);
    let mut d = doc.clone();
    d.input.activities[0].id = "NEW-ID".into();
    cases.push(d);
    let mut d = doc.clone();
    d.input.relationships.clear();
    cases.push(d);
    let mut d = doc.clone();
    d.input.calendar.hours_per_day = sam_domain::schedule::Hours::from_whole(7);
    cases.push(d);
    let mut d = doc.clone();
    d.settings.make_open_ended_critical = true;
    cases.push(d);
    let mut d = doc.clone();
    d.wbs_names.insert("EXTRA".into(), "Unexpected".into());
    cases.push(d);
    let mut d = doc.clone();
    d.name = "Mismatched root".into();
    cases.push(d);
    // A name Windows-1252 lacks is no longer refused: The 25.12 release writes "?" for what the code page lacks (xerformat3 30ed18b1, row 23,
    // fixture compat-export-unicode.xer), so the export is written with that name encoded as expected.
    let mut lacking = doc.clone();
    lacking.activity_names.insert("A1000".into(), "\u{1f3d7}".into());
    let written = sam_exchange::source_names::export(&lacking).unwrap_or_else(|e| panic!("a name the code page lacks: {e}"));
    assert_ne!(written.bytes, source(), "the new name is written");
    let mut d = doc.clone();
    d.activity_names.insert("A1000".into(), "bad\tname".into());
    cases.push(d);
    let mut d = doc.clone();
    d.source_xer.as_mut().unwrap().sha256 = "0".repeat(64);
    cases.push(d);
    for d in cases {
        assert!(sam_exchange::source_names::export(&d).is_err());
    }
    let mut s = Session::new(doc).unwrap();
    s.execute(Command::UpsertActivity {
        previous_id: Some("A1000".into()),
        id: "A1000".into(),
        name: "Changed with duration".into(),
        wbs: "IMPORT-1".into(),
        duration_hours: 24,
    })
.unwrap();
    let out = path("xer");
    assert!(
        s.export_xer_names(&out)
.unwrap_err()
.contains("Changed unsupported input sections")
);
    assert!(!out.exists());
}

#[test]
fn name_export_keeps_utf8_bom_and_mixed_line_endings() {
    let text = String::from_utf8(source())
.unwrap()
.replacen("\r\n", "\n", 1);
    let mut bytes = vec![0xef, 0xbb, 0xbf];
    bytes.extend_from_slice(text.as_bytes());
    let mut doc = project_import::preview(bytes, TextEncoding::Utf8, context())
.unwrap()
.document;
    doc.activity_names
.insert("A1010".into(), "\u{65bd}\u{5de5}".into());
    let output = sam_exchange::source_names::export(&doc).unwrap().bytes;
    let expected = format!(
        "\u{feff}{}",
        text.replacen("Task A1010", "\u{65bd}\u{5de5}", 1)
);
    assert_eq!(output, expected.as_bytes());
}

#[test]
fn name_exports_share_the_installed_schema_name_limits() {
    let original = project_import::preview(source(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    for (length, allowed) in [(100, true), (101, false)] {
        let mut doc = original.clone();
        doc.name = "W".repeat(length);
        doc.wbs_names.insert("IMPORT-1".into(), doc.name.clone());
        assert_eq!(sam_exchange::source_names::export(&doc).is_ok(), allowed);
        doc.source_xer = None;
        assert_eq!(
            sam_exchange::project_export::export(&doc, "2026-11-07", "CAD").is_ok(),
            allowed
);
    }
    for (length, allowed) in [(120, true), (121, false)] {
        let mut doc = original.clone();
        doc.activity_names
.insert("A1000".into(), "A".repeat(length));
        assert_eq!(sam_exchange::source_names::export(&doc).is_ok(), allowed);
        doc.source_xer = None;
        assert_eq!(
            sam_exchange::project_export::export(&doc, "2026-11-07", "CAD").is_ok(),
            allowed
);
    }
}
fn source() -> Vec<u8> {
    let d =
        sam_commands::new_document("IMPORT-1", "Original import case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: format!("Task {id}"),
            wbs: "ROOT".into(),
            duration_hours: hours,
        })
.unwrap();
    }
    s.execute(Command::Link {
        predecessor: "A1000".into(),
        successor: "A1010".into(),
    })
.unwrap();
    sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD")
.unwrap()
.bytes
}
fn alter(bytes: Vec<u8>, table: &str, field: &str, value: &str) -> Vec<u8> {
    alter_row(bytes, table, 0, field, value)
}

fn alter_row(bytes: Vec<u8>, table: &str, row: usize, field: &str, value: &str) -> Vec<u8> {
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter_mut().find(|t| t.name == table).unwrap();
    let col = match t.field(field) {
        Ok(i) => i,
        Err(_) => {
            t.fields.push(field.into());
            for row in &mut t.rows {
                row.push(String::new());
            }
            t.fields.len() - 1
        }
    };
    t.rows[row][col] = value.into();
    xer_bytes(x)
}

fn xer_bytes(x: XerDocument) -> Vec<u8> {
    let mut text = x.header.join("\t");
    text.push_str("\r\n");
    for t in x.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows {
            text += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    text.push_str("%E\r\n");
    text.into_bytes() // this original fixture is ASCII
}

#[test]
fn retained_xer_parallel_links_schedule_as_separate_constraints() {
    let encoding = TextEncoding::Windows1252;
    let fs_bytes = source();
    let mut x = XerDocument::parse(fs_bytes.clone(), encoding).unwrap();
    let table = x.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    let id = table.field("task_pred_id").unwrap();
    let mut ff = table.rows[0].clone();
    ff[id] = "991".into();
    ff[table.field("pred_type").unwrap()] = "PR_FF".into();
    ff[table.field("lag_hr_cnt").unwrap()] = "32".into();
    table.rows.push(ff.clone());
    ff[id] = "992".into();
    table.rows.push(ff);
    let both_bytes = xer_bytes(x);

    let import = |bytes| project_import::preview(bytes, encoding, context()).unwrap().document;
    let fs = import(fs_bytes);
    let both = import(both_bytes.clone());
    let calculate_finish = |doc: &sam_domain::workspace::ProjectDocument| {
        sam_engine::compat::calculate(&doc.input, &doc.settings).unwrap().into_iter()
.find(|row| row.key.activity == "A1010").unwrap().values["early_end_date"].clone()
    };
    let links = &both.input.relationships;
    assert_eq!(links.iter().map(|r| (r.relationship_type.as_str(), r.lag_hours.minutes())).collect::<Vec<_>>(),
        [("FS", 0), ("FF", 1920), ("FF", 1920)]);
    assert!(calculate_finish(&both) > calculate_finish(&fs));
    let mut reversed = both.clone();
    reversed.input.relationships.reverse();
    assert_eq!(calculate_finish(&both), calculate_finish(&reversed));

    let session = Session::new(both).unwrap();
    let input = session.document();
    let before = serde_json::to_value(session.state()).unwrap();
    for command in [
        Command::SetRelationshipLag { predecessor: "A1000".into(), successor: "A1010".into(), lag_hours: 4 },
        Command::Unlink { predecessor: "A1000".into(), successor: "A1010".into() },
    ] {
        let error = session.route_for_review(command).err().unwrap();
        assert!(error.contains("Multiple relationships join these activities"), "{error}");
        assert_eq!(serde_json::to_value(session.state()).unwrap(), before);
    }
    // Since X3 the retained writer keeps repeated source relationship rows; the unchanged
    // project writes the original packet exactly, both FF rows included.
    let written = sam_exchange::source_schedule::export(input, None).unwrap().bytes;
    assert!(header_date::same_but_date(&written, &both_bytes));
    assert_eq!(input.source_xer.as_ref().unwrap().bytes, both_bytes);
}

#[test]
fn scheduled_source_export_preserves_layout_and_writes_supported_edits() {
    let mut bytes = source();
    for f in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
        bytes = alter(bytes, "TASK", f, "");
    }
    let doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut s = Session::new(doc).unwrap();
    let unchanged = path("xer");
    s.export_xer(&unchanged, "2026-11-07", "CAD").unwrap();
    assert!(header_date::same_but_date(&std::fs::read(&unchanged).unwrap(), &bytes));
    s.execute(Command::UpsertActivity {
        previous_id: Some("A1000".into()), id: "A1000".into(), name: "Task A1000".into(),
        wbs: "IMPORT-1".into(), duration_hours: 24,
    }).unwrap();
    s.execute(Command::SetRelationshipLag { predecessor: "A1000".into(), successor: "A1010".into(), lag_hours: 8 }).unwrap();
    s.schedule().unwrap();
    let output = path("xer");
    s.export_xer(&output, "2026-11-07", "CAD").unwrap();
    let written = std::fs::read(&output).unwrap();
    let before = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
    let after = XerDocument::parse(written.clone(), TextEncoding::Windows1252).unwrap();
    // the project documentation): each table the standard behaviour has a layout for carries the standard columns in the standard order (the 22.12 release export
    // RLF1.xer), then any other source column; every source value is kept by column name, outside the cells the
    // calculation writes (PROJECT scheduled finish, TASK and TASKPRED) and the standard number text.
    let compat = XerDocument::parse(include_bytes!("fixtures/check-schedule/RLF1.xer").to_vec(), TextEncoding::Windows1252).unwrap();
    // A scheduled export also writes the standard default financial template table (FINTMPL, xerformat3), first, when the file had none.
    let written_tables: Vec<_> = after.tables.iter().filter(|t| t.name != "FINTMPL" || before.table("FINTMPL").is_ok()).collect();
    assert!(before.table("FINTMPL").is_ok() || after.table("FINTMPL").is_ok(), "the scheduled export writes the standard FINTMPL table");
    assert_eq!(before.tables.iter().map(|t| &t.name).collect::<Vec<_>>(), written_tables.iter().map(|t| &t.name).collect::<Vec<_>>());
    for (a, b) in before.tables.iter().zip(written_tables.iter().copied()) {
        if let Ok(layout) = compat.table(&a.name) {
            assert_eq!(&b.fields[..layout.fields.len()], &layout.fields[..], "{}", a.name);
        }
        assert!(a.fields.iter().all(|f| b.fields.contains(f)), "{}: a source column was dropped", a.name);
        assert_eq!(a.rows.len(), b.rows.len(), "{}", a.name);
        if a.name == "TASK" || a.name == "TASKPRED" {
            continue;
        }
        for (x, y) in a.rows.iter().zip(&b.rows) {
            for (column, field) in a.fields.iter().enumerate() {
                let written = &y[b.field(field).unwrap()];
                if (a.name.as_str(), field.as_str()) == ("PROJECT", "scd_end_date") || written == &x[column] {
                    continue;
                }
                // The standard number text: the same number written as the standard behaviour writes it (8 and 8.0000 are one cost).
                let same = x[column].parse::<f64>().ok().zip(written.parse::<f64>().ok()).is_some_and(|(p, q)| p == q);
                assert!(same, "{}.{field}: {:?} became {written:?}", a.name, x[column]);
            }
        }
    }
    let task = after.table("TASK").unwrap();
    assert_eq!(task.rows[0][task.field("target_drtn_hr_cnt").unwrap()], "24");
    assert_eq!(task.rows[0][task.field("remain_drtn_hr_cnt").unwrap()], "24");
    assert_eq!(task.rows[0][task.field("early_start_date").unwrap()], s.state().calculation.as_ref().unwrap().activities[0].values["early_start_date"]);
    let links = after.table("TASKPRED").unwrap();
    assert_eq!(links.rows[0][links.field("lag_hr_cnt").unwrap()], "8");
    let mut reopened = Session::new(project_import::preview(written, TextEncoding::Windows1252, context()).unwrap().document).unwrap();
    reopened.schedule().unwrap();
    assert_eq!(serde_json::to_value(&s.state().calculation.as_ref().unwrap().activities).unwrap(), serde_json::to_value(&reopened.state().calculation.as_ref().unwrap().activities).unwrap());
}

/// A scheduled export writes what the 22.12 release writes after Schedule:
/// an unlocked not-started activity's Planned dates are its Early dates even where the source plan
/// differed (3,628 of 3,628 such rows in the receipts; the database: the scheduler calculates Planned dates
/// until the activity starts), the Remaining dates follow the calculation, and Scheduled Finish is the
/// calculated finish. Before fix-03b this test expected SAM's own pre-X3 rule (a diverging plan kept).
#[test]
fn scheduled_source_export_moves_tracked_dates_and_resets_the_unstarted_plan() {
    let bytes = source();
    let preview =
        project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    let mut reference = Session::new(preview.document).unwrap();
    reference.schedule().unwrap();
    let original = &reference.state().calculation.as_ref().unwrap().activities;
    let date_triplets = [
        ["early_start_date", "target_start_date", "restart_date"],
        ["early_end_date", "target_end_date", "reend_date"],
    ];
    let late_pairs = [
        ("late_start_date", "rem_late_start_date"),
        ("late_end_date", "rem_late_end_date"),
    ];
    let mut source_bytes = bytes;
    for (row, activity) in original.iter().enumerate() {
        for field in [
            "late_start_date",
            "late_end_date",
            "total_float_hr_cnt",
            "free_float_hr_cnt",
        ] {
            source_bytes = alter_row(source_bytes, "TASK", row, field, &activity.values[field]);
        }
        for [early, planned, remaining] in date_triplets {
            for field in [early, planned, remaining] {
                source_bytes = alter_row(source_bytes, "TASK", row, field, &activity.values[early]);
            }
        }
        for (late, remaining) in late_pairs {
            source_bytes = alter_row(source_bytes, "TASK", row, remaining, &activity.values[late]);
        }
    }
    let original_project_finish = original
.iter()
.map(|a| &a.values["early_end_date"])
.max()
.unwrap();
    source_bytes = alter(source_bytes, "PROJECT", "scd_end_date", original_project_finish);
    let independent_finish = "2026-12-03 17:00";
    source_bytes = alter_row(source_bytes, "TASK", 1, "target_end_date", independent_finish);
    source_bytes = alter_row(source_bytes, "TASK", 1, "rem_late_start_date", independent_finish);
    let preview =
        project_import::preview(source_bytes.clone(), TextEncoding::Windows1252, context())
.unwrap();
    let mut session = Session::new(preview.document).unwrap();
    let edit = Command::UpsertActivity {
        previous_id: Some("A1000".into()),
        id: "A1000".into(),
        name: "Task A1000".into(),
        wbs: "IMPORT-1".into(),
        duration_hours: 24,
    };
    session.execute(edit.clone()).unwrap();
    session.schedule().unwrap();
    let mut store = sam_storage::Workspace::create(&path("db")).unwrap();
    session.save(&mut store).unwrap();
    let session = Session::open(&store, "IMPORT-1").unwrap();
    let scheduled = path("xer");
    session.export_xer(&scheduled, "2026-11-07", "CAD").unwrap();
    let bytes = std::fs::read(scheduled).unwrap();
    let exported = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
    let task = exported.table("TASK").unwrap();
    let cell = |row: usize, field| task.rows[row][task.field(field).unwrap()].as_str();
    let calculation = &session.state().calculation.as_ref().unwrap().activities;
    for (row, activity) in calculation.iter().enumerate() {
        for [early, planned, remaining] in date_triplets {
            assert_eq!(cell(row, early), activity.values[early]);
            if row == 1 && planned == "target_end_date" {
                assert_ne!(cell(row, early), original[row].values[early]);
            }
            assert_eq!(cell(row, planned), cell(row, early));
            assert_eq!(cell(row, remaining), cell(row, early));
        }
        for (late, remaining) in late_pairs {
            assert_eq!(cell(row, late), activity.values[late]);
            if row == 1 && remaining == "rem_late_start_date" {
                assert_ne!(cell(row, late), original[row].values[late]);
            }
            assert_eq!(cell(row, remaining), cell(row, late));
        }
    }
    // The source's diverging Planned Finish and Remaining Late Start are not carried.
    assert_ne!(cell(1, "target_end_date"), independent_finish);
    assert_ne!(cell(1, "rem_late_start_date"), independent_finish);
    let project = exported.table("PROJECT").unwrap();
    let calculated_project_finish = calculation
.iter()
.map(|a| &a.values["early_end_date"])
.max()
.unwrap();
    assert_ne!(calculated_project_finish, original_project_finish);
    assert_eq!(
        &project.rows[0][project.field("scd_end_date").unwrap()],
        calculated_project_finish,
);
    assert_ne!(
        cell(0, "rem_late_end_date"),
        original[0].values["late_end_date"],
);
    assert_ne!(
        cell(0, "target_end_date"),
        original[0].values["early_end_date"],
);
    assert_ne!(
        cell(1, "target_start_date"),
        original[1].values["early_start_date"],
);
    // A1000's duration was edited while it was not started, which drops the Planned Finish kept from the file (controls_006:
    // 8b45d559), so none is kept for it now; any that is kept is the file's.
    assert!(session.document().activity_planned_finishes.get("A1000").is_none_or(|v| *v == original[0].values["early_end_date"]));
    let restored = path("xer");
    session.export_original_xer(&restored).unwrap();
    assert_eq!(std::fs::read(restored).unwrap(), source_bytes);
    let reimported = project_import::preview(bytes, TextEncoding::Windows1252, context()).unwrap();
    let reimported = Session::new(reimported.document).unwrap();
    assert!(reimported.state().calculation.is_none());
    assert_eq!(
        reimported.document().activity_planned_finishes["A1000"],
        cell(0, "target_end_date"),
);
    assert_eq!(
        reimported.document().activity_planned_finishes["A1010"],
        cell(1, "target_end_date"),
);
    let independent_source = alter(source_bytes, "PROJECT", "scd_end_date", independent_finish);
    let mut independent = Session::new(
        project_import::preview(independent_source, TextEncoding::Windows1252, context())
.unwrap()
.document,
)
.unwrap();
    independent.execute(edit).unwrap();
    independent.schedule().unwrap();
    let independent_output = path("xer");
    independent
.export_xer(&independent_output, "2026-11-07", "CAD")
.unwrap();
    let written = XerDocument::parse(
        std::fs::read(independent_output).unwrap(),
        TextEncoding::Windows1252,
)
.unwrap();
    // Scheduled Finish is a schedule result, not an input: since X3 a scheduled export writes the reviewed
    // calculation's finish whatever the source held, as the standard behaviour does
    // when it schedules; the retained writer before X3 kept a source value that had not tracked the old
    // calculation.
    let independent_finish_now = independent.state().calculation.as_ref().unwrap().activities
.iter().map(|a| a.values["early_end_date"].clone()).max().unwrap();
    let project = written.table("PROJECT").unwrap();
    assert_eq!(
        project.rows[0][project.field("scd_end_date").unwrap()],
        independent_finish_now,
);
}

#[test]
fn scheduled_source_export_writes_loe_without_altering_the_source() {
    let mut bytes = source();
    for (field, value) in [
        ("task_type", "TT_LOE"),
        ("target_drtn_hr_cnt", "0"),
        ("remain_drtn_hr_cnt", "4"),
    ] {
        bytes = alter(bytes, "TASK", field, value);
    }
    let doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    session.schedule().unwrap();
    let loe = session.document().input.activities.iter().find(|activity| activity.id == "A1000").unwrap();
    assert_eq!(loe.status, "not_started");
    assert_eq!(loe.remaining_duration_hours, None);
    let edited = path("xer");
    let report = session.export_xer(&edited, "2026-11-07", "CAD").unwrap();
    assert!(report.calculated_dates_included);
    let packet = sam_exchange::XerDocument::parse(std::fs::read(&edited).unwrap(), TextEncoding::Windows1252).unwrap();
    let task = packet.table("TASK").unwrap();
    let row = task.rows.iter().find(|r| r[task.field("task_code").unwrap()] == "A1000").unwrap();
    let result = session.state().calculation.as_ref().unwrap().activities.iter()
.find(|r| r.key.activity == "A1000").unwrap();
    assert_eq!(row[task.field("task_type").unwrap()], "TT_LOE");
    assert_eq!(row[task.field("remain_drtn_hr_cnt").unwrap()], result.values["remain_drtn_hr_cnt"]);
    assert_eq!(row[task.field("restart_date").unwrap()], result.values["early_start_date"]);
    let original = path("xer");
    session.export_original_xer(&original).unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), bytes);
}

#[test]
fn calculated_export_preserves_repeated_relationship_constraints_and_source_order() {
    let mut text = String::from_utf8(source()).unwrap();
    let mut taskpred = false;
    let mut additional = None;
    let mut start = 0;
    for line in text.split_inclusive("\r\n") {
        if line.starts_with("%T\t") {
            taskpred = line == "%T\tTASKPRED\r\n";
        } else if taskpred && line.starts_with("%R\t") {
            let mut row: Vec<_> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
            row[1] = "99999";
            row[6] = "PR_SS";
            row[7] = "2.000000";
            additional = Some((start + line.len(), format!("{}\r\n", row.join("\t"))));
            break;
        }
        start += line.len();
    }
    let (at, row) = additional.unwrap();
    text.insert_str(at, &row);
    let source = text.into_bytes();
    let original = XerDocument::parse(source.clone(), TextEncoding::Windows1252).unwrap();
    let mut session = Session::new(project_import::preview_source(source.clone(), TextEncoding::Windows1252, context()).unwrap().document).unwrap();
    session.schedule().unwrap();
    let output = sam_exchange::source_schedule::export(session.document(), session.state().calculation.as_ref()).unwrap();
    let output = XerDocument::parse(output.bytes, TextEncoding::Windows1252).unwrap();
    // Every source row in source order with its own values. A calculated export writes the standard
    // TASKPRED columns (the added ones blank) and the standard hour text, so "2.000000" is "2".
    let (written, source_links) = (output.table("TASKPRED").unwrap(), original.table("TASKPRED").unwrap());
    assert_eq!(written.rows.len(), source_links.rows.len());
    for (out, row) in written.rows.iter().zip(&source_links.rows) {
        for (column, field) in source_links.fields.iter().enumerate() {
            let want = match (field.as_str(), row[column].contains('.')) {
                ("lag_hr_cnt", true) => row[column].trim_end_matches('0').trim_end_matches('.'),
                _ => row[column].as_str(),
            };
            assert_eq!(out[written.field(field).unwrap()], want, "{field}");
        }
        for field in ["comments", "float_path"] {
            assert_eq!(out[written.field(field).unwrap()], "", "{field}");
        }
        for field in ["aref", "arls"] {
            assert!(!out[written.field(field).unwrap()].is_empty(), "{field}");
        }
    }
    assert_eq!(session.document().source_xer.as_ref().unwrap().bytes, source);
}

#[test]
fn retained_xer_renumber_keeps_foreign_keys_and_delete_reports_opaque_dependents() {
    let raw = source();
    let xer = XerDocument::parse(raw.clone(), TextEncoding::Windows1252).unwrap();
    let task = xer.table("TASK").unwrap();
    let first = &task.rows[0];
    let task_id = first[task.field("task_id").unwrap()].clone();
    let project_id = first[task.field("proj_id").unwrap()].clone();
    let mut text = String::from_utf8(raw).unwrap();
    let index = text.rfind("%E").unwrap();
    text.insert_str(index, &format!("%T\tTASKDOC\r\n%F\tproj_id\ttask_id\tdoc_id\tvendor_note\r\n%R\t{project_id}\t{task_id}\t1\tkeep me\r\n"));
    let raw = text.into_bytes();
    let mut document = project_import::preview_source(raw.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    let old = document.input.activities[0].id.clone();
    let renamed = "RENAMED";
    document.input.activities[0].id = renamed.into();
    let name = document.activity_names.remove(&old).unwrap();
    document.activity_names.insert(renamed.into(), name);
    document.activity_source_codes.insert(renamed.into(), old.clone());
    for link in &mut document.input.relationships {
        if link.predecessor == old { link.predecessor = renamed.into(); }
        if link.successor == old { link.successor = renamed.into(); }
    }
    let exported = sam_exchange::source_schedule::export(&document, None).unwrap();
    let file = XerDocument::parse(exported.bytes, TextEncoding::Windows1252).unwrap();
    let task = file.table("TASK").unwrap();
    let row = task.rows.iter().find(|r| r[task.field("task_code").unwrap()] == renamed).unwrap();
    assert_eq!(row[task.field("task_id").unwrap()], task_id);
    let links = file.table("TASKDOC").unwrap();
    assert_eq!(links.rows[0][links.field("vendor_note").unwrap()], "keep me");

    document.input.activities.retain(|a| a.id != renamed);
    document.input.relationships.retain(|r| r.predecessor != renamed && r.successor != renamed);
    document.activity_names.remove(renamed);
    document.activity_source_codes.remove(renamed);
    let exported = sam_exchange::source_schedule::export(&document, None).unwrap();
    assert!(exported.report.warnings.iter().any(|warning| warning.contains("TASKDOC.vendor_note")));
    let file = XerDocument::parse(exported.bytes, TextEncoding::Windows1252).unwrap();
    assert!(file.table("TASKDOC").unwrap().rows.is_empty());
    assert_eq!(document.source_xer.unwrap().bytes, raw);
}

#[test]
fn scheduled_source_export_writes_wbs_duration_rollup() {
    let mut bytes = source();
    for (field, value) in [
        ("task_type", "TT_WBS"),
        ("target_drtn_hr_cnt", "0"),
        ("remain_drtn_hr_cnt", "0"),
    ] {
        bytes = alter(bytes, "TASK", field, value);
    }
    let doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    let mut session = Session::new(doc).unwrap();
    session.schedule().unwrap();
    let activities = &session.document().input.activities;
    let summary = activities.iter().find(|activity| activity.id == "A1000").unwrap();
    let member = activities.iter().find(|activity| activity.id == "A1010").unwrap();
    assert_eq!(summary.duration_hours, member.duration_hours);
    assert_ne!(summary.duration_hours, sam_domain::schedule::Hours::ZERO);

    let edited = path("xer");
    let report = session.export_xer(&edited, "2026-11-07", "CAD").unwrap();
    assert!(report.calculated_dates_included);
    let packet = sam_exchange::XerDocument::parse(std::fs::read(&edited).unwrap(), TextEncoding::Windows1252).unwrap();
    let task = packet.table("TASK").unwrap();
    let row = task.rows.iter().find(|r| r[task.field("task_code").unwrap()] == "A1000").unwrap();
    assert_eq!(row[task.field("task_type").unwrap()], "TT_WBS");
    assert_eq!(row[task.field("target_drtn_hr_cnt").unwrap()], summary.duration_hours.to_string());
    let original = path("xer");
    session.export_original_xer(&original).unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), bytes);
}

#[test]
fn imported_loe_can_schedule_after_data_date_passes_derived_start() {
    let mut bytes = source();
    for (row, field, value) in [
        (0, "status_code", "TK_Complete"),
        (0, "act_start_date", "2026-11-09 08:00"),
        (0, "act_end_date", "2026-11-09 08:00"),
        (0, "remain_drtn_hr_cnt", "0"),
        (1, "task_type", "TT_LOE"),
        (1, "target_drtn_hr_cnt", "0"),
        (1, "remain_drtn_hr_cnt", "0"),
    ] {
        bytes = alter_row(bytes, "TASK", row, field, value);
    }
    bytes = alter(bytes, "TASKPRED", "lag_hr_cnt", "2");
    // A 2 h lag: the derived start (10:00) is a working instant of the calendar. An 8 h lag ends the shift (17:00), no working
    // time of the calendar, and a Not Started LOE is then left Not Started by the calcA rule.
    let preview = project_import::preview(bytes, TextEncoding::Windows1252, context()).unwrap();
    // A Not Started LOE whose links would start it after the Data Date stays Not Started, as the 25.12 release leaves it (a reference case a reference case
    // A1170 and a reference case a reference case; engine compat/loe_wbs.rs): no actual start in the future, so no "actual finish would precede
    // actual start" blocker or Schedule refusal any more. Once the Data Date passes the derived start it completes.
    assert!(preview.report.calculation_blockers.is_empty(), "{:?}", preview.report.calculation_blockers);
    let mut session = Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    assert_eq!(session.document().input.activities[1].status, "not_started");

    session.schedule_at("2026-11-10 08:00").unwrap();
    let mut store = sam_storage::Workspace::create(&path("db")).unwrap();
    session.save(&mut store).unwrap();
    let reopened = Session::open(&store, "IMPORT-1").unwrap();
    let loe = &reopened.document().input.activities[1];
    assert_eq!(loe.status, "completed");
    assert_eq!(loe.actual_start.as_deref(), Some("2026-11-09 10:00"));
    assert_eq!(loe.actual_finish.as_deref(), Some("2026-11-10 08:00"));
    assert!(reopened.state().calculation.is_some());
    assert!(sam_commands::source_report(reopened.document()).unwrap().calculation_blockers.is_empty());
}

#[test]
fn source_export_adds_and_removes_relationship_rows_without_rebuilding_tables() {
    let bytes = source();
    let mut doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    doc.input.relationships[0].predecessor = "A1010".into();
    doc.input.relationships[0].successor = "A1000".into();
    let written = sam_exchange::source_schedule::export(&doc, None).unwrap().bytes;
    let start = |data: &[u8]| data.windows(b"%T\tTASKPRED\r\n".len()).position(|v| v == b"%T\tTASKPRED\r\n").unwrap();
    assert!(header_date::same_but_date(&bytes[..start(&bytes)], &written[..start(&written)]));
    assert!(bytes.ends_with(b"%E\r\n") && written.ends_with(b"%E\r\n"));
    let before = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let after = XerDocument::parse(written, TextEncoding::Windows1252).unwrap();
    let old = before.table("TASKPRED").unwrap();
    let new = after.table("TASKPRED").unwrap();
    assert_eq!(new.rows.len(), 1);
    assert_ne!(old.rows[0][old.field("task_pred_id").unwrap()], new.rows[0][new.field("task_pred_id").unwrap()]);
    assert_eq!(old.rows[0][old.field("task_id").unwrap()], new.rows[0][new.field("pred_task_id").unwrap()]);
    assert_eq!(old.rows[0][old.field("pred_task_id").unwrap()], new.rows[0][new.field("task_id").unwrap()]);
    for (a, b) in before.tables.iter().zip(&after.tables) {
        assert_eq!((&a.name, &a.fields), (&b.name, &b.fields));
        if a.name != "TASKPRED" { assert_eq!(a.rows, b.rows); }
    }
}

#[test]
fn source_export_adds_compat_relationship_table_after_task_when_absent() {
    let original = source();
    let relation = project_import::preview(original.clone(), TextEncoding::Windows1252, context()).unwrap().document.input.relationships.remove(0);
    let start = original.windows(b"%T\tTASKPRED\r\n".len()).position(|v| v == b"%T\tTASKPRED\r\n").unwrap();
    let mut bytes = original[..start].to_vec();
    bytes.extend_from_slice(b"%E\r\n");
    let mut doc = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    assert!(header_date::same_but_date(&sam_exchange::source_schedule::export(&doc, None).unwrap().bytes, &bytes));
    doc.input.relationships.push(relation);
    let written = sam_exchange::source_schedule::export(&doc, None).unwrap().bytes;
    let parsed = XerDocument::parse(written.clone(), TextEncoding::Windows1252).unwrap();
    let task = parsed.tables.iter().position(|t| t.name == "TASK").unwrap();
    assert_eq!(parsed.tables[task + 1].name, "TASKPRED");
    assert_eq!(parsed.tables[task + 1].fields, ["task_pred_id", "task_id", "pred_task_id", "proj_id", "pred_proj_id", "pred_type", "lag_hr_cnt", "comments", "float_path", "aref", "arls"]);
    assert_eq!(parsed.tables[task + 1].rows.len(), 1);
    assert!(header_date::same_but_date(&written[..start], &bytes[..start]));
    let reopened = project_import::preview(written, TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(reopened.input.relationships.len(), 1);
    assert_eq!(reopened.input.relationships[0].predecessor, "A1000");
    assert_eq!(reopened.input.relationships[0].successor, "A1010");
}
#[test]
fn semantic_import_keeps_source_and_recalculates_after_edits() {
    let bytes = alter(source(), "TASK", "early_end_date", "2025-01-01 17:00");
    let p = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    assert!(p.report.calculation_blockers.is_empty());
    assert_eq!(p.report.identity_maps["PROJWBS"]["1001"], "IMPORT-1");
    // The source early finish is also used to fill an implicit planned finish.
    assert!(p.report.interpreted_columns["TASK"].contains("early_end_date"));
    let mut s = Session::new(p.document).unwrap();
    assert!(s.state().calculation.is_none());
    let mut db = sam_storage::Workspace::create(&path("db")).unwrap();
    s.save(&mut db).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_end_date"],
        "2026-11-13 17:00"
);
    s.execute(Command::UpsertActivity {
        previous_id: Some("A1000".into()),
        id: "A1000".into(),
        name: "Revised task".into(),
        wbs: "IMPORT-1".into(),
        duration_hours: 24,
    })
.unwrap();
    assert!(s.state().calculation.is_none());
    s.schedule().unwrap();
    let mut check_settings = sam_domain::check_schedule::Settings::default();
    check_settings.enabled = [false; 14];
    check_settings.enabled[12] = true;
    let late = sam_commands::check_schedule_report(s.state(), &check_settings).unwrap();
    assert_eq!((late[0].count, late[0].total), (0, 2));
    s.save(&mut db).unwrap();
    let s = Session::open(&db, "IMPORT-1").unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_end_date"],
        "2026-11-16 17:00"
);
    let original = path("xer");
    s.export_original_xer(&original).unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), bytes);
    assert!(s.export_original_xer(&original).is_err());
    // Since X3 an imported project exports its reviewed edits and calculation into the original packet
    //; the edit must be in the written file.
    let edited = path("xer");
    s.export_xer(&edited, "2026-11-07", "CAD").unwrap();
    let written = project_import::preview(std::fs::read(&edited).unwrap(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(written.activity_names["A1000"], "Revised task");
    assert_eq!(written.input.activities.iter().find(|a| a.id == "A1000").unwrap().duration_hours.whole(), Some(24));
    let sam = path("sam.json");
    s.export_project(&sam).unwrap();
    let d = sam_commands::import_project(&sam).unwrap();
    assert_eq!(d.source_xer.unwrap().bytes, bytes);
    let second = project_import::preview(source(), TextEncoding::Windows1252, context()).unwrap();
    assert!(
        Session::new(second.document)
.unwrap()
.save(&mut db)
.unwrap_err()
.contains("conflict")
);
    assert_eq!(db.history("IMPORT-1").unwrap(), vec![2, 1]);
}
#[test]
fn unknown_populated_fields_block_calculation_but_preserve_editable_inputs() {
    let bytes = alter(source(), "TASK", "future_scheduling_rule", "new-rule");
    let p = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    assert!(
        p.report
.calculation_blockers
.iter()
.any(|s| s.contains("future_scheduling_rule"))
);
    let mut s = Session::new(p.document).unwrap();
    assert!(s.schedule().unwrap_err().contains("retained source schedule"));
    let mut db = sam_storage::Workspace::create(&path("db")).unwrap();
    s.save(&mut db).unwrap();
    let mut s = Session::open(&db, "IMPORT-1").unwrap();
    assert!(s.schedule().is_err());
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, bytes);
    // Empty unknown fields are disclosed but have no populated input to apply.
    let p = project_import::preview(
        alter(source(), "TASK", "future_scheduling_rule", ""),
        TextEncoding::Windows1252,
        context(),
)
.unwrap();
    assert!(p.report.calculation_blockers.is_empty());
}
#[test]
fn lossy_or_ambiguous_imports_fail_before_any_workspace_write() {
    // minute with a note naming the field, and the original file keeps the exact value.
    let finer = project_import::preview(alter(source(), "TASK", "target_drtn_hr_cnt", "16.001"), TextEncoding::Windows1252, context()).unwrap();
    assert!(finer.report.notes.iter().any(|n| n.starts_with("TASK.target_drtn_hr_cnt: read ") && n.contains("finer than a whole minute")), "{:?}", finer.report.notes);
    // importfix 2 (d3452e94): an activity or project calendar SAM cannot read opens with the standard default calendar standing in
    // and Schedule runs on it, as the 25.12 release does; a note names the calendar and the original file keeps it.
    let unreadable = project_import::preview(alter(source(), "CALENDAR", "clndr_data", "(truncated)"), TextEncoding::Windows1252, context()).unwrap();
    assert!(unreadable.report.notes.iter().any(|n| n.contains("could not be read") && n.contains("schedules on it")), "{:?}", unreadable.report.notes);
    assert!(unreadable.report.calculation_blockers.is_empty(), "{:?}", unreadable.report.calculation_blockers);
    Session::new(unreadable.document).unwrap().schedule().unwrap();
    // (Retained Logic), with a note, instead of refusing the file.
    let blank = project_import::preview(alter(source(), "SCHEDOPTIONS", "sched_retained_logic", ""), TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(blank.document.settings.progress_mode, "retained_logic");
    // importfix 2 (c138ebc1): a dated constraint type with no date opens without the constraint and Schedule runs, as the 25.12 release
    // does; a note says so.
    let undated = project_import::preview(alter(source(), "TASK", "cstr_type", "CS_MSO"), TextEncoding::Windows1252, context()).unwrap();
    assert!(undated.report.notes.iter().any(|n| n.contains("constraint CS_MSO has no date and is dropped")), "{:?}", undated.report.notes);
    assert!(undated.report.calculation_blockers.is_empty(), "{:?}", undated.report.calculation_blockers);
    assert!(blank.report.notes.iter().any(|n| n.contains("sched_retained_logic blank in 1 rows")), "{:?}", blank.report.notes);
    // tfR2: a base_clndr_id naming a calendar the file does not hold no longer refuses the file (CAL-TYPES-1): it opens, the
    // calendar's own stored week and exceptions are used, and a note names the missing base.
    let based = project_import::preview(alter(source(), "CALENDAR", "base_clndr_id", "1"), TextEncoding::Windows1252, context()).unwrap();
    assert!(based.report.notes.iter().any(|n| n.contains("is based on calendar 1, which the file does not hold")), "{:?}", based.report.notes);
    for (table, field, value) in [
        ("TASK", "task_id", ""),
        ("TASK", "wbs_id", "missing"),
        ("TASK", "clndr_id", "missing"),
        ("TASKPRED", "pred_proj_id", "other"),
    ] {
        assert!(
            project_import::preview(
                alter(source(), table, field, value),
                TextEncoding::Windows1252,
                context()
)
.is_err(),
            "{table}.{field}"
);
    }
    let mut d = project_import::preview(source(), TextEncoding::Windows1252, context())
.unwrap()
.document;
    d.source_xer.as_mut().unwrap().bytes[0] = b'X';
    assert!(Session::new(d).is_err());
    assert!(serde_json::from_str::<ImportContext>("{}").is_err());
}
#[test]
fn source_preserving_sam_export_fits_its_own_reimport_limit() {
    let original = String::from_utf8(source()).unwrap();
    let large = original
.replace(
            "%E\r\n",
            &format!(
                "%T\tCURRTYPE\r\n%F\tarchive_text\r\n%R\t{}\r\n%E\r\n",
                "x".repeat(1_500_000)
),
)
.into_bytes();
    let p = project_import::preview(large.clone(), TextEncoding::Windows1252, context()).unwrap();
    let s = Session::new(p.document).unwrap();
    let file = path("sam.json");
    s.export_project(&file).unwrap();
    let encoded: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(encoded["source_xer"]["bytes"].is_string());
    assert!(std::fs::metadata(&file).unwrap().len() <= sam_commands::MAX_FILE_BYTES);
    let reopened = sam_commands::import_project(&file).unwrap();
    assert_eq!(reopened.source_xer.unwrap().bytes, large);
    let mut legacy = encoded;
    legacy["source_xer"]["bytes"] = serde_json::to_value(&large).unwrap();
    let legacy: sam_domain::workspace::ProjectDocument = serde_json::from_value(legacy).unwrap();
    assert_eq!(legacy.source_xer.unwrap().bytes, large);
    std::fs::remove_file(file).unwrap();
}


#[test]
fn loe_xer_projection_covers_both_capacity_network_sizes() {
    for copies in [34, 84] {
        let mut xer = XerDocument::parse(source(), TextEncoding::Windows1252).unwrap();
        for table in &mut xer.tables {
            match table.name.as_str() {
                "TASK" => {
                    let id = table.field("task_id").unwrap();
                    let code = table.field("task_code").unwrap();
                    let kind = table.field("task_type").unwrap();
                    let target = table.field("target_drtn_hr_cnt").unwrap();
                    let remaining = table.field("remain_drtn_hr_cnt").unwrap();
                    let template = table.rows[0].clone();
                    table.rows = (0..60 * copies).map(|i| {
                        let mut row = template.clone();
                        row[id] = (10_000 + i).to_string();
                        row[code] = format!("A{i:05}");
                        if i % 60 == 0 {
                            row[kind] = "TT_LOE".into();
                            row[target] = "0".into();
                            row[remaining] = "4".into();
                        }
                        row
                    }).collect();
                }
                "TASKPRED" => {
                    let id = table.field("task_pred_id").unwrap();
                    let pred = table.field("pred_task_id").unwrap();
                    let succ = table.field("task_id").unwrap();
                    let template = table.rows[0].clone();
                    table.rows = (0..108 * copies).map(|i| {
                        let copy = i / 108;
                        let from = i % 108 / 2;
                        let to = from + 1 + i % 2;
                        let mut row = template.clone();
                        row[id] = (20_000 + i).to_string();
                        row[pred] = (10_000 + copy * 60 + from).to_string();
                        row[succ] = (10_000 + copy * 60 + to).to_string();
                        row
                    }).collect();
                }
                _ => {}
            }
        }
        let mut lines = vec![xer.header.join("\t")];
        for table in &xer.tables {
            lines.push(format!("%T\t{}", table.name));
            lines.push(format!("%F\t{}", table.fields.join("\t")));
            lines.extend(table.rows.iter().map(|row| format!("%R\t{}", row.join("\t"))));
        }
        lines.push("%E".into());
        let bytes = (lines.join("\r\n") + "\r\n").into_bytes();
        let preview = project_import::preview_source(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
        let mut session = Session::new(preview.document).unwrap();
        session.schedule().unwrap();
        let export = sam_exchange::source_schedule::export(session.document(), session.state().calculation.as_ref()).unwrap();
        assert_eq!((export.report.activities, export.report.relationships), (60 * copies, 108 * copies));
        let reopened = XerDocument::parse(export.bytes, TextEncoding::Windows1252).unwrap();
        let tasks = reopened.table("TASK").unwrap();
        let kind = tasks.field("task_type").unwrap();
        let early = tasks.field("early_start_date").unwrap();
        assert_eq!(tasks.rows.iter().filter(|row| row[kind] == "TT_LOE" && !row[early].is_empty()).count(), copies);
        assert_eq!(session.document().source_xer.as_ref().unwrap().bytes, bytes);
    }
}
