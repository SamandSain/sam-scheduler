use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn session() -> Session {
    Session::new(new_document("CODES", "Code directory", "2170-02-05 08:00").unwrap()).unwrap()
}
fn store() -> Workspace {
    Workspace::create(&std::env::temp_dir().join(format!(
        "codes-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
)))
.unwrap()
}
fn definition(id: &str, name: &str, max_length: u16, replace: bool) -> Value {
    json!({"command":"save_activity_code_definition","id":id,"name":name,"max_length":max_length,"replace":replace})
}
fn value(code: &str, id: &str, name: &str, replace: bool) -> Value {
    json!({"command":"save_activity_code_value","code_id":code,"value":{"id":id,"name":name,"description":"Original description"},"replace":replace})
}
fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn reject(s: &mut Session, v: Value) {
    let before = json!(s.state());
    assert!(s.execute(serde_json::from_value(v).unwrap()).is_err());
    assert_eq!(json!(s.state()), before);
}
#[test]
fn directory_preserves_values_calculation_history_and_concurrent_edits() {
    let mut s = session();
    let mut w = store();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),
);
    s.schedule().unwrap();
    let original = json!(s.state());
    assert!(
        original["document"]
.get("activity_code_directory")
.is_none()
);
    apply(&mut s, definition("AREA", "Area", 3, false));
    apply(&mut s, value("AREA", "V1", "N-1", false));
    s.save(&mut w).unwrap();
    let baseline = s.capture_baseline("Code snapshot").unwrap();
    s.save(&mut w).unwrap();
    let frozen = json!(s.state().baselines[&baseline]);
    let mut stale = Session::open(&w, "CODES").unwrap();
    // A second working copy of the same project edits definitions directly (the accepted working-copy exception).
    stale.allow_direct_family_editing();
    let before = json!(s.state());
    apply(&mut s, definition("AREA", "Location", 4, true));
    assert_eq!(json!(s.state().calculation), original["calculation"]);
    assert_eq!(json!(s.document().input), original["document"]["input"]);
    assert_eq!(
        s.document().activity_code_directory[0]["values"],
        before["document"]["activity_code_directory"][0]["values"]
);
    assert_eq!(json!(s.state().baselines[&baseline]), frozen);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    s.save(&mut w).unwrap();
    apply(&mut stale, definition("AREA", "Stale", 5, true));
    assert!(stale.save(&mut w).is_err());
    assert_eq!(
        json!(Session::open(&w, "CODES").unwrap().state()),
        json!(s.state())
);
    let backup = w.path().with_extension("copy.db");
    w.backup(&backup).unwrap();
    assert_eq!(
        json!(
            Session::open(&Workspace::open(&backup).unwrap(), "CODES")
.unwrap()
.state()
),
        json!(s.state())
);
}
#[test]
fn directory_collisions_length_references_and_explicit_removal_are_atomic() {
    let mut s = session();
    apply(&mut s, definition("AREA", "Area", 3, false));
    apply(&mut s, value("AREA", "V1", "N-1", false));
    for v in [
        definition("area", "Other", 3, false),
        definition("X", "aREa", 3, false),
        definition("AREA", "Area", 2, true),
        definition("AREA", "Area", 0, true),
        definition("AREA", "Area", 256, true),
        definition("AREA", " area ", 3, true),
        definition("AREA", "Again", 3, false),
        definition("unknown", "Area2", 3, true),
        value("area", "V2", "S", false),
        value("AREA", "V1", "S", false),
        value("AREA", "v1", "S", false),
        value("AREA", "V2", "n-1", false),
        value("AREA", "V2", "Long", false),
        value("AREA", "V2", "S", true),
        value("AREA", "V2", " S", false),
        value("AREA", "V2", "\n", false),
        json!({"command":"remove_activity_code_definition","id":"AREA"}),
        json!({"command":"remove_activity_code_value","code_id":"AREA","id":"missing"}),
    ] {
        reject(&mut s, v);
    }
    apply(&mut s, definition("TRADE", "Trade", 3, false));
    apply(&mut s, value("TRADE", "V1", "N-1", false)); // scoped duplicate is legitimate
    apply(&mut s, value("AREA", "V1", "北🌿", true)); // two Unicode scalars, not seven bytes
    apply(&mut s, definition("AREA", "Area", 2, true));
    reject(&mut s, definition("AREA", "Area", 1, true));
    apply(
        &mut s,
        json!({"command":"remove_activity_code_value","code_id":"AREA","id":"V1"}),
);
    apply(
        &mut s,
        json!({"command":"remove_activity_code_definition","id":"AREA"}),
);
    assert_eq!(s.document().activity_code_directory.len(), 1);
    assert_eq!(s.document().activity_code_directory[0]["id"], "TRADE");
}
#[test]
fn directory_opaque_and_malformed_storage_source_and_lossy_export_guards() {
    let mut s = session();
    let mut w = store();
    apply(&mut s, definition("AREA", "Area", 3, false));
    let good = s.document().clone();
    // Activity code types are written to XER (ACTVTYPE) since X-A2.
    let written = sam_exchange::project_export::export(&good, "2170-02-05", "CAD").unwrap();
    assert!(String::from_utf8_lossy(&written.bytes).contains("ACTVTYPE"));
    let opaque = json!({"kind":"future_codes","references":["AREA"],"nested":{"unknown":123}});
    let mut doc = good.clone();
    doc.activity_code_directory.push(opaque.clone());
    let mut unknown = Session::new(doc).unwrap();
    unknown.save(&mut w).unwrap();
    reject(&mut unknown, definition("AREA", "Changed", 3, true));
    assert!(sam_domain::activity_codes::edit_document(unknown.document()).is_err());
    assert_eq!(
        Session::open(&w, "CODES")
.unwrap()
.document()
.activity_code_directory[1],
        opaque
);
    let export = w.path().with_extension("sam.json");
    unknown.export_project(&export).unwrap();
    assert_eq!(
        sam_commands::import_project(&export)
.unwrap()
.activity_code_directory[1],
        opaque
);
    let before = json!(w.load("CODES").unwrap().state);
    let mut broken = unknown.state().clone();
    broken.document.activity_code_directory[0]["extra"] = json!(1);
    assert!(w.save(unknown.revision(), &broken).is_err());
    assert_eq!(json!(w.load("CODES").unwrap().state), before);
    let mut source = new_document("SOURCE", "Source", "2170-02-05 08:00").unwrap();
    source.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(b"source"),
        bytes: b"source".to_vec(),
    });
    // Since retainedit group A the codes of an imported project are typed beside its retained source.
    assert!(sam_domain::activity_codes::edit_document(&source).is_ok());
    source.activity_code_directory = good.activity_code_directory;
    // r19: typed beside the retained source is allowed, so the same document validates.
    assert!(sam_domain::activity_codes::validate_document(&source).is_ok());
    let mut extra = value("AREA", "V2", "N", false);
    extra["value"]["parent"] = json!("V1");
    assert!(serde_json::from_value::<sam_commands::Command>(extra).is_err());
}
