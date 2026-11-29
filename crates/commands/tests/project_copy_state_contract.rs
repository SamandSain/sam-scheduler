//! STRUCTURE-015 part 2: the project copy and delete Previews built from a stored state alone (what SAM's server
//! uses) are the same Previews the standalone workspace builds, and a store's own notes change a copy Preview's identity.
use sam_commands::{Session, new_document, project_copy as pc};
use sam_storage::Workspace;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn workspace_with_project(id: &str) -> Workspace {
    let mut w = Workspace::create(&std::env::temp_dir().join(format!("copystate-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))).unwrap();
    let mut s = Session::new(new_document(id, "Source project", "2170-02-05 08:00").unwrap()).unwrap();
    s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"First","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    s.save(&mut w).unwrap();
    w
}

fn request(options: pc::Options) -> pc::CopyRequest {
    pc::CopyRequest { source: "SRC".into(), new_id: "CPY".into(), new_name: "Copy of source".into(), options }
}

#[test]
fn a_copy_preview_from_the_state_matches_the_workspace_preview() {
    let w = workspace_with_project("SRC");
    let record = w.load("SRC").unwrap();
    let request = request(pc::Options::all());
    let from_workspace = pc::copy_preview(&w, &request).unwrap();
    let (from_state, copy) = pc::copy_preview_from_state(false, &record.state, record.revision, &request, &[]).unwrap();
    assert_eq!(from_state, from_workspace, "no notes: the same lines, parts and identity");
    assert_eq!(copy.document.input.project.id, "CPY");
}

#[test]
fn a_stores_notes_are_lines_of_the_preview_and_part_of_its_identity() {
    let w = workspace_with_project("SRC");
    let record = w.load("SRC").unwrap();
    let request = request(pc::Options::default());
    let note = vec!["The copy is placed in EPS node Plant (N1) of NS.".to_owned()];
    let plain = pc::copy_preview_from_state(false, &record.state, record.revision, &request, &[]).unwrap().0;
    let noted = pc::copy_preview_from_state(false, &record.state, record.revision, &request, &note).unwrap().0;
    assert!(noted.lines.contains(&note[0]));
    assert_ne!(plain.preview_sha256, noted.preview_sha256);
}

#[test]
fn a_taken_id_is_refused_from_the_state_too() {
    let w = workspace_with_project("SRC");
    let record = w.load("SRC").unwrap();
    let error = pc::copy_preview_from_state(true, &record.state, record.revision, &request(pc::Options::default()), &[]).unwrap_err();
    assert!(error.contains("already exists"), "{error}");
}

#[test]
fn a_delete_preview_from_facts_lists_resource_bindings_and_every_refusal() {
    let w = workspace_with_project("SRC");
    let record = w.load("SRC").unwrap();
    let delete = pc::DeleteRequest { project: "SRC".into() };
    let facts = pc::DeleteFacts {
        revision: record.revision, name: "Source project".into(), history: 1,
        refusals: vec!["The project is held exclusively by ann. Check it in or release it first.".into()],
        resource_bindings: vec!["RES-1".into()], ..pc::DeleteFacts::default()
    };
    let preview = pc::delete_preview_from_facts(&delete, facts.clone(), &record.state).unwrap();
    assert!(preview.lines.iter().any(|l| l == "Released from global resources: RES-1."));
    assert!(preview.lines.iter().any(|l| l.starts_with("Refused: The project is held exclusively")));
    let without = pc::delete_preview_from_facts(&delete, pc::DeleteFacts { resource_bindings: vec![], ..facts }, &record.state).unwrap();
    assert_ne!(preview.preview_sha256, without.preview_sha256, "the bindings are part of what was reviewed");
    assert_eq!(pc::delete_preview(&w, &delete).unwrap().removed, preview.removed, "the same inventory as the workspace Preview");
}
