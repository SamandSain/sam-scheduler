use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn reject(s: &mut Session, v: Value) {
    let before = json!(s.state());
    assert!(s.execute(serde_json::from_value(v).unwrap()).is_err());
    assert_eq!(json!(s.state()), before);
}
fn definition(id: &str, name: &str, replace: bool) -> Value {
    json!({"command":"save_activity_text_field","id":id,"name":name,"replace":replace})
}
fn text(a: &str, f: &str, t: &str, replace: bool) -> Value {
    json!({"command":"set_activity_field_text","activity_id":a,"field_id":f,"text":t,"replace":replace})
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("DEV-UDF", "Fields", "2179-03-07 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}),
);
    }
    for id in ["ORDER", "PERSON"] {
        apply(&mut s, definition(id, id, false));
    }
    s.schedule().unwrap();
    s
}
#[test]
fn activity_udf_state_history_reference_and_persistence_contract() {
    let mut s = setup();
    let path = std::env::temp_dir().join(format!(
        "udf-{}-{}.db",
        std::process::id(),
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    let baseline = s.capture_baseline("Before fields").unwrap();
    s.save(&mut w).unwrap();
    let original = json!(s.state());
    apply(&mut s, text("A", "ORDER", " A-001 / α ", false));
    apply(&mut s, text("B", "ORDER", "", false));
    apply(&mut s, text("A", "PERSON", "人", false));
    let assigned = json!(s.state());
    apply(&mut s, definition("ORDER", "Purchase order", true));
    assert_eq!(
        json!(s.document().activity_udf_values),
        assigned["document"]["activity_udf_values"]
);
    apply(&mut s, text("A", "ORDER", "Revised", true));
    assert!(s.undo());
    assert_eq!(s.document().activity_udf_values[0]["text"], " A-001 / α ");
    assert!(s.redo());
    for bad in [
        definition("ORDER", "New", false),
        definition("NEW", "New", true),
        definition("order", "Other", false),
        definition("THIRD", "purchase ORDER", false),
        text("a", "ORDER", "x", false),
        text("A", "order", "x", true),
        text("A", "ORDER", "x", false),
        text("B", "PERSON", "x", true),
        text("A", "PERSON", "\n", true),
        text("A", "PERSON", &"人".repeat(256), true),
        json!({"command":"remove_activity_text_field","id":"ORDER"}),
        json!({"command":"delete_activity","id":"B"}),
        json!({"command":"clear_activity_field_text","activity_id":"B","field_id":"PERSON"}),
    ] {
        reject(&mut s, bad);
    }
    // A single Activity ID edit carries the activity's field values, as a renumber does.
    let mut edited = Session::new(s.document().clone()).unwrap();
    apply(&mut edited, json!({"command":"upsert_activity","previous_id":"A","id":"RENAMED","name":"A","wbs":"ROOT","duration_hours":8}));
    assert!(edited.document().activity_udf_values.iter().all(|v| v["activity_id"] != "A"));
    assert!(edited.document().activity_udf_values.iter().any(|v| v["activity_id"] == "RENAMED"));
    apply(&mut s, text("A", "PERSON", &"人".repeat(255), true));
    assert_eq!(json!(s.document().input), original["document"]["input"]);
    assert_eq!(json!(s.state().calculation), original["calculation"]);
    assert_eq!(
        json!(s.state().baselines[&baseline]),
        original["baselines"][&baseline]
);
    s.save(&mut w).unwrap();
    let mut stale = Session::open(&w, "DEV-UDF").unwrap();
    apply(
        &mut s,
        json!({"command":"clear_activity_field_text","activity_id":"B","field_id":"ORDER"}),
);
    s.save(&mut w).unwrap();
    apply(&mut stale, text("B", "PERSON", "stale", false));
    assert!(stale.save(&mut w).is_err());
    assert_eq!(
        json!(Session::open(&w, "DEV-UDF").unwrap().state()),
        json!(s.state())
);
    let backup = path.with_extension("backup.db");
    w.backup(&backup).unwrap();
    assert_eq!(
        json!(
            Session::open(&Workspace::open(&backup).unwrap(), "DEV-UDF")
.unwrap()
.state()
),
        json!(s.state())
);
    apply(
        &mut s,
        json!({"command":"clear_activity_field_text","activity_id":"A","field_id":"ORDER"}),
);
    apply(
        &mut s,
        json!({"command":"remove_activity_text_field","id":"ORDER"}),
);
    apply(&mut s, json!({"command":"delete_activity","id":"B"}));
}
#[test]
fn activity_udf_unknown_malformed_source_and_loss_contract() {
    let mut s = setup();
    apply(&mut s, text("A", "ORDER", "known", false));
    let good = s.document().clone();
    for field in ["activity_id", "field_id"] {
        let mut d = good.clone();
        d.activity_udf_values[0][field] = json!("missing");
        assert!(Session::new(d).is_err());
    }
    for field in ["activity_udf_definitions", "activity_udf_values"] {
        let mut raw = json!(good);
        raw[field][0]["extra"] = json!(9);
        let d = serde_json::from_value(raw).unwrap();
        assert!(Session::new(d).is_err());
    }
    let mut d = good.clone();
    d.activity_udf_definitions[0]["data_type"] = json!("number");
    assert!(Session::new(d).is_err());
    let mut d = good.clone();
    d.activity_udf_values.push(d.activity_udf_values[0].clone());
    assert!(Session::new(d).is_err());
    for field in ["activity_udf_definitions", "activity_udf_values"] {
        let opaque = json!({"kind":"future_udf","nested":{"refs":["B"],"keep":[9,3]}});
        let mut raw = json!(good);
        raw[field].as_array_mut().unwrap().push(opaque.clone());
        let mut s = Session::new(serde_json::from_value(raw).unwrap()).unwrap();
        for cmd in [
            definition("NEW", "New", false),
            text("B", "ORDER", "x", false),
            json!({"command":"clear_activity_field_text","activity_id":"A","field_id":"ORDER"}),
            json!({"command":"remove_activity_text_field","id":"PERSON"}),
            json!({"command":"delete_activity","id":"B"}),
            json!({"command":"upsert_activity","previous_id":"B","id":"NEW-B","name":"B","wbs":"ROOT","duration_hours":8}),
        ] {
            reject(&mut s, cmd);
        }
        assert!(sam_commands::activity_custom_fields(s.document()).is_err());
        assert_eq!(
            json!(s.document())[field].as_array().unwrap().last(),
            Some(&opaque)
);
        let mut raw = json!(good);
        raw["activity_udf_definitions"] = json!([]);
        raw["activity_udf_values"] = json!([]);
        raw[field] = json!([opaque]);
        let d: sam_domain::workspace::ProjectDocument = serde_json::from_value(raw).unwrap();
        assert!(Session::new(d.clone()).is_ok());
        assert!(
            sam_exchange::project_export::export(&d, "2179-03-07", "CAD")
.err()
.unwrap()
.contains("does not recognize")
);
    }
    let mut d = good;
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(b"source"),
        bytes: b"source".to_vec(),
    });
    // Since retainedit the fields of an imported project are typed beside its retained source.
    assert!(sam_domain::activity_udf::validate_document(&d).is_ok());
    d.activity_udf_definitions.clear();
    d.activity_udf_values.clear();
    assert!(sam_commands::activity_custom_fields(&d).is_ok());
}

#[test]
fn activity_udf_storage_rejects_malformed_rows_and_preserves_opaque_history() {
    let s = setup();
    let path = std::env::temp_dir().join(format!(
        "udf-storage-{}-{}.db",
        std::process::id(),
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut store = Workspace::create(&path).unwrap();
    let revision = store.save(0, s.state()).unwrap();
    let original = store.revision_payload("DEV-UDF", revision).unwrap();
    let mut bad = s.state().clone();
    bad.document.activity_udf_definitions[0]["unexpected"] = json!(true);
    assert!(store.save(revision, &bad).is_err());
    assert_eq!(store.history("DEV-UDF").unwrap(), vec![revision]);
    assert_eq!(
        store.revision_payload("DEV-UDF", revision).unwrap(),
        original
);
    let mut opaque = s.state().clone();
    let unknown = json!({"kind":"future_udf","nested":{"keep":[8,3]}});
    opaque.document.activity_udf_values.push(unknown.clone());
    let next = store.save(revision, &opaque).unwrap();
    let reopened = Session::open(&store, "DEV-UDF").unwrap();
    assert_eq!(reopened.document().activity_udf_values, vec![unknown]);
    assert_eq!(
        json!(store.load_revision("DEV-UDF", next).unwrap()),
        json!(opaque)
);
    assert_eq!(
        store.revision_payload("DEV-UDF", revision).unwrap(),
        original
);
    let empty = new_document("EMPTY", "Old shape", "2179-03-07 08:00").unwrap();
    let raw = json!(empty);
    assert!(raw.get("activity_udf_definitions").is_none());
    assert!(raw.get("activity_udf_values").is_none());
    let roundtrip: sam_domain::workspace::ProjectDocument =
        serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(json!(roundtrip), raw);
}
