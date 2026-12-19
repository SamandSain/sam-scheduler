#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, dated_costs, new_document};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn prices(rows: Value) -> Value {
    json!({"command":"set_dated_resource_prices","resource_id":"R","prices":rows})
}
fn row(at: &str, amount: &str) -> Value {
    json!({"effective":at,"price_per_hour":{"currency":"CAD","amount":amount}})
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("DATED", "Dated costs", "2095-02-10 17:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"99.125","remaining_units_hours":"4.75"}]}),
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"currency":"CAD","amount":"3.001"}}),
    ] {
        apply(&mut s, v);
    }
    s
}
#[test]
fn dated_remaining_is_exact_and_actual_and_planned_inputs_are_preserved() {
    let mut s = setup();
    apply(
        &mut s,
        prices(json!([
            row("2095-02-01 00:00", "0.125"),
            row("2095-02-11 10:00", "0.275")
        ])),
);
    let before = json!(s.state());
    let report = dated_costs(s.document()).unwrap();
    let a = &report.assignments[0];
    // Six hours: two at 1/8 and four at 11/40. Each hour carries 19/24 units.
    assert_eq!(a.remaining.as_ref().unwrap().amount, "171/160");
    assert_eq!(a.at_completion.as_ref().unwrap().amount, "16279/4000");
    assert_eq!(a.intervals[0].start, "2095-02-11 08:00");
    assert_eq!(
        a.intervals[2].price_per_hour.as_ref().unwrap().amount,
        "0.275"
);
    assert_eq!(a.actual.as_ref().unwrap().amount, "3.001");
    assert_eq!(json!(s.state()), before);
    s.schedule().unwrap();
    let flat: Value = serde_json::from_str(
        &s.state().calculation.as_ref().unwrap().activities[0].values["sam_resource_costs_v1"],
)
.unwrap();
    assert!(flat[0]["planned"].is_null() && flat[0]["remaining"].is_null());
    assert!(flat[0]["note"].as_str().unwrap().contains("dated-costs"));
    assert_eq!(
        s.document().input.activities[0].resources[0]["planned_units_hours"],
        "12.5"
);
}
#[test]
fn missing_prefix_currency_mismatch_and_zero_work_have_explicit_meanings() {
    let mut s = setup();
    apply(&mut s, prices(json!([row("2095-02-11 10:00", "0")])));
    let r = dated_costs(s.document()).unwrap();
    assert!(r.assignments[0].remaining.is_none());
    assert!(r.assignments[0].intervals[0].cost.is_none());
    apply(&mut s, prices(json!([row("2095-02-01 00:00", "0")])));
    assert_eq!(
        dated_costs(s.document()).unwrap().assignments[0]
.remaining
.as_ref()
.unwrap()
.amount,
        "0"
);
    let mut usd = row("2095-02-01 00:00", "0.1");
    usd["price_per_hour"]["currency"] = json!("USD");
    apply(&mut s, prices(json!([usd])));
    let r = dated_costs(s.document()).unwrap();
    assert!(r.assignments[0].remaining.is_some() && r.assignments[0].at_completion.is_none());
    apply(
        &mut s,
        json!({"command":"assigned_activity_progress","id":"A","status":"completed","actual_start":"2095-02-08 08:00","actual_finish":"2095-02-10 16:00","remaining_duration_hours":0,"assignments":[{"resource_id":"R","actual_units_hours":"99.125","remaining_units_hours":"0"}]}),
);
    apply(&mut s, prices(json!([row("2096-01-01 00:00", "1")])));
    let r = dated_costs(s.document()).unwrap();
    assert!(r.assignments[0].intervals.is_empty());
    assert_eq!(
        r.assignments[0].at_completion.as_ref().unwrap().amount,
        "3001/1000"
);
    apply(&mut s, prices(json!([])));
    assert!(
        dated_costs(s.document()).unwrap().assignments[0]
.remaining
.is_none()
);
}
#[test]
fn invalid_tables_and_mode_collisions_refuse_atomically_with_undo() {
    let mut s = setup();
    let before = json!(s.state());
    let mut mixed = row("2095-02-12 00:00", "1");
    mixed["price_per_hour"]["currency"] = json!("USD");
    for rows in [
        json!([row("2095-02-01 00:30", "1")]),
        json!([row("1899-01-01 00:00", "1")]),
        json!([row("2095-02-01 00:00", "-1")]),
        json!([row("2095-02-01 00:00", "1"), row("2095-02-01 00:00", "2")]),
        json!([row("2095-02-02 00:00", "1"), row("2095-02-01 00:00", "2")]),
        json!([row("2095-02-01 00:00", "1"), mixed]),
    ] {
        assert!(
            s.execute(serde_json::from_value(prices(rows)).unwrap())
.is_err()
);
        assert_eq!(json!(s.state()), before);
    }
    assert!(
        serde_json::from_value::<sam_commands::Command>(
            json!({"command":"set_dated_resource_prices","resource_id":"R"})
)
.is_err()
);
    apply(&mut s, prices(json!([row("2095-02-01 00:00", "1")])));
    let saved = json!(s.state());
    assert!(s.execute(serde_json::from_value(json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"2"}})).unwrap()).is_err());
    assert_eq!(json!(s.state()), saved);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), saved);
    let mut d = s.document().clone();
    d.resource_directory[0].resource_type = sam_domain::workspace::ResourceType::Material;
    assert!(Session::new(d).is_err());
}
#[test]
fn source_and_opaque_guards_keep_original_bytes() {
    let mut s = setup();
    let mut clean =
        Session::new(new_document("SOURCE", "Source", "2095-02-10 17:00").unwrap()).unwrap();
    apply(
        &mut clean,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Source task","wbs":"ROOT","duration_hours":8}),
);
    let bytes = sam_exchange::project_export::export(clean.document(), "2095-02-10", "CAD")
.unwrap()
.bytes;
    let mut d = s.document().clone();
    // No local cost inputs may coexist with a retained source.
    d.input.activities[0].resources[0]
.as_object_mut()
.unwrap()
.remove("actual_cost");
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.clone(),
    });
    let mut sourced = Session::new(d).unwrap();
    let before = json!(sourced.state());
    assert!(
        sourced
.execute(serde_json::from_value(prices(json!([row("2095-02-01 00:00", "1")]))).unwrap())
.is_err()
);
    assert!(dated_costs(sourced.document()).is_err());
    assert_eq!(json!(sourced.state()), before);
    assert_eq!(sourced.document().source_xer.as_ref().unwrap().bytes, bytes);
    let mut opaque = s.document().clone();
    opaque.input.activities[0].status = "not_started".into();
    opaque.input.activities[0].actual_start = None;
    opaque.input.activities[0].remaining_duration_hours = None;
    opaque.input.activities[0].resources[0]["actual_units_hours"] = json!("0");
    for field in ["actual_cost", "actual_start", "actual_finish"] {
        opaque.input.activities[0].resources[0].as_object_mut().unwrap().remove(field);
    }
    opaque.input.activities[0]
.resources
.push(json!({"unknown":"preserve"}));
    let mut opaque = Session::new(opaque).unwrap();
    let before = json!(opaque.state());
    assert!(
        opaque
.execute(serde_json::from_value(prices(json!([]))).unwrap())
.is_err()
);
    assert_eq!(json!(opaque.state()), before);
    apply(&mut s, prices(json!([row("2095-02-01 00:00", "1")])));
    // Dated prices are written as rate rows (X2b).
    assert!(sam_exchange::project_export::export(s.document(), "2095-02-10", "CAD").is_ok());
}
#[test]
fn resource_dependent_costs_use_resource_windows() {
    let mut s =
        Session::new(new_document("RC", "Resource dates", "2095-02-10 08:00").unwrap()).unwrap();
    let mut resource_calendar = s.document().input.calendar.clone();
    resource_calendar.id = "LATE".into();
    resource_calendar.work_intervals = vec![
        ["10:00".into(), "12:00".into()],
        ["14:00".into(), "17:00".into()],
    ];
    apply(
        &mut s,
        json!({"command":"add_calendar","calendar":resource_calendar}),
);

    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Work","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"LATE"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"6","remaining_units_hours":"6"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"2"}),
        prices(json!([
            row("2095-02-10 08:00", "1"),
            row("2095-02-10 14:00", "2")
        ])),
    ] {
        apply(&mut s, v);
    }
    let r = dated_costs(s.document()).unwrap();
    assert_eq!(r.assignments[0].remaining.as_ref().unwrap().amount, "8");
    assert_eq!(r.assignments[0].intervals.len(), 3);
    assert_eq!(r.assignments[0].calendar_id, "LATE");
    assert_eq!(r.assignments[0].intervals[0].start, "2095-02-10 10:00");
    assert_eq!(r.assignments[0].intervals[1].finish, "2095-02-10 12:00");
    assert_eq!(r.assignments[0].intervals[2].start, "2095-02-10 14:00");
    assert_eq!(r.assignments[0].intervals[2].finish, "2095-02-10 15:00");
    assert_eq!(
        r.assignments[0].intervals[2].cost.as_ref().unwrap().amount,
        "4"
);
}

#[test]
fn exact_range_refusal_preserves_state_and_pricing_can_be_explicitly_cleared() {
    let mut s = setup();
    apply(
        &mut s,
        prices(json!([row("2095-02-01 00:00", "999999999999999999")])),
);
    apply(
        &mut s,
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"currency":"CAD","amount":"0.000000001"}}),
);
    apply(
        &mut s,
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"99.125","remaining_units_hours":"999999999999999999"}]}),
);
    let before = json!(s.state());
    assert!(
        dated_costs(s.document())
.unwrap_err()
.contains("arithmetic range")
);
    assert_eq!(json!(s.state()), before);
    apply(&mut s, prices(json!([])));
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"1"}}),
);
    let flat = json!(s.state());
    assert!(
        s.execute(serde_json::from_value(prices(json!([row("2095-02-01 00:00", "1")]))).unwrap())
.is_err()
);
    assert_eq!(json!(s.state()), flat);
    assert!(
        json!(s.document())["resource_directory"][0]
.get("dated_prices")
.is_none()
);
    assert_eq!(
        s.document().input.activities[0].resources[0]["actual_cost"]["amount"],
        "0.000000001"
);
}
