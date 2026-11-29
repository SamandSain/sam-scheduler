use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
fn spec() -> Value {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/compat-results/progress-signed-reservation-v2.json"
))
.unwrap()
}
fn setup() -> Session {
    let spec = spec();
    let c = &spec["selection"];
    let mut s = Session::new(
        new_document(
            "SIGNED",
            "Signed progress",
            c["planned_start"].as_str().unwrap(),
)
.unwrap(),
)
.unwrap();
    apply(&mut s,json!({"command":"project_details","name":"Signed progress","planned_start":c["planned_start"],"data_date":c["data_date"]})).unwrap();
    for a in c["activities"].as_array().unwrap() {
        apply(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":a[0],"name":a[0],"wbs":"ROOT","duration_hours":a[1]})).unwrap();
        if a[2] != "not_started" {
            apply(&mut s,json!({"command":"activity_progress","id":a[0],"status":a[2],"actual_start":a[3],"actual_finish":a[4],"remaining_duration_hours":a[5]})).unwrap();
        }
    }
    for r in c["links"].as_array().unwrap() {
        apply(&mut s,json!({"command":"add_relationship","predecessor":r[0],"successor":r[1],"relationship_type":"FS","lag_hours":r[2]})).unwrap();
    }
    s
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
#[test]
fn signed_completed_release_remaining_network_and_float() {
    let mut s = setup();
    let before = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(before, json!(s.document()));
    let spec = spec();
    let rows = &s.state().calculation.as_ref().unwrap().activities;
    for row in rows {
        // The rules' values (compat_expected, compat_basis in the fixture): completed A takes its bounds, the data date, as early and late dates.
        for (field, expected) in spec["fields"].as_array().unwrap().iter().zip(
            spec["selection"]["compat_expected"][&row.key.activity]
.as_array()
.unwrap(),
) {
            assert_eq!(
                row.values[field.as_str().unwrap()],
                expected.as_str().unwrap(),
                "{} {field}",
                row.key.activity
);
        }
    }
    let mut doc = s.document().clone();
    doc.input.activities.reverse();
    doc.input.relationships.reverse();
    assert_eq!(
        json!(sam_engine::calculate(&doc.input, &doc.settings).unwrap()),
        json!(rows)
);
    // X-A1: the XER writer carries progress, so a progressed project now exports.
    assert!(sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").is_ok());
}
#[test]
fn actual_release_boundary_and_atomic_repair_with_history() {
    let mut s = setup();
    s.schedule().unwrap();
    let before = json!(s.state());
    // Since Run 7 E1/E3 the project is on the rules: a start before the signed release is taken as
    // entered (Retained Logic schedules it) and only the historical diagnostic names the release,
    // counted in work hours. Sam's retired engine refused the edit.
    apply(&mut s, started("B", "2026-11-10 09:00")).unwrap();
    let diagnostic = sam_engine::validate_progress_sequence(&s.document().input).unwrap_err();
    assert!(diagnostic.contains("10-Nov-26 10:00 (A finish - 2h lag)"), "{diagnostic}");
    assert!(s.undo());
    assert_eq!(before, json!(s.state()));
    // An Actual Start after the Data Date (13:00) cannot be true: refused, nothing written.
    assert!(refused(&mut s, started("B", "2026-11-10 14:00")).contains("Data Date"));
    let mut changed = started("B", "2026-11-10 10:00");
    changed["remaining_duration_hours"] = json!(3);
    apply(&mut s, changed).unwrap();
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(before, json!(s.state()));
    assert!(s.redo());
    s.schedule().unwrap();
    assert_eq!(
        s.document().input.activities[1].actual_start.as_deref(),
        Some("2026-11-10 10:00")
);
}
#[test]
fn unfinished_predecessor_still_holds_started_successor_with_lead() {
    let mut s = setup();
    s.schedule().unwrap();
    // C started while its predecessor B is unfinished. Sam's retired engine refused it ("B must be
    // marked Finished"); on the rules (Run 7 E1/E3) the start is kept as entered and Retained
    // Logic holds C's remaining work behind B instead.
    apply(&mut s, started("C", "2026-11-10 13:00")).unwrap();
    let input = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), input, "the Schedule never moves the actuals");
    let c = s.state().calculation.as_ref().unwrap().activities.iter().find(|r| r.key.activity == "C").unwrap();
    assert!(c.values["early_start_date"].as_str() > "2026-11-10 13:00", "C waits for B: {:?}", c.values);
}
#[test]
fn signed_progress_edits_are_taken_one_at_a_time_and_a_future_finish_is_refused() {
    // B and D start before their signed releases. Sam's retired engine refused the Schedule and
    // every repair that left or made a conflict; on the rules (Run 7 E1/E3) ordering against
    // predecessors is the Schedule Options' business (Retained Logic), so each edit is taken as
    // entered and the network schedules after each one. Only dates that cannot be true are refused.
    let mut s = setup();
    for id in ["B", "D"] {
        let mut stage = started(id, "2026-11-10 08:00");
        stage["command"] = json!("activity_progress");
        apply(&mut s, stage).unwrap();
    }
    apply(&mut s,json!({"command":"add_relationship","predecessor":"A","successor":"D","relationship_type":"FS","lag_hours":-2})).unwrap();
    apply(&mut s, started("B", "2026-11-10 09:00")).unwrap();
    s.schedule().unwrap();
    apply(&mut s, started("B", "2026-11-10 08:00")).unwrap();
    let finish = |at| json!({"command":"repair_activity_progress","id":"A","status":"completed","actual_start":"2026-11-09 08:00","actual_finish":at,"remaining_duration_hours":0});
    // A finish at the Data Date is possible; one after it is not, and writes nothing.
    apply(&mut s, finish("2026-11-10 13:00")).unwrap();
    s.schedule().unwrap();
    assert!(refused(&mut s, finish("2026-11-10 14:00")).contains("Data Date"));
    apply(&mut s, finish("2026-11-10 11:00")).unwrap();
    apply(&mut s, started("D", "2026-11-10 09:00")).unwrap();
    s.schedule().unwrap();
    assert_eq!(s.document().input.activities[3].actual_start.as_deref(), Some("2026-11-10 09:00"));
}
#[test]
fn completed_all_rows_still_validate_signed_sequence() {
    let mut s = setup();
    let mut doc = s.document().clone();
    doc.input.activities.retain(|a| a.id == "A" || a.id == "B");
    doc.input.relationships.retain(|r| r.predecessor == "A");
    doc.activity_names.retain(|id, _| id == "A" || id == "B");
    doc.input.activities[1].status = "completed".into();
    doc.input.activities[1].actual_finish = Some("2026-11-10 11:00".into());
    doc.input.activities[1].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
    s = Session::new(doc).unwrap();
    s.schedule().unwrap();
    assert!(
        s.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.all(|r| r.values["total_float_hr_cnt"].is_empty())
);
    // A finished B moved before its signed release (10:00) is taken on the rules (Run 7 E1/E3);
    // only the historical diagnostic names it. Sam's retired engine refused the repair.
    apply(&mut s,json!({"command":"repair_activity_progress","id":"B","status":"completed","actual_start":"2026-11-10 09:00","actual_finish":"2026-11-10 11:00","remaining_duration_hours":0})).unwrap();
    assert!(sam_engine::validate_progress_sequence(&s.document().input).unwrap_err().contains("Out-of-sequence"));
    s.schedule().unwrap();
    // A finish before its start cannot be true: refused, nothing written.
    assert!(refused(&mut s,json!({"command":"repair_activity_progress","id":"B","status":"completed","actual_start":"2026-11-10 11:00","actual_finish":"2026-11-10 10:00","remaining_duration_hours":0})).contains("Actual Finish must be after Actual Start"));
}
#[test]
fn subtract_across_weekend_and_gap_uses_work_hours_not_elapsed_time() {
    let base = setup();
    for (finish, lag, release, too_early) in [
        (
            "2026-11-09 08:00",
            -2,
            "2026-11-06 15:00",
            "2026-11-06 14:00",
),
        (
            "2026-11-08 12:00",
            -1,
            "2026-11-06 16:00",
            "2026-11-06 15:00",
),
        (
            "2026-11-10 13:00",
            -1,
            "2026-11-10 11:00",
            "2026-11-10 10:00",
),
    ] {
        let mut doc = base.document().clone();
        doc.input.activities[0].actual_start = Some("2026-11-05 08:00".into());
        doc.input.activities[0].actual_finish = Some(finish.into());
        doc.input.activities[1].actual_start = Some(release.into());
        doc.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(lag);
        let mut s = Session::new(doc).unwrap();
        s.schedule().unwrap();
        // The signed release subtracts work hours, not elapsed time: B at the release is in
        // sequence and an hour earlier is not, as the historical diagnostic counts it. On the
        // rules (Run 7 E1/E3) the earlier start is taken as entered rather than refused.
        assert!(sam_engine::validate_progress_sequence(&s.document().input).is_ok(), "{release}");
        apply(&mut s, started("B", too_early)).unwrap();
        assert!(sam_engine::validate_progress_sequence(&s.document().input).unwrap_err().contains("Out-of-sequence"), "{too_early}");
        s.schedule().unwrap();
    }
}
#[test]
fn mixed_signed_completed_releases_choose_max_and_keep_guards() {
    let mut doc = setup().document().clone();
    doc.input.activities[1].status = "not_started".into();
    doc.input.activities[1].actual_start = None;
    doc.input.activities[1].remaining_duration_hours = None;
    doc.input.activities[3].status = "completed".into();
    doc.input.activities[3].actual_start = Some("2026-11-09 08:00".into());
    doc.input.activities[3].actual_finish = Some("2026-11-10 12:00".into());
    doc.input.activities[3].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
    let mut s = Session::new(doc).unwrap();
    apply(&mut s,json!({"command":"add_relationship","predecessor":"D","successor":"B","relationship_type":"FS","lag_hours":2})).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_start_date"],
        "2026-11-10 15:00"
);
    // SS takes progress since B02; FF and SF since Run 7 E3 (the passes calculate progressed
    // finish links; the refusal belonged to Sam's retired engine).
    for kind in ["FF", "SF"] {
        let mut doc = s.document().clone();
        doc.input.relationships[0].relationship_type = kind.into();
        assert!(sam_engine::calculate(&doc.input, &doc.settings).is_ok(), "{kind}");
    }
    // A lag beyond the calculation horizon is still refused, with nothing written.
    refused(
        &mut s,
        json!({"command":"set_relationship_lag","predecessor":"A","successor":"B","lag_hours":-87841}),
);
}
