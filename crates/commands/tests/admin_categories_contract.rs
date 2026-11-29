use sam_commands::{admin_categories as cats, lan::PreviewCommit};
use sam_domain::categories::{Change, Dictionary, Saved, Usage};
use sam_storage::Workspace;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("sam-cats-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}
fn request(revision: i64, f: impl FnOnce(&mut Dictionary)) -> cats::Request {
    let mut dictionary = Dictionary::default();
    f(&mut dictionary);
    cats::Request { change: Change { expected_revision: revision, dictionary } }
}

#[test]
fn a_new_workspace_reads_the_built_in_set_at_revision_zero() {
    let db = Workspace::create(&path()).unwrap();
    assert_eq!(cats::read(&db).unwrap(), Saved::default());
}

#[test]
fn preview_then_commit_saves_in_order_and_survives_reopening() {
    let file = path();
    let mut db = Workspace::create(&file).unwrap();
    let req = request(0, |d| {
        d.baseline_types.insert(0, "Contract Award".into());
        d.document_status.swap(0, 2);
        d.wbs_category = "Phase".into();
    });
    let p = cats::preview(&db, &req).unwrap();
    assert_eq!(cats::read(&db).unwrap().revision, 0, "Preview saves nothing");
    let saved = cats::commit(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 }).unwrap();
    drop(db);
    let read = cats::read(&Workspace::open(&file).unwrap()).unwrap();
    assert_eq!(read, saved);
    assert_eq!(read.dictionary.baseline_types[0], "Contract Award");
    assert_eq!(read.dictionary.document_status[0], "In Progress");
}

#[test]
fn commit_refuses_a_changed_preview_and_a_stale_revision() {
    let mut db = Workspace::create(&path()).unwrap();
    let req = request(0, |d| d.risk_categories.push("Legal".into()));
    let p = cats::preview(&db, &req).unwrap();
    let wrong = cats::commit(&mut db, PreviewCommit { request: req.clone(), preview_sha256: "0".repeat(64) });
    assert!(wrong.unwrap_err().contains("changed since this Preview"));
    cats::commit(&mut db, PreviewCommit { request: req.clone(), preview_sha256: p.preview_sha256.clone() }).unwrap();
    assert!(cats::commit(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 }).is_err());
    assert_eq!(cats::read(&db).unwrap().dictionary.risk_categories.last().unwrap(), "Legal");
}

#[test]
fn an_assigned_value_cannot_be_removed_and_nothing_is_saved() {
    let mut db = Workspace::create(&path()).unwrap();
    let req = request(0, |d| d.notebook_topics.retain(|t| t.name != "Scope"));
    let p = cats::preview(&db, &req).unwrap();
    let usage = Usage { notebook_topics: ["Scope".to_string()].into(), ..Usage::default() };
    let err = cats::commit_checked(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 }, &usage).unwrap_err();
    assert!(err.contains("Nothing was saved") && err.contains("Scope"));
    assert_eq!(cats::read(&db).unwrap().revision, 0);
}

#[test]
fn an_invalid_value_saves_nothing() {
    let mut db = Workspace::create(&path()).unwrap();
    let bad = request(0, |d| d.document_categories.push("drawings".into()));
    assert!(cats::preview(&db, &bad).is_err());
    assert!(db.apply_admin_categories(bad.change).is_err());
    assert_eq!(cats::read(&db).unwrap().revision, 0);
}
