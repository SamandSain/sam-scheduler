//! The browser try-out keeps its project in memory and has no commit: a baseline is captured from the project as it is.
use sam_commands::{Session, new_document};
use sam_domain::baselines::BaselineMeta;
use serde_json::json;

#[test]
fn a_baseline_is_captured_from_a_project_that_was_never_committed() {
    let mut s = Session::new(new_document("TRY-1", "Try-out", "2026-11-02 08:00").unwrap()).unwrap();
    s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A1000","name":"A1000","wbs":"ROOT","duration_hours":16})).unwrap()).unwrap();
    s.schedule().unwrap();
    // The ordinary capture still wants a commit first.
    assert_eq!(s.capture_baseline_with("Plan", BaselineMeta::default()).unwrap_err(), "Commit current changes before capturing a baseline");
    // The try-out's capture does not.
    let id = s.capture_baseline_in_memory("Plan", BaselineMeta::default()).unwrap();
    assert!(s.list_baselines().iter().any(|b| b.id == id && b.name == "Plan"));
    assert_eq!(s.baseline_bytes(&id).unwrap(), s.state().baselines[&id].snapshot_json.as_bytes());
    assert!(s.baseline_bytes("missing").is_err());
    // The same name twice is still refused.
    assert!(s.capture_baseline_in_memory("Plan", BaselineMeta::default()).is_err());
}
