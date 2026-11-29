#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod compat_hours { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/compat_hours.rs")); }
use sam_commands::{Command, Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};

fn typed(old: Option<&str>, id: &str, kind: &str, hours: u32) -> Command {
    Command::UpsertTypedActivity {
        previous_id: old.map(str::to_owned),
        id: id.into(),
        name: id.into(),
        wbs: "ROOT".into(),
        duration_hours: hours,
        activity_type: kind.into(),
    }
}
fn setup() -> Session {
    Session::new(new_document("MILES", "Milestones", "2026-11-09 08:00").unwrap()).unwrap()
}
fn link(pred: &str, succ: &str, kind: &str, lag: i32) -> Command {
    Command::AddRelationship {
        predecessor: pred.into(),
        successor: succ.into(),
        relationship_type: kind.into(),
        lag_hours: lag,
    }
}
#[test]
fn frozen_selection_events_float_and_order_independence() {
    let spec: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic/milestones-selection.json"
))
.unwrap();
    let case = &spec["selection"];
    let mut s = setup();
    for a in case["activities"].as_array().unwrap() {
        s.execute(typed(
            None,
            a[0].as_str().unwrap(),
            a[1].as_str().unwrap(),
            a[2].as_u64().unwrap() as u32,
))
.unwrap();
    }
    for r in case["links"].as_array().unwrap() {
        s.execute(link(
            r[0].as_str().unwrap(),
            r[1].as_str().unwrap(),
            r[2].as_str().unwrap(),
            r[3].as_i64().unwrap() as i32,
))
.unwrap();
    }
    s.schedule().unwrap();
    let results = &s.state().calculation.as_ref().unwrap().activities;
    for row in results {
        // The rules' values (compat_expected, compat_basis in the fixture): a finish milestone's late date is the previous working finish.
        for (field, expected) in spec["expectation_order"]
.as_array()
.unwrap()
.iter()
.zip(case["compat_expected"][&row.key.activity].as_array().unwrap())
        {
            assert_eq!(
                row.values[field.as_str().unwrap()],
                expected.as_str().unwrap(),
                "{}/{field}",
                row.key.activity
);
        }
    }
    let mut doc = s.document().clone();
    doc.input.activities.reverse();
    doc.input.relationships.reverse();
    let mut reversed = Session::new(doc).unwrap();
    reversed.schedule().unwrap();
    assert_eq!(
        json!(results),
        json!(reversed.state().calculation.as_ref().unwrap().activities)
);
}
#[test]
fn type_duration_atomic_conversion_undo_reopen_conflict_and_refusals() {
    let mut s = setup();
    s.execute(typed(None, "A", "task_dependent", 8)).unwrap();
    s.schedule().unwrap();
    let original = json!(s.state());
    for cmd in [
        typed(Some("A"), "A", "finish_milestone", 8),
        typed(Some("A"), "A", "unknown", 0),
        typed(Some("missing"), "A", "finish_milestone", 0),
    ] {
        assert!(s.execute(cmd).is_err());
        assert_eq!(json!(s.state()), original);
    }
    s.execute(typed(Some("A"), "A", "finish_milestone", 0))
.unwrap();
    assert!(s.state().calculation.is_none());
    s.schedule().unwrap();
    let r = &s.state().calculation.as_ref().unwrap().activities[0].values;
    assert_eq!(r["early_start_date"], "2026-11-09 08:00");
    assert_eq!(r["early_end_date"], r["early_start_date"]);
    assert!(s.undo());
    assert!(s.undo());
    assert_eq!(json!(s.state()), original);
    assert!(s.redo());
    let before = json!(s.state());
    assert!(
        s.execute(Command::UpsertActivity {
            previous_id: Some("A".into()),
            id: "A".into(),
            name: "rename".into(),
            wbs: "ROOT".into(),
            duration_hours: 1
        })
.is_err()
);
    assert_eq!(json!(s.state()), before);
    let _test_temp = test_temp::TempDir::new();
    let root = _test_temp.path();
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join(format!(
        "milestones-{}.db",
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut db = Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "MILES").unwrap();
    s.execute(typed(Some("A"), "A", "start_milestone", 0))
.unwrap();
    s.save(&mut db).unwrap();
    stale
.execute(typed(Some("A"), "A", "task_dependent", 2))
.unwrap();
    assert!(stale.save(&mut db).unwrap_err().contains("conflict"));
    let mut opened = Session::open(&db, "MILES").unwrap();
    assert_eq!(
        opened.document().input.activities[0].activity_type,
        "start_milestone"
);
    opened
.execute(typed(Some("A"), "A", "task_dependent", 2))
.unwrap();
    opened.schedule().unwrap();
    for field in [
        "resources",
        "constraints",
        "actual_start",
        "actual_finish",
        "expected_finish",
        "status",
        "type",
    ] {
        let mut value = json!(opened.document());
        value["input"]["activities"][0][field] = match field {
            "resources" | "constraints" => json!([{"unknown":"retain"}]),
            "status" => json!("in_progress"),
            "type" => json!("opaque_type"),
            _ => json!("2026-11-09 08:00"),
        };
        // On the rules opening refuses inconsistent progress and an unknown activity
        // type (validate_activity_admission), so these never reach the edit.
        if matches!(field, "actual_start" | "actual_finish" | "status" | "type") {
            assert!(Session::new(serde_json::from_value(value).unwrap()).is_err(), "{field}");
            continue;
        }
        let mut guarded = Session::new(serde_json::from_value(value).unwrap()).unwrap();
        // r19: a constraint stays with the activity through a type change, so an
        // unrecognized constraint is carried over untouched instead of refusing the conversion.
        if field == "constraints" {
            guarded.execute(typed(Some("A"), "A", "finish_milestone", 0)).unwrap();
            assert_eq!(guarded.document().input.activities[0].constraints, vec![json!({"unknown":"retain"})]);
            continue;
        }
        let before = json!(guarded.state());
        assert!(
            guarded
.execute(typed(Some("A"), "A", "finish_milestone", 0))
.is_err(),
            "{field}"
);
        assert_eq!(json!(guarded.state()), before);
    }
    drop(db);
    std::fs::remove_file(path).unwrap();
}
#[test]
fn source_archive_and_xer_guards_survive_conversion_and_id_edit() {
    let mut s = setup();
    s.execute(typed(None, "A", "task_dependent", 8)).unwrap();
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD")
.unwrap()
.bytes;
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let preview = sam_exchange::project_import::preview(
        bytes.clone(),
        sam_exchange::TextEncoding::Windows1252,
        context,
)
.unwrap();
    let mut imported = Session::new(preview.document).unwrap();
    let mut command = typed(Some("A"), "M", "finish_milestone", 0);
    if let Command::UpsertTypedActivity { wbs, .. } = &mut command {
        *wbs = imported.document().input.activities[0].wbs.clone();
    }
    imported.execute(command).unwrap();
    imported.schedule().unwrap();
    assert_eq!(
        imported.document().source_xer.as_ref().unwrap().bytes,
        bytes
);
    assert_eq!(imported.document().activity_source_codes["M"], "A");
    assert!(sam_exchange::source_names::export(imported.document()).is_err());
    assert!(sam_exchange::source_codes::export(imported.document()).is_err());
    assert!(
        sam_exchange::project_export::export(imported.document(), "2026-11-07", "CAD").is_err()
);
    s.execute(typed(Some("A"), "A", "start_milestone", 0))
.unwrap();
    // Milestones are written (TT_Mile) since A7-NETWORK-2.
    assert!(sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").is_ok());
}

#[test]
fn exhaustive_event_slots_check_mixed_types_signed_lag_and_float() {
    // Expected dates and floats from the 22.12 release rules on an explicit work-hour list
    // (test-support/compat_hours.rs, never the engine's calendar): weekdays 08:00-12:00, Tuesday 10
    // November closed, Saturday-14:00. The civil-slot expectations of SAM's retired
    // own rules ended with E1/E3; compares work positions.
    let cal = compat_hours::Hours::nov_2026(&[8, 9, 10, 11], &["2026-11-10"], &[("2026-11-14", &[10, 11, 12, 13])]);
    for pk in ["task_dependent", "start_milestone", "finish_milestone"] {
        for sk in ["task_dependent", "start_milestone", "finish_milestone"] {
            for kind in ["FS", "SS", "FF", "SF"] {
                for lag in [-2, 0, 2] {
                    let expected = compat_hours::schedule(
                        &cal,
                        "2026-11-09 08:00",
                        &[
                            compat_hours::Act { kind: compat_hours::Kind::from_name(pk, 1), constraint: None },
                            compat_hours::Act { kind: compat_hours::Kind::from_name(sk, 1), constraint: None },
                            compat_hours::task(20),
                        ],
                        &[compat_hours::Link { pred: 0, succ: 1, kind, lag: lag.into() }],
);
                    let mut s = setup();
                    for (id, k) in [("A", pk), ("B", sk)] {
                        s.execute(typed(
                            None,
                            id,
                            k,
                            if k == "task_dependent" { 1 } else { 0 },
))
.unwrap();
                    }
                    s.execute(typed(None, "C", "task_dependent", 20)).unwrap();
                    let mut cal = s.document().input.calendar.clone();
                    cal.work_intervals = vec![["08:00".into(), "12:00".into()]];
                    cal.exceptions = vec![
                        json!({"kind":"sam_dated_override_v1","date":"2026-11-10","work_intervals":[]}),
                        json!({"kind":"sam_dated_override_v1","date":"2026-11-14","work_intervals":[["10:00","14:00"]]}),
                    ];
                    s.execute(Command::CalendarUpdate { calendar: cal })
.unwrap();
                    s.execute(link("A", "B", kind, lag)).unwrap();
                    s.schedule().unwrap();
                    let results = &s.state().calculation.as_ref().unwrap().activities;
                    for index in [0, 1] {
                        for (field, value) in expected[index].fields() {
                            assert_eq!(
                                results[index].values[field], value,
                                "{pk}/{sk}/{kind}/{lag}/{index}/{field}"
);
                        }
                    }
                }
            }
        }
    }
}
