#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
// RESOURCES-013 budget log and budget spread: exact signed sums by status, the current budget
// implied by approved entries (never overwriting the entered one), exact day-proportional spread,
// and the route's refusals. Written for the end-of-build test run; not run when written.
use sam_commands::{
    Session,
    finance_network::{self, Request},
    lan::ProjectRevision,
    new_document,
};
use serde_json::{Value, json};

fn save(record: Value, replace: bool) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":replace}})
}
fn remove(key: &str) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"remove","key":key}})
}
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    let r: Request = serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).unwrap();
    finance_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r)
}
fn base() -> Session {
    let s = Session::new(new_document("BUDGET", "Budget", "2025-01-06 08:00").unwrap()).unwrap();
    Session::from_persisted_state(s.state().clone(), 1).unwrap()
}
fn log(id: &str, scope: Value, amount: &str, status: &str) -> Value {
    save(
        json!({"kind":"sam_budget_log_v1","id":id,"scope":scope,"date":"2025-01-10","currency":"USD","amount":amount,"status":status,"responsible":null,"reason":null}),
        false,
)
}
fn seeded() -> Session {
    stage(
        &base(),
        json!([
            save(json!({"kind":"sam_budget_v1","scope":{"kind":"project"},"original":{"currency":"USD","amount":"100"},"current":{"currency":"USD","amount":"130"}}), false),
            log("L1", json!({"kind":"project"}), "50", "approved"),
            log("L2", json!({"kind":"project"}), "-20", "approved"),
            log("L3", json!({"kind":"project"}), "10.5", "pending"),
            log("L4", json!({"kind":"project"}), "999", "rejected"),
            save(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Periods"}), false),
            save(json!({"kind":"sam_financial_period_v1","id":"P1","calendar_id":"FY","name":"Jan","start":"2025-01-01","end":"2025-01-31"}), false),
            save(json!({"kind":"sam_financial_period_v1","id":"P2","calendar_id":"FY","name":"Feb","start":"2025-02-01","end":"2025-02-28"}), false),
            save(json!({"kind":"sam_budget_spread_v1","scope":{"kind":"project"},"calendar_id":"FY","first_period":"P1","last_period":"P2"}), false),
        ]),
)
.unwrap()
}

#[test]
fn log_sums_by_status_and_reports_current_from_approved_entries() {
    let report = finance_network::report(&seeded()).unwrap().finance;
    let row = &report.budget_log[0];
    assert_eq!((row.approved_entries, row.pending_entries, row.rejected_entries), (2, 1, 1));
    assert_eq!(row.by_currency[0].approved, "30");
    assert_eq!(row.by_currency[0].pending, "10.5");
    assert_eq!(row.current_from_log.as_ref().unwrap().amount, "130");
    assert_eq!(row.matches_entered_current, Some(true));
    // The entered budget is untouched by the log.
    assert_eq!(report.budgets[0].current.as_ref().unwrap().amount, "130");
}

#[test]
fn a_differing_entered_current_is_reported_not_overwritten() {
    let s = stage(
        &seeded(),
        json!([save(json!({"kind":"sam_budget_v1","scope":{"kind":"project"},"original":{"currency":"USD","amount":"100"},"current":{"currency":"USD","amount":"131"}}), true)]),
)
.unwrap();
    let report = finance_network::report(&s).unwrap().finance;
    assert_eq!(report.budget_log[0].matches_entered_current, Some(false));
    assert_eq!(report.budgets[0].current.as_ref().unwrap().amount, "131");
}

#[test]
fn spread_is_exact_day_proportional_and_adds_up() {
    let report = finance_network::report(&seeded()).unwrap().finance;
    let parts = &report.budget_spreads[0].parts;
    assert_eq!((parts[0].days, parts[1].days), (31, 28));
    assert_eq!(parts[0].amount.amount, "68.305084745");
    assert_eq!(parts[1].amount.amount, "61.694915255");
    let sum = sam_domain::finance_budget::scaled(&parts[0].amount.amount).unwrap() + sam_domain::finance_budget::scaled(&parts[1].amount.amount).unwrap();
    assert_eq!(sam_domain::finance_budget::text(sum), "130");
}

#[test]
fn spread_without_a_current_budget_has_a_notice_and_no_parts() {
    let s = stage(&seeded(), json!([remove("budget:project")])).unwrap();
    let spread = &finance_network::report(&s).unwrap().finance.budget_spreads[0];
    assert!(spread.parts.is_empty() && spread.notice.is_some());
}

#[test]
fn refusals_zero_amount_unknown_scope_bad_spread_and_dangling_period() {
    let s = seeded();
    assert!(stage(&s, json!([log("Z", json!({"kind":"project"}), "0", "pending")])).is_err());
    assert!(stage(&s, json!([log("Z", json!({"kind":"project"}), "--5", "pending")])).is_err());
    assert!(stage(&s, json!([log("Z", json!({"kind":"wbs","id":"NOPE"}), "5", "pending")])).is_err());
    assert!(stage(&s, json!([log("l1", json!({"kind":"project"}), "5", "pending")])).is_err(), "IDs compare ignoring case");
    let reversed = json!([save(json!({"kind":"sam_budget_spread_v1","scope":{"kind":"wbs","id":"ROOT"},"calendar_id":"FY","first_period":"P2","last_period":"P1"}), false)]);
    assert!(stage(&s, reversed).is_err());
    let unknown = json!([save(json!({"kind":"sam_budget_spread_v1","scope":{"kind":"wbs","id":"ROOT"},"calendar_id":"FY","first_period":"P1","last_period":"P9"}), false)]);
    assert!(stage(&s, unknown).is_err());
    // A period a spread uses cannot be removed until the spread is cleared.
    assert!(stage(&s, json!([remove("period:P2")])).is_err());
    assert!(stage(&s, json!([remove("spread:project"), remove("period:P2")])).is_ok());
}

#[test]
fn log_and_spread_survive_reopen() {
    let s = seeded();
    let again = Session::from_persisted_state(s.state().clone(), 2).unwrap();
    let report = finance_network::report(&again).unwrap().finance;
    assert_eq!((report.budget_log.len(), report.budget_spreads.len()), (1, 1));
}
