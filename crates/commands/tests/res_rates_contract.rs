//! RES-RATES: price types 1 to 5 on dated rate rows, a price type and an override price per assignment.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, dated_costs, new_document};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn rate_row(other: Value) -> Value {
    json!({"effective":"2095-02-01 00:00","price_per_hour":{"currency":"CAD","amount":"0.125"},"other_prices":other})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("RATES", "Rates", "2095-02-10 17:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"6.5","remaining_units_hours":"6"}]}),
    ] {
        apply(&mut s, v);
    }
    s
}
fn pricing(price_type: u8, over: Value) -> Value {
    json!({"command":"set_assignment_pricing","activity_id":"A","resource_id":"R","price_type":price_type,"override_price_per_hour":over})
}
fn remaining(s: &Session) -> Option<String> {
    dated_costs(s.document()).unwrap().assignments[0].remaining.as_ref().map(|m| m.amount.clone())
}
#[test]
fn price_type_two_prices_the_assignment_from_the_second_rate_column() {
    let mut s = setup();
    apply(&mut s, json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[rate_row(json!([{"currency":"CAD","amount":"0.5"}]))]}));
    // Six remaining hours carry 6 units in all; type 1 is 6 x 0.125 and type 2 is 6 x 0.5.
    assert_eq!(remaining(&s).unwrap(), "3/4");
    apply(&mut s, pricing(2, Value::Null));
    assert_eq!(remaining(&s).unwrap(), "3");
    let report = dated_costs(s.document()).unwrap();
    assert_eq!(report.assignments[0].pricing.as_ref().unwrap().price_type, 2);
}
#[test]
fn an_empty_price_type_makes_remaining_unknown_not_zero() {
    let mut s = setup();
    apply(&mut s, json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[rate_row(json!([{"currency":"CAD","amount":"0.5"}]))]}));
    apply(&mut s, pricing(3, Value::Null));
    assert!(remaining(&s).is_none());
}
#[test]
fn an_override_price_replaces_the_rates_on_every_date() {
    let mut s = setup();
    apply(&mut s, json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[rate_row(json!([]))]}));
    apply(&mut s, pricing(1, json!({"currency":"CAD","amount":"2"})));
    assert_eq!(remaining(&s).unwrap(), "12");
    // Back to the default (type 1, no override) removes the stored choice.
    apply(&mut s, pricing(1, Value::Null));
    assert_eq!(remaining(&s).unwrap(), "3/4");
    assert!(s.document().input.activities[0].resources[0].get("pricing").is_none());
}
#[test]
fn price_type_must_be_one_to_five_and_other_prices_share_the_currency() {
    let mut s = setup();
    assert!(s.execute(serde_json::from_value(pricing(6, Value::Null)).unwrap()).is_err());
    let mixed = json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[rate_row(json!([{"currency":"USD","amount":"1"}]))]});
    assert!(s.execute(serde_json::from_value(mixed).unwrap()).is_err());
    let five = json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[rate_row(json!([null,null,null,null,{"currency":"CAD","amount":"1"}]))]});
    assert!(s.execute(serde_json::from_value(five).unwrap()).is_err());
}
#[test]
fn a_flat_priced_resource_has_no_price_type_two_and_says_so() {
    let mut s = setup();
    apply(&mut s, json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"2"}}));
    apply(&mut s, pricing(2, Value::Null));
    s.schedule().unwrap();
    let flat: Value = serde_json::from_str(&s.state().calculation.as_ref().unwrap().activities[0].values["sam_resource_costs_v1"]).unwrap();
    assert!(flat[0]["remaining"].is_null());
    assert!(flat[0]["note"].as_str().unwrap().contains("Price type 2 to 5"));
}
