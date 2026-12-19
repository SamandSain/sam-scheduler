//! Replace in Assign Resources and Assign Roles: the resource or role on an assignment is swapped
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document, replacement};
use sam_domain::{
    resource_details::{self, Record},
    user_preferences::{AssignmentRecalc, ReplaceBasis},
};
use serde_json::{Value, json};

fn run(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn try_run(s: &mut Session, v: Value) -> Result<(), String> {
    reviewed_seed::try_run(s, v)
}
fn replace(activity: &str, from: &str, to: &str, basis: ReplaceBasis, choice: Option<ReplaceBasis>) -> Value {
    json!({"command":"edit_assignment_with_preferences","edit":{
        "operation":"replace","activity_id":activity,"from_resource_id":from,"to_resource_id":to,
        "basis":basis,"choice":choice,"resource_assignments":AssignmentRecalc::Preserve}})
}
/// Activity A (8 h) with resource L assigned 8 units; K is free; M is Material.
fn base() -> Session {
    let mut s = Session::new(new_document("RPL", "Replace", "2025-01-06 08:00").unwrap()).unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}));
    for (id, kind) in [("L", "labor"), ("K", "labor"), ("M", "material")] {
        run(&mut s, json!({"command":"add_resource","id":id,"name":id,"resource_type":kind}));
    }
    run(&mut s, json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"10"}}));
    run(&mut s, json!({"command":"set_resource_price","resource_id":"K","price":{"currency":"CAD","amount":"20"}}));
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"}));
    run(&mut s, json!({"command":"set_assignment_pricing","activity_id":"A","resource_id":"L","price_type":2,"override_price_per_hour":null}));
    s
}
fn rows(s: &Session) -> Vec<Value> {
    s.document().input.activities.iter().find(|a| a.id == "A").unwrap().resources.clone()
}

#[test]
fn replace_keeps_every_other_field_of_the_assignment() {
    let mut s = base();
    let before = rows(&s);
    assert_eq!(before.len(), 1);
    run(&mut s, replace("A", "L", "K", ReplaceBasis::Current, Some(ReplaceBasis::Current)));
    let after = rows(&s);
    assert_eq!(after.len(), 1, "one assignment, swapped in place");
    assert_eq!(after[0]["resource_id"], "K");
    let mut expected = before[0].clone();
    expected["resource_id"] = json!("K");
    assert_eq!(after[0], expected, "units, Units/Time, driving, curve, price choice and cost all stay");
}

#[test]
fn replace_keeps_a_held_planned_cost_and_clears_calculated_results() {
    let s = base();
    let mut d = s.document().clone();
    d.input.activities[0].resources[0]["planned_cost"] = json!({"currency":"CAD","amount":"123.45"});
    let mut s2 = Session::new(d).unwrap();
    s2.schedule().unwrap();
    assert!(s2.state().calculation.is_some());
    run(&mut s2, replace("A", "L", "K", ReplaceBasis::Current, Some(ReplaceBasis::Current)));
    assert_eq!(rows(&s2)[0]["planned_cost"], json!({"currency":"CAD","amount":"123.45"}));
    assert!(s2.state().calculation.is_none(), "the project's calculated results are cleared");
    // Costs follow the new resource at the next calculation: nothing about L is left on the assignment.
    assert!(!json!(s2.document().input.activities[0].resources).to_string().contains("\"L\""));
}

#[test]
fn replace_refuses_in_plain_words() {
    let mut s = base();
    run(&mut s, json!({"command":"add_resource","id":"J","name":"J","resource_type":"labor"}));
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"J","planned_units_hours":"4","remaining_units_hours":"4"}));
    let before = json!(s.document());
    let go = |s: &mut Session, from: &str, to: &str| try_run(s, replace("A", from, to, ReplaceBasis::Current, Some(ReplaceBasis::Current)));
    assert!(go(&mut s, "L", "NOPE").unwrap_err().contains("Unknown replacement resource"));
    assert!(go(&mut s, "L", "J").unwrap_err().contains("already assigned"));
    assert!(go(&mut s, "L", "M").unwrap_err().contains("Material"));
    assert!(go(&mut s, "NOPE", "K").unwrap_err().contains("not assigned"));
    assert!(go(&mut s, "L", "L").unwrap_err().contains("different"));
    // A Prompt preference with no answer asks rather than guesses.
    assert!(try_run(&mut s, replace("A", "L", "K", ReplaceBasis::Prompt, None)).unwrap_err().contains("Preferences say to ask"));
    assert_eq!(json!(s.document()), before, "a refusal changes nothing");
    // Started work keeps the work done.
    let mut d = s.document().clone();
    d.input.activities[0].status = "in_progress".into();
    // A started activity as the project rules hold it: its actual start, remaining duration and each assignment's actual units.
    d.input.activities[0].actual_start = Some("2025-01-06 08:00".into());
    d.input.activities[0].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(8));
    for row in d.input.activities[0].resources.iter_mut() {
        row["actual_units_hours"] = json!("0");
    }
    let mut started = Session::new(d).unwrap();
    assert!(go(&mut started, "L", "K").unwrap_err().contains("Not Started"));
}

#[test]
fn replace_moves_the_cost_account_link_and_names_assignment_codes() {
    let mut s = base();
    run(&mut s, json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":"CA1","name":"Labour","description":"","parent_id":null},"replace":false}));
    run(&mut s, json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"CA1"}));
    run(&mut s, replace("A", "L", "K", ReplaceBasis::Current, Some(ReplaceBasis::Current)));
    let links = &s.document().resource_cost_accounts;
    assert_eq!(links.len(), 1);
    assert_eq!((links[0]["activity_id"].as_str(), links[0]["resource_id"].as_str()), (Some("A"), Some("K")));
}

#[test]
fn undo_restores_the_old_assignment_exactly() {
    let mut s = base();
    let before = json!(s.document());
    run(&mut s, replace("A", "L", "K", ReplaceBasis::Current, Some(ReplaceBasis::Current)));
    assert_ne!(json!(s.document()), before);
    assert!(s.undo(), "one step");
    assert_eq!(json!(s.document()), before);
}

fn role_session() -> Session {
    let mut s = base();
    for (id, name) in [("W", "Welder"), ("X", "Fitter")] {
        run(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_role_v1","id":id,"name":name},"replace":false}}));
    }
    run(&mut s, json!({"command":"assign_role","activity_id":"A","role_id":"W","planned_units_hours":"6","remaining_units_hours":"6"}));
    s
}

#[test]
fn replace_role_keeps_the_hours_and_one_undo_step_reverts_it() {
    let mut s = role_session();
    let before = json!(s.document());
    let plan = replacement::activity_role(s.document(), "A", "W", "X").unwrap();
    run(&mut s, json!({"command":"replace_activity_role","activity_id":"A","role_id":"W","replacement":"X","resource_ids":plan.resource_ids}));
    let details = resource_details::read(s.document()).unwrap();
    assert!(details.iter().any(|r| matches!(r, Record::RoleDemand { activity_id, role_id, planned_hours, remaining_hours, .. }
        if activity_id == "A" && role_id == "X" && planned_hours == "6" && remaining_hours == "6")));
    assert!(!details.iter().any(|r| matches!(r, Record::RoleDemand { role_id, .. } if role_id == "W")));
    assert!(s.undo());
    assert_eq!(json!(s.document()), before);
}

#[test]
fn replace_role_refuses_a_role_the_activity_already_asks_for_or_does_not_know() {
    let mut s = role_session();
    run(&mut s, json!({"command":"assign_role","activity_id":"A","role_id":"X","planned_units_hours":"2","remaining_units_hours":"2"}));
    assert!(replacement::activity_role(s.document(), "A", "W", "X").unwrap_err().contains("already requests"));
    assert!(replacement::activity_role(s.document(), "A", "W", "NOPE").unwrap_err().contains("Unknown replacement role"));
    assert!(replacement::activity_role(s.document(), "A", "W", "W").is_err());
}
