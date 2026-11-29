#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document, subject_udf as udf};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) { reviewed_seed::run(s, v); }
fn try_command(s: &mut Session, v: Value) -> Result<(), String> { s.execute(serde_json::from_value(v).unwrap()) }
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    udf::stage(
        sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() },
        &serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap(),
)
}
fn project() -> Session {
    let mut s = Session::new(new_document("UDF", "Fields", "2027-02-01 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"add_wbs","id":"W1","name":"Civil","parent":"ROOT"}));
    command(&mut s, json!({"command":"add_wbs","id":"W2","name":"Electrical","parent":"ROOT"}));
    command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"W2","duration_hours":8}));
    command(&mut s, json!({"command":"add_resource","id":"R1","name":"Crew one","resource_type":"labor"}));
    command(&mut s, json!({"command":"add_resource","id":"R2","name":"Crew two","resource_type":"nonlabor"}));
    s
}
fn fresh(s: &Session) -> Session { Session::from_persisted_state(s.state().clone(), s.revision()).unwrap() }

#[test]
fn field_defaults_preview_exact_values_and_refuse_replacing_an_existing_value() {
    let temp = test_temp::TempDir::new();
    let mut workspace = sam_storage::Workspace::create(&temp.path().join("defaults.db")).unwrap();
    let mut base = project();
    base.save(&mut workspace).unwrap();
    let mut staged = stage(&base, json!([
        {"command":"save_field","subject":"wbs","id":"FLAG","name":"Flag","data_type":"indicator","replace":false},
        {"command":"set_default","subject":"wbs","field_id":"FLAG","value":"green"},
        {"command":"apply_default","subject":"wbs","subject_id":"W1","field_id":"FLAG"}
    ])).unwrap();
    let preview = udf::preview(&staged).unwrap();
    assert!(base.document().subject_udfs.is_empty());
    assert_eq!(preview.udf_report["fields"][0]["default_value"], "green");
    assert_eq!(preview.udf_report["values"][0]["value"], "green");
    staged.save(&mut workspace).unwrap();
    let reopened = Session::open(&workspace, "UDF").unwrap();
    assert!(stage(&reopened, json!([{"command":"apply_default","subject":"wbs","subject_id":"W1","field_id":"FLAG"}])).is_err());
    assert_eq!(udf::report(&reopened).unwrap()["values"][0]["value"], "green");
}
fn subject_ids(subject: &str) -> (&'static str, &'static str) {
    match subject { "project" => ("UDF", "UDF"), "wbs" => ("W1", "W2"), _ => ("R1", "R2") }
}
const TYPES: [(&str, &str, &str); 7] = [
    ("TXT", "text", " Note é 漢字 "), ("FLAG", "indicator", "green"), ("COUNT", "integer", "-9223372036854775808"),
    ("LOAD", "number", "-12.34"), ("PRICE", "cost", "92233720368547758.07"), ("FROM", "start_date", "2027-02-01 08:00"),
    ("TO", "finish_date", "2028-02-29 17:00"),
];
fn define(subject: &str, sid: &str) -> Value {
    let mut changes = vec![];
    for (id, t, v) in TYPES {
        changes.push(json!({"command":"save_field","subject":subject,"id":id,"name":format!("{id} field"),"data_type":t,"replace":false}));
        changes.push(json!({"command":"set_value","subject":subject,"subject_id":sid,"field_id":id,"value":v,"replace":false}));
    }
    json!(changes)
}

/// One lifecycle, run identically for project, WBS and resource fields.
#[test]
fn every_subject_previews_commits_reopens_renames_moves_and_undoes() {
    for subject in ["project", "wbs", "resource"] {
        let temp = test_temp::TempDir::new();
        let mut w = sam_storage::Workspace::create(&temp.path().join("udf.db")).unwrap();
        let mut s = project();
        s.save(&mut w).unwrap();
        let (first, second) = subject_ids(subject);
        let staged = stage(&s, define(subject, first)).unwrap();
        let preview = udf::preview(&staged).unwrap();
        assert!(s.document().subject_udfs.is_empty(), "{subject}: Preview wrote nothing");
        assert_eq!(preview.udf_report["values"].as_array().unwrap().len(), 7);
        assert_eq!(preview.udf_report["values"][0]["value"], " Note é 漢字 ");
        assert_eq!(preview.udf_report["undo"]["available"], true);
        let mut committed = staged;
        committed.save(&mut w).unwrap();
        let reopened = Session::open(&w, "UDF").unwrap();
        assert_eq!(udf::report(&reopened).unwrap(), preview.udf_report, "{subject}: reopen equals Preview");
        let after_define = json!(reopened.document().subject_udfs);

        // Rename the field: values keep naming it by ID. A second value for the other subject.
        let mut renamed = stage(&reopened, json!([
            {"command":"save_field","subject":subject,"id":"TXT","name":"Remark","data_type":"text","replace":true},
            {"command":"set_value","subject":subject,"subject_id":second,"field_id":"FLAG","value":"red","replace": subject == "project"},
        ])).unwrap();
        renamed.save(&mut w).unwrap();
        let report = udf::report(&Session::open(&w, "UDF").unwrap()).unwrap();
        assert_eq!(report["values"][0]["field_name"], "Remark");
        assert_eq!(report["undo"]["available"], true);
        let restores: Vec<Value> = after_define.as_array().unwrap().iter().filter(|r| r["kind"] != "sam_udf_undo_v1").cloned().collect();
        assert_eq!(report["undo"]["restores"], json!(restores));

        // Durable undo in a later process restores the state before the latest change exactly.
        let mut undone = stage(&Session::open(&w, "UDF").unwrap(), json!([{"command":"undo_latest"}])).unwrap();
        undone.save(&mut w).unwrap();
        let after_undo = Session::open(&w, "UDF").unwrap();
        let kept: Vec<Value> = after_define.as_array().unwrap().iter().filter(|r| r["kind"] != "sam_udf_undo_v1").cloned().collect();
        assert_eq!(json!(after_undo.document().subject_udfs), json!(kept), "{subject}: undo restores by identity");
        assert!(stage(&after_undo, json!([{"command":"undo_latest"}])).err().unwrap().contains("No reviewed field change to undo"));

        // Renaming or moving the subject (an ordinary save) keeps the values on the same ID
        // and makes Undo of the latest field change unavailable.
        let mut s = fresh(&after_undo);
        let mut c = stage(&s, json!([{"command":"clear_value","subject":subject,"subject_id":first,"field_id":"COUNT"}])).unwrap();
        c.save(&mut w).unwrap();
        s = Session::open(&w, "UDF").unwrap();
        match subject {
            "wbs" => command(&mut s, json!({"command":"edit_wbs","id":"W1","name":"Civil works","parent":"W2"})),
            "resource" => command(&mut s, json!({"command":"edit_resource","id":"R1","name":"Crew renamed","resource_type":"labor"})),
            _ => command(&mut s, json!({"command":"project_details","name":"Fields renamed","planned_start":"2027-02-01 08:00","data_date":"2027-02-01 08:00"})),
        }
        s.save(&mut w).unwrap();
        let s = Session::open(&w, "UDF").unwrap();
        let report = udf::report(&s).unwrap();
        assert!(report["values"].as_array().unwrap().iter().all(|v| v["subject_id"] == first || v["subject_id"] == second));
        assert_ne!(report["values"][0]["subject_name"], json!(null));
        assert_eq!(report["undo"]["available"], false);
        let state = json!(s.state());
        assert!(stage(&s, json!([{"command":"undo_latest"}])).err().unwrap().contains("saved again"));
        assert_eq!(json!(s.state()), state);
    }
}

#[test]
fn delete_and_readd_never_revives_a_value_and_deletes_with_values_refuse() {
    for (subject, id, add, delete) in [
        ("resource", "R2", json!({"command":"add_resource","id":"R2","name":"Crew two","resource_type":"nonlabor"}), json!({"command":"delete_resource","id":"R2"})),
        ("wbs", "W1", json!({"command":"add_wbs","id":"W1","name":"Civil","parent":"ROOT"}), json!({"command":"delete_wbs","id":"W1"})),
    ] {
        let temp = test_temp::TempDir::new();
        let mut w = sam_storage::Workspace::create(&temp.path().join("readd.db")).unwrap();
        let mut s = project();
        s.save(&mut w).unwrap();
        let mut c = stage(&s, json!([{"command":"save_field","subject":subject,"id":"F","name":"F","data_type":"text","replace":false},
            {"command":"set_value","subject":subject,"subject_id":id,"field_id":"F","value":"old","replace":false}])).unwrap();
        c.save(&mut w).unwrap();
        let mut s = Session::open(&w, "UDF").unwrap();
        let before = json!(s.state());
        assert!(try_command(&mut s, delete.clone()).err().unwrap().contains("field values through the reviewed fields workflow"), "{subject}");
        assert_eq!(json!(s.state()), before);
        let mut c = stage(&s, json!([{"command":"clear_value","subject":subject,"subject_id":id,"field_id":"F"}])).unwrap();
        c.save(&mut w).unwrap();
        let mut s = Session::open(&w, "UDF").unwrap();
        command(&mut s, delete);
        s.save(&mut w).unwrap();
        let mut s = Session::open(&w, "UDF").unwrap();
        command(&mut s, add);
        s.save(&mut w).unwrap();
        let s = Session::open(&w, "UDF").unwrap();
        // The re-added subject is identical, but it is not the one the cleared value named.
        assert!(stage(&s, json!([{"command":"undo_latest"}])).err().unwrap().contains("saved again"), "{subject}");
        assert!(udf::report(&s).unwrap()["values"].as_array().unwrap().is_empty());
    }
}

#[test]
fn references_types_and_batch_hazards_refuse_without_mutation() {
    let mut s = project();
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("refs.db")).unwrap();
    s.save(&mut w).unwrap();
    let mut c = stage(&s, define("resource", "R1")).unwrap();
    c.save(&mut w).unwrap();
    let s = Session::open(&w, "UDF").unwrap();
    let state = json!(s.state());
    for (changes, needle) in [
        (json!([{"command":"set_value","subject":"resource","subject_id":"R9","field_id":"TXT","value":"x","replace":false}]), "Unknown resource R9"),
        (json!([{"command":"set_value","subject":"resource","subject_id":"r1","field_id":"TXT","value":"x","replace":true}]), "Unknown resource r1"),
        (json!([{"command":"set_value","subject":"resource","subject_id":"R1","field_id":"txt","value":"x","replace":true}]), "Unknown resource field txt"),
        (json!([{"command":"save_field","subject":"wbs","id":"F","name":"F","data_type":"text","replace":false},{"command":"set_value","subject":"wbs","subject_id":"ROOT","field_id":"F","value":"x","replace":false}]), "below the project root"),
        (json!([{"command":"save_field","subject":"project","id":"F","name":"F","data_type":"text","replace":false},{"command":"set_value","subject":"project","subject_id":"OTHER","field_id":"F","value":"x","replace":false}]), "this project's ID"),
        (json!([{"command":"set_value","subject":"wbs","subject_id":"W1","field_id":"TXT","value":"x","replace":false}]), "Unknown WBS field TXT"),
        (json!([{"command":"set_value","subject":"resource","subject_id":"R1","field_id":"TXT","value":"x","replace":false}]), "explicitly replace"),
        (json!([{"command":"set_value","subject":"resource","subject_id":"R1","field_id":"COUNT","value":"1.5","replace":true}]), "Integer requires"),
        (json!([{"command":"set_value","subject":"resource","subject_id":"R1","field_id":"PRICE","value":"12.5","replace":true}]), "Cost requires"),
        (json!([{"command":"set_value","subject":"resource","subject_id":"R1","field_id":"FROM","value":"2027-02-30 08:00","replace":true}]), "Start date requires"),
        (json!([{"command":"set_value","subject":"resource","subject_id":"R1","field_id":"FLAG","value":"Green","replace":true}]), "Indicator color"),
        (json!([{"command":"save_field","subject":"resource","id":"COUNT","name":"COUNT field","data_type":"number","replace":true}]), "types stay fixed"),
        (json!([{"command":"remove_field","subject":"resource","id":"TXT"}]), "Clear every value"),
        (json!([{"command":"save_field","subject":"resource","id":"txt","name":"Other","data_type":"text","replace":false}]), "Duplicate resource field ID or name"),
        (json!([{"command":"save_field","subject":"resource","id":"N","name":"txt FIELD","data_type":"text","replace":false}]), "Duplicate resource field ID or name"),
        (json!([{"command":"clear_value","subject":"resource","subject_id":"R1","field_id":"TXT"},{"command":"remove_field","subject":"resource","id":"NOPE"}]), "Unknown resource field NOPE"),
        (json!([{"command":"undo_latest"},{"command":"clear_value","subject":"resource","subject_id":"R1","field_id":"TXT"}]), "on its own"),
        (json!([]), "Enter at least one field change"),
    ] {
        assert!(stage(&s, changes.clone()).err().unwrap().contains(needle), "{needle}: {changes}");
        assert_eq!(json!(s.state()), state);
    }
    for (bad, needle) in [
        (json!({"command":"save_field","subject":"activity","id":"F","name":"F","data_type":"text","replace":false}), "activity fields keep their own commands"),
        (json!({"command":"save_field","subject":"resource","id":"F","name":"F","data_type":"code","replace":false}), "Field type must be"),
    ] {
        let error = serde_json::from_value::<udf::Request>(json!({"expected_revision":1,"changes":[bad]})).err().unwrap().to_string();
        assert!(error.contains(needle), "{error}");
    }
}

#[test]
fn limits_are_refused_at_preview_with_the_largest_valid_case_accepted() {
    let mut s = project();
    for i in 0..16 {
        command(&mut s, json!({"command":"add_resource","id":format!("X{i:02}"),"name":format!("X{i:02}"),"resource_type":"labor"}));
    }
    let s = fresh(&s);
    let fields = |n: usize| -> Vec<Value> { (0..n).map(|i| json!({"command":"save_field","subject":"resource","id":format!("F{i:02}"),"name":format!("Field {i}"),"data_type":"integer","replace":false})).collect() };
    stage(&s, json!(fields(64))).unwrap();
    assert!(stage(&s, json!(fields(65))).err().unwrap().contains("at most 64 resource fields"));
    let mut values = fields(64);
    values.extend((0..1000).map(|i| json!({"command":"set_value","subject":"resource","subject_id":format!("X{:02}", i / 64),"field_id":format!("F{:02}", i % 64),"value":"7","replace":false})));
    stage(&s, json!(values)).unwrap();
    values.push(json!({"command":"set_value","subject":"resource","subject_id":"R1","field_id":"F00","value":"8","replace":false}));
    assert!(stage(&s, json!(values)).err().unwrap().contains("at most 1000"));
    let id40 = "I".repeat(40);
    stage(&s, json!([{"command":"save_field","subject":"wbs","id":id40,"name":"N".repeat(256),"data_type":"text","replace":false},
        {"command":"set_value","subject":"wbs","subject_id":"W1","field_id":id40,"value":"é".repeat(255),"replace":false}])).unwrap();
    for (bad, message) in [
        (json!([{"command":"save_field","subject":"wbs","id":"I".repeat(41),"name":"N","data_type":"text","replace":false}]), "1-40"),
        (json!([{"command":"save_field","subject":"wbs","id":"X","name":"N".repeat(257),"data_type":"text","replace":false}]), "1..256 UTF-8 bytes"),
        (json!([{"command":"save_field","subject":"wbs","id":"X","name":"N","data_type":"text","replace":false},
            {"command":"set_value","subject":"wbs","subject_id":"W1","field_id":"X","value":"é".repeat(256),"replace":false}]), "0..255 Unicode"),
    ] {
        assert!(stage(&s, bad).err().unwrap().contains(message), "{message}");
    }
}

#[test]
fn generic_commands_admission_recovery_and_retained_source_refuse() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("admission.db")).unwrap();
    // No command file or generic route can carry the reviewed batch.
    assert!(serde_json::from_value::<Command>(json!({"command":"edit_subject_udfs","changes":[],"revision":1})).is_err());
    assert!(serde_json::from_value::<udf::Request>(json!({"expected_revision":0,"changes":[],"future":true})).is_err());
    let mut s = project();
    s.save(&mut w).unwrap();
    let plain = s.revision();
    let mut fielded = stage(&s, define("project", "UDF")).unwrap();
    fielded.save(&mut w).unwrap();
    // Sam JSON export keeps the records; importing them is refused.
    let export = temp.path().join("udf.json");
    fielded.export_project(&export).unwrap();
    assert!(std::fs::read_to_string(&export).unwrap().contains("sam_udf_definition_v1"));
    assert!(sam_commands::import_project(&export).err().unwrap().contains("reviewed fields workflow"));
    // Recovery may not change the field records; recovering the head itself may.
    assert!(Session::recover(&w, "UDF", plain).err().unwrap().contains("Recovery would change project, WBS or resource fields"));
    let mut open = Session::open(&w, "UDF").unwrap();
    let state = json!(open.state());
    assert!(open.restore(&w, plain).err().unwrap().contains("Recovery would change"));
    assert_eq!(json!(open.state()), state);
    Session::recover(&w, "UDF", fielded.revision()).unwrap();
    // A baseline captured with fields cannot become a new project.
    let id = open.capture_baseline("With fields").unwrap();
    let saved = open.save(&mut w).unwrap();
    let ledger = w.history("UDF").unwrap().len();
    assert!(Session::restore_baseline_project(&mut w, "UDF", saved, &id, "COPY").err().unwrap().contains("reviewed fields workflow"));
    assert_eq!(w.history("UDF").unwrap().len(), ledger);
    assert!(w.list().unwrap().iter().all(|p| p.id != "COPY"));
    // Unrecognized records are retained and block editing, resource and WBS deletes.
    let mut doc = new_document("OPAQUE", "Opaque", "2027-02-01 08:00").unwrap();
    doc.subject_udfs.push(json!({"kind":"future_field","keep":true}));
    let mut opaque = Session::new(doc).unwrap();
    command(&mut opaque, json!({"command":"add_resource","id":"R","name":"R","resource_type":"labor"}));
    command(&mut opaque, json!({"command":"add_wbs","id":"W","name":"W","parent":"ROOT"}));
    let mut opaque = fresh(&opaque);
    let before = json!(opaque.state());
    assert!(stage(&opaque, json!([{"command":"save_field","subject":"wbs","id":"X","name":"X","data_type":"text","replace":false}])).err().unwrap().contains("Unrecognized"));
    assert!(try_command(&mut opaque, json!({"command":"delete_resource","id":"R"})).err().unwrap().contains("Unrecognized"));
    assert!(try_command(&mut opaque, json!({"command":"delete_wbs","id":"W"})).err().unwrap().contains("Unrecognized"));
    assert_eq!(json!(opaque.state()), before);
    // project and WBS fields typed after an edit adopts the file), so validation accepts them.
    let mut doc = new_document("SRC", "Source", "2027-02-01 08:00").unwrap();
    doc.subject_udfs = json!(fielded.document().subject_udfs).as_array().unwrap().iter()
.filter(|r| r["kind"] == "sam_udf_definition_v1").cloned().collect();
    doc.original_source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf-8".into(), sha256: "0".repeat(64), bytes: vec![] });
    sam_domain::subject_udf::validate_document(&doc).unwrap();
}
