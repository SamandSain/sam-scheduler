#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn price(amount: &str, currency: &str) -> Value {
    json!({"command":"set_resource_price","resource_id":"R","price":{"amount":amount,"currency":currency}})
}
fn actual(amount: &str) -> Value {
    json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"amount":amount,"currency":"CAD"}})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("COST", "Costs", "2095-02-10 17:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12.50","remaining_units_hours":"12.50"}),
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"99.125","remaining_units_hours":"4.75"}]}),
    ] {
        apply(&mut s, v);
    }
    s
}
fn costs(s: &mut Session) -> Value {
    s.schedule().unwrap();
    serde_json::from_str(
        &s.state().calculation.as_ref().unwrap().activities[0].values["sam_resource_costs_v1"],
)
.unwrap()
}
#[test]
fn exact_costs_and_history_survive_price_and_currency_changes() {
    let mut s = setup();
    apply(&mut s, price("000.12500", "CAD"));
    apply(&mut s, actual("3.001"));
    let before = json!(s.document());
    let r = costs(&mut s);
    assert_eq!(json!(s.document()), before);
    assert_eq!(r[0]["planned"]["amount"], "1.5625");
    assert_eq!(r[0]["remaining"]["amount"], "0.59375");
    assert_eq!(r[0]["actual"]["amount"], "3.001");
    assert_eq!(r[0]["at_completion"]["amount"], "3.59475");
    apply(&mut s, price("2", "USD"));
    assert!(s.state().calculation.is_none());
    let r = costs(&mut s);
    assert_eq!(r[0]["planned"]["amount"], "25");
    assert_eq!(r[0]["actual"]["currency"], "CAD");
    assert!(r[0]["at_completion"].is_null());
    assert!(r[0]["note"].as_str().unwrap().contains("currenc"));
    assert!(s.undo());
    assert!(s.undo());
    assert_eq!(json!(s.document()), before);
    assert!(s.redo());
    assert_eq!(
        s.document().resource_directory[0]
.flat_price_per_hour
.as_ref()
.unwrap()
.currency,
        "USD"
);
}
#[test]
fn absence_is_unknown_even_with_zero_work_and_completion() {
    let mut s = setup();
    let r = costs(&mut s);
    assert!(r[0]["planned"].is_null() && r[0]["actual"].is_null());
    apply(&mut s, price("0", "CAD"));
    let r = costs(&mut s);
    assert_eq!(r[0]["remaining"]["amount"], "0");
    assert!(r[0]["at_completion"].is_null());
    apply(
        &mut s,
        json!({"command":"assigned_activity_progress","id":"A","status":"completed","actual_start":"2095-02-08 08:00","actual_finish":"2095-02-10 16:00","remaining_duration_hours":0,"assignments":[{"resource_id":"R","actual_units_hours":"99.125","remaining_units_hours":"0"}]}),
);
    let r = costs(&mut s);
    assert!(r[0]["actual"].is_null());
    apply(&mut s, actual("7.000"));
    let r = costs(&mut s);
    assert_eq!(r[0]["at_completion"]["amount"], "7");
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":null}),
);
    let r = costs(&mut s);
    assert!(r[0]["remaining"].is_null());
    assert_eq!(r[0]["actual"]["amount"], "7.000");
}
#[test]
fn malformed_money_and_unknown_references_refuse_atomically() {
    let mut s = setup();
    s.schedule().unwrap();
    let before = json!(s.state());
    for v in [
        price("-1", "CAD"),
        price("1e2", "CAD"),
        price(".1", "CAD"),
        price("1.0000000001", "CAD"),
        price("1000000000000000000", "CAD"),
        price("1", "cad"),
        price("1", "CA"),
        json!({"command":"set_resource_price","resource_id":"missing","price":{"amount":"1","currency":"CAD"}}),
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"missing","cost":{"amount":"1","currency":"CAD"}}),
    ] {
        assert!(s.execute(serde_json::from_value(v).unwrap()).is_err());
        assert_eq!(json!(s.state()), before);
    }
    let mut d = json!(s.document());
    d["resource_directory"][0]["flat_price_per_hour"] = json!({"amount":"1","currency":"b d"});
    assert!(Session::new(serde_json::from_value(d).unwrap()).is_err());
    let mut d = s.document().clone();
    d.input.activities[0].resources[0]["actual_cost"] = json!({"amount":"-2","currency":"CAD"});
    assert!(
        sam_engine::calculate_with_resources(&d.input, &d.settings, &d.resource_directory).is_err()
);
}
#[test]
fn historical_money_cannot_be_silently_cleared_by_progress_or_estimate_edits() {
    let mut s = setup();
    apply(&mut s, actual("1"));
    let before = json!(s.state());
    let back = json!({"command":"assigned_activity_progress","id":"A","status":"not_started","actual_start":null,"actual_finish":null,"remaining_duration_hours":16,"assignments":[{"resource_id":"R","actual_units_hours":"0","remaining_units_hours":"12.50"}]});
    assert!(
        s.execute(serde_json::from_value(back.clone()).unwrap())
.is_err()
);
    assert_eq!(json!(s.state()), before);
    apply(&mut s, actual("0.00"));
    apply(&mut s, back);
    apply(
        &mut s,
        json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8","remaining_units_hours":"8"}),
);
    assert_eq!(
        s.document().input.activities[0].resources[0]["actual_cost"]["amount"],
        "0.00"
);
    assert!(
        s.execute(serde_json::from_value(actual("1")).unwrap())
.is_err()
);
}
#[test]
fn money_arithmetic_extremes_are_exact_and_bounded() {
    use sam_domain::costs::{Money, decimal, product, sum};
    assert_eq!(
        product("999999999999999999", "999999999999999999").unwrap(),
        "999999999999999998000000000000000001"
);
    assert_eq!(
        product("0.000000001", "0.000000001").unwrap(),
        "0.000000000000000001"
);
    assert_eq!(
        sum("0.000000000000000001", "1.23456789").unwrap(),
        "1.234567890000000001"
);
    assert!(decimal("9999999999999999999").is_err());
    assert!(decimal("0.0000000001").is_err());
    assert!(
        Money {
            amount: "0".into(),
            // A currency ID is 1 to 6 characters with no spaces (dictionary IDs, ADM-CURRENCY-DICT).
            currency: "E UR".into()
        }
.validate()
.is_err()
);
}

#[test]
fn cost_source_opaque_material_and_export_guards() {
    let s = setup();
    let mut clean = new_document("SOURCE", "Source", "2095-02-10 08:00").unwrap();
    let mut activity = s.document().input.activities[0].clone();
    activity.resources.clear();
    activity.status = "not_started".into();
    activity.actual_start = None;
    activity.actual_finish = None;
    activity.remaining_duration_hours = None;
    clean
.activity_names
.insert(activity.id.clone(), "Task".into());
    clean.input.activities.push(activity);
    let bytes = sam_exchange::project_export::export(&clean, "2095-02-10", "CAD")
.unwrap()
.bytes;
    clean = s.document().clone();
    clean.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.clone(),
    });
    let mut sourced = Session::new(clean).unwrap();
    let before = json!(sourced.state());
    for v in [price("2", "CAD"), actual("2")] {
        assert!(sourced.execute(serde_json::from_value(v).unwrap()).is_err());
        assert_eq!(json!(sourced.state()), before);
    }
    assert_eq!(sourced.document().source_xer.as_ref().unwrap().bytes, bytes);
    let mut d = s.document().clone();
    d.input.activities[0].status = "not_started".into();
    d.input.activities[0].actual_start = None;
    d.input.activities[0].remaining_duration_hours = None;
    d.input.activities[0].resources[0]["actual_units_hours"] = json!("0");
    // A Not Started activity's assignment holds no actual dates.
    let row = d.input.activities[0].resources[0].as_object_mut().unwrap();
    row.remove("actual_start");
    row.remove("actual_finish");
    d.input.activities[0]
.resources
.push(json!({"unknown":"keep exact"}));
    let mut opaque = Session::new(d).unwrap();
    let before = json!(opaque.state());
    assert!(
        opaque
.execute(serde_json::from_value(price("1", "CAD")).unwrap())
.is_err()
);
    assert_eq!(json!(opaque.state()), before);
    let mut s = setup();
    apply(&mut s, price("1", "CAD"));
    // Resource prices are written as rate rows (X2b).
    assert!(sam_exchange::project_export::export(s.document(), "2095-02-10", "CAD").is_ok());
    apply(
        &mut s,
        json!({"command":"add_resource","id":"M","name":"Material","resource_type":"material"}),
);
    let before = json!(s.state());
    assert!(s.execute(serde_json::from_value(json!({"command":"set_resource_price","resource_id":"M","price":{"currency":"CAD","amount":"1"}})).unwrap()).is_err());
    assert_eq!(json!(s.state()), before);
}

#[test]
fn at_completion_overflow_refuses_schedule_without_state_loss() {
    let mut s = setup();
    apply(&mut s, price("999999999999999999", "CAD"));
    apply(&mut s, actual("0.000000001"));
    apply(
        &mut s,
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"99.125","remaining_units_hours":"999999999999999999"}]}),
);
    let before = json!(s.state());
    assert!(s.schedule().unwrap_err().contains("arithmetic range"));
    assert_eq!(json!(s.state()), before);
}

#[test]
fn missing_money_choice_is_not_consent_to_clear() {
    for value in [
        json!({"command":"set_resource_price","resource_id":"R"}),
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R"}),
    ] {
        assert!(serde_json::from_value::<sam_commands::Command>(value).is_err());
    }
}
#[test]
fn flat_prices_follow_units_not_resource_calendar_dates() {
    let mut s =
        Session::new(new_document("RC", "Resource cost", "2095-02-10 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Work","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"6","remaining_units_hours":"6"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"2"}),
        price("0.125", "CAD"),
        actual("0.000"),
    ] {
        apply(&mut s, v);
    }
    let r = costs(&mut s);
    assert_eq!(r[0]["planned"]["amount"], "0.75");
    assert_eq!(r[0]["at_completion"]["amount"], "0.75");
}
