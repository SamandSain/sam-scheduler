// Shared records (r25): the 0.4 features' records through `RecordStore`. A local workspace (files beside it, as always)
// and a shared project (here the in-memory stand-in that runs the server's own planner) must give the same results, a
// stale write must be refused in plain words, and two people on one project must see each other's records.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod case { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs")); }
use sam_commands::schedule_health::{marks, report::MarkSubject};
use sam_commands::shared_records::{self as sr, Kind, RecordStore, memory::MemoryServer};
use sam_commands::submission_pack::{record::{self, Record, RecordedFile}, settings};
use sam_commands::time_impact::{self, report::*, saved};
use sam_commands::window_analysis::report::Source;

/// Both kinds of store for one test: a local workspace in a temporary folder and a fresh shared project.
fn stores(temp: &test_temp::TempDir) -> (RecordStore, MemoryServer) {
    let workspace = temp.path().join("workspace.sam");
    sam_storage::Workspace::create(&workspace).unwrap();
    (RecordStore::local(&workspace), MemoryServer::new())
}

fn activity(id: &str) -> MarkSubject {
    MarkSubject::Activity { activity: id.into() }
}

fn relationship() -> MarkSubject {
    MarkSubject::Relationship { predecessor: "A1".into(), successor: "B1".into(), relationship_type: "FS".into() }
}

fn pack_record(name: &str, data_date: &str, packed_at: &str) -> Record {
    Record {
        version: record::RECORD_VERSION,
        name: name.into(),
        project_id: "INV".into(),
        data_date: data_date.into(),
        packed_at: packed_at.into(),
        folder: "C:/Packs/INV".into(),
        files: vec![RecordedFile { name: "INV.xer".into(), bytes: 5, sha256: "00".repeat(32) }],
        xer_copy: String::new(),
        health: "9 of 14 checks pass".into(),
    }
}

#[test]
fn marks_give_the_same_results_locally_and_on_a_shared_project() {
    let temp = test_temp::TempDir::new();
    let (local, server) = stores(&temp);
    let shared = server.store("ana");
    for store in [&local, &shared] {
        assert!(marks::load_in(store, "SH").unwrap().is_empty(), "no marks yet");
        assert!(marks::add_in(store, "SH", 1, relationship(), "x", "ana").is_err(), "a relationship mark on an activity check is refused");
        assert!(marks::add_in(store, "SH", 3, relationship(), "   ", "ana").is_err(), "a reason is required");
        marks::add_in(store, "SH", 3, relationship(), "The supplier's lead time.", "ana").unwrap();
        marks::add_in(store, "SH", 1, activity("A1"), "Start of the job", "ana").unwrap();
        marks::add_in(store, "SH", 1, activity("A1"), "Start of the job, again", "ana").unwrap();
        let loaded = marks::load_in(store, "SH").unwrap();
        assert_eq!(loaded.len(), 2, "a second mark of the same item replaces the first");
        assert_eq!(loaded[0].check, 1);
        assert_eq!(loaded[0].reason, "Start of the job, again");
        assert_eq!(loaded[1].subject, relationship());
        assert!(marks::remove_in(store, "SH", 1, &activity("A1")).unwrap());
        assert!(!marks::remove_in(store, "SH", 1, &activity("A1")).unwrap(), "a mark that is not there is not an error");
        assert_eq!(marks::load_in(store, "SH").unwrap().len(), 1);
    }
    // The local record is the same JSON (version 1) as the shared body, and no folder is made beside the workspace.
    let file: serde_json::Value = local.records("SH").read(Kind::HealthMarks, sr::MARKS_NAME).unwrap().unwrap().body;
    assert!(!temp.path().join("schedule-health").exists(), "nothing is written beside the workspace");
    let body = server.person("ana").read(Kind::HealthMarks, sr::MARKS_NAME).unwrap().unwrap().body;
    assert_eq!(file["version"], 1);
    assert_eq!(file["project"], body["project"]);
    assert_eq!(file["marks"].as_array().unwrap().len(), body["marks"].as_array().unwrap().len());
    assert_eq!(file["marks"][0]["subject"], body["marks"][0]["subject"]);
}

use sam_commands::shared_records::SharedRecords;

#[test]
fn two_people_marking_different_items_both_keep_their_marks() {
    let server = MemoryServer::new();
    let (ana, bo) = (server.store("ana"), server.store("bo"));
    marks::add_in(&ana, "SH", 1, activity("A1"), "Start of the job", "ana").unwrap();
    // Bo sees Ana's mark at once, and adds his own on top of it.
    assert_eq!(marks::load_in(&bo, "SH").unwrap().len(), 1);
    marks::add_in(&bo, "SH", 1, activity("A2"), "Held for the client", "bo").unwrap();
    assert_eq!(marks::load_in(&ana, "SH").unwrap().len(), 2);
    let stored = server.person("ana").read(Kind::HealthMarks, sr::MARKS_NAME).unwrap().unwrap();
    assert_eq!(stored.revision, 2, "a record is rewritten whole: two saves (Ana's, then Bo's), two revisions");
    assert_eq!(stored.updated_by, "bo");
}

#[test]
fn a_marks_record_from_a_newer_sam_or_another_project_is_refused_and_left_as_it_is() {
    let server = MemoryServer::new();
    let who = server.person("ana");
    who.write(Kind::HealthMarks, sr::MARKS_NAME, None, &serde_json::json!({"version": 2, "project": "SH", "marks": []}), None).unwrap_err();
    who.write(Kind::HealthMarks, sr::MARKS_NAME, None, &serde_json::json!({"version": 1, "project": "OTHER", "marks": []}), None).unwrap();
    let store = server.store("ana");
    let error = marks::add_in(&store, "SH", 1, activity("A1"), "x", "ana").unwrap_err();
    assert!(error.contains("belong to project OTHER"), "{error}");
    assert_eq!(who.read(Kind::HealthMarks, sr::MARKS_NAME).unwrap().unwrap().revision, 1);
}

#[test]
fn a_stale_write_is_refused_in_plain_words_and_changes_nothing() {
    let server = MemoryServer::new();
    let (ana, bo) = (server.person("ana"), server.person("bo"));
    let body = serde_json::json!({"version": 1, "note": "first"});
    let first = ana.write(Kind::PackSettings, sr::SETTINGS_NAME, None, &body, None).unwrap();
    assert_eq!(first.revision, 1);
    // Bo opened revision 1; Ana saves revision 2; Bo's save from revision 1 is refused.
    ana.write(Kind::PackSettings, sr::SETTINGS_NAME, Some(1), &serde_json::json!({"version": 1, "note": "ana"}), None).unwrap();
    let error = bo.write(Kind::PackSettings, sr::SETTINGS_NAME, Some(1), &serde_json::json!({"version": 1, "note": "bo"}), None).unwrap_err();
    assert!(error.starts_with("Someone else changed this since you opened it:"), "{error}");
    assert!(error.contains("ana"), "it names who changed it: {error}");
    assert!(sr::is_stale(&error));
    assert_eq!(bo.read(Kind::PackSettings, sr::SETTINGS_NAME).unwrap().unwrap().body["note"], "ana");
    // Creating over an existing record, deleting a stale revision and deleting what is gone are refused the same way.
    assert!(sr::is_stale(&bo.write(Kind::PackSettings, sr::SETTINGS_NAME, None, &body, None).unwrap_err()));
    assert!(sr::is_stale(&bo.delete(Kind::PackSettings, sr::SETTINGS_NAME, 1).unwrap_err()));
    bo.delete(Kind::PackSettings, sr::SETTINGS_NAME, 2).unwrap();
    let gone = ana.delete(Kind::PackSettings, sr::SETTINGS_NAME, 2).unwrap_err();
    assert!(gone.contains("has been removed"), "{gone}");
}

#[test]
fn a_record_is_refused_in_plain_words_when_it_is_not_one_this_server_keeps() {
    let server = MemoryServer::new();
    let who = server.person("ana");
    let ok = serde_json::json!({"version": 1});
    assert!(who.write(Kind::PackSettings, "other", None, &ok, None).unwrap_err().contains("one record on a project, named settings"));
    assert!(who.write(Kind::TimeImpact, "  ", None, &ok, None).is_err(), "a blank name");
    assert!(who.write(Kind::TimeImpact, "A", None, &serde_json::json!([1]), None).unwrap_err().contains("must be a JSON object"));
    assert!(who.write(Kind::TimeImpact, "A", None, &ok, Some(b"x")).unwrap_err().contains("keeps no attached file"));
    let big = vec![b'x'; sr::MAX_ATTACHMENT_BYTES + 1];
    let error = who.write(Kind::Submission, "UP01", None, &ok, Some(&big)).unwrap_err();
    assert!(error.contains("a shared record keeps up to 10.0 MB") && error.contains("Nothing was saved"), "{error}");
    assert!(server.is_empty(), "nothing was kept");
    who.write(Kind::Submission, "UP01", None, &ok, Some(&vec![b'x'; sr::MAX_ATTACHMENT_BYTES])).unwrap();
}

#[test]
fn pack_settings_save_and_load_the_same_locally_and_on_a_shared_project() {
    let temp = test_temp::TempDir::new();
    let (local, server) = stores(&temp);
    let shared = server.store("ana");
    for store in [&local, &shared] {
        assert_eq!(settings::load_in(store, "INV").unwrap(), settings::PackSettings::default(), "the defaults before anything is saved");
        let mut mine = settings::PackSettings::default();
        mine.narrative = false;
        mine.window_analysis = true;
        settings::save_in(store, "INV", &mine, None).unwrap();
        assert_eq!(settings::load_in(store, "INV").unwrap(), mine);
        let mut options = sam_commands::schedule_reports::Options::new(sam_commands::schedule_reports::ReportKind::LookAhead);
        options.baseline_bars = false;
        settings::add_report_in(store, "INV", &options).unwrap();
        let loaded = settings::load_in(store, "INV").unwrap();
        assert!(loaded.reports && loaded.report_options.iter().any(|o| o.kind == options.kind));
        assert!(!loaded.narrative, "the rest of the settings are kept");
    }
    // A save from an out-of-date read is refused on a shared project; nothing changes.
    let (_, opened) = settings::load_with_revision_in(&shared, "INV").unwrap();
    let opened = opened.unwrap();
    settings::save_in(&server.store("bo"), "INV", &settings::PackSettings::default(), None).unwrap();
    let error = settings::save_in(&shared, "INV", &settings::PackSettings::default(), Some(opened)).unwrap_err();
    assert!(error.starts_with("Someone else changed this since you opened it"), "{error}");
}

#[test]
fn submission_records_keep_the_schedule_copy_and_give_the_same_list_locally_and_shared() {
    let temp = test_temp::TempDir::new();
    let (local, server) = stores(&temp);
    let shared = server.store("ana");
    let copy = b"ERMHDR\t8.4\n%T\tPROJECT\n";
    for store in [&local, &shared] {
        assert!(record::list_in(store, "INV").unwrap().is_empty());
        assert!(!record::exists_in(store, "INV", "UP01, Apr 2027").unwrap());
        record::save_in(store, &pack_record("UP01, Apr 2027", "2027-04-04", "2027-04-05 09:00"), copy).unwrap();
        record::save_in(store, &pack_record("UP02, May 2027", "2027-05-02", "2027-05-03 09:00"), copy).unwrap();
        assert!(record::exists_in(store, "INV", "UP01, Apr 2027").unwrap());
        let error = record::save_in(store, &pack_record("UP01, Apr 2027", "2027-04-04", "2027-04-06 09:00"), copy).unwrap_err();
        assert!(error.contains("already recorded") && error.contains("Choose another name"), "{error}");
        let listed = record::list_in(store, "INV").unwrap();
        let names: Vec<&str> = listed.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["UP02, May 2027", "UP01, Apr 2027"], "newest first");
        assert_eq!(listed[0].data_date, "2027-05-02");
        assert_eq!(record::xer_copy_in(store, &listed[1]).unwrap(), copy, "the copy of the submitted schedule comes back as it went in");
        let folder = temp.path().join("copies");
        let file = record::xer_copy_file_in(store, &listed[1], &folder).unwrap();
        assert_eq!(std::fs::read(file).unwrap(), copy);
    }
    // Another project's records are not this project's.
    assert!(record::list_in(&shared, "OTHER").unwrap().is_empty());
    // Everyone on the project sees the record.
    assert_eq!(record::list_in(&server.store("bo"), "INV").unwrap().len(), 2);
}

#[test]
fn schedule_reports_read_the_shared_marks_and_the_last_recorded_submission_through_the_store() {
    use sam_commands::schedule_reports::{Options, Report, ReportKind, build_with};
    use sam_commands::{Session, new_document};
    let mut s = Session::new(new_document("INV", "Invented", "2027-05-03 08:00").unwrap()).unwrap();
    for (id, hours) in [("A", 8), ("B", 16)] {
        s.execute(serde_json::from_value(serde_json::json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Work {id}"),"wbs":"ROOT","duration_hours":hours})).unwrap()).unwrap();
    }
    s.execute(serde_json::from_value(serde_json::json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0})).unwrap()).unwrap();
    s.schedule().unwrap();
    let server = MemoryServer::new();
    let store = server.store("ana");
    marks::add_in(&store, "INV", 1, activity("A"), "The job starts at the contract's commencement.", "ana").unwrap();
    // Open Ends and Constraints shows the team's reason, read from the server's record and not from a folder.
    let report = match build_with(s.state(), None, Some(&store), &Options::new(ReportKind::OpenEndsAndConstraints)).unwrap() {
        Report::OpenEndsAndConstraints(r) => r,
        other => panic!("{other:?}"),
    };
    assert!(report.marks_read);
    let a = report.open_ends.iter().find(|r| r.activity_id == "A").expect("A has no predecessor");
    assert_eq!(a.deliberate_reason.as_deref(), Some("The job starts at the contract's commencement."));
    // Progress This Period starts from the newest recorded submission's data date, as it does from the files.
    record::save_in(&store, &pack_record("UP01, Apr 2027", "2027-04-04", "2027-04-05 09:00"), b"x").unwrap();
    record::save_in(&store, &pack_record("UP02, May 2027", "2027-05-02", "2027-05-03 09:00"), b"x").unwrap();
    let report = match build_with(s.state(), None, Some(&store), &Options::new(ReportKind::ProgressThisPeriod)).unwrap() {
        Report::ProgressThisPeriod(r) => r,
        other => panic!("{other:?}"),
    };
    let text = serde_json::to_string(&report).unwrap();
    assert!(text.contains("2027-05-02") || text.contains("02-May-27"), "the period starts at UP02's data date: {text}");
}

fn act(id: &str, name: &str, days: f64) -> FragmentActivity {
    FragmentActivity { id: id.into(), name: name.into(), duration_days: days, calendar: None }
}

fn tie(p: &str, s: &str) -> FragmentTie {
    FragmentTie { predecessor: p.into(), successor: s.into(), tie_type: "FS".into(), lag_days: 0.0 }
}

#[test]
fn saved_time_impact_analyses_behave_the_same_locally_and_on_a_shared_project() {
    let temp = test_temp::TempDir::new();
    let path = case::write_updates(temp.path()).remove(0);
    let request = Request {
        name: None,
        update: Source::File { path },
        event: "Revised scope (RFI 1)".into(),
        notice_date: "2027-01-06".into(),
        fragment: Fragment { activities: vec![act("G1", "Extra work", 3.0)], ties: vec![tie("Q1", "G1"), tie("G1", "F")] },
        milestones: vec![],
        calendar: None,
        import_context: None,
    };
    let report = time_impact::run(&request, None).unwrap();
    let (local, server) = stores(&temp);
    let shared = server.store("ana");
    let mut outcomes = vec![];
    for store in [&local, &shared] {
        assert!(saved::list_in(store).unwrap().is_empty());
        let name = saved::save_in(store, &report, None).unwrap();
        assert_eq!(name, "Revised scope (RFI 1)");
        let rows = saved::list_in(store).unwrap();
        assert_eq!(rows.len(), 1);
        let (opened, revision) = saved::open_in(store, &name, None).unwrap();
        assert_eq!(opened.report.delay.unwrap().minutes, 960);
        assert!(revision.is_some(), "both stores give the revision read");
        outcomes.push((rows[0].name.clone(), rows[0].event.clone(), rows[0].delay_days, opened.notes.len(), opened.changed.len()));
        saved::delete_in(store, &name, revision).unwrap();
        assert!(saved::list_in(store).unwrap().is_empty());
        assert!(saved::delete_in(store, &name, revision).is_err(), "a saved analysis that is gone is refused");
    }
    assert_eq!(outcomes[0], outcomes[1], "the same list row and the same opened result in both places");
    // A save that builds on an out-of-date open is refused on a shared project.
    let name = saved::save_in(&shared, &report, None).unwrap();
    let (_, opened) = saved::open_in(&shared, &name, None).unwrap();
    saved::save_in(&server.store("bo"), &report, None).unwrap();
    let error = saved::save_in(&shared, &report, opened).unwrap_err();
    assert!(error.starts_with("Someone else changed this since you opened it"), "{error}");
    // The name is checked the same way in both places.
    assert!(saved::save_with_request_in(&shared, "   ", &request, &report, None, None).is_err());
}

#[test]
fn the_audit_text_names_what_was_recorded_changed_or_removed() {
    let put = |revision| sr::Write::Put { kind: Kind::Submission, name: "UP04".into(), revision, body: serde_json::json!({}), attachment: None };
    assert!(sr::audit_text(&put(1)).starts_with("Recorded the submission record \"UP04\""));
    assert!(sr::audit_text(&put(3)).contains("now revision 3"));
    assert!(sr::audit_text(&sr::Write::Delete { kind: Kind::TimeImpact, name: "A".into(), revision: 2 }).starts_with("Removed the saved analysis"));
}
