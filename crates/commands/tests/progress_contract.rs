#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
fn progress(
    id: &str,
    status: &str,
    start: Option<&str>,
    finish: Option<&str>,
    remaining: u32,
) -> Value {
    json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining})
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("PROG", "Progress", "2026-11-09 08:00").unwrap()).unwrap();
    cmd(&mut s,json!({"command":"project_details","name":"Progress","planned_start":"2026-11-09 08:00","data_date":"2026-11-10 13:00"})).unwrap();
    for (id, hours) in [("A", 8), ("B", 16), ("C", 4), ("D", 2)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: id.into(),
            wbs: "ROOT".into(),
            duration_hours: hours,
        })
.unwrap();
    }
    for (pred, succ) in [("A", "B"), ("B", "C")] {
        s.execute(Command::Link {
            predecessor: pred.into(),
            successor: succ.into(),
        })
.unwrap();
    }
    s
}
#[test]
fn frozen_progress_selection_and_originals() {
    let spec: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/compat-results/progress-reservation.json")).unwrap();
    let mut s = setup();
    cmd(
        &mut s,
        progress(
            "A",
            "completed",
            Some("2026-11-09 08:00"),
            Some("2026-11-09 17:00"),
            0,
),
)
.unwrap();
    cmd(
        &mut s,
        progress("B", "in_progress", Some("2026-11-10 08:00"), None, 6),
)
.unwrap();
    let input = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(input, json!(s.document()));
    let results = &s.state().calculation.as_ref().unwrap().activities;
    // The rules' values (compat_expected, compat_basis in the fixture): completed A takes the data date
    // as its early and late dates under Retained Logic.
    for row in results {
        for (field, expected) in spec["fields"].as_array().unwrap().iter().zip(
            spec["selection"]["compat_expected"][&row.key.activity]
.as_array()
.unwrap(),
) {
            assert_eq!(
                row.values[field.as_str().unwrap()],
                expected.as_str().unwrap(),
                "{}/{field}",
                row.key.activity
);
        }
    }
    assert_eq!(s.document().input.activities[1].duration_hours, sam_domain::schedule::Hours::from_whole(16));
    assert_eq!(results[1].values["remain_drtn_hr_cnt"], "6");
    // The calculation writes the calculated fields (the retired engine also copied the actual
    // dates into its rows); the actuals stay exactly in the stored input.
    assert_eq!(s.document().input.activities[1].actual_start.as_deref(), Some("2026-11-10 08:00"));
    assert_eq!(s.document().input.activities[0].actual_finish.as_deref(), Some("2026-11-09 17:00"));
    let mut doc = s.document().clone();
    doc.input.activities.reverse();
    doc.input.relationships.reverse();
    assert_eq!(
        json!(sam_engine::calculate(&doc.input, &doc.settings).unwrap()),
        json!(results)
);
}
#[test]
fn atomic_progress_state_undo_reopen_conflict() {
    let mut s = setup();
    s.schedule().unwrap();
    let before = json!(s.state());
    for v in [
        progress("missing", "not_started", None, None, 8),
        progress("A", "in_progress", None, None, 1),
        progress("A", "in_progress", Some("2026-11-11 08:00"), None, 4),
        // A minute Actual Start (08:30) is valid on the rules new projects use (Run 7 E1), so it
        // is no longer in this refused list; progress_widening_contract keeps it exactly.
        progress("A", "not_started", None, None, 4),
        progress(
            "A",
            "completed",
            Some("2026-11-09 08:00"),
            Some("2026-11-09 08:00"),
            0,
),
        progress(
            "A",
            "completed",
            Some("2026-11-09 08:00"),
            Some("2026-11-09 17:00"),
            1,
),
        progress("A", "physical", None, None, 8),
    ] {
        assert!(cmd(&mut s, v).is_err());
        assert_eq!(json!(s.state()), before);
    }
    // An In Progress activity with Remaining Duration 0 is accepted, as the standard behaviour holds it (187 activities in 101 the 25.12 release exports;
    let mut zero_left = Session::new(s.document().clone()).unwrap();
    cmd(&mut zero_left, progress("A", "in_progress", Some("2026-11-09 08:00"), None, 0)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(zero_left.document().input.activities[0].status, "in_progress");
    cmd(
        &mut s,
        progress(
            "A",
            "completed",
            Some("2026-11-09 08:00"),
            Some("2026-11-09 17:00"),
            0,
),
)
.unwrap();
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    let completed = json!(s.state());
    // Run 7 E1/E3: a new project is on the rules, which keep recorded actual dates as entered when
    // the Data Date moves before them (Sam's retired engine refused it). The actuals are untouched and
    // Undo restores the earlier state exactly.
    cmd(&mut s,json!({"command":"project_details","name":"No","planned_start":"2026-11-09 08:00","data_date":"2026-11-09 12:00"})).unwrap();
    assert_eq!(s.document().input.project.data_date, "2026-11-09 12:00");
    assert_eq!((s.document().input.activities[0].actual_start.as_deref(), s.document().input.activities[0].actual_finish.as_deref()), (Some("2026-11-09 08:00"), Some("2026-11-09 17:00")));
    assert!(s.undo());
    assert_eq!(json!(s.state()), completed);
    // The original duration of a progressed activity is still retained.
    assert!(
        s.execute(Command::UpsertActivity {
            previous_id: Some("A".into()),
            id: "A".into(),
            name: "A".into(),
            wbs: "ROOT".into(),
            duration_hours: 3
        })
.is_err()
);
    assert_eq!(json!(s.state()), completed);
    let _test_temp = test_temp::TempDir::new();
    let dir = _test_temp.path();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!(
        "progress-{}.db",
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut db = sam_storage::Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "PROG").unwrap();
    // A reopened stored project edits progress only through the reviewed routes; this test is about stale saves.
    stale.allow_direct_family_editing();
    cmd(
        &mut s,
        progress("B", "in_progress", Some("2026-11-10 08:00"), None, 6),
)
.unwrap();
    s.schedule().unwrap();
    s.save(&mut db).unwrap();
    cmd(&mut stale, progress("A", "not_started", None, None, 8)).unwrap();
    assert!(stale.save(&mut db).is_err());
    assert_eq!(
        json!(Session::open(&db, "PROG").unwrap().state()),
        json!(s.state())
);
}
#[test]
fn progress_edges_modes_and_types_on_the_compat_rules_and_an_opaque_assignment_stays_refused() {
    // Run 7 E1/E3: a new project is on the rules, which take out-of-sequence progress (Retained
    // Logic keeps the started successor behind its predecessor), FF and SF links with progress,
    // Progress Override and milestone progress; those refusals belonged to Sam's retired engine.
    // An assignment record SAM does not recognise is still refused, so it is never ignored.
    let mut s = setup();
    cmd(
        &mut s,
        progress("B", "in_progress", Some("2026-11-10 08:00"), None, 6),
)
.unwrap();
    s.schedule().unwrap();
    let b = s.state().calculation.as_ref().unwrap().activities.iter().find(|r| r.key.activity == "B").unwrap();
    let a = s.state().calculation.as_ref().unwrap().activities.iter().find(|r| r.key.activity == "A").unwrap();
    assert!(b.values["early_start_date"] >= a.values["early_end_date"], "Retained Logic keeps B behind A");
    assert_eq!(s.document().input.activities[1].actual_start.as_deref(), Some("2026-11-10 08:00"));
    cmd(
        &mut s,
        progress(
            "A",
            "completed",
            Some("2026-11-09 08:00"),
            Some("2026-11-09 17:00"),
            0,
),
)
.unwrap();
    s.schedule().unwrap();
    let original = s.document().clone();
    // SS takes progress since B02; FF and SF since E3 (the passes calculate progressed finish links).
    for (kind, lag) in [("FF", 0), ("SF", 0)] {
        let mut doc = original.clone();
        doc.input.relationships[0].relationship_type = kind.into();
        doc.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(lag);
        assert!(sam_engine::calculate(&doc.input, &doc.settings).is_ok(), "{kind}");
    }
    let mut doc = original.clone();
    doc.settings.progress_mode = "progress_override".into();
    assert!(sam_engine::calculate(&doc.input, &doc.settings).is_ok());
    // An unrecognised assignment record is refused, never calculated around.
    let mut doc = original.clone();
    doc.input.activities[0]
.resources
.push(json!({"opaque":true}));
    assert!(sam_engine::calculate(&doc.input, &doc.settings).is_err());
    // A finished milestone has one date (rules).
    let mut doc = original.clone();
    doc.input.activities[3].activity_type = "start_milestone".into();
    doc.input.activities[3].duration_hours = sam_domain::schedule::Hours::from_whole(0);
    let mut s = Session::new(doc).unwrap();
    cmd(
        &mut s,
        progress(
            "D",
            "completed",
            Some("2026-11-09 08:00"),
            Some("2026-11-09 08:00"),
            0
)
)
.unwrap();
    assert_eq!(s.document().input.activities[3].status, "completed");
    s.schedule().unwrap();
}

#[test]
fn source_bytes_defaults_and_export_guards() {
    let mut s = setup();
    cmd(&mut s,json!({"command":"project_details","name":"Progress","planned_start":"2026-11-09 08:00","data_date":"2026-11-09 08:00"})).unwrap();
    let original = json!(s.document());
    assert!(
        original["input"]["activities"][0]
.get("remaining_duration_hours")
.is_none()
);
    let raw = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD")
.unwrap()
.bytes;
    let mut raw = raw;
    // Unknown source bytes retained, not interpreted as progress.
    let end = raw.windows(2).position(|w| w == b"%E").unwrap();
    raw.splice(
        end..end,
        b"%T\tPRIVATE_UNKNOWN\r\n%F\titem\r\n%R\tKEEP-ME\r\n"
.iter()
.copied(),
);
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
    let mut imported = Session::new(preview.document).unwrap();
    assert_eq!(
        sam_exchange::source_names::export(imported.document())
.unwrap()
.bytes,
        raw
);
    assert_eq!(
        sam_exchange::source_codes::export(imported.document())
.unwrap()
.bytes,
        raw
);
    cmd(
        &mut imported,
        progress("A", "in_progress", Some("2026-11-09 08:00"), None, 6),
)
.unwrap();
    assert_eq!(imported.document().source_xer.as_ref().unwrap().bytes, raw);
    assert!(sam_exchange::source_names::export(imported.document()).is_err());
    assert!(sam_exchange::source_codes::export(imported.document()).is_err());
    let mut without_source = imported.document().clone();
    without_source.source_xer = None;
    // X-A1: the native writer now carries progress (status, actual start, remaining duration).
    let written = sam_exchange::project_export::export(&without_source, "2026-11-07", "CAD").unwrap().bytes;
    assert!(String::from_utf8_lossy(&written).contains("TK_Active"));
    // Explicit field alone must not sneak through either source edit mode.
    cmd(&mut imported, progress("A", "not_started", None, None, 8)).unwrap();
    let mut explicit = imported.document().clone();
    explicit.input.activities[0].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(8));
    assert!(sam_exchange::source_names::export(&explicit).is_err());
    assert!(sam_exchange::source_codes::export(&explicit).is_err());
    assert_eq!(
        sam_exchange::source_names::export(imported.document())
.unwrap()
.bytes,
        raw
);
}

#[test]
fn schedule_date_atomic_all_finished_and_reset() {
    let mut s = setup();
    s.schedule().unwrap();
    let before = json!(s.state());
    // Run 7 E3 removed the retired engine's "Planned start must not be after the data date": a
    // Data Date before the planned start schedules, and unstarted work still waits for the planned
    // start. Undo restores the earlier state exactly.
    s.schedule_at("2026-11-08 08:00").unwrap();
    assert_eq!(s.document().input.project.data_date, "2026-11-08 08:00");
    assert_eq!(s.state().calculation.as_ref().unwrap().activities[0].values["early_start_date"], "2026-11-09 08:00");
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    s.schedule_at("2026-11-11 13:00").unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[0].values["early_start_date"],
        "2026-11-11 13:00"
);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    for (id, start, finish) in [
        ("A", "2026-11-09 08:00", "2026-11-09 10:00"),
        ("B", "2026-11-09 10:00", "2026-11-09 12:00"),
        ("C", "2026-11-09 13:00", "2026-11-09 15:00"),
        ("D", "2026-11-09 08:00", "2026-11-09 09:00"),
    ] {
        cmd(
            &mut s,
            progress(id, "completed", Some(start), Some(finish), 0),
)
.unwrap();
    }
    s.schedule().unwrap();
    // Completed activities under Retained Logic: both early dates are the latest forward bound, the
    // Data Date (Tuesday 13:00) when nothing later binds, and the floats are blank
    //. Sam's retired engine left them empty.
    for r in &s.state().calculation.as_ref().unwrap().activities {
        assert_eq!((r.values["early_start_date"].as_str(), r.values["total_float_hr_cnt"].as_str()), ("2026-11-10 13:00", ""), "{}", r.key.activity);
    }
    // A Data Date before C's Actual Finish (15:00) was refused by the retired engine; the rules
    // schedule it and keep every actual as entered. Undo restores the earlier state exactly.
    let before = json!(s.state());
    let actuals = json!(s.document().input.activities);
    s.schedule_at("2026-11-09 14:00").unwrap();
    assert_eq!(json!(s.document().input.activities), actuals);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    cmd(&mut s, progress("D", "not_started", None, None, 2)).unwrap();
    assert!(
        s.document().input.activities[3]
.remaining_duration_hours
.is_none()
);
    s.schedule().unwrap();
}
