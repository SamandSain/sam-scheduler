//! A Remaining Duration entered on an In Progress Resource Dependent activity: its driving assignments follow the standard
//! duration-type rule on their remaining side (rdalap2 fix round,; `sam_engine::remaining_after_duration_edit`,
//! the table in `sam_domain::duration_types`). Written in the fix round, run at the end of the build.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}

/// A (8 h) with crew R: 12 planned units, 6 remaining at 1.5 an hour (4 h left), made Resource Dependent of `duration_type`
/// and started through its assignments (the reviewed route: a started assignment carries its Actual units).
fn setup(duration_type: &str) -> Session {
    let mut s = Session::new(new_document("RDREM", "RD remaining", "2069-01-07 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"project_details","name":"RD remaining","planned_start":"2069-01-07 08:00","data_date":"2069-01-08 08:00"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12","remaining_units_hours":"6"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1.5"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":duration_type}),
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2069-01-07 08:00","actual_finish":null,
            "remaining_duration_hours":4,"assignments":[{"resource_id":"R","actual_units_hours":"6","remaining_units_hours":"6"}]}),
    ] {
        apply(&mut s, c);
    }
    s
}

fn enter_remaining(s: &mut Session, hours: u32) {
    // A Resource Dependent activity changes through the reviewed route (the gate: Preview and Commit).
    apply(s, json!({"command":"activity_progress","id":"A","status":"in_progress",
        "actual_start":"2069-01-07 08:00","actual_finish":null,"remaining_duration_hours":hours}));
}

fn assignment(s: &Session) -> sam_domain::assignments::ResourceAssignment {
    let a = s.document().input.activities.iter().find(|a| a.id == "A").unwrap();
    sam_domain::assignments::ResourceAssignment::read(&a.resources[0]).unwrap()
}

#[test]
fn units_held_types_take_a_new_remaining_units_per_time() {
    for kind in ["fixed_duration_and_units", "fixed_units"] {
        let mut s = setup(kind);
        enter_remaining(&mut s, 3);
        let row = assignment(&s);
        assert_eq!(row.remaining_units_hours, "6", "{kind}: the remaining units stay");
        assert_eq!(row.remaining_units_per_hour.as_deref(), Some("2"), "{kind}: 6 units over 3 h");
        assert_eq!(row.fixed_units_per_hour.as_deref(), Some("1.5"), "{kind}: the planned Units/Time stays");
    }
}

#[test]
fn rate_held_types_take_new_remaining_units() {
    for kind in ["fixed_units_per_time", "fixed_duration"] {
        let mut s = setup(kind);
        enter_remaining(&mut s, 3);
        let row = assignment(&s);
        assert_eq!(row.remaining_units_hours, "4.5", "{kind}: 1.5 an hour over 3 h");
        assert_eq!(row.remaining_units_per_hour, None, "{kind}: the Units/Time is the planned one");
    }
}

#[test]
fn the_same_remaining_duration_changes_nothing() {
    let mut s = setup("fixed_duration_and_units");
    enter_remaining(&mut s, 4);
    let row = assignment(&s);
    assert_eq!((row.remaining_units_hours.as_str(), row.remaining_units_per_hour.as_deref()), ("6", None));
}
