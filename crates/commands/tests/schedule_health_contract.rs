//! Schedule Health (r24-health): the real risks, on a small invented project whose answers are known by hand.
//! Written for the end-of-build testing; not run when written.
//!
//! The project (Monday 2027-01-04 08:00 data date, 8-hour days): A1 Mobilise, A2 Dig, A3 Pour and A4 Finish, 5 working days
//! each, linked finish to start with no lag, and B1 Side (1 day) linked from A1 with a 1 day lag. So 4 relationships,
//! one with a positive lag (check 3: 1 of 4); A4 and B1 have no successor (check 1: 2 of 5); the chain is the longest
//! path and is 20 working days long.
use sam_commands::schedule_health::{self, export, marks, report::*};
use sam_commands::{Command, Session, new_document};

fn project(must_finish_by: Option<&str>) -> Session {
    let mut doc = new_document("SH", "Health test", "2027-01-04 08:00").unwrap();
    doc.input.project.must_finish_by = must_finish_by.map(str::to_owned);
    let mut s = Session::new(doc).unwrap();
    for (id, name, hours) in [("A1", "Mobilise", 40), ("A2", "Dig", 40), ("A3", "Pour", 40), ("A4", "Finish", 40), ("B1", "Side", 8)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    for (p, q, lag) in [("A1", "A2", 0), ("A2", "A3", 0), ("A3", "A4", 0), ("A1", "B1", 8)] {
        s.execute(Command::AddRelationship { predecessor: p.into(), successor: q.into(), relationship_type: "FS".into(), lag_hours: lag }).unwrap();
    }
    s.schedule().unwrap();
    s
}

fn check(report: &Report, number: u32) -> &Check {
    report.checks.iter().find(|c| c.number == number).unwrap()
}

fn temp_workspace(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-health-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("work.db");
    sam_storage::Workspace::create(&db).unwrap();
    db
}

#[test]
fn the_twelve_shared_checks_equal_check_schedules_rows() {
    let s = project(None);
    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    assert_eq!(report.checks.len(), 14);
    let mut settings = sam_domain::check_schedule::Settings::default();
    settings.enabled = [true; 14];
    let rows = sam_commands::check_schedule_report(s.state(), &settings).unwrap();
    for (number, id) in [(1, "logic"), (2, "negative_lags"), (3, "lags"), (4, "relationship_types"), (5, "hard_constraints"), (6, "large_float"), (7, "negative_float"), (8, "large_durations"), (9, "invalid_progress"), (10, "resource_cost"), (11, "late_activities")] {
        let row = rows.iter().find(|r| r.id == id).unwrap();
        let c = check(&report, number);
        match c.state {
            // Without a baseline, 11 (like 14) is not counted whatever Check Schedule's row says (it compares the project
            // with itself there); the reason says a baseline is needed.
            State::NotCounted if number == 11 => assert!(c.not_counted_reason.as_deref().is_some_and(|r| r.contains("baseline")), "check 11 needs a baseline"),
            // Nobody loaded this schedule with resources: The standard does not fail it for that (Check Schedule does).
            State::NotCounted if number == 10 => assert_eq!(c.not_counted_reason.as_deref(), Some("the schedule carries no resources or costs")),
            State::NotCounted => assert!(row.passes.is_none() || row.total == 0, "check {number}"),
            _ => {
                assert_eq!(c.counted, Some(row.count as u64), "check {number} counted");
                assert_eq!(c.total, Some(row.total as u64), "check {number} total");
                assert_eq!(c.state == State::Pass, row.passes == Some(true), "check {number} result");
            }
        }
    }
    // Known by hand: 1 of 4 relationships has a positive lag; 3 of 5 unfinished activities miss logic: A1 has no
    // predecessor, A4 and B1 no successor (the first hand count missed A1; corrected at the end-of-build run, 2 Dec).
    assert_eq!((check(&report, 3).counted, check(&report, 3).total), (Some(1), Some(4)));
    assert_eq!(check(&report, 3).state, State::Fail);
    assert_eq!(check(&report, 3).relationships.len(), 1);
    assert_eq!((check(&report, 1).counted, check(&report, 1).total), (Some(3), Some(5)));
    assert_eq!(check(&report, 4).counted, Some(4));
    // No baseline: the baseline execution index is not counted, with its reason, never a silent pass or fail.
    assert_eq!(check(&report, 14).state, State::NotCounted);
    assert_eq!(check(&report, 14).not_counted_reason.as_deref(), Some("needs a baseline"));
    assert!(report.fix_first.numbers.windows(2).all(|w| {
        let pos = |n: &u32| FIX_FIRST_ORDER.iter().position(|x| x == n).unwrap();
        pos(&w[0]) < pos(&w[1])
    }));
}

#[test]
fn the_critical_path_test_passes_on_an_unbroken_path() {
    let s = project(None);
    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    let t = &report.critical_path_test;
    assert_eq!(t.tested.as_ref().unwrap().id, "A1");
    assert!(t.passed, "{}", t.explanation);
    assert_eq!(t.finish_moved_days, Some(600.0));
    assert_eq!(check(&report, 12).state, State::Pass);
}

#[test]
fn the_critical_path_test_breaks_at_a_mandatory_finish_and_says_why() {
    let mut s = project(None);
    let a3 = s.state().calculation.as_ref().unwrap().activities.iter().find(|a| a.key.activity == "A3").unwrap().values["early_end_date"].clone();
    s.execute(Command::MandatoryFinish { id: "A3".into(), date: Some(a3) }).unwrap();
    s.schedule().unwrap();
    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    let t = &report.critical_path_test;
    assert!(!t.passed);
    // By hand: A1 +600 days ends on day 605, A2 on day 610; A3's Mandatory Finish holds it (and A4 after it) at day 15
    // and 20, B1 ends on day 607. The project finish (the latest early finish) moves from day 20 to A2's day 610: 590
    // of the 600 days (the first hand answer, 0, forgot that work before the break still finishes late).
    assert_eq!(t.finish_moved_days, Some(590.0));
    assert_eq!(t.break_activity.as_ref().unwrap().id, "A3");
    assert_eq!(t.cause, Some(BreakCause::Constraint));
    assert!(t.explanation.contains("Mandatory Finish"));
    assert_eq!(t.rows.last().unwrap().id, "A3");
    assert!(t.rows.last().unwrap().is_break);
    assert_eq!(check(&report, 12).state, State::Fail);
    assert_eq!(report.fix_first.numbers.first(), Some(&12));
}

#[test]
fn a_milestone_held_by_its_mandatory_finish_breaks_the_path_from_the_work_before_it() {
    // A1 -> A2 -> M (a finish milestone held by a Mandatory Finish on its own date) -> A4. The longest path begins at M,
    // so the work before it is off the path; the test starts upstream at A1 and breaks at M.
    let mut doc = new_document("SHM", "Held milestone", "2027-01-04 08:00").unwrap();
    doc.input.project.must_finish_by = None;
    let mut s = Session::new(doc).unwrap();
    for (id, name, hours) in [("A1", "Mobilise", 40), ("A2", "Dig", 40), ("A4", "Finish", 40)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    s.execute(Command::UpsertTypedActivity { previous_id: None, id: "M".into(), name: "Structure complete".into(), wbs: "ROOT".into(), duration_hours: 0, activity_type: "finish_milestone".into() }).unwrap();
    for (p, q) in [("A1", "A2"), ("A2", "M"), ("M", "A4")] {
        s.execute(Command::AddRelationship { predecessor: p.into(), successor: q.into(), relationship_type: "FS".into(), lag_hours: 0 }).unwrap();
    }
    s.schedule().unwrap();
    let m = s.state().calculation.as_ref().unwrap().activities.iter().find(|a| a.key.activity == "M").unwrap().values["early_end_date"].clone();
    s.execute(Command::MandatoryFinish { id: "M".into(), date: Some(m) }).unwrap();
    s.schedule().unwrap();
    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    let t = &report.critical_path_test;
    assert_eq!(t.tested.as_ref().unwrap().id, "A1", "{}", t.explanation);
    assert!(!t.passed, "{}", t.explanation);
    assert_eq!(t.break_activity.as_ref().unwrap().id, "M");
    assert_eq!(t.cause, Some(BreakCause::Constraint));
    assert!(t.explanation.contains("leading into M"), "{}", t.explanation);
}

#[test]
fn the_index_is_right_on_a_hand_checked_case_and_not_counted_without_a_target() {
    // The chain is 20 working days from the data date to its finish (Fri 2027-01-29 17:00).
    let s = project(Some("2027-02-05 17:00"));
    let i = schedule_health::run_state(s.state(), None, &[]).unwrap().critical_path_length_index;
    assert_eq!(i.path_length_days, Some(20.0));
    assert_eq!(i.float_days, Some(5.0));
    assert_eq!(i.index, Some(1.25));
    assert_eq!(i.index_text, "1.25");
    assert_eq!(i.sum_text, "(20 + 5) / 20");
    assert_eq!(i.passed, Some(true));
    let s = project(Some("2027-01-22 17:00"));
    let i = schedule_health::run_state(s.state(), None, &[]).unwrap().critical_path_length_index;
    assert_eq!(i.index, Some(0.75));
    assert_eq!(i.passed, Some(false));
    let s = project(None);
    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    assert_eq!(report.critical_path_length_index.not_counted_reason.as_deref(), Some("no finish target"));
    assert_eq!(check(&report, 13).state, State::NotCounted);
}

#[test]
fn a_run_does_not_change_the_project() {
    let s = project(None);
    let before = serde_json::to_string(s.state()).unwrap();
    schedule_health::run_state(s.state(), None, &[]).unwrap();
    assert_eq!(serde_json::to_string(s.state()).unwrap(), before);
}

#[test]
fn marks_survive_save_and_reload_and_a_newer_file_is_refused() {
    let s = project(None);
    let db = temp_workspace("marks");
    let subject = MarkSubject::Relationship { predecessor: "A1".into(), successor: "B1".into(), relationship_type: "FS".into() };
    // Check 1 (Logic) lists activities, so a relationship mark there is refused (checks 2, 3 and 4 list relationships).
    assert!(marks::mark(&db, "SH", 1, subject.clone(), "x").is_err(), "a relationship mark on an activity check is refused");
    assert!(marks::mark(&db, "SH", 3, subject.clone(), "   ").is_err(), "a reason is required");
    marks::mark(&db, "SH", 3, subject.clone(), "The supplier's lead time.").unwrap();
    let loaded = marks::load(&db, "SH").unwrap();
    assert_eq!(loaded.len(), 1);
    let report = schedule_health::run_state(s.state(), None, &loaded).unwrap();
    // Still counted, and shown as deliberate with the reason.
    assert_eq!(check(&report, 3).counted, Some(1));
    assert_eq!(check(&report, 3).relationships[0].deliberate.as_ref().unwrap().reason, "The supplier's lead time.");
    assert_eq!(report.deliberate[0].status, MarkStatus::Counted);
    // A mark whose item no longer fails is listed as such: A2 has a predecessor and a successor, so it does not fail
    // Logic (A1 does: it has no predecessor; the first version marked A1).
    let gone = marks::mark(&db, "SH", 1, MarkSubject::Activity { activity: "A2".into() }, "Start of the job").is_ok();
    assert!(gone);
    let report = schedule_health::run_state(s.state(), None, &marks::load(&db, "SH").unwrap()).unwrap();
    assert!(report.deliberate.iter().any(|d| d.status == MarkStatus::NoLongerFailing));
    marks::unmark(&db, "SH", 1, &MarkSubject::Activity { activity: "A2".into() }).unwrap();
    marks::unmark(&db, "SH", 3, &subject).unwrap();
    assert!(marks::load(&db, "SH").unwrap().is_empty());
    // A marks record from a newer SAM is refused in plain words and left as it is.
    let newer = r#"{"version":2,"project":"SH","marks":[]}"#;
    sam_storage::Workspace::open(&db).unwrap().record_change("SH", "health-marks", "marks", |_| {
        Ok(sam_storage::records::RecordDecision::Put(sam_storage::records::RecordNew { revision: 1, updated_by: "t".into(), updated_at: "2027-01-01 00:00".into(), body: newer.into(), attachment: None }))
    }).unwrap();
    let error = marks::mark(&db, "SH", 3, subject, "again").unwrap_err();
    assert!(error.contains("newer"), "{error}");
    assert_eq!(sam_storage::Workspace::open(&db).unwrap().record_read("SH", "health-marks", "marks").unwrap().unwrap().body, newer);
    assert!(!db.parent().unwrap().join("schedule-health").exists(), "nothing is kept in a folder beside the workspace");
}

#[test]
fn the_exports_carry_the_report() {
    let s = project(None);
    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    let json = export::to_json(&report, &Contents::default()).unwrap();
    let back: Report = serde_json::from_slice(&json).unwrap();
    assert_eq!(back, report);
    let html = export::to_html(&report, &Contents::default());
    assert!(html.contains(&report.summary.line));
    let none = Contents { items: false, how_to_fix: false, review_and_deliberate: false };
    let trimmed = export::apply_contents(&report, &none);
    assert!(trimmed.checks.iter().all(|c| c.activities.is_empty() && c.relationships.is_empty()));
    assert!(export::to_xlsx(&report, &Contents::default()).unwrap().starts_with(b"PK"));
    let path = std::env::temp_dir().join(format!("sam-health-{}.pdf", std::process::id()));
    // 0.4 integration: the PDF goes through the report page writer (printed_pages::health_pages).
    export::write(&report, ExportFormat::Pdf, Contents::default(), &path).unwrap();
    assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF"));
    let _ = std::fs::remove_file(&path);
}

/// Run 8 fix F-E: on a progressed project, Schedule Health's checks 2 to 9 have Check Schedule's own counts and here its
/// results (10: nobody loaded this schedule, SCHEDULE-HEALTH.md); check 1 Logic is Check Schedule's minus the project's one finish milestone with no successor (SCHEDULE-HEALTH.md).
#[test]
fn a_progressed_project_gives_the_same_counts_in_health_and_check_schedule() {
    let mut s = Session::new(new_document("SHP", "Progressed", "2027-01-05 08:00").unwrap()).unwrap();
    for (id, name, hours) in [("A1", "Mobilise", 8), ("A2", "Dig", 40)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: name.into(), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    s.execute(Command::UpsertTypedActivity {
        previous_id: None,
        id: "M9".into(),
        name: "Finish".into(),
        wbs: "ROOT".into(),
        duration_hours: 0,
        activity_type: "finish_milestone".into(),
    })
.unwrap();
    for (p, q) in [("A1", "A2"), ("A2", "M9")] {
        s.execute(Command::AddRelationship { predecessor: p.into(), successor: q.into(), relationship_type: "FS".into(), lag_hours: 0 }).unwrap();
    }
    let mut doc = s.document().clone();
    let a1 = doc.input.activities.iter_mut().find(|a| a.id == "A1").unwrap();
    a1.status = "completed".into();
    a1.actual_start = Some("2027-01-04 08:00".into());
    a1.actual_finish = Some("2027-01-04 17:00".into());
    a1.remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
    let mut s = Session::new(doc).unwrap();
    s.schedule().unwrap();

    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    let mut settings = sam_domain::check_schedule::Settings::default();
    settings.enabled = [true; 14];
    let rows = sam_commands::check_schedule_report(s.state(), &settings).unwrap();
    let logic = rows.iter().find(|r| r.id == "logic").unwrap();
    // A2 and M9 are the two unfinished activities: Check Schedule counts M9 (no successor), Health leaves the finish out.
    assert_eq!((logic.count, logic.total), (1, 2), "Check Schedule counts the finish milestone");
    assert_eq!(logic.failing_activities.iter().map(String::as_str).collect::<Vec<_>>(), vec!["M9"]);
    assert_eq!((check(&report, 1).counted, check(&report, 1).total), (Some(0), Some(2)), "Health leaves out the project's finish");
    for (number, id) in [(2, "negative_lags"), (3, "lags"), (4, "relationship_types"), (5, "hard_constraints"), (6, "large_float"), (7, "negative_float"), (8, "large_durations"), (9, "invalid_progress")] {
        let row = rows.iter().find(|r| r.id == id).unwrap();
        let c = check(&report, number);
        assert_eq!(c.counted, Some(row.count as u64), "check {number} counted");
        assert_eq!(c.total, Some(row.total as u64), "check {number} total");
        assert_eq!(c.state == State::Pass, row.passes == Some(true), "check {number} result");
    }
}

/// `n` activities of five days in one finish to start chain, scheduled.
fn chain(n: usize) -> Session {
    let mut s = Session::new(new_document("ST", "Standard", "2027-01-04 08:00").unwrap()).unwrap();
    for i in 0..n {
        s.execute(Command::UpsertActivity { previous_id: None, id: format!("C{i:03}"), name: format!("Work {i}"), wbs: "ROOT".into(), duration_hours: 40 }).unwrap();
    }
    for i in 1..n {
        s.execute(Command::AddRelationship { predecessor: format!("C{:03}", i - 1), successor: format!("C{i:03}"), relationship_type: "FS".into(), lag_hours: 0 }).unwrap();
    }
    s.schedule().unwrap();
    s
}

/// The limits of the published 14-point standard (DCMA-EA PAM 200.1, July 2012, section 4): "should not exceed 5%" passes at
/// exactly 5%, leads, negative float and invalid dates have to be none, and a "no later than" date is a hard constraint.
#[test]
fn targets_left_alone_are_the_published_standards() {
    let mut s = chain(20);
    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    let said: Vec<&str> = report.checks.iter().map(|c| c.target_text.as_str()).collect();
    assert_eq!(said, ["5% or less", "none allowed", "5% or less", "90% or more", "5% or less", "5% or less", "none allowed", "5% or less", "none allowed", "none allowed", "5% or less", "all 600", "0.95 or more", "0.95 or more"]);
    assert!(report.settings.source.eq_ignore_ascii_case("the published 14-point standard"), "{}", report.settings.source);
    // One of 20 held by Finish On or Before is 5%: it is counted, and it passes. Two are 10% and fail.
    s.execute(Command::FinishOnOrBefore { id: "C005".into(), date: Some("2027-06-01 17:00".into()) }).unwrap();
    s.schedule().unwrap();
    let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
    let hard = check(&report, 5);
    assert_eq!((hard.counted, hard.total, hard.state), (Some(1), Some(20), State::Pass));
    assert!(hard.activities[0].value.starts_with("Finish On or Before"), "{}", hard.activities[0].value);
    s.execute(Command::FinishOnOrBefore { id: "C006".into(), date: Some("2027-06-01 17:00".into()) }).unwrap();
    s.schedule().unwrap();
    assert_eq!(check(&schedule_health::run_state(s.state(), None, &[]).unwrap(), 5).state, State::Fail);
    // One lead in a chain of 200 is 0.5%: Check Schedule's "under 1%" passes it, the standard does not.
    let mut long = chain(201);
    long.execute(Command::AddRelationship { predecessor: "C000".into(), successor: "C002".into(), relationship_type: "FS".into(), lag_hours: -8 }).unwrap();
    long.schedule().unwrap();
    let leads = schedule_health::run_state(long.state(), None, &[]).unwrap();
    assert_eq!((check(&leads, 2).counted, check(&leads, 2).total, check(&leads, 2).state), (Some(1), Some(201), State::Fail));
}

/// A target the planner changed in Check Schedule Parameters is the one used, in Check Schedule's words; the others stay the standard's.
#[test]
fn a_target_the_planner_changed_is_kept() {
    let mut s = chain(20);
    s.execute(Command::FinishOnOrBefore { id: "C005".into(), date: Some("2027-06-01 17:00".into()) }).unwrap();
    s.schedule().unwrap();
    let mut settings = sam_domain::check_schedule::Settings::default();
    settings.targets[5] = "3".into();
    settings.targets[2] = "0".into();
    let report = schedule_health::run_state(s.state(), Some(&settings), &[]).unwrap();
    assert_eq!((check(&report, 5).target_text.as_str(), check(&report, 5).state), ("under 3%", State::Fail));
    // None allowed and none there passes.
    assert_eq!((check(&report, 3).target_text.as_str(), check(&report, 3).state), ("none allowed", State::Pass));
    assert_eq!(check(&report, 6).target_text, "5% or less");
    assert_eq!(report.settings.source, "Check Schedule Parameters");
}
