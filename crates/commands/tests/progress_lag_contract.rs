use sam_commands::{Command, Session, new_document};
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap())
}
fn setup() -> Session {
    let spec: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/compat-results/progress-lag-reservation.json"
))
.unwrap();
    let c = &spec["selection"];
    let mut s =
        Session::new(new_document("LAG", "Lag", c["planned_start"].as_str().unwrap()).unwrap())
.unwrap();
    cmd(&mut s,json!({"command":"project_details","name":"Lag","planned_start":c["planned_start"],"data_date":c["data_date"]})).unwrap();
    for a in c["activities"].as_array().unwrap() {
        cmd(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":a[0],"name":a[0],"wbs":"ROOT","duration_hours":a[1]})).unwrap();
        if a[2] != "not_started" {
            cmd(&mut s,json!({"command":"activity_progress","id":a[0],"status":a[2],"actual_start":a[3],"actual_finish":a[4],"remaining_duration_hours":a[5]})).unwrap();
        }
    }
    for r in c["links"].as_array().unwrap() {
        cmd(&mut s,json!({"command":"add_relationship","predecessor":r[0],"successor":r[1],"relationship_type":"FS","lag_hours":r[2]})).unwrap();
    }
    s
}
#[test]
fn frozen_lag_release_remaining_network_and_float() {
    let spec: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/compat-results/progress-lag-reservation.json"
))
.unwrap();
    let mut s = setup();
    let original = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(original, json!(s.document()));
    let rows = &s.state().calculation.as_ref().unwrap().activities;
    for r in rows {
        // The rules' values (compat_expected, compat_basis in the fixture): completed A takes its bounds, the data date, as early and late dates.
        for (field, expected) in spec["fields"].as_array().unwrap().iter().zip(
            spec["selection"]["compat_expected"][&r.key.activity]
.as_array()
.unwrap(),
) {
            assert_eq!(
                r.values[field.as_str().unwrap()],
                expected.as_str().unwrap(),
                "{} {field}",
                r.key.activity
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
    s.schedule_at("2026-11-12 08:00").unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_start_date"],
        "2026-11-12 08:00"
);
}
#[test]
fn lagged_actual_sequence_is_checked_without_moving_actuals() {
    let mut s = setup();
    s.execute(Command::ActivityProgress {
        id: "B".into(),
        status: "in_progress".into(),
        actual_start: Some("2026-11-10 13:00".into()),
        actual_finish: None,
        remaining_duration_hours: sam_domain::schedule::Hours::from_whole(2),
    })
.unwrap();
    // The historical diagnostic still names the out-of-sequence start against the lag...
    let error = sam_engine::validate_progress_sequence(&s.document().input).unwrap_err();
    assert!(error.contains("10-Nov-26 15:00 (A finish + 6h lag)"), "{error}");
    assert!(error.contains("Out-of-sequence") && error.contains("lag"), "{error}");
    //...but since Run 7 E1/E3 the project is on the rules, which schedule out-of-sequence
    // progress (Retained Logic) instead of refusing it. The actuals are never moved.
    let actual = s.document().input.activities[1].clone();
    s.schedule().unwrap();
    assert_eq!(json!(s.document().input.activities[1]), json!(actual));
    s.schedule_at("2026-11-10 15:00").unwrap();
    assert_eq!(json!(s.document().input.activities[1]), json!(actual));
    s.execute(Command::SetRelationshipLag {
        predecessor: "A".into(),
        successor: "B".into(),
        lag_hours: 4,
    })
.unwrap();
    s.schedule().unwrap(); // release at 12:00, actual start 13:00
    assert_eq!(
        s.document().input.activities[1].actual_start.as_deref(),
        Some("2026-11-10 13:00")
);
}
#[test]
fn completed_release_maximum_and_unsupported_links() {
    let s = setup();
    let mut doc = s.document().clone();
    doc.input.activities[3].status = "completed".into();
    doc.input.activities[3].actual_finish = Some("2026-11-10 10:00".into());
    doc.input.activities[3].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
    let mut s = Session::new(doc).unwrap();
    cmd(&mut s,json!({"command":"add_relationship","predecessor":"D","successor":"B","relationship_type":"FS","lag_hours":5})).unwrap();
    s.schedule().unwrap();
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_start_date"],
        "2026-11-10 16:00"
);
    let original = s.document().clone();
    // SS takes progress since B02; FF and SF since Run 7 E3 (the passes calculate progressed
    // finish links; the refusal belonged to Sam's retired engine).
    for (kind, lag) in [("FF", 1), ("SF", 0)] {
        let mut doc = original.clone();
        doc.input.relationships[0].relationship_type = kind.into();
        doc.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(lag);
        assert!(sam_engine::calculate(&doc.input, &doc.settings).is_ok(), "{kind}");
    }
}
#[test]
fn state_specific_errors_and_recognized_constraint_recovery() {
    let s = setup();
    let original = s.document().clone();
    let mut a = original.input.activities[3].clone();
    a.actual_finish = Some("2026-11-10 09:00".into());
    assert!(
        sam_engine::validate_progress(&a, "2026-11-10 13:00")
.unwrap_err()
.contains("Started requires no Actual Finish")
);
    a.status = "completed".into();
    assert!(
        sam_engine::validate_progress(&a, "2026-11-10 13:00")
.unwrap_err()
.contains("Finished requires zero Remaining")
);
    // A recognized constraint on a legacy started activity can be explicitly removed.
    // Opaque/secondary records cannot. Actuals and remaining stay fixed.
    for opaque in [false, true] {
        let mut doc = original.clone();
        doc.input.activities[3].constraints = vec![if opaque {
            json!({"kind":"vendor_unknown"})
        } else {
            json!({"kind":"sam_start_on_or_after_v1","date":"2026-11-10 08:00"})
        }];
        // Legacy optional field absent permits integrity-only loading of unsupported state.
        doc.input.activities[3].remaining_duration_hours = None;
        let mut s = Session::new(doc).unwrap();
        let before = json!(s.state());
        let result = s.execute(Command::StartOnOrAfter {
            id: "D".into(),
            date: None,
        });
        if opaque {
            assert!(result.is_err());
            assert_eq!(before, json!(s.state()));
        } else {
            result.unwrap();
            assert_eq!(
                s.document().input.activities[3].actual_start,
                original.input.activities[3].actual_start
);
            assert!(s.document().input.activities[3].constraints.is_empty());
            assert!(s.undo());
            assert_eq!(before, json!(s.state()));
        }
    }
}

#[test]
fn in_progress_predecessor_and_all_completed_sequence() {
    let mut s = setup();
    cmd(&mut s,json!({"command":"add_relationship","predecessor":"D","successor":"B","relationship_type":"FS","lag_hours":3})).unwrap();
    s.schedule().unwrap();
    // D remaining ends Tue15; +3h => Wed09, dominating A's Tue15 release.
    assert_eq!(
        s.state().calculation.as_ref().unwrap().activities[1].values["early_start_date"],
        "2026-11-11 09:00"
);
    let mut doc = s.document().clone();
    doc.input.relationships.retain(|r| r.predecessor == "A");
    for a in &mut doc.input.activities {
        a.status = "completed".into();
        a.remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
        a.actual_start = Some("2026-11-10 08:00".into());
        a.actual_finish = Some("2026-11-10 10:00".into());
    }
    doc.input.activities[0].actual_start = Some("2026-11-09 08:00".into());
    doc.input.activities[0].actual_finish = Some("2026-11-09 17:00".into());
    // Finished work recorded out of sequence is a fact the rules take (Run 7 E1/E3); only the
    // historical diagnostic still names it.
    assert!(sam_engine::validate_progress_sequence(&doc.input).unwrap_err().contains("Out-of-sequence"));
    assert!(sam_engine::calculate(&doc.input, &doc.settings).is_ok());
    doc.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(0);
    // Completed activities under Retained Logic: both early dates are the latest forward bound,
    // the Data Date when nothing later binds, and the floats are blank. Sam's retired engine left the early dates empty.
    let data_date = doc.input.project.data_date.clone();
    for r in sam_engine::calculate(&doc.input, &doc.settings).unwrap() {
        assert_eq!((r.values["early_start_date"].as_str(), r.values["total_float_hr_cnt"].as_str()), (data_date.as_str(), ""), "{}", r.key.activity);
    }
}
