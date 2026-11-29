use sam_commands::{Command, Session, new_document};
use sam_domain::schedule::Calendar;
use sam_storage::Workspace;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "sam-calendar-{}-{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        ext
))
}
fn command(c: &Calendar) -> Command {
    Command::WeeklyCalendar {
        working_weekdays: c.working_weekdays.clone(),
        work_intervals: c.work_intervals.clone(),
        hours_per_day: c.hours_per_day,
        hours_per_week: c.hours_per_week,
        hours_per_month: c.hours_per_month,
        hours_per_year: c.hours_per_year,
    }
}
fn session() -> Session {
    let mut s =
        Session::new(new_document("CAL-1", "Calendar check", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, hours) in [("A", 10), ("B", 5)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: id.into(),
            wbs: "ROOT".into(),
            duration_hours: hours,
        })
.unwrap();
    }
    s.execute(Command::Link {
        predecessor: "A".into(),
        successor: "B".into(),
    })
.unwrap();
    s
}
fn pattern(s: &Session) -> Calendar {
    let mut c = s.document().input.calendar.clone();
    c.working_weekdays = vec![1, 3, 5];
    c.work_intervals = vec![
        ["09:00".into(), "12:00".into()],
        ["14:00".into(), "18:00".into()],
    ];
    // Deliberately independent from the 7-hour / 21-hour working pattern.
    c.hours_per_day = sam_domain::schedule::Hours::from_whole(6);
    c.hours_per_week = sam_domain::schedule::Hours::from_whole(30);
    c.hours_per_month = sam_domain::schedule::Hours::from_whole(120);
    c.hours_per_year = sam_domain::schedule::Hours::from_whole(1440);
    c
}
#[test]
fn calendar_change_is_atomic_undoable_and_preserves_conflict_and_stale_date_guards() {
    let mut s = session();
    s.schedule().unwrap();
    let baseline = serde_json::to_value(s.state()).unwrap();
    let file = path("db");
    let mut db = Workspace::create(&file).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "CAL-1").unwrap();
    let c = pattern(&s);
    s.execute(command(&c)).unwrap();
    assert!(s.state().calculation.is_none());
    let out = path("csv");
    assert!(s.export_csv(&out).is_err());
    assert!(!out.exists());
    assert!(s.undo());
    assert_eq!(serde_json::to_value(s.state()).unwrap(), baseline);
    assert!(!s.dirty());
    assert!(s.redo());
    s.save(&mut db).unwrap();
    stale.allow_direct_family_editing();
    stale.execute(command(&c)).unwrap();
    assert!(stale.save(&mut db).unwrap_err().contains("conflict"));
    let mut reopened = Session::open(&db, "CAL-1").unwrap();
    assert_eq!(
        serde_json::to_value(&reopened.document().input.calendar).unwrap(),
        serde_json::to_value(&c).unwrap()
);
    reopened.allow_direct_family_editing();
    reopened.execute(command(&c)).unwrap();
    assert!(!reopened.dirty());
    assert!(!reopened.can_undo());
    assert_eq!(reopened.save(&mut db).unwrap(), 2);
    reopened.schedule().unwrap();
    let calc = &reopened.state().calculation.as_ref().unwrap().activities;
    for (i, (start, end)) in [
        ("2026-11-09 09:00", "2026-11-11 12:00"),
        ("2026-11-11 14:00", "2026-11-13 10:00"),
    ]
.into_iter()
.enumerate()
    {
        for field in ["early_start_date", "late_start_date"] {
            assert_eq!(calc[i].values[field], start);
        }
        for field in ["early_end_date", "late_end_date"] {
            assert_eq!(calc[i].values[field], end);
        }
        assert_eq!(calc[i].values["total_float_hr_cnt"], "0");
        assert_eq!(calc[i].values["free_float_hr_cnt"], "0");
    }
    // Conversion-only edits clear cache, but do not scale stored hour durations.
    let mut conversions = c.clone();
    conversions.hours_per_day = sam_domain::schedule::Hours::from_whole(24);
    reopened.execute(command(&conversions)).unwrap();
    assert!(reopened.state().calculation.is_none());
    assert_eq!(reopened.document().input.activities[0].duration_hours, sam_domain::schedule::Hours::from_whole(10));
    reopened.schedule().unwrap();
    assert_eq!(
        reopened.state().calculation.as_ref().unwrap().activities[1].values["early_end_date"],
        "2026-11-13 10:00"
);
}

#[test]
fn invalid_weekly_edits_never_mutate_document_cache_or_history() {
    let mut s = session();
    s.schedule().unwrap();
    let baseline = serde_json::to_value(s.state()).unwrap();
    let c = s.document().input.calendar.clone();
    let mut bad = Vec::new();
    let mut x = c.clone();
    x.working_weekdays.clear();
    bad.push(x);
    let mut x = c.clone();
    x.working_weekdays = vec![1, 1];
    bad.push(x);
    let mut x = c.clone();
    x.working_weekdays = vec![8];
    bad.push(x);
    let mut x = c.clone();
    x.work_intervals.clear();
    bad.push(x);
    for shifts in [
        vec![["08:00", "12:00"], ["11:00", "17:00"]],
        vec![["17:00", "08:00"]],
        vec![["08:30", "12:00"]],
        vec![["8:00", "12:00"]],
    ] {
        let mut x = c.clone();
        x.work_intervals = shifts
.into_iter()
.map(|[a, b]| [a.into(), b.into()])
.collect();
        bad.push(x);
    }
    let mut x = c.clone();
    x.hours_per_year = sam_domain::schedule::Hours::from_whole(0);
    bad.push(x);
    for x in bad {
        assert!(s.execute(command(&x)).is_err());
        assert_eq!(serde_json::to_value(s.state()).unwrap(), baseline);
    }
    // A shift ending at 24:00 is a day-long shift (a 24-hour calendar) and is admitted, as the 25.12 release writes it (fuzzfix1b, reffuzz seeds
    // 2169792 and 2419053; engine calendar.rs parse_intervals), so it is no longer in the refused list. Tried on a fresh session.
    let mut day_long = session();
    let mut x = day_long.document().input.calendar.clone();
    x.work_intervals = vec![["00:00".into(), "24:00".into()]];
    day_long.execute(command(&x)).unwrap_or_else(|e| panic!("a 24-hour shift: {e}"));
    let mut payload = serde_json::to_value(command(&c)).unwrap();
    payload["exceptions"] = json!([]);
    assert!(serde_json::from_value::<Command>(payload).is_err());
}

#[test]
fn calendar_edit_retains_exceptions_source_bytes_and_export_refusals() {
    let native = session();
    let source = sam_exchange::project_export::export(native.document(), "2026-11-07", "CAD")
.unwrap()
.bytes;
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let doc = sam_exchange::project_import::preview(
        source.clone(),
        sam_exchange::TextEncoding::Windows1252,
        context.clone(),
)
.unwrap()
.document;
    let mut s = Session::new(doc).unwrap();
    s.schedule().unwrap();
    let refs = serde_json::to_value(&s.document().input.activities).unwrap();
    s.execute(command(&pattern(&s))).unwrap();
    assert_eq!(
        serde_json::to_value(&s.document().input.activities).unwrap(),
        refs
);
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, source);
    let out = path("xer");
    assert!(s.export_xer_names(&out).is_err());
    assert!(!out.exists());
    assert!(s.export_xer_source_edits(&out).is_err());
    assert!(!out.exists());
    // Since X3 the retained writer carries calendar edits into the original packet;
    // the edit must be written, not listed as an omission.
    let edited = path("xer");
    let report = s.export_xer(&edited, "2026-11-07", "CAD").unwrap();
    assert!(!report.warnings.iter().any(|w| w.starts_with("CALENDAR")), "{:?}", report.warnings);
    let written = sam_exchange::project_import::preview(std::fs::read(&edited).unwrap(), sam_exchange::TextEncoding::Windows1252, context.clone()).unwrap().document;
    let (want, got) = (&s.document().input.calendar, &written.input.calendar);
    assert_eq!((&got.working_weekdays, &got.work_intervals), (&want.working_weekdays, &want.work_intervals));
    s.export_original_xer(&out).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), source);
    let mut doc = s.document().clone();
    let exceptions = json!([{"date":"2026-11-11","work":[],"future":{"retain":true}}]);
    doc.input.calendar.exceptions = serde_json::from_value(exceptions.clone()).unwrap();
    let mut s = Session::new(doc).unwrap();
    let mut c = pattern(&s);
    c.hours_per_day = sam_domain::schedule::Hours::from_whole(9);
    s.execute(command(&c)).unwrap();
    assert_eq!(
        serde_json::to_value(&s.document().input.calendar.exceptions).unwrap(),
        exceptions
);
    assert!(s.schedule().is_err());
    let mut db = Workspace::create(&path("db")).unwrap();
    s.save(&mut db).unwrap();
    let s = Session::open(&db, "CAL-1").unwrap();
    assert_eq!(
        serde_json::to_value(&s.document().input.calendar.exceptions).unwrap(),
        exceptions
);
}
