//! Editing operations on a project imported from a file: the edit writes back into the retained XER,
//! and every record the edit does not touch comes back as the file had it.
#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs"));
}
use sam_commands::Session;
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use serde_json::json;

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn run(s: &mut Session, v: serde_json::Value) {
    reviewed_seed::run(s, v);
}

/// The file text of a native project as the standard behaviour writes an unscheduled one: SAM's own calculated columns blanked.
fn unscheduled(mut bytes: Vec<u8>) -> Vec<u8> {
    let mut x = XerDocument::parse(std::mem::take(&mut bytes), TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
    for f in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
        if let Ok(i) = t.field(f) {
            for row in &mut t.rows {
                row[i] = String::new();
            }
        }
    }
    let mut text = x.header.join("\t");
    text.push_str("\r\n");
    for t in x.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows {
            text += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    text.push_str("%E\r\n");
    text.into_bytes()
}

/// An XER document as file bytes.
fn serialize(x: XerDocument) -> Vec<u8> {
    let mut text = x.header.join("\t");
    text.push_str("\r\n");
    for t in x.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows {
            text += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    text.push_str("%E\r\n");
    text.into_bytes()
}

/// Two activities under an area, linked.
fn source() -> Vec<u8> {
    let d = sam_commands::new_document("RET-1", "Retained edit case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    run(&mut s, json!({"command":"add_wbs","id":"ROOT.A","name":"Area A","parent":"ROOT"}));
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT.A","duration_hours":hours}));
    }
    run(&mut s, json!({"command":"link","predecessor":"A1000","successor":"A1010"}));
    unscheduled(sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes)
}

/// Two activities, two Labor resources: RES1 assigned to A1000, RES2 to nothing.
fn source_with_resources() -> Vec<u8> {
    let d = sam_commands::new_document("RET-2", "Retained assignment case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":hours}));
    }
    for id in ["RES1", "RES2"] {
        run(&mut s, json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}));
        run(&mut s, json!({"command":"set_resource_price","resource_id":id,"price":{"currency":"USD","amount":"50"}}));
    }
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A1000","resource_id":"RES1","planned_units_hours":"16","remaining_units_hours":"16"}));
    unscheduled(sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes)
}

fn imported(bytes: &[u8]) -> sam_domain::workspace::ProjectDocument {
    project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap().document
}

fn table_rows(bytes: &[u8], name: &str) -> Vec<Vec<String>> {
    let x = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap();
    x.table(name).map(|t| t.rows.clone()).unwrap_or_default()
}

/// The imported project's WBS ID of the element named `name`.
fn wbs_named(doc: &sam_domain::workspace::ProjectDocument, name: &str) -> String {
    doc.input.wbs.iter().find(|w| doc.wbs_names.get(&w.id).map(String::as_str) == Some(name)).expect("element").id.clone()
}

fn assign(s: &mut Session, activity: &str, resource: &str, hours: &str) {
    run(s, json!({"command":"add_resource_assignment","activity_id":activity,"resource_id":resource,"planned_units_hours":hours,"remaining_units_hours":hours}));
}

#[test]
fn renumber_passes_with_a_units_of_measure_table_in_the_file() {
    let bytes = String::from_utf8(source()).unwrap().replace(
        "%E\r\n",
        "%T\tUMEASURE\r\n%F\tunit_id\tseq_num\tunit_name\tunit_abbrev\r\n%R\t1\t0\tEach\tea\r\n%E\r\n",
);
    let doc = imported(bytes.as_bytes());
    let area = wbs_named(&doc, "Area A");
    let mut s = Session::new(doc).unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":"A1000","id":"R100","name":"Task A1000","wbs":area,"duration_hours":16}));
    let out = sam_exchange::source_codes::export(s.document()).unwrap();
    let tasks = XerDocument::parse(out.bytes.clone(), TextEncoding::Windows1252).unwrap();
    let t = tasks.table("TASK").unwrap();
    let code = t.field("task_code").unwrap();
    assert!(t.rows.iter().any(|r| r[code] == "R100") && !t.rows.iter().any(|r| r[code] == "A1000"));
    assert_eq!(table_rows(&out.bytes, "UMEASURE"), table_rows(bytes.as_bytes(), "UMEASURE"));
}

#[test]
fn a_wbs_element_added_to_an_imported_project_is_written_as_one_new_row_with_compat_defaults() {
    let bytes = source();
    let before = table_rows(&bytes, "PROJWBS");
    let doc = imported(&bytes);
    let area = wbs_named(&doc, "Area A");
    let mut s = Session::new(doc).unwrap();
    run(&mut s, json!({"command":"add_wbs","id":format!("{area}.1"),"name":"(New WBS)","parent":area}));
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    let x = XerDocument::parse(out.clone(), TextEncoding::Windows1252).unwrap();
    let t = x.table("PROJWBS").unwrap();
    assert_eq!(t.rows.len(), before.len() + 1);
    let (id, name, parent) = (t.field("wbs_id").unwrap(), t.field("wbs_name").unwrap(), t.field("parent_wbs_id").unwrap());
    let added = t.rows.iter().find(|r| r[name] == "(New WBS)").expect("new element");
    let area_row = t.rows.iter().find(|r| r[name] == "Area A").unwrap();
    assert_eq!(added[parent], area_row[id]);
    assert_eq!(added[t.field("obs_id").unwrap()], area_row[t.field("obs_id").unwrap()]);
    assert_eq!(added[t.field("seq_num").unwrap()], "1");
    assert_eq!(added[t.field("ev_compute_type").unwrap()], "EC_Cmp_pct");
    // The columns the new element needs are appended; every cell the file had stays.
    for row in &before {
        assert!(t.rows.iter().any(|r| r[..row.len()] == row[..]), "row changed: {row:?} in {:?}", t.rows);
    }
    assert_eq!(table_rows(&out, "TASK"), table_rows(&bytes, "TASK"));
    assert_eq!(table_rows(&out, "TASKPRED"), table_rows(&bytes, "TASKPRED"));
}

#[test]
fn a_global_change_rule_can_be_edited_on_an_imported_project() {
    let doc = imported(&source());
    assert!(doc.source_xer.is_some());
    assert!(sam_domain::global_change::edit_document(&doc).unwrap().is_empty());
}

#[test]
fn an_assignment_added_to_an_imported_project_is_one_new_taskrsrc_row_and_the_file_rows_stay_as_they_were() {
    let bytes = source_with_resources();
    let (rsrc_before, assigned_before) = (table_rows(&bytes, "RSRC"), table_rows(&bytes, "TASKRSRC"));
    assert_eq!(assigned_before.len(), 1);
    let mut s = Session::new(imported(&bytes)).unwrap();
    assign(&mut s, "A1010", "RES2", "24");
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    assert_eq!(table_rows(&out, "RSRC"), rsrc_before);
    let assigned = table_rows(&out, "TASKRSRC");
    assert_eq!(assigned.len(), 2);
    let file_row = &assigned_before[0];
    assert!(assigned.iter().any(|r| r[..file_row.len()] == file_row[..]), "the file's own assignment row changed: {assigned:?} was {assigned_before:?}");
    // The assigned activity takes its primary resource and work quantities (the standard behaviour); the other activity is as the file had it.
    let (tasks_out, tasks_in) = (table_rows(&out, "TASK"), table_rows(&bytes, "TASK"));
    assert_eq!(tasks_out[0], tasks_in[0]);
    assert_ne!(tasks_out[1], tasks_in[1]);
}

#[test]
fn activities_can_be_added_and_deleted_on_an_imported_project_whose_resources_were_typed() {
    let doc = imported(&source_with_resources());
    let root = doc.input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
    let mut s = Session::new(doc).unwrap();
    assign(&mut s, "A1010", "RES2", "24");
    assert!(sam_commands::resource_copy::adopted(s.document()));
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A1020","name":"Added","wbs":root,"duration_hours":8}));
    assign(&mut s, "A1020", "RES1", "8");
    // As on any project, an activity's assignments go before the activity does.
    run(&mut s, json!({"command":"remove_resource_assignment","activity_id":"A1020","resource_id":"RES1"}));
    run(&mut s, json!({"command":"delete_activity","id":"A1020"}));
    run(&mut s, json!({"command":"remove_resource_assignment","activity_id":"A1010","resource_id":"RES2"}));
    run(&mut s, json!({"command":"delete_activity","id":"A1010"}));
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    assert_eq!(table_rows(&out, "TASKRSRC").len(), 1, "only the file's own assignment on A1000 is left");
}

#[test]
fn a_microsoft_project_import_with_resources_is_not_an_adopted_compat_project() {
    let mut doc = imported(&source_with_resources());
    sam_commands::resource_copy::adopt(&mut doc, Some("RES2")).unwrap();
    assert!(sam_commands::resource_copy::adopted(&doc));
    let source = doc.source_xer.as_mut().unwrap();
    source.bytes.extend_from_slice(b"%T\tSAMMSP\r\n");
    assert!(!sam_commands::resource_copy::adopted(&doc));
}

#[test]
fn a_role_edit_on_an_imported_project_does_not_drop_its_assignments_from_schedule() {
    let bytes = source_with_resources();
    let mut s = Session::new(imported(&bytes)).unwrap();
    s.schedule().unwrap();
    let calc = s.state().calculation.clone().expect("scheduled");
    let before = sam_exchange::source_schedule::export(s.document(), Some(&calc)).unwrap().bytes;
    let rows_before = table_rows(&before, "TASKRSRC");
    assert!(!rows_before.is_empty());
    // sharedres batch 2: a role's name is written into the file's own ROLES row, so the edit is admitted.
    let edit = sam_domain::resource_details::Edit::Save {
        record: sam_domain::resource_details::Record::Role { id: "WELD".into(), name: "Welder".into(), parent_id: None },
        replace: false,
    };
    let _ = reviewed_seed::try_run(&mut s, json!({"command":"edit_resource_details","edit":serde_json::to_value(&edit).unwrap()}));
    s.schedule().unwrap();
    let calc = s.state().calculation.clone().expect("scheduled again");
    let after = sam_exchange::source_schedule::export(s.document(), Some(&calc)).unwrap().bytes;
    assert_eq!(table_rows(&after, "TASKRSRC"), rows_before, "the file's assignments and their costs are unchanged");
}

#[test]
fn an_edit_of_the_files_own_assignment_is_written_as_the_cells_that_changed() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source_with_resources();
    let before = table_rows(&bytes, "TASKRSRC");
    let mut s = Session::new(imported(&bytes)).unwrap();
    run(&mut s, json!({"command":"edit_resource_assignment","activity_id":"A1000","resource_id":"RES1","planned_units_hours":"20","remaining_units_hours":"20"}));
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    let x = XerDocument::parse(out.clone(), TextEncoding::Windows1252).unwrap();
    let t = x.table("TASKRSRC").unwrap();
    assert_eq!(t.rows.len(), before.len(), "the file's row is edited in place");
    let id_at = t.field("taskrsrc_id").unwrap();
    assert_eq!(t.rows[0][id_at], before[0][id_at]);
    assert_eq!(t.rows[0][t.field("target_qty").unwrap()], "20");
    assert_eq!(table_rows(&out, "RSRC"), table_rows(&bytes, "RSRC"));
}

#[test]
fn removing_the_files_own_assignment_removes_its_row() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source_with_resources();
    let mut s = Session::new(imported(&bytes)).unwrap();
    run(&mut s, json!({"command":"remove_resource_assignment","activity_id":"A1000","resource_id":"RES1"}));
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    assert!(table_rows(&out, "TASKRSRC").is_empty());
}

#[test]
fn an_imported_project_lists_the_resources_of_its_file_without_being_adopted() {
    let bytes = source_with_resources();
    assert_eq!(table_rows(&bytes, "RSRC").len(), 2);
    let mut s = Session::new(imported(&bytes)).unwrap();
    let shown = sam_commands::resource_copy::view_directory(s.document());
    let mut ids: Vec<&str> = shown.iter().map(|r| r.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["RES1", "RES2"], "the file's resources, assigned or not");
    assert!(s.document().resource_directory.is_empty(), "the document itself is not typed");
    assert!(!sam_commands::resource_copy::typed_in_place(s.document()));
    assert_eq!(sam_commands::resource_network::report(&s).unwrap().directory.len(), 2);
    // Editing an assignment types the document first; the view then reads the document's own directory.
    assign(&mut s, "A1010", "RES2", "8");
    assert!(sam_commands::resource_copy::typed_in_place(s.document()));
    assert!(sam_commands::resource_copy::view_directory(s.document()).iter().any(|r| r.id == "RES2"));
}

#[test]
fn an_imported_project_shows_the_dates_its_file_stores_until_its_first_schedule() {
    // The file's TASK rows hold early dates and float.
    let mut x = XerDocument::parse(source(), TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
    for column in ["early_start_date", "early_end_date", "total_float_hr_cnt"] {
        if t.field(column).is_err() {
            t.fields.push(column.into());
            for row in &mut t.rows {
                row.push(String::new());
            }
        }
    }
    let (code, start, end, float) = (t.field("task_code").unwrap(), t.field("early_start_date").unwrap(), t.field("early_end_date").unwrap(), t.field("total_float_hr_cnt").unwrap());
    for row in &mut t.rows {
        let (s, e) = if row[code] == "A1000" { ("2026-11-09 08:00", "2026-11-10 17:00") } else { ("2026-11-11 08:00", "2026-11-13 17:00") };
        row[start] = s.into();
        row[end] = e.into();
        row[float] = "8".into();
    }
    let text = serialize(x);
    let mut s = Session::new(imported(&text)).unwrap();
    assert!(s.state().calculation.is_none() && s.state().displayed_calculation().is_none(), "SAM has calculated nothing");
    let shown = s.state().display_calculation().expect("the file's dates are shown");
    assert_eq!(shown.profile, sam_commands::file_dates::PROFILE, "marked as the file's, not SAM's");
    let value = |id: &str, field: &str| shown.activities.iter().find(|r| r.key.activity == id).unwrap().values.get(field).cloned().unwrap_or_default();
    assert_eq!(value("A1000", "early_start_date"), "2026-11-09 08:00");
    assert_eq!(value("A1010", "early_end_date"), "2026-11-13 17:00");
    assert_eq!(value("A1010", "total_float_hr_cnt"), "8");
    // The report behind print and the report writers carries them too, marked as the file's.
    let report = s.activity_report().unwrap();
    let at = report.layout.columns.iter().position(|c| *c == sam_domain::layouts::ActivityColumn::Start).expect("Start column");
    let row = report.rows.iter().find(|r| r.activity_id == "A1000").unwrap();
    assert_eq!(row.cells[at].value.as_deref(), Some("2026-11-09 08:00"));
    assert_eq!(row.cells[at].basis, sam_commands::ReportCellBasis::FileStored);
    // An edit of the schedule inputs sets them aside as the file's; r28 walk D2: the screens keep showing them as the
    // last dates until the first Schedule, which replaces them with SAM's own. Never SAM's calculation.
    let wbs = s.document().input.activities[0].wbs.clone();
    run(&mut s, json!({"command":"upsert_activity","previous_id":"A1000","id":"A1000","name":"Task A1000","wbs":wbs,"duration_hours":40}));
    assert!(s.state().file_dates_v1.is_none() && s.state().displayed_calculation().is_none());
    assert_eq!(s.state().display_calculation().map(|c| c.profile.as_str()), Some(sam_commands::file_dates::PROFILE), "the last dates shown stay until the first Schedule");
}

#[test]
fn scheduling_an_opened_update_moves_no_finished_or_started_work() {
    // A file as it arrives after an update: finished work has its early dates on the data date, started work its remaining ones.
    let mut native = Session::new(sam_commands::new_document("UPD-1", "Update case", "2026-11-11 08:00").unwrap()).unwrap();
    for (id, hours) in [("A1000", 16), ("A1005", 24), ("A1010", 24)] {
        run(&mut native, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":hours}));
    }
    run(&mut native, json!({"command":"link","predecessor":"A1000","successor":"A1010"}));
    run(&mut native, json!({"command":"activity_progress","id":"A1000","status":"completed","actual_start":"2026-11-09 08:00","actual_finish":"2026-11-10 17:00","remaining_duration_hours":0}));
    run(&mut native, json!({"command":"activity_progress","id":"A1005","status":"in_progress","actual_start":"2026-11-09 08:00","actual_finish":null,"remaining_duration_hours":8}));
    let mut x = XerDocument::parse(sam_exchange::project_export::export(native.document(), "2026-11-11", "CAD").unwrap().bytes, TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
    for column in ["early_start_date", "early_end_date", "total_float_hr_cnt"] {
        if t.field(column).is_err() {
            t.fields.push(column.into());
            t.rows.iter_mut().for_each(|row| row.push(String::new()));
        }
    }
    let at = |f: &str| t.field(f).unwrap();
    let (code, start, end, float) = (at("task_code"), at("early_start_date"), at("early_end_date"), at("total_float_hr_cnt"));
    for row in &mut t.rows {
        let (s, e, f) = match row[code].as_str() { "A1000" => ("2026-11-11 08:00", "2026-11-11 08:00", ""), "A1005" => ("2026-11-11 08:00", "2026-11-11 17:00", "16"), _ => ("2026-11-11 08:00", "2026-11-13 17:00", "0") };
        (row[start], row[end], row[float]) = (s.into(), e.into(), f.into());
    }
    let s = Session::new(imported(&serialize(x))).unwrap();
    assert!(s.state().file_dates_v1.is_some(), "the file's own dates are on the screen");
    let preview = s.preview_schedule_in_memory(None).unwrap();
    let moves = preview.moves().unwrap();
    assert_eq!((moves.finish.1.as_str(), moves.later, moves.earlier), ("2026-11-13 17:00", 0, 0), "{:?}", moves.rows);
    assert!(moves.rows.is_empty(), "nothing moved: {:?}", moves.rows);
}

#[test]
fn the_usage_views_of_an_imported_project_read_its_files_resources_and_assignments() {
    let s = Session::new(imported(&source_with_resources())).unwrap();
    assert!(!sam_commands::resource_copy::typed_in_place(s.document()), "not adopted");
    let mut request = sam_domain::usage_grid::Request::new(sam_domain::usage_grid::Timescale::Week);
    let grid = sam_commands::usage_grid::report(s.document(), &request).expect("the usage spreadsheet");
    let text = serde_json::to_string(&grid).unwrap();
    assert!(text.contains("RES1"), "the file's resource has a row: {text}");
    request = sam_domain::usage_grid::Request::new(sam_domain::usage_grid::Timescale::Week);
    let _ = request;
    assert_eq!(sam_commands::resource_usage(s.document()).expect("resource usage").resources.len(), 2, "both file resources, assigned or not");
}

/// A file with a notebook topic and a Text field on A1000.
fn source_with_notes_and_fields() -> Vec<u8> {
    let d = sam_commands::new_document("RET-3", "Retained notes case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":hours}));
    }
    run(&mut s, json!({"command":"save_note","replace":false,"note":{"activity_id":"A1000","topic_id":"SITE","topic":"Site","text":"Check the slab first"}}));
    run(&mut s, json!({"command":"save_activity_text_field","id":"CAPNOTE","name":"Capture note","replace":false}));
    run(&mut s, json!({"command":"set_activity_field_text","activity_id":"A1000","field_id":"CAPNOTE","text":"first note","replace":false}));
    unscheduled(sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes)
}

#[test]
fn notes_and_text_fields_of_an_imported_project_are_shown_and_edited_through_the_file() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source_with_notes_and_fields();
    let (memo_before, type_before, value_before) = (table_rows(&bytes, "TASKMEMO"), table_rows(&bytes, "UDFTYPE"), table_rows(&bytes, "UDFVALUE"));
    assert_eq!((memo_before.len(), type_before.len(), value_before.len()), (1, 1, 1));
    let mut s = Session::new(imported(&bytes)).unwrap();
    // Shown at once, without adopting: the file's Text field and its value.
    let (definitions, values) = sam_commands::activity_custom_fields(s.document()).unwrap();
    assert_eq!((definitions.len(), values.len()), (1, 1));
    // A new field and value, a new note on the other activity and an edit of the file's own note adopt first.
    run(&mut s, json!({"command":"save_activity_text_field","id":"ES-NOTE","name":"Endsuite note","replace":false}));
    run(&mut s, json!({"command":"set_activity_field_text","activity_id":"A1010","field_id":"ES-NOTE","text":"checked","replace":false}));
    run(&mut s, json!({"command":"save_note","replace":false,"note":{"activity_id":"A1010","topic_id":"SITE","topic":"Site","text":"Other"}}));
    let own = s.document().activity_notes.iter().find(|n| n["activity_id"] == "A1000").cloned().expect("the file's note is typed once an edit adopted the file");
    run(&mut s, json!({"command":"save_note","replace":true,"note":{"activity_id":"A1000","topic_id":own["topic_id"],"topic":own["topic"],"text":"Check the formwork first"}}));
    let (definitions, values) = sam_commands::activity_custom_fields(s.document()).unwrap();
    assert_eq!((definitions.len(), values.len()), (2, 2));
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    let prefix = |after: Vec<Vec<String>>, before: &Vec<Vec<String>>| after.iter().any(|r| r[..before[0].len()] == before[0][..]);
    assert_eq!(table_rows(&out, "UDFTYPE").len(), 2);
    assert!(prefix(table_rows(&out, "UDFTYPE"), &type_before), "the file's own field is as it was");
    assert_eq!(table_rows(&out, "UDFVALUE").len(), 2);
    assert!(prefix(table_rows(&out, "UDFVALUE"), &value_before), "the file's own value is as it was");
    let memos = table_rows(&out, "TASKMEMO");
    assert_eq!(memos.len(), 2, "one new note");
    let text = |rows: &Vec<Vec<String>>| rows.iter().map(|r| r.join("|")).collect::<Vec<_>>().join("\n");
    assert!(text(&memos).contains("formwork"), "the edited note is written in the file's row: {}", text(&memos));
    assert!(!text(&memos).contains("slab"), "the file's old text is gone");
    assert_eq!(memos[0][0], memo_before[0][0], "the file's own row keeps its id");
}

#[test]
fn the_steps_of_an_imported_project_are_shown_and_a_step_edit_is_written_in_the_files_own_row() {
    sam_commands::resource_copy::install_baseline_typer();
    let d = sam_commands::new_document("RET-4", "Retained steps case", "2026-11-09 08:00").unwrap();
    let mut native = Session::new(d).unwrap();
    run(&mut native, json!({"command":"upsert_activity","previous_id":null,"id":"A1000","name":"Task","wbs":"ROOT","duration_hours":16}));
    for (id, weight, done) in [("S1", 3, true), ("S2", 1, false)] {
        run(&mut native, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_weighted_step_v1","activity_id":"A1000","id":id,"name":format!("Step {id}"),"weight":weight,"completed":done}}}));
    }
    let bytes = unscheduled(sam_exchange::project_export::export(native.document(), "2026-11-07", "USD").unwrap().bytes);
    let before = table_rows(&bytes, "TASKPROC");
    assert_eq!(before.len(), 2);
    let mut s = Session::new(imported(&bytes)).unwrap();
    // Shown at once: the weights and the completed step give 75 percent.
    let shown = sam_commands::resource_copy::view_document(s.document());
    let report = sam_domain::activity_details::report(&shown).unwrap();
    assert_eq!(report.steps[0].percent_basis_points, Some(7500));
    // Completing the second step adopts the file's steps and changes that step's own row only.
    run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":true,"record":{"kind":"sam_weighted_step_v1","activity_id":"A1000","id":"P2","name":"Step S2","weight":1,"completed":true}}}));
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    let after = table_rows(&out, "TASKPROC");
    assert_eq!(after.len(), 2, "the file's rows are edited in place");
    let x = XerDocument::parse(out, TextEncoding::Windows1252).unwrap();
    let t = x.table("TASKPROC").unwrap();
    let flag = t.field("complete_flag").unwrap();
    assert_eq!(t.rows[0][flag], "Y");
    assert_eq!(t.rows[1][flag], "Y", "the second step is now complete");
    assert_eq!(t.rows[0][..before[0].len()], before[0][..], "the first step is as the file had it");
}

/// A file with an activity code type (two values, one assigned), a project code and a project field.
fn source_with_codes_and_fields() -> Vec<u8> {
    let d = sam_commands::new_document("RET-5", "Retained codes case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":hours}));
    }
    run(&mut s, json!({"command":"save_activity_code_definition","id":"ZONE","name":"Zone","max_length":8,"replace":false}));
    for (id, name) in [("N", "North"), ("S", "South")] {
        run(&mut s, json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":id,"name":name,"description":""},"replace":false}));
    }
    run(&mut s, json!({"command":"assign_activity_code","activity_id":"A1000","code_id":"ZONE","value_id":"N","replace":false}));
    structure_and_fields(&mut s, "P1", "Design", "P-1");
    unscheduled(sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes)
}

/// Project code type PC with value `value` assigned to the project, and project field PF holding `text`.
fn structure_and_fields(s: &mut Session, value: &str, name: &str, text: &str) {
    use sam_commands::structure_codes::Change as C;
    use sam_domain::structure_codes::Subject;
    let project = s.document().input.project.id.clone();
    let code_value = |id: &str, name: &str| serde_json::from_value(json!({"id":id,"name":name,"description":""})).unwrap();
    s.allow_direct_family_editing();
    s.execute(sam_commands::Command::EditStructureCodes { changes: vec![
        C::SaveCodeType { subject: Subject::Project, id: "PC".into(), name: "Phase".into(), max_length: 8, replace: false, secure: None },
        C::SaveCodeValue { subject: Subject::Project, code_id: "PC".into(), value: code_value(value, name), replace: false },
        C::AssignCode { subject: Subject::Project, subject_id: project.clone(), code_id: "PC".into(), value_id: value.into(), replace: false },
    ] }).unwrap();
    use sam_commands::subject_udf::Change as U;
    let revision = s.revision();
    s.execute(sam_commands::Command::EditSubjectUdfs { changes: vec![
        U::SaveField { subject: sam_domain::subject_udf::Subject::Project, id: "PF".into(), name: "Reference".into(), data_type: sam_domain::subject_udf::DataType::Text, replace: false },
        U::SetValue { subject: sam_domain::subject_udf::Subject::Project, subject_id: project, field_id: "PF".into(), value: text.into(), replace: false },
    ], revision }).unwrap();
}

#[test]
fn activity_codes_of_an_imported_project_are_shown_and_a_new_assignment_is_written_beside_the_files_rows() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source_with_codes_and_fields();
    let (types, values, links) = (table_rows(&bytes, "ACTVTYPE"), table_rows(&bytes, "ACTVCODE"), table_rows(&bytes, "TASKACTV"));
    assert_eq!((types.len(), values.len(), links.len()), (1, 2, 1));
    let mut s = Session::new(imported(&bytes)).unwrap();
    // Shown at once without adopting: the file's code type with its two values and the one assignment.
    let shown = sam_commands::activity_code_directory(s.document()).unwrap();
    assert_eq!((shown.len(), shown[0].values.len()), (1, 2));
    assert_eq!(sam_commands::activity_code_assignments(s.document()).unwrap().len(), 1);
    // A second assignment adopts the file first and adds one row.
    let code = shown[0].id.clone();
    let south = shown[0].values.iter().find(|v| v.name == "South").unwrap().id.clone();
    run(&mut s, json!({"command":"assign_activity_code","activity_id":"A1010","code_id":code,"value_id":south,"replace":false}));
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    assert_eq!(table_rows(&out, "ACTVTYPE"), types, "the file's code type is as it was");
    assert_eq!(table_rows(&out, "ACTVCODE"), values, "the file's values are as they were");
    let after = table_rows(&out, "TASKACTV");
    assert_eq!(after.len(), 2, "one new assignment row");
    assert!(after.iter().any(|r| r[..links[0].len()] == links[0][..]), "the file's own assignment is as it was");
}

#[test]
fn project_codes_and_fields_of_an_imported_project_are_shown_and_edited_beside_the_files_rows() {
    sam_commands::resource_copy::install_baseline_typer();
    use sam_commands::structure_codes::Change as C;
    use sam_domain::structure_codes::Subject;
    let bytes = source_with_codes_and_fields();
    let (cat_values, project_codes) = (table_rows(&bytes, "PCATVAL"), table_rows(&bytes, "PROJPCAT"));
    let (field_types, field_values) = (table_rows(&bytes, "UDFTYPE"), table_rows(&bytes, "UDFVALUE"));
    assert_eq!((cat_values.len(), project_codes.len()), (1, 1));
    let mut s = Session::new(imported(&bytes)).unwrap();
    let project = s.document().input.project.id.clone();
    // Shown at once: the file's project field and its value, and its project code.
    let shown = sam_commands::subject_udf::report(&s).unwrap();
    assert!(shown.to_string().contains("P-1"), "the file's project field value is shown: {shown}");
    let shown = sam_commands::structure_codes::report(&s).unwrap();
    assert!(shown.to_string().contains("Design"), "the file's project code is shown: {shown}");
    // The code type keeps the ID its name gives it when the file is read, not the ID the writing session chose.
    let pc = shown["code_types"].as_array().unwrap().iter().find(|t| t["subject"] == "project").expect("the file's project code type")["id"].as_str().unwrap().to_owned();
    // A new value assigned in place of the file's, and a new project field with a value, adopt the file first.
    let code_value = serde_json::from_value(json!({"id":"P2","name":"Build","description":""})).unwrap();
    s.allow_direct_family_editing();
    s.execute(sam_commands::Command::EditStructureCodes { changes: vec![
        C::SaveCodeValue { subject: Subject::Project, code_id: pc.clone(), value: code_value, replace: false },
        C::AssignCode { subject: Subject::Project, subject_id: project.clone(), code_id: pc.clone(), value_id: "P2".into(), replace: true },
    ] }).unwrap();
    use sam_commands::subject_udf::Change as U;
    let revision = s.revision();
    s.execute(sam_commands::Command::EditSubjectUdfs { changes: vec![
        U::SaveField { subject: sam_domain::subject_udf::Subject::Project, id: "PF2".into(), name: "Second".into(), data_type: sam_domain::subject_udf::DataType::Text, replace: false },
        U::SetValue { subject: sam_domain::subject_udf::Subject::Project, subject_id: project.clone(), field_id: "PF2".into(), value: "next".into(), replace: false },
    ], revision }).unwrap();
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    assert_eq!(table_rows(&out, "PCATVAL").len(), 2, "one new value");
    let assigned = table_rows(&out, "PROJPCAT");
    assert_eq!(assigned.len(), 1, "the file's row is changed in place");
    assert_ne!(assigned[0], project_codes[0], "the project now holds the other value");
    assert_eq!(table_rows(&out, "UDFTYPE").len(), 2);
    assert!(table_rows(&out, "UDFTYPE").iter().any(|r| r[..field_types[0].len()] == field_types[0][..]), "the file's own field is as it was");
    assert_eq!(table_rows(&out, "UDFVALUE").len(), 2);
    assert!(table_rows(&out, "UDFVALUE").iter().any(|r| r[..field_values[0].len()] == field_values[0][..]), "the file's own value is as it was");
    let revision = s.revision();
    s.execute(sam_commands::Command::EditSubjectUdfs { changes: vec![
        U::SetValue { subject: sam_domain::subject_udf::Subject::Project, subject_id: project, field_id: format!("UDF{}", field_types[0][0]), value: "other".into(), replace: true },
    ], revision }).unwrap();
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    let values = table_rows(&out, "UDFVALUE");
    assert_eq!(values.len(), 2, "the file's value is changed in place, not added");
    assert!(values.iter().any(|r| r.iter().any(|c| c == "other")) && !values.iter().any(|r| r.iter().any(|c| c == "P-1")));
}

/// The text of `bytes` with one more table at the end.
fn with_table(bytes: &[u8], name: &str, fields: &[&str], rows: &[Vec<String>]) -> Vec<u8> {
    let mut table = format!("%T\t{name}\r\n%F\t{}\r\n", fields.join("\t"));
    for row in rows {
        table += &format!("%R\t{}\r\n", row.join("\t"));
    }
    String::from_utf8(bytes.to_vec()).unwrap().replace("%E\r\n", &format!("{table}%E\r\n")).into_bytes()
}

/// The `want` cell of the `table` row whose `key` cell is `value`.
fn cell_where(bytes: &[u8], table: &str, key: &str, value: &str, want: &str) -> String {
    let x = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap();
    let t = x.table(table).unwrap();
    let (k, w) = (t.field(key).unwrap(), t.field(want).unwrap());
    t.rows.iter().find(|r| r[k] == value).unwrap_or_else(|| panic!("{table} row {key}={value}"))[w].clone()
}

#[test]
fn global_and_eps_activity_codes_of_an_imported_project_are_typed_and_edited_beside_the_files_rows() {
    sam_commands::resource_copy::install_baseline_typer();
    let mut x = XerDocument::parse(source_with_codes_and_fields(), TextEncoding::Windows1252).unwrap();
    {
        let t = x.tables.iter_mut().find(|t| t.name == "ACTVTYPE").unwrap();
        let (scope, owner) = (t.field("actv_code_type_scope").unwrap(), t.field("proj_id").unwrap());
        t.rows[0][scope] = "AS_Global".into();
        t.rows[0][owner] = String::new();
    }
    let bytes = serialize(x);
    let (types, values, links) = (table_rows(&bytes, "ACTVTYPE"), table_rows(&bytes, "ACTVCODE"), table_rows(&bytes, "TASKACTV"));
    let mut s = Session::new(imported(&bytes)).unwrap();
    let shown = sam_commands::activity_code_directory(s.document()).unwrap();
    assert_eq!((shown.len(), shown[0].values.len()), (1, 2), "the file's Global type is shown with its values");
    assert!(matches!(shown[0].scope, Some(sam_domain::global_dictionaries::CodeScope::Global)));
    let (code, south) = (shown[0].id.clone(), shown[0].values.iter().find(|v| v.name == "South").unwrap().id.clone());
    run(&mut s, json!({"command":"assign_activity_code","activity_id":"A1010","code_id":code,"value_id":south,"replace":false}));
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    assert_eq!(table_rows(&out, "ACTVTYPE"), types, "the Global type is as the file had it");
    assert_eq!(table_rows(&out, "ACTVCODE"), values);
    let after = table_rows(&out, "TASKACTV");
    assert_eq!(after.len(), 2);
    assert!(after.iter().any(|r| r[..links[0].len()] == links[0][..]));
}

#[test]
fn resource_and_role_codes_of_an_imported_project_are_typed_and_edited_beside_the_files_rows() {
    sam_commands::resource_copy::install_baseline_typer();
    use sam_commands::structure_codes::Change as C;
    use sam_domain::structure_codes::Subject;
    let plain = source_with_resources();
    let (res1, res2) = (cell_where(&plain, "RSRC", "rsrc_short_name", "RES1", "rsrc_id"), cell_where(&plain, "RSRC", "rsrc_short_name", "RES2", "rsrc_id"));
    let bytes = with_table(&plain, "RCATTYPE", &["rsrc_catg_type_id", "rsrc_catg_short_len", "rsrc_catg_type", "seq_num", "super_flag"], &[vec!["7001".into(), "8".into(), "Region".into(), "0".into(), "N".into()]]);
    let bytes = with_table(&bytes, "RCATVAL", &["rsrc_catg_id", "rsrc_catg_type_id", "rsrc_catg_short_name", "rsrc_catg_name", "parent_rsrc_catg_id", "seq_num"],
        &[vec!["7101".into(), "7001".into(), "North".into(), "North".into(), String::new(), "0".into()], vec!["7102".into(), "7001".into(), "South".into(), "South".into(), String::new(), "1".into()]]);
    let bytes = with_table(&bytes, "RSRCRCAT", &["rsrc_id", "rsrc_catg_type_id", "rsrc_catg_id"], &[vec![res1.clone(), "7001".into(), "7101".into()]]);
    let (cat_types, cat_values, assigned) = (table_rows(&bytes, "RCATTYPE"), table_rows(&bytes, "RCATVAL"), table_rows(&bytes, "RSRCRCAT"));
    let mut s = Session::new(imported(&bytes)).unwrap();
    let shown = sam_commands::structure_codes::report(&s).unwrap();
    assert!(shown.to_string().contains("Region") && shown.to_string().contains("North"), "the file's resource code is shown: {shown}");
    // RES1 moves to South (a changed cell of the file's row) and RES2, which no activity uses, takes North (one new row).
    s.allow_direct_family_editing();
    s.execute(sam_commands::Command::EditStructureCodes { changes: vec![
        C::AssignCode { subject: Subject::Resource, subject_id: "RES1".into(), code_id: "Region".into(), value_id: "South".into(), replace: true },
        C::AssignCode { subject: Subject::Resource, subject_id: "RES2".into(), code_id: "Region".into(), value_id: "North".into(), replace: false },
    ] }).unwrap();
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    assert_eq!(table_rows(&out, "RCATTYPE"), cat_types, "the file's code type is as it was");
    assert_eq!(table_rows(&out, "RCATVAL"), cat_values, "the file's values are as they were");
    let rows = table_rows(&out, "RSRCRCAT");
    assert_eq!(rows.len(), 2, "RES1's row is changed in place and RES2 has one new row");
    assert_eq!(cell_where(&out, "RSRCRCAT", "rsrc_id", &res1, "rsrc_catg_id"), "7102");
    assert_eq!(cell_where(&out, "RSRCRCAT", "rsrc_id", &res2, "rsrc_catg_id"), "7101");
    assert_ne!(rows[0], assigned[0]);
}

#[test]
fn resource_fields_of_an_imported_project_are_typed_and_a_value_the_file_holds_is_changed_in_its_row() {
    sam_commands::resource_copy::install_baseline_typer();
    use sam_commands::subject_udf::Change as U;
    use sam_domain::subject_udf::Subject;
    let plain = source_with_resources();
    let res1 = cell_where(&plain, "RSRC", "rsrc_short_name", "RES1", "rsrc_id");
    let bytes = with_table(&plain, "UDFTYPE", &["udf_type_id", "table_name", "udf_type_name", "udf_type_label", "logical_data_type", "super_flag"], &[vec!["9001".into(), "RSRC".into(), "user_field_9001".into(), "Badge".into(), "FT_TEXT".into(), "N".into()]]);
    let bytes = with_table(&bytes, "UDFVALUE", &["udf_type_id", "fk_id", "proj_id", "udf_date", "udf_number", "udf_text"], &[vec!["9001".into(), res1, String::new(), String::new(), String::new(), "B-1".into()]]);
    let types = table_rows(&bytes, "UDFTYPE");
    let mut s = Session::new(imported(&bytes)).unwrap();
    let shown = sam_commands::subject_udf::report(&s).unwrap();
    assert!(shown.to_string().contains("Badge") && shown.to_string().contains("B-1"), "the file's resource field is shown: {shown}");
    let revision = s.revision();
    s.execute(sam_commands::Command::EditSubjectUdfs { changes: vec![
        U::SetValue { subject: Subject::Resource, subject_id: "RES1".into(), field_id: "UDF9001".into(), value: "B-2".into(), replace: true },
        U::SetValue { subject: Subject::Resource, subject_id: "RES2".into(), field_id: "UDF9001".into(), value: "B-3".into(), replace: false },
    ], revision }).unwrap();
    let out = sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes;
    assert_eq!(table_rows(&out, "UDFTYPE"), types, "the file's field is as it was");
    let values = table_rows(&out, "UDFVALUE");
    assert_eq!(values.len(), 2, "RES1's value is changed in place and RES2 has one new row");
    assert!(values.iter().any(|r| r.iter().any(|c| c == "B-2")) && values.iter().any(|r| r.iter().any(|c| c == "B-3")));
    assert!(!values.iter().any(|r| r.iter().any(|c| c == "B-1")));
}

#[test]
fn a_note_edit_keeps_resource_codes_role_codes_and_resource_fields_byte_for_byte() {
    sam_commands::resource_copy::install_baseline_typer();
    let d = sam_commands::new_document("RET-9", "Retained baseline case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":hours}));
    }
    for id in ["RES1", "RES2"] {
        run(&mut s, json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}));
        run(&mut s, json!({"command":"set_resource_price","resource_id":id,"price":{"currency":"USD","amount":"50"}}));
    }
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A1000","resource_id":"RES1","planned_units_hours":"16","remaining_units_hours":"16"}));
    let role = sam_domain::resource_details::Edit::Save {
        record: sam_domain::resource_details::Record::Role { id: "WELD".into(), name: "Welder".into(), parent_id: None },
        replace: false,
    };
    run(&mut s, json!({"command":"edit_resource_details","edit":serde_json::to_value(&role).unwrap()}));
    run(&mut s, json!({"command":"assign_role","activity_id":"A1010","role_id":"WELD","planned_units_hours":"8","remaining_units_hours":"8"}));
    let plain = unscheduled(sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes);
    let res1 = cell_where(&plain, "RSRC", "rsrc_short_name", "RES1", "rsrc_id");
    let weld = cell_where(&plain, "ROLES", "role_short_name", "WELD", "role_id");
    let s_ = |v: &str| v.to_string();
    let bytes = with_table(&plain, "RCATTYPE", &["rsrc_catg_type_id", "rsrc_catg_short_len", "rsrc_catg_type", "seq_num", "super_flag"], &[vec![s_("7001"), s_("8"), s_("Region"), s_("0"), s_("N")]]);
    let bytes = with_table(&bytes, "RCATVAL", &["rsrc_catg_id", "rsrc_catg_type_id", "rsrc_catg_short_name", "rsrc_catg_name", "parent_rsrc_catg_id", "seq_num"], &[vec![s_("7101"), s_("7001"), s_("North"), s_("North"), String::new(), s_("0")]]);
    let bytes = with_table(&bytes, "RSRCRCAT", &["rsrc_id", "rsrc_catg_type_id", "rsrc_catg_id"], &[vec![res1.clone(), s_("7001"), s_("7101")]]);
    let bytes = with_table(&bytes, "ROLECATTYPE", &["role_catg_type_id", "role_catg_short_len", "role_catg_type", "seq_num", "super_flag"], &[vec![s_("8001"), s_("8"), s_("Trade"), s_("0"), s_("N")]]);
    let bytes = with_table(&bytes, "ROLECATVAL", &["role_catg_id", "role_catg_type_id", "role_catg_short_name", "role_catg_name", "parent_role_catg_id", "seq_num"], &[vec![s_("8101"), s_("8001"), s_("Site"), s_("Site"), String::new(), s_("0")]]);
    let bytes = with_table(&bytes, "ROLERCAT", &["role_id", "role_catg_type_id", "role_catg_id"], &[vec![weld, s_("8001"), s_("8101")]]);
    let bytes = with_table(&bytes, "UDFTYPE", &["udf_type_id", "table_name", "udf_type_name", "udf_type_label", "logical_data_type", "super_flag"], &[vec![s_("9001"), s_("RSRC"), s_("user_field_9001"), s_("Badge"), s_("FT_TEXT"), s_("N")]]);
    let bytes = with_table(&bytes, "UDFVALUE", &["udf_type_id", "fk_id", "proj_id", "udf_date", "udf_number", "udf_text"], &[vec![s_("9001"), res1, String::new(), String::new(), String::new(), s_("B-1")]]);
    let tables = ["RSRC", "ROLES", "TASKRSRC", "RCATTYPE", "RCATVAL", "RSRCRCAT", "ROLECATTYPE", "ROLECATVAL", "ROLERCAT", "UDFTYPE", "UDFVALUE"];
    let before: Vec<_> = tables.iter().map(|t| table_rows(&bytes, t)).collect();
    let mut p = Session::new(imported(&bytes)).unwrap();
    // A note edit types the families without the resources.
    run(&mut p, json!({"command":"save_note","replace":false,"note":{"activity_id":"A1000","topic_id":"SITE","topic":"Site","text":"Check the slab first"}}));
    let out = sam_exchange::source_schedule::export(p.document(), None).unwrap().bytes;
    for (table, rows) in tables.iter().zip(&before) {
        assert_eq!(&table_rows(&out, table), rows, "{table} is as the file had it after a note edit");
    }
}

#[test]
fn an_imported_project_summarizes_the_units_and_costs_of_its_files_assignments() {
    // The Summary tab reads the assignments and resources the file holds, as the Resource Assignments window does,
    // while SAM has not typed them: the same figures a native project with the same assignment shows (USD 50 x 16 h).
    let bytes = source_with_resources();
    let s = Session::new(imported(&bytes)).unwrap();
    assert!(s.document().resource_directory.is_empty(), "the document itself is not typed");
    let summary = sam_commands::activity_summary::activity_summary(&s, "A1000").unwrap();
    let labor = summary.units.iter().find(|r| r.label == "Labor (h)").unwrap();
    assert_eq!((labor.budgeted.as_deref(), labor.remaining.as_deref()), (Some("16"), Some("16")), "{:?}", summary.notes);
    assert!(!summary.notes.iter().any(|n| n.starts_with("Costs unavailable")), "{:?}", summary.notes);
    let resources = summary.cost.iter().find(|r| r.label == "Resources").expect("a Resources cost row");
    assert_eq!(resources.budgeted.as_deref(), Some("USD 800"));
    assert_eq!(resources.remaining.as_deref(), Some("USD 800"));
    // The cost review the Budget and cost columns read has the same line.
    let report = sam_commands::cost_network::report(&s).unwrap();
    let line = report.lines.iter().find(|l| l.source == "resource:A1000:RES1").expect("the file's assignment as a cost line");
    assert_eq!(line.planned.as_ref().map(|m| m.amount.as_str()), Some("800"));
    // The task without an assignment has none.
    let idle = sam_commands::activity_summary::activity_summary(&s, "A1010").unwrap();
    assert_eq!(idle.units.iter().find(|r| r.label == "Labor (h)").unwrap().budgeted.as_deref(), Some("0"));
}

#[test]
fn an_imported_project_reports_earned_cost_on_the_assignments_of_its_file() {
    // Earned cost reads the file's assignments on the project and on its frozen baseline, as the Summary tab does,
    // instead of refusing a project whose source is a retained file.
    let bytes = source_with_resources();
    let mut s = Session::new(imported(&bytes)).unwrap();
    let dir = std::env::temp_dir().join(format!("sam-ev-imported-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&dir);
    let mut store = sam_storage::Workspace::create(&dir).unwrap();
    s.save(&mut store).unwrap();
    let baseline_id = s.capture_baseline("Frozen budget").unwrap();
    s.save(&mut store).unwrap();
    let request: sam_domain::earned_value::EarnedValueRequest = serde_json::from_value(json!({
        "baseline_id": baseline_id, "expected_revision": s.revision(), "data_date": s.document().input.project.data_date,
        "performance": [{"activity_id": "A1000", "percent": "25"}]
    })).unwrap();
    let report = s.earned_value(&request).unwrap();
    let row = report.rows.iter().find(|r| r.activity_id == "A1000").expect("A1000");
    assert_eq!(row.budget.as_ref().map(|m| m.amount.as_str()), Some("800"), "{:?}", row.notices);
    // Planned value reads the same file assignments for the budget.
    let planned: sam_domain::planned_value::PlannedValueRequest = serde_json::from_value(json!({
        "baseline_id": request.baseline_id, "expected_revision": s.revision(), "data_date": s.document().input.project.data_date
    })).unwrap();
    let planned = s.planned_value(&planned).unwrap();
    let prow = planned.rows.iter().find(|r| r.activity_id == "A1000").expect("A1000");
    assert_eq!(prow.budget.as_ref().map(|m| m.amount.as_str()), Some("800"), "{:?}", prow.notices);
    let _ = std::fs::remove_file(&dir);
}

#[test]
fn the_baseline_fields_of_an_imported_project_read_its_files_costs() {
    use sam_commands::{baseline_network, lan::ProjectRevision};
    let bytes = source_with_resources();
    let s = Session::new(imported(&bytes)).unwrap();
    let (preview, _) = baseline_network::preview(
        ProjectRevision { revision: 1, state: s.state().clone() },
        &baseline_network::Request {
            expected_revision: 1,
            changes: vec![
                baseline_network::Change::Capture { name: "Imported baseline".into() },
                baseline_network::Change::Assign { slot: sam_domain::baselines::BaselineSlot::Project, selection: baseline_network::Selection::Captured },
            ],
        },
).unwrap();
    let s = Session::from_persisted_state(preview.project.state, 2).unwrap();
    let report = s.baseline_fields(sam_domain::baselines::BaselineSlot::Project, None).unwrap();
    assert!(!report.notices.iter().any(|n| n.starts_with("Current costs unavailable") || n.starts_with("Baseline costs unavailable")), "{:?}", report.notices);
}

#[test]
fn compare_baseline_reads_an_imported_projects_planned_labor_from_its_file() {
    use sam_commands::{baseline_network, lan::ProjectRevision};
    let bytes = source_with_resources();
    let s = Session::new(imported(&bytes)).unwrap();
    let (preview, _) = baseline_network::preview(
        ProjectRevision { revision: 1, state: s.state().clone() },
        &baseline_network::Request {
            expected_revision: 1,
            changes: vec![
                baseline_network::Change::Capture { name: "Imported baseline".into() },
                baseline_network::Change::Assign { slot: sam_domain::baselines::BaselineSlot::Project, selection: baseline_network::Selection::Captured },
            ],
        },
).unwrap();
    let s = Session::from_persisted_state(preview.project.state, 2).unwrap();
    let comparison = s.compare_baseline(sam_domain::baselines::BaselineSlot::Project).unwrap();
    let row = comparison.rows.iter().find(|r| r.activity_id == "A1000").expect("A1000");
    let labor = row.current_planned_labor.as_ref().expect("planned labor of the file's assignment");
    assert_eq!(labor.units_hours.as_deref(), Some("16"), "{:?}", labor.units_unavailable);
}

#[test]
fn the_controls_report_of_an_imported_project_reads_its_files_units() {
    use sam_commands::{baseline_network, lan::ProjectRevision};
    let bytes = source_with_resources();
    let s = Session::new(imported(&bytes)).unwrap();
    let (preview, _) = baseline_network::preview(
        ProjectRevision { revision: 1, state: s.state().clone() },
        &baseline_network::Request {
            expected_revision: 1,
            changes: vec![
                baseline_network::Change::Capture { name: "Imported baseline".into() },
                baseline_network::Change::Assign { slot: sam_domain::baselines::BaselineSlot::Project, selection: baseline_network::Selection::Captured },
            ],
        },
).unwrap();
    let s = Session::from_persisted_state(preview.project.state, 2).unwrap();
    let report = sam_commands::controls_network::report(&s, sam_domain::baselines::BaselineSlot::Project).unwrap();
    let row = report["baseline"]["activities"].as_array().expect("activity rows").iter().find(|r| r["activity_id"] == "A1000").expect("A1000");
    let current = &row["values"]["current"];
    assert!(current.is_object(), "{row}");
    assert!(current["units_unavailable"].is_null(), "{}", current["units_unavailable"]);
    assert_eq!(current["hour_units"]["labor_hours"]["planned"], "16");
}

#[test]
fn schedule_comparison_sides_of_an_imported_project_hold_the_assignments_of_its_file() {
    use sam_commands::schedule_comparison::{SideRef, side};
    let bytes = source_with_resources();
    let s = Session::new(imported(&bytes)).unwrap();
    assert!(s.document().input.activities.iter().all(|a| a.resources.is_empty()), "the document itself is not typed");
    let shown = side(&s, &SideRef::Project { project_id: s.document().input.project.id.clone() }).unwrap();
    let a = shown.document.input.activities.iter().find(|a| a.id == "A1000").unwrap();
    assert_eq!(a.resources.len(), 1, "the Resource Assignments data type compares the file's assignment");
}

#[test]
fn the_baseline_fields_of_an_imported_project_read_its_files_units() {
    use sam_commands::{baseline_fields::{Cell, Subject}, baseline_network, lan::ProjectRevision};
    let bytes = source_with_resources();
    let s = Session::new(imported(&bytes)).unwrap();
    let (preview, _) = baseline_network::preview(
        ProjectRevision { revision: 1, state: s.state().clone() },
        &baseline_network::Request {
            expected_revision: 1,
            changes: vec![
                baseline_network::Change::Capture { name: "Imported baseline".into() },
                baseline_network::Change::Assign { slot: sam_domain::baselines::BaselineSlot::Project, selection: baseline_network::Selection::Captured },
            ],
        },
).unwrap();
    let s = Session::from_persisted_state(preview.project.state, 2).unwrap();
    let report = s.baseline_fields(sam_domain::baselines::BaselineSlot::Project, None).unwrap();
    assert!(!report.notices.iter().any(|n| n.starts_with("Imported, malformed")), "{:?}", report.notices);
    let row = report.rows.iter().find(|r| r.subject == Subject::Assignment && r.activity_id.as_deref() == Some("A1000") && r.id == "RES1").expect("the file's assignment row");
    assert!(row.current.is_some(), "the assignment is on the current side");
    // The resource rows (Max Units/Time, shift) are the file's resources too.
    assert!(report.rows.iter().any(|r| r.subject == Subject::Resource && r.id == "RES1"), "the file's resource has a row");
    let _ = Cell::Boolean(true);
}
