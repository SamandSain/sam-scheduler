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
fn a_stored_project_id_with_no_choice_is_refused_and_nothing_changes() {
    let mut store = workspace_with("ACT-2", &["A1000"]);
    let error = import_with_actions(&mut store, vec![preview("ACT-2", &["A1000", "A1010"])], &BTreeMap::new()).unwrap_err();
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(store.list().unwrap().len(), 1);
    assert_eq!(store.list().unwrap()[0].revision, 1);
}

#[test]
fn create_new_on_a_stored_project_id_adds_a_copy_under_the_next_free_id() {
    let mut store = workspace_with("ACT-2B", &["A1000"]);
    let rows = plan(&store, &[preview("ACT-2B", &["A1000", "A1010"])], &one("ACT-2B", ImportAction::CreateNew)).unwrap();
    assert_eq!((rows[0].project_id.as_str(), rows[0].imported_as.as_str()), ("ACT-2B", "ACT-2B-1"));
    assert!(rows[0].note.contains("ACT-2B is already in this workspace, so this copy is added as a new project ACT-2B-1."), "{}", rows[0].note);
    let out = import_with_actions(&mut store, vec![preview("ACT-2B", &["A1000", "A1010"])], &one("ACT-2B", ImportAction::CreateNew)).unwrap();
    assert_eq!(out.imported[0].project_id, "ACT-2B-1");
    let out = import_with_actions(&mut store, vec![preview("ACT-2B", &["A1000", "A1010", "A1020"])], &one("ACT-2B", ImportAction::CreateNew)).unwrap();
    assert_eq!(out.imported[0].project_id, "ACT-2B-2");
    let ids: Vec<String> = store.list().unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, vec!["ACT-2B", "ACT-2B-1", "ACT-2B-2"]);
    // The stored project is untouched; the copies carry their own activities and the new ID everywhere.
    assert_eq!(store.load("ACT-2B").unwrap().revision, 1);
    assert_eq!(store.load("ACT-2B").unwrap().state.document.input.activities.len(), 1);
    let copy = store.load("ACT-2B-2").unwrap();
    assert_eq!(copy.revision, 1);
    assert_eq!(copy.state.document.input.project.id, "ACT-2B-2");
    assert_eq!(copy.state.document.settings.default_project, "ACT-2B-2");
    assert_eq!(copy.state.document.input.activities.len(), 3);
    assert!(copy.state.document.input.wbs.iter().all(|w| w.id != "ACT-2B"), "no WBS element keeps the old project ID");
    // Opens like any saved project.
    Session::open(&store, "ACT-2B-1").unwrap();
}

#[test]
fn a_copy_id_skips_ids_taken_ignoring_letter_case_and_too_long_ids_are_refused_in_plain_words() {
    let store = workspace_with("ACT-2C", &["A1000"]);
    let mut other = native("act-2c-1", &["A1000"]);
    let mut store = store;
    other.save(&mut store).unwrap();
    let rows = plan(&store, &[preview("ACT-2C", &["A1000"])], &one("ACT-2C", ImportAction::CreateNew)).unwrap();
    assert_eq!(rows[0].imported_as, "ACT-2C-2");
    // The longest Project ID SAM keeps (40 characters): its copy name, with "-1", would be too long, and is refused in plain words.
    let long = "L".repeat(40);
    let error = sam_commands::xer_import_actions::free_copy_id(&std::collections::BTreeSet::new(), &long).unwrap_err();
    assert!(error.contains("cannot be named"), "{error}");
}

#[test]
fn a_copy_of_a_twenty_character_id_still_writes_to_xer() {
    let id = "L".repeat(20);
    let store = workspace_with(&id, &["A1000"]);
    let rows = plan(&store, &[preview(&id, &["A1000"])], &one(&id, ImportAction::CreateNew)).unwrap();
    assert_eq!(rows[0].imported_as, format!("{id}-1"));
    // The file format's project ID holds 40 characters, so the 22-character copy ID writes; 41 never reaches it.
    let copy = native(&format!("{id}-1"), &["A1000"]);
    sam_exchange::project_export::export(copy.document(), "2026-11-07", "CAD").unwrap();
    let forty = native(&"F".repeat(40), &["A1000"]);
    sam_exchange::project_export::export(forty.document(), "2026-11-07", "CAD").unwrap();
}

#[test]
fn two_course_updates_of_one_project_sit_side_by_side() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/course-mgcc");
    let load = |name: &str| sam_commands::preview_xer(&dir.join(name), TextEncoding::Windows1252, context()).unwrap();
    let (first, second) = (load("MGCC update 1.xer"), load("MGCC update 2.xer"));
    let id = first.document.input.project.id.clone();
    assert_eq!(id, second.document.input.project.id);
    let second_activities = second.document.input.activities.len();
    let mut store = Workspace::create(&path("db")).unwrap();
    import_with_actions(&mut store, vec![first], &BTreeMap::new()).unwrap();
    let out = import_with_actions(&mut store, vec![second], &one(&id, ImportAction::CreateNew)).unwrap();
    let copy_id = format!("{id}-1");
    assert_eq!(out.imported[0].project_id, copy_id);
    let ids: Vec<String> = store.list().unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![id.clone(), copy_id.clone()]);
    let copy = store.load(&copy_id).unwrap().state.document;
    assert_eq!(copy.input.activities.len(), second_activities);
    assert_eq!(copy.input.project.id, copy_id);
    assert!(copy.input.wbs.iter().all(|w| w.id != id), "the WBS root follows the new ID");
    // Both are readable as sessions, so Schedule Comparison and Window Analysis can pick the pair.
    Session::open(&store, &id).unwrap();
    Session::open(&store, &copy_id).unwrap();
    // A third update makes the next copy.
    let third = sam_commands::preview_xer(&dir.join("MGCC update 2.xer"), TextEncoding::Windows1252, context()).unwrap();
    let out = import_with_actions(&mut store, vec![third], &one(&id, ImportAction::CreateNew)).unwrap();
    assert_eq!(out.imported[0].project_id, format!("{id}-2"));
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

/// Round-2 finding R5-3: a baseline captured in SAM belongs to the project, not to the file, so replacing the project with
/// a later update keeps it and its assignment, and the Preview says so.
#[test]
fn replace_keeps_the_projects_saved_baselines_and_their_assignment() {
    let mut store = workspace_with("ACT-3B", &["A1000"]);
    let mut s = Session::open(&store, "ACT-3B").unwrap();
    let baseline = s.capture_baseline("Contract baseline").unwrap();
    s.save(&mut store).unwrap();
    s.assign_baseline(sam_domain::baselines::BaselineSlot::Primary, Some(&baseline)).unwrap();
    s.save(&mut store).unwrap();
    let before = store.load("ACT-3B").unwrap().state;
    assert_eq!(before.baselines.len(), 1);
    let incoming = vec![preview("ACT-3B", &["A1000", "A1010"])];
    let reviewed = review(&store, &incoming, &one("ACT-3B", ImportAction::Replace)).unwrap();
    let notes = reviewed.obs.as_ref().map(|o| o.notes.join(" ")).unwrap_or_default();
    assert!(notes.contains("saved baseline") && notes.contains("stay with it"), "the Preview says the baselines are kept: {notes}");
    commit_reviewed(&mut store, incoming, &one("ACT-3B", ImportAction::Replace), &reviewed.preview_sha256).unwrap();
    let head = store.load("ACT-3B").unwrap().state;
    assert_eq!(head.document.input.activities.len(), 2, "the project is the new update");
    assert_eq!(head.baselines.keys().collect::<Vec<_>>(), before.baselines.keys().collect::<Vec<_>>(), "the captured baseline is still there");
    assert_eq!(head.baseline_assignments, before.baseline_assignments, "and so is its assignment");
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

#[test]
fn a_file_request_without_copies_reads_as_before_and_copies_rename_only_stored_projects() {
    use sam_commands::obs_import::{add_copies, FileRequest};
    use std::collections::BTreeSet;
    // An old request (no new_copies) still reads, and writes back without the field.
    let old = serde_json::json!({
        "source": {"format": "xml", "bytes": []},
        "context": {"automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true},
    });
    let request: FileRequest = serde_json::from_value(old).unwrap();
    assert!(request.new_copies.is_empty());
    assert!(serde_json::to_value(&request).unwrap().get("new_copies").is_none());
    // A stored project named in the copies is renamed; a project not stored is left alone; a copy of a project that is
    // not in the file, or also given a replacement revision, is refused.
    let doc = |id: &str| native(id, &["A1000"]).document().clone();
    let stored: BTreeSet<String> = ["COPY-A".to_string(), "COPY-A-1".to_string()].into();
    let mut members = vec![(0, doc("COPY-A")), (0, doc("COPY-B"))];
    let copies: BTreeSet<String> = ["COPY-A".to_string(), "COPY-B".to_string()].into();
    let notes = add_copies(&mut members, &copies, &stored).unwrap();
    let ids: Vec<&str> = members.iter().map(|(_, d)| d.input.project.id.as_str()).collect();
    assert_eq!(ids, ["COPY-A-2", "COPY-B"]);
    assert_eq!(notes.len(), 1);
    assert!(add_copies(&mut vec![(0, doc("COPY-C"))], &["OTHER".to_string()].into(), &stored).unwrap_err().contains("not a project in the file"));
    assert!(add_copies(&mut vec![(3, doc("COPY-A"))], &["COPY-A".to_string()].into(), &stored).unwrap_err().contains("replacement revision"));
}

/// r36-A: a file with two stored projects, one replaced and one copied. `planned_copy_ids` names the copy before
/// anything is renamed and agrees with `add_copies`; the replaced member keeps its revision and its ID; a joined XER of
/// two projects reads back as two projects.
#[test]
fn one_file_can_replace_one_stored_project_and_copy_another() {
    use sam_commands::obs_import::{add_copies, join_xer_files, planned_copy_ids, FileRequest, FileSource};
    use std::collections::BTreeSet;
    let doc = |id: &str| native(id, &["A1000"]).document().clone();
    let stored: BTreeSet<String> = ["MIX-A".to_string(), "MIX-B".to_string(), "MIX-B-1".to_string()].into();
    let ids = vec!["MIX-A".to_string(), "MIX-B".to_string(), "MIX-C".to_string()];
    let copies: BTreeSet<String> = ["MIX-B".to_string(), "MIX-C".to_string()].into();
    let planned = planned_copy_ids(&ids, &copies, &stored).unwrap();
    // Only a stored ID in the copies gets a copy ID; the replaced MIX-A and the new MIX-C get none.
    assert_eq!(planned, BTreeMap::from([("MIX-B".to_string(), "MIX-B-2".to_string())]));
    let mut members = vec![(1, doc("MIX-A")), (0, doc("MIX-B")), (0, doc("MIX-C"))];
    let notes = add_copies(&mut members, &copies, &stored).unwrap();
    let got: Vec<(i64, &str)> = members.iter().map(|(r, d)| (*r, d.input.project.id.as_str())).collect();
    assert_eq!(got, [(1, "MIX-A"), (0, "MIX-B-2"), (0, "MIX-C")]);
    assert_eq!(notes.len(), 1);
    // The request carries both choices at once and reads back.
    let request: FileRequest = serde_json::from_value(serde_json::json!({
        "source": {"format": "xml", "bytes": []},
        "context": {"automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true},
        "expected_revisions": {"MIX-A": 1}, "new_copies": ["MIX-B"],
    })).unwrap();
    assert_eq!(request.expected_revisions.get("MIX-A"), Some(&1));
    assert!(request.new_copies.contains("MIX-B"));
    assert!(matches!(request.source, FileSource::Xml { .. }));
    // A joined file of two projects imports as two.
    let xer = |id: &str| sam_exchange::project_export::export(native(id, &["A1000"]).document(), "2026-11-07", "CAD").unwrap().bytes;
    let joined = join_xer_files(&[("MIX-A".into(), xer("MIX-A")), ("MIX-B".into(), xer("MIX-B"))]).unwrap();
    let file = path("xer");
    std::fs::write(&file, joined).unwrap();
    let projects = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(projects.len(), 2);
}
