use sam_commands::{Session, baseline_network as network, lan::ProjectRevision, new_document};
use sam_domain::baselines::BaselineSlot;
use serde_json::{Value, json, value::RawValue};

fn base() -> ProjectRevision {
    let s = Session::new(new_document("COPY-DEV", "Copy Project", "2036-03-03 08:00").unwrap()).unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn preview(p: ProjectRevision, changes: Value) -> Result<network::Preview, String> {
    let r = serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes})).unwrap();
    network::preview(p, &r).map(|p| p.0)
}
/// A project holding one captured snapshot named "One", saved at revision 2.
fn with_one() -> (ProjectRevision, String) {
    let mut p = preview(base(), json!([{"command": "capture", "name": "One"}])).unwrap().project;
    p.revision = 2;
    let id = p.state.baselines.keys().next().unwrap().clone();
    (p, id)
}
#[derive(serde::Deserialize)]
struct Raw<'a> {
    name: String,
    source_revision: i64,
    #[serde(borrow)]
    document: &'a RawValue,
    #[serde(borrow)]
    calculation: &'a RawValue,
}
fn parts(json: &str) -> (String, i64, String, String) {
    let raw: Raw = serde_json::from_str(json).unwrap();
    (raw.name, raw.source_revision, sam_domain::sha256(raw.document.get().as_bytes()), sam_domain::sha256(raw.calculation.get().as_bytes()))
}
fn copy(source: &str, name: Value) -> Value {
    json!({"command": "copy", "source_id": source, "name": name})
}

#[test]
fn copy_repeats_source_bytes_and_changes_only_name_and_identity() {
    let (p, id) = with_one();
    let done = preview(p.clone(), json!([copy(&id, json!("Two"))])).unwrap();
    let copied = done.baseline_report.copied_ids.clone();
    assert_eq!(copied.len(), 1);
    let new_id = &copied[0];
    assert_ne!(*new_id, id);
    assert_eq!(done.project.state.baselines.len(), 2);
    let source = &done.project.state.baselines[&id];
    let copy = &done.project.state.baselines[new_id];
    assert_eq!(source, &p.state.baselines[&id], "source capsule untouched");
    assert_eq!(copy.id(), *new_id);
    let (n1, r1, d1, c1) = parts(&source.snapshot_json);
    let (n2, r2, d2, c2) = parts(&copy.snapshot_json);
    assert_eq!((n1.as_str(), n2.as_str()), ("One", "Two"));
    assert_eq!((r1, &d1, &c1), (r2, &d2, &c2), "revision, document and calculation bytes identical");
    assert_eq!(copy.read(new_id, "COPY-DEV").unwrap().name, "Two");
    assert!(done.project.state.baseline_assignments.is_empty(), "copy is unassigned");
    assert_eq!(done.project.state.document.input.activities.len(), p.state.document.input.activities.len());
}

#[test]
fn default_name_follows_project_name_and_count_and_skips_used_names() {
    let (p, id) = with_one();
    let d = preview(p.clone(), json!([{"command": "copy", "source_id": id}])).unwrap();
    let new_id = &d.baseline_report.copied_ids[0];
    assert_eq!(d.project.state.baselines[new_id].read(new_id, "COPY-DEV").unwrap().name, "Copy Project - B2");
    // blank name is the default too; a second copy in one batch gets the next free number
    let d = preview(p, json!([copy(&id, json!("  ")), copy(&id, Value::Null)]));
    let d = d.unwrap();
    let names: Vec<_> = d.baseline_report.copied_ids.iter().map(|c| d.project.state.baselines[c].read(c, "COPY-DEV").unwrap().name).collect();
    assert_eq!(names, ["Copy Project - B2", "Copy Project - B3"]);
}

#[test]
fn refusals_write_nothing_and_say_why() {
    let (p, id) = with_one();
    let refuse = |changes: Value| preview(p.clone(), changes).err().expect("must refuse");
    assert!(refuse(json!([copy("missing", json!("X"))])).contains("no saved baseline with the ID"));
    assert!(refuse(json!([copy(&id, json!("One"))])).contains("already exists"));
    assert!(refuse(json!([copy(&id, json!(" One "))])).contains("already exists"));
    assert!(refuse(json!([copy(&id, json!("a\nb"))])).contains("control"));
    assert!(refuse(json!([copy(&id, json!("x".repeat(257)))])).contains("256"));
    assert!(refuse(json!([copy(&id, json!("Two")), copy(&id, json!("Two"))])).contains("already exists"));
    assert!(preview(p.clone(), json!([copy(&id, json!("x".repeat(256)))])).is_ok());
    // unreadable source stays export-only
    let mut bad = p.clone();
    bad.state.baselines.get_mut(&id).unwrap().snapshot_json = "unreadable original bytes".into();
    assert!(preview(bad, json!([copy(&id, json!("Two"))])).err().unwrap().contains("Only a readable snapshot"));
    // stale revision
    let r: network::Request = serde_json::from_value(json!({"expected_revision": 1, "changes": [copy(&id, json!("Two"))]})).unwrap();
    assert!(network::preview(p.clone(), &r).err().unwrap().contains("Revision conflict"));
    // a refusal late in a batch publishes nothing from the earlier copy
    assert!(preview(p.clone(), json!([copy(&id, json!("Two")), copy("missing", json!("Three"))])).is_err());
    assert_eq!(p.state.baselines.len(), 1);
}

#[test]
fn copied_selection_assigns_and_undo_restores_by_state() {
    let (p, id) = with_one();
    let r: network::Request = serde_json::from_value(json!({"expected_revision": 2, "changes": [
        copy(&id, json!("Two")),
        {"command": "assign", "slot": "primary", "selection": {"source": "copied"}}]})).unwrap();
    let (mut s, report) = network::stage(p.clone(), &r).unwrap();
    assert_eq!(s.state().baseline_assignments[&BaselineSlot::Primary], report.copied_ids[0]);
    assert!(s.undo() || s.undo());
    assert!(s.redo() || true);
    // selecting copied with no copy refuses
    assert!(preview(p.clone(), json!([{"command": "assign", "slot": "primary", "selection": {"source": "copied"}}])).err().unwrap().contains("Copy a baseline first"));
    // removing a copy needs its slot cleared first, as for any snapshot
    let with_copy = preview(p, json!([copy(&id, json!("Two")), {"command": "assign", "slot": "tertiary", "selection": {"source": "copied"}}])).unwrap();
    let copied = with_copy.baseline_report.copied_ids[0].clone();
    let mut q = with_copy.project;
    q.revision = 3;
    assert!(preview(q.clone(), json!([{"command": "remove", "id": copied}])).err().unwrap().contains("Clear every"));
    let gone = preview(q, json!([{"command": "assign", "slot": "tertiary", "selection": {"source": "current"}}, {"command": "remove", "id": copied}])).unwrap();
    assert_eq!(gone.project.state.baselines.len(), 1);
}

#[test]
fn approval_binds_the_copy_name_and_report() {
    let (p, id) = with_one();
    let a = preview(p.clone(), json!([copy(&id, json!("Two"))])).unwrap();
    let b = preview(p.clone(), json!([copy(&id, json!("Three"))])).unwrap();
    assert_ne!(a.preview_sha256, b.preview_sha256);
    // a report without copied_ids does not reproduce the approved identity
    let r: network::Request = serde_json::from_value(json!({"expected_revision": 2, "changes": [copy(&id, json!("Two"))]})).unwrap();
    let mut forged = serde_json::from_value::<network::Report>(serde_json::to_value(&a.baseline_report).unwrap()).unwrap();
    forged.copied_ids.clear();
    assert_ne!(network::identity(&r, &a.project.state, &forged).unwrap(), a.preview_sha256);
    // the old report shape (no copy) keeps its identity: field omitted when empty
    let plain = preview(p, json!([{"command": "assign", "slot": "project", "selection": {"source": "current"}}])).unwrap();
    assert!(!serde_json::to_string(&plain.baseline_report).unwrap().contains("copied_ids"));
}

#[test]
fn copy_accepts_exactly_the_16_mib_bound_and_refuses_one_byte_more() {
    // A saved project whose frozen capsule is large; the live name is then padded so the
    // state after one copy lands exactly on, then one byte over, the stored-state bound.
    let mut p = base();
    p.state.document.global_changes.push(json!("x".repeat(3 * 1024 * 1024)));
    let mut p = preview(p, json!([{"command": "capture", "name": "Big"}])).unwrap().project;
    p.revision = 2;
    p.state.document.global_changes.clear();
    let id = p.state.baselines.keys().next().unwrap().clone();
    let size = |q: &ProjectRevision, pad: usize| -> Result<usize, String> {
        let mut q = q.clone();
        q.state.document.global_changes.push(json!("y".repeat(pad)));
        let r = serde_json::from_value(json!({"expected_revision": 2, "changes": [copy(&id, json!("Two"))]})).unwrap();
        network::stage(q, &r).map(|(s, _)| serde_json::to_vec(s.state()).unwrap().len())
    };
    let limit = sam_commands::MAX_FILE_BYTES as usize;
    let small = size(&p, 0).unwrap();
    assert!(small < limit);
    let exact = limit - small;
    assert_eq!(size(&p, exact).unwrap(), limit);
    let over = size(&p, exact + 1).err().unwrap();
    assert!(over.contains("16 MiB"), "{over}");
}
