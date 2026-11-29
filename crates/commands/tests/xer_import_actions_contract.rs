//! EXCHANGE-001 part 4: import actions (create new, replace, exclude). Written, not run; tested at the end of
//! the whole build.
use sam_commands::xer_import_actions::{commit_reviewed, import_with_actions, plan, review, ImportAction};
use sam_commands::{Command, Session};
use sam_exchange::{project_import::{ImportContext, Preview}, TextEncoding};
use sam_storage::Workspace;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("sam-xer-actions-{}-{}.{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed), ext))
}
fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}
fn native(id: &str, activities: &[&str]) -> Session {
    let mut s = Session::new(sam_commands::new_document(id, "Action case", "2026-11-09 08:00").unwrap()).unwrap();
    for a in activities {
        s.execute(Command::UpsertActivity { previous_id: None, id: (*a).into(), name: format!("Task {a}"), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    s
}
fn preview(id: &str, activities: &[&str]) -> Preview {
    let s = native(id, activities);
    let xer = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let file = path("xer");
    std::fs::write(&file, xer).unwrap();
    sam_commands::preview_xer(&file, TextEncoding::Windows1252, context()).unwrap()
}
fn workspace_with(id: &str, activities: &[&str]) -> Workspace {
    let mut store = Workspace::create(&path("db")).unwrap();
    native(id, activities).save(&mut store).unwrap();
    store
}
fn one(id: &str, action: ImportAction) -> BTreeMap<String, ImportAction> {
    BTreeMap::from([(id.to_string(), action)])
}

#[test]
fn a_new_project_is_created_without_a_choice() {
    let mut store = Workspace::create(&path("db")).unwrap();
    let out = import_with_actions(&mut store, vec![preview("ACT-1", &["A1000"])], &BTreeMap::new()).unwrap();
    assert_eq!(out.imported.len(), 1);
    assert_eq!(out.imported[0].action, ImportAction::CreateNew);
    assert_eq!(store.list().unwrap().len(), 1);
}

#[test]
fn a_stored_project_id_with_no_choice_or_create_new_is_refused_and_nothing_changes() {
    let mut store = workspace_with("ACT-2", &["A1000"]);
    for choices in [BTreeMap::new(), one("ACT-2", ImportAction::CreateNew)] {
        let error = import_with_actions(&mut store, vec![preview("ACT-2", &["A1000", "A1010"])], &choices).unwrap_err();
        assert!(error.contains("already exists"), "{error}");
    }
    assert_eq!(store.list().unwrap()[0].revision, 1);
}

#[test]
fn replace_saves_the_next_revision_and_keeps_the_earlier_one() {
    let mut store = workspace_with("ACT-3", &["A1000"]);
    let out = import_with_actions(&mut store, vec![preview("ACT-3", &["A1000", "A1010", "A1020"])], &one("ACT-3", ImportAction::Replace)).unwrap();
    assert_eq!(out.imported[0].revision, 2);
    let head = store.load("ACT-3").unwrap();
    assert_eq!(head.revision, 2);
    assert_eq!(head.state.document.input.activities.len(), 3);
    // History lists the newest revision first.
    assert_eq!(store.history("ACT-3").unwrap(), vec![2, 1]);
    assert_eq!(store.load_revision("ACT-3", 1).unwrap().document.input.activities.len(), 1);
}

#[test]
fn replace_with_nothing_stored_and_unknown_choices_are_refused() {
    let mut store = Workspace::create(&path("db")).unwrap();
    let error = import_with_actions(&mut store, vec![preview("ACT-4", &["A1000"])], &one("ACT-4", ImportAction::Replace)).unwrap_err();
    assert!(error.contains("nothing to replace"), "{error}");
    let error = plan(&store, &[preview("ACT-4", &["A1000"])], &one("OTHER", ImportAction::Exclude)).unwrap_err();
    assert!(error.contains("not a project in the file"), "{error}");
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn excluding_every_project_is_refused() {
    let store = workspace_with("ACT-5", &["A1000"]);
    let error = plan(&store, &[preview("ACT-5", &["A1000"])], &one("ACT-5", ImportAction::Exclude)).unwrap_err();
    assert!(error.contains("nothing to import"), "{error}");
}

#[test]
fn the_plan_names_each_row_and_writes_nothing() {
    let store = workspace_with("ACT-6", &["A1000"]);
    let rows = plan(&store, &[preview("ACT-6", &["A1000"])], &one("ACT-6", ImportAction::Replace)).unwrap();
    assert_eq!(rows[0].stored_revision, Some(1));
    assert!(rows[0].note.contains("revision 2"), "{}", rows[0].note);
    assert_eq!(store.list().unwrap()[0].revision, 1);
}

#[test]
fn changed_source_stale_revision_and_lost_write_access_publish_no_source() {
    let mut store = workspace_with("ACT-7", &["A1000"]);
    let choices = one("ACT-7", ImportAction::Replace);
    let input = preview("ACT-7", &["A1000", "A1010"]);
    let approval = review(&store, &[input.clone()], &choices).unwrap();
    let changed = preview("ACT-7", &["A1000", "A1020"]);
    assert!(commit_reviewed(&mut store, vec![changed], &choices, &approval.preview_sha256).is_err());
    assert_eq!(store.history("ACT-7").unwrap(), [1]);
    assert_eq!(store.schema_status().unwrap().version, 1);

    let other = "another planner";
    store.take_project_lock("ACT-7", sam_storage::locks::LockKind::Exclusive, other).unwrap();
    assert!(commit_reviewed(&mut store, vec![input.clone()], &choices, &approval.preview_sha256).is_err());
    assert_eq!(store.history("ACT-7").unwrap(), [1]);
    assert_eq!(store.schema_status().unwrap().version, 1);
    store.release_project_lock("ACT-7", other, false).unwrap();

    let mut session = Session::open(&store, "ACT-7").unwrap();
    session.execute(Command::UpsertActivity {
        previous_id: None, id: "NEW".into(), name: "Another edit".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    session.save(&mut store).unwrap();
    assert!(commit_reviewed(&mut store, vec![input], &choices, &approval.preview_sha256).is_err());
    assert_eq!(store.history("ACT-7").unwrap(), [2, 1]);
    assert_eq!(store.schema_status().unwrap().version, 1);
}
