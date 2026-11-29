use sam_commands::{Command, Session, lan::ProjectRevision, new_document, wbs::{self, Change, Request}};
use sam_storage::Workspace;

fn request(revision: i64, changes: Vec<Change>) -> Request {
    Request { expected_revision: revision, changes, schedule: false }
}

fn add(id: &str, parent: &str) -> Change {
    Change::AddWbs { id: id.into(), name: id.into(), parent: parent.into() }
}

#[test]
fn hierarchy_batch_reuses_session_guards_and_keeps_late_failure_atomic() {
    let session = Session::new(new_document("W", "Works", "2025-01-01 08:00").unwrap()).unwrap();
    let current = ProjectRevision { revision: 1, state: session.state().clone() };
    let staged = wbs::stage(current.clone(), &request(1, vec![add("A", "ROOT"), add("B", "ROOT"),
        add("C", "A"), Change::EditWbs { id: "C".into(), name: "Moved".into(), parent: Some("B".into()) },
        Change::DeleteWbs { id: "A".into() }])).unwrap();
    assert_eq!(staged.document().wbs_names["C"], "Moved");
    assert_eq!(staged.document().input.wbs.iter().find(|w| w.id == "C").unwrap().parent.as_deref(), Some("B"));
    assert!(!staged.document().wbs_names.contains_key("A"));
    assert_eq!(current.state.document.input.wbs.len(), 1);
    for changes in [vec![add("A", "ROOT"), Change::DeleteWbs { id: "ROOT".into() }],
        vec![add("A", "ROOT"), add("B", "A"), Change::EditWbs { id: "A".into(), name: "A".into(), parent: Some("B".into()) }],
        vec![add("A", "ROOT"), add("B", "A"), Change::DeleteWbs { id: "A".into() }]] {
        assert!(wbs::stage(current.clone(), &request(1, changes)).is_err());
    }
    assert!(wbs::stage(current.clone(), &request(2, vec![add("A", "ROOT")])).is_err());
    assert!(wbs::stage(current, &request(1, vec![])).is_err());
}

#[test]
fn stale_sqlite_save_cannot_publish_staged_hierarchy() {
    let path = std::env::temp_dir().join(format!("sam-wbs-management-{}.db", std::process::id()));
    let mut store = Workspace::create(&path).unwrap();
    Session::new(new_document("W", "Works", "2025-01-01 08:00").unwrap()).unwrap().save(&mut store).unwrap();
    let current = Session::open(&store, "W").unwrap();
    let mut staged = wbs::stage(ProjectRevision { revision: 1, state: current.state().clone() }, &request(1, vec![add("A", "ROOT")])).unwrap();
    let mut rival = Session::open(&store, "W").unwrap();
    rival.allow_direct_family_editing();
    rival.execute(Command::EditWbs { id: "ROOT".into(), name: "Rival".into(), parent: None }).unwrap();
    rival.save(&mut store).unwrap();
    let ledger = store.revision_payload("W", 2).unwrap();
    assert!(staged.save(&mut store).is_err());
    assert_eq!(store.history("W").unwrap(), [2, 1]);
    assert_eq!(store.revision_payload("W", 2).unwrap(), ledger);
    assert!(!Session::open(&store, "W").unwrap().document().wbs_names.contains_key("A"));
    drop(store);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn request_accepts_only_exact_wbs_changes() {
    for json in [r#"{"expected_revision":1,"changes":[{"command":"delete_activity","id":"A"}]}"#,
        r#"{"expected_revision":1,"changes":[{"command":"delete_wbs","id":"A","unexpected":true}]}"#,
        r#"{"expected_revision":1,"changes":[],"unexpected":true}"#] {
        assert!(serde_json::from_str::<Request>(json).is_err());
    }
}
