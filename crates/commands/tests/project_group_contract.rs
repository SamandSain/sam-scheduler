use sam_commands::{Session, lan::ProjectRevision, new_document, project_group, wbs::{self, Change, Request}};
use sam_storage::Workspace;

const DATA_DATE: &str = "2025-01-01 08:00";

/// Renames the project through the reviewed WBS route (the root WBS carries the project name);
/// the staged Session replaces the working one and stays unsaved until the test saves it.
fn rename(session: &mut Session, name: &str) {
    let revision = session.revision();
    let current = ProjectRevision { revision, state: session.state().clone() };
    let request = Request {
        expected_revision: revision,
        changes: vec![Change::EditWbs { id: "ROOT".into(), name: name.into(), parent: None }],
        schedule: false,
    };
    *session = wbs::stage(current, &request).unwrap();
}

#[test]
fn stale_clean_member_blocks_group_commit_and_retry_preserves_peer() {
    let path = std::env::temp_dir().join(format!("sam-project-group-{}.db", std::process::id()));
    let mut store = Workspace::create(&path).unwrap();
    for id in ["A", "B"] {
        let document = new_document(id, id, DATA_DATE).unwrap();
        assert_eq!(Session::new(document).unwrap().save(&mut store).unwrap(), 1);
    }
    let mut a = Session::open(&store, "A").unwrap();
    let mut b = Session::open(&store, "B").unwrap();
    let original_a = store.revision_payload("A", 1).unwrap();
    rename(&mut a, "A's working draft");

    let mut second_workspace = Workspace::open(&path).unwrap();
    let mut peer = Session::open(&second_workspace, "B").unwrap();
    rename(&mut peer, "Peer's saved B");
    assert_eq!(peer.save(&mut second_workspace).unwrap(), 2);

    let error = match project_group::commit(&mut store, &mut [&mut a, &mut b]) {
        Ok(_) => panic!("group committed with a stale clean member"),
        Err(error) => error,
    };
    assert!(error.contains("Project B: Save conflict"), "{error}");
    assert_eq!(store.history("A").unwrap(), [1]);
    assert_eq!(store.revision_payload("A", 1).unwrap(), original_a);
    assert_eq!(store.load("A").unwrap().state.document.name, "A");
    assert_eq!(a.document().name, "A's working draft");
    assert!(a.dirty());
    assert_eq!(a.revision(), 1);
    assert_eq!(b.revision(), 1);
    assert!(!b.dirty());

    b = Session::open(&store, "B").unwrap();
    let saved = project_group::commit(&mut store, &mut [&mut a, &mut b]).unwrap();
    assert_eq!(saved.iter().map(|member| (member.id.as_str(), member.revision)).collect::<Vec<_>>(), [("A", 2), ("B", 2)]);
    assert_eq!(store.history("A").unwrap(), [2, 1]);
    assert_eq!(store.history("B").unwrap(), [2, 1]);
    assert_eq!(store.load("A").unwrap().state.document.name, "A's working draft");
    assert_eq!(store.load("B").unwrap().state.document.name, "Peer's saved B");
    assert!(!a.dirty() && !b.dirty());
    drop(second_workspace);
    drop(store);
    std::fs::remove_file(path).unwrap();
}
