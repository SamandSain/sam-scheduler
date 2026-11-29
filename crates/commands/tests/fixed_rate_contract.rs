#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, new_document, preview_saved_resource_rates};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn rate(value: Value) -> Value {
    json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":value})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("RATE", "Rates", "2067-01-03 08:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
);
    apply(
        &mut s,
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
);
    apply(
        &mut s,
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
);
    apply(
        &mut s,
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12.00","remaining_units_hours":"6.000"}),
);
    // Fixed Units before the rate: under the standard table (B05) a Units/Time edit then keeps Units and sets Duration.
    apply(&mut s, json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_units"}));
    s
}
fn refuse(s: &mut Session, v: Value, reason: &str) {
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    let err = s.execute(serde_json::from_value(v).unwrap()).unwrap_err();
    assert!(err.contains(reason), "{err}");
    assert_eq!(json!(s.state()), before);
    assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), flags);
}
#[test]
fn fixed_rate_preserves_legacy_inputs_history_and_schedule_meaning() {
    let mut s = setup();
    s.schedule().unwrap();
    let old = json!(s.state());
    assert!(
        s.document().input.activities[0].resources[0]
.get("fixed_units_per_hour")
.is_none()
);
    apply(&mut s, rate(json!("01.500")));
    assert!(s.state().calculation.is_none());
    let assigned = json!(s.state());
    apply(&mut s, rate(json!("01.500")));
    assert_eq!(json!(s.state()), assigned);
    assert!(s.undo());
    assert_eq!(json!(s.state()), old);
    assert!(s.redo());
    assert_eq!(json!(s.state()), assigned);
    let preview =
        preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A").unwrap();
    let w = &preview.preview.assignment_windows[0];
    assert_eq!(w.planned_work_hours, 8);
    assert_eq!(w.remaining_work_hours, 4);
    assert_eq!(w.units_per_hour, "01.500");
    s.schedule().unwrap();
    assert_eq!(
        json!(s.state().calculation.as_ref().unwrap().activities),
        old["calculation"]["activities"]
);
    let before = s.document().input.activities[0].clone();
    apply(
        &mut s,
        json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"15.00","remaining_units_hours":"06.00"}),
);
    assert_eq!(
        s.document().input.activities[0].resources[0]["fixed_units_per_hour"],
        "01.500"
);
    // On Fixed Units a Units edit recalculates the Duration (the standard table, B05): 15 units at 1.5 an hour is 10 hours
    //.
    assert_ne!(before.duration_hours.minutes(), 600);
    assert_eq!(s.document().input.activities[0].duration_hours.minutes(), 600);
    assert_eq!(
        s.document().input.activities[0].activity_type,
        before.activity_type
);
    apply(&mut s, rate(Value::Null));
    assert!(
        s.document().input.activities[0].resources[0]
.get("fixed_units_per_hour")
.is_none()
);
    assert!(
        preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A")
.unwrap_err()
.contains("missing saved fixed rate")
);
}
#[test]
fn fixed_rate_refusals_and_exact_storage_do_not_claim_preview_support() {
    let mut s = setup();
    apply(&mut s, rate(json!("1.5")));
    assert!(s.undo());
    for bad in [
        "", "0", "00.000", "-1", "+1", "1e2", " 1", "1.", ".5", "1,2", "NaN",
    ] {
        refuse(&mut s, rate(json!(bad)), "positive unsigned decimal");
    }
    refuse(
        &mut s,
        rate(json!("1".repeat(129))),
        "positive unsigned decimal",
);
    let mut cmd = rate(json!("1"));
    cmd.as_object_mut().unwrap().remove("units_per_hour");
    assert!(serde_json::from_value::<sam_commands::Command>(cmd).is_err());
    let mut cmd = rate(json!("1"));
    cmd["resource_id"] = json!("absent");
    refuse(&mut s, cmd, "not assigned");
    // On Fixed Units the rate sets the Duration, which must come out in whole hours: 12 units at 2.5 is refused at the
    // edit itself, not later at the preview.
    refuse(&mut s, rate(json!("2.5")), "whole-hour Duration");
    apply(&mut s, rate(json!("1.5")));
    apply(
        &mut s,
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":null}),
);
    assert!(
        preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A")
.unwrap_err()
.contains("explicitly assigned")
);
    // On Fixed Units the rate edit calculates the Duration at once (the standard table, B05), so a rate past the exact
    // precision is refused at the edit.
    refuse(&mut s, rate(json!("0.0000000001")), "Exact cost inputs");
    let mut d = s.document().clone();
    // tfR2: a stored zero Units/Time is a held value since xerformat3 (files carry it); a signed one is still refused.
    let mut zero = d.clone();
    zero.input.activities[0].resources[0]["fixed_units_per_hour"] = json!("0");
    assert!(Session::new(zero).is_ok());
    d.input.activities[0].resources[0]["fixed_units_per_hour"] = json!("-1");
    assert!(Session::new(d).is_err());
}
#[test]
fn fixed_rate_source_opaque_export_and_conversion_guards() {
    let mut s = setup();
    let mut plain = s.document().clone();
    plain.resource_directory.clear();
    plain.input.activities[0].resources.clear();
    let bytes = sam_exchange::project_export::export(&plain, "2026-11-08", "CAD")
.unwrap()
.bytes;
    let mut source = s.document().clone();
    source.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.clone(),
    });
    let mut source = Session::new(source).unwrap();
    // retainedit f47112f9: an imported project writes back only added resource and role assignments.
    refuse(&mut source, rate(json!("1.5")), "require Preview and Commit");
    assert_eq!(source.document().source_xer.as_ref().unwrap().bytes, bytes);
    let mut d = s.document().clone();
    d.input.activities[0]
.resources
.push(json!({"kind":"opaque","bytes":"01.20"}));
    let mut opaque = Session::new(d).unwrap();
    refuse(&mut opaque, rate(json!("1.5")), "read only");
    apply(&mut s, rate(json!("1.5")));
    // A fixed units per hour is written on TASKRSRC (X2b, B18).
    assert!(sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").is_ok());
    refuse(
        &mut s,
        json!({"command":"upsert_typed_activity","previous_id":"A","id":"A","name":"A","wbs":"ROOT","duration_hours":8,"activity_type":"resource_dependent"}),
        // changes Activity Type to Resource Dependent (row 92); the change is a Resource Dependent edit, reviewed.
        "require Preview and Commit",
);
}

#[test]
fn fixed_rate_sqlite_conflict_backup_and_recovery() {
    let _test_temp = test_temp::TempDir::new();
    let root = _test_temp.path();
    std::fs::create_dir_all(&root).unwrap();
    let stamp = std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos();
    let mut store =
        sam_storage::Workspace::create(&root.join(format!("fixed-rate-{stamp}.db"))).unwrap();
    let mut s = setup();
    let legacy = json!(s.document());
    s.save(&mut store).unwrap();
    let old = s.revision();
    let mut concurrent = Session::open(&store, "RATE").unwrap();
    apply(&mut s, rate(json!("01.500")));
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let saved = json!(s.state());
    apply(&mut concurrent, rate(json!("3.00")));
    let local = json!(concurrent.state());
    assert!(
        concurrent
.save(&mut store)
.unwrap_err()
.to_lowercase()
.contains("conflict")
);
    assert_eq!(json!(concurrent.state()), local);
    assert_eq!(json!(Session::open(&store, "RATE").unwrap().state()), saved);
    let backup = root.join(format!("fixed-rate-backup-{stamp}.db"));
    store.backup(&backup).unwrap();
    let backup = sam_storage::Workspace::open(&backup).unwrap();
    assert_eq!(
        json!(Session::open(&backup, "RATE").unwrap().state()),
        saved
);
    let mut recovered = Session::recover(&store, "RATE", old).unwrap();
    recovered.save(&mut store).unwrap();
    assert_eq!(
        json!(Session::open(&store, "RATE").unwrap().document()),
        legacy
);
    assert_eq!(
        json!(Session::open(&backup, "RATE").unwrap().state()),
        saved
);
}
