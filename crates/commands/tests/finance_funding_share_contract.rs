//! Funding allocation share percentages (RESOURCES-012): an explicit optional share per
//! allocation, exact decimals, the project's shares never above 100, and the report's sum.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, finance_network, new_document};
use serde_json::{Value, json};

fn save(record: Value, replace: bool) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":replace}})
}
fn source(id: &str) -> Value {
    save(json!({"kind":"sam_funding_source_v1","id":id,"name":id,"parent_id":null}), false)
}
fn allocation(id: &str, share: Option<&str>, replace: bool) -> Value {
    let mut record = json!({"kind":"sam_project_funding_v1","source_id":id,"amount":{"currency":"USD","amount":"10"}});
    if let Some(share) = share {
        record["share_percent"] = json!(share);
    }
    save(record, replace)
}
fn session() -> Session {
    let mut s = Session::new(new_document("SHARE", "Share", "2025-01-06 08:00").unwrap()).unwrap();
    s.allow_direct_family_editing();
    for id in ["A", "B"] {
        reviewed_seed::run(&mut s, source(id));
    }
    s
}
#[test]
fn shares_are_exact_and_summed_in_the_report() {
    let mut s = session();
    reviewed_seed::run(&mut s, allocation("A", Some("33.3333"), false));
    reviewed_seed::run(&mut s, allocation("B", Some("66.6667"), false));
    let report = finance_network::finance_report(&s).unwrap();
    assert_eq!(report.project_share_percent.as_deref(), Some("100"));
    let a = report.funding.iter().find(|r| r.id == "A").unwrap();
    assert_eq!(a.share_percent.as_deref(), Some("33.3333"));
}

#[test]
fn shares_over_one_hundred_or_malformed_are_refused_and_nothing_changes() {
    let mut s = session();
    reviewed_seed::run(&mut s, allocation("A", Some("60"), false));
    let before = serde_json::to_string(&finance_network::finance_report(&s).unwrap().records).unwrap();
    for (id, share) in [("B", "40.0001"), ("B", "0"), ("B", "1.23456"), ("B", "-5"), ("B", "abc")] {
        assert!(reviewed_seed::try_run(&mut s, allocation(id, Some(share), false)).is_err(), "{share}");
    }
    assert_eq!(serde_json::to_string(&finance_network::finance_report(&s).unwrap().records).unwrap(), before);
}

#[test]
fn an_allocation_without_a_share_keeps_its_stored_form() {
    let mut s = session();
    reviewed_seed::run(&mut s, allocation("A", None, false));
    let report = finance_network::finance_report(&s).unwrap();
    assert!(report.project_share_percent.is_none());
    assert!(!serde_json::to_string(&report.records).unwrap().contains("share_percent"));
}
