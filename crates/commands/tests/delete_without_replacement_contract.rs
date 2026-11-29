//! UI-03 delete without replacement: a funding source, role or cost account is deleted with no replacement
//! after the plan lists what is cleared or deleted with it; a calendar in use and an item with children are refused.
use sam_commands::{Command, Session, lan::ProjectRevision, new_document, replacement, resource_network::{self, Request}};
use serde_json::{Value, json};

fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    stage_at(s, s.revision(), changes)
}
fn stage_at(s: &Session, expected: i64, changes: Value) -> Result<Session, String> {
    let r: Request = serde_json::from_value(json!({"expected_revision":expected,"changes":changes,"schedule":false})).unwrap();
    resource_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r)
}
fn detail(record: Value) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":false}})
}
fn finance(record: Value) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","replace":false,"record":record}})
}
fn base() -> Session {
    let mut s = Session::new(new_document("NOREP", "No replacement", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    stage(&s, json!([{"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}])).unwrap()
}

#[test]
fn a_funding_source_is_deleted_with_its_funding_and_a_stale_revision_writes_nothing() {
    let s = stage(&base(), json!([
        finance(json!({"kind":"sam_funding_source_v1","id":"S","name":"State","parent_id":null})),
        finance(json!({"kind":"sam_project_funding_v1","source_id":"S","amount":{"currency":"CAD","amount":"100.00"}}))
    ])).unwrap();
    let plan = replacement::funding_source_without_replacement(s.document(), "S").unwrap();
    assert!(plan.moves.is_empty() && plan.removed.len() == 1);
    assert!(plan.lines()[0].starts_with("Deleted with it"));
    let change = json!([{"command":"replace_funding_source","id":"S"}]);
    let staged = stage(&s, change.clone()).unwrap();
    assert!(sam_domain::finance::read(staged.document()).unwrap().iter().all(|r| !matches!(r, sam_domain::finance::Record::Source { id, .. } if id == "S")));
    assert!(stage_at(&s, s.revision() + 1, change).is_err());
    assert!(sam_domain::finance::read(s.document()).unwrap().iter().any(|r| matches!(r, sam_domain::finance::Record::Source { id, .. } if id == "S")));
}

#[test]
fn a_role_is_deleted_with_its_qualifications_and_a_parent_role_is_refused() {
    let s = stage(&base(), json!([
        detail(json!({"kind":"sam_resource_role_v1","id":"W","name":"Welder"})),
        detail(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"W","proficiency":"master"})),
        detail(json!({"kind":"sam_resource_primary_role_v1","resource_id":"L","role_id":"W"}))
    ])).unwrap();
    let plan = replacement::role_without_replacement(s.document(), "W").unwrap();
    assert!(plan.moves.is_empty());
    assert_eq!(plan.resource_ids, ["L"]);
    let staged = stage(&s, json!([{"command":"replace_role","id":"W","resource_ids":["L"]}])).unwrap();
    assert!(!sam_domain::resource_details::read(staged.document()).unwrap().iter().any(|r| matches!(r, sam_domain::resource_details::Record::Role { id, .. } if id == "W")));
    // The shown resources must match: a list that differs writes nothing.
    assert!(stage(&s, json!([{"command":"replace_role","id":"W","resource_ids":[]}])).is_err());
    let with_child = stage(&s, json!([detail(json!({"kind":"sam_resource_role_v1","id":"C","name":"Child","parent_id":"W"}))])).unwrap();
    assert!(replacement::role_without_replacement(with_child.document(), "W").unwrap_err().contains("child roles"));
    assert!(replacement::role_without_replacement(s.document(), "NOPE").is_err());
}

#[test]
fn a_calendar_in_use_cannot_be_deleted_without_a_replacement_and_the_default_is_refused() {
    let s = base();
    let default = s.document().input.calendar.id.clone();
    assert!(replacement::calendar_without_replacement(s.document(), &default).unwrap_err().contains("default calendar"));
    assert!(replacement::calendar_without_replacement(s.document(), "NOPE").is_err());
}
