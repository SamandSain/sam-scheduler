//. Each test names the audit finding it covers.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod case { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs")); }
use sam_commands::schedule_health::{marks, report::MarkSubject};
use sam_commands::shared_records::{Kind, RecordStore, memory::MemoryServer};
use sam_commands::submission_pack::record::{self, Record, RecordedFile};
use sam_commands::time_impact::{self, report::*, saved};
use sam_commands::window_analysis::report::Source;
use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use std::path::{Path, PathBuf};

fn new_workspace(folder: &Path, file: &str) -> PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let db = folder.join(file);
    let mut store = Workspace::create(&db).unwrap();
    let session = Session::new(new_document("INV", "Invented pump station", "2027-05-03 08:00").unwrap()).unwrap();
    store.create_projects([session.state()]).unwrap();
    db
}

fn pack(name: &str, data_date: &str) -> Record {
    Record {
        version: record::RECORD_VERSION, name: name.into(), project_id: "INV".into(), data_date: data_date.into(), packed_at: "2027-05-05 09:00".into(),
        folder: "C:/Packs/INV".into(), files: vec![RecordedFile { name: "INV.xer".into(), bytes: 5, sha256: "00".repeat(32) }], xer_copy: String::new(), health: String::new(),
    }
}

fn mark_subject() -> MarkSubject {
    MarkSubject::Relationship { predecessor: "A1".into(), successor: "B1".into(), relationship_type: "FS".into() }
}

fn time_impact_report(folder: &Path, name: &str) -> (Request, Report) {
    let path = case::write_updates(folder).remove(0);
    let request = Request {
        name: Some(name.into()), update: Source::File { path }, event: name.into(), notice_date: "2027-01-06".into(),
        fragment: Fragment {
            activities: vec![FragmentActivity { id: "G1".into(), name: "Extra work".into(), duration_days: 3.0, calendar: None }],
            ties: vec![FragmentTie { predecessor: "Q1".into(), successor: "G1".into(), tie_type: "FS".into(), lag_days: 0.0 }, FragmentTie { predecessor: "G1".into(), successor: "F".into(), tie_type: "FS".into(), lag_days: 0.0 }],
        },
        milestones: vec![], calendar: None, import_context: None,
    };
    let report = time_impact::run(&request, None).unwrap();
    (request, report)
}

/// Audit finding 1: a backup, reopened from where it was moved to, shows the submission, the saved analysis, the Window
/// Analysis and the mark that the source shows; the backup's "verified" check includes them.
#[test]
fn a_backup_carries_the_submission_the_analysis_the_window_analysis_and_the_mark() {
    let temp = test_temp::TempDir::new();
    let db = new_workspace(&temp.path().join("source"), "plan.db");
    let store = RecordStore::local(&db);
    record::save_in(&store, &pack("UP01, May 2027", "2027-05-03"), b"ERMHDR\t8.4\n").unwrap();
    let (request, report) = time_impact_report(temp.path(), "Revised scope (RFI 1)");
    saved::save_with_request_in(&store, "Revised scope (RFI 1)", &request, &report, None, None).unwrap();
    marks::mark(&db, "INV", 3, mark_subject(), "The supplier's lead time.").unwrap();
    store.records(sam_commands::local_records::WORKSPACE_SCOPE).write(Kind::WindowAnalysis, "WAREF monthly", None, &serde_json::json!({"kind": "sam_window_analysis_saved_v1"}), None).unwrap();
    // The backup command, to an empty folder elsewhere.
    let moved = temp.path().join("recovery");
    std::fs::create_dir_all(&moved).unwrap();
    let backup = moved.join("backup.db");
    Workspace::open(&db).unwrap().backup(&backup).unwrap();
    let from_backup = RecordStore::local(&backup);
    assert_eq!(record::list_in(&from_backup, "INV").unwrap().len(), 1, "the issued submission");
    assert_eq!(record::xer_copy_in(&from_backup, &record::list_in(&from_backup, "INV").unwrap()[0]).unwrap(), b"ERMHDR\t8.4\n", "and the copy of the submitted schedule");
    assert_eq!(saved::list_in(&from_backup).unwrap().len(), 1, "the saved Time Impact Analysis");
    assert_eq!(marks::load_in(&from_backup, "INV").unwrap().len(), 1, "the deliberate mark");
    assert!(Workspace::open(&backup).unwrap().record_read("", "window-analysis", "WAREF monthly").unwrap().is_some(), "the saved Window Analysis");
    // The verified check compares count and content.
    assert_eq!(Workspace::open(&db).unwrap().records_fingerprint().unwrap(), Workspace::records_fingerprint_of_file(&backup).unwrap());
    assert_eq!(Workspace::open(&db).unwrap().records_fingerprint().unwrap().count, 4);
    assert!(!moved.join("submissions").exists() && !moved.join("time-impact").exists(), "no folders are needed beside the backup");
}

/// Audit finding 2, both orders: two workspace files in one folder never see each other's submissions or analyses.
#[test]
fn two_workspaces_in_one_folder_keep_their_own_records_in_both_orders() {
    let temp = test_temp::TempDir::new();
    let folder = temp.path().join("shared-folder");
    let march = new_workspace(&folder, "march.db");
    let april = new_workspace(&folder, "april.db");
    for (first, second) in [(&march, &april), (&april, &march)] {
        let (a, b) = (RecordStore::local(first), RecordStore::local(second));
        let name = format!("UP-{}", first.file_stem().unwrap().to_string_lossy());
        record::save_in(&a, &pack(&name, "2027-03-01"), b"x").unwrap();
        let (request, report) = time_impact_report(temp.path(), &format!("Delay in {name}"));
        saved::save_with_request_in(&a, &format!("Delay in {name}"), &request, &report, None, None).unwrap();
        assert!(record::list_in(&b, "INV").unwrap().iter().all(|r| r.name != name), "the other file shows no submission recorded in this one");
        assert!(saved::list_in(&b).unwrap().iter().all(|r| !r.name.contains(&name)), "and no analysis saved in this one");
        assert!(record::exists_in(&b, "INV", &name).unwrap() == false);
    }
    // Each holds exactly its own.
    assert_eq!(record::list_in(&RecordStore::local(&march), "INV").unwrap().len(), 1);
    assert_eq!(record::list_in(&RecordStore::local(&april), "INV").unwrap().len(), 1);
    assert!(!folder.join("submissions").exists() && !folder.join("time-impact").exists());
}

/// Audit finding 9: two workspaces both named plan.db back up into one folder, keeping one and then two; neither
/// removes the other's backup.
#[test]
fn rotation_keeps_another_workspaces_backups_when_two_plan_dbs_share_a_destination() {
    for keep in [1usize, 2] {
        let temp = test_temp::TempDir::new();
        let a = Workspace::open(&new_workspace(&temp.path().join("a"), "plan.db")).unwrap();
        let b = Workspace::open(&new_workspace(&temp.path().join("b"), "plan.db")).unwrap();
        let destination = temp.path().join("backups");
        std::fs::create_dir_all(&destination).unwrap();
        let first_a = a.backup_rotated_report(&destination, keep).unwrap();
        let mut made_b = vec![];
        for _ in 0..3 {
            made_b.push(b.backup_rotated_report(&destination, keep).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(1100)); // the file name carries the UTC second
        }
        assert!(first_a.backup.exists(), "keep {keep}: A's only backup is still there");
        assert_eq!(sam_storage::records::workspace_id_of_file(&first_a.backup), Some(a.workspace_id().unwrap()));
        let b_files = std::fs::read_dir(&destination).unwrap().flatten().filter(|e| sam_storage::records::workspace_id_of_file(&e.path()) == Some(b.workspace_id().unwrap())).count();
        assert_eq!(b_files, keep, "B keeps its newest {keep}");
        assert!(made_b.iter().flat_map(|m| m.removed.iter()).all(|r| !r.starts_with(destination.join("zzz"))), "only B's own were removed");
    }
}

/// Release test finding F2: a backup folder given as a relative path (`bk`) must still be rotated: SAM's own backups there
/// are recognised by the ID read from each file, the newest `keep` stay and nothing is left in place as unrecognised.
#[test]
fn rotation_with_a_relative_folder_keeps_the_newest_and_removes_the_older_of_this_workspace() {
    let temp = test_temp::TempDir::new();
    let ws = Workspace::open(&new_workspace(&temp.path().join("w"), "plan.db")).unwrap();
    let relative = PathBuf::from(format!("rotation-relative-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&relative);
    std::fs::create_dir_all(&relative).unwrap();
    let mut last = None;
    for _ in 0..4 {
        let made = ws.backup_rotated_report(&relative, 2).unwrap();
        assert_eq!(made.older_left_in_place, 0, "{}", made.message);
        assert!(!made.message.contains("cannot be shown"), "{}", made.message);
        assert_eq!(sam_storage::records::workspace_id_of_file(&made.backup), Some(ws.workspace_id().unwrap()), "an ID is read through a relative path");
        last = Some(made);
        std::thread::sleep(std::time::Duration::from_millis(1100)); // the file name carries the UTC second
    }
    let left = std::fs::read_dir(&relative).unwrap().flatten().count();
    let newest_exists = last.as_ref().unwrap().backup.exists();
    let _ = std::fs::remove_dir_all(&relative);
    assert_eq!(left, 2, "only the newest two backups stay");
    assert!(newest_exists);
}

/// Audit finding 9: a backup whose workspace ID cannot be read (an older SAM made it) is never removed, and the output says so.
#[test]
fn an_older_backup_without_an_id_is_never_removed_and_is_counted() {
    let temp = test_temp::TempDir::new();
    let ws = Workspace::open(&new_workspace(&temp.path().join("w"), "plan.db")).unwrap();
    let destination = temp.path().join("backups");
    std::fs::create_dir_all(&destination).unwrap();
    // The name an older SAM gave, and a file under this workspace's new name that holds no ID.
    let old_name = destination.join("plan-20250101-000000.sambackup");
    std::fs::write(&old_name, b"an older backup").unwrap();
    let short = &ws.workspace_id().unwrap()[..8];
    let no_id = destination.join(format!("plan-{short}-20250102-000000.sambackup"));
    Workspace::create(&no_id).unwrap();
    let made = ws.backup_rotated_report(&destination, 1).unwrap();
    assert!(old_name.exists() && no_id.exists(), "neither was removed");
    assert_eq!(made.older_left_in_place, 2);
    assert!(made.message.contains("left in place: 2."), "{}", made.message);
}

/// The old folders of an earlier SAM are brought in once and left as they were; a workspace that shared a folder with a
/// sibling gets its own copy, and from then on they are separate.
#[test]
fn old_side_folders_are_brought_in_once_and_left_untouched() {
    let temp = test_temp::TempDir::new();
    let folder = temp.path().join("old");
    let first = new_workspace(&folder, "first.db");
    let second = new_workspace(&folder, "second.db");
    let marks_file = folder.join("schedule-health").join("INV.json");
    std::fs::create_dir_all(marks_file.parent().unwrap()).unwrap();
    let old_marks = serde_json::json!({"version": 1, "project": "INV", "marks": [{"check": 3, "subject": {"kind": "relationship", "predecessor": "A1", "successor": "B1", "relationship_type": "FS"}, "reason": "Old reason", "by": "ana", "at": "2027-01-01 09:00"}]});
    std::fs::write(&marks_file, serde_json::to_vec_pretty(&old_marks).unwrap()).unwrap();
    let pack_folder = folder.join("submissions").join("INV").join("UP01, Apr 2027");
    std::fs::create_dir_all(&pack_folder).unwrap();
    let old_record = serde_json::to_value(pack("UP01, Apr 2027", "2027-04-04")).unwrap();
    std::fs::write(pack_folder.join("record.json"), serde_json::to_vec_pretty(&old_record).unwrap()).unwrap();
    std::fs::write(pack_folder.join("schedule-copy.xer"), b"OLD XER").unwrap();
    let before = (std::fs::read(&marks_file).unwrap(), std::fs::read(pack_folder.join("record.json")).unwrap(), std::fs::read(pack_folder.join("schedule-copy.xer")).unwrap());
    // First use of the first workspace brings its records in.
    assert_eq!(marks::load(&first, "INV").unwrap()[0].reason, "Old reason");
    let listed = record::list(&first, "INV");
    assert_eq!(listed.len(), 1);
    assert_eq!(record::xer_copy_in(&RecordStore::local(&first), &listed[0]).unwrap(), b"OLD XER");
    let note = sam_commands::local_records::side_folders_note(&first).expect("the workspace says what was brought in");
    assert!(note.contains("not changed or removed"), "{note}");
    // The old files are exactly as they were.
    assert_eq!(before, (std::fs::read(&marks_file).unwrap(), std::fs::read(pack_folder.join("record.json")).unwrap(), std::fs::read(pack_folder.join("schedule-copy.xer")).unwrap()));
    // It never runs twice: a mark removed here is not brought back.
    marks::unmark(&first, "INV", 3, &mark_subject()).unwrap();
    assert!(marks::load(&first, "INV").unwrap().is_empty());
    // The sibling that shared the folder receives the same old records once, and from then on they are separate.
    assert_eq!(marks::load(&second, "INV").unwrap().len(), 1);
    marks::unmark(&second, "INV", 3, &mark_subject()).unwrap();
    marks::mark(&first, "INV", 1, MarkSubject::Activity { activity: "A1".into() }, "Mine").unwrap();
    assert!(marks::load(&second, "INV").unwrap().is_empty(), "the sibling does not see the new mark");
}

/// Local and shared stores give the same results for the same calls; the Window Analysis kind belongs to a local
/// workspace only (the shared server keeps the other four).
#[test]
fn local_and_shared_stores_agree_and_window_analyses_stay_local() {
    let temp = test_temp::TempDir::new();
    let local = RecordStore::local(&new_workspace(temp.path(), "work.db"));
    let server = MemoryServer::new();
    let shared = server.store("ana");
    for store in [&local, &shared] {
        let records = store.records("INV");
        let body = serde_json::json!({"version": 1, "note": "first"});
        let first = records.write(Kind::PackSettings, "settings", None, &body, None).unwrap();
        assert_eq!(first.revision, 1);
        assert!(sam_commands::shared_records::is_stale(&records.write(Kind::PackSettings, "settings", None, &body, None).unwrap_err()), "creating over an existing record is refused");
        assert!(sam_commands::shared_records::is_stale(&records.write(Kind::PackSettings, "settings", Some(7), &body, None).unwrap_err()), "a stale revision is refused");
        assert_eq!(records.write(Kind::PackSettings, "settings", Some(1), &body, None).unwrap().revision, 2);
        assert!(records.write(Kind::PackSettings, "other", None, &body, None).unwrap_err().contains("one record on a project, named settings"));
        assert!(records.write(Kind::HealthMarks, "marks", None, &serde_json::json!({"version": 2}), None).unwrap_err().contains("newer SAM Scheduler"));
        assert!(sam_commands::shared_records::is_stale(&records.delete(Kind::PackSettings, "settings", 1).unwrap_err()));
        records.delete(Kind::PackSettings, "settings", 2).unwrap();
        assert!(records.read(Kind::PackSettings, "settings").unwrap().is_none());
    }
    assert!(Kind::parse("window-analysis").is_none(), "the shared server does not accept the Window Analysis kind");
    assert_eq!(Kind::parse_local("window-analysis"), Some(Kind::WindowAnalysis));
    assert!(sam_commands::window_analysis::saved::list_in(&shared).is_err(), "Window Analyses are saved in a local workspace");
}
