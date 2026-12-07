//! r28 foundation walk D2: after an edit clears a project's calculation, its screens keep the last Schedule's dates until the
//! next Schedule (`ProjectState::last_schedule_v1`), as the reference keeps showing the last schedule's dates. Display only:
//! never saved, never a calculation of SAM's, so measures and exports do not count it. r29 (the walk's D1): activities no
//! Schedule has placed show where the reference puts a new activity (`sam_commands::provisional_dates`), and a project
//! saved by an older build keeps its dates on screen until the next Schedule. Invented data only.
//!
//! Run: `cargo test -p sam-commands --test last_schedule_display_contract`
use sam_commands::{Command, Session, new_document, provisional_dates::MARK};
use sam_storage::Workspace;

fn project() -> Session {
    let mut s = Session::new(new_document("LAST-SCH", "Last schedule display", "2095-03-01 08:00").unwrap()).unwrap();
    for (id, hours) in [("A", 40), ("B", 16)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: id.into(), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    s.execute(Command::Link { predecessor: "A".into(), successor: "B".into() }).unwrap();
    s
}

fn shown_finish(s: &Session, id: &str) -> Option<String> {
    s.state().display_calculation()?.activities.iter().find(|r| r.key.activity == id).map(|r| r.values["early_end_date"].clone())
}

#[test]
fn an_edit_keeps_the_last_schedules_dates_on_screen_until_the_next_schedule() {
    let mut s = project();
    assert!(s.state().displayed_calculation().is_none(), "no calculation before the first Schedule");
    s.schedule().unwrap();
    let scheduled = shown_finish(&s, "B").expect("B is scheduled");
    // An edit clears the calculation; the screens keep the last Schedule's dates.
    s.execute(Command::UpsertActivity { previous_id: Some("A".into()), id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 80 }).unwrap();
    assert!(s.state().calculation.is_none(), "the edit clears SAM's calculation");
    assert!(s.state().displayed_calculation().is_none(), "no calculation is reported as current");
    assert_eq!(shown_finish(&s, "B").as_deref(), Some(scheduled.as_str()), "the screens keep the last Schedule's finish");
    // The Activities layout report shows the same dates.
    let report = s.activity_report().unwrap();
    assert!(report.rows.iter().any(|r| r.cells.iter().any(|c| c.value.as_deref().is_some_and(|v| v.starts_with(&scheduled[..10])))), "the table shows the last dates");
    // A second edit keeps them; Undo back to the scheduled state shows its own calculation.
    s.execute(Command::UpsertActivity { previous_id: Some("B".into()), id: "B".into(), name: "B".into(), wbs: "ROOT".into(), duration_hours: 24 }).unwrap();
    assert_eq!(shown_finish(&s, "B").as_deref(), Some(scheduled.as_str()));
    // Never saved: the stored state has no such field.
    let json = serde_json::to_value(s.state()).unwrap();
    assert!(json.get("last_schedule_v1").is_none(), "never written");
    // The next Schedule replaces them with its own results.
    s.schedule().unwrap();
    let rescheduled = shown_finish(&s, "B").unwrap();
    assert_ne!(rescheduled, scheduled, "the new Schedule's finish");
    assert!(s.state().last_schedule_v1.is_none(), "set aside once the project is scheduled again");
}

#[test]
fn another_project_never_shows_this_ones_dates() {
    let mut s = project();
    s.schedule().unwrap();
    let mut other = Session::new(new_document("OTHER", "Other", "2095-03-01 08:00").unwrap()).unwrap();
    other.execute(Command::UpsertActivity { previous_id: None, id: "X".into(), name: "X".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    assert!(other.state().display_calculation().unwrap().activities.iter().all(|r| r.key.activity == "X"), "only its own activity");
    assert!(s.state().last_schedule_v1.is_none(), "a scheduled project holds no stale dates");
}

/// Start, finish and whether the row was placed for display (not by a Schedule).
fn shown(s: &Session, id: &str) -> Option<(String, String, bool)> {
    let r = s.state().display_calculation()?.activities.iter().find(|r| r.key.activity == id)?;
    Some((r.values.get("early_start_date")?.clone(), r.values.get("early_end_date")?.clone(), r.values.contains_key(MARK)))
}

#[test]
fn activities_no_schedule_has_placed_show_where_the_reference_puts_a_new_activity() {
    let mut s = project();
    // Before the first Schedule: each activity from the data date, its finish after its duration (A 40 h, B 16 h).
    let (a_start, a_finish, placed) = shown(&s, "A").expect("A shows dates before the first Schedule");
    assert!(placed, "placed for display");
    assert_eq!(a_start, "2095-03-01 08:00", "at the data date");
    let (b_start, b_finish, _) = shown(&s, "B").unwrap();
    assert_eq!(b_start, "2095-03-01 08:00", "the logic waits for the Schedule, as in the reference");
    assert!(b_finish < a_finish, "16 hours finish before 40");
    assert!(s.state().calculation.is_none() && s.state().displayed_calculation().is_none(), "never a calculation of SAM's");
    // A changed duration moves the finish.
    s.execute(Command::UpsertActivity { previous_id: Some("B".into()), id: "B".into(), name: "B".into(), wbs: "ROOT".into(), duration_hours: 80 }).unwrap();
    assert!(shown(&s, "B").unwrap().1 > a_finish, "80 hours finish after 40");
    assert!(serde_json::to_value(s.state()).unwrap().get("last_schedule_v1").is_none(), "never written");
    // The Schedule places every activity by its logic and replaces these rows.
    s.schedule().unwrap();
    let scheduled_b = shown(&s, "B").unwrap();
    assert!(!scheduled_b.2 && scheduled_b.0 > a_start, "B follows A once scheduled");
    // An activity added after the Schedule shows at once; the scheduled ones keep theirs until the next Schedule.
    s.execute(Command::UpsertActivity { previous_id: None, id: "C".into(), name: "C".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    let (c_start, c_finish, placed) = shown(&s, "C").expect("C shows dates at once");
    assert!(placed && c_start == "2095-03-01 08:00" && c_finish > c_start);
    assert_eq!(shown(&s, "B").unwrap(), scheduled_b);
    s.schedule().unwrap();
    assert!(!shown(&s, "C").unwrap().2, "scheduled now");
}

#[test]
fn a_project_saved_by_an_older_build_keeps_its_dates_on_screen_until_the_next_schedule() {
    let mut s = project();
    s.schedule().unwrap();
    let scheduled = shown_finish(&s, "B").unwrap();
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("last-schedule-older-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut store = Workspace::create(&path).unwrap();
    s.save(&mut store).unwrap();
    let head = s.revision();
    let mut older = s.state().clone();
    older.calculation.as_mut().unwrap().engine_source_sha256 = "0".repeat(64);
    store.save(head, &older).unwrap();
    let reopened = Session::open(&store, "LAST-SCH").unwrap();
    assert!(reopened.state().calculation.is_none(), "an older build's results are never this engine's calculation");
    assert_eq!(shown_finish(&reopened, "B").as_deref(), Some(scheduled.as_str()), "the screens keep its dates");
    drop(store);
    let _ = std::fs::remove_file(&path);
}
