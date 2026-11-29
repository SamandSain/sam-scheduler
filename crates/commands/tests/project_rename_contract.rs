//! type a new unique ID in this field or directly in the ID cell"; "Change a project ID"; the standard ID rule of 40
//! characters). Each test runs on a stored standalone workspace, as the desktop opens it: Review Changes stages the new
//! ID, Confirm saves it at once in one transaction, every record naming the project follows (its history, baselines,
//! saved results, EPS placement, portfolio and the projects restored from its baselines), Undo and Commit restore
//! the old ID everywhere, and a refused rename changes nothing.
use sam_commands::{Command, ReviewRoute, Session, new_document, project_rename};
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_domain::baselines::BaselineSlot;
use sam_storage::Workspace;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn workspace(label: &str) -> (std::path::PathBuf, Workspace) {
    let path = std::env::temp_dir().join(format!("projid-{label}-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&path);
    let w = Workspace::create(&path).unwrap();
    (path, w)
}

/// A stored, scheduled native project: WBS ZONE under the root, A100 -> B200.
fn scheduled(w: &mut Workspace, id: &str) -> Session {
    let mut s = Session::new(new_document(id, "Plant", "2170-02-05 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"add_wbs","id":"ZONE","name":"Zone one","parent":"ROOT"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"A100","name":"Pour footings","wbs":"ZONE","duration_hours":8}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B200","name":"Frame walls","wbs":"ZONE","duration_hours":16}),
        json!({"command":"link","predecessor":"A100","successor":"B200"}),
    ] {
        reviewed_seed::run(&mut s, v);
    }
    s.save(w).unwrap();
    let mut s = Session::open(w, id).unwrap();
    s.schedule().unwrap();
    s.save(w).unwrap();
    Session::open(w, id).unwrap()
}

/// Review Changes, then Confirm: the desktop's route for a new Project ID of a saved project.
fn rename(w: &mut Workspace, s: &mut Session, new_id: &str) -> Result<i64, String> {
    let ReviewRoute::Review(preview) = s.route_for_review(Command::RenameProject { new_id: new_id.into() })? else {
        return Err("a new Project ID is always reviewed".into());
    };
    assert!(preview.is_project_rename());
    assert!(preview.lines().iter().any(|l| l.subject == "Project" && l.field == "Project ID" && l.after == new_id), "{:?}", preview.lines());
    s.commit_project_rename_preview(w, preview)
}

fn ids(w: &Workspace) -> Vec<String> {
    w.list().unwrap().into_iter().map(|p| p.id).collect()
}

#[test]
fn a_new_project_id_follows_everywhere_and_one_undo_with_commit_restores_the_old_one() {
    let (_path, mut w) = workspace("everywhere");
    let mut a = scheduled(&mut w, "PRJ-A");
    // BL0 assigned as the Project baseline, then BL1 captured over it and restored as project PRJ-B, which inherits
    // BL0 from PRJ-A.
    let bl0 = a.capture_baseline("BL0").unwrap();
    a.save(&mut w).unwrap();
    a.assign_baseline(BaselineSlot::Project, Some(&bl0)).unwrap();
    a.save(&mut w).unwrap();
    let bl1 = a.capture_baseline("BL1").unwrap();
    a.save(&mut w).unwrap();
    Session::restore_baseline_project(&mut w, "PRJ-A", a.revision(), &bl1, "PRJ-B").unwrap();
    let b = Session::open(&w, "PRJ-B").unwrap();
    assert_eq!(b.state().baselines[&bl0].inherited_from.as_deref(), Some("PRJ-A"));
    w.apply_eps(sam_domain::eps::Change {
        expected_revision: 0,
        nodes: [("N1".to_owned(), sam_domain::eps::Node { name: "North".into(), parent_source_id: None })].into(),
        placements: [("PRJ-A".to_owned(), "N1".to_owned())].into(),
        remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None,
    }).unwrap();
    let mut a = Session::open(&w, "PRJ-A").unwrap();
    let before = a.revision();
    let first = w.revision_payload("PRJ-A", 1).unwrap();
    // The Review lists what follows outside the project too.
    let lines = project_rename::workspace_lines(&w, "PRJ-A", "PRJ A/2").unwrap();
    assert!(lines.iter().any(|l| l.subject == "Project PRJ-B"), "{lines:?}");
    assert!(lines.iter().any(|l| l.subject.starts_with("EPS North")), "{lines:?}");

    let saved = rename(&mut w, &mut a, "PRJ A/2").unwrap();
    assert_eq!(saved, before + 1, "the new ID is saved at once as the next revision");
    assert!(!a.dirty());
    assert_eq!(ids(&w), vec!["PRJ A/2".to_owned(), "PRJ-B".to_owned()]);
    // History moved byte for byte; each revision reads under the ID it was saved with.
    assert_eq!(w.history("PRJ A/2").unwrap(), (1..=saved).rev().collect::<Vec<_>>());
    assert!(w.history("PRJ-A").unwrap().is_empty());
    assert_eq!(w.revision_payload("PRJ A/2", 1).unwrap(), first);
    assert_eq!(w.load_revision("PRJ A/2", 1).unwrap().document.input.project.id, "PRJ-A");
    // The project opens with its saved results and readable baselines; the Schedule Options name it.
    let reopened = Session::open(&w, "PRJ A/2").unwrap();
    assert!(reopened.state().calculation.is_some(), "the saved Schedule results follow the new ID");
    assert_eq!(reopened.document().settings.default_project, "PRJ A/2");
    assert!(reopened.list_baselines().iter().all(|b| b.read_error.is_none()), "{:?}", reopened.list_baselines());
    assert_eq!(reopened.state().baselines[&bl0].captured_as.as_deref(), Some("PRJ-A"));
    assert!(reopened.compare_baseline(BaselineSlot::Project).is_ok());
    // The project restored from its baseline names the new ID and still reads the snapshot.
    let b = Session::open(&w, "PRJ-B").unwrap();
    assert_eq!(b.state().baselines[&bl0].inherited_from.as_deref(), Some("PRJ A/2"));
    assert!(b.list_baselines().iter().all(|b| b.read_error.is_none()));
    assert_eq!(w.eps_directory().unwrap().placements.get("PRJ A/2").map(String::as_str), Some("N1"));
    // Restoring a revision saved before the change keeps the new ID (it does not change the ID back).
    let mut restoring = Session::open(&w, "PRJ A/2").unwrap();
    restoring.restore(&w, 1).unwrap();
    assert_eq!(restoring.document().input.project.id, "PRJ A/2");

    // One Undo stages the old ID; Commit writes it back everywhere.
    assert!(a.undo());
    assert_eq!(a.document().input.project.id, "PRJ-A");
    assert!(a.dirty());
    let back = a.save(&mut w).unwrap();
    assert_eq!(back, saved + 1);
    assert_eq!(ids(&w), vec!["PRJ-A".to_owned(), "PRJ-B".to_owned()]);
    let a = Session::open(&w, "PRJ-A").unwrap();
    assert!(a.state().baselines[&bl0].captured_as.is_none(), "renamed back, the capsule is exactly as captured");
    let b = Session::open(&w, "PRJ-B").unwrap();
    assert_eq!(b.state().baselines[&bl0].inherited_from.as_deref(), Some("PRJ-A"));
    assert!(b.state().baselines[&bl0].captured_as.is_none());
    assert_eq!(w.eps_directory().unwrap().placements.get("PRJ-A").map(String::as_str), Some("N1"));
    assert_eq!(w.history("PRJ-A").unwrap().len() as i64, back);
}

#[test]
fn refused_new_ids_change_nothing_in_the_project_or_the_workspace() {
    let (_path, mut w) = workspace("refusals");
    let mut a = scheduled(&mut w, "PRJ-A");
    scheduled(&mut w, "PRJ-B");
    let stored = |w: &Workspace| (ids(w), w.load("PRJ-A").unwrap().revision);
    let before = stored(&w);
    let state = serde_json::to_value(a.state()).unwrap();
    // The standard ID rule: 1-40 characters, no outer spaces.
    for (id, why) in [("x".repeat(41), "1–40 characters"), (" PRJ-A2".into(), "outer spaces"), (String::new(), "1–40 characters")] {
        let refused = a.route_for_review(Command::RenameProject { new_id: id.clone() }).unwrap_err();
        assert!(refused.contains(why), "{id:?}: {refused}");
    }
    // A Project ID names one project, ignoring letter case.
    let refused = rename(&mut w, &mut a, "prj-b").unwrap_err();
    assert!(refused.contains("already used by project PRJ-B"), "{refused}");
    assert_eq!(serde_json::to_value(a.state()).unwrap(), state, "the working copy is untouched");
    // Another user's exclusive access blocks it, as the standard Exclusive mode lets others only read.
    let holder = format!("{}-other-holder", sam_storage::locks::local_actor());
    w.take_project_lock("PRJ-A", sam_storage::locks::LockKind::Exclusive, &holder).unwrap();
    let refused = rename(&mut w, &mut a, "PRJ-C").unwrap_err();
    assert!(refused.contains("open exclusively"), "{refused}");
    w.release_project_lock("PRJ-A", &holder, false).unwrap();
    // Other unsaved changes must be committed or undone first: the new ID is written on its own.
    a.execute(Command::SetProjectMustFinishBy { date: Some("2171-01-05 17:00".into()) }).unwrap();
    assert!(a.dirty());
    assert!(rename(&mut w, &mut a, "PRJ-C").unwrap_err().contains("Commit or undo the other changes first"));
    assert!(a.undo());
    assert_eq!(stored(&w), before, "nothing was stored by any refused rename");
    // A project that keeps an original file is carried (tests/project_rename_retained_contract.rs); only a file SAM cannot
    // rewrite (here a file with no PROJECT table) is refused whole.
    let mut retained = a.state().clone();
    let bytes = b"ERMHDR\t25.12\n%E\n".to_vec();
    retained.document.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(&bytes), bytes });
    let refused = project_rename::rename_state(&retained, "PRJ-C").unwrap_err();
    assert!(refused.contains("Project PRJ-A:") && refused.contains("Nothing was changed"));
}

#[test]
fn exports_after_the_change_write_the_new_project_id() {
    let (_path, mut w) = workspace("exports");
    let mut s = scheduled(&mut w, "EXP-1");
    rename(&mut w, &mut s, "EXP NEW").unwrap();
    let s = Session::open(&w, "EXP NEW").unwrap();
    let dir = std::env::temp_dir().join(format!("projid-export-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let xer = dir.join("renamed.xer");
    s.export_xer(&xer, "2170-02-05", "USD").unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&xer).unwrap()).into_owned();
    let mut lines = text.lines().skip_while(|l| *l != "%T\tPROJECT");
    let fields: Vec<&str> = lines.nth(1).unwrap().split('\t').collect();
    let row: Vec<&str> = lines.next().unwrap().split('\t').collect();
    let at = fields.iter().position(|f| *f == "proj_short_name").unwrap();
    assert_eq!(row[at], "EXP NEW", "the XER's PROJECT row names the new ID");
    assert!(!text.contains("\tEXP-1\t"), "no record names the old ID");
    let xml = dir.join("renamed.xml");
    s.export_xml(&xml).unwrap();
    let text = std::fs::read_to_string(&xml).unwrap();
    assert!(text.contains("EXP NEW"), "the XML names the new ID");
    assert!(!text.contains(">EXP-1<") && !text.contains("[EXP-1]"), "the XML does not name the old ID");
}

/// The migration check on a copy of an existing workspace file (set SAM_PROJID_WORKSPACE to the file; without it this
/// passes without running). The copy is taken with SQLite's backup, so the original is only read. The re-key is
/// forward-only and adds one table on first use: the copy opens under this build, a project of it takes a new ID,
/// every revision of it moves byte for byte, every project that does not name it keeps its rows exactly, and the
/// file passes SQLite's integrity and foreign-key checks.
#[test]
fn a_copy_of_an_existing_workspace_takes_a_new_project_id_and_keeps_everything_else() {
    let Ok(source) = std::env::var("SAM_PROJID_WORKSPACE") else { return };
    let source = std::path::PathBuf::from(source);
    let original = std::fs::read(&source).unwrap();
    let copy = std::env::temp_dir().join(format!("projid-migration-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&copy);
    Workspace::open_read_only(&source).unwrap().backup(&copy).unwrap();
    let mut w = Workspace::open(&copy).unwrap();
    let version = |path: &std::path::Path| rusqlite::Connection::open(path).unwrap().query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap();
    let schema = version(&copy);
    type Rows = Vec<(i64, String)>;
    let rows = |w: &Workspace, id: &str| -> Rows {
        let mut history = w.history(id).unwrap();
        history.sort_unstable();
        history.into_iter().map(|r| (r, w.revision_payload(id, r).unwrap())).collect()
    };
    let projects: Vec<String> = ids(&w);
    let before: Vec<(String, Rows)> = projects.iter().map(|id| (id.clone(), rows(&w, id))).collect();
    // The first project this build can open and rename; a native project made in the copy when none can (projects
    // that keep their original file are refused by design).
    let target = projects.iter().find(|id| {
        Session::open(&w, id).ok().is_some_and(|s| project_rename::rename_state(s.state(), "MIG-RENAMED").is_ok())
    }).cloned();
    let target = match target {
        Some(id) => id,
        None => {
            scheduled(&mut w, "MIG-NATIVE");
            "MIG-NATIVE".to_owned()
        }
    };
    let moved = rows(&w, &target);
    let peers: Vec<String> = project_rename::plan(&w, &target, "MIG-RENAMED").unwrap().peers.into_iter().map(|p| p.id).collect();
    let mut s = Session::open(&w, &target).unwrap();
    let revision = rename(&mut w, &mut s, "MIG-RENAMED").unwrap();
    drop(w);
    let w = Workspace::open(&copy).unwrap();
    assert!(Session::open(&w, "MIG-RENAMED").is_ok());
    let after = rows(&w, "MIG-RENAMED");
    assert_eq!(after.len(), moved.len() + 1);
    assert_eq!(after[..moved.len()], moved[..], "every revision of the renamed project moved byte for byte");
    assert_eq!(after.last().unwrap().0, revision);
    for (id, rows_before) in &before {
        if *id == target || peers.contains(id) {
            continue;
        }
        assert_eq!(&rows(&w, id), rows_before, "project {id} kept every row exactly");
    }
    let c = rusqlite::Connection::open(&copy).unwrap();
    assert_eq!(c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
    let broken: i64 = c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
    assert_eq!(broken, 0, "every foreign key holds");
    assert_eq!(version(&copy), schema, "the schema version is unchanged: older builds still open the file");
    assert_eq!(std::fs::read(&source).unwrap(), original, "the original workspace was only read");
    eprintln!("migration copy: {} project(s); renamed {target} to MIG-RENAMED at revision {revision}; {} peer(s) followed", projects.len(), peers.len());
}
