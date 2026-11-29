//! CODES-DICT (STRUCTURE-008, SAM-only secure activity code types): the secure mark goes through the reviewed
//! activity-codes Preview and Commit, is saved data that reopens equal, older definitions stay byte-equal, and
//! the pure request check names the secure type a request touches. Written at build time and compiled; it runs at the
//! end-of-build testing.
use sam_commands::{Session, activity_code_definitions as codes, lan::ProjectRevision, new_document, privilege_checks};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn store() -> Workspace {
    Workspace::create(&std::env::temp_dir().join(format!("actsecure-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))).unwrap()
}

fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}

fn request(revision: i64, changes: Vec<Value>) -> codes::Request {
    serde_json::from_value(json!({"expected_revision": revision, "changes": changes})).unwrap()
}

fn commit(w: &mut Workspace, s: &Session, r: &codes::Request) -> Session {
    let staged = codes::stage(current(s), r).unwrap();
    let mut session = staged.session;
    session.save(w).unwrap();
    Session::open(w, "SEC").unwrap()
}

fn opened(w: &mut Workspace) -> Session {
    let mut s = Session::new(new_document("SEC", "Secure codes", "2170-02-05 08:00").unwrap()).unwrap();
    s.save(w).unwrap();
    Session::open(w, "SEC").unwrap()
}

fn define(id: &str) -> Value {
    json!({"command":"save_activity_code_definition","id":id,"name":id,"max_length":8,"replace":false})
}

fn mark(id: &str, secure: bool) -> Value {
    json!({"command":"set_activity_code_secure","id":id,"secure":secure})
}

#[test]
fn the_secure_mark_is_saved_reviewed_and_reversible() {
    let mut w = store();
    let s = opened(&mut w);
    let s = commit(&mut w, &s, &request(s.revision(), vec![define("SAFE"), define("SEC")]));
    // An unmarked type serializes exactly as before: no secure key at all.
    assert!(s.document().activity_code_directory.iter().all(|row| row.get("secure").is_none()));
    let r = request(s.revision(), vec![mark("SEC", true)]);
    let preview = codes::preview(&codes::stage(current(&s), &r).unwrap()).unwrap();
    let change = &preview.definitions_report["changes"][0];
    assert_eq!(change["code_id"], "SEC");
    assert_eq!(change["after"]["secure"], true);
    assert!(change["before"].get("secure").is_none());
    let s = commit(&mut w, &s, &r);
    let rows = sam_commands::activity_code_directory(s.document()).unwrap();
    assert!(rows.iter().find(|c| c.id == "SEC").unwrap().secure);
    assert!(!rows.iter().find(|c| c.id == "SAFE").unwrap().secure);
    // The same state twice, and an unknown code, refuse and write nothing.
    assert!(codes::stage(current(&s), &request(s.revision(), vec![mark("SEC", true)])).is_err());
    assert!(codes::stage(current(&s), &request(s.revision(), vec![mark("SAFE", false)])).is_err());
    assert!(codes::stage(current(&s), &request(s.revision(), vec![mark("NOPE", true)])).is_err());
    let s = commit(&mut w, &s, &request(s.revision(), vec![mark("SEC", false)]));
    assert!(sam_commands::activity_code_directory(s.document()).unwrap().iter().all(|c| !c.secure));
    assert!(s.document().activity_code_directory.iter().all(|row| row.get("secure").is_none()));
}

#[test]
fn the_request_check_names_the_secure_type_it_touches() {
    let mut w = store();
    let s = opened(&mut w);
    let s = commit(&mut w, &s, &request(s.revision(), vec![define("SAFE"), define("SEC"), mark("SEC", true)]));
    let value = |code: &str| json!({"command":"save_activity_code_value","code_id":code,"value":{"id":"V","name":"V","description":""},"replace":false});
    let reason = |changes: Vec<Value>| privilege_checks::secure_activity_code_reason(s.document(), &request(s.revision(), changes));
    assert_eq!(reason(vec![value("SAFE")]), None);
    assert_eq!(reason(vec![define("OTHER")]), None);
    assert!(reason(vec![value("SEC")]).unwrap().contains("SEC"));
    assert!(reason(vec![json!({"command":"remove_activity_code_definition","id":"sec"})]).unwrap().contains("secure"));
    assert!(reason(vec![json!({"command":"move_activity_code_value","code_id":"SEC","id":"V","direction":"up"})]).is_some());
    assert!(reason(vec![json!({"command":"set_activity_code_value_color","code_id":"SEC","id":"V","color":null})]).is_some());
    // Marking, or lifting the mark, always needs the item, even on a type that is not secure yet.
    assert!(reason(vec![mark("SAFE", true)]).unwrap().contains("marks"));
    assert!(reason(vec![mark("SEC", false)]).unwrap().contains("lifts"));
    // A request that marks a type secure and then writes to it is covered by the first change.
    assert!(reason(vec![define("NEW"), mark("NEW", true), value("NEW")]).is_some());
    assert!(privilege_checks::secure_assignment_reason(s.document(), &["SEC"]).is_some());
    assert!(privilege_checks::secure_assignment_reason(s.document(), &["SAFE"]).is_none());
}
