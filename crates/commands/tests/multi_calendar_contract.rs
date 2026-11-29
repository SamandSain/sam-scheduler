#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) {
    s.allow_direct_family_editing();
    reviewed_seed::run(s, v);
}
fn setup() -> Session {
    let mut s = Session::new(new_document("MC", "Multiple calendars", "2026-11-09 08:00").unwrap())
.unwrap();
    for (id, hours) in [("A", 10), ("B", 5), ("C", 24)] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}),
);
    }
    let mut c = s.document().input.calendar.clone();
    c.id = "ALT".into();
    c.working_weekdays = vec![2, 4, 6];
    c.work_intervals = vec![["10:00".into(), "14:00".into()]];
    apply(&mut s, json!({"command":"add_calendar","calendar":c}));
    apply(
        &mut s,
        json!({"command":"assign_activity_calendar","activity_id":"B","calendar_id":"ALT"}),
);
    apply(
        &mut s,
        json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":2}),
);
    s
}
#[test]
fn two_calendars_match_frozen_independent_slots_and_exact_resource_windows() {
    let mut s = setup();
    apply(
        &mut s,
        json!({"command":"add_resource","id":"CREW","name":"Crew","resource_type":"labor"}),
);
    apply(
        &mut s,
        json!({"command":"add_resource_assignment","activity_id":"B","resource_id":"CREW","planned_units_hours":"0012.00","remaining_units_hours":"7"}),
);
    let input = json!(s.document());
    s.schedule().unwrap();
    assert_eq!(json!(s.document()), input);
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/compat-results/multi-calendar-independent-expected.json"
))
.unwrap();
    for a in &s.state().calculation.as_ref().unwrap().activities {
        for (k, v) in expected["development"][&a.key.activity]
.as_object()
.unwrap()
        {
            assert_eq!(a.values[k], v.as_str().unwrap(), "{} {k}", a.key.activity);
        }
    }
    let b = &s.state().calculation.as_ref().unwrap().activities[1];
    let rates: Value =
        serde_json::from_str(&b.values[sam_domain::assignments::RESULT_FIELD]).unwrap();
    assert_eq!(rates[0]["planned_units_per_hour"], "12/5");
    assert_eq!(rates[0]["remaining_units_per_hour"], "7/5");
    assert_eq!(
        rates[0]["start"],
        expected["development"]["B"]["early_start_date"]
);
    assert_eq!(
        rates[0]["finish"],
        expected["development"]["B"]["early_end_date"]
);
}
#[test]
fn calendar_references_undo_cache_history_reopen_conflicts_and_export_refusal() {
    let mut s = setup();
    s.schedule().unwrap();
    let baseline = json!(s.state());
    let path = std::env::temp_dir().join(format!("multi-calendar-{}.db", std::process::id()));
    let mut db = Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "MC").unwrap();
    for command in [
        json!({"command":"delete_calendar","id":"ALT"}),
        json!({"command":"delete_calendar","id":s.document().input.calendar.id}),
        json!({"command":"assign_activity_calendar","activity_id":"B","calendar_id":"absent"}),
        json!({"command":"add_calendar","calendar":s.document().input.calendar}),
    ] {
        assert!(s.execute(serde_json::from_value(command).unwrap()).is_err());
        assert_eq!(json!(s.state()), baseline);
    }
    let mut c = s.document().input.additional_calendars[0].clone();
    c.working_weekdays = vec![1, 3, 5];
    apply(&mut s, json!({"command":"calendar_update","calendar":c}));
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), baseline);
    assert!(s.redo());
    s.save(&mut db).unwrap();
    apply(
        &mut stale,
        json!({"command":"calendar_update","calendar":c}),
);
    assert!(stale.save(&mut db).unwrap_err().contains("conflict"));
    let mut reopened = Session::open(&db, "MC").unwrap();
    assert_eq!(json!(reopened.document()), json!(s.document()));
    reopened.schedule().unwrap();
    let restored = Session::recover(&db, "MC", 1).unwrap();
    assert_eq!(json!(restored.document()), baseline["document"]);
    let default = s.document().input.calendar.id.clone();
    apply(
        &mut s,
        json!({"command":"assign_activity_calendar","activity_id":"B","calendar_id":default}),
);
    // X-A1: the native writer now carries an additional calendar instead of refusing it.
    let exported = path.with_extension("xer");
    s.export_xer(&exported, "2026-11-08", "CAD").unwrap();
    assert!(String::from_utf8_lossy(&std::fs::read(&exported).unwrap()).contains("ALT"));
    std::fs::remove_file(&exported).unwrap();
    apply(&mut s, json!({"command":"delete_calendar","id":"ALT"}));
    assert!(s.document().input.additional_calendars.is_empty());
    drop(db);
    std::fs::remove_file(path).unwrap();
}
#[test]
fn mixed_profiles_unknown_records_and_original_source_are_never_silently_scheduled() {
    let original = setup().document().clone();
    for variant in 0..6 {
        let mut doc = original.clone();
        match variant {
            0 => doc.input.relationships[0].relationship_type = "SS".into(),
            1 => {
                doc.input.activities[0].activity_type = "start_milestone".into();
                doc.input.activities[0].duration_hours = sam_domain::schedule::Hours::from_whole(0);
            }
            // A constraint record of a kind SAM does not know (kind, type and date).
            2 => {
                doc.input.activities[0].constraints = vec![
                    json!({"kind":"sam_primary_constraint_v1","type":"start_on_or_after","date":"2026-11-09 08:00"}),
                ]
            }
            3 => doc.input.additional_calendars[0]
.exceptions
.push(json!({"vendor_unknown":[1,2,3]})),
            4 => doc.input.activities[0].expected_finish = Some("2026-11-10 08:00".into()),
            _ => {
                doc.input.activities[0].constraints = vec![
                    json!({"kind":"sam_start_on_or_after_v1","date":"2026-11-09 08:00"}),
                ]
            }
        }
        let mut s = Session::new(doc).unwrap_or_else(|e| panic!("variant {variant}: {e}"));
        let before = json!(s.state());
        // Sam's own rules refused SS links, milestones, constraints and Expected Finish beside an alternate calendar.
        // one scheduling behaviour including alternate calendars). The unrecognized constraint record (variant 2) and
        // calendar record (variant 3) are kept and never scheduled silently (the project documentation; variant 2 opens
        if variant == 2 || variant == 3 {
            assert!(s.schedule().is_err(), "variant {variant}");
            assert_eq!(json!(s.state()), before);
        } else {
            s.schedule().unwrap_or_else(|e| panic!("variant {variant}: {e}"));
            assert_eq!(json!(s.document()), before["document"], "variant {variant}: Schedule changed no input");
        }
    }
    let mut doc = original.clone();
    doc.input
.additional_calendars
.push(doc.input.additional_calendars[0].clone());
    assert!(Session::new(doc).is_err());
    let mut doc = original;
    doc.input.additional_calendars[0]
.exceptions
.push(json!({"vendor_unknown":1}));
    let mut s = Session::new(doc).unwrap();
    let mut c = s.document().input.additional_calendars[0].clone();
    c.hours_per_day = sam_domain::schedule::Hours::from_whole(9);
    apply(&mut s, json!({"command":"calendar_update","calendar":c}));
    assert_eq!(
        s.document().input.additional_calendars[0].exceptions,
        vec![json!({"vendor_unknown":1})]
);
    c.exceptions.clear();
    assert!(
        s.execute(
            serde_json::from_value(json!({"command":"calendar_update","calendar":c})).unwrap()
)
.is_err()
);
}
#[test]
fn legacy_json_does_not_gain_an_empty_collection() {
    let doc = new_document("OLD", "Old document", "2026-11-09 08:00").unwrap();
    let v = json!(doc);
    assert!(v["input"].get("additional_calendars").is_none());
    let decoded: sam_domain::workspace::ProjectDocument =
        serde_json::from_value(v.clone()).unwrap();
    assert_eq!(json!(decoded), v);
}
#[test]
fn alternate_calendar_mandatory_pre_date_and_opaque_add_refuse_atomically() {
    let mut s = setup();
    let before = json!(s.state());
    let c = serde_json::from_value(
        json!({"command":"mandatory_finish","id":"B","date":"2026-11-10 12:00"}),
)
.unwrap();
    // Sam's own rules refused a Mandatory Finish that forces the early start before the Data Date. E3 removed that
    // legacy refusal: on the rules (new projects since E1) the mandatory date overrides logic but not the Data
    // Date (engine compat/constraints.rs, seen for Mandatory Start in receipt R04 A1130; inferred for Mandatory
    let mut mandatory = setup();
    mandatory.execute(c).unwrap();
    mandatory.schedule().unwrap();
    let b = mandatory.state().calculation.as_ref().unwrap().activities.iter().find(|a| a.key.activity == "B").unwrap();
    assert!(b.values["early_start_date"].as_str() >= "2026-11-09 08:00", "{:?}", b.values);
    let mut c = s.document().input.calendar.clone();
    c.id = "COPY".into();
    c.exceptions.push(json!({"unknown":1}));
    let command = serde_json::from_value(json!({"command":"add_calendar","calendar":c})).unwrap();
    assert!(
        s.execute(command)
.unwrap_err()
.contains("Cannot add calendar")
);
    assert_eq!(json!(s.state()), before);
    let mut progressed = s.document().input.clone();
    progressed.activities[0].status = "in_progress".into();
    assert!(
        sam_engine::validate_progress_sequence(&progressed)
.unwrap_err()
.contains("non-default")
);
}
#[test]
fn added_calendar_preserves_source_bytes_and_blocks_both_source_edit_modes() {
    let mut native = setup();
    let primary = native.document().input.calendar.id.clone();
    apply(
        &mut native,
        json!({"command":"assign_activity_calendar","activity_id":"B","calendar_id":primary}),
);
    apply(&mut native, json!({"command":"delete_calendar","id":"ALT"}));
    apply(
        &mut native,
        json!({"command":"set_relationship_lag","predecessor":"A","successor":"B","lag_hours":0}),
);
    let source = sam_exchange::project_export::export(native.document(), "2026-11-08", "CAD")
.unwrap()
.bytes;
    let doc = sam_exchange::project_import::preview(
        source.clone(),
        sam_exchange::TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&native.document().settings),
)
.unwrap()
.document;
    let mut s = Session::new(doc).unwrap();
    let mut c = s.document().input.calendar.clone();
    c.id = "SECOND".into();
    apply(&mut s, json!({"command":"add_calendar","calendar":c}));
    let out =
        std::env::temp_dir().join(format!("multi-calendar-source-{}.xer", std::process::id()));
    assert!(s.export_xer_names(&out).is_err());
    assert!(s.export_xer_source_edits(&out).is_err());
    assert!(!out.exists());
    s.export_original_xer(&out).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), source);
    std::fs::remove_file(out).unwrap();
}
