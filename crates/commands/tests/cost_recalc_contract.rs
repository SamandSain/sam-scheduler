//! SCHEDULE-007 (COSTRECALC): Tools > Recalculate Assignment Costs. Written to the retained 22.12 release behaviour
//! reference cases. Compiled with the build; run at the end-of-build testing.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, cost_recalc, dated_costs, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn row(at: &str, amount: &str) -> Value {
    json!({"effective":at,"price_per_hour":{"currency":"CAD","amount":amount}})
}
/// Activity A (16 h, not started) and B, resource R with a price that changes at 10:00 on the first working day.
fn setup() -> Session {
    let mut s = Session::new(new_document("RECALC", "Recalculate costs", "2095-02-10 17:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"Other","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource","id":"S","name":"Plain","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}),
        json!({"command":"add_resource_assignment","activity_id":"B","resource_id":"S","planned_units_hours":"8","remaining_units_hours":"8"}),
        json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[row("2095-02-01 00:00","10"),row("2095-02-11 10:00","20")]}),
        json!({"command":"set_resource_price","resource_id":"S","price":{"currency":"CAD","amount":"5"}}),
    ] {
        apply(&mut s, v);
    }
    s
}
fn find<'a>(r: &'a sam_domain::cost_recalc::RecalculationReport, activity: &str) -> &'a sam_domain::cost_recalc::RecalculatedAssignment {
    r.assignments.iter().find(|a| a.activity_id == activity).unwrap()
}

#[test]
fn report_prices_each_assignment_at_its_current_dates_and_changes_nothing() {
    let s = setup();
    let before = json!(s.state());
    let report = cost_recalc::report(s.document(), None).unwrap();
    let a = find(&report, "A");
    // The price in effect at the first working hour, and the asterisk because it changes during the assignment.
    assert_eq!(a.price_at_start.as_ref().unwrap().amount, "10");
    assert!(a.price_changes);
    assert_eq!(a.rate_source, "resource");
    // Equal to the dated remaining-cost report, which prices every working hour at the row in effect.
    let dated = dated_costs(s.document()).unwrap();
    let d = dated.assignments.iter().find(|d| d.activity_id == "A").unwrap();
    assert_eq!(a.remaining, d.remaining);
    assert_ne!(a.remaining.as_ref().unwrap().amount, "160", "not the start price over all 16 hours");
    assert_ne!(a.remaining.as_ref().unwrap().amount, "320", "not the end price over all 16 hours");
    // A flat price is one price on every date: hours times price, no asterisk.
    let b = find(&report, "B");
    assert_eq!(b.remaining.as_ref().unwrap().amount, "40");
    assert_eq!(b.price_at_start.as_ref().unwrap().amount, "5");
    assert!(!b.price_changes);
    assert_eq!(json!(s.state()), before, "reading the report changes nothing");
}

#[test]
fn a_later_start_prices_from_the_row_in_effect_then() {
    let mut s = setup();
    apply(&mut s, json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[row("2095-02-01 00:00","10"),row("2095-02-05 00:00","12")]}));
    let report = cost_recalc::report(s.document(), None).unwrap();
    let a = find(&report, "A");
    // Both rows are before the first working hour: only the later row is in effect, and nothing changes mid-way.
    assert_eq!(a.price_at_start.as_ref().unwrap().amount, "12");
    assert!(!a.price_changes);
    assert_eq!(a.remaining.as_ref().unwrap().amount, "192");
}

#[test]
fn overtime_factor_is_copied_from_the_resource_over_the_assignments_own_and_actuals_are_kept() {
    let mut s = setup();
    for v in [
        json!({"command":"set_overtime_factor","resource_id":"R","activity_id":null,"factor":"1.5"}),
        json!({"command":"set_overtime_factor","resource_id":"R","activity_id":"A","factor":"2"}),
        json!({"command":"set_overtime_factor","resource_id":"S","activity_id":"B","factor":"3"}),
        json!({"command":"set_assignment_actual_cost","activity_id":"B","resource_id":"S","cost":{"currency":"CAD","amount":"0"}}),
    ] {
        apply(&mut s, v);
    }
    // Without the option nothing changes.
    apply(&mut s, json!({"command":"recalculate_assignment_costs","synchronize_overtime_factor":false}));
    assert_eq!(s.document().input.activities[0].resources[0]["overtime_factor"], "2");
    // With it, R's assignment takes the resource's 1.5 (the capture: 2 became 1.5); S has no factor, so its assignment keeps 3.
    apply(&mut s, json!({"command":"recalculate_assignment_costs","synchronize_overtime_factor":true}));
    assert_eq!(s.document().input.activities[0].resources[0]["overtime_factor"], "1.5");
    assert_eq!(s.document().input.activities[1].resources[0]["overtime_factor"], "3");
    // Money rule: the explicit actual cost is exactly as entered, even a zero.
    assert_eq!(s.document().input.activities[1].resources[0]["actual_cost"], json!({"currency":"CAD","amount":"0"}));
    let report = cost_recalc::report(s.document(), None).unwrap();
    assert_eq!(find(&report, "A").overtime_factor.as_deref(), Some("1.5"));
    assert_eq!(find(&report, "B").actual.as_ref().unwrap().amount, "0");
    // A second Recalculate is a no-op on the stored values.
    let once = json!(s.document().input.activities);
    apply(&mut s, json!({"command":"recalculate_assignment_costs","synchronize_overtime_factor":true}));
    assert_eq!(json!(s.document().input.activities), once);
}

#[test]
fn an_override_price_is_reported_as_the_rate_source_and_replaces_the_rates() {
    let mut s = setup();
    apply(&mut s, json!({"command":"set_assignment_pricing","activity_id":"A","resource_id":"R","price_type":1,"override_price_per_hour":{"currency":"CAD","amount":"7"}}));
    let report = cost_recalc::report(s.document(), None).unwrap();
    let a = find(&report, "A");
    assert_eq!(a.rate_source, "override");
    assert_eq!(a.price_at_start.as_ref().unwrap().amount, "7");
    assert!(!a.price_changes);
    assert_eq!(a.remaining.as_ref().unwrap().amount, "112");
}

#[test]
fn overtime_factor_text_is_validated() {
    for bad in ["0", "0.0", "-1", "abc", "1e2", ""] {
        assert!(sam_domain::cost_recalc::validate_factor(bad).is_err(), "{bad:?}");
    }
    for good in ["1", "1.5", "2.25"] {
        assert!(sam_domain::cost_recalc::validate_factor(good).is_ok(), "{good:?}");
    }
    let mut s = setup();
    assert!(s.execute(serde_json::from_value(json!({"command":"set_overtime_factor","resource_id":"R","activity_id":null,"factor":"0"})).unwrap()).is_err());
    assert!(s.execute(serde_json::from_value(json!({"command":"set_overtime_factor","resource_id":"NONE","activity_id":null,"factor":"1.5"})).unwrap()).is_err());
}
