#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn capacity(v: Option<&str>) -> Value {
    json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":v})
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("CAP-DEV", "Capacity", "2100-01-04 08:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
);
    for (id, duration, units) in [("A", 6, "9"), ("B", 3, "1")] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":duration}),
);
        apply(
            &mut s,
            json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":units,"remaining_units_hours":units}),
);
    }
    let mut c = s.document().input.calendar.clone();
    c.id = "CAPACITY".into();
    c.work_intervals = vec![
        ["09:00".into(), "12:00".into()],
        ["13:00".into(), "16:00".into()],
    ];
    apply(&mut s, json!({"command":"add_calendar","calendar":c}));
    apply(
        &mut s,
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"CAPACITY"}),
);
    s
}
fn report(s: &Session) -> Value {
    json!(sam_commands::resource_usage(s.document()).unwrap())
}
#[test]
fn exact_simultaneous_demand_uses_separate_capacity_calendar_without_mutation() {
    let mut s = setup();
    apply(&mut s, capacity(Some("1.5")));
    s.schedule().unwrap();
    let before = json!(s.state());
    let r = report(&s);
    assert_eq!(json!(s.state()), before);
    assert_eq!(r["resources"][0]["remaining_units_hours"], "10");
    assert_eq!(r["resources"][0]["overload_units_hours"], "5/2");
    let i = &r["resources"][0]["intervals"];
    assert_eq!(i[0]["demand_units_per_hour"], "11/6");
    assert_eq!(i[0]["capacity_units_per_hour"], "0");
    assert_eq!(i[0]["start"], "2100-01-04 08:00");
    assert_eq!(i[0]["finish"], "2100-01-04 09:00");
    assert_eq!(i[1]["overload_units_per_hour"], "1/3");
}
#[test]
fn unknown_zero_clear_noop_and_undo_have_distinct_meanings() {
    let mut s = setup();
    assert!(report(&s)["resources"][0]["overload_units_hours"].is_null());
    apply(&mut s, capacity(Some("0")));
    assert_eq!(report(&s)["resources"][0]["overload_units_hours"], "10");
    s.schedule().unwrap();
    let before = json!(s.state());
    apply(&mut s, capacity(Some("0")));
    assert_eq!(json!(s.state()), before);
    apply(&mut s, capacity(None));
    assert!(s.state().calculation.is_none());
    assert!(report(&s)["resources"][0]["overload_units_hours"].is_null());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    apply(
        &mut s,
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":null}),
);
    assert!(report(&s)["resources"][0]["overload_units_hours"].is_null());
}
#[test]
fn invalid_or_opaque_edits_are_atomic_and_legacy_omission_survives() {
    let mut s = setup();
    let before = json!(s.state());
    assert!(
        serde_json::from_value::<sam_commands::Command>(
            json!({"command":"set_resource_capacity","resource_id":"R"})
)
.is_err()
);
    assert!(
        before["document"]["resource_directory"][0]
.get("capacity_units_per_hour")
.is_none()
);
    for v in ["-1", "1/2", "1e2", " 1", "0.0000000001"] {
        assert!(
            s.execute(serde_json::from_value(capacity(Some(v))).unwrap())
.is_err()
);
        assert_eq!(json!(s.state()), before);
    }
    apply(&mut s, capacity(Some("1")));
    let before = json!(s.state());
    assert!(
        s.execute(
            serde_json::from_value(
                json!({"command":"edit_resource","id":"R","name":"Crew","resource_type":"material"})
)
.unwrap()
)
.is_err()
);
    assert_eq!(json!(s.state()), before);
    let mut d = s.document().clone();
    d.input.activities[0]
.resources
.push(json!({"kind":"opaque"}));
    assert!(sam_commands::resource_usage(&d).is_err());
}

#[test]
fn resource_dependent_demand_follows_resource_calendar_and_touching_windows_do_not_overlap() {
    let mut s = setup();
    // The duration type is set before the units and rate: under the standard table (B05) a Units/Time edit
    // on Fixed Duration & Units recalculates Units, on Fixed Units/Time it recalculates Duration.
    for id in ["A", "B"] {
        apply(
            &mut s,
            json!({"command":"set_activity_work_type","activity_id":id,"activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
);
        apply(
            &mut s,
            json!({"command":"edit_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":"3","remaining_units_hours":"3"}),
);
        apply(
            &mut s,
            json!({"command":"set_assignment_fixed_rate","activity_id":id,"resource_id":"R","units_per_hour":"1.5"}),
);
    }
    apply(
        &mut s,
        json!({"command":"link","predecessor":"A","successor":"B"}),
);
    apply(&mut s, capacity(Some("1.5")));
    let r = report(&s);
    let row = &r["resources"][0];
    assert_eq!(row["remaining_units_hours"], "6");
    assert_eq!(row["overload_units_hours"], "0");
    assert_eq!(row["intervals"][0]["start"], "2100-01-04 09:00");
    for i in row["intervals"].as_array().unwrap() {
        assert_eq!(i["activity_ids"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn progressed_demand_uses_remaining_duration_and_completion_has_no_future_work() {
    let mut s = Session::new(new_document("CAP-PROGRESS", "Capacity", "2095-02-10 17:00").unwrap())
.unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"10","remaining_units_hours":"10"}),
        capacity(Some("0.5")),
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"99","remaining_units_hours":"4.75"}]}),
    ] {
        apply(&mut s, v);
    }
    let before = json!(s.state());
    let r = report(&s);
    assert_eq!(json!(s.state()), before);
    assert_eq!(r["resources"][0]["remaining_units_hours"], "19/4");
    assert_eq!(r["resources"][0]["overload_units_hours"], "7/4");
    apply(
        &mut s,
        json!({"command":"assigned_activity_progress","id":"A","status":"completed","actual_start":"2095-02-08 08:00","actual_finish":"2095-02-10 16:00","remaining_duration_hours":0,"assignments":[{"resource_id":"R","actual_units_hours":"99","remaining_units_hours":"0"}]}),
);
    let r = report(&s);
    assert_eq!(r["resources"][0]["remaining_units_hours"], "0");
    assert_eq!(r["resources"][0]["overload_units_hours"], "0");
    assert_eq!(r["resources"][0]["intervals"], json!([]));
}

#[test]
fn source_bytes_settings_and_numeric_overflow_fail_without_partial_result() {
    let mut s = setup();
    let mut clean = s.document().clone();
    clean.resource_directory.clear();
    for a in &mut clean.input.activities {
        a.resources.clear();
    }
    clean.input.additional_calendars.clear();
    let bytes = sam_exchange::project_export::export(&clean, "2100-01-04", "CAD")
.unwrap()
.bytes;
    let mut d = s.document().clone();
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.clone(),
    });
    assert!(sam_commands::resource_usage(&d).is_ok());
    let mut src = Session::new(d).unwrap();
    let before = json!(src.state());
    assert!(
        src.execute(serde_json::from_value(capacity(Some("1"))).unwrap())
.is_err()
);
    assert_eq!(json!(src.state()), before);
    assert_eq!(src.document().source_xer.as_ref().unwrap().bytes, bytes);
    // Level during scheduling is calculated since LEV-1, so usage with it on is reported.
    let mut d = s.document().clone();
    d.settings.level_during_scheduling = true;
    assert!(sam_commands::resource_usage(&d).is_ok());
    // Many relatively prime duration denominators exceed u128; never round a sum.
    for (i, duration) in [
        71, 73, 79, 83, 89, 97, 101, 103, 107, 109, 113, 127, 131, 137, 139, 149, 151, 157, 163,
        167,
    ]
.into_iter()
.enumerate()
    {
        let id = format!("P{i}");
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":duration}),
);
        apply(
            &mut s,
            json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":"1","remaining_units_hours":"1"}),
);
    }
    let before = json!(s.state());
    assert!(
        sam_commands::resource_usage(s.document())
.unwrap_err()
.contains("arithmetic")
);
    assert_eq!(json!(s.state()), before);
}
