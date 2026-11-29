#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs"));
}
mod test_temp {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs"));
}
use sam_commands::{Command, Session, enterprise_sharing, lan::ProjectRevision, structure_codes, subject_udf};
use sam_domain::{
    structure_codes::{Codes, Subject},
    subject_udf::{Fields, Subject as FieldSubject},
};
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use sam_storage::Workspace;
use serde_json::json;

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// The file as the standard behaviour writes an unscheduled project of database `database`: SAM's calculated columns blanked and the
/// ERMHDR database name set.
fn as_exported_by(bytes: Vec<u8>, database: &str) -> Vec<u8> {
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    while x.header.len() < 9 {
        x.header.push(String::new());
    }
    x.header[6] = database.to_owned();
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

/// The text of `bytes` with one more table at the end.
fn with_table(bytes: &[u8], name: &str, fields: &[&str], rows: &[Vec<String>]) -> Vec<u8> {
    let mut table = format!("%T\t{name}\r\n%F\t{}\r\n", fields.join("\t"));
    for row in rows {
        table += &format!("%R\t{}\r\n", row.join("\t"));
    }
    String::from_utf8(bytes.to_vec()).unwrap().replace("%E\r\n", &format!("{table}%E\r\n")).into_bytes()
}

fn table_rows(bytes: &[u8], name: &str) -> Vec<Vec<String>> {
    let x = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap();
    x.table(name).map(|t| t.rows.clone()).unwrap_or_default()
}

/// The `want` cell of the `table` row whose `key` cell is `value`.
fn cell_where(bytes: &[u8], table: &str, key: &str, value: &str, want: &str) -> String {
    let x = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap();
    let t = x.table(table).unwrap();
    let (k, w) = (t.field(key).unwrap(), t.field(want).unwrap());
    t.rows.iter().find(|r| r[k] == value).unwrap_or_else(|| panic!("{table} row {key}={value}"))[w].clone()
}

/// Project `id` as database `database` exports it: two activities; Labor resources `resources[0]` (assigned to
/// A1000) and `resources[1]`; resource code type Region (7001; values North 7101 and South 7102), `resources[0]`
/// North; resource field Badge (9001), `resources[0]` holding B-1; and the Global activity code Zone (values N and S,
/// A1000 carrying N). Two files of one database hold the same objects by number; a file of another database holds
/// them by short name (its resources here are numbered as the first database numbers other resources, which one
/// database never does, so they must not match by number).
fn source(id: &str, database: &str, resources: [&str; 2]) -> Vec<u8> {
    let d = sam_commands::new_document(id, &format!("Shared case {id}"), "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (activity, hours) in [("A1000", 16), ("A1010", 24)] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":format!("Task {activity}"),"wbs":"ROOT","duration_hours":hours}));
    }
    for resource in resources {
        reviewed_seed::run(&mut s, json!({"command":"add_resource","id":resource,"name":resource,"resource_type":"labor"}));
        reviewed_seed::run(&mut s, json!({"command":"set_resource_price","resource_id":resource,"price":{"currency":"USD","amount":"50"}}));
    }
    reviewed_seed::run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A1000","resource_id":resources[0],"planned_units_hours":"16","remaining_units_hours":"16"}));
    reviewed_seed::run(&mut s, json!({"command":"save_activity_code_definition","id":"ZONE","name":"Zone","max_length":8,"replace":false}));
    for (value, name) in [("N", "North"), ("S", "South")] {
        reviewed_seed::run(&mut s, json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":value,"name":name,"description":name},"replace":false}));
    }
    reviewed_seed::run(&mut s, json!({"command":"assign_activity_code","activity_id":"A1000","code_id":"ZONE","value_id":"N","replace":false}));
    let bytes = as_exported_by(sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes, database);
    // Zone is a Global type of the database (the standard behaviour writes AS_Global with no project).
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    {
        let t = x.tables.iter_mut().find(|t| t.name == "ACTVTYPE").unwrap();
        let (scope, owner) = (t.field("actv_code_type_scope").unwrap(), t.field("proj_id").unwrap());
        t.rows[0][scope] = "AS_Global".into();
        t.rows[0][owner] = String::new();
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
    let bytes = text.into_bytes();
    let first = cell_where(&bytes, "RSRC", "rsrc_short_name", resources[0], "rsrc_id");
    let bytes = with_table(&bytes, "RCATTYPE", &["rsrc_catg_type_id", "rsrc_catg_short_len", "rsrc_catg_type", "seq_num", "super_flag"], &[vec!["7001".into(), "8".into(), "Region".into(), "0".into(), "N".into()]]);
    let bytes = with_table(&bytes, "RCATVAL", &["rsrc_catg_id", "rsrc_catg_type_id", "rsrc_catg_short_name", "rsrc_catg_name", "parent_rsrc_catg_id", "seq_num"],
        &[vec!["7101".into(), "7001".into(), "North".into(), "North".into(), String::new(), "0".into()], vec!["7102".into(), "7001".into(), "South".into(), "South".into(), String::new(), "1".into()]]);
    let bytes = with_table(&bytes, "RSRCRCAT", &["rsrc_id", "rsrc_catg_type_id", "rsrc_catg_id"], &[vec![first.clone(), "7001".into(), "7101".into()]]);
    let bytes = with_table(&bytes, "UDFTYPE", &["udf_type_id", "table_name", "udf_type_name", "udf_type_label", "logical_data_type", "super_flag"], &[vec!["9001".into(), "RSRC".into(), "user_field_9001".into(), "Badge".into(), "FT_TEXT".into(), "N".into()]]);
    with_table(&bytes, "UDFVALUE", &["udf_type_id", "fk_id", "proj_id", "udf_date", "udf_number", "udf_text"], &[vec!["9001".into(), first, String::new(), String::new(), String::new(), "B-1".into()]])
}

fn imported(bytes: &[u8]) -> sam_domain::workspace::ProjectDocument {
    project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap().document
}

/// A standalone workspace holding projects SR-A and SR-B, both imported from files of database SAMLAB that share
/// RES1, and SR-C, from database OTHERDB, whose file holds other resources (RES8, RES9) and the same code type and
/// Global activity code by name.
fn workspace(temp: &test_temp::TempDir) -> Workspace {
    let mut store = Workspace::create(&temp.path().join("shared.db")).unwrap();
    let (a, b) = (source("SR-A", "SAMLAB", ["RES1", "RES2"]), source("SR-B", "SAMLAB", ["RES1", "RES2"]));
    // The same database numbers RES1 once: both files carry the same rsrc_id, so the copies are one resource.
    assert_eq!(cell_where(&a, "RSRC", "rsrc_short_name", "RES1", "rsrc_id"), cell_where(&b, "RSRC", "rsrc_short_name", "RES1", "rsrc_id"));
    for bytes in [a, b, source("SR-C", "OTHERDB", ["RES8", "RES9"])] {
        Session::new(imported(&bytes)).unwrap().save(&mut store).unwrap();
    }
    store
}

fn resource_code(doc: &sam_domain::workspace::ProjectDocument, resource: &str) -> Option<String> {
    Codes::read(doc).unwrap().assignments.iter()
.find(|a| a.subject == Subject::Resource && a.subject_id == resource && a.code_id == "Region")
.map(|a| a.value_id.clone())
}

fn badge(doc: &sam_domain::workspace::ProjectDocument, resource: &str) -> Option<String> {
    Fields::read(doc).unwrap().values.iter()
.find(|v| v.subject == FieldSubject::Resource && v.subject_id == resource && v.field_id == "UDF9001")
.map(|v| v.value.clone())
}

/// Each project's revision and exact saved state.
fn snapshot(store: &Workspace) -> Vec<(String, i64, String)> {
    ["SR-A", "SR-B", "SR-C"].iter().map(|id| {
        let record = store.load(id).unwrap();
        (id.to_string(), record.revision, serde_json::to_string(&record.state).unwrap())
    }).collect()
}

fn move_to_south(store: &Workspace) -> (i64, Session) {
    let a = store.load("SR-A").unwrap();
    let request = structure_codes::Request {
        expected_revision: a.revision,
        changes: vec![structure_codes::Change::AssignCode { subject: Subject::Resource, subject_id: "RES1".into(), code_id: "Region".into(), value_id: "South".into(), replace: true }],
    };
    let session = structure_codes::stage(ProjectRevision { revision: a.revision, state: a.state }, &request).unwrap();
    (a.revision, session)
}

#[test]
fn a_resource_code_edited_in_one_imported_project_changes_in_every_project_that_holds_the_resource() {
    sam_commands::resource_copy::install_baseline_typer();
    let temp = test_temp::TempDir::new();
    let mut store = workspace(&temp);
    let before = snapshot(&store);
    // The reviewed codes route: RES1 moves from North to South in SR-A.
    let (revision, session) = move_to_south(&store);
    let mut preview = structure_codes::preview(&session).unwrap();
    let followers = enterprise_sharing::followers_in(&store, revision, session.state()).unwrap();
    assert_eq!(followers.iter().map(|f| f.project.as_str()).collect::<Vec<_>>(), ["SR-B"], "only the project that holds RES1 follows");
    let unbound = preview.preview_sha256.clone();
    enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.codes_report, &mut preview.preview_sha256, &followers).unwrap();
    assert_eq!(preview.codes_report["shared_with"][0]["project"], "SR-B", "the Preview lists the other project: {}", preview.codes_report);
    assert_ne!(preview.preview_sha256, unbound, "the other project's revision and new state are bound into the Preview identity");
    enterprise_sharing::save_group(&mut store, &[(session.revision(), session.state(), session.dirty())], &followers).unwrap();
    let after = snapshot(&store);
    // Both documents changed, in one Commit; the project that does not hold RES1 did not.
    for id in ["SR-A", "SR-B"] {
        let doc = store.load(id).unwrap().state.document;
        assert_eq!(resource_code(&doc, "RES1").as_deref(), Some("South"), "{id} holds RES1's new code value");
    }
    assert_eq!(after[0].1, before[0].1 + 1);
    assert_eq!(after[1].1, before[1].1 + 1, "SR-B saved once, with SR-A");
    assert_eq!(after[2], before[2], "SR-C, which does not hold RES1, is as it was");
    // Both XER exports write the change in their own RSRCRCAT row, with the standard columns.
    for id in ["SR-A", "SR-B"] {
        let doc = store.load(id).unwrap().state.document;
        let out = sam_exchange::source_schedule::export(&doc, None).unwrap().bytes;
        let res1 = cell_where(&out, "RSRC", "rsrc_short_name", "RES1", "rsrc_id");
        assert_eq!(cell_where(&out, "RSRCRCAT", "rsrc_id", &res1, "rsrc_catg_id"), "7102", "{id}'s export carries RES1's new value");
        assert_eq!(table_rows(&out, "RSRCRCAT").len(), 1, "{id}: the file's row is changed in place");
        assert_eq!(table_rows(&out, "RCATVAL").len(), 2, "{id}: the code values are as the file had them");
    }
}

#[test]
fn a_resource_field_edited_in_the_desktop_working_copy_is_saved_in_every_project_that_holds_the_resource() {
    sam_commands::resource_copy::install_baseline_typer();
    let temp = test_temp::TempDir::new();
    let mut store = workspace(&temp);
    let before = snapshot(&store);
    // The desktop path: an edit of the working copy, then Commit (Session::save).
    let mut s = Session::open(&store, "SR-A").unwrap();
    let revision = s.revision();
    s.execute(Command::EditSubjectUdfs { changes: vec![
        subject_udf::Change::SetValue { subject: FieldSubject::Resource, subject_id: "RES1".into(), field_id: "UDF9001".into(), value: "B-2".into(), replace: true },
    ], revision }).unwrap();
    s.save(&mut store).unwrap();
    let after = snapshot(&store);
    for id in ["SR-A", "SR-B"] {
        let doc = store.load(id).unwrap().state.document;
        assert_eq!(badge(&doc, "RES1").as_deref(), Some("B-2"), "{id} holds RES1's new field value");
        let out = sam_exchange::source_schedule::export(&doc, None).unwrap().bytes;
        let values = table_rows(&out, "UDFVALUE");
        assert_eq!(values.len(), 1, "{id}: the file's value is changed in place, not added");
        assert!(values.iter().any(|r| r.iter().any(|c| c == "B-2")) && !values.iter().any(|r| r.iter().any(|c| c == "B-1")), "{id}: {values:?}");
    }
    assert_eq!(after[1].1, before[1].1 + 1, "SR-B saved with SR-A");
    assert_eq!(after[2], before[2], "SR-C is as it was");
}

#[test]
fn a_global_activity_code_value_edited_in_one_project_changes_in_the_other() {
    sam_commands::resource_copy::install_baseline_typer();
    let temp = test_temp::TempDir::new();
    let mut store = workspace(&temp);
    let mut s = Session::open(&store, "SR-A").unwrap();
    let shown = sam_commands::activity_code_directory(s.document()).unwrap();
    let zone = shown.iter().find(|c| c.name == "Zone").expect("the file's Global type").clone();
    let north = zone.values.iter().find(|v| v.name == "North").unwrap().clone();
    reviewed_seed::run(&mut s, json!({"command":"save_activity_code_value","code_id":zone.id,"value":{"id":north.id,"name":north.name,"description":"Northern side"},"replace":true}));
    s.save(&mut store).unwrap();
    for id in ["SR-A", "SR-B", "SR-C"] {
        let doc = store.load(id).unwrap().state.document;
        let codes = sam_commands::activity_code_directory(&doc).unwrap();
        let value = codes.iter().find(|c| c.name == "Zone").unwrap().values.iter().find(|v| v.name == "North").unwrap().clone();
        assert_eq!(value.description, "Northern side", "{id}: the Global value is one object in every project that holds it");
        let out = sam_exchange::source_schedule::export(&doc, None).unwrap().bytes;
        assert!(table_rows(&out, "ACTVCODE").iter().any(|r| r.iter().any(|c| c == "Northern side")), "{id}: its export writes the change");
        assert_eq!(table_rows(&out, "ACTVCODE").len(), 2, "{id}: the file's value row is changed in place");
    }
}

#[test]
fn a_resource_price_edited_in_one_imported_project_changes_in_every_project_that_holds_the_resource() {
    sam_commands::resource_copy::install_baseline_typer();
    let temp = test_temp::TempDir::new();
    let mut store = workspace(&temp);
    let before = snapshot(&store);
    // The desktop path: RES1's price in SR-A's working copy, then Commit.
    let mut s = Session::open(&store, "SR-A").unwrap();
    reviewed_seed::run(&mut s, json!({"command":"set_resource_price","resource_id":"RES1","price":{"currency":"USD","amount":"65"}}));
    s.save(&mut store).unwrap();
    let after = snapshot(&store);
    for id in ["SR-A", "SR-B"] {
        let doc = store.load(id).unwrap().state.document;
        let res1 = doc.resource_directory.iter().find(|r| r.id == "RES1").expect("RES1 is typed");
        assert_eq!(res1.flat_price_per_hour.as_ref().map(|m| m.amount.as_str()), Some("65"), "{id} holds RES1's new price");
        let out = sam_exchange::source_schedule::export(&doc, None).unwrap().bytes;
        let rsrc = cell_where(&out, "RSRC", "rsrc_short_name", "RES1", "rsrc_id");
        let price: f64 = cell_where(&out, "RSRCRATE", "rsrc_id", &rsrc, "cost_per_qty").parse().unwrap();
        assert_eq!(price, 65.0, "{id}'s export writes the new price in the file's own rate row");
        assert_eq!(table_rows(&out, "RSRCRATE").len(), 2, "{id}: RES1's and RES2's file rows, no row added");
    }
    assert_eq!(after[1].1, before[1].1 + 1, "SR-B saved with SR-A");
    assert_eq!(after[2], before[2], "SR-C, which does not hold RES1, is as it was");
}

#[test]
fn a_stale_second_project_refuses_the_whole_commit_and_nothing_is_written() {
    sam_commands::resource_copy::install_baseline_typer();
    let temp = test_temp::TempDir::new();
    let mut store = workspace(&temp);
    let (revision, session) = move_to_south(&store);
    let mut preview = structure_codes::preview(&session).unwrap();
    let followers = enterprise_sharing::followers_in(&store, revision, session.state()).unwrap();
    enterprise_sharing::bind(preview.project.revision, &preview.project.state, &mut preview.codes_report, &mut preview.preview_sha256, &followers).unwrap();
    let approved = preview.preview_sha256.clone();
    // SR-B is saved by someone else after the Preview.
    let mut b = store.load("SR-B").unwrap();
    b.state.document.name = "Renamed meanwhile".into();
    store.save(b.revision, &b.state).unwrap();
    let before = snapshot(&store);
    // The route recomputes its Preview at Commit: SR-B's new revision changes the identity, so the approval is refused.
    let mut again = structure_codes::preview(&session).unwrap();
    let now = enterprise_sharing::followers_in(&store, revision, session.state()).unwrap();
    enterprise_sharing::bind(again.project.revision, &again.project.state, &mut again.codes_report, &mut again.preview_sha256, &now).unwrap();
    assert_ne!(again.preview_sha256, approved, "a Commit of the old Preview is a Preview mismatch");
    // And a save with the Preview's followers is refused as a whole by SR-B's stale revision.
    let error = enterprise_sharing::save_group(&mut store, &[(session.revision(), session.state(), true)], &followers).unwrap_err();
    assert!(error.contains("SR-B") && error.contains("Nothing was saved"), "{error}");
    assert_eq!(snapshot(&store), before, "neither project was written: SR-A and SR-B are exactly as they were");
    assert_eq!(resource_code(&store.load("SR-A").unwrap().state.document, "RES1"), None, "SR-A still holds its file's codes untyped");
}
