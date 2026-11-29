#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod compat_hours { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/compat_hours.rs")); }
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};

fn setup(activities: &[(&str, u32)], links: &[(&str, &str)]) -> Session {
    let mut s =
        Session::new(new_document("ALAP", "ALAP contracts", "2026-11-09 08:00").unwrap()).unwrap();
    for &(id, duration_hours) in activities {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: id.into(),
            wbs: "ROOT".into(),
            duration_hours,
        })
.unwrap();
    }
    for &(a, b) in links {
        s.execute(Command::Link {
            predecessor: a.into(),
            successor: b.into(),
        })
.unwrap();
    }
    s
}
fn set(s: &mut Session, id: &str, enabled: bool) -> Result<(), String> {
    s.execute(Command::AsLateAsPossible {
        id: id.into(),
        enabled,
    })
}
fn values(s: &Session, id: &str) -> std::collections::BTreeMap<String, String> {
    s.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.find(|a| a.key.activity == id)
.unwrap()
.values
.clone()
}
#[test]
fn successor_discriminator_and_date_free_atomic_recovery() {
    let spec: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/compat-results/alap-reservation.json")).unwrap();
    let mut s = setup(&[("A", 4), ("B", 4), ("D", 24)], &[("A", "B")]);
    s.execute(Command::StartOnOrAfter {
        id: "B".into(),
        date: Some("2026-11-10 13:00".into()),
    })
.unwrap();
    s.schedule().unwrap();
    let before = json!(s.state());
    set(&mut s, "A", true).unwrap();
    assert!(s.state().calculation.is_none());
    assert_eq!(
        s.document().input.activities[0].constraints,
        vec![json!({"kind":"sam_as_late_as_possible_v1"})]
);
    assert_eq!(
        sam_engine::primary_constraint(&s.document().input.activities[0]).unwrap(),
        Some((sam_engine::PrimaryKind::AsLateAsPossible, None))
);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    s.schedule().unwrap();
    for id in ["A", "B", "D"] {
        for (field, value) in spec["fields"]
.as_array()
.unwrap()
.iter()
.zip(spec["selection"]["expected"][id].as_array().unwrap())
        {
            assert_eq!(
                values(&s, id)[field.as_str().unwrap()],
                value.as_str().unwrap(),
                "{id}/{field}"
);
        }
    }
    let _test_temp = test_temp::TempDir::new();
    let path = _test_temp.path().join(format!(
        "alap-{}.db",
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut db = sam_storage::Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "ALAP").unwrap();
    set(&mut s, "A", false).unwrap();
    s.schedule().unwrap();
    s.save(&mut db).unwrap();
    assert_eq!(json!(Session::open(&db, "ALAP").unwrap().state()), before);
    set(&mut stale, "A", false).unwrap();
    assert!(stale.save(&mut db).is_err());
    assert!(set(&mut s, "missing", true).is_err());
    assert_eq!(json!(s.state()), before);
    // Replacing a dated primary is exact and removes its date.
    s.execute(Command::StartOn {
        id: "A".into(),
        date: Some("2026-11-10 08:00".into()),
    })
.unwrap();
    set(&mut s, "A", true).unwrap();
    assert_eq!(
        s.document().input.activities[0].constraints,
        vec![json!({"kind":"sam_as_late_as_possible_v1"})]
);
}
#[test]
fn adjacent_alap_and_input_permutation() {
    let mut s = setup(
        &[("A", 4), ("B", 4), ("C", 4), ("D", 32)],
        &[("A", "B"), ("B", "C")],
);
    s.execute(Command::StartOnOrAfter {
        id: "C".into(),
        date: Some("2026-11-10 13:00".into()),
    })
.unwrap();
    s.schedule().unwrap();
    let c = values(&s, "C");
    for id in ["A", "B"] {
        set(&mut s, id, true).unwrap();
    }
    s.schedule().unwrap();
    for (id, start, finish) in [
        ("A", "2026-11-09 13:00", "2026-11-09 17:00"),
        ("B", "2026-11-10 08:00", "2026-11-10 12:00"),
    ] {
        let v = values(&s, id);
        assert_eq!(v["early_start_date"], start);
        assert_eq!(v["early_end_date"], finish);
        assert_eq!(v["total_float_hr_cnt"], "16");
        assert_eq!(v["free_float_hr_cnt"], "0");
    }
    // C's dates and floats stay. Its Check Schedule driving flag changes: B now finishes Tuesday
    // 12:00, C's start position, so B -> C drives C's start (a relationship drives when the bound
    let driving = sam_domain::check_schedule::DRIVING_ENDPOINTS;
    let mut after = values(&s, "C");
    assert_eq!(after.remove(driving).as_deref(), Some("1"));
    let mut before = c;
    assert_eq!(before.remove(driving).as_deref(), Some("0"));
    // The relationship B -> C's own early date (the standard TASKPRED aref) moves with B's early finish; its
    // late date is C's late start either way.
    let field = sam_domain::relationship_dates::RESULT_FIELD;
    let link = |values: &mut std::collections::BTreeMap<String, String>| {
        let saved = values.remove(field);
        let mut list = sam_domain::relationship_dates::RelationshipDates::read(saved.as_ref()).unwrap();
        assert_eq!(list.len(), 1);
        let entry = list.remove(0);
        assert_eq!((entry.predecessor.as_str(), entry.relationship_type.as_str(), entry.lag_minutes), ("B", "FS", 0));
        assert_eq!(entry.late, values["late_start_date"]);
        entry.early
    };
    assert_eq!(link(&mut after), "2026-11-10 12:00");
    assert_eq!(link(&mut before), "2026-11-09 17:00");
    assert_eq!(after, before);
    let mut doc = s.document().clone();
    doc.input.activities.reverse();
    doc.input.relationships.reverse();
    let mut reordered = Session::new(doc).unwrap();
    reordered.schedule().unwrap();
    assert_eq!(
        json!(reordered.state().calculation.as_ref().unwrap().activities),
        json!(s.state().calculation.as_ref().unwrap().activities)
);
}
#[test]
fn unselected_predecessor_free_float_is_recomputed() {
    let mut s = setup(
        &[("A", 4), ("B", 4), ("C", 4), ("D", 32)],
        &[("A", "B"), ("B", "C")],
);
    s.execute(Command::StartOnOrAfter {
        id: "C".into(),
        date: Some("2026-11-10 13:00".into()),
    })
.unwrap();
    s.schedule().unwrap();
    let before = values(&s, "A");
    assert_eq!(before["free_float_hr_cnt"], "0");
    set(&mut s, "B", true).unwrap();
    s.schedule().unwrap();
    let after = values(&s, "A");
    for field in [
        "early_start_date",
        "early_end_date",
        "late_start_date",
        "late_end_date",
        "total_float_hr_cnt",
    ] {
        assert_eq!(after[field], before[field]);
    }
    // B now starts Tuesday08. A may finish Monday17 rather than Monday12:
    // four working hours of free float, with unchanged early/late/total.
    assert_eq!(after["free_float_hr_cnt"], "4");
}
#[test]
fn terminal_critical_and_negative_float() {
    let mut s = setup(&[("A", 4), ("D", 24)], &[]);
    for id in ["A", "D"] {
        set(&mut s, id, true).unwrap();
    }
    s.schedule().unwrap();
    assert_eq!(values(&s, "A")["early_start_date"], "2026-11-11 13:00");
    assert_eq!(values(&s, "A")["total_float_hr_cnt"], "0");
    assert_eq!(values(&s, "A")["free_float_hr_cnt"], "0");
    assert_eq!(values(&s, "D")["early_start_date"], "2026-11-09 08:00");
    let mut s = setup(&[("A", 4), ("B", 8), ("D", 24)], &[("A", "B")]);
    s.execute(Command::StartOnOrBefore {
        id: "B".into(),
        date: Some("2026-11-09 08:00".into()),
    })
.unwrap();
    s.schedule().unwrap();
    let baseline = s.state().calculation.as_ref().unwrap().activities.clone();
    set(&mut s, "A", true).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        json!(s.state().calculation.as_ref().unwrap().activities),
        json!(baseline)
);
    assert_eq!(values(&s, "A")["total_float_hr_cnt"], "-4");
}
#[test]
fn independent_slots_all_relationships_signed_lag_and_successor_types() {
    // Expected dates and floats from the 22.12 release rules on an explicit work-hour list
    // (test-support/compat_hours.rs, never the engine's calendar). The civil-slot expectations of SAM's
    // retired own rules ended with E1/E3; compares work positions.
    let cal = compat_hours::Hours::nov_2026(&[8, 9, 10, 11, 13, 14, 15, 16], &[], &[]);
    for duration in [1usize, 4, 9] {
        for sk in ["task_dependent", "start_milestone", "finish_milestone"] {
            let bh = if sk == "task_dependent" { 3 } else { 0 };
            for kind in ["FS", "SS", "FF", "SF"] {
                for lag in [-3, 0, 3] {
                    let expected = compat_hours::schedule(
                        &cal,
                        "2026-11-09 08:00",
                        &[
                            compat_hours::Act {
                                kind: compat_hours::Kind::Task(duration as i64),
                                constraint: Some(compat_hours::Constraint::AsLateAsPossible),
                            },
                            compat_hours::Act { kind: compat_hours::Kind::from_name(sk, bh), constraint: None },
                            compat_hours::task(24),
                        ],
                        &[compat_hours::Link { pred: 0, succ: 1, kind, lag: lag.into() }],
);
                    let mut s = setup(&[("A", duration as u32), ("B", 3), ("D", 24)], &[]);
                    s.execute(Command::UpsertTypedActivity {
                        previous_id: Some("B".into()),
                        id: "B".into(),
                        name: "B".into(),
                        wbs: "ROOT".into(),
                        duration_hours: bh as u32,
                        activity_type: sk.into(),
                    })
.unwrap();
                    s.execute(Command::AddRelationship {
                        predecessor: "A".into(),
                        successor: "B".into(),
                        relationship_type: kind.into(),
                        lag_hours: lag,
                    })
.unwrap();
                    set(&mut s, "A", true).unwrap();
                    s.schedule().unwrap();
                    for (i, id) in [(0, "A"), (1, "B")] {
                        for (key, value) in expected[i].fields() {
                            assert_eq!(
                                values(&s, id)[key],
                                value,
                                "{duration}/{sk}/{kind}/{lag}/{id}/{key}"
);
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn opaque_secondary_progress_milestone_and_source_guards() {
    let original = setup(&[("A", 4), ("B", 4)], &[]).document().clone();
    for c in [
        vec![json!({"kind":"foreign"})],
        vec![json!({"kind":"sam_as_late_as_possible_v1","date":""})],
        vec![json!({"kind":"sam_as_late_as_possible_v1","extra":true})],
        vec![json!({"kind":"sam_as_late_as_possible_v1"}); 2],
    ] {
        let mut d = original.clone();
        d.input.activities[0].constraints = c;
        let mut s = Session::new(d).unwrap();
        let before = json!(s.state());
        assert!(set(&mut s, "A", true).is_err());
        assert!(set(&mut s, "A", false).is_err());
        assert!(s.schedule().is_err());
        assert_eq!(json!(s.state()), before);
    }
    // On the rules a started project takes ALAP, a started activity keeps ALAP, and both
    // schedule with the actuals kept (E3 retired the legacy "Remove constraints" dead end;
    // a reference case is applying ALAP to a started task).
    let mut d = original.clone();
    d.input.activities[0].status = "in_progress".into();
    d.input.activities[0].actual_start = Some("2026-11-09 08:00".into());
    d.input.activities[0].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(2));
    let mut s = Session::new(d.clone()).unwrap();
    set(&mut s, "B", true).unwrap();
    s.schedule().unwrap();
    d.input.activities[0].constraints = vec![json!({"kind":"sam_as_late_as_possible_v1"})];
    let mut s = Session::new(d).unwrap();
    s.schedule().unwrap();
    set(&mut s, "A", false).unwrap();
    assert!(s.document().input.activities[0].constraints.is_empty());
    assert_eq!(
        s.document().input.activities[0].actual_start.as_deref(),
        Some("2026-11-09 08:00")
);
    // validate_compat_constraint_edit: As Late As Possible is available on both milestone types.
    let mut d = original;
    d.input.activities[0].activity_type = "start_milestone".into();
    d.input.activities[0].duration_hours = sam_domain::schedule::Hours::from_whole(0);
    let mut s = Session::new(d).unwrap();
    set(&mut s, "A", true).unwrap();
    s.schedule().unwrap();
    // ALAP on unstarted A beside progressed B schedules and keeps B's actual start.
    let mut d = setup(&[("A", 4), ("B", 4)], &[]).document().clone();
    d.input.activities[0].constraints = vec![json!({"kind":"sam_as_late_as_possible_v1"})];
    d.input.activities[1].status = "in_progress".into();
    d.input.activities[1].actual_start = Some("2026-11-09 08:00".into());
    d.input.activities[1].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(2));
    let mut s = Session::new(d).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        s.document().input.activities[1].actual_start.as_deref(),
        Some("2026-11-09 08:00")
);
}

#[test]
fn source_and_export_guards_stay_exact() {
    let raw = sam_exchange::project_export::export(
        setup(&[("A", 4), ("B", 4)], &[("A", "B")]).document(),
        "2026-11-07",
        "CAD",
)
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
    set(&mut s, "A", true).unwrap();
    s.schedule().unwrap();
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, raw);
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
    let mut doc = s.document().clone();
    doc.source_xer = None;
    // X-A1: the native writer now carries a constraint instead of refusing it.
    let written = sam_exchange::project_export::export(&doc, "2026-11-07", "CAD").unwrap().bytes;
    assert!(String::from_utf8_lossy(&written).contains("CS_"));
    set(&mut s, "A", false).unwrap();
    assert_eq!(
        sam_exchange::source_codes::export(s.document())
.unwrap()
.bytes,
        raw
);
}
