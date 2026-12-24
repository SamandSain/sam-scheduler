//! Schedule Reports: the variance sign (negative = later than the baseline) and order (largest finish slip first), the
//! look-ahead period filter, the report with no baseline, and the JSON round trip. Invented project; run at the end.
use sam_commands::schedule_reports::{Options, Period, Report, ReportKind, build, pages};
use sam_commands::{Session, new_document};
use sam_domain::baselines::BaselineSlot;
use serde_json::json;

fn exec(s: &mut Session, v: serde_json::Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

fn activity(s: &mut Session, id: &str, hours: u32) {
    let old = s.document().input.activities.iter().any(|a| a.id == id).then_some(id);
    exec(s, json!({"command":"upsert_activity","previous_id":old,"id":id,"name":format!("Work {id}"),"wbs":"ROOT","duration_hours":hours}));
}

fn link(s: &mut Session, a: &str, b: &str) {
    exec(s, json!({"command":"add_relationship","predecessor":a,"successor":b,"relationship_type":"FS","lag_hours":0}));
}

/// A to B to C, and A to D, on 8-hour days from Monday 3 May 2027; the baseline is taken, then B is 5 days longer and D
/// 2 days shorter.
fn project(baseline: bool) -> Session {
    let mut s = Session::new(new_document("INV", "Invented", "2027-05-03 08:00").unwrap()).unwrap();
    activity(&mut s, "A", 8);
    activity(&mut s, "B", 16);
    activity(&mut s, "C", 8);
    activity(&mut s, "D", 24);
    link(&mut s, "A", "B");
    link(&mut s, "B", "C");
    link(&mut s, "A", "D");
    s.schedule().unwrap();
    if baseline {
        // A baseline is captured from a saved project (Session::capture_baseline refuses uncommitted changes).
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!("sam-reports-{}-{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut w = sam_storage::Workspace::create(&path).unwrap();
        s.save(&mut w).unwrap();
        let id = s.capture_baseline("UP00").unwrap();
        s.assign_baseline(BaselineSlot::Project, Some(&id)).unwrap();
        s.save(&mut w).unwrap();
    }
    activity(&mut s, "B", 56);
    activity(&mut s, "D", 8);
    s.schedule().unwrap();
    s
}

fn variance(s: &Session) -> sam_commands::schedule_reports::variance::VarianceReport {
    match build(s.state(), None, &Options::new(ReportKind::BaselineVariance)).unwrap() {
        Report::BaselineVariance(r) => r,
        _ => panic!("not a variance report"),
    }
}

#[test]
fn variance_is_negative_when_later_and_the_largest_finish_slip_comes_first() {
    let r = variance(&project(true));
    let ids: Vec<&str> = r.rows.iter().map(|x| x.activity_id.as_str()).collect();
    assert_eq!(ids, ["C", "B", "A", "D"]);
    let by = |id: &str| r.rows.iter().find(|x| x.activity_id == id).unwrap();
    assert_eq!(by("B").finish_variance_days, -5.0);
    assert_eq!(by("C").finish_variance_days, -5.0);
    assert_eq!(by("C").start_variance_days, -5.0);
    assert_eq!(by("B").start_variance_days, 0.0);
    assert_eq!(by("A").finish_variance_days, 0.0);
    assert_eq!(by("D").finish_variance_days, 2.0);
    assert_eq!(r.figures.unwrap().finish_variance_days, -5.0);
}

/// The baseline is 56 working hours over 4 days: A 8 on Monday, B 16 and D 24 from Tuesday, C 8 on Thursday. On Wednesday morning, after 2
/// days, only A is done: the baseline had planned that after 1 day, so SPI(t) is 0.5 and 4 days become 8 (Wednesday 12 May).
#[test]
fn earned_schedule_is_the_time_the_baseline_needed_for_the_work_done() {
    let mut s = project(true);
    assert!(variance(&s).figures.unwrap().earned_schedule.is_none(), "nothing is done yet");
    let progress = |s: &mut Session, id: &str, status: &str, start: &str, finish: Option<&str>, remaining: u32| {
        exec(s, json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining}));
    };
    let to = |s: &mut Session, date: &str| exec(s, json!({"command":"project_details","name":"Invented","planned_start":"2027-05-03 08:00","data_date":date}));
    to(&mut s, "2027-05-05 08:00");
    progress(&mut s, "A", "completed", "2027-05-03 08:00", Some("2027-05-03 16:00"), 0);
    s.schedule().unwrap();
    let e = variance(&s).figures.unwrap().earned_schedule.unwrap();
    assert_eq!((e.measured_by.as_str(), e.passed_days, e.earned_days, e.baseline_days, e.spi_t), ("planned duration", 2.0, 1.0, 4.0, 0.5));
    assert_eq!(e.finish_at_this_pace, "2027-05-12");
    // D as well by Wednesday morning: 32 hours, which the baseline had planned during Wednesday (8 + 16 on Tuesday + 8 of Wednesday's 16).
    progress(&mut s, "D", "completed", "2027-05-04 08:00", Some("2027-05-04 16:00"), 0);
    s.schedule().unwrap();
    let e = variance(&s).figures.unwrap().earned_schedule.unwrap();
    assert_eq!((e.passed_days, e.earned_days, e.spi_t), (2.0, 2.5, 1.25));
    let page = pages(&build(s.state(), None, &Options::new(ReportKind::BaselineVariance)).unwrap(), &Options::new(ReportKind::BaselineVariance));
    assert!(page[0].notes[0].contains("SPI(t) 1.25") && page[0].figures.iter().any(|f| f.label == "Finish at this pace"), "{:?}", page[0].notes);
}

#[test]
fn without_a_baseline_the_variance_report_says_so_and_stops() {
    let r = variance(&project(false));
    assert!(r.message.unwrap().contains("no baseline"));
    assert!(r.rows.is_empty() && r.figures.is_none());
}

#[test]
fn the_look_ahead_holds_only_work_that_starts_or_runs_by_the_period_end() {
    let s = project(true);
    let ask = |to: &str| {
        let mut o = Options::new(ReportKind::LookAhead);
        o.period = Some(Period::FromTo { from: Some("2027-05-03".into()), to: Some(to.into()) });
        match build(s.state(), None, &o).unwrap() {
            Report::LookAhead(r) => r,
            _ => panic!("not a look-ahead"),
        }
    };
    let ids = |r: &sam_commands::schedule_reports::look_ahead::LookAheadReport| -> Vec<String> { r.groups.iter().flat_map(|g| g.rows.iter().map(|x| x.activity_id.clone())).collect() };
    let one_day = ask("2027-05-03");
    assert_eq!(ids(&one_day), ["A"]);
    assert_eq!(one_day.days, ["2027-05-03"]);
    let two_days = ask("2027-05-04");
    let mut two = ids(&two_days);
    two.sort();
    assert_eq!(two, ["A", "B", "D"]);
    assert_eq!(two_days.days.len(), 2);
    // C starts after B, many days later.
    assert!(!two.contains(&"C".to_string()));
}

#[test]
fn the_report_is_the_same_data_after_a_json_round_trip_and_prints_a_page() {
    let s = project(true);
    for kind in ReportKind::ALL {
        let mut o = Options::new(kind);
        o.period = Some(Period::FromTo { from: Some("2027-05-03".into()), to: Some("2027-05-14".into()) });
        let report = build(s.state(), None, &o).unwrap();
        let back: Report = serde_json::from_value(serde_json::to_value(&report).unwrap()).unwrap();
        assert_eq!(back, report);
        assert_eq!(pages(&report, &o).len(), 1);
    }
}

#[test]
fn open_ends_and_constraints_show_the_reasons_schedule_health_keeps() {
    // The marks record is the one Schedule Health writes (a numeric check, a tagged subject); the report reads it from
    // the workspace database (0.4 end-of-build finding: the first reader expected text fields and showed no reason).
    let mut s = project(false);
    exec(&mut s, json!({"command":"set_activity_constraints","id":"C","primary":{"kind":"mandatory_finish","date":"2027-05-14 16:00"}}));
    s.schedule().unwrap();
    let folder = std::env::temp_dir().join(format!("sam-open-ends-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let db = folder.join("work.db");
    sam_storage::Workspace::create(&db).unwrap();
    let subject = sam_commands::schedule_health::report::MarkSubject::Activity { activity: "C".into() };
    sam_commands::schedule_health::marks::mark(&db, "INV", 5, subject, "The contract's completion date.").unwrap();
    let subject = sam_commands::schedule_health::report::MarkSubject::Activity { activity: "A".into() };
    sam_commands::schedule_health::marks::mark(&db, "INV", 1, subject, "The job starts at the contract's commencement.").unwrap();
    let report = match build(s.state(), Some(&db), &Options::new(ReportKind::OpenEndsAndConstraints)).unwrap() {
        Report::OpenEndsAndConstraints(r) => r,
        other => panic!("{other:?}"),
    };
    assert!(report.marks_read);
    let c = report.constraints.iter().find(|r| r.activity_id == "C").expect("C's Mandatory Finish is listed");
    assert_eq!(c.deliberate_reason.as_deref(), Some("The contract's completion date."));
    let a = report.open_ends.iter().find(|r| r.activity_id == "A").expect("A has no predecessor");
    assert_eq!(a.deliberate_reason.as_deref(), Some("The job starts at the contract's commencement."));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Audit finding 5 (0.4.1): an activity that started and finished inside the period is one start and one finish, so
/// the headline counts each kind of event on its own. The expected counts are made by hand from the dates set below.
#[test]
fn the_progress_headline_counts_starts_and_finishes_independently() {
    // Planned from mid-April, with the data date at the end of the reporting period, so every actual is before it.
    let mut s = Session::new(sam_commands::new_document_at_dates("INV", "Invented", "2027-04-19 08:00", "2027-05-31 08:00").unwrap()).unwrap();
    for id in ["A", "B", "C", "D", "E"] {
        activity(&mut s, id, 8);
    }
    // A: started and finished inside the period. B: started before it, finished inside it. C: started inside it, still
    // running. D: started before it, still running. E: not started.
    exec(&mut s, json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2027-05-05 08:00","actual_finish":"2027-05-06 16:00","remaining_duration_hours":0}));
    exec(&mut s, json!({"command":"activity_progress","id":"B","status":"completed","actual_start":"2027-04-20 08:00","actual_finish":"2027-05-07 16:00","remaining_duration_hours":0}));
    exec(&mut s, json!({"command":"activity_progress","id":"C","status":"in_progress","actual_start":"2027-05-10 08:00","actual_finish":null,"remaining_duration_hours":4}));
    exec(&mut s, json!({"command":"activity_progress","id":"D","status":"in_progress","actual_start":"2027-04-22 08:00","actual_finish":null,"remaining_duration_hours":4}));
    s.schedule().unwrap();
    let mut o = Options::new(ReportKind::ProgressThisPeriod);
    o.period = Some(Period::FromTo { from: Some("2027-05-01".into()), to: Some("2027-05-31".into()) });
    let report = match build(s.state(), None, &o).unwrap() {
        Report::ProgressThisPeriod(r) => r,
        _ => panic!("not a progress report"),
    };
    // Started in the period: A and C. Finished in it: A and B. Moved on (under way before, not finished): D.
    assert_eq!((report.started, report.finished, report.progressed), (2, 2, 1));
    // The printed headline says the same, and the page tells the reader that A counts twice.
    let page = pages(&Report::ProgressThisPeriod(report.clone()), &o).remove(0);
    assert!(page.meta.iter().any(|m| m.starts_with("2 started, 2 finished, 1 moved on")), "{:?}", page.meta);
    assert!(page.meta.iter().any(|m| m.contains("both a start and a finish")));
}

/// r38: a date given with `from` is the period's first day, so a start or a finish on that day itself counts; the last
/// end day counts too. Hand-made dates: A starts on 5 May and finishes on 6 May.
#[test]
fn a_from_date_counts_starts_and_finishes_on_that_day() {
    let mut s = Session::new(sam_commands::new_document_at_dates("INV", "Invented", "2027-04-19 08:00", "2027-05-31 08:00").unwrap()).unwrap();
    activity(&mut s, "A", 8);
    exec(&mut s, json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2027-05-05 08:00","actual_finish":"2027-05-06 16:00","remaining_duration_hours":0}));
    s.schedule().unwrap();
    let counts = |from: &str, to: &str| {
        let mut o = Options::new(ReportKind::ProgressThisPeriod);
        o.period = Some(Period::FromTo { from: Some(from.into()), to: Some(to.into()) });
        match build(s.state(), None, &o).unwrap() {
            Report::ProgressThisPeriod(r) => (r.started, r.finished),
            _ => panic!("not a progress report"),
        }
    };
    assert_eq!(counts("2027-05-05", "2027-05-31"), (1, 1), "the start day is counted");
    assert_eq!(counts("2027-05-06", "2027-05-31"), (0, 1), "the finish day is counted");
    assert_eq!(counts("2027-05-07", "2027-05-31"), (0, 0), "a period that begins after both counts neither");
    assert_eq!(counts("2027-05-01", "2027-05-05"), (1, 0), "the end day is counted");
}
