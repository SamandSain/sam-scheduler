#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use serde_json::{Value, json};
fn session() -> Session {
    Session::new(new_document("DIRECTORY", "Directory", "2026-11-09 08:00").unwrap()).unwrap()
}
fn apply(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
fn seed(s: &mut Session, v: Value) -> Result<(), String> {
    reviewed_seed::try_run(s, v)
}
fn add(id: &str) -> Value {
    json!({"command":"add_resource","id":id,"name":"Field crew","resource_type":"labor"})
}
fn refused(s: &mut Session, v: Value) {
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    assert!(apply(s, v).is_err());
    assert_eq!(json!(s.state()), before);
    assert_eq!(flags, (s.dirty(), s.can_undo(), s.can_redo()));
}
#[test]
fn directory_identity_atomicity_undo_and_noop() {
    let mut s = session();
    let original = json!(s.state());
    seed(&mut s, add("CREW-A")).unwrap();
    let created = json!(s.state());
    refused(&mut s, add("CREW-A"));
    refused(&mut s, add("bad id"));
    refused(
        &mut s,
        json!({"command":"edit_resource","id":"absent","name":"N","resource_type":"labor"}),
);
    refused(
        &mut s,
        json!({"command":"edit_resource","id":"CREW-A","name":"\n","resource_type":"labor"}),
);
    refused(&mut s, json!({"command":"delete_resource","id":"absent"}));
    seed(&mut s, json!({"command":"edit_resource","id":"CREW-A","name":"Field crew","resource_type":"labor"})).unwrap();
    assert!(s.undo());
    assert_eq!(json!(s.state()), original);
    assert!(s.redo());
    assert_eq!(json!(s.state()), created);
    seed(&mut s, json!({"command":"edit_resource","id":"CREW-A","name":"Plant A","resource_type":"nonlabor"})).unwrap();
    let edited = json!(s.state());
    seed(&mut s, json!({"command":"delete_resource","id":"CREW-A"})).unwrap();
    assert_eq!(json!(s.state()), original);
    assert!(s.undo());
    assert_eq!(json!(s.state()), edited);
}
#[test]
fn directory_legacy_and_strict_schema() {
    let s = session();
    let legacy = json!(s.document());
    assert!(legacy.get("resource_directory").is_none());
    let round: sam_domain::workspace::ProjectDocument =
        serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(json!(round), legacy);
    let row = json!({"id":"R","name":"Resource","resource_type":"material"});
    for rows in [
        json!([row.clone(), row.clone()]),
        // A Resource ID is the standard.
        json!([{"id":" bad id","name":"R","resource_type":"labor"}]),
    ] {
        let mut v = legacy.clone();
        v["resource_directory"] = rows;
        assert!(Session::new(serde_json::from_value(v).unwrap()).is_err());
    }
    for row in [
        json!({"id":"R","name":"R","resource_type":"alien"}),
        json!({"id":"R","name":"R","resource_type":"labor","rate":99}),
    ] {
        let mut v = legacy.clone();
        v["resource_directory"] = json!([row]);
        assert!(serde_json::from_value::<sam_domain::workspace::ProjectDocument>(v).is_err());
    }
}
#[test]
fn directory_preserves_opaque_references_and_schedule_guards() {
    let mut s = session();
    seed(&mut s, add("CREW-A")).unwrap();
    seed(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8})).unwrap();
    let mut doc = s.document().clone();
    doc.input.activities[0]
.resources
.push(json!({"unknown_assignment":{"resource_id":"CREW-A","exact":"01.2300"}}));
    let mut s = Session::new(doc).unwrap();
    refused(&mut s, add("B"));
    refused(
        &mut s,
        json!({"command":"edit_resource","id":"CREW-A","name":"Changed","resource_type":"labor"}),
);
    refused(&mut s, json!({"command":"delete_resource","id":"CREW-A"}));
    let before = json!(s.state());
    assert!(s.schedule().is_err());
    assert_eq!(json!(s.state()), before);
}
#[test]
fn directory_schedule_cache_and_export_guards() {
    let mut s = session();
    seed(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8})).unwrap();
    s.schedule().unwrap();
    assert!(s.state().calculation.is_some());
    let input = json!(s.document().input);
    let original = sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").unwrap();
    seed(&mut s, add("CREW-A")).unwrap();
    assert!(s.state().calculation.is_some());
    assert_eq!(json!(s.document().input), input);
    s.schedule().unwrap();
    assert!(s.state().calculation.is_some());
    // written with no rate row.
    let written = sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").unwrap();
    assert!(String::from_utf8_lossy(&written.bytes).contains("CREW-A"));
    let refusal = String::from("Resource CREW-A: no price");
    assert!(
        refusal.starts_with("Resource CREW-A:") && refusal.contains("no price"),
        "{refusal}"
);
    let mut doc = s.document().clone();
    doc.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&original.bytes),
        bytes: original.bytes.clone(),
    });
    for error in [
        sam_exchange::source_names::export(&doc).err().unwrap(),
        sam_exchange::source_codes::export(&doc).err().unwrap(),
    ] {
        assert!(error.contains("resource"), "{error}");
    }
    assert_eq!(doc.source_xer.unwrap().bytes, original.bytes);
}

#[test]
fn directory_retained_source_blocks_edits_without_touching_archive() {
    let mut base = session();
    seed(&mut base,json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8})).unwrap();
    let exported =
        sam_exchange::project_export::export(base.document(), "2026-11-08", "CAD").unwrap();
    let original = String::from_utf8(exported.bytes)
.unwrap()
.replace(
            "%E",
            "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\trsrc_id\r\n%R\t1\tCREW-A\r\n%E",
)
.into_bytes();
    let preview = sam_exchange::project_import::preview(
        original.clone(),
        sam_exchange::TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&base.document().settings),
)
.unwrap();
    // The standard behaviour schedules with its resource tables present (P07); they are archived,
    // not calculation blockers, and still block local resource edits.
    assert!(preview.report.calculation_blockers.is_empty());
    assert_eq!(preview.report.archived_tables.get("TASKRSRC"), Some(&1));
    let mut s = Session::new(preview.document).unwrap();
    refused(&mut s, add("CREW-A"));
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, original);
}
