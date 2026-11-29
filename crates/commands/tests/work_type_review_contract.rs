use sam_commands::{Session, new_document, resource_network, lan::ProjectRevision};
use serde_json::{json, Value};

fn fixture() -> Session {
    let mut doc = serde_json::to_value(new_document("TYPE-REVIEW", "Pair", "2025-01-06 08:00").unwrap()).unwrap();
    doc["input"]["activities"] = json!([{"id":"A","wbs":"ROOT","type":"task_dependent","calendar":"STANDARD-5D","duration_hours":4,"status":"not_started","duration_type":"fixed_duration_and_units","percent_complete_type":"duration","actual_start":null,"actual_finish":null,"constraints":[],"resources":[],"expected_finish":null}]);
    doc["activity_names"] = json!({"A":"A"});
    let s = Session::new(serde_json::from_value(doc).unwrap()).unwrap();
    Session::from_persisted_state(s.state().clone(), 1).unwrap()
}
fn choice(duration: &str) -> Value {
    json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":duration})
}
#[test]
fn supported_pair_changes_need_review_without_publishing_or_leaking_authority() {
    let mut s = fixture();
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    assert!(s.execute(serde_json::from_value(choice("fixed_duration")).unwrap()).unwrap_err().contains("Preview and Commit"));
    assert_eq!(json!(s.state()), before);
    assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), flags);
    let req: resource_network::Request = serde_json::from_value(json!({"expected_revision":1,"changes":[choice("fixed_duration")],"schedule":false})).unwrap();
    let mut staged = resource_network::stage(ProjectRevision {revision:1,state:s.state().clone()}, &req).unwrap();
    assert_eq!(staged.document().input.activities[0].duration_type, "fixed_duration");
    let converted = json!(staged.state());
    assert!(staged.execute(serde_json::from_value(choice("fixed_duration_and_units")).unwrap()).unwrap_err().contains("Preview and Commit"));
    assert_eq!(json!(staged.state()), converted);
    assert!(staged.undo());
    assert_eq!(json!(staged.state()), before);
    assert!(staged.redo());
    assert_eq!(json!(staged.state()), converted);
    s.execute(serde_json::from_value(choice("fixed_duration_and_units")).unwrap()).unwrap();
    assert_eq!(json!(s.state()), before);
    assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), flags);
}
