#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod compat_hours { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/compat_hours.rs")); }
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};

#[test]
fn frozen_finish_lower_bound_and_other_activity_deadline() {
    let spec: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/compat-results/finish-after-reservation.json"
))
.unwrap();
    let mut s = setup();
    s.execute(Command::UpsertActivity {
        previous_id: Some("B".into()),
        id: "B".into(),
        name: "B".into(),
        wbs: "ROOT".into(),
        duration_hours: 4,
    })
.unwrap();
    s.schedule().unwrap();
    let baseline = json!(s.state());
    set(
        &mut s,
        "A",
        Some(spec["selection"]["constraint"].as_str().unwrap()),
)
.unwrap();
    let input = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), input);
    // The rules' values: A's
    // Finish On or After Tuesday 08:00 holds from Monday 17:00, the previous working finish.
    for row in &s.state().calculation.as_ref().unwrap().activities {
        for (field, value) in spec["fields"].as_array().unwrap().iter().zip(
            spec["selection"]["compat_expected"][&row.key.activity]
.as_array()
.unwrap(),
) {
            assert_eq!(row.values[field.as_str().unwrap()], value.as_str().unwrap());
        }
    }
    s.execute(Command::FinishOnOrBefore {
        id: "B".into(),
        date: Some("2026-11-09 17:00".into()),
    })
.unwrap();
    s.schedule().unwrap();
    let rows = &s.state().calculation.as_ref().unwrap().activities;
    assert_eq!(rows[0].values["early_end_date"], "2026-11-09 17:00");
    assert_eq!(rows[0].values["late_end_date"], "2026-11-09 12:00");
    assert_eq!(rows[0].values["total_float_hr_cnt"], "-4");
    assert_eq!(rows[0].values["free_float_hr_cnt"], "0");
    assert_eq!(rows[2].values["total_float_hr_cnt"], "8");
    // Replacing/removing recognized types never manufactures a secondary.
    set(&mut s, "B", None).unwrap();
    set(&mut s, "A", Some("2026-11-06 08:00")).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        json!(s.state().calculation.as_ref().unwrap().activities),
        baseline["calculation"]["activities"]
);
    assert_ne!(
        json!(s.state().calculation)["input_sha256"],
        baseline["calculation"]["input_sha256"]
);
    set(&mut s, "A", None).unwrap();
    s.schedule().unwrap();
    assert_eq!(json!(s.state()), baseline);
}

#[test]
fn independent_slots_cover_finish_boundaries_and_network_precedence() {
    // Expected dates and floats from the 22.12 release rules on an explicit work-hour list
    // (test-support/compat_hours.rs, never the engine's calendar). The civil-slot expectations of SAM's
    // retired own rules ended with E1/E3; compares work positions.
    let cal = compat_hours::Hours::nov_2026(&[8, 9, 10, 11, 13, 14, 15, 16], &[], &[]);
    let dd = "2026-11-09 08:00";
    for duration in [1usize, 3, 8, 11] {
        for bound in [
            "2026-11-06 17:00",
            "2026-11-09 12:00",
            "2026-11-09 13:00",
            "2026-11-09 17:00",
            "2026-11-10 08:00",
            "2026-11-14 12:00",
        ] {
            for kind in ["FS", "SS", "FF", "SF"] {
                for lag in [-3, 0, 3] {
                    // A=8h, B has the finish bound, D=4h.
                    let expected = compat_hours::schedule(
                        &cal,
                        dd,
                        &[
                            compat_hours::task(8),
                            compat_hours::Act {
                                kind: compat_hours::Kind::Task(duration as i64),
                                constraint: Some(compat_hours::Constraint::FinishOnOrAfter(bound.into())),
                            },
                            compat_hours::task(4),
                        ],
                        &[compat_hours::Link { pred: 0, succ: 1, kind, lag: lag.into() }],
);
                    let mut s = setup();
                    s.execute(Command::UpsertActivity {
                        previous_id: Some("B".into()),
                        id: "B".into(),
                        name: "B".into(),
                        wbs: "ROOT".into(),
                        duration_hours: duration as u32,
                    })
.unwrap();
                    s.execute(Command::SetRelationship {
                        predecessor: "A".into(),
                        successor: "B".into(),
                        relationship_type: kind.into(),
                        lag_hours: lag,
                    })
.unwrap();
                    set(&mut s, "B", Some(bound)).unwrap();
                    s.schedule().unwrap();
                    let row = &s.state().calculation.as_ref().unwrap().activities[1];
                    for (field, value) in expected[1].fields() {
                        assert_eq!(row.values[field], value, "{duration}/{bound}/{kind}/{lag}/{field}");
                    }
                    assert_eq!(
                        s.document().input.activities[1].constraints[0]["date"],
                        bound
);
                }
            }
        }
    }
}
fn set(s: &mut Session, id: &str, date: Option<&str>) -> Result<(), String> {
    s.execute(Command::FinishOnOrAfter {
        id: id.into(),
        date: date.map(str::to_owned),
    })
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("BOUND", "Constraint selection", "2026-11-09 08:00").unwrap())
.unwrap();
    for (id, h) in [("A", 8), ("B", 8), ("D", 4)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: id.into(),
            wbs: "ROOT".into(),
            duration_hours: h,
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
#[test]
fn constraint_atomic_undo_reopen_conflict_and_remove() {
    let mut s = setup();
    s.schedule().unwrap();
    let before = json!(s.state());
    for date in [
        "",
        "2026-02-30 08:00",
        "2026-11-09 08:30",
        "2201-01-01 08:00",
    ] {
        assert!(set(&mut s, "A", Some(date)).is_err());
        assert_eq!(json!(s.state()), before);
    }
    assert!(set(&mut s, "absent", None).is_err());
    assert_eq!(json!(s.state()), before);
    set(&mut s, "A", Some("2026-11-10 13:00")).unwrap();
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    let _test_temp = test_temp::TempDir::new();
    let path = _test_temp.path().join(format!(
        "finish-after-{}.db",
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut db = sam_storage::Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "BOUND").unwrap();
    s.schedule().unwrap();
    s.save(&mut db).unwrap();
    assert_eq!(
        json!(Session::open(&db, "BOUND").unwrap().state()),
        json!(s.state())
);
    set(&mut stale, "A", None).unwrap();
    assert!(stale.save(&mut db).is_err());
    set(&mut s, "A", None).unwrap();
    assert!(s.document().input.activities[0].constraints.is_empty());
    s.schedule().unwrap();
    assert_eq!(json!(s.state()), before);
}
#[test]
fn opaque_secondary_milestone_and_progress_refused_without_loss() {
    let original = setup().document().clone();
    for values in [
        vec![json!({"kind":"foreign","date":"2026-11-10 08:00"})],
        vec![json!({"kind":"sam_finish_on_or_after_v1","date":"2026-11-10 08:00","extra":true})],
        vec![json!({"kind":"sam_finish_on_or_after_v1","date":"2026-11-10 08:00"}); 2],
    ] {
        let mut doc = original.clone();
        doc.input.activities[0].constraints = values;
        let mut s = Session::new(doc).unwrap();
        let before = json!(s.state());
        assert!(set(&mut s, "A", None).is_err());
        assert!(s.schedule().is_err());
        assert_eq!(json!(s.state()), before);
        // An unrelated recognized edit must not destroy opaque inputs.
        set(&mut s, "D", Some("2026-11-10 08:00")).unwrap();
        assert_eq!(
            json!(s.document().input.activities[0]),
            before["document"]["input"]["activities"][0]
);
    }
    // On the rules (CONSTRAINTS-2, validate_compat_constraint_edit) a start milestone has no
    // finish to hold, so a finish-side constraint is still refused, without a write.
    let mut doc = original.clone();
    doc.input.activities[2].activity_type = "start_milestone".into();
    doc.input.activities[2].duration_hours = sam_domain::schedule::Hours::from_whole(0);
    let mut s = Session::new(doc).unwrap();
    let before = json!(s.state());
    assert!(set(&mut s, "D", Some("2026-11-10 08:00")).is_err());
    assert_eq!(json!(s.state()), before);
    // A started project takes a constraint and schedules with it, keeping the actuals (E3:
    // the legacy "Remove constraints" dead end is retired; progress_widening_contract).
    let mut doc = original;
    doc.input.activities[2].status = "in_progress".into();
    doc.input.activities[2].actual_start = Some("2026-11-09 08:00".into());
    doc.input.activities[2].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(1));
    let mut s = Session::new(doc).unwrap();
    set(&mut s, "A", Some("2026-11-10 08:00")).unwrap();
    s.schedule().unwrap();
    assert_eq!(s.document().input.activities[0].constraints.len(), 1);
    assert_eq!(
        s.document().input.activities[2].actual_start.as_deref(),
        Some("2026-11-09 08:00")
);
    set(&mut s, "A", None).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        s.document().input.activities[2].actual_start.as_deref(),
        Some("2026-11-09 08:00")
);
}
#[test]
fn source_and_export_guards_stay_exact() {
    let raw = sam_exchange::project_export::export(setup().document(), "2026-11-07", "CAD")
.unwrap()
.bytes;
    let preview = sam_exchange::project_import::preview(
        raw.clone(),
        sam_exchange::TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext {
            automatic_scheduling: false,
            level_during_scheduling: false,
            recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        },
)
.unwrap();
    let mut s = Session::new(preview.document).unwrap();
    set(&mut s, "A", Some("2026-11-10 13:00")).unwrap();
    s.schedule().unwrap();
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, raw);
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
    let mut doc = s.document().clone();
    doc.source_xer = None;
    // X-A1: the native writer now carries a constraint instead of refusing it.
    let written = sam_exchange::project_export::export(&doc, "2026-11-07", "CAD").unwrap().bytes;
    assert!(String::from_utf8_lossy(&written).contains("CS_"));
    set(&mut s, "A", None).unwrap();
    assert_eq!(
        sam_exchange::source_codes::export(s.document())
.unwrap()
.bytes,
        raw
);
}

#[test]
fn progress_cannot_create_a_constrained_project_dead_end() {
    let mut s = setup();
    set(&mut s, "A", Some("2026-11-10 13:00")).unwrap();
    s.schedule().unwrap();
    let progress = || Command::ActivityProgress {
        id: "D".into(),
        status: "in_progress".into(),
        actual_start: Some("2026-11-09 08:00".into()),
        actual_finish: None,
        remaining_duration_hours: sam_domain::schedule::Hours::from_whole(1),
    };
    // Run 7 E3: the rules take progress on a constrained project, so there is no dead end to
    // guard against (the refusal "Remove constraints from A" belonged to Sam's retired engine;
    // since 7cff2905 no command applies it, to any project). The constraint is kept as entered.
    let constraints = |s: &Session| s.document().input.activities.iter().find(|a| a.id == "A").unwrap().constraints.clone();
    let held = constraints(&s);
    assert!(!held.is_empty());
    s.execute(progress()).unwrap();
    assert_eq!(constraints(&s), held);
    s.schedule().unwrap();
    assert_eq!(s.document().input.activities[2].actual_start.as_deref(), Some("2026-11-09 08:00"));
    // Removing the constraint afterwards leaves the progress intact.
    set(&mut s, "A", None).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        s.document().input.activities[2].actual_start.as_deref(),
        Some("2026-11-09 08:00")
);
}
