// Time Impact Analysis (r24-tia): the reference case is the first update of Window Analysis's invented project
// (test-support/window_analysis_case.rs; data date 2027-01-04 08:00). Activities P1 10 d and P2 10 d on CAL5 (Monday to
// Friday, 8 h), Q1 25 d on CAL7 (every day), finish milestone F on CAL7; logic P1 -> P2 -> F and Q1 -> F. Without the
// event: P2 finishes 2027-01-29 16:00, Q1 2027-01-28 16:00, F 2027-01-29 16:00 (the longest path is P1, P2, F; Q1 has
// about a day of float).
//
// Fragment A (uses part of a path's float): G1, 3 d on CAL5, after Q1 and before F. G1 starts Friday 2027-01-29 and ends
// Tuesday 2027-02-02 16:00, so F moves from 01-29 to 02-02: delay 2 working days (960 min), added 3, float used 1.
// Fragment B (does not reach the longest path): G2, 1 d, after P1 and before F. G2 runs 2027-01-18 and F still finishes
// 2027-01-29: delay 0, float used = added = 1.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod case { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs")); }
use sam_commands::time_impact::{self, report::*, saved};
use sam_commands::window_analysis::report::Source;

fn act(id: &str, name: &str, days: f64) -> FragmentActivity {
    FragmentActivity { id: id.into(), name: name.into(), duration_days: days, calendar: None }
}

fn tie(p: &str, s: &str) -> FragmentTie {
    FragmentTie { predecessor: p.into(), successor: s.into(), tie_type: "FS".into(), lag_days: 0.0 }
}

fn request(path: &str, fragment: Fragment) -> Request {
    Request {
        name: None,
        update: Source::File { path: path.into() },
        event: "Revised scope (RFI 1)".into(),
        notice_date: "2027-01-06".into(),
        fragment,
        milestones: vec![],
        calendar: None,
        import_context: None,
    }
}

fn first_update(dir: &std::path::Path) -> String {
    case::write_updates(dir).remove(0)
}

#[test]
fn a_fragment_that_uses_part_of_the_float_gives_the_known_delay_and_float_used() {
    let temp = test_temp::TempDir::new();
    let path = first_update(temp.path());
    let fragment = Fragment { activities: vec![act("G1", "Extra work", 3.0)], ties: vec![tie("Q1", "G1"), tie("G1", "F")] };
    let report = time_impact::run(&request(&path, fragment), None).unwrap();
    assert!(report.refusals.is_empty(), "{:?}", report.refusals);
    assert_eq!(report.finish_without.as_deref(), Some("2027-01-29 16:00"));
    assert_eq!(report.finish_with.as_deref(), Some("2027-02-02 16:00"));
    assert_eq!(report.delay.unwrap().minutes, 960);
    assert_eq!(report.delay.unwrap().days, 2.0);
    assert_eq!(report.added.days, 3.0);
    assert_eq!(report.float_used.unwrap().days, 1.0);
    let f = report.milestones.iter().find(|m| m.activity_id == "F").expect("the finish milestone is measured");
    assert_eq!(f.moved.unwrap().minutes, 960);
    assert_eq!(report.path_kind, PathKind::LongestPath);
    assert!(report.path.iter().any(|p| p.activity_id == "G1" && p.fragment));
}

#[test]
fn a_fragment_that_does_not_reach_the_longest_path_gives_no_delay_and_all_its_length_as_float_used() {
    let temp = test_temp::TempDir::new();
    let path = first_update(temp.path());
    let fragment = Fragment { activities: vec![act("G2", "Side work", 1.0)], ties: vec![tie("P1", "G2"), tie("G2", "F")] };
    let report = time_impact::run(&request(&path, fragment), None).unwrap();
    assert_eq!(report.delay.unwrap().minutes, 0);
    assert_eq!(report.added.days, 1.0);
    assert_eq!(report.float_used.unwrap().days, 1.0);
    assert_eq!(report.finish_without, report.finish_with);
    assert_eq!(report.path_kind, PathKind::DrivingChain);
    let ids: Vec<&str> = report.path.iter().map(|p| p.activity_id.as_str()).collect();
    assert_eq!(ids, vec!["P1", "G2", "F"]);
}

#[test]
fn refusals_are_plain_and_complete() {
    let temp = test_temp::TempDir::new();
    let path = first_update(temp.path());
    let mut invalid = request(&path, Fragment::default());
    invalid.event = "E\u{202e}".into();
    let message = time_impact::run(&invalid, None).unwrap().refusal_message();
    assert!(message.starts_with("The event name") && message.contains("U+202E"), "{message}");
    // An ID the update already has, a tie to an unknown activity, a loop inside the fragment, an empty fragment.
    let report = time_impact::run(&request(&path, Fragment { activities: vec![act("P1", "Again", 2.0)], ties: vec![tie("P1", "F")] }), None).unwrap();
    assert!(report.refusals.iter().any(|r| r.contains("P1 is already an activity in the update")), "{:?}", report.refusals);
    assert!(report.delay.is_none() && report.finish_with.is_none(), "a refused fragment is not calculated");
    let report = time_impact::run(&request(&path, Fragment { activities: vec![act("G1", "X", 2.0)], ties: vec![tie("ZZ", "G1")] }), None).unwrap();
    assert!(report.refusals.iter().any(|r| r.contains("ZZ") && r.contains("neither in the update")), "{:?}", report.refusals);
    let looped = Fragment { activities: vec![act("G1", "A", 1.0), act("G2", "B", 1.0)], ties: vec![tie("G1", "G2"), tie("G2", "G1")] };
    let report = time_impact::run(&request(&path, looped), None).unwrap();
    assert!(report.refusals.iter().any(|r| r.contains("loop") && r.contains("G1")), "{:?}", report.refusals);
    let report = time_impact::run(&request(&path, Fragment::default()), None).unwrap();
    assert!(report.refusals.iter().any(|r| r.contains("no new activities")), "{:?}", report.refusals);
    // A loop through the update's own logic is named by scheduling.
    let through = Fragment { activities: vec![act("G1", "A", 1.0)], ties: vec![tie("F", "G1"), tie("G1", "P1")] };
    let error = time_impact::run(&request(&path, through), None).unwrap_err();
    assert!(error.to_lowercase().contains("loop"), "{error}");
}

#[test]
fn the_update_file_is_never_changed() {
    let temp = test_temp::TempDir::new();
    let path = first_update(temp.path());
    let before = std::fs::read(&path).unwrap();
    let fragment = Fragment { activities: vec![act("G1", "Extra work", 3.0)], ties: vec![tie("Q1", "G1"), tie("G1", "F")] };
    time_impact::run(&request(&path, fragment), None).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before, "the update's bytes are unchanged");
}

#[test]
fn a_saved_analysis_names_a_changed_source_and_refuses_a_newer_version() {
    let temp = test_temp::TempDir::new();
    let path = first_update(temp.path());
    let req = request(&path, Fragment { activities: vec![act("G1", "Extra work", 3.0)], ties: vec![tie("Q1", "G1"), tie("G1", "F")] });
    let report = time_impact::run(&req, None).unwrap();
    let db = temp.path().join("work.db");
    sam_storage::Workspace::create(&db).unwrap();
    let store = sam_commands::shared_records::RecordStore::local(&db);
    saved::save_with_request_in(&store, "Revised scope (RFI 1)", &req, &report, None, None).unwrap();
    assert_eq!(saved::list_in(&store).unwrap().len(), 1);
    assert!(saved::open_in(&store, "Revised scope (RFI 1)", None).unwrap().0.changed.is_empty());
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.extend_from_slice(b"\n");
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(saved::open_in(&store, "Revised scope (RFI 1)", None).unwrap().0.changed.len(), 1);
    // A record saved by a newer SAM is refused in plain words and never overwritten.
    let ws = sam_storage::Workspace::open(&db).unwrap();
    let row = ws.record_read("", "time-impact", "Revised scope (RFI 1)").unwrap().unwrap();
    let newer = row.body.replace("\"version\":1", "\"version\":2");
    assert_ne!(newer, row.body, "the stored body carries its version");
    ws.record_change("", "time-impact", "Revised scope (RFI 1)", |_| {
        Ok(sam_storage::records::RecordDecision::Put(sam_storage::records::RecordNew { revision: row.revision + 1, updated_by: "t".into(), updated_at: "2027-01-01 00:00".into(), body: newer.clone(), attachment: None }))
    }).unwrap();
    assert!(saved::open_in(&store, "Revised scope (RFI 1)", None).unwrap_err().contains("newer"));
    assert!(saved::save_with_request_in(&store, "Revised scope (RFI 1)", &req, &report, None, None).is_err(), "a newer record is never overwritten");
    assert_eq!(ws.record_read("", "time-impact", "Revised scope (RFI 1)").unwrap().unwrap().body, newer);
}

#[test]
fn the_exports_carry_the_figures() {
    let temp = test_temp::TempDir::new();
    let path = first_update(temp.path());
    let fragment = Fragment { activities: vec![act("G1", "Extra work", 3.0)], ties: vec![tie("Q1", "G1"), tie("G1", "F")] };
    let report = time_impact::run(&request(&path, fragment), None).unwrap();
    let html = time_impact::export::to_html(&report);
    assert!(html.contains("+2 working days") && html.contains("Extra work"));
    assert!(time_impact::export::to_xlsx(&report).unwrap().starts_with(b"PK"));
    // 0.4 integration: the PDF goes through the report page writer (printed_pages::time_impact_pages).
    let pdf = temp.path().join("x.pdf");
    time_impact::export::write(&report, &pdf).unwrap();
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
}

// Round-3 H-C: the confusing edges of a fragment.
#[test]
fn a_repeated_tie_is_refused_once_with_its_count_and_a_fragment_without_ties_uses_no_float() {
    let temp = test_temp::TempDir::new();
    let path = first_update(temp.path());
    let ties = vec![tie("P1", "G1"); 50];
    let report = time_impact::run(&request(&path, Fragment { activities: vec![act("G1", "Side", 1.0)], ties }), None).unwrap();
    let repeated: Vec<&String> = report.refusals.iter().filter(|r| r.contains("P1 is tied to G1")).collect();
    assert_eq!(repeated.len(), 1, "{:?}", report.refusals);
    assert!(repeated[0].contains("50 times"), "{}", repeated[0]);
    let report = time_impact::run(&request(&path, Fragment { activities: vec![act("G1", "Alone", 5.0)], ties: vec![] }), None).unwrap();
    assert!(report.float_used.is_none(), "nothing joins a fragment with no ties to the schedule");
}

#[test]
fn a_calendar_is_taken_by_id_or_name_and_a_refusal_lists_the_choices() {
    let temp = test_temp::TempDir::new();
    let path = first_update(temp.path());
    let fragment = || Fragment { activities: vec![act("G1", "Extra work", 3.0)], ties: vec![tie("Q1", "G1"), tie("G1", "F")] };
    let mut asked = request(&path, fragment());
    asked.calendar = Some("cal5".into());
    let report = time_impact::run(&asked, None).unwrap();
    assert!(report.refusals.is_empty(), "{:?}", report.refusals);
    assert!(report.settings.calendar.id.ends_with("CAL5"), "{}", report.settings.calendar.id);
    asked.calendar = Some("NOPE".into());
    let report = time_impact::run(&asked, None).unwrap();
    assert!(report.refusals.iter().any(|r| r.contains("NOPE") && r.contains("CAL5") && r.contains("CAL7")), "{:?}", report.refusals);
}

// Round-4 J-C: a tie into finished work. In the third update P1 is complete. G1 (1 day) starts with Q1 and is tied before P1;
// P1's dates are fixed, so the tie pushes nothing: the finish does not move, the tie is left out and the note says so
//.
#[test]
fn a_tie_into_finished_work_is_left_out_and_does_not_move_the_finish() {
    let temp = test_temp::TempDir::new();
    let path = case::write_updates(temp.path()).remove(2);
    let into_finished = FragmentTie { predecessor: "Q1".into(), successor: "G1".into(), tie_type: "SS".into(), lag_days: 0.0 };
    let fragment = Fragment { activities: vec![act("G1", "Side work", 1.0)], ties: vec![into_finished, tie("G1", "P1")] };
    let report = time_impact::run(&request(&path, fragment), None).unwrap();
    assert!(report.refusals.is_empty(), "{:?}", report.refusals);
    assert_eq!(report.finish_with, report.finish_without);
    assert_eq!(report.delay.unwrap().minutes, 0);
    assert_eq!(report.ties.len(), 2, "both ties stay listed as entered");
    assert!(report.notes.iter().any(|n| n.contains("G1 to P1 was left out") && n.contains("already finished")), "{:?}", report.notes);
}
