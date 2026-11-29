#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document, preview_resource_dependent};
use sam_domain::{resource_preview::ResourcePreviewReport, sha256};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn fixture() -> Session {
    let mut s = Session::new(new_document("RP", "Preview", "2026-11-09 08:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
);
    let mut night = s.document().input.calendar.clone();
    night.id = "NIGHT".into();
    night.work_intervals = vec![["18:00".into(), "22:00".into()]];
    apply(&mut s, json!({"command":"add_calendar","calendar":night}));
    for (id, calendar) in [("D", "STANDARD-5D"), ("N", "NIGHT")] {
        apply(
            &mut s,
            json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}),
);
        apply(
            &mut s,
            json!({"command":"assign_resource_calendar","resource_id":id,"calendar_id":calendar}),
);
        apply(
            &mut s,
            json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":"6","remaining_units_hours":"4"}),
);
    }
    s
}
fn request(bytes: &[u8]) -> Value {
    json!({"kind":"sam_resource_dependent_preview_v1","document_sha256":sha256(bytes),"activity_id":"A","rates":[
        {"resource_id":"N","units_per_hour":"2.00","drives_activity":true},
        {"resource_id":"D","units_per_hour":"1","drives_activity":true}
    ]})
}
fn preview(doc: &Value, edit: impl FnOnce(&mut Value)) -> Result<ResourcePreviewReport, String> {
    let bytes = serde_json::to_vec(doc).unwrap();
    let mut req = request(&bytes);
    edit(&mut req);
    preview_resource_dependent(&bytes, &serde_json::to_vec(&req).unwrap())
}
#[test]
fn resource_preview_disjoint_exact_windows_envelopes_and_no_mutation() {
    let mut s = fixture();
    s.schedule().unwrap();
    let state = json!(s.state());
    let bytes = serde_json::to_vec(s.document()).unwrap();
    let req = serde_json::to_vec(&request(&bytes)).unwrap();
    let report = preview_resource_dependent(&bytes, &req).unwrap();
    assert_eq!(report.document_sha256, sha256(&bytes));
    assert_eq!(report.request_sha256, sha256(&req));
    assert_eq!(report.engine_source_sha256, sam_engine::source_hash());
    let p = report.preview;
    assert!(!p.schedule_integrated && !p.compat_parity_verified);
    assert_eq!(
        p.assignment_windows
.iter()
.map(|r| r.resource_id.as_str())
.collect::<Vec<_>>(),
        ["D", "N"]
);
    let d = &p.assignment_windows[0];
    let n = &p.assignment_windows[1];
    assert_eq!(
        (&*d.start, &*d.planned_finish, &*d.remaining_finish),
        ("2026-11-09 08:00", "2026-11-09 15:00", "2026-11-09 12:00")
);
    assert_eq!(
        (&*n.start, &*n.planned_finish, &*n.remaining_finish),
        ("2026-11-09 18:00", "2026-11-09 21:00", "2026-11-09 20:00")
);
    assert_eq!(
        (
            d.planned_work_hours,
            d.remaining_work_hours,
            n.planned_work_hours,
            n.remaining_work_hours
),
        (6, 4, 3, 2)
);
    assert_eq!(n.units_per_hour, "2.00");
    assert_eq!(
        (
            p.planned_span.elapsed_hours,
            p.planned_span.activity_calendar_hours
),
        (13, 8)
);
    assert_eq!(
        (
            p.remaining_span.elapsed_hours,
            p.remaining_span.activity_calendar_hours
),
        (12, 8)
);
    assert_eq!(json!(s.state()), state);
    assert_eq!(
        s.document().input.activities[0].activity_type,
        "task_dependent"
);
    assert!(!json!(p).to_string().contains("total_float"));
    let unchanged_preview = json!(preview_resource_dependent(&bytes, &req).unwrap());
    assert_eq!(
        json!(preview_resource_dependent(&bytes, &req).unwrap()),
        unchanged_preview
);
}
#[test]
fn resource_preview_rate_refusals_are_explicit_and_do_not_round() {
    let doc = json!(fixture().document());
    for (value, message) in [
        ("0", "positive"),
        ("-1", "unsigned"),
        ("1e0", "unsigned"),
        ("0.0000000001", "9 fractional"),
        ("1000000000000000000", "18 significant"),
        ("3", "whole-hour"),
        ("0.000000001", "87840"),
    ] {
        let err = preview(&doc, |r| r["rates"][1]["units_per_hour"] = json!(value)).unwrap_err();
        assert!(err.contains(message), "{value}: {err}");
    }
    for mutation in 0..7 {
        assert!(
            preview(&doc, |r| match mutation {
                // Nondriving rows are allowed (RES-13), but not when none drives the activity.
                0 => r["rates"].as_array_mut().unwrap().iter_mut().for_each(|x| x["drives_activity"] = json!(false)),
                1 => {
                    r["rates"].as_array_mut().unwrap().pop();
                }
                2 => {
                    let v = r["rates"][0].clone();
                    r["rates"].as_array_mut().unwrap().push(v);
                }
                3 => r["rates"][0]["resource_id"] = json!("UNKNOWN"),
                4 => r["activity_id"] = json!("ABSENT"),
                5 => r["document_sha256"] = json!("0".repeat(64)),
                _ => r["rates"][0]["unexpected"] = json!(1),
            })
.is_err(),
            "mutation {mutation}"
);
    }
}
#[test]
fn resource_preview_preserves_calendar_type_source_progress_and_opaque_guards() {
    let base = json!(fixture().document());
    for mutation in 0..12 {
        let mut doc = base.clone();
        match mutation {
            0 => doc["resource_directory"][0]["calendar_id"] = Value::Null,
            1 => doc["input"]["activities"][0]["resources"][0]["future"] = json!(1),
            2 => doc["input"]["calendar"]["exceptions"] = json!([{"future":true}]),
            3 => doc["input"]["activities"][0]["status"] = json!("in_progress"),
            4 => doc["input"]["activities"][0]["constraints"] = json!([{"kind":"unknown"}]),
            // Level during scheduling is calculated since LEV-1; an unknown setting stands in.
            5 => doc["settings"]["future_setting"] = json!(true),
            6 => doc["input"]["project"]["must_finish_by"] = json!("2026-11-30 17:00"),
            7 => {
                doc["input"]["activities"][0]["resources"][0]["remaining_units_hours"] = json!("0")
            }
            8 => doc["input"]["activities"][0]["actual_start"] = json!("2026-11-09 08:00"),
            9 => doc["input"]["activities"][0]["remaining_duration_hours"] = json!(3),
            10 => doc["resource_directory"][0]["resource_type"] = json!("material"),
            _ => doc["input"]["activities"][0]["type"] = json!("resource_dependent"),
        }
        assert!(preview(&doc, |_| {}).is_err(), "mutation {mutation}");
    }
    let mut s = fixture();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"B","wbs":"ROOT","duration_hours":1}),
);
    let separate = preview(&json!(s.document()), |_| {}).unwrap();
    assert_eq!(separate.preview.excluded_activity_ids, ["B"]);
    apply(
        &mut s,
        json!({"command":"link","predecessor":"A","successor":"B"}),
);
    assert!(
        preview(&json!(s.document()), |_| {})
.unwrap_err()
.contains("relationship")
);
}
#[test]
fn resource_preview_exact_decimal_invariance_and_nonintersecting_workweeks() {
    let mut doc = json!(fixture().document());
    doc["input"]["additional_calendars"][0]["working_weekdays"] = json!([6, 7]);
    for value in ["1", "01.000000000000", "0.5", "1.5", "0.000000001"] {
        let (units, duration) = match value {
            "0.5" => ("3", 6),
            "1.5" => ("9", 6),
            "0.000000001" => ("0.000000006", 6),
            _ => ("6", 6),
        };
        doc["input"]["activities"][0]["resources"][0]["planned_units_hours"] = json!(units);
        doc["input"]["activities"][0]["resources"][0]["remaining_units_hours"] = json!(units);
        let p = preview(&doc, |r| r["rates"][1]["units_per_hour"] = json!(value))
.unwrap()
.preview;
        assert_eq!(p.assignment_windows[0].planned_work_hours, duration);
        assert_eq!(p.assignment_windows[1].start, "2026-11-14 18:00");
    }
}

#[test]
fn resource_preview_retained_source_and_date_overflow_do_not_produce_output() {
    let mut doc = fixture().document().clone();
    let source = b"retained synthetic archive".to_vec();
    doc.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sha256(&source),
        bytes: source,
    });
    assert!(
        preview(&json!(doc), |_| {})
.unwrap_err()
.contains("local documents only")
);
    doc.source_xer = None;
    doc.input.project.planned_start = "2200-12-31 23:00".into();
    doc.input.project.data_date = "2200-12-31 23:00".into();
    assert!(
        preview(&json!(doc), |_| {})
.unwrap_err()
.contains("1900..2200")
);
}
