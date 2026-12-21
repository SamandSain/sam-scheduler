//! New activity names for a shared (company) project (Replace, Spell Check, Global Names): one change on the activity
//! route, staged by the server exactly as a local project stages it. A stale old name, a second change in the same request
//! or a Schedule request is refused, and staging never touches the stored revision.
use sam_commands::{Session, activity_network, lan::ProjectRevision, new_document};
use serde_json::{Value, json};

fn stored() -> ProjectRevision {
    let mut s = Session::new(new_document("GN", "Names", "2027-01-04 08:00").unwrap()).unwrap();
    for (id, name) in [("A", "Pour concrete"), ("B", "Fix steel")] {
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    }
    s.schedule().unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn request(changes: Value, schedule: bool) -> activity_network::Request {
    serde_json::from_value(json!({"expected_revision": 1, "changes": changes, "schedule": schedule})).unwrap()
}
fn rename(id: &str, old: &str, new: &str) -> Value {
    json!({"command":"global_names","changes":[{"activity_id":id,"old_name":old,"new_name":new}]})
}
fn name_of(s: &Session, id: &str) -> String {
    s.document().activity_names.get(id).cloned().unwrap()
}

#[test]
fn staging_new_names_changes_only_the_staged_copy() {
    let current = stored();
    let before = serde_json::to_value(&current.state).unwrap();
    let staged = activity_network::stage(current.clone(), &request(json!([rename("A", "Pour concrete", "Pour slab")]), false)).unwrap();
    assert_eq!(name_of(&staged, "A"), "Pour slab");
    assert_eq!(name_of(&staged, "B"), "Fix steel", "an activity not named in the change keeps its name");
    assert_eq!(serde_json::to_value(&current.state).unwrap(), before, "the stored revision is untouched");
}

#[test]
fn a_stale_old_name_is_refused() {
    let error = activity_network::stage(stored(), &request(json!([rename("A", "Some other name", "Pour slab")]), false)).map(|_| ()).unwrap_err();
    assert!(error.contains("changed since the Preview") || error.contains("Preview again"), "{error}");
}

#[test]
fn new_names_are_their_own_change_without_a_schedule() {
    let other = json!({"command":"start_on","id":"B","date":"2027-01-06 08:00"});
    let mixed = activity_network::stage(stored(), &request(json!([rename("A", "Pour concrete", "Pour slab"), other]), false)).map(|_| ()).unwrap_err();
    assert!(mixed.contains("own change"), "{mixed}");
    let scheduled = activity_network::stage(stored(), &request(json!([rename("A", "Pour concrete", "Pour slab")]), true)).map(|_| ()).unwrap_err();
    assert!(scheduled.contains("own change"), "{scheduled}");
}

#[test]
fn an_unknown_activity_and_an_empty_change_are_refused() {
    assert!(activity_network::stage(stored(), &request(json!([rename("Z", "x", "y")]), false)).is_err());
    assert!(activity_network::stage(stored(), &request(json!([{"command":"global_names","changes":[]}]), false)).is_err());
}
