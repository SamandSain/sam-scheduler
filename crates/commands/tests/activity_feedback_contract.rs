//! ACTIVITIES-019 (local part): notes to resources and resource feedback with a new flag.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::{
    activity_details::{self, Edit, FeedbackKind, Record},
    layouts::{ActivityColumn, ActivityLayout},
};
use serde_json::{Value, json};

fn session() -> Session {
    let mut s = Session::new(new_document("FB", "Feedback", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A100", "B100"] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}));
    }
    s
}
fn edit(s: &mut Session, v: Value) -> Result<(), String> {
    reviewed_seed::try_run(s, json!({"command":"edit_activity_details","edit":v}))
}
fn feedback(id: &str, direction: &str, unread: bool) -> Value {
    json!({"operation":"save","replace":false,"record":{"kind":"sam_activity_feedback_v1","activity_id":"A100","id":id,"direction":direction,"resource_id":"R1","text":"Crane booked \u{c9}tage","unread":unread}})
}
fn new_column(s: &Session, activity: &str) -> Option<String> {
    let layout = ActivityLayout { columns: vec![ActivityColumn::Id, ActivityColumn::NewFeedback], ..Default::default() };
    let report = s.activity_report_for_layout(Some(&layout)).unwrap();
    report.rows.iter().find(|r| r.activity_id == activity).unwrap().cells[1].value.clone()
}

#[test]
fn feedback_is_new_until_read_and_survives_undo_free_round_trip() {
    let mut s = session();
    edit(&mut s, feedback("F1", "resource_feedback", true)).unwrap();
    edit(&mut s, feedback("F2", "note_to_resource", false)).unwrap();
    assert_eq!(activity_details::new_feedback(s.document()).unwrap().get("A100"), Some(&1));
    assert_eq!(new_column(&s, "A100"), Some("1".into()));
    assert_eq!(new_column(&s, "B100"), None);
    assert_eq!(activity_details::report(s.document()).unwrap().new_feedback, 1);
    // Mark read clears the flag and keeps the text.
    edit(&mut s, json!({"operation":"mark_feedback_read","activity_id":"A100","id":"F1"})).unwrap();
    assert!(activity_details::new_feedback(s.document()).unwrap().is_empty());
    assert_eq!(new_column(&s, "A100"), None);
    let rows = activity_details::read(s.document()).unwrap();
    assert!(rows.iter().any(|r| matches!(r, Record::Feedback { id, text, unread: false, direction: FeedbackKind::ResourceFeedback, .. } if id == "F1" && text.contains('\u{c9}'))));
    // Remove drops the entry; an unknown ID is refused.
    edit(&mut s, json!({"operation":"remove_feedback","activity_id":"A100","id":"F2"})).unwrap();
    assert!(edit(&mut s, json!({"operation":"remove_feedback","activity_id":"A100","id":"F2"})).is_err());
    assert!(edit(&mut s, json!({"operation":"mark_feedback_read","activity_id":"A100","id":"NOPE"})).is_err());
}

#[test]
fn feedback_rules_refuse_bad_entries() {
    let mut s = session();
    // A note to a resource is never new; text is required; the activity must exist; IDs are unique.
    assert!(edit(&mut s, feedback("F1", "note_to_resource", true)).is_err());
    let mut blank = feedback("F1", "resource_feedback", true);
    blank["record"]["text"] = json!("  ");
    assert!(edit(&mut s, blank).is_err());
    let mut ghost = feedback("F1", "resource_feedback", true);
    ghost["record"]["activity_id"] = json!("NOPE");
    assert!(edit(&mut s, ghost).is_err());
    edit(&mut s, feedback("F1", "resource_feedback", true)).unwrap();
    assert!(edit(&mut s, feedback("f1", "resource_feedback", true)).is_err());
    // Deleting an activity that holds feedback is refused until the entries are removed.
    assert!(reviewed_seed::try_run(&mut s, json!({"command":"delete_activity","id":"A100"})).is_err());
    let _ = Edit::RemoveFeedback { activity_id: "A100".into(), id: "F1".into() };
}
