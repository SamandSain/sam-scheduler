#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod compat_hours { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/compat_hours.rs")); }
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};
#[test]
fn imported_multiple_mandatory_constraints_can_be_removed_individually() {
    let mut doc = setup().document().clone();
    for a in &mut doc.input.activities {
        a.constraints = vec![json!({"kind":"sam_mandatory_start_v1","date":"2026-11-09 13:00"})];
    }
    let mut s = Session::new(doc).unwrap();
    // Run 7 E3: the rules schedule several Mandatory constraints (Sam's retired engine refused
    // "Multiple"), keeping each one as entered; each can still be removed on its own.
    let held = json!(s.document().input);
    s.schedule().unwrap();
    assert_eq!(json!(s.document().input), held);
    for id in ["A", "B", "D"] {
        set(&mut s, id, None).unwrap();
    }
    s.schedule().unwrap();
    assert!(
        s.document()
.input
.activities
.iter()
.all(|a| a.constraints.is_empty())
);
}
#[test]
fn frozen_forced_conflict_and_successor_dates() {
    let spec: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/compat-results/mandatory-start-reservation-v2.json"
))
.unwrap();
    let c = &spec["selection"];
    let mut s = Session::new(
        new_document("MANDATORY", "Mandatory Start", c["start"].as_str().unwrap()).unwrap(),
)
.unwrap();
    for pair in c["activities"].as_array().unwrap() {
        let id = pair[0].as_str().unwrap();
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: id.into(),
            wbs: "ROOT".into(),
            duration_hours: pair[1].as_u64().unwrap() as u32,
        })
.unwrap();
    }
    for (a, b) in [("A", "B"), ("B", "C")] {
        s.execute(Command::Link {
            predecessor: a.into(),
            successor: b.into(),
        })
.unwrap();
    }
    s.execute(Command::StartOn {
        id: "B".into(),
        date: Some(c["constraint"].as_str().unwrap().into()),
    })
.unwrap();
    s.schedule().unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_start_date"],
        "2026-11-11 08:00"
);
    set(&mut s, "B", c["constraint"].as_str()).unwrap();
    let input = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), input);
    for row in &s.state().calculation.as_ref().unwrap().activities {
        // The rules' values (compat_expected, compat_basis in the fixture): free float is never below 0.
        for (field, expected) in spec["fields"]
.as_array()
.unwrap()
.iter()
.zip(c["compat_expected"][&row.key.activity].as_array().unwrap())
        {
            assert_eq!(
                row.values[field.as_str().unwrap()],
                expected.as_str().unwrap(),
                "{} {}",
                row.key.activity,
                field
);
        }
        if row.key.activity != "C" {
            assert_eq!(
                row.relationship_conflicts().unwrap(),
                vec![sam_domain::RelationshipConflict {
                    phase: "Early".into(),
                    predecessor: "A".into(),
                    successor: "B".into(),
                    relationship_type: "FS".into(),
                    lag_hours: 0,
                    required: "2026-11-10 17:00".into(),
                    actual: "2026-11-09 13:00".into()
                }]
);
        } else {
            assert!(row.relationship_conflicts().unwrap().is_empty());
        }
    }
}
#[test]
fn former_profile_guards_are_taken_in_both_entry_orders_and_schedule_at() {
    // Run 7 E3 retired Sam's mandatory profile ("Multiple", Mandatory "mixed" with As Late As
    // Possible, a mandatory date before the Data Date). On the rules each edit, and a Schedule at
    // a Data Date after the mandatory date, is taken (a mandatory date overrides the logic but not
    // the data date: engine compat/constraints.rs); Undo restores the earlier state exactly.
    let mut s = setup();
    set(&mut s, "B", Some("2026-11-09 13:00")).unwrap();
    s.schedule().unwrap();
    let before = json!(s.state());
    for cmd in [
        Command::MandatoryStart {
            id: "A".into(),
            date: Some("2026-11-10 08:00".into()),
        },
        Command::AsLateAsPossible {
            id: "A".into(),
            enabled: true,
        },
        Command::MandatoryStart {
            id: "B".into(),
            date: Some("2026-11-06 08:00".into()),
        },
    ] {
        let label = format!("{cmd:?}");
        s.execute(cmd).unwrap_or_else(|e| panic!("{label}: {e}"));
        s.schedule().unwrap_or_else(|e| panic!("{label}: {e}"));
        assert!(s.undo() && s.undo(), "{label}");
        assert_eq!(json!(s.state()), before, "{label}");
    }
    s.schedule_at("2026-11-10 08:00").unwrap();
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    set(&mut s, "B", None).unwrap();
    s.execute(Command::AsLateAsPossible {
        id: "A".into(),
        enabled: true,
    })
.unwrap();
    // The other entry order: a Mandatory constraint beside an As Late As Possible one.
    set(&mut s, "B", Some("2026-11-09 13:00")).unwrap();
    s.schedule().unwrap();
    assert_eq!(s.document().input.activities[0].constraints.len(), 1);
    assert_eq!(s.document().input.activities[1].constraints.len(), 1);
}
#[test]
fn forced_late_start_ignores_successor_deadline_and_reports_conflict() {
    let mut s = setup();
    set(&mut s, "A", Some("2026-11-20 08:00")).unwrap();
    s.execute(Command::FinishOnOrBefore {
        id: "B".into(),
        date: Some("2026-11-09 17:00".into()),
    })
.unwrap();
    s.schedule().unwrap();
    let rows = &s.state().calculation.as_ref().unwrap().activities;
    assert_eq!(rows[0].values["early_start_date"], "2026-11-20 08:00");
    assert_eq!(rows[0].values["late_start_date"], "2026-11-20 08:00");
    assert!(
        rows[0]
.relationship_conflicts()
.unwrap()
.iter()
.any(|c| c.phase == "Late" && c.predecessor == "A" && c.successor == "B")
);
    assert!(
        rows[1]
.relationship_conflicts()
.unwrap()
.iter()
.any(|c| c.phase == "Late" && c.predecessor == "A" && c.successor == "B")
);
    assert!(rows[0].values["free_float_hr_cnt"].parse::<i64>().unwrap() >= 0);
}
#[test]
fn independent_mandatory_start_slots_relationships_and_milestone_predecessors() {
    // Expected dates and floats from the 22.12 release rules on an explicit work-hour list
    // (test-support/compat_hours.rs, never the engine's calendar). The civil-slot expectations of SAM's
    // retired own rules ended with E1/E3; compares work positions.
    let cal = compat_hours::Hours::nov_2026(&[8, 9, 10, 11, 13, 14, 15, 16], &[], &[]);
    let dd = "2026-11-09 08:00";
    for deadline in ["2026-11-09 08:00", "2026-11-09 12:00", "2026-11-10 13:00"] {
        for pk in ["task_dependent", "start_milestone", "finish_milestone"] {
            let hours = if pk == "task_dependent" { 4 } else { 0 };
            for kind in ["FS", "SS", "FF", "SF"] {
                for lag in [-3, 0, 3] {
                    let expected = compat_hours::schedule(
                        &cal,
                        dd,
                        &[
                            compat_hours::Act { kind: compat_hours::Kind::from_name(pk, hours), constraint: None },
                            compat_hours::Act {
                                kind: compat_hours::Kind::Task(3),
                                constraint: Some(compat_hours::Constraint::MandatoryStart(deadline.into())),
                            },
                            compat_hours::task(20),
                        ],
                        &[compat_hours::Link { pred: 0, succ: 1, kind, lag: lag.into() }],
);
                    let mut s = setup();
                    s.execute(Command::UpsertTypedActivity {
                        previous_id: Some("A".into()),
                        id: "A".into(),
                        name: "A".into(),
                        wbs: "ROOT".into(),
                        duration_hours: hours as u32,
                        activity_type: pk.into(),
                    })
.unwrap();
                    for (id, h) in [("B", 3), ("D", 20)] {
                        s.execute(Command::UpsertActivity {
                            previous_id: Some(id.into()),
                            id: id.into(),
                            name: id.into(),
                            wbs: "ROOT".into(),
                            duration_hours: h,
                        })
.unwrap();
                    }
                    s.execute(Command::SetRelationship {
                        predecessor: "A".into(),
                        successor: "B".into(),
                        relationship_type: kind.into(),
                        lag_hours: lag,
                    })
.unwrap();
                    set(&mut s, "B", Some(deadline)).unwrap();
                    s.schedule().unwrap();
                    let rows = &s.state().calculation.as_ref().unwrap().activities;
                    for i in [0, 1] {
                        for (field, value) in expected[i].fields() {
                            assert_eq!(rows[i].values[field], value, "{pk}/{kind}/{lag}/{i}/{field}");
                        }
                    }
                }
            }
        }
    }
}
fn set(s: &mut Session, id: &str, date: Option<&str>) -> Result<(), String> {
    s.execute(Command::MandatoryStart {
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
        "mandatory-start-{}.db",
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
        vec![json!({"kind":"sam_start_on_or_after_v1","date":"2026-11-10 08:00","extra":true})],
        vec![json!({"kind":"sam_start_on_or_after_v1","date":"2026-11-10 08:00"}); 2],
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
    // On the rules (CONSTRAINTS-2, validate_compat_constraint_edit) a start milestone takes
    // start-side constraints; the legacy refusal of every milestone constraint is retired.
    let mut doc = original.clone();
    doc.input.activities[2].activity_type = "start_milestone".into();
    doc.input.activities[2].duration_hours = sam_domain::schedule::Hours::from_whole(0);
    let mut s = Session::new(doc).unwrap();
    set(&mut s, "D", Some("2026-11-10 08:00")).unwrap();
    s.schedule().unwrap();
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
