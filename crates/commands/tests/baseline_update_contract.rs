//! CONTROLS-003 Update Baseline and the CONTROLS-001 rename: SAM's own specification.
//! Written to be run in the end-of-build testing; not run while building.
use sam_commands::{Session, baseline_network as network, lan::ProjectRevision, new_document};
use sam_domain::baselines::BaselineSlot;
use serde_json::{Value, json};

fn base() -> ProjectRevision {
    let s = Session::new(new_document("UPD-DEV", "Update Project", "2036-03-03 08:00").unwrap()).unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn preview(p: ProjectRevision, changes: Value) -> Result<network::Preview, String> {
    let r = serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes})).unwrap();
    network::preview(p, &r).map(|p| p.0)
}
/// One snapshot "One" assigned to Primary and Secondary, saved at revision 2.
fn with_one() -> (ProjectRevision, String) {
    let mut p = preview(base(), json!([
        {"command": "capture", "name": "One"},
        {"command": "assign", "slot": "primary", "selection": {"source": "captured"}},
        {"command": "assign", "slot": "secondary", "selection": {"source": "captured"}}])).unwrap().project;
    p.revision = 2;
    let id = p.state.baselines.keys().next().unwrap().clone();
    (p, id)
}

#[test]
fn update_recaptures_under_the_same_name_and_slots_follow() {
    let (p, id) = with_one();
    let done = preview(p.clone(), json!([{"command": "update", "id": id}])).unwrap();
    let new_id = done.baseline_report.replaced[0].to.clone();
    assert_eq!(done.baseline_report.replaced[0].from, id);
    assert_eq!(done.baseline_report.baselines[0]["display_id"], format!("SAM-{id}"));
    assert_ne!(new_id, id);
    let state = &done.project.state;
    assert_eq!(state.baselines.len(), 1);
    assert!(!state.baselines.contains_key(&id), "old capsule leaves the active list");
    let content = state.baselines[&new_id].read(&new_id, "UPD-DEV").unwrap();
    assert_eq!(content.name, "One");
    assert_eq!(content.source_revision, 2, "re-captured at the saved revision");
    assert_eq!(state.baseline_assignments[&BaselineSlot::Primary], new_id);
    assert_eq!(state.baseline_assignments[&BaselineSlot::Secondary], new_id);
    // the original input is untouched
    assert_eq!(p.state.baselines.len(), 1);
    assert!(p.state.baselines.contains_key(&id));
}

#[test]
fn update_refuses_unknown_inherited_unsaved_and_not_first() {
    let (p, id) = with_one();
    assert!(preview(p.clone(), json!([{"command": "update", "id": "0".repeat(64)}])).err().unwrap().contains("no saved baseline with the ID"));
    let e = preview(p.clone(), json!([
        {"command": "copy", "source_id": id, "name": "Two"},
        {"command": "update", "id": id}])).err().unwrap();
    assert!(e.contains("first change"), "{e}");
    let mut inherited = p.clone();
    inherited.state.baselines.get_mut(&id).unwrap().inherited_from = Some("OTHER".into());
    let e = preview(inherited, json!([{"command": "update", "id": id}])).err().unwrap();
    assert!(e.contains("owning project") || e.contains("inherit") || e.contains("readable"), "{e}");
    // a session with uncommitted changes cannot update
    let mut s = Session::from_persisted_state(p.state.clone(), 2).unwrap();
    s.capture_baseline("Staged").unwrap();
    assert!(s.update_baseline(&id).err().unwrap().contains("Commit current changes"));
}

#[test]
fn rename_keeps_bytes_except_the_name_and_slots_follow() {
    let (p, id) = with_one();
    let done = preview(p.clone(), json!([{"command": "rename", "id": id, "name": "  Approved  "}])).unwrap();
    let new_id = done.baseline_report.replaced[0].to.clone();
    let state = &done.project.state;
    let old = p.state.baselines[&id].read(&id, "UPD-DEV").unwrap();
    let renamed = state.baselines[&new_id].read(&new_id, "UPD-DEV").unwrap();
    assert_eq!(renamed.name, "Approved", "trimmed");
    assert_eq!(done.baseline_report.baselines[0]["display_id"], format!("SAM-{id}"));
    assert_eq!(renamed.source_revision, old.source_revision);
    assert_eq!(serde_json::to_string(&renamed.document).unwrap(), serde_json::to_string(&old.document).unwrap());
    assert_eq!(state.baseline_assignments[&BaselineSlot::Primary], new_id);
    assert_eq!(state.baselines.len(), 1);
}

#[test]
fn rename_refuses_duplicates_blank_and_same_name() {
    let (p, id) = with_one();
    let two = preview(p.clone(), json!([{"command": "copy", "source_id": id, "name": "Two"}])).unwrap();
    let mut q = two.project;
    q.revision = 3;
    let e = preview(q, json!([{"command": "rename", "id": id, "name": "Two"}])).err().unwrap();
    assert!(e.contains("already exists"), "{e}");
    assert!(preview(p.clone(), json!([{"command": "rename", "id": id, "name": "   "}])).is_err());
    assert!(preview(p, json!([{"command": "rename", "id": id, "name": "One"}])).err().unwrap().contains("already has this name"));
}

#[test]
fn replaced_selection_assigns_the_new_snapshot_and_identity_binds_the_report() {
    let (p, id) = with_one();
    let a = preview(p.clone(), json!([
        {"command": "rename", "id": id, "name": "Two"},
        {"command": "assign", "slot": "tertiary", "selection": {"source": "replaced"}}])).unwrap();
    let new_id = a.baseline_report.replaced[0].to.clone();
    assert_eq!(a.project.state.baseline_assignments[&BaselineSlot::Tertiary], new_id);
    assert!(preview(p.clone(), json!([{"command": "assign", "slot": "tertiary", "selection": {"source": "replaced"}}])).err().unwrap().contains("first before selecting replaced"));
    let b = preview(p.clone(), json!([{"command": "rename", "id": id, "name": "Three"}])).unwrap();
    assert_ne!(a.preview_sha256, b.preview_sha256);
    // reports without replacements keep their earlier shape
    let plain = preview(p, json!([{"command": "assign", "slot": "project", "selection": {"source": "current"}}])).unwrap();
    assert!(!serde_json::to_string(&plain.baseline_report).unwrap().contains("replaced"));
}
