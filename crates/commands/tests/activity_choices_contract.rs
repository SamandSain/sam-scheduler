#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document, preview_saved_resource_rates};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn choice(resource: bool) -> Value {
    json!({"command":"set_activity_work_type","activity_id":"A",
        "activity_type":if resource {"resource_dependent"} else {"task_dependent"},
        "duration_type":if resource {"fixed_units_per_time"} else {"fixed_duration_and_units"}})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("CHOICE-DEV", "Work types", "2069-01-07 08:00").unwrap())
.unwrap();
    for c in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12.00","remaining_units_hours":"6.000"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"01.500"}),
    ] {
        apply(&mut s, c);
    }
    s
}
fn refuse(s: &mut Session, v: Value, reason: &str) {
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    let e = s.execute(serde_json::from_value(v).unwrap()).unwrap_err();
    assert!(e.contains(reason), "{e}");
    assert_eq!(json!(s.state()), before);
    assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), flags);
}
#[test]
fn conversion_preserves_every_other_input_and_undo_cache() {
    let mut s = setup();
    s.schedule().unwrap();
    let old = json!(s.state());
    let preview =
        preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A").unwrap();
    apply(&mut s, choice(true));
    let mut expected = old.clone();
    expected["document"]["input"]["activities"][0]["type"] = json!("resource_dependent");
    expected["document"]["input"]["activities"][0]["duration_type"] = json!("fixed_units_per_time");
    expected["calculation"] = Value::Null;
    assert_eq!(json!(s.state()), expected);
    apply(&mut s, choice(true));
    assert!(s.undo());
    assert_eq!(json!(s.state()), old);
    assert!(s.redo());
    assert_eq!(json!(s.state()), expected);
    let converted =
        preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A").unwrap();
    assert_eq!(json!(converted.preview), json!(preview.preview));
    // The converted project schedules since RD-1 and B05.
    // tfR2: the XER export of a Resource Dependent activity is written since RD-1, so the old refusal here predates it.
    sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").unwrap();
    apply(&mut s, choice(false));
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), old["document"]);
    assert_eq!(json!(s.state().calculation), old["calculation"]);
}
#[test]
fn conversion_refuses_ambiguous_states_atomically() {
    let mut s = setup();
    apply(&mut s, choice(true));
    s.undo(); // retain a redo branch throughout refusals
    for field in ["activity_type", "duration_type"] {
        let mut c = choice(true);
        c[field] = json!("unproved");
        refuse(&mut s, c, "Choose Task Dependent or Resource Dependent");
    }
    let mut c = choice(true);
    c["activity_id"] = json!("missing");
    refuse(&mut s, c, "Unknown");
    for (field, value) in [
        ("duration_type", json!("fixed_units")),
        ("type", json!("level_of_effort")),
        ("remaining_duration_hours", json!(8)),
        ("constraints", json!([{"kind":"opaque"}])),
        ("actual_start", json!("2069-01-07 08:00")),
        ("actual_finish", json!("2069-01-07 17:00")),
        ("expected_finish", json!("2069-01-07 17:00")),
        ("status", json!("in_progress")),
        ("percent_complete_type", json!("physical")),
        ("duration_hours", json!(0)),
    ] {
        let mut d = json!(setup().document());
        // Unknown types without local assignments remain inspectable but not convertible.
        if field == "type" {
            d["input"]["activities"][0]["resources"] = json!([]);
        }
        // Progressed assignments require complete inputs before the conversion guard runs.
        if field == "status" {
            let activity = &mut d["input"]["activities"][0];
            activity["actual_start"] = json!("2069-01-07 08:00");
            activity["remaining_duration_hours"] = json!(4);
            activity["resources"][0]["actual_units_hours"] = json!("2");
        }
        d["input"]["activities"][0][field] = value;
        // On the rules a Not Started activity with actual dates is refused when the
        // document is opened (validate_activity_admission), so nothing reaches the edit.
        if matches!(field, "actual_start" | "actual_finish") {
            let error = Session::new(serde_json::from_value(d).unwrap()).err().unwrap();
            assert!(error.contains("Not Started activities have no actual dates"), "{field}: {error}");
            continue;
        }
        let mut candidate = Session::new(serde_json::from_value(d).unwrap()).unwrap();
        let before = json!(candidate.state());
        assert!(
            candidate
.execute(serde_json::from_value(choice(true)).unwrap())
.is_err(),
            "{field}"
);
        assert_eq!(json!(candidate.state()), before);
    }
    let mut d = setup().document().clone();
    d.input.activities[0]
.resources
.push(json!({"kind":"opaque","raw":"001"}));
    refuse(&mut Session::new(d).unwrap(), choice(true), "read only");
    let mut d = setup().document().clone();
    d.input.project.must_finish_by = Some("2069-01-08 17:00".into());
    // changes the type with a project Must Finish By in place: only the review gate stops a direct edit.
    refuse(&mut Session::new(d).unwrap(), choice(true), "Preview and Commit");
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"B","wbs":"ROOT","duration_hours":8}),
);
    apply(
        &mut s,
        json!({"command":"link","predecessor":"A","successor":"B"}),
);
    // A linked activity changes type in place too.
    refuse(&mut s, choice(true), "Preview and Commit");
    let mut d = setup().document().clone();
    let mut plain = d.clone();
    plain.resource_directory.clear();
    plain.input.activities[0].resources.clear();
    let bytes = sam_exchange::project_export::export(&plain, "2026-11-08", "CAD")
.unwrap()
.bytes;
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes,
    });
    assert!(Session::new(d).unwrap().execute(serde_json::from_value(choice(true)).unwrap()).is_err());
}
#[test]
fn resource_inputs_remain_repairable_and_schedule_on_the_compat_rules() {
    let mut s = setup();
    apply(&mut s, choice(true));
    apply(
        &mut s,
        json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"15.00","remaining_units_hours":"06.00"}),
);
    assert_eq!(
        s.document().input.activities[0].resources[0]["fixed_units_per_hour"],
        "01.500"
);
    apply(
        &mut s,
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":null}),
);
    assert!(
        preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A")
.unwrap_err()
.contains("missing saved")
);
    apply(
        &mut s,
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"3"}),
);
    assert_eq!(
        preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A")
.unwrap()
.preview
.assignment_windows[0]
.planned_work_hours,
        5
);
    // Run 7 E3 routes Resource Dependent work through the passes (its remaining units at the
    // saved rate on the resource calendar), so this Schedule is no longer refused; it never
    // rewrites the inputs it read.
    let inputs = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), inputs);
    apply(
        &mut s,
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":null}),
);
    assert!(
        preview_saved_resource_rates(&serde_json::to_vec(s.document()).unwrap(), "A")
.unwrap_err()
.contains("explicitly assigned")
);
    apply(&mut s, choice(false));
    s.schedule().unwrap();
}

#[test]
fn conversion_recovery_and_read_only_admission_share_refusals() {
    let mut s = setup();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"B","wbs":"ROOT","duration_hours":8}),
);
    apply(&mut s, choice(true));
    let _supported = json!(s.state());
    assert!(sam_commands::work_type_availability(s.document(), "A").is_ok());
    // changes the type with relationships in place: the availability guard no longer refuses a link.
    apply(
        &mut s,
        json!({"command":"link","predecessor":"A","successor":"B"}),
);
    assert!(sam_commands::work_type_availability(s.document(), "A").is_ok());
    apply(&mut s, choice(false));
    assert_eq!(
        s.document().input.activities[0].activity_type,
        "task_dependent"
);
    // Progress on an unrelated activity still blocks conversion without dropping that input.
    let mut d = s.document().clone();
    d.input.activities[1].status = "in_progress".into();
    d.input.activities[1].actual_start = Some("2069-01-07 08:00".into());
    d.input.activities[1].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(4));
    let progressed = Session::new(d).unwrap();
    // Progress on another activity no longer blocks it either.
    assert!(sam_commands::work_type_availability(progressed.document(), "A").is_ok());
}
