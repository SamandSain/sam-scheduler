#[allow(dead_code)]
mod compat_hours { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/compat_hours.rs")); }
use sam_commands::{Command, Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};

fn setup(durations: &[u32]) -> Session {
    let mut s = Session::new(new_document("TYPES", "Types", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, hours) in ["A", "B", "C"].iter().zip(durations) {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: (*id).into(),
            name: (*id).into(),
            wbs: "ROOT".into(),
            duration_hours: *hours,
        })
.unwrap();
    }
    s
}
fn link(kind: &str, lag: i32) -> Command {
    Command::AddRelationship {
        predecessor: "A".into(),
        successor: "B".into(),
        relationship_type: kind.into(),
        lag_hours: lag,
    }
}
fn edit(kind: &str, lag: i32) -> Command {
    Command::SetRelationship {
        predecessor: "A".into(),
        successor: "B".into(),
        relationship_type: kind.into(),
        lag_hours: lag,
    }
}
fn selection_calendar(s: &mut Session) {
    let mut c = s.document().input.calendar.clone();
    c.work_intervals = vec![["08:00".into(), "12:00".into()]];
    c.exceptions = vec![
        json!({"kind":"sam_dated_override_v1","date":"2026-11-10","work_intervals":[]}),
        json!({"kind":"sam_dated_override_v1","date":"2026-11-14","work_intervals":[["10:00","14:00"]]}),
    ];
    s.execute(Command::CalendarUpdate { calendar: c }).unwrap();
}
fn rows(s: &Session) -> Value {
    json!(s.state().calculation.as_ref().unwrap().activities)
}
#[test]
fn frozen_dated_selection_dates_and_float_all_types() {
    let reservation: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic/relationship-types-selection.json"
))
.unwrap();
    for (key, kind, lag) in [("SS+2", "SS", 2), ("FF+2", "FF", 2), ("SF0", "SF", 0)] {
        let mut s = setup(&[8, 4, 20]);
        selection_calendar(&mut s);
        s.execute(link(kind, lag)).unwrap();
        s.schedule().unwrap();
        let result = rows(&s);
        // The rules' values.
        let expected = &reservation["selection"]["compat_cases"][key];
        for (i, id) in ["A", "B", "C"].iter().enumerate() {
            assert_eq!(
                result[i]["values"]["total_float_hr_cnt"],
                expected["floats"][id][0].as_i64().unwrap().to_string(),
                "{key}/{id}"
);
            assert_eq!(
                result[i]["values"]["free_float_hr_cnt"],
                expected["floats"][id][1].as_i64().unwrap().to_string(),
                "{key}/{id}"
);
        }
        for (i, prefix) in [(0, "A"), (1, "B")] {
            assert_eq!(
                result[i]["values"]["late_start_date"],
                expected[format!("{prefix}_late")][0]
);
            assert_eq!(
                result[i]["values"]["late_end_date"],
                expected[format!("{prefix}_late")][1]
);
        }
        assert_eq!(
            result[1]["values"]["early_start_date"],
            expected["B_early"][0]
);
        assert_eq!(
            result[1]["values"]["early_end_date"],
            expected["B_early"][1]
);
        let mut doc = s.document().clone();
        doc.input.activities.reverse();
        let mut reversed = Session::new(doc).unwrap();
        reversed.schedule().unwrap();
        assert_eq!(rows(&reversed), result);
    }
}
#[test]
fn finish_bound_at_shift_start_does_not_finish_on_previous_workday() {
    let mut s = setup(&[4, 4, 4]);
    selection_calendar(&mut s);
    s.execute(Command::Link {
        predecessor: "C".into(),
        successor: "A".into(),
    })
.unwrap();
    s.execute(link("SF", 0)).unwrap();
    s.schedule().unwrap();
    let r = rows(&s);
    // On the rules B's finish bound, A's start Wednesday 08:00, is kept as B's finish (it can
    // hold one: The standard behaviour shows early finishes at a period start), and B starts four working hours earlier
    // at the same position, Monday 08:00. B does not finish on the previous workday, Monday 12:00
    //.
    assert_eq!(r[0]["values"]["early_start_date"], "2026-11-11 08:00");
    assert_eq!(r[1]["values"]["early_start_date"], "2026-11-09 08:00");
    assert_eq!(r[1]["values"]["early_end_date"], "2026-11-11 08:00");
    assert_eq!(r[1]["values"]["late_start_date"], "2026-11-11 08:00");
    assert_eq!(r[1]["values"]["total_float_hr_cnt"], "4");
}
#[test]
fn atomic_type_edit_history_reopen_source_and_legacy_commands() {
    let mut s = setup(&[8, 4]);
    let legacy: Command = serde_json::from_value(
        json!({"command":"add_relationship","predecessor":"A","successor":"B","lag_hours":0}),
)
.unwrap();
    s.execute(legacy).unwrap();
    assert_eq!(s.document().input.relationships[0].relationship_type, "FS");
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD")
.unwrap()
.bytes;
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let doc = sam_exchange::project_import::preview(
        bytes.clone(),
        sam_exchange::TextEncoding::Windows1252,
        context,
)
.unwrap()
.document;
    let mut imported = Session::new(doc).unwrap();
    imported.execute(edit("FF", -2)).unwrap();
    assert_eq!(
        imported.document().source_xer.as_ref().unwrap().bytes,
        bytes
);
    assert!(sam_exchange::source_names::export(imported.document()).is_err());
    assert!(sam_exchange::source_codes::export(imported.document()).is_err());
    assert!(
        sam_exchange::project_export::export(imported.document(), "2026-11-07", "CAD").is_err()
);
    s.schedule().unwrap();
    let before = json!(s.state());
    s.execute(edit("SS", 2)).unwrap();
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    let path = std::env::temp_dir().join(format!("relationship-types-{}.db", std::process::id()));
    let mut db = Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "TYPES").unwrap();
    // Setup: this stale session replays the family edit to prove the revision conflict; the generic route no longer admits it.
    stale.allow_direct_family_editing();
    s.execute(edit("SF", -2)).unwrap();
    s.save(&mut db).unwrap();
    stale.execute(edit("FF", 0)).unwrap();
    assert!(stale.save(&mut db).unwrap_err().contains("conflict"));
    let mut opened = Session::open(&db, "TYPES").unwrap();
    // Setup: the reopened session replays relationship edits; the generic route no longer admits them.
    opened.allow_direct_family_editing();
    assert_eq!(
        opened.document().input.relationships[0].relationship_type,
        "SF"
);
    opened.execute(edit("SF", -2)).unwrap();
    assert!(!opened.dirty());
    opened
.execute(Command::SetRelationshipLag {
            predecessor: "A".into(),
            successor: "B".into(),
            lag_hours: 1,
        })
.unwrap();
    assert_eq!(
        opened.document().input.relationships[0].relationship_type,
        "SF"
);
    opened.schedule().unwrap();
    for cmd in [
        edit("opaque", 0),
        edit("FS", i32::MIN),
        link("FF", 0),
        Command::SetRelationship {
            predecessor: "B".into(),
            successor: "A".into(),
            relationship_type: "SS".into(),
            lag_hours: 0,
        },
    ] {
        let before = json!(opened.state());
        assert!(opened.execute(cmd).is_err());
        assert_eq!(json!(opened.state()), before);
    }
    let mut doc = opened.document().clone();
    doc.input.relationships[0].relationship_type = "OPAQUE".into();
    let mut opaque = Session::new(doc).unwrap();
    let before = json!(opaque.state());
    assert!(opaque.execute(edit("FS", 0)).is_err());
    assert_eq!(json!(opaque.state()), before);
    assert!(opaque.schedule().is_err());
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn enumerated_hour_slots_independently_check_signed_endpoint_bounds() {
    // Expected dates and floats from the 22.12 release rules on an explicit work-hour list
    // (test-support/compat_hours.rs, never the engine's calendar): weekdays 08:00-12:00, Tuesday 10
    // November closed, Saturday-14:00. A bound and an event at the same work
    // position satisfy each other (Monday 12:00 and Wednesday 08:00 here); the civil-slot
    // expectations of SAM's retired own rules ended with E1/E3.
    let cal = compat_hours::Hours::nov_2026(&[8, 9, 10, 11], &["2026-11-10"], &[("2026-11-14", &[10, 11, 12, 13])]);
    // A=8, B=4, independent C=20.
    for kind in ["FS", "SS", "FF", "SF"] {
        for lag in -3..=3 {
            let expected = compat_hours::schedule(
                &cal,
                "2026-11-09 08:00",
                &[compat_hours::task(8), compat_hours::task(4), compat_hours::task(20)],
                &[compat_hours::Link { pred: 0, succ: 1, kind, lag: lag.into() }],
);
            let mut s = setup(&[8, 4, 20]);
            selection_calendar(&mut s);
            s.execute(link(kind, lag)).unwrap();
            s.schedule().unwrap();
            let r = rows(&s);
            for i in [0, 1] {
                for (field, value) in expected[i].fields() {
                    assert_eq!(r[i]["values"][field], value, "{kind}/{lag}/{i}/{field}");
                }
            }
        }
    }
}

#[test]
fn imported_recognized_types_calculate_without_borrowing_dates_or_editing_source() {
    let mut s = setup(&[8, 4]);
    s.execute(link("FS", 0)).unwrap();
    let native = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD")
.unwrap()
.bytes;
    let text = String::from_utf8(native).unwrap();
    assert_eq!(text.matches("\tPR_FS\t").count(), 1);
    for (kind, expected_start) in [
        ("SS", "2026-11-09 08:00"),
        ("FF", "2026-11-09 13:00"),
        ("SF", "2026-11-09 08:00"),
    ] {
        let source = text
.replace("\tPR_FS\t", &format!("\tPR_{kind}\t"))
.into_bytes();
        let context = sam_exchange::project_import::ImportContext {
            automatic_scheduling: false,
            level_during_scheduling: false,
            recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        };
        let preview = sam_exchange::project_import::preview(
            source.clone(),
            sam_exchange::TextEncoding::Windows1252,
            context,
)
.unwrap();
        assert!(preview.report.calculation_blockers.is_empty());
        let mut imported = Session::new(preview.document).unwrap();
        assert!(imported.state().calculation.is_none());
        imported.schedule().unwrap();
        assert_eq!(
            rows(&imported)[1]["values"]["early_start_date"],
            expected_start
);
        assert_eq!(
            imported.document().source_xer.as_ref().unwrap().bytes,
            source
);
        assert_eq!(
            sam_exchange::source_names::export(imported.document())
.unwrap()
.bytes,
            source
);
        imported.execute(edit("FS", 1)).unwrap();
        assert!(sam_exchange::source_names::export(imported.document()).is_err());
        assert!(sam_exchange::source_codes::export(imported.document()).is_err());
    }
}
