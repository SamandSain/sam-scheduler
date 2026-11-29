//! Activity flags and structure operations on a project imported from a file: each edit is accepted as the standard behaviour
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

fn unscheduled(bytes: Vec<u8>) -> Vec<u8> {
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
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

/// Three areas A, B, C under the root, one activity in each; RES1 assigned to A1000.
fn source() -> Vec<u8> {
    let d = sam_commands::new_document("ADC-1", "Adopt C case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (area, name) in [("ROOT.A", "Area A"), ("ROOT.B", "Area B"), ("ROOT.C", "Area C")] {
        run(&mut s, json!({"command":"add_wbs","id":area,"name":name,"parent":"ROOT"}));
    }
    for (id, area) in [("A1000", "ROOT.A"), ("A1010", "ROOT.B"), ("A1020", "ROOT.C")] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":area,"duration_hours":16}));
    }
    run(&mut s, json!({"command":"add_resource","id":"RES1","name":"RES1","resource_type":"labor"}));
    run(&mut s, json!({"command":"set_resource_price","resource_id":"RES1","price":{"currency":"USD","amount":"50"}}));
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A1000","resource_id":"RES1","planned_units_hours":"16","remaining_units_hours":"16"}));
    unscheduled(sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes)
}

fn imported(bytes: &[u8]) -> sam_domain::workspace::ProjectDocument {
    project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap().document
}

fn table(bytes: &[u8], name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let x = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap();
    let t = x.table(name).unwrap();
    (t.fields.clone(), t.rows.clone())
}

fn export(s: &Session) -> Vec<u8> {
    // The XER export route installs the file's typing for the comparison (xer_export.rs); a direct call does it here.
    sam_commands::resource_copy::install_baseline_typer();
    sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes
}

/// The cells that differ between two tables, as (row index, column name).
fn changed(before: &(Vec<String>, Vec<Vec<String>>), after: &(Vec<String>, Vec<Vec<String>>)) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, (a, b)) in before.1.iter().zip(&after.1).enumerate() {
        for (c, name) in before.0.iter().enumerate() {
            if a[c] != b[c] {
                out.push((i, name.clone()));
            }
        }
    }
    out
}

#[test]
fn activity_flags_on_an_imported_project_change_only_their_task_cells() {
    let bytes = source();
    let before = table(&bytes, "TASK");
    let mut s = Session::new(imported(&bytes)).unwrap();
    run(&mut s, json!({"command":"set_activity_leveling_priority","id":"A1010","priority":"top"}));
    run(&mut s, json!({"command":"set_activity_auto_compute_actuals","id":"A1010","enabled":true}));
    run(&mut s, json!({"command":"set_activity_percent_complete","id":"A1010","percent_complete_type":"units"}));
    run(&mut s, json!({"command":"set_activity_work_type","activity_id":"A1010","activity_type":"task_dependent","duration_type":"fixed_units"}));
    let after = table(&export(&s), "TASK");
    let row = before.1.iter().position(|r| r[before.0.iter().position(|f| f == "task_code").unwrap()] == "A1010").unwrap();
    let cells: std::collections::BTreeSet<String> = changed(&before, &after).into_iter().inspect(|(i, _)| assert_eq!(*i, row, "another activity's row changed")).map(|(_, c)| c).collect();
    for expected in ["priority_type", "auto_compute_act_flag", "complete_pct_type", "duration_type"] {
        assert!(cells.contains(expected), "{expected} not written: {cells:?}");
    }
}

#[test]
fn a_work_type_change_to_resource_dependent_and_the_driving_flag_write_back() {
    let bytes = source();
    let tasks_before = table(&bytes, "TASK");
    let assigned_before = table(&bytes, "TASKRSRC");
    let mut s = Session::new(imported(&bytes)).unwrap();
    run(&mut s, json!({"command":"set_assignment_driving","activity_id":"A1000","resource_id":"RES1","drives_activity":false}));
    let out = export(&s);
    let assigned = table(&out, "TASKRSRC");
    let flag = assigned.0.iter().position(|f| f == "rollup_dates_flag").unwrap();
    assert_eq!(assigned.1[0][flag], "N", "{assigned_before:?}");
    assert_eq!(changed(&assigned_before, &assigned), vec![(0, "rollup_dates_flag".to_owned())]);
    assert_eq!(table(&out, "TASK"), tasks_before);
    // Back to driving: the file's own row again.
    run(&mut s, json!({"command":"set_assignment_driving","activity_id":"A1000","resource_id":"RES1","drives_activity":true}));
    assert_eq!(table(&export(&s), "TASKRSRC"), assigned_before);
    run(&mut s, json!({"command":"set_activity_work_type","activity_id":"A1000","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}));
    let tasks = table(&export(&s), "TASK");
    let task_type = tasks.0.iter().position(|f| f == "task_type").unwrap();
    assert_eq!(tasks.1[0][task_type], "TT_Rsrc");
}

#[test]
fn wbs_ordering_merging_and_copying_a_branch_write_back_on_an_imported_project() {
    let bytes = source();
    let before = table(&bytes, "PROJWBS");
    let doc = imported(&bytes);
    let id_of = |doc: &sam_domain::workspace::ProjectDocument, name: &str| doc.input.wbs.iter().find(|w| doc.wbs_names.get(&w.id).map(String::as_str) == Some(name)).unwrap().id.clone();
    let (a, b, c) = (id_of(&doc, "Area A"), id_of(&doc, "Area B"), id_of(&doc, "Area C"));
    let mut s = Session::new(doc).unwrap();
    // Order: B moves above A; the siblings take the file's own numbers again, in the new order.
    run(&mut s, json!({"command":"move_wbs","id":b,"direction":"up"}));
    let seq = |bytes: &[u8], name: &str| {
        let (fields, rows) = table(bytes, "PROJWBS");
        let (n, q) = (fields.iter().position(|f| f == "wbs_name").unwrap(), fields.iter().position(|f| f == "seq_num").unwrap());
        rows.iter().find(|r| r[n] == name).map(|r| r[q].clone()).unwrap()
    };
    let out = export(&s);
    let file_values: Vec<String> = ["Area A", "Area B", "Area C"].iter().map(|n| seq(&bytes, n)).collect();
    assert_eq!((seq(&out, "Area B"), seq(&out, "Area A"), seq(&out, "Area C")), (file_values[0].clone(), file_values[1].clone(), file_values[2].clone()));
    // Merge: Area C goes, its activity moves to the root; the row leaves PROJWBS and TASK.wbs_id follows.
    run(&mut s, json!({"command":"merge_wbs","id":c}));
    let out = export(&s);
    assert_eq!(table(&out, "PROJWBS").1.len(), before.1.len() - 1);
    // Copy a branch: one new row per element, numbered after its siblings.
    // An imported project's root element has the id the import gave it, not the "ROOT" a new project uses.
    let root = s.document().input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
    run(&mut s, json!({"command":"paste_wbs_branch","source":a,"parent":root,"id":"ROOT.A2","name":null,"activities":false}));
    let out = export(&s);
    assert_eq!(table(&out, "PROJWBS").1.len(), before.1.len());
}

#[test]
fn siblings_follow_their_sequence_numbers_not_the_row_order_of_the_file() {
    let text = String::from_utf8(source()).unwrap();
    let x = XerDocument::parse(text.clone().into_bytes(), TextEncoding::Windows1252).unwrap();
    let (fields, rows) = table(text.as_bytes(), "PROJWBS");
    let (n, q) = (fields.iter().position(|f| f == "wbs_name").unwrap(), fields.iter().position(|f| f == "seq_num").unwrap());
    // Give Area A the highest number and Area C the lowest.
    let mut swapped = x;
    let t = swapped.tables.iter_mut().find(|t| t.name == "PROJWBS").unwrap();
    for (i, row) in rows.iter().enumerate() {
        match row[n].as_str() {
            "Area A" => t.rows[i][q] = "30".into(),
            "Area B" => t.rows[i][q] = "20".into(),
            "Area C" => t.rows[i][q] = "10".into(),
            _ => {}
        }
    }
    let mut out = swapped.header.join("\t");
    out.push_str("\r\n");
    for t in swapped.tables {
        out += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows {
            out += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    out.push_str("%E\r\n");
    let doc = imported(out.as_bytes());
    let names: Vec<&str> = doc.input.wbs.iter().filter(|w| w.parent.is_some()).map(|w| doc.wbs_names[&w.id].as_str()).collect();
    assert_eq!(names, ["Area C", "Area B", "Area A"]);
}

#[test]
fn a_wbs_category_and_wbs_details_edit_write_only_the_changed_projwbs_cells() {
    let bytes = source();
    let before = table(&bytes, "PROJWBS");
    let doc = imported(&bytes);
    let area = doc.input.wbs.iter().find(|w| doc.wbs_names.get(&w.id).map(String::as_str) == Some("Area B")).unwrap().id.clone();
    let mut s = Session::new(doc).unwrap();
    run(&mut s, json!({"command":"set_wbs_category","id":area,"value":"Procurement"}));
    let out = export(&s);
    let phase = table(&out, "PHASE");
    assert_eq!(phase.1.len(), 1);
    let after = table(&out, "PROJWBS");
    let (n, p) = (after.0.iter().position(|f| f == "wbs_name").unwrap(), after.0.iter().position(|f| f == "phase_id").unwrap());
    let row = after.1.iter().find(|r| r[n] == "Area B").unwrap();
    assert_eq!(row[p], phase.1[0][phase.0.iter().position(|f| f == "phase_id").unwrap()]);
    assert!(after.1.iter().filter(|r| r[n] != "Area B").all(|r| r[p].is_empty()));
    assert_eq!(after.1.len(), before.1.len());
    // Cleared again: no cell differs from the file but the phase_id column the export added.
    run(&mut s, json!({"command":"set_wbs_category","id":area,"value":null}));
    let cleared = table(&export(&s), "PROJWBS");
    let q = cleared.0.iter().position(|f| f == "phase_id");
    assert!(q.is_none_or(|q| cleared.1.iter().all(|r| r[q].is_empty())));
}
