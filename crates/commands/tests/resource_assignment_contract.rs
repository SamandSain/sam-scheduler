#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use serde_json::{Value, json};
// Every command, setup and assertion alike, runs through the reviewed route that now owns
// resource-owned inputs (the same staging the CLI and shared routes use), so a refusal asserted
// below is the command's own refusal and not the generic route's "use Preview and Commit" gate.
fn apply(s: &mut Session, v: Value) -> Result<(), String> {
    reviewed_seed::try_run(s, v)
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("ASSIGN-DEV", "Assignments", "2026-11-09 08:00").unwrap())
.unwrap();
    apply(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap();
    apply(
        &mut s,
        json!({"command":"add_resource","id":"CREW","name":"Crew","resource_type":"labor"}),
)
.unwrap();
    s
}
fn assignment(cmd: &str) -> Value {
    json!({"command":cmd,"activity_id":"A","resource_id":"CREW","planned_units_hours":"0012.5000","remaining_units_hours":"15.750"})
}
fn refuse(s: &mut Session, v: Value) {
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    assert!(apply(s, v).is_err());
    assert_eq!(json!(s.state()), before);
    assert_eq!(flags, (s.dirty(), s.can_undo(), s.can_redo()));
}
#[test]
fn assignment_exact_state_cache_undo_and_noop() {
    let mut s = setup();
    s.schedule().unwrap();
    let baseline = json!(s.state());
    apply(&mut s, assignment("add_resource_assignment")).unwrap();
    let assigned = json!(s.state());
    assert!(s.state().calculation.is_none());
    assert_eq!(
        s.document().input.activities[0].resources[0],
        json!({"kind":"sam_resource_assignment_v1","resource_id":"CREW","planned_units_hours":"0012.5000","remaining_units_hours":"15.750"})
);
    s.schedule().unwrap();
    assert!(s.undo());
    assert_eq!(json!(s.state()), assigned);
    apply(&mut s, assignment("edit_resource_assignment")).unwrap();
    assert!(s.undo());
    assert_eq!(json!(s.state()), baseline);
    assert!(s.redo());
    assert_eq!(json!(s.state()), assigned);
    apply(
        &mut s,
        json!({"command":"remove_resource_assignment","activity_id":"A","resource_id":"CREW"}),
)
.unwrap();
    assert!(s.state().calculation.is_none());
    s.schedule().unwrap();
    assert_eq!(json!(s.state()), baseline);
}
#[test]
fn assignment_atomic_reference_and_decimal_refusals() {
    let mut s = setup();
    for value in ["", "-1", "+1", "1e2", ".5", "1.", " 1", "NaN", "1,5", "١"] {
        let mut v = assignment("add_resource_assignment");
        v["planned_units_hours"] = json!(value);
        refuse(&mut s, v);
    }
    let mut v = assignment("add_resource_assignment");
    v["remaining_units_hours"] = json!("1".repeat(129));
    refuse(&mut s, v);
    for field in ["activity_id", "resource_id"] {
        let mut v = assignment("add_resource_assignment");
        v[field] = json!("missing");
        refuse(&mut s, v);
    }
    refuse(&mut s, assignment("edit_resource_assignment"));
    apply(&mut s, assignment("add_resource_assignment")).unwrap();
    refuse(&mut s, assignment("add_resource_assignment"));
    refuse(&mut s, json!({"command":"delete_activity","id":"A"}));
    refuse(&mut s, json!({"command":"delete_resource","id":"CREW"}));
    refuse(
        &mut s,
        json!({"command":"edit_resource","id":"CREW","name":"Crew","resource_type":"material"}),
);
    refuse(
        &mut s,
        json!({"command":"remove_resource_assignment","activity_id":"A","resource_id":"missing"}),
);
    let rows = s.document().input.activities[0].resources.clone();
    apply(&mut s,json!({"command":"upsert_activity","previous_id":"A","id":"RENAMED","name":"Renamed","wbs":"ROOT","duration_hours":16})).unwrap();
    assert_eq!(s.document().input.activities[0].resources, rows);
}
#[test]
fn assignment_recognized_schema_validated_opaque_retained() {
    let mut s = setup();
    apply(&mut s, assignment("add_resource_assignment")).unwrap();
    let base = s.document().clone();
    for mutation in 0..4 {
        let mut d = base.clone();
        let rows = &mut d.input.activities[0].resources;
        match mutation {
            0 => rows.push(rows[0].clone()),
            1 => rows[0]["resource_id"] = json!("gone"),
            2 => rows[0]["rate"] = json!(7),
            _ => rows[0]["remaining_units_hours"] = json!("-1"),
        };
        assert!(Session::new(d).is_err());
    }
    let mut d = base.clone();
    d.input.activities[0]
.resources
.push(json!({"kind":"future","resource_id":"CREW","exact":"001.00"}));
    let mut opaque = Session::new(d.clone()).unwrap();
    refuse(&mut opaque, assignment("edit_resource_assignment"));
    refuse(
        &mut opaque,
        json!({"command":"remove_resource_assignment","activity_id":"A","resource_id":"CREW"}),
);
    refuse(
        &mut opaque,
        json!({"command":"delete_resource","id":"CREW"}),
);
    assert_eq!(json!(opaque.document()), json!(d));
}
#[test]
fn assignment_material_and_milestone_rejected_without_reinterpretation() {
    let mut s = setup();
    apply(
        &mut s,
        json!({"command":"edit_resource","id":"CREW","name":"Crew","resource_type":"material"}),
)
.unwrap();
    refuse(&mut s, assignment("add_resource_assignment"));
    apply(
        &mut s,
        json!({"command":"edit_resource","id":"CREW","name":"Crew","resource_type":"nonlabor"}),
)
.unwrap();
    apply(&mut s,json!({"command":"upsert_typed_activity","previous_id":"A","id":"A","name":"Milestone","wbs":"ROOT","duration_hours":0,"activity_type":"start_milestone"})).unwrap();
    refuse(&mut s, assignment("add_resource_assignment"));
}

#[test]
fn assignment_source_and_exchange_guards_preserve_original() {
    let mut s = setup();
    let mut original = s.document().clone();
    original.resource_directory.clear();
    let bytes = sam_exchange::project_export::export(&original, "2026-11-08", "CAD")
.unwrap()
.bytes;
    let mut d = s.document().clone();
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.clone(),
    });
    s = Session::new(d).unwrap();
    apply(&mut s, assignment("add_resource_assignment")).unwrap();
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, bytes);
    assert!(sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").is_err());
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
    let retained = String::from_utf8(bytes)
.unwrap()
.replace(
            "%E",
            "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\trsrc_id\r\n%R\t77\tCREW\r\n%E",
)
.into_bytes();
    let mut d = s.document().clone();
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&retained),
        bytes: retained.clone(),
    });
    let mut blocked = Session::new(d).unwrap();
    // r19: an assignment edit on an imported project adopts the file's resources and assignments (retainedit, f47112f9d) instead of
    // being refused; the original file stays byte for byte.
    apply(&mut blocked, assignment("edit_resource_assignment")).unwrap();
    assert_eq!(
        blocked.document().source_xer.as_ref().unwrap().bytes,
        retained
);
}
