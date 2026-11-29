//! Enterprise funding source dictionary (RESOURCES-012, SAM's own specification): Preview and Commit with the
//! revision and digest rules, validation of the hierarchy and default shares, survival across reopening, and the
//! refusal to remove a source a project's funding source still names.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, finance_dictionary as dict, lan::PreviewCommit, new_document};
use sam_domain::finance_dictionary::{Change, Dictionary, Source};
use sam_storage::Workspace;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("sam-fd-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}
fn source(id: &str, parent: Option<&str>, share: Option<&str>) -> Source {
    Source { id: id.into(), name: format!("{id} name"), parent_id: parent.map(Into::into), default_share_percent: share.map(Into::into), amount: None, description: None }
}
fn request(revision: i64, sources: Vec<Source>) -> dict::Request {
    dict::Request { change: Change { expected_revision: revision, dictionary: Dictionary { sources, ..Default::default() } } }
}

#[test]
fn a_new_workspace_reads_the_empty_dictionary_at_revision_zero() {
    let db = Workspace::create(&path()).unwrap();
    let saved = dict::read(&db).unwrap();
    assert_eq!(saved.revision, 0);
    assert!(saved.dictionary.sources.is_empty());
}

#[test]
fn preview_saves_nothing_and_commit_survives_reopening() {
    let file = path();
    let mut db = Workspace::create(&file).unwrap();
    let req = request(0, vec![source("TOP", None, None), source("GRANT", Some("TOP"), Some("12.5"))]);
    let p = dict::preview(&db, &req).unwrap();
    assert_eq!(dict::read(&db).unwrap().revision, 0, "Preview saves nothing");
    assert_eq!(p.lines.len(), 2);
    // Lines follow the funding source IDs (GRANT before TOP).
    assert!(p.lines.iter().any(|l| l.contains("GRANT") && l.contains("under TOP") && l.contains("default share 12.5%")), "{:?}", p.lines);
    let saved = dict::commit(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 }).unwrap();
    assert_eq!(saved.revision, 1);
    drop(db);
    assert_eq!(dict::read(&Workspace::open(&file).unwrap()).unwrap(), saved);
}

#[test]
fn a_stale_preview_a_moved_revision_or_an_invalid_dictionary_saves_nothing() {
    let mut db = Workspace::create(&path()).unwrap();
    let req = request(0, vec![source("A", None, None)]);
    let p = dict::preview(&db, &req).unwrap();
    let other = request(0, vec![source("B", None, None)]);
    let other_p = dict::preview(&db, &other).unwrap();
    dict::commit(&mut db, PreviewCommit { request: other, preview_sha256: other_p.preview_sha256 }).unwrap();
    assert!(dict::commit(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 }).is_err());
    for bad in [
        vec![source("A", Some("B"), None), source("B", Some("A"), None)],
        vec![source("A", Some("NOPE"), None)],
        vec![source("A", None, None), source("a", None, None)],
        vec![source("A", None, Some("0"))],
        vec![source("A", None, Some("100.00001"))],
    ] {
        assert!(dict::preview(&db, &request(1, bad)).is_err());
    }
    assert!(dict::preview(&db, &request(1, vec![source("B", None, None)])).is_err(), "no change is refused");
    assert_eq!(dict::read(&db).unwrap().revision, 1);
}

#[test]
fn removing_a_source_a_project_still_names_is_refused() {
    let mut s = Session::new(new_document("FD", "Funding", "2025-01-06 08:00").unwrap()).unwrap();
    s.allow_direct_family_editing();
    reviewed_seed::run(&mut s, json!({"command":"edit_finance","edit":{"operation":"save","replace":false,"record":{
        "kind":"sam_funding_source_v1","id":"LOCAL","name":"Local","parent_id":null,"enterprise_id":"GRANT"}}}));
    let before = Dictionary { sources: vec![source("GRANT", None, None), source("OTHER", None, None)], ..Default::default() };
    let kept = Dictionary { sources: vec![source("GRANT", None, None)], ..Default::default() };
    let dropped = Dictionary { sources: vec![source("OTHER", None, None)], ..Default::default() };
    assert!(before.validate().is_ok());
    assert!(dict::removal_refusals(&[s.document()], &kept).is_empty());
    let refusals = dict::removal_refusals(&[s.document()], &dropped);
    assert_eq!(refusals.len(), 1);
    assert!(refusals[0].contains("LOCAL") && refusals[0].contains("GRANT"));
}
