//! STRUCTURE-015 part 1: reviewed project copy and delete in a standalone workspace.
use sam_commands::{Session, lan::PreviewCommit, new_document, project_copy as pc};
use sam_domain::eps::{Change, Node};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn store() -> Workspace {
    Workspace::create(&std::env::temp_dir().join(format!("copydel-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))).unwrap()
}
fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
/// A scheduled two-activity project saved in the workspace, with one baseline.
fn project(w: &mut Workspace, id: &str) -> Session {
    let mut s = Session::new(new_document(id, "Source project", "2170-02-05 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"First","wbs":"ROOT","duration_hours":8}));
    apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"Second","wbs":"ROOT","duration_hours":16}));
    apply(&mut s, json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0}));
    s.schedule().unwrap();
    s.save(w).unwrap();
    s.capture_baseline("Frozen").unwrap();
    s.save(w).unwrap();
    s
}
fn copy_request(source: &str, new_id: &str, options: pc::Options) -> pc::CopyRequest {
    pc::CopyRequest { source: source.into(), new_id: new_id.into(), new_name: "Copy of source".into(), options }
}
fn commit_copy(w: &mut Workspace, request: pc::CopyRequest) -> Result<pc::CopyReceipt, String> {
    let preview = pc::copy_preview(w, &request)?;
    pc::copy_commit(w, PreviewCommit { request, preview_sha256: preview.preview_sha256 })
}

#[test]
fn a_copy_carries_the_schedule_and_the_chosen_parts_and_leaves_the_source_alone() {
    let mut w = store();
    project(&mut w, "SRC");
    let before = w.load("SRC").unwrap();
    let receipt = commit_copy(&mut w, copy_request("SRC", "CPY", pc::Options::all())).unwrap();
    assert_eq!((receipt.project.as_str(), receipt.revision), ("CPY", 1));
    let copy = w.load("CPY").unwrap().state;
    assert_eq!(copy.document.input.project.id, "CPY");
    assert_eq!(copy.document.name, "Copy of source");
    assert_eq!(copy.document.input.activities.len(), 2);
    assert_eq!(copy.document.input.relationships.len(), 1);
    assert_eq!(copy.baselines.len(), 1, "baselines were chosen");
    assert!(copy.baselines.values().all(|b| b.inherited_from.as_deref() == Some("SRC")));
    let calculation = copy.calculation.expect("a verified schedule carries over");
    assert!(calculation.activities.iter().all(|a| a.key.project == "CPY"));
    let after = w.load("SRC").unwrap();
    assert_eq!(after.revision, before.revision);
    assert_eq!(json!(after.state), json!(before.state));
}

#[test]
fn leaving_baselines_out_copies_none_and_the_preview_says_so() {
    let mut w = store();
    project(&mut w, "SRC");
    let request = copy_request("SRC", "CPY", pc::Options::default());
    let preview = pc::copy_preview(&w, &request).unwrap();
    assert!(preview.lines.iter().any(|l| l.starts_with("Not copied: Baseline snapshots (1)")));
    pc::copy_commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap();
    let copy = w.load("CPY").unwrap().state;
    assert!(copy.baselines.is_empty() && copy.baseline_assignments.is_empty());
}

#[test]
fn a_copy_is_refused_for_a_taken_id_and_a_stale_preview_stores_nothing() {
    let mut w = store();
    let mut s = project(&mut w, "SRC");
    assert!(pc::copy_preview(&w, &copy_request("SRC", "SRC", pc::Options::all())).is_err());
    project(&mut w, "OTHER");
    assert!(pc::copy_preview(&w, &copy_request("SRC", "OTHER", pc::Options::all())).unwrap_err().contains("already exists"));
    let request = copy_request("SRC", "CPY", pc::Options::all());
    let preview = pc::copy_preview(&w, &request).unwrap();
    apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"C","name":"Late","wbs":"ROOT","duration_hours":8}));
    s.save(&mut w).unwrap();
    let error = pc::copy_commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap_err();
    assert!(error.contains("Nothing was copied"));
    assert!(w.load("CPY").is_err());
}

#[test]
fn a_copy_lands_in_the_sources_eps_node_and_a_delete_removes_the_placement() {
    let mut w = store();
    project(&mut w, "SRC");
    w.apply_eps(Change {
        expected_revision: 0,
        nodes: [("NODE".to_string(), Node { name: "Programme".into(), parent_source_id: None })].into(),
        placements: [("SRC".to_string(), "NODE".to_string())].into(),
        remove_nodes: vec![],
        remove_placements: vec![],
        order: None,
    }).unwrap();
    commit_copy(&mut w, copy_request("SRC", "CPY", pc::Options::default())).unwrap();
    assert_eq!(w.eps_directory().unwrap().placements.get("CPY").map(String::as_str), Some("NODE"));
    let request = pc::DeleteRequest { project: "CPY".into() };
    let preview = pc::delete_preview(&w, &request).unwrap();
    assert!(preview.refusals.is_empty());
    assert!(preview.lines.iter().any(|l| l.contains("Removed from EPS node NODE")));
    let receipt = pc::delete_commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap();
    assert!(receipt.placement_removed && receipt.revisions_removed >= 1);
    assert!(w.load("CPY").is_err());
    assert!(w.history("CPY").unwrap().is_empty());
    assert!(w.eps_directory().unwrap().placements.get("CPY").is_none());
    assert!(w.load("SRC").is_ok(), "deleting the copy leaves the source");
}

#[test]
fn a_locked_project_cannot_be_deleted_and_nothing_changes() {
    let mut w = store();
    project(&mut w, "SRC");
    w.take_project_lock("SRC", sam_commands::project_locks::LockKind::Exclusive, "pat").unwrap();
    let request = pc::DeleteRequest { project: "SRC".into() };
    let preview = pc::delete_preview(&w, &request).unwrap();
    assert_eq!(preview.refusals.len(), 1);
    let error = pc::delete_commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap_err();
    assert!(error.contains("was not deleted"));
    assert!(w.load("SRC").is_ok());
}

#[test]
fn a_stale_delete_preview_deletes_nothing() {
    let mut w = store();
    let mut s = project(&mut w, "SRC");
    let request = pc::DeleteRequest { project: "SRC".into() };
    let preview = pc::delete_preview(&w, &request).unwrap();
    apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"C","name":"Late","wbs":"ROOT","duration_hours":8}));
    s.save(&mut w).unwrap();
    let error = pc::delete_commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap_err();
    assert!(error.contains("Nothing was deleted"));
    assert!(w.load("SRC").is_ok());
}

#[test]
fn deleting_the_source_leaves_a_copys_inherited_baselines_readable() {
    let mut w = store();
    project(&mut w, "SRC");
    commit_copy(&mut w, copy_request("SRC", "CPY", pc::Options::all())).unwrap();
    let request = pc::DeleteRequest { project: "SRC".into() };
    let preview = pc::delete_preview(&w, &request).unwrap();
    assert_eq!(preview.stays_elsewhere.len(), 1);
    pc::delete_commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap();
    let copy = w.load("CPY").unwrap().state;
    for (id, capsule) in &copy.baselines {
        capsule.read(id, "CPY").unwrap();
    }
}
