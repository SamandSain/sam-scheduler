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
fn assign(a: &str, c: &str, v: &str, replace: bool) -> Value {
    json!({"command":"assign_activity_code","activity_id":a,"code_id":c,"value_id":v,"replace":replace})
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("ASSIGN", "Development", "2174-03-07 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}),
);
    }
    for id in ["ZONE", "TRADE"] {
        apply(
            &mut s,
            json!({"command":"save_activity_code_definition","id":id,"name":id,"max_length":8,"replace":false}),
);
        for v in ["V1", "V2"] {
            apply(
                &mut s,
                json!({"command":"save_activity_code_value","code_id":id,"value":{"id":v,"name":v,"description":""},"replace":false}),
);
        }
    }
    s.schedule().unwrap();
    s
}
#[test]
fn assignment_state_history_and_reference_guards() {
    let mut s = setup();
    let path = std::env::temp_dir().join(format!("code-assignment-{}.db", std::process::id()));
    let mut w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    let baseline = s.capture_baseline("Before assignments").unwrap();
    s.save(&mut w).unwrap();
    let original = json!(s.state());
    apply(&mut s, assign("A", "ZONE", "V1", false));
    apply(&mut s, assign("A", "TRADE", "V1", false));
    apply(&mut s, assign("B", "ZONE", "V1", false));
    let assigned = json!(s.state());
    apply(&mut s, assign("A", "ZONE", "V2", true));
    assert!(s.undo());
    assert_eq!(json!(s.state()), assigned);
    assert!(s.redo());
    for bad in [
        assign("A", "ZONE", "V2", false),
        assign("B", "TRADE", "V1", true),
        assign("a", "ZONE", "V1", false),
        assign("A", "zone", "V1", false),
        assign("A", "ZONE", "v1", true),
        assign("A", "ZONE", "missing", true),
        json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"V2"}),
        json!({"command":"delete_activity","id":"A"}),
        json!({"command":"clear_activity_code","activity_id":"B","code_id":"TRADE"}),
    ] {
        reject(&mut s, bad);
    }
    // A single Activity ID edit carries the activity's code assignments, as a renumber does.
    let mut edited = Session::new(s.document().clone()).unwrap();
    apply(&mut edited, json!({"command":"upsert_activity","previous_id":"A","id":"RENAMED","name":"A","wbs":"ROOT","duration_hours":8}));
    assert!(edited.document().activity_code_assignments.iter().all(|v| v["activity_id"] != "A"));
    assert!(edited.document().activity_code_assignments.iter().any(|v| v["activity_id"] == "RENAMED"));
    assert_eq!(json!(s.document().input), original["document"]["input"]);
    assert_eq!(json!(s.state().calculation), original["calculation"]);
    assert_eq!(
        json!(s.state().baselines[&baseline]),
        original["baselines"][&baseline]
);
    s.save(&mut w).unwrap();
    let mut stale = Session::open(&w, "ASSIGN").unwrap();
    apply(
        &mut s,
        json!({"command":"clear_activity_code","activity_id":"A","code_id":"ZONE"}),
);
    s.save(&mut w).unwrap();
    apply(&mut stale, assign("B", "ZONE", "V2", true));
    assert!(stale.save(&mut w).is_err());
    assert_eq!(
        json!(Session::open(&w, "ASSIGN").unwrap().state()),
        json!(s.state())
);
    let backup = path.with_extension("backup.db");
    w.backup(&backup).unwrap();
    assert_eq!(
        json!(
            Session::open(&Workspace::open(&backup).unwrap(), "ASSIGN")
.unwrap()
.state()
),
        json!(s.state())
);
}
#[test]
fn assignment_known_invalid_and_unknown_loss_guards() {
    let mut s = setup();
    apply(&mut s, assign("A", "ZONE", "V1", false));
    let good = s.document().clone();
    for field in ["activity_id", "code_id", "value_id"] {
        let mut doc = good.clone();
        doc.activity_code_assignments[0][field] = json!("missing");
        assert!(Session::new(doc).is_err());
    }
    let mut doc = good.clone();
    doc.activity_code_assignments
.push(doc.activity_code_assignments[0].clone());
    assert!(Session::new(doc).is_err());
    let mut doc = good.clone();
    doc.activity_code_assignments[0]["extra"] = json!(1);
    assert!(Session::new(doc).is_err());
    let unknown = json!({"kind":"future_assignment","activity":"B","nested":{"x":[9,3]}});
    let mut doc = good.clone();
    doc.activity_code_assignments.push(unknown.clone());
    let mut opaque = Session::new(doc).unwrap();
    for cmd in [
        assign("B", "ZONE", "V2", false),
        json!({"command":"delete_activity","id":"B"}),
        json!({"command":"remove_activity_code_value","code_id":"TRADE","id":"V2"}),
        json!({"command":"save_activity_code_definition","id":"NEW","name":"New","max_length":8,"replace":false}),
    ] {
        reject(&mut opaque, cmd);
    }
    assert!(sam_commands::activity_code_assignments(opaque.document()).is_err());
    assert_eq!(opaque.document().activity_code_assignments[1], unknown);
    let mut doc = good.clone();
    doc.activity_code_directory.clear();
    doc.activity_code_assignments = vec![unknown];
    let opaque_only = Session::new(doc).unwrap();
    assert!(
        sam_exchange::project_export::export(opaque_only.document(), "2174-03-07", "CAD")
.err()
.unwrap()
.contains("activity code")
);
    let mut source = good;
    source.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(b"source"),
        bytes: b"source".to_vec(),
    });
    // Since retainedit group A the codes of an imported project are typed into the document and accepted beside its source.
    assert!(sam_domain::activity_codes::validate_document(&source).is_ok());
}

#[test]
fn malformed_assignment_storage_save_is_atomic() {
    let mut s = setup();
    apply(&mut s, assign("A", "ZONE", "V1", false));
    let path = std::env::temp_dir().join(format!("code-assignment-invalid-{}.db", std::process::id()));
    let mut w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    let before = json!(w.load("ASSIGN").unwrap().state);
    for field in ["activity_id", "code_id", "value_id", "unknown_field"] {
        let mut bad = s.state().clone();
        bad.document.activity_code_assignments[0][field] = json!("missing");
        assert!(w.save(s.revision(), &bad).is_err());
        assert_eq!(json!(w.load("ASSIGN").unwrap().state), before);
    }
}
