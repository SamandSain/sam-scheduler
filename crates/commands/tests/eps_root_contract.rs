//! Responsible Manager editable in Projects > Details > General). A workspace that never renamed it reads the standard names
//! and stores exactly what it stored before; a rename goes through its one confirmed transaction and survives a
use sam_domain::eps::{self, ROOT_ID, ROOT_KEY, ROOT_NAME};
use sam_storage::Workspace;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn workspace(label: &str) -> (std::path::PathBuf, Workspace) {
    let path = std::env::temp_dir().join(format!("eps-root-{label}-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&path);
    let w = Workspace::create(&path).unwrap();
    (path, w)
}

#[test]
fn the_root_is_renamed_durably_and_alone() {
    let (path, mut w) = workspace("rename");
    let before = w.eps_directory().unwrap();
    assert_eq!((before.root_id(), before.root_name()), (ROOT_ID, ROOT_NAME), "The standard names until renamed");
    // A node under the root, so the rename is seen to leave the tree alone.
    let with_node = w.apply_eps(eps::Change {
        expected_revision: before.revision,
        nodes: BTreeMap::from([("PLANTS".to_owned(), eps::Node { name: "Plants".into(), parent_source_id: None })]),
        placements: BTreeMap::new(), remove_nodes: vec![], remove_placements: vec![], order: None,
    }).unwrap();
    let renamed = w.rename_eps_root(with_node.revision, "ACME", "All ACME Projects").unwrap();
    assert_eq!((renamed.root_id(), renamed.root_name()), ("ACME", "All ACME Projects"));
    assert_eq!(renamed.revision, with_node.revision + 1);
    assert_eq!(renamed.nodes, with_node.nodes);
    // Refusals change nothing: a stale revision, an ID an EPS node has.
    assert!(w.rename_eps_root(with_node.revision, "OTHER", "x").is_err());
    assert!(w.rename_eps_root(renamed.revision, "plants", "x").is_err());
    assert_eq!(w.eps_directory().unwrap(), renamed);
    drop(w);
    let reopened = Workspace::open(&path).unwrap();
    assert_eq!(reopened.eps_directory().unwrap(), renamed, "the rename survives a reopen");
    drop(reopened);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_roots_manager_stays_when_its_id_changes() {
    let (path, mut w) = workspace("manager");
    let obs = w.obs().unwrap();
    let mut upsert = BTreeMap::new();
    upsert.insert("PM".to_owned(), sam_domain::obs::Node { name: "Programme manager".into(), ..Default::default() });
    let obs = w.apply_obs(&sam_domain::obs::Change { expected_revision: obs.revision, upsert, remove: vec![], eps_managers: BTreeMap::new() }).unwrap();
    let mut eps_managers = BTreeMap::new();
    eps_managers.insert(ROOT_KEY.to_owned(), Some("PM".to_owned()));
    w.apply_obs(&sam_domain::obs::Change { expected_revision: obs.revision, upsert: BTreeMap::new(), remove: vec![], eps_managers }).unwrap();
    let directory = w.eps_directory().unwrap();
    w.rename_eps_root(directory.revision, "ACME", ROOT_NAME).unwrap();
    assert_eq!(w.obs().unwrap().eps_managers.get(ROOT_KEY).map(String::as_str), Some("PM"));
    // The manager is an EPS responsible manager, so the OBS element cannot be removed under it.
    let obs = w.obs().unwrap();
    assert!(w.apply_obs(&sam_domain::obs::Change { expected_revision: obs.revision, upsert: BTreeMap::new(), remove: vec!["PM".into()], eps_managers: BTreeMap::new() }).is_err());
    drop(w);
    let _ = std::fs::remove_file(&path);
}
