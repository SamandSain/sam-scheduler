//! CODES-DICT-2 (STRUCTURE-008): a secure activity code type is enforced on every assignment path. The server
//! decides it from what staging changed (`SecureAssignments`): a global change and a reflection merge that assign or
//! clear a value of a secure type are named; the same requests on an ordinary type, or on a project with no secure
//! type, are not. Written at build time and compiled; it runs at the end-of-build testing.
use sam_commands::{Session, global_change as gc, lan::ProjectRevision, new_document, privilege_checks::SecureAssignments, reflections as rf};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) {
    s.allow_direct_family_editing();
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}

/// Activities A and B; code PHASE (DESIGN, BUILD) and code TRADE (EL, PL); A has PHASE=DESIGN and TRADE=EL.
fn project(secure: &[&str]) -> Session {
    let mut s = Session::new(new_document("SECA", "Secure assignments", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Pour {id}"),"wbs":"ROOT","duration_hours":8}));
    }
    for (code, values) in [("PHASE", ["DESIGN", "BUILD"]), ("TRADE", ["EL", "PL"])] {
        command(&mut s, json!({"command":"save_activity_code_definition","id":code,"name":code,"max_length":10,"replace":false}));
        for value in values {
            command(&mut s, json!({"command":"save_activity_code_value","code_id":code,"value":{"id":value,"name":value,"description":""},"replace":false}));
        }
    }
    command(&mut s, json!({"command":"assign_activity_code","activity_id":"A","code_id":"PHASE","value_id":"DESIGN","replace":false}));
    command(&mut s, json!({"command":"assign_activity_code","activity_id":"A","code_id":"TRADE","value_id":"EL","replace":false}));
    for code in secure {
        command(&mut s, json!({"command":"set_activity_code_secure","id":code,"secure":true}));
    }
    s
}

fn rule(id: &str, code: &str, value: &str) -> Value {
    json!({"id":id,"name":id,"match_mode":"all","conditions":[{"field":"activity_id","operator":"equals","value":"A"}],
        "then":[{"field":format!("activity_code:{code}"),"operator":"set","value":value}]})
}

fn global_reason(s: &Session, id: &str, code: &str, value: &str) -> Option<String> {
    let snapshot = SecureAssignments::of(s.document());
    let request: gc::Request = serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[
        {"command":"save_rule","rule":rule(id, code, value),"replace":false},{"command":"apply_rule","id":id}]})).unwrap();
    let (staged, _) = gc::stage(current(s), &request).unwrap();
    snapshot.and_then(|before| before.reason_after(staged.document()))
}

#[test]
fn a_global_change_that_writes_a_secure_type_is_named_and_an_ordinary_type_is_not() {
    let s = project(&["PHASE"]);
    let reason = global_reason(&s, "R1", "PHASE", "BUILD").expect("PHASE is secure");
    assert!(reason.contains("PHASE") && reason.contains("secure"), "{reason}");
    assert_eq!(global_reason(&s, "R2", "TRADE", "PL"), None, "TRADE is an ordinary type");
}

#[test]
fn a_project_with_no_secure_type_never_needs_the_item() {
    let s = project(&[]);
    assert!(SecureAssignments::of(s.document()).is_none());
    assert_eq!(global_reason(&s, "R1", "PHASE", "BUILD"), None);
}

#[test]
fn a_reflection_merge_that_changes_a_secure_assignment_is_named_but_its_edit_is_not() {
    let s = project(&["PHASE"]);
    let stage = |s: &Session, changes: Value| rf::stage(current(s), &serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).unwrap()).unwrap();
    let created = stage(&s, json!([{"command":"create_reflection","id":"R1","name":"What if"}]));
    let edited = stage(&created, json!([{"command":"edit_reflection","commands":[
        {"command":"assign_activity_code","activity_id":"A","code_id":"PHASE","value_id":"BUILD","replace":true}]}]));
    // Editing the reflection's own copy leaves the source assignments as they were.
    let before = SecureAssignments::of(created.document()).unwrap();
    assert_eq!(before.reason_after(edited.document()), None);
    let selected: Vec<String> = rf::report(&edited).unwrap()["changes"].as_array().unwrap().iter()
.map(|c| c["change"].as_str().unwrap().to_owned()).collect();
    assert!(!selected.is_empty());
    let merged = stage(&edited, json!([{"command":"merge_reflection","select":selected,"resolutions":{}}]));
    let reason = before.reason_after(merged.document()).expect("the merge writes PHASE on the source");
    assert!(reason.contains("PHASE"), "{reason}");
}
