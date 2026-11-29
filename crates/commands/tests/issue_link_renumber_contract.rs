mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, activity_network, lan::{ProjectRevision, preview_identity}, new_document};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) { s.execute(serde_json::from_value(v).unwrap()).unwrap(); }
fn task(s: &mut Session, id: &str, name: &str, hours: u32) {
    command(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":"ROOT","duration_hours":hours}));
}
fn issue(id: &str, links: &[&str]) -> Value {
    json!({"command":"save_issue","replace":false,"issue":{"id":id,"title":"Swap check","description":"","status":"open","activity_ids":links}})
}
fn links(s: &Session) -> Vec<(String, Vec<String>)> {
    s.document().project_issues.iter().map(|r| (r["id"].as_str().unwrap().to_owned(),
        r["activity_ids"].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap().to_owned()).collect()).unwrap_or_default())).collect()
}
fn named(s: &Session, id: &str) -> String { s.document().activity_names[id].clone() }
fn base() -> Session {
    let mut s = Session::new(new_document("SWAP", "Swap", "2025-01-06 08:00").unwrap()).unwrap();
    task(&mut s, "H1", "Linked task", 6);
    task(&mut s, "H2", "Other task", 4);
    task(&mut s, "H4", "Unlinked", 2);
    command(&mut s, issue("I-SWAP", &["H1"]));
    command(&mut s, issue("I-BOTH", &["H2", "H1"]));
    command(&mut s, issue("I-NONE", &[]));
    s
}
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    activity_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() },
        &serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).unwrap())
}
fn swap() -> Value { json!([{"command":"renumber_activities","rows":[{"original":"H1","proposed":"H2"},{"original":"H2","proposed":"H1"}]}]) }

#[test]
fn swap_renumber_moves_issue_links_through_preview_commit_reopen_and_undo() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("swap.db")).unwrap();
    let mut s = base();
    s.save(&mut w).unwrap();
    let original = json!(s.state());
    let staged = stage(&s, swap()).unwrap();
    // Preview: links follow the activity, not the old ID string.
    assert_eq!(named(&staged, "H2"), "Linked task");
    assert_eq!(links(&staged), vec![("I-SWAP".into(), vec!["H2".into()]), ("I-BOTH".into(), vec!["H1".into(), "H2".into()]), ("I-NONE".into(), vec![])]);
    assert_eq!(staged.document().project_issues[2], s.document().project_issues[2]);
    assert_eq!(json!(s.state()), original, "preview writes nothing to the input");
    assert_eq!(json!(Session::open(&w, "SWAP").unwrap().state()), original, "preview writes nothing to the store");
    let preview = preview_identity([(staged.revision(), staged.state())]).unwrap();
    // Commit equals preview; reopen in a fresh store handle equals both.
    let revision = w.save_project_group([(staged.revision(), staged.state(), staged.dirty())]).unwrap()[0];
    drop(w);
    let w = sam_storage::Workspace::open(&temp.path().join("swap.db")).unwrap();
    let reopened = Session::open(&w, "SWAP").unwrap();
    assert_eq!(reopened.revision(), revision);
    assert_eq!(json!(reopened.state()), json!(staged.state()));
    assert_eq!(preview_identity([(staged.revision(), reopened.state())]).unwrap(), preview);
    // In-session Undo restores the original links and IDs exactly.
    let mut undone = stage(&s, swap()).unwrap();
    assert!(undone.undo());
    assert_eq!(json!(undone.state()), original);
    // Durable reversal through a second reviewed swap restores the original document.
    let mut w = w;
    let back = stage(&reopened, swap()).unwrap();
    w.save_project_group([(back.revision(), back.state(), back.dirty())]).unwrap();
    let restored = Session::open(&w, "SWAP").unwrap();
    assert_eq!(json!(restored.document()), json!(s.document()));
}

#[test]
fn plain_renumber_cut_and_copy_keep_links_on_the_same_activity() {
    let s = base();
    // A plain renumber now carries the link instead of refusing it.
    let renamed = stage(&s, json!([{"command":"renumber_activities","rows":[{"original":"H1","proposed":"H3"}]}])).unwrap();
    assert_eq!(links(&renamed)[0].1, vec!["H3".to_string()]);
    assert_eq!(named(&renamed, "H3"), "Linked task");
    // A cut that swaps IDs is a move: links follow the activities.
    let cut = stage(&s, json!([{"command":"paste_activities","ids":["H1","H2"],"cut":true,"wbs":"ROOT",
        "rows":[{"original":"H1","proposed":"H2"},{"original":"H2","proposed":"H1"}],"options":{}}])).unwrap();
    assert_eq!(named(&cut, "H2"), "Linked task");
    assert_eq!(links(&cut)[0].1, vec!["H2".to_string()]);
    assert_eq!(links(&cut)[1].1, vec!["H1".to_string(), "H2".to_string()]);
    // A copy leaves links on the original activities.
    let copy = stage(&s, json!([{"command":"paste_activities","ids":["H1"],"cut":false,"wbs":"ROOT",
        "rows":[{"original":"H1","proposed":"H9"}],"options":{}}])).unwrap();
    assert_eq!(links(&copy), links(&s));
    // A single-ID edit carries the link exactly as a one-row renumber does.
    let edited = stage(&s, json!([{"command":"upsert_activity_precise","previous_id":"H1","id":"H1X","name":"Linked task","wbs":"ROOT","duration_hours":6,"activity_type":null}])).unwrap();
    let one_row = stage(&s, json!([{"command":"renumber_activities","rows":[{"original":"H1","proposed":"H1X"}]}])).unwrap();
    assert_eq!(links(&edited), links(&one_row));
    assert_eq!(links(&edited)[0].1, vec!["H1X".to_string()]);
    assert_eq!(named(&edited, "H1X"), "Linked task");
    // Deleting the linked activity still refuses, and names the issue to change.
    let before = json!(s.state());
    let err = stage(&s, json!([{"command":"delete_activity","id":"H1"}])).err().unwrap();
    assert!(err.contains("Remove activity H1 from project issue") && err.contains("before deleting it"), "{err}");
    assert_eq!(json!(s.state()), before);
}

#[test]
fn unrecognized_issue_records_refuse_id_changes_without_mutation() {
    let mut doc = new_document("OPAQUE", "Opaque", "2025-01-06 08:00").unwrap();
    doc.project_issues.push(json!({"kind":"future_issue","activity_ids":["H1"]}));
    let mut s = Session::new(doc).unwrap();
    task(&mut s, "H1", "Linked task", 6);
    task(&mut s, "H2", "Other task", 4);
    let before = json!(s.state());
    let err = stage(&s, swap()).err().unwrap();
    assert!(err.contains("unrecognized issue records"), "{err}");
    let err = stage(&s, json!([{"command":"paste_activities","ids":["H1"],"cut":true,"wbs":"ROOT","rows":[{"original":"H1","proposed":"H5"}],"options":{}}])).err().unwrap();
    assert!(err.contains("unrecognized issue records"), "{err}");
    // Single-ID edits and deletes are refused likewise (verify-19 MF-A): two single edits
    let edit = |previous: &str, id: &str, name: &str, hours: u32| json!({"command":"upsert_activity_precise","previous_id":previous,"id":id,"name":name,"wbs":"ROOT","duration_hours":hours,"activity_type":null});
    for (changes, needle) in [
        (json!([edit("H1", "H1X", "Linked task", 6), edit("H2", "H1", "Other task", 4)]), "Activity IDs cannot change while unrecognized issue records exist"),
        (json!([edit("H2", "H3", "Other task", 4)]), "Activity IDs cannot change while unrecognized issue records exist"),
        (json!([{"command":"delete_activity","id":"H1"}]), "Activities cannot be deleted while unrecognized issue records exist"),
        (json!([{"command":"delete_activity","id":"H2"}]), "Activities cannot be deleted while unrecognized issue records exist"),
    ] {
        let err = stage(&s, changes).err().unwrap();
        assert!(err.contains(needle), "{needle}: {err}");
    }
    assert!(s.execute(serde_json::from_value(json!({"command":"delete_activity","id":"H2"})).unwrap()).is_err());
    assert_eq!(json!(s.state()), before);
    // Edits that keep every ID, and new activities, still work.
    let kept = stage(&s, json!([edit("H1", "H1", "Renamed", 6), {"command":"upsert_activity_precise","previous_id":null,"id":"H7","name":"New","wbs":"ROOT","duration_hours":2,"activity_type":null}])).unwrap();
    assert_eq!(named(&kept, "H1"), "Renamed");
    assert_eq!(kept.document().project_issues, s.document().project_issues);
}
