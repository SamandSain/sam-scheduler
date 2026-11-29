use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};

#[test]
fn indicator_object_color_and_type_refuse() {
    let mut s = setup();
    reject(&mut s, value("A", "STATUS", json!({"red":null}), false));
    apply(&mut s, value("A", "STATUS", json!("red"), false));
    let mut bad = s.document().clone();
    bad.activity_udf_values[1]["color"] = json!({"red":null});
    assert!(Session::new(bad).is_err());
    let mut bad = s.document().clone();
    bad.activity_udf_definitions[1]["data_type"] = json!({"indicator":null});
    assert!(Session::new(bad).is_err());
}

#[test]
fn indicator_object_kinds_stay_opaque_and_refuse_edits() {
    let mut s = setup();
    apply(&mut s, value("B", "STATUS", json!("green"), false));
    for (field, index, kind) in [
        ("activity_udf_values", 1, "sam_activity_udf_indicator_v1"),
        ("activity_udf_values", 0, "sam_activity_udf_text_v1"),
        (
            "activity_udf_definitions",
            1,
            "sam_activity_udf_definition_v1",
),
    ] {
        let mut raw = json!(s.document());
        raw[field][index]["kind"] = json!({kind:null});
        // A row with a non-string kind is opaque; keep it without interpreting its references.
        if field == "activity_udf_definitions" {
            raw.as_object_mut().unwrap().remove("activity_udf_values");
        }
        let mut opaque = Session::new(serde_json::from_value(raw.clone()).unwrap()).unwrap();
        reject(&mut opaque, define("NEW", true, false));
        reject(
            &mut opaque,
            json!({"command":"clear_activity_field_indicator","activity_id":"B","field_id":"STATUS"}),
);
        reject(
            &mut opaque,
            json!({"command":"clear_activity_field_text","activity_id":"A","field_id":"NOTE"}),
);
        assert!(sam_commands::activity_custom_fields(opaque.document()).is_err());
        let mut w = workspace();
        opaque.save(&mut w).unwrap();
        assert_eq!(
            json!(Session::open(&w, "DEV-INDICATOR").unwrap().document()),
            raw
);
    }
}

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn reject(s: &mut Session, v: Value) {
    let before = json!(s.state());
    match serde_json::from_value(v) {
        Ok(command) => assert!(s.execute(command).is_err()),
        Err(_) => (),
    }
    assert_eq!(json!(s.state()), before);
}
fn define(id: &str, indicator: bool, replace: bool) -> Value {
    json!({"command":if indicator {"save_activity_indicator_field"} else {"save_activity_text_field"},"id":id,"name":id,"replace":replace})
}
fn value(a: &str, f: &str, color: Value, replace: bool) -> Value {
    json!({"command":"set_activity_field_indicator","activity_id":a,"field_id":f,"color":color,"replace":replace})
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("DEV-INDICATOR", "Colors", "2185-02-07 08:00").unwrap()).unwrap();
    for a in ["A", "B"] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":a,"name":a,"wbs":"ROOT","duration_hours":8}),
);
    }
    apply(&mut s, define("NOTE", false, false));
    apply(
        &mut s,
        json!({"command":"set_activity_field_text","activity_id":"A","field_id":"NOTE","text":"  人  ","replace":false}),
);
    apply(&mut s, define("STATUS", true, false));
    s.schedule().unwrap();
    s
}
fn workspace() -> Workspace {
    Workspace::create(&std::env::temp_dir().join(format!(
            "indicator-{}-{}.db",
            std::process::id(),
            std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
)))
.unwrap()
}

#[test]
fn indicator_shared_state_history_and_typed_edit_guards() {
    let mut s = setup();
    let mut w = workspace();
    s.save(&mut w).unwrap();
    let baseline = s.capture_baseline("Before indicators").unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let old_revision = s.revision();
    let old_bytes = w.revision_payload("DEV-INDICATOR", old_revision).unwrap();
    for (i, color) in ["red", "yellow", "green", "blue"].iter().enumerate() {
        apply(&mut s, value("A", "STATUS", json!(color), i > 0));
        assert_eq!(s.document().activity_udf_values[1]["color"], *color);
    }
    let assigned = json!(s.state());
    assert!(s.undo());
    assert_eq!(s.document().activity_udf_values[1]["color"], "green");
    assert!(s.redo());
    assert_eq!(json!(s.state()), assigned);
    apply(
        &mut s,
        json!({"command":"save_activity_indicator_field","id":"STATUS","name":"Approval","replace":true}),
);
    assert_eq!(
        json!(s.document().activity_udf_values),
        assigned["document"]["activity_udf_values"]
);
    for cmd in [
        define("STATUS", false, true),
        define("NOTE", true, true),
        define("STATUS", true, false),
        define("MISSING", true, true),
        define("status", true, false),
        value("A", "NOTE", json!("red"), true),
        value("a", "STATUS", json!("red"), false),
        value("A", "status", json!("red"), false),
        value("B", "STATUS", json!("red"), true),
        value("A", "STATUS", json!("red"), false),
        json!({"command":"set_activity_field_text","activity_id":"A","field_id":"STATUS","text":"red","replace":true}),
        json!({"command":"clear_activity_field_text","activity_id":"A","field_id":"STATUS"}),
        json!({"command":"clear_activity_field_indicator","activity_id":"A","field_id":"NOTE"}),
        json!({"command":"remove_activity_text_field","id":"STATUS"}),
        json!({"command":"remove_activity_indicator_field","id":"NOTE"}),
        json!({"command":"remove_activity_indicator_field","id":"STATUS"}),
        json!({"command":"delete_activity","id":"A"}),
    ] {
        reject(&mut s, cmd);
    }
    // A single Activity ID edit carries the activity's field values, as a renumber does (5173d5bd).
    let mut edited = Session::new(s.document().clone()).unwrap();
    apply(&mut edited, json!({"command":"upsert_activity","previous_id":"A","id":"NEW","name":"A","wbs":"ROOT","duration_hours":8}));
    assert!(edited.document().activity_udf_values.iter().all(|v| v["activity_id"] != "A"));
    assert!(edited.document().activity_udf_values.iter().any(|v| v["activity_id"] == "NEW" && v["field_id"] == "STATUS" && v["color"] == "blue"));
    for color in [
        json!("Red"),
        json!(" red"),
        json!("purple"),
        json!(""),
        json!(null),
        json!(1),
    ] {
        reject(&mut s, value("B", "STATUS", color, false));
    }
    assert_eq!(json!(s.document().input), before["document"]["input"]);
    assert_eq!(json!(s.state().calculation), before["calculation"]);
    assert_eq!(
        json!(s.state().baselines[&baseline]),
        before["baselines"][&baseline]
);
    assert_eq!(
        s.document().activity_udf_values[0],
        before["document"]["activity_udf_values"][0]
);
    s.save(&mut w).unwrap();
    let mut stale = Session::open(&w, "DEV-INDICATOR").unwrap();
    apply(
        &mut s,
        json!({"command":"clear_activity_field_indicator","activity_id":"A","field_id":"STATUS"}),
);
    s.save(&mut w).unwrap();
    apply(&mut stale, value("B", "STATUS", json!("yellow"), false));
    assert!(stale.save(&mut w).is_err());
    assert_eq!(
        json!(Session::open(&w, "DEV-INDICATOR").unwrap().state()),
        json!(s.state())
);
    assert_eq!(
        w.revision_payload("DEV-INDICATOR", old_revision).unwrap(),
        old_bytes
);
    apply(
        &mut s,
        json!({"command":"remove_activity_indicator_field","id":"STATUS"}),
);
    apply(&mut s, define("STATUS", false, false));
    assert!(sam_commands::activity_custom_fields(s.document()).is_ok());
}

#[test]
fn indicator_malformed_opaque_source_loss_and_desktop_admission() {
    let mut s = setup();
    apply(&mut s, value("B", "STATUS", json!("green"), false));
    assert_eq!(
        sam_commands::activity_custom_fields(s.document())
.unwrap()
.1
.len(),
        2
);
    assert!(sam_exchange::project_export::export(s.document(), "2185-02-07", "CAD").is_err());
    let mut w = workspace();
    s.save(&mut w).unwrap();
    let revision = s.revision();
    let original = w.revision_payload("DEV-INDICATOR", revision).unwrap();
    for (field, bad) in [
        ("color", json!("Green")),
        ("color", json!(null)),
        ("field_id", json!("NOTE")),
        ("activity_id", json!("b")),
        ("extra", json!(9)),
    ] {
        let mut raw = s.state().clone();
        raw.document.activity_udf_values[1][field] = bad;
        assert!(Session::new(raw.document.clone()).is_err());
        assert!(w.save(revision, &raw).is_err());
        assert_eq!(
            w.revision_payload("DEV-INDICATOR", revision).unwrap(),
            original
);
    }
    let mut duplicate = s.document().clone();
    duplicate
.activity_udf_values
.push(duplicate.activity_udf_values[1].clone());
    assert!(Session::new(duplicate).is_err());
    let mut cross = s.document().clone();
    cross.activity_udf_values.push(json!({"kind":"sam_activity_udf_text_v1","activity_id":"B","field_id":"STATUS","text":"green"}));
    assert!(Session::new(cross).is_err());
    for field in ["activity_udf_values", "activity_udf_definitions"] {
        let mut raw = json!(s.document());
        let opaque = json!({"kind":"future_indicator","nested":{"keep":[8,3],"refs":["B"]}});
        raw[field].as_array_mut().unwrap().push(opaque.clone());
        let mut unknown = Session::new(serde_json::from_value(raw).unwrap()).unwrap();
        reject(&mut unknown, value("B", "STATUS", json!("red"), true));
        reject(&mut unknown, json!({"command":"delete_activity","id":"B"}));
        assert!(sam_commands::activity_custom_fields(unknown.document()).is_err());
        let mut store = workspace();
        unknown.save(&mut store).unwrap();
        assert_eq!(
            json!(Session::open(&store, "DEV-INDICATOR").unwrap().document())[field]
.as_array()
.unwrap()
.last(),
            Some(&opaque)
);
    }
    let mut source = s.document().clone();
    source.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(b"source"),
        bytes: b"source".to_vec(),
    });
    assert!(sam_domain::activity_udf::validate_document(&source).is_ok());
    source.activity_udf_definitions.clear();
    source.activity_udf_values.clear();
    assert!(sam_commands::activity_custom_fields(&source).is_ok());
}
