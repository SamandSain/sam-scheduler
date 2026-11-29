//! The desktop's Review Changes names finance records by their own keys: a funding source,
//! an allocation, a budget scope, a spending entry, a financial calendar and a period. A removal of one
//! record never renames or reorders the others, and exact money text is shown unchanged.
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn row(a: &str, b: &str, c: &str, d: &str) -> [String; 4] {
    [a.into(), b.into(), c.into(), d.into()]
}
fn save(record: Value, replace: bool) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":replace}})
}
fn remove(key: &str) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"remove","key":key}})
}
/// The desktop's own path: stage, read the Preview's lines, then apply exactly that Preview.
fn apply(s: &mut Session, v: Value) -> Vec<[String; 4]> {
    let command: sam_commands::Command = serde_json::from_value(v.clone()).unwrap();
    match s.route_for_review(command).unwrap_or_else(|e| panic!("{v}: {e}")) {
        sam_commands::ReviewRoute::Review(preview) => {
            let lines = preview.lines().iter().map(|l| [l.subject.clone(), l.field.clone(), l.before.clone(), l.after.clone()]).collect();
            s.apply_review_preview(preview).unwrap();
            lines
        }
        sam_commands::ReviewRoute::Direct => panic!("finance edits are reviewed: {v}"),
    }
}

#[test]
fn finance_edits_list_named_rows_with_exact_values_and_removal_never_renames_the_rest() {
    // A reopened project, as the desktop holds it (a fresh create-only Session edits directly).
    let fresh = Session::new(new_document("FRL", "Finance lines", "2141-04-05 08:00").unwrap()).unwrap();
    let mut s = Session::from_persisted_state(fresh.state().clone(), 1).unwrap();
    let calendar = apply(&mut s, save(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Fiscal"}), false));
    assert_eq!(calendar, vec![row("Financial calendar FY", "Name", "(none)", "Fiscal")]);
    let period = apply(&mut s, save(json!({"kind":"sam_financial_period_v1","id":"P1","calendar_id":"FY","name":"One","start":"2141-01-01","end":"2141-01-31"}), false));
    assert!(period.iter().any(|r| r[0] == "Financial period P1" && r[1] == "Start" && r[3] == "2141-01-01"), "{period:?}");
    assert!(period.iter().all(|r| !r[1].contains('_') && !r[0].starts_with("finance")), "{period:?}");
    apply(&mut s, save(json!({"kind":"sam_funding_source_v1","id":"GRANT","name":"Subvenci\u{f3}n","parent_id":null}), false));
    let allocation = apply(&mut s, save(json!({"kind":"sam_project_funding_v1","source_id":"GRANT","amount":{"currency":"CAD","amount":"1000.125000"}}), false));
    assert_eq!(allocation, vec![row("Funding allocation GRANT", "Amount", "(none)", "1000.125000 CAD")], "money text is shown exactly, never rounded");
    let budget = apply(&mut s, save(json!({"kind":"sam_budget_v1","scope":{"kind":"project"},"original":null,"current":{"currency":"USD","amount":"10"}}), false));
    assert_eq!(budget, vec![row("Budget Project", "Current budget", "(none)", "10 USD")], "an added record lists the fields that hold a value");
    let spending = apply(&mut s, save(json!({"kind":"sam_spending_plan_v1","id":"S1","scope":{"kind":"project"},"date":"2141-01-15","amount":{"currency":"CAD","amount":"0.375"},"period_id":"P1"}), false));
    assert!(spending.iter().any(|r| r[0] == "Spending S1" && r[1] == "Financial period" && r[3] == "P1"), "{spending:?}");
    // An edit lists only the changed field, under the same subject.
    let edit = apply(&mut s, save(json!({"kind":"sam_spending_plan_v1","id":"S1","scope":{"kind":"project"},"date":"2141-01-15","amount":{"currency":"CAD","amount":"0.3750"},"period_id":"P1"}), true));
    assert_eq!(edit, vec![row("Spending S1", "Amount", "0.375 CAD", "0.3750 CAD")]);
    // Removing the first record leaves the others' names unchanged and lists only the removed one.
    let gone = apply(&mut s, remove("spending:S1"));
    assert!(gone.iter().all(|r| r[0] == "Spending S1" && r[3] == "(none)"), "{gone:?}");
    let gone = apply(&mut s, remove("funding:GRANT"));
    assert_eq!(gone, vec![row("Funding allocation GRANT", "Amount", "1000.125000 CAD", "(none)")]);
}
