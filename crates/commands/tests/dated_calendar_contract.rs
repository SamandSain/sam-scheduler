use sam_commands::{Command, Session, new_document};
use sam_domain::schedule::{Calendar, DatedCalendarOverride};
use sam_storage::Workspace;
use serde_json::{Value, json};

fn item(date: &str, shifts: &[(&str, &str)]) -> Value {
    serde_json::to_value(DatedCalendarOverride::new(
        date.into(),
        shifts
.iter()
.map(|(a, b)| [a.to_string(), b.to_string()])
.collect(),
))
.unwrap()
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("DATED", "Dated calendar", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, hours) in [("A", 40), ("B", 4)] {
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
fn edit(calendar: Calendar) -> Command {
    Command::CalendarUpdate { calendar }
}
fn overrides(s: &Session) -> Calendar {
    let mut c = s.document().input.calendar.clone();
    c.exceptions = vec![
        item("2026-11-09", &[]),
        item("2026-11-14", &[("10:00", "14:00")]),
    ];
    c
}
#[test]
fn dated_calendar_atomic_history_persistence_and_source_guards() {
    let mut s = setup();
    s.schedule().unwrap();
    let baseline = serde_json::to_value(s.state()).unwrap();
    let path = std::env::temp_dir().join(format!("dated-calendar-{}.db", std::process::id()));
    let mut db = Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "DATED").unwrap();
    s.execute(edit(overrides(&s))).unwrap();
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(serde_json::to_value(s.state()).unwrap(), baseline);
    assert!(s.redo());
    s.save(&mut db).unwrap();
    stale.allow_direct_family_editing();
    stale.execute(edit(overrides(&stale))).unwrap();
    assert!(stale.save(&mut db).unwrap_err().contains("conflict"));
    let mut s = Session::open(&db, "DATED").unwrap();
    let c = s.document().input.calendar.clone();
    s.execute(edit(c)).unwrap();
    assert!(!s.dirty());
    assert!(!s.can_undo());
    s.schedule().unwrap();
    for (row, (start, end)) in s
.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.zip([
            ("2026-11-10 08:00", "2026-11-16 12:00"),
            ("2026-11-16 13:00", "2026-11-16 17:00"),
        ])
    {
        assert_eq!(row.values["early_start_date"], start);
        assert_eq!(row.values["late_start_date"], start);
        assert_eq!(row.values["early_end_date"], end);
        assert_eq!(row.values["late_end_date"], end);
        assert_eq!(row.values["total_float_hr_cnt"], "0");
        assert_eq!(row.values["free_float_hr_cnt"], "0");
    }
    assert!(sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").is_ok());
    let native = setup();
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
    let mut imported = Session::new(doc).unwrap();
    imported.execute(edit(overrides(&imported))).unwrap();
    assert_eq!(
        imported.document().source_xer.as_ref().unwrap().bytes,
        source
);
    let out = path.with_extension("xer");
    assert!(imported.export_xer_names(&out).is_err());
    assert!(!out.exists());
    assert!(imported.export_xer_source_edits(&out).is_err());
    assert!(!out.exists());
    // Since X3 the retained writer carries calendar edits into the original packet;
    // the edit must be written, not listed as an omission.
    let edited = path.with_extension("edited.xer");
    let report = imported.export_xer(&edited, "2026-11-07", "CAD").unwrap();
    assert!(!report.warnings.iter().any(|w| w.starts_with("CALENDAR")), "{:?}", report.warnings);
    let written = sam_exchange::project_import::preview(std::fs::read(&edited).unwrap(), sam_exchange::TextEncoding::Windows1252, context.clone()).unwrap().document;
    let dated = |c: &Calendar| {
        let mut v: Vec<_> = c.exceptions.iter()
.filter_map(|x| sam_domain::schedule::DatedCalendarOverride::read(x).ok())
.map(|o| (o.date, o.work_intervals)).collect();
        v.sort();
        v
    };
    assert_eq!(dated(&written.input.calendar), dated(&imported.document().input.calendar));
    imported.export_original_xer(&out).unwrap();
    assert_eq!(std::fs::read(out).unwrap(), source);
}
#[test]
fn dated_calendar_rejects_invalid_edits_without_losing_opaque_data() {
    let mut s = setup();
    s.schedule().unwrap();
    let before = serde_json::to_value(s.state()).unwrap();
    let c = overrides(&s);
    let mut bad_date = c.clone();
    bad_date.exceptions = vec![item("2026-02-29", &[])];
    let error = s.execute(edit(bad_date)).unwrap_err();
    assert!(error.contains("Override 1") && error.contains("2026-02-29"));
    let mut bad_week = c.clone();
    bad_week.work_intervals = vec![["17:00".into(), "08:00".into()]];
    assert!(
        s.execute(edit(bad_week))
.unwrap_err()
.starts_with("Workweek shifts:")
);
    // New projects use the rules (E1), whose calendars work to the minute and whose dates take years 1 to 9999
    // (validation.rs date). The retired whole-hour engine (engine calendar.rs) also refused a half-hour shift, a
    // 24-hour day and override dates outside 1900..2200; on the rules each is stored as entered
    //.
    for (date, shifts) in [
        ("1899-12-31", vec![]),
        ("2201-01-01", vec![]),
        ("2026-11-09", vec![("08:30", "12:00")]),
        ("2026-11-09", vec![("00:00", "24:00")]),
    ] {
        let mut x = c.clone();
        x.exceptions = vec![item(date, &shifts)];
        let mut t = setup();
        t.execute(edit(x.clone())).unwrap_or_else(|e| panic!("{date} {shifts:?}: {e}"));
        assert_eq!(t.document().input.calendar.exceptions, x.exceptions);
    }
    let mut cases = vec![];
    for date in ["2026-02-29", "2026-2-01", ""] {
        let mut x = c.clone();
        x.exceptions = vec![item(date, &[])];
        cases.push(x);
    }
    for shifts in [
        vec![("17:00", "08:00")],
        vec![("08:00", "12:00"), ("11:00", "17:00")],
        vec![("08:00", "24:01")],
    ] {
        let mut x = c.clone();
        x.exceptions = vec![item("2026-11-09", &shifts)];
        cases.push(x);
    }
    let mut x = c.clone();
    x.exceptions.push(x.exceptions[0].clone());
    cases.push(x);
    let mut x = c.clone();
    x.id = "other".into();
    cases.push(x);
    let mut x = c.clone();
    x.exceptions[0]["future"] = json!(true);
    cases.push(x);
    for x in cases {
        assert!(s.execute(edit(x)).is_err());
        assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
    }
    let opaque = json!({"date":"2026-11-09","work":[],"future":{"retain":true}});
    let mut doc = s.document().clone();
    doc.input.calendar.exceptions.push(opaque.clone());
    let mut s = Session::new(doc).unwrap();
    let mut c = overrides(&s);
    c.exceptions.insert(0, opaque.clone());
    s.execute(edit(c.clone())).unwrap();
    assert!(s.schedule().is_err());
    assert_eq!(s.document().input.calendar.exceptions[0], opaque);
    c.exceptions.remove(0);
    assert!(s.execute(edit(c)).is_err());
}
#[test]
fn dated_calendar_long_closure_and_branch_float_use_actual_working_time() {
    let mut s = setup();
    for id in ["A", "B"] {
        s.execute(Command::UpsertActivity {
            previous_id: Some(id.into()),
            id: id.into(),
            name: id.into(),
            wbs: "ROOT".into(),
            duration_hours: 8,
        })
.unwrap();
    }
    s.execute(Command::UpsertActivity {
        previous_id: None,
        id: "C".into(),
        name: "C".into(),
        wbs: "ROOT".into(),
        duration_hours: 4,
    })
.unwrap();
    let mut c = s.document().input.calendar.clone();
    for day in 9..=22 {
        c.exceptions.push(item(&format!("2026-11-{day:02}"), &[]));
    }
    c.exceptions.push(item("2026-11-24", &[("10:00", "12:00")]));
    s.execute(edit(c)).unwrap();
    s.schedule().unwrap();
    let rows = &s.state().calculation.as_ref().unwrap().activities;
    assert_eq!(rows[0].values["early_start_date"], "2026-11-23 08:00");
    assert_eq!(rows[1].values["early_end_date"], "2026-11-25 15:00");
    assert_eq!(rows[2].values["late_start_date"], "2026-11-25 10:00");
    assert_eq!(rows[2].values["total_float_hr_cnt"], "12");
    assert_eq!(rows[2].values["free_float_hr_cnt"], "12");
    let mut c = s.document().input.calendar.clone();
    c.exceptions.clear();
    s.execute(edit(c)).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[0].values["early_start_date"],
        "2026-11-09 08:00"
);
}
