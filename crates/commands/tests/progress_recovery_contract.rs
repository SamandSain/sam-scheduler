//! Progress entered out of sequence and corrected afterwards (the former recovery workflow).
//!
//! Since Run 7 E1 a new project is on the rules, and since E3 every progress edit, a Repair
//! included, goes through the checks on every project: ordering against predecessors is the
//! Schedule Options' business (Retained Logic, Progress Override), so out-of-sequence progress is
//! taken and scheduled instead of refused (engine progress.rs, validate_progress_repair_for). The
//! retired engine's sequence refusals and repair guidance went with it. What stays refused is data
//! that cannot be true (an actual date after the Data Date, a finish before its start), and an
//! unrecognised record is kept and never calculated around. Every refusal writes nothing.
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
/// A (8 h) finished Monday -FS 6 h-> B (8 h) started Tuesday 08:00 with 4 h left, and the same for
/// C and D. Data Date Tuesday; calendar 08:00-12:00, 13:00-17:00.
fn setup() -> Session {
    let mut s = Session::new(new_document("REC", "Recovery", "2026-11-09 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"project_details","name":"Recovery","planned_start":"2026-11-09 08:00","data_date":"2026-11-10 13:00"})).unwrap();
    for id in ["A", "B", "C", "D"] {
        apply(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8})).unwrap();
        let pred = id == "A" || id == "C";
        apply(&mut s,json!({"command":"activity_progress","id":id,"status":if pred {"completed"} else {"in_progress"},"actual_start":if pred {"2026-11-09 08:00"} else {"2026-11-10 08:00"},"actual_finish":if pred {Some("2026-11-09 17:00")} else {None},"remaining_duration_hours":if pred {0} else {4}})).unwrap();
    }
    for (p, c) in [("A", "B"), ("C", "D")] {
        apply(&mut s,json!({"command":"add_relationship","predecessor":p,"successor":c,"relationship_type":"FS","lag_hours":6})).unwrap();
    }
    assert!(sam_commands::uses_compat_rules(s.document()));
    s
}
fn reset(id: &str) -> Value {
    json!({"command":"repair_activity_progress","id":id,"status":"not_started","actual_start":null,"actual_finish":null,"remaining_duration_hours":8})
}
fn started(id: &str, at: &str) -> Value {
    json!({"command":"repair_activity_progress","id":id,"status":"in_progress","actual_start":at,"actual_finish":null,"remaining_duration_hours":4})
}
fn refused(s: &mut Session, v: Value) -> String {
    let before = json!(s.state());
    let error = apply(s, v).unwrap_err();
    assert_eq!(before, json!(s.state()));
    error
}
fn row(s: &Session, id: &str, field: &str) -> String {
    s.state().calculation.as_ref().unwrap().activities.iter().find(|r| r.key.activity == id).unwrap().values[field].clone()
}
#[test]
fn out_of_sequence_progress_schedules_and_resets_keep_unrelated_input() {
    let mut s = setup();
    let before = s.document().clone();
    // B and D started before their lag released them: the rules schedule them as they stand
    // and the calculation never moves the actuals.
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), json!(before));
    apply(&mut s, reset("B")).unwrap();
    assert_eq!(json!(s.document().input.activities[3]), json!(before.input.activities[3]));
    assert_eq!(json!(s.document().input.relationships), json!(before.input.relationships));
    assert_eq!(json!(s.document().source_xer), json!(before.source_xer));
    assert!(s.undo());
    assert_eq!(json!(s.document()), json!(before));
    assert!(s.redo());
    apply(&mut s, reset("D")).unwrap();
    s.schedule().unwrap();
    // A finished Monday 17:00; 6 working hours of lag end Tuesday 15:00, after the Data Date.
    // D (8 h) then runs Tuesday 15:00 to Wednesday 15:00.
    assert_eq!(row(&s, "B", "early_start_date"), "2026-11-10 15:00");
    assert_eq!(row(&s, "D", "early_end_date"), "2026-11-11 15:00");
    // Progress is written since X-A1 and B08.
    assert!(sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").is_ok());
    // Starting B again before its release is taken as entered.
    apply(&mut s, started("B", "2026-11-10 08:00")).unwrap();
    assert_eq!(s.document().input.activities[1].actual_start.as_deref(), Some("2026-11-10 08:00"));
}
#[test]
fn progress_edits_are_taken_and_a_future_actual_is_refused() {
    let mut s = setup();
    apply(&mut s, started("B", "2026-11-10 09:00")).unwrap();
    s.schedule().unwrap();
    // A repeat, and a start earlier again, are plain progress entries now.
    apply(&mut s, started("B", "2026-11-10 09:00")).unwrap();
    apply(&mut s, started("B", "2026-11-10 08:00")).unwrap();
    // An Actual Start after the Data Date (13:00) cannot be true: refused, nothing written.
    assert!(refused(&mut s, started("B", "2026-11-10 15:00")).contains("Data Date"));
    // Resetting the finished predecessor, then restarting B, are taken; the network still schedules.
    apply(&mut s, reset("A")).unwrap();
    apply(&mut s, reset("B")).unwrap();
    apply(&mut s, started("B", "2026-11-10 09:00")).unwrap();
    s.schedule().unwrap();
}
#[test]
fn resetting_a_finished_predecessor_of_a_started_activity_is_taken() {
    let mut s = setup();
    // B finished and linked to D: resetting B leaves D started ahead of an unstarted predecessor,
    // which Retained Logic schedules (no refusal since E3).
    apply(&mut s,json!({"command":"activity_progress","id":"B","status":"completed","actual_start":"2026-11-09 08:00","actual_finish":"2026-11-09 17:00","remaining_duration_hours":0})).unwrap();
    apply(&mut s,json!({"command":"add_relationship","predecessor":"B","successor":"D","relationship_type":"FS","lag_hours":0})).unwrap();
    let d = json!(s.document().input.activities[3]);
    apply(&mut s, reset("B")).unwrap();
    assert_eq!(json!(s.document().input.activities[3]), d);
    s.schedule().unwrap();
}
#[test]
fn an_unfinished_predecessor_completes_and_a_finish_before_its_start_is_refused() {
    let mut s = setup();
    apply(&mut s,json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2026-11-09 08:00","actual_finish":null,"remaining_duration_hours":1})).unwrap();
    s.schedule().unwrap();
    apply(&mut s,json!({"command":"repair_activity_progress","id":"A","status":"completed","actual_start":"2026-11-09 08:00","actual_finish":"2026-11-09 17:00","remaining_duration_hours":0})).unwrap();
    s.schedule().unwrap();
    apply(&mut s, reset("B")).unwrap();
    s.schedule().unwrap();
    // A finish before its start cannot be true: refused, nothing written.
    let error = refused(&mut s, json!({"command":"repair_activity_progress","id":"A","status":"completed","actual_start":"2026-11-09 08:00","actual_finish":"2026-11-09 08:00","remaining_duration_hours":0}));
    assert!(error.contains("Actual Finish must be after Actual Start"), "{error}");
}
#[test]
fn finish_links_are_taken_and_unrecognised_records_are_kept_and_never_calculated_around() {
    let base = setup();
    for variant in 0..4 {
        let mut doc = base.document().clone();
        match variant {
            0 => doc.input.relationships[0].relationship_type = "FF".into(),
            1 => doc.input.relationships[0].relationship_type = "SS".into(),
            2 => doc.input.calendar.exceptions.push(json!({"unknown":true})),
            _ => {
                doc.input.activities[2].status = "not_started".into();
                doc.input.activities[2].actual_start = None;
                doc.input.activities[2].actual_finish = None;
                doc.input.activities[2].remaining_duration_hours = None;
                doc.input.activities[2]
.constraints
.push(json!({"unknown":true}));
            }
        }
        // Since E3 the passes take progressed FF and SS links, so the reset and the Schedule are taken.
        if variant < 2 {
            let mut s = Session::new(doc).unwrap();
            apply(&mut s, reset("B")).unwrap();
            s.schedule().unwrap();
            continue;
        }
        // An unrecognised calendar or constraint record is never edited away or calculated around.
        // only; calendar exceptions are read only by the calculation and the calendar edits), an
        // edit that does not touch the record is taken and leaves it as it was, and the Schedule
        // refuses rather than calculate around it, writing nothing.
        let mut s = Session::new(doc).unwrap_or_else(|e| panic!("variant {variant}: the project opens and keeps the record: {e}"));
        let opened = s.document().clone();
        apply(&mut s, reset("B")).unwrap_or_else(|e| panic!("variant {variant}: resetting B leaves the record alone and is taken: {e}"));
        let doc = s.document();
        let b = &doc.input.activities[1];
        assert_eq!((b.id.as_str(), b.status.as_str(), b.actual_start.as_deref(), b.actual_finish.as_deref()), ("B", "not_started", None, None), "variant {variant}");
        assert!(b.remaining_duration_hours.is_none(), "variant {variant}: a reset activity keeps no remaining duration");
        for i in [0, 2, 3] {
            assert_eq!(json!(doc.input.activities[i]), json!(opened.input.activities[i]), "variant {variant}: the reset changes only B");
        }
        assert_eq!(json!(doc.input.calendar), json!(opened.input.calendar), "variant {variant}");
        assert_eq!(json!(doc.input.relationships), json!(opened.input.relationships), "variant {variant}");
        if variant == 2 {
            assert!(doc.input.calendar.exceptions.contains(&json!({"unknown":true})));
        } else {
            assert!(doc.input.activities[2].constraints.contains(&json!({"unknown":true})));
        }
        let before = json!(s.state());
        let error = s.schedule().unwrap_err().to_lowercase();
        assert!(error.contains("unrecognized") || error.contains("opaque"), "variant {variant}: {error}");
        assert_eq!(json!(s.state()), before);
    }
}

#[test]
fn a_moved_predecessor_finish_is_taken_and_a_future_finish_is_refused() {
    let mut s = setup();
    let completed = |finish| json!({"command":"repair_activity_progress","id":"A","status":"completed","actual_start":"2026-11-09 08:00","actual_finish":finish,"remaining_duration_hours":0});
    // A finish moved later (still before the Data Date) or earlier is a plain progress entry now.
    apply(&mut s, completed("2026-11-10 09:00")).unwrap();
    s.schedule().unwrap();
    apply(&mut s, completed("2026-11-09 16:00")).unwrap();
    s.schedule().unwrap();
    // A finish after the Data Date cannot be true: refused, nothing written.
    assert!(refused(&mut s, completed("2026-11-10 14:00")).contains("Data Date"));
}

#[test]
fn out_of_sequence_progress_never_blocks_an_unrelated_edit() {
    let base = setup();
    let mut doc = base.document().clone();
    doc.input.activities[3].duration_hours = sam_domain::schedule::Hours::from_whole(12);
    doc.input.relationships[1].lag_hours = sam_domain::schedule::SignedHours::from_whole(7);
    let mut s = Session::new(doc).unwrap();
    // Out-of-sequence progress elsewhere never blocks an edit: D restarts as entered, and an
    // unrelated activity is added and reset without any guidance about B or D.
    apply(&mut s, started("D", "2026-11-10 08:00")).unwrap();
    apply(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":"E","name":"Unrelated","wbs":"ROOT","duration_hours":8})).unwrap();
    apply(&mut s, reset("E")).unwrap();
    apply(&mut s,json!({"command":"repair_activity_progress","id":"D","status":"not_started","actual_start":null,"actual_finish":null,"remaining_duration_hours":12})).unwrap();
    s.schedule().unwrap();
    // C finished Monday 17:00; 7 working hours of lag end Tuesday 16:00, after the Data Date.
    assert_eq!(row(&s, "D", "early_start_date"), "2026-11-10 16:00");
}

#[test]
fn imported_source_and_opaque_bytes_survive_repair_with_exports_guarded() {
    let base = setup();
    let mut clean = base.document().clone();
    clean.input.project.data_date = clean.input.project.planned_start.clone();
    for r in &mut clean.input.relationships {
        r.lag_hours = sam_domain::schedule::SignedHours::from_whole(0);
    }
    for a in &mut clean.input.activities {
        a.status = "not_started".into();
        a.actual_start = None;
        a.actual_finish = None;
        a.remaining_duration_hours = None;
    }
    let mut raw = sam_exchange::project_export::export(&clean, "2026-11-07", "CAD")
.unwrap()
.bytes;
    let end = raw.windows(2).position(|b| b == b"%E").unwrap();
    raw.splice(
        end..end,
        b"%T\tPRIVATE_UNKNOWN\r\n%F\titem\r\n%R\tKEEP-REPAIR\r\n"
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
    let mut doc = preview.document;
    doc.input.project.data_date = base.document().input.project.data_date.clone();
    for a in &mut doc.input.activities {
        let original = base
.document()
.input
.activities
.iter()
.find(|row| row.id == a.id)
.unwrap();
        a.status = original.status.clone();
        a.actual_start = original.actual_start.clone();
        a.actual_finish = original.actual_finish.clone();
        a.remaining_duration_hours = original.remaining_duration_hours;
    }
    for r in &mut doc.input.relationships {
        r.lag_hours = sam_domain::schedule::SignedHours::from_whole(6);
    }
    let mut s = Session::new(doc).unwrap();
    apply(&mut s, reset("B")).unwrap();
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, raw);
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
    apply(&mut s, reset("D")).unwrap();
    assert!(
        s.schedule()
.unwrap_err()
.contains("Unmodeled table PRIVATE_UNKNOWN")
);
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, raw);
}
