//! role-priced case: dated role prices 110 then 150 priced a
//! 56-hour assignment at 6,800 (40 h at 110 and 16 h at 150), the resource's own price (95/h) gave 5,320, and an
//! override of 123/h stayed as typed. SAM prices each working hour on its scheduled date, so the cases below start on
//! the data date, where the standard import pricing and SAM's scheduled-date pricing agree. UNVERIFIED beyond those numbers:
//! priced a role assignment starting later (A1070, 12 Apr, 40 h) at 4,400 on import and 6,000 after Recalculate;
//! SAM's scheduled-date rule gives the Recalculate figure at every moment (the import-time figure is the known
//! import-pricing difference, not a role rule).
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, cost_recalc, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn rate(at: &str, amount: &str) -> Value {
    json!({"effective":at,"price_per_hour":{"currency":"USD","amount":amount}})
}
fn save_role_rates(s: &mut Session, rows: Vec<Value>, replace: bool) {
    apply(s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_role_rates_v1","role_id":"WELD","rates":rows},"replace":replace}}));
}
fn pricing(activity: &str, role: Option<&str>, override_price: Option<&str>) -> Value {
    json!({
        "command":"set_assignment_pricing","activity_id":activity,"resource_id":"R","price_type":1,
        "override_price_per_hour": override_price.map(|a| json!({"currency":"USD","amount":a})),
        "rate_role": role
    })
}
/// Activity A (56 h from the data date, Monday 5 Apr 2027), resource R at a flat 95/h, role WELD priced 110 then 150
/// from Monday 12 Apr.
fn setup() -> Session {
    let mut s = Session::new(new_document("ROLEPR", "Role rate source", "2027-04-05 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":56}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"56","remaining_units_hours":"56"}),
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"USD","amount":"95"}}),
        json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_role_v1","id":"WELD","name":"Welder"},"replace":false}}),
    ] {
        apply(&mut s, v);
    }
    save_role_rates(&mut s, vec![rate("2027-04-01 00:00", "110"), rate("2027-04-12 00:00", "150")], false);
    s
}
fn remaining(s: &Session) -> f64 {
    let report = cost_recalc::report(s.document(), None).unwrap();
    let a = report.assignments.iter().find(|a| a.activity_id == "A").unwrap();
    a.remaining.as_ref().unwrap().amount.parse().unwrap()
}
fn source(s: &Session) -> String {
    let report = cost_recalc::report(s.document(), None).unwrap();
    report.assignments.iter().find(|a| a.activity_id == "A").unwrap().rate_source.clone()
}

#[test]
fn a_role_source_prices_from_the_roles_dated_rows_and_never_the_resources() {
    let mut s = setup();
    assert_eq!((source(&s), remaining(&s)), ("resource".to_string(), 5320.0), "the resource's own 95/h");
    apply(&mut s, pricing("A", Some("WELD"), None));
    assert_eq!(source(&s), "role");
    assert_eq!(remaining(&s), 6800.0, "40 h at 110 then 16 h at 150, as priced A1080");
    let report = cost_recalc::report(s.document(), None).unwrap();
    let a = report.assignments.iter().find(|a| a.activity_id == "A").unwrap();
    assert_eq!(a.price_at_start.as_ref().unwrap().amount, "110");
    assert!(a.price_changes, "the price changes during the assignment");
}

#[test]
fn saving_the_roles_prices_reprices_every_assignment_that_uses_the_role() {
    let mut s = setup();
    apply(&mut s, pricing("A", Some("WELD"), None));
    save_role_rates(&mut s, vec![rate("2027-04-01 00:00", "120"), rate("2027-04-12 00:00", "150")], true);
    assert_eq!(remaining(&s), 40.0 * 120.0 + 16.0 * 150.0);
    // Removing all of the role's prices returns the assignment to its resource's rates.
    apply(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"role-rates:WELD"}}));
    assert_eq!((source(&s), remaining(&s)), ("resource".to_string(), 5320.0));
}

#[test]
fn an_override_price_replaces_the_role_and_a_role_without_prices_is_refused() {
    let mut s = setup();
    apply(&mut s, pricing("A", Some("WELD"), None));
    apply(&mut s, pricing("A", None, Some("123")));
    assert_eq!((source(&s), remaining(&s)), ("override".to_string(), 56.0 * 123.0));
    let pricing_json = &s.document().input.activities[0].resources[0]["pricing"];
    assert!(pricing_json.get("rate_role").is_none() && pricing_json.get("role_prices").is_none(), "{pricing_json}");
    // A role and an override cannot both be stated, and a role needs prices.
    assert!(reviewed_seed::try_run(&mut s, pricing("A", Some("WELD"), Some("123"))).is_err());
    apply(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"role-rates:WELD"}}));
    let refused = reviewed_seed::try_run(&mut s, pricing("A", Some("WELD"), None)).unwrap_err();
    assert!(refused.contains("no prices"), "{refused}");
}
