// Window Analysis (r20-wa): the reference case of four synthetic updates (test-support/window_analysis_case.rs, its numbers
// derived by hand in that file's header) and the checks that an analysis never writes into an update, that two updates
// once at the end of the build by the lead.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod case { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs")); }
use sam_commands::window_analysis::{self, Request, UpdateRequest, report::*};

fn request(paths: &[String]) -> Request {
    Request::new(paths.iter().map(|p| UpdateRequest::file(p)).collect())
}

fn minutes(a: &Option<Amount>) -> i64 {
    a.as_ref().expect("an amount").minutes
}

#[test]
fn the_reference_case_splits_each_window_exactly_as_built() {
    let temp = test_temp::TempDir::new();
    let paths = case::write_updates(temp.path());
    let report = window_analysis::run_plain(&request(&paths), None).unwrap();
    assert_eq!(report.updates.len(), 4);
    assert_eq!(report.windows.len(), 3);
    let w = &report.windows;
    // W1: UP1 to UP2, working days on CAL5: P1 fell 2 days behind. All progress.
    assert_eq!((minutes(&w[0].movement), minutes(&w[0].progress_effect), minutes(&w[0].revision_effect)), (960, 960, 0));
    assert_eq!(w[0].movement.as_ref().unwrap().calendar_days, 4);
    // W2: Q1 fell behind and took over the driving path (the Saturday finish counts as the Friday's end on CAL5).
    assert_eq!((minutes(&w[1].movement), minutes(&w[1].progress_effect), minutes(&w[1].revision_effect)), (1440, 1440, 0));
    assert!(w[1].path_moved, "the driving path moved from P1, P2 to Q1");
    assert_eq!(w[1].driving_activity.as_ref().map(|d| d.id.as_str()), Some("Q1"));
    assert!(!w[0].path_moved);
    // W3: a window that gains time: progress -2 days, the lag revision on the driving link +1 day.
    assert_eq!((minutes(&w[2].movement), minutes(&w[2].progress_effect), minutes(&w[2].revision_effect)), (-480, -960, 480));
    assert_eq!(w[2].direction, Direction::Earlier);
    assert!(w[2].revisions.iter().any(|r| r.kind == RevisionKind::Lag && r.on_path), "the lag is a revision on the driving path");
    assert!(w[2].revisions.iter().any(|r| r.kind == RevisionKind::Calendar), "the holiday removed from CAL5 is a revision");
    // The two effects add up to the movement in every window, exactly.
    for window in w {
        assert_eq!(window.split_adds_up, Some(true), "{}", window.id);
        assert_eq!(minutes(&window.movement), minutes(&window.progress_effect) + minutes(&window.revision_effect), "{}", window.id);
        assert!(window.problems.is_empty(), "{}: {:?}", window.id, window.problems);
    }
    // Cumulative movement and the summary.
    assert_eq!(minutes(&w[2].cumulative), 1920);
    assert_eq!(minutes(&report.summary.total_movement), 1920);
    assert_eq!(report.summary.path_moved_in, vec!["W2".to_owned()]);
    // Every update states its source and fingerprint.
    for (row, (_, bytes)) in report.updates.iter().zip(case::updates()) {
        assert_eq!(row.source_sha256, sam_domain::sha256(&bytes));
    }
}

#[test]
fn calendar_days_count_the_same_windows_in_elapsed_days() {
    let temp = test_temp::TempDir::new();
    let paths = case::write_updates(temp.path());
    let mut request = request(&paths);
    request.settings.unit = Unit::CalendarDays;
    let report = window_analysis::run_plain(&request, None).unwrap();
    // 2027-01-29 16:00 to 02-02 16:00 is 4 elapsed days; 02-02 to 02-06 is 4; 02-06 to 02-04 is -2.
    assert_eq!(report.windows[0].movement.as_ref().unwrap().minutes, 4 * 24 * 60);
    assert_eq!(report.windows[1].movement.as_ref().unwrap().minutes, 4 * 24 * 60);
    assert_eq!(report.windows[2].movement.as_ref().unwrap().minutes, -2 * 24 * 60);
}

#[test]
fn an_analysis_never_changes_the_update_files() {
    let temp = test_temp::TempDir::new();
    let paths = case::write_updates(temp.path());
    let before: Vec<Vec<u8>> = paths.iter().map(|p| std::fs::read(p).unwrap()).collect();
    let report = window_analysis::run_plain(&request(&paths), None).unwrap();
    let out = temp.path().join("report.html");
    window_analysis::export::write(&report, &out).unwrap();
    window_analysis::export::write(&report, &temp.path().join("report.xlsx")).unwrap();
    window_analysis::export::write(&report, &temp.path().join("report.json")).unwrap();
    for (path, bytes) in paths.iter().zip(before) {
        assert_eq!(std::fs::read(path).unwrap(), bytes, "{path} is unchanged");
    }
    let names: Vec<String> = std::fs::read_dir(temp.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names.len(), 4 + 3, "only the three exports were added: {names:?}");
    assert!(std::fs::read_to_string(out).unwrap().contains("<svg"), "the HTML page draws its step chart");
    // An export never overwrites.
    assert!(window_analysis::export::write(&report, &temp.path().join("report.json")).is_err());
}

#[test]
fn two_updates_at_one_data_date_are_refused_in_plain_words() {
    let temp = test_temp::TempDir::new();
    let mut paths = case::write_updates(temp.path());
    let copy = temp.path().join("WAREF-UP3 copy.xer");
    std::fs::copy(&paths[2], &copy).unwrap();
    paths.push(copy.display().to_string());
    let error = window_analysis::run_plain(&request(&paths), None).unwrap_err();
    assert!(error.contains("same data date"), "{error}");
    // The wizard's page 1 lists every file with its own refusal and never fails the whole list.
    let refs: Vec<window_analysis::UpdateRef> = paths.iter().map(|p| window_analysis::UpdateRef { source: Source::File { path: p.clone() }, label: None }).chain([window_analysis::UpdateRef { source: Source::File { path: temp.path().join("missing.xer").display().to_string() }, label: None }]).collect();
    let read = window_analysis::read_updates(&refs, None);
    assert_eq!(read.len(), 6);
    assert!(read[4].refusal.as_deref().unwrap_or("").contains("same data date"));
    assert!(read[5].refusal.as_deref().unwrap_or("").contains("cannot be read"));
    assert!(read[0].row.is_some() && read[0].refusal.is_none());
}

#[test]
fn an_update_left_out_needs_a_reason_and_is_still_listed() {
    let temp = test_temp::TempDir::new();
    let paths = case::write_updates(temp.path());
    let mut request = request(&paths);
    request.updates[1].included = false;
    assert!(window_analysis::run_plain(&request, None).unwrap_err().contains("needs a reason"));
    request.updates[1].left_out_reason = Some("Corrupt status update".into());
    let report = window_analysis::run_plain(&request, None).unwrap();
    assert_eq!(report.updates.len(), 4);
    assert!(!report.updates[1].included);
    assert_eq!(report.windows.len(), 2);
    assert_eq!((report.windows[0].from_update.as_str(), report.windows[0].to_update.as_str()), ("WAREF-UP1", "WAREF-UP3"));
}

#[test]
fn a_saved_analysis_names_a_source_that_changed() {
    let temp = test_temp::TempDir::new();
    let paths = case::write_updates(temp.path());
    let request = request(&paths);
    let report = window_analysis::run_plain(&request, None).unwrap();
    let db = temp.path().join("work.db");
    sam_storage::Workspace::create(&db).unwrap();
    let store = sam_commands::shared_records::RecordStore::local(&db);
    let name = window_analysis::saved::save_in(&store, "WAREF monthly", &request, Some(&report)).unwrap();
    assert_eq!(window_analysis::saved::list_in(&store).unwrap().len(), 1);
    let (_, _, changed) = window_analysis::saved::load_in(&store, &name, None).unwrap();
    assert!(changed.is_empty());
    std::fs::write(&paths[0], b"changed").unwrap();
    let (_, _, changed) = window_analysis::saved::load_in(&store, &name, None).unwrap();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].label, "WAREF-UP1");
    let copy = window_analysis::saved::copy_in(&store, &name).unwrap();
    window_analysis::saved::set_notes_in(&store, &copy, &[("W2".into(), AnalystNote { code: "C-1".into(), text: "Dredger breakdown".into() })]).unwrap();
    let (request, report, _) = window_analysis::saved::load_in(&store, &copy, None).unwrap();
    assert_eq!(request.notes.len(), 1);
    assert_eq!(report.unwrap().windows[1].note.as_ref().map(|n| n.code.as_str()), Some("C-1"));
    window_analysis::saved::delete_in(&store, &copy).unwrap();
    assert_eq!(window_analysis::saved::list_in(&store).unwrap().len(), 1);
    assert!(!temp.path().join("window-analyses").exists(), "nothing is kept in a folder beside the workspace");
}

// Round-3 H-C: a calendar is taken by ID or name and a refusal lists the choices; a date that is no date is said to be one.
#[test]
fn a_calendar_by_name_is_found_a_missing_one_lists_the_choices_and_a_bad_window_end_is_no_date() {
    let temp = test_temp::TempDir::new();
    let paths = case::write_updates(temp.path());
    let mut asked = request(&paths);
    asked.settings.calendar = Some("cal5".into());
    window_analysis::run_plain(&asked, None).expect("cal5 is the calendar CAL5");
    asked.settings.calendar = Some("NOPE".into());
    let error = window_analysis::run_plain(&asked, None).unwrap_err();
    assert!(error.contains("NOPE") && error.contains("CAL5") && error.contains("CAL7"), "{error}");
    let mut asked = request(&paths);
    asked.settings.windows = "chosen".into();
    asked.settings.window_ends = vec!["2027-02-30".into()];
    let error = window_analysis::run_plain(&asked, None).unwrap_err();
    assert!(error.contains("2027-02-30") && error.contains("is not a date"), "{error}");
}
