//! (`sam_domain::resource_cost_accounts`, set through the reviewed `SetResourceCostAccount`); the new-project XER
//! writer carries it as the ACCOUNT row's acct_id on the assignment's TASKRSRC row instead of refusing the export.
//! Written with the work; run once at the end of the whole build.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use serde_json::json;

/// The rows of one XER table as field -> value maps.
fn table(text: &str, name: &str) -> Vec<std::collections::BTreeMap<String, String>> {
    let mut fields: Vec<String> = Vec::new();
    let mut inside = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        match cells.first().copied() {
            Some("%T") => inside = cells.get(1) == Some(&name),
            Some("%F") if inside => fields = cells[1..].iter().map(|s| s.to_string()).collect(),
            Some("%R") if inside => out.push(fields.iter().cloned().zip(cells[1..].iter().map(|s| s.to_string())).collect()),
            _ => {}
        }
    }
    out
}

fn project() -> Session {
    let mut s = Session::new(new_document("CAX", "Cost account export", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(sam_commands::Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}));
    reviewed_seed::run(&mut s, json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"USD","amount":"10"}}));
    reviewed_seed::run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"}));
    for (id, name) in [("C1", "Site works"), ("C2", "Design")] {
        reviewed_seed::run(&mut s, json!({"command":"save_cost_account","replace":false,"account":{"kind":"sam_cost_account_v1","id":id,"name":name,"description":"","parent_id":null}}));
    }
    s
}

#[test]
fn the_assignment_cost_account_is_written_as_taskrsrc_acct_id() {
    let mut s = project();
    reviewed_seed::run(&mut s, json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"C2"}));
    let doc = s.document().clone();
    assert_eq!(sam_domain::resource_cost_accounts::read(&doc).unwrap().len(), 1);
    let text = String::from_utf8(sam_exchange::project_export::export(&doc, "2025-01-06", "USD").expect("the link no longer refuses the export").bytes).unwrap();
    let accounts = table(&text, "ACCOUNT");
    let c2 = accounts.iter().find(|r| r["acct_short_name"] == "C2").expect("ACCOUNT row of C2");
    let assignments = table(&text, "TASKRSRC");
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0]["acct_id"], c2["acct_id"], "TASKRSRC acct_id names C2's ACCOUNT row");
}

#[test]
fn an_assignment_without_a_cost_account_writes_an_empty_acct_id_and_clearing_works() {
    let mut s = project();
    reviewed_seed::run(&mut s, json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"C1"}));
    reviewed_seed::run(&mut s, json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":null}));
    let doc = s.document().clone();
    assert!(doc.resource_cost_accounts.is_empty());
    let text = String::from_utf8(sam_exchange::project_export::export(&doc, "2025-01-06", "USD").unwrap().bytes).unwrap();
    assert_eq!(table(&text, "TASKRSRC")[0]["acct_id"], "");
}
