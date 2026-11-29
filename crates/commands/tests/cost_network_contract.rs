#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{
    Command, Session,
    cost_network::{self, Request},
    lan::ProjectRevision,
    new_document,
};
use serde_json::{Value, json};
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    let r: Request =
        serde_json::from_value(json!({"expected_revision":1,"changes":changes,"schedule":true}))
.unwrap();
    cost_network::stage(
        ProjectRevision {
            revision: 1,
            state: s.state().clone(),
        },
        &r,
)
}
fn base() -> Session {
    let mut s = Session::new(new_document("COST", "Costs", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity {
        previous_id: None,
        id: "A".into(),
        name: "A".into(),
        wbs: "ROOT".into(),
        duration_hours: 8,
    })
.unwrap();
    s
}
fn account(id: &str, parent: Option<&str>) -> Value {
    json!({"command":"save_cost_account","replace":false,"account":{"kind":"sam_cost_account_v1","id":id,"name":id,"description":"","parent_id":parent}})
}
fn expense() -> Value {
    json!({"command":"save_expense","replace":false,"expense":{"kind":"sam_activity_expense_v1","id":"E","activity_id":"A","name":"Expense","vendor":"Vendor","accrual_type":"uniform_over_activity","cost_account":{"kind":"account","id":"LEAF"},"planned_units":"2.5","price_per_unit":{"currency":"USD","amount":"4"},"actual_cost":{"currency":"USD","amount":"2"},"remaining_cost":{"currency":"USD","amount":"3"}}})
}
fn setup() -> Session {
    stage(&base(),json!([
 account("ROOT-ACCOUNT",None),account("LEAF",Some("ROOT-ACCOUNT")),
 {"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"},
 {"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"4","remaining_units_hours":"4"},
 {"command":"set_dated_resource_prices","resource_id":"L","prices":[{"effective":"2025-01-06 08:00","price_per_hour":{"currency":"USD","amount":"2"}},{"effective":"2025-01-06 13:00","price_per_hour":{"currency":"USD","amount":"3"}}]},
 {"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"L","cost":{"currency":"USD","amount":"0"}},
 {"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"LEAF"},expense()
])).unwrap()
}
#[test]
fn reviewed_dated_selection_uniform_expense_exact_rollup_reopen() {
    let s = setup();
    let p = cost_network::preview(&s).unwrap();
    let report = &p.cost_report;
    let dated = &report.dated_costs.assignments[0];
    assert_eq!(dated.remaining.as_ref().unwrap().amount, "10");
    assert_eq!(
        dated.intervals[0].effective.as_deref(),
        Some("2025-01-06 08:00")
);
    assert_eq!(
        dated.intervals[4].effective.as_deref(),
        Some("2025-01-06 13:00")
);
    let root = &report.accounts[0];
    assert_eq!(
        root.including_descendants
.remaining
.total
.as_ref()
.unwrap()
.amount,
        "13"
);
    assert_eq!(
        root.including_descendants
.actual
.total
.as_ref()
.unwrap()
.amount,
        "2"
);
    assert_eq!(
        root.including_descendants
.at_completion
.total
.as_ref()
.unwrap()
.amount,
        "15"
);
    assert!(root.including_descendants.planned.total.is_none());
    assert_eq!(root.including_descendants.planned.unknown_items, 1);
    assert_eq!(
        report.expenses["rows"][0]["planned_accrual"]["distribution"]["total"]["amount"],
        "10"
);
    let restored = Session::from_persisted_state(s.state().clone(), 2).unwrap();
    assert_eq!(
        json!(cost_network::report(&restored).unwrap()),
        json!(report)
);
}
#[test]
fn currency_conflicts_unknown_prices_and_identity_hash() {
    let s = setup();
    let changed=stage(&s,json!([{"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"L","cost":{"currency":"EUR","amount":"0"}}])).unwrap();
    let p = cost_network::preview(&changed).unwrap();
    assert!(
        p.cost_report.accounts[0]
.including_descendants
.actual
.currency_conflict
);
    assert!(
        p.cost_report.accounts[0]
.including_descendants
.actual
.total
.is_none()
);
    assert!(
        p.cost_report.dated_costs.assignments[0]
.at_completion
.is_none()
);
    let mut v = json!(p.cost_report);
    v["accounts"][0]["including_descendants"]["remaining"]["total"]["amount"] = json!("999");
    assert_ne!(
        p.preview_sha256,
        sam_domain::sha256(&serde_json::to_vec(&(changed.revision(), changed.state(), v)).unwrap())
);
    let unknown=stage(&s,json!([{"command":"set_dated_resource_prices","resource_id":"L","prices":[{"effective":"2025-01-06 13:00","price_per_hour":{"currency":"USD","amount":"3"}}]}])).unwrap();
    let report = cost_network::report(&unknown).unwrap();
    assert!(report.dated_costs.assignments[0].remaining.is_none());
    assert!(
        report.accounts[0]
.including_descendants
.remaining
.total
.is_none()
);
}
#[test]
fn link_hierarchy_price_and_deletion_guards_are_atomic() {
    let mut s = setup();
    let before = json!(s.state());
    for c in [
        json!({"command":"remove_cost_account","id":"LEAF"}),
        json!({"command":"remove_resource_assignment","activity_id":"A","resource_id":"L"}),
        json!({"command":"delete_resource","id":"L"}),
        json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"MISSING"}),
        json!({"command":"set_dated_resource_prices","resource_id":"L","prices":[{"effective":"2025-01-06 13:00","price_per_hour":{"currency":"USD","amount":"2"}},{"effective":"2025-01-06 08:00","price_per_hour":{"currency":"USD","amount":"3"}}]}),
    ] {
        assert!(s.execute(serde_json::from_value(c).unwrap()).is_err());
        assert_eq!(json!(s.state()), before);
    }
    reviewed_seed::run(&mut s, json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":null}));
    let after = json!(s.state());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), after);
}
#[test]
fn exact_fraction_sums_and_opaque_link_recovery() {
    assert_eq!(
        sam_engine::sum_exact_cost_amounts(&["1/3".into(), "1/6".into(), "0.5".into()]).unwrap(),
        "1"
);
    let s = setup();
    let mut state = s.state().clone();
    state
.document
.resource_cost_accounts
.push(json!({"kind":"future_link_v2","data":"retained"}));
    let restored = Session::from_persisted_state(state.clone(), 2).unwrap();
    assert_eq!(json!(restored.state()), json!(state));
    assert!(cost_network::report(&restored).is_err());
    let mut malformed = s.state().clone();
    malformed
.document
.resource_cost_accounts
.push(json!({"kind":"sam_resource_cost_account_v1","resource_id":"L"}));
    assert!(Session::from_persisted_state(malformed, 2).is_err());
}
