//! Assignment codes (STRUCTURE-019): global code types and values held by a resource assignment on an activity.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, new_document, structure_codes as codes};
use sam_domain::{assignment_codes, structure_codes::Codes};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) { reviewed_seed::run(s, v); }
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    codes::stage(
        sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() },
        &serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap(),
)
}
fn project() -> Session {
    let mut s = Session::new(new_document("ASG", "Assignment codes", "2027-02-01 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}));
    }
    for (id, name) in [("R1", "Crew one"), ("R2", "Crew two")] {
        command(&mut s, json!({"command":"add_resource","id":id,"name":name,"resource_type":"labor"}));
    }
    for (a, r) in [("A", "R1"), ("A", "R2"), ("B", "R1")] {
        command(&mut s, json!({"command":"add_resource_assignment","activity_id":a,"resource_id":r,"planned_units_hours":"8.00","remaining_units_hours":"8.00"}));
    }
    s
}
fn dictionary() -> Value {
    json!([
        {"command":"save_code_type","subject":"assignment","id":"PHASE","name":"Phase","max_length":10,"replace":false},
        {"command":"save_code_value","subject":"assignment","code_id":"PHASE","value":{"id":"BUILD","name":"Build","description":""},"replace":false},
        {"command":"save_code_value","subject":"assignment","code_id":"PHASE","value":{"id":"FIT","name":"Fit out","description":"","parent_id":"BUILD"},"replace":false},
        {"command":"save_code_value","subject":"assignment","code_id":"PHASE","value":{"id":"TEST","name":"Test","description":""},"replace":false},
    ])
}
fn assign(key: &str, value: &str) -> Value {
    json!({"command":"assign_code","subject":"assignment","subject_id":key,"code_id":"PHASE","value_id":value,"replace":false})
}

#[test]
fn assignment_codes_commit_reopen_filter_group_and_undo() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("asg.db")).unwrap();
    let mut s = project();
    s.save(&mut w).unwrap();
    let mut changes = dictionary();
    for (key, value) in [("A/R1", "FIT"), ("A/R2", "TEST"), ("B/R1", "BUILD")] {
        changes.as_array_mut().unwrap().push(assign(key, value));
    }
    let mut staged = stage(&s, changes).unwrap();
    let preview = codes::preview(&staged).unwrap();
    assert!(s.document().structure_codes.is_empty(), "Preview wrote nothing");
    assert_eq!(preview.codes_report["assignments"][0]["subject_name"], "A / Crew one");
    assert_eq!(preview.codes_report["assignment_codes"][0]["values"][0]["value_path"], json!(["BUILD", "FIT"]));
    staged.save(&mut w).unwrap();
    let reopened = Session::open(&w, "ASG").unwrap();
    assert_eq!(codes::report(&reopened).unwrap(), preview.codes_report);

    // Filter and group: the hierarchy makes BUILD cover FIT; grouping follows the value order.
    let doc = reopened.document();
    let state = Codes::read(doc).unwrap();
    let rows = assignment_codes::view(doc, &state);
    assert_eq!(rows.len(), 3);
    let exact: Vec<_> = assignment_codes::filter(&rows, &state, "PHASE", "BUILD", false).iter().map(|r| (r.activity_id.as_str(), r.resource_id.as_str())).collect();
    assert_eq!(exact, [("B", "R1")]);
    assert_eq!(assignment_codes::filter(&rows, &state, "PHASE", "BUILD", true).len(), 2);
    let groups = assignment_codes::group(&rows, &state, "PHASE");
    assert_eq!(groups.iter().map(|(v, r)| (v.clone(), r.len())).collect::<Vec<_>>(), [(Some("BUILD".into()), 1), (Some("FIT".into()), 1), (Some("TEST".into()), 1)]);

    // One value per assignment and code type; an unknown assignment or value refuses; nothing is written.
    let again = Session::open(&w, "ASG").unwrap();
    assert!(stage(&again, json!([assign("A/R1", "TEST")])).is_err(), "a second value for the same pair refuses");
    assert!(stage(&again, json!([assign("A/R9", "TEST")])).is_err(), "an unknown assignment refuses");
    assert!(stage(&again, json!([assign("A", "TEST")])).is_err(), "a key without a resource refuses");
    assert!(stage(&again, json!([{"command":"remove_code_value","subject":"assignment","code_id":"PHASE","id":"TEST"}])).is_err(), "an assigned value cannot be removed");

    // Clearing and replacing keep the value IDs; Undo restores the latest reviewed change.
    let mut cleared = stage(&again, json!([
        {"command":"clear_code","subject":"assignment","subject_id":"A/R2","code_id":"PHASE"},
        {"command":"assign_code","subject":"assignment","subject_id":"A/R1","code_id":"PHASE","value_id":"TEST","replace":true},
    ])).unwrap();
    cleared.save(&mut w).unwrap();
    let report = codes::report(&Session::open(&w, "ASG").unwrap()).unwrap();
    assert_eq!(report["assignments"].as_array().unwrap().len(), 2);
    let mut undone = stage(&Session::open(&w, "ASG").unwrap(), json!([{"command":"undo_latest"}])).unwrap();
    undone.save(&mut w).unwrap();
    assert_eq!(codes::report(&Session::open(&w, "ASG").unwrap()).unwrap()["assignments"].as_array().unwrap().len(), 3);
}

#[test]
fn an_assignment_that_holds_code_values_cannot_disappear_underneath_them() {
    let mut s = project();
    let mut changes = dictionary();
    changes.as_array_mut().unwrap().push(assign("B/R1", "BUILD"));
    let staged = stage(&s, changes).unwrap();
    s = Session::from_persisted_state(staged.state().clone(), staged.revision()).unwrap();
    // Deleting the activity that holds the assignment, or the resource, refuses and changes nothing.
    let before = serde_json::to_value(s.state()).unwrap();
    assert!(s.execute(serde_json::from_value(json!({"command":"delete_activity","id":"B"})).unwrap()).is_err());
    assert!(s.execute(serde_json::from_value(json!({"command":"delete_resource","id":"R1"})).unwrap()).is_err());
    assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
}
