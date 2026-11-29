use sam_commands::{Session, new_document};
use serde_json::{Value, json};
/// The desktop's own path: a resource-owned or progress change is shown as a Preview and then applied
/// exactly, as one Undo step; anything the ordinary route accepts executes directly.
fn apply(s: &mut Session, v: Value) -> Result<(), String> {
    let command: sam_commands::Command = serde_json::from_value(v).unwrap();
    match s.route_for_review(command.clone())? {
        sam_commands::ReviewRoute::Review(preview) => s.apply_review_preview(preview),
        sam_commands::ReviewRoute::Direct => s.execute(command),
    }
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("UNIT-PROGRESS", "Unit progress", "2095-02-10 17:00").unwrap())
.unwrap();
    apply(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16})).unwrap();
    // Resources and assignments are resource-owned: they enter through the reviewed resource route.
    let mut changes = vec![];
    for (id, planned) in [("R1", "0012.5000"), ("R2", "7.50")] {
        changes.push(json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}));
        changes.push(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":planned,"remaining_units_hours":planned}));
    }
    let request: sam_commands::resource_network::Request = serde_json::from_value(json!({"expected_revision":1,"changes":changes})).unwrap();
    let staged = sam_commands::resource_network::stage(sam_commands::lan::ProjectRevision { revision: 1, state: s.state().clone() }, &request).unwrap();
    let mut d = staged.document().clone();
    // The stored rate is written into the document: these two assignments' units and rate cannot
    // all hold under the standard duration-type table (B05: units = rate x duration), and the tests are about progress keeping
    // a stored rate, not about the rate edit.
    for r in &mut d.input.activities[0].resources {
        r["fixed_units_per_hour"] = json!("0.500");
    }
    Session::new(d).unwrap()
}
fn progress() -> Value {
    json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R2","actual_units_hours":"2.125","remaining_units_hours":"9.875"},{"resource_id":"R1","actual_units_hours":"15.250","remaining_units_hours":"4.750"}]})
}
fn refuse(s: &mut Session, v: Value) {
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    assert!(apply(s, v).is_err());
    assert_eq!(json!(s.state()), before);
    assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), flags);
}
#[test]
fn explicit_progress_preserves_plan_rate_identity_and_history() {
    let mut s = setup();
    s.schedule().unwrap();
    let before = json!(s.state());
    apply(&mut s, progress()).unwrap();
    let after = json!(s.state());
    assert!(s.state().calculation.is_none());
    let a = &s.document().input.activities[0];
    assert_eq!(a.resources[0]["planned_units_hours"], "0012.5000");
    assert_eq!(a.resources[0]["actual_units_hours"], "15.250");
    assert_eq!(a.resources[0]["remaining_units_hours"], "4.750");
    assert_eq!(a.resources[1]["planned_units_hours"], "7.50");
    assert_eq!(a.resources[1]["actual_units_hours"], "2.125");
    assert_eq!(a.resources[1]["remaining_units_hours"], "9.875");
    assert_eq!(a.resources[0]["fixed_units_per_hour"], "0.500");
    // Calculation admission is now covered by assignment_calculation_contract.
    assert_eq!(json!(s.state()), after);
    // The same values again change nothing: The standard behaviour accepts them silently, so nothing is refused, reviewed or undone.
    apply(&mut s, progress()).unwrap_or_else(|e| panic!("re-entering the same values is accepted: {e}"));
    assert_eq!(json!(s.state()), after);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), after);
    let reopened = Session::new(s.document().clone()).unwrap();
    assert_eq!(json!(reopened.document()), json!(s.document()));
    // Progress with its assignment actuals is written since B08 PROGRESS-C.
    assert!(sam_exchange::project_export::export(s.document(), "2095-02-10", "CAD").is_ok());
}
#[test]
fn atomic_progress_rejects_incomplete_duplicate_unknown_and_invalid_rows() {
    let mut s = setup();
    // Mode 7 (an In Progress activity with Remaining Duration 0) is no longer refused: The standard behaviour holds such activities (187 in 101 the 25.12 release
    for mode in [0, 1, 2, 3, 4, 5, 6, 8, 9] {
        let mut v = progress();
        match mode {
            0 => {
                v["assignments"].as_array_mut().unwrap().pop();
            }
            1 => v["assignments"][1]["resource_id"] = json!("R2"),
            2 => v["assignments"][1]["resource_id"] = json!("missing"),
            3 => v["assignments"][1]["actual_units_hours"] = json!("-1"),
            4 => v["assignments"][1]["remaining_units_hours"] = json!("1e2"),
            5 => v["actual_start"] = json!("2095-02-11 08:00"),
            6 => v["actual_finish"] = json!("2095-02-10 16:00"),
            8 => v["status"] = json!("unknown"),
            _ => v["id"] = json!("missing"),
        }
        refuse(&mut s, v);
    }
    let mut v = progress();
    v["remaining_duration_hours"] = json!(0);
    apply(&mut s, v).unwrap_or_else(|e| panic!("In Progress with Remaining Duration 0 is accepted as expected: {e}"));
    assert_eq!(s.document().input.activities[0].status, "in_progress");
}
#[test]
fn complete_and_reset_require_explicit_zero_units_without_inference() {
    let mut s = setup();
    apply(&mut s, progress()).unwrap();
    let mut v = progress();
    v["status"] = json!("completed");
    v["actual_finish"] = json!("2095-02-10 16:00");
    v["remaining_duration_hours"] = json!(0);
    refuse(&mut s, v.clone());
    for r in v["assignments"].as_array_mut().unwrap() {
        r["remaining_units_hours"] = json!("000.000");
    }
    apply(&mut s, v.clone()).unwrap();
    assert_eq!(
        s.document().input.activities[0].resources[0]["actual_units_hours"],
        "15.250"
);
    v["status"] = json!("not_started");
    v["actual_start"] = Value::Null;
    v["actual_finish"] = Value::Null;
    v["remaining_duration_hours"] = json!(16);
    refuse(&mut s, v.clone());
    for r in v["assignments"].as_array_mut().unwrap() {
        r["actual_units_hours"] = json!("00.000");
        r["remaining_units_hours"] = json!("21.25");
    }
    apply(&mut s, v).unwrap();
    assert_eq!(
        s.document().input.activities[0].remaining_duration_hours,
        None
);
    assert_eq!(
        s.document().input.activities[0].resources[0]["actual_units_hours"],
        "00.000"
);
    s.schedule().unwrap();
}
#[test]
fn schema_and_legacy_edits_do_not_drop_or_bypass_actuals() {
    let mut s = setup();
    let legacy = s.document().clone();
    assert!(
        legacy.input.activities[0].resources[0]
.get("actual_units_hours")
.is_none()
);
    apply(&mut s, progress()).unwrap();
    for cmd in ["edit_resource_assignment", "add_resource_assignment"] {
        refuse(
            &mut s,
            json!({"command":cmd,"activity_id":"A","resource_id":"R1","planned_units_hours":"2","remaining_units_hours":"4"}),
);
    }
    refuse(
        &mut s,
        json!({"command":"activity_progress","id":"A","status":"not_started","actual_start":null,"actual_finish":null,"remaining_duration_hours":16}),
);
    for mode in 0..4 {
        let mut d = s.document().clone();
        let a = &mut d.input.activities[0];
        match mode {
            0 => {
                a.resources[0]
.as_object_mut()
.unwrap()
.remove("actual_units_hours");
            }
            1 => a.resources[0]["actual_units_hours"] = json!("-1"),
            2 => a.remaining_duration_hours = None,
            _ => a.status = "not_started".into(),
        }
        assert!(Session::new(d).is_err());
    }
    let mut d = legacy;
    d.input.activities[0].resources[0]["actual_units_hours"] = json!("0.00");
    let mut zero = Session::new(d).unwrap();
    apply(&mut zero,json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R1","planned_units_hours":"20","remaining_units_hours":"22"})).unwrap();
    assert_eq!(
        zero.document().input.activities[0].resources[0]["actual_units_hours"],
        "0.00"
);
}

#[test]
fn source_unknown_constraint_and_resource_dependent_guards_stay_closed() {
    let base = setup().document().clone();
    for mode in 0..4 {
        let mut d = base.clone();
        match mode {
            0 => {
                let mut empty = d.clone();
                empty.input.activities[0].resources.clear();
                empty.resource_directory.clear();
                let bytes = sam_exchange::project_export::export(&empty, "2095-02-10", "CAD")
.unwrap()
.bytes;
                d.source_xer = Some(sam_domain::workspace::XerSource {
                    sha256: sam_domain::sha256(&bytes),
                    encoding: "windows1252".into(),
                    bytes,
                });
            }
            1 => d.input.activities[0]
.resources
.push(json!({"kind":"future","opaque":"keep"})),
            2 => d.input.activities[0]
.constraints
.push(json!({"kind":"future"})),
            _ => {
                d.input.activities[0].activity_type = "resource_dependent".into();
                d.input.activities[0].duration_type = "fixed_units_per_time".into();
            }
        }
        let mut s = Session::new(d).unwrap();
        if mode == 2 {
            // On the rules progress is independent of constraints (E3 retired the legacy
            // progress-with-constraint refusal): it is accepted and the opaque record is kept
            // exactly, while the schedule still refuses to read it.
            let kept = s.document().input.activities[0].constraints.clone();
            apply(&mut s, progress()).unwrap();
            assert_eq!(s.document().input.activities[0].constraints, kept);
            assert!(s.schedule().is_err());
            continue;
        }
        if mode == 3 {
            // RD-2 (assignments::require_assigned_progress): a Resource Dependent activity takes
            // assignment progress as a task does; its type and assignments are kept.
            let resources = s.document().input.activities[0].resources.len();
            apply(&mut s, progress()).unwrap();
            let a = &s.document().input.activities[0];
            assert_eq!(a.activity_type, "resource_dependent");
            assert_eq!(a.status, "in_progress");
            assert_eq!(a.resources.len(), resources);
            continue;
        }
        refuse(&mut s, progress());
    }
    let mut s = setup();
    apply(&mut s, progress()).unwrap();
    let bytes = serde_json::to_vec(s.document()).unwrap();
    assert!(sam_commands::preview_saved_resource_rates(&bytes, "A").is_err());
    let mut d = base;
    d.input.activities[0].resources[0]["actual_units_hours"] = json!("1");
    assert!(sam_engine::validate_resource_calculation(&d.input, &d.resource_directory).is_err());
}
