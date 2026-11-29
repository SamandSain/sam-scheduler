#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use chrono::{NaiveDate, TimeDelta};
use sam_commands::{
    Session, new_document, preview_resource_dependent, preview_saved_resource_rates,
};
use sam_domain::{resource_preview::ResourcePreviewRequest, sha256};
use serde_json::{Value, json};

fn fixture(planned: u32, remaining: u32, closed_days: i64) -> Session {
    let mut s =
        Session::new(new_document("HORIZON", "Horizon", "2074-01-02 12:00").unwrap()).unwrap();
    for cmd in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"R","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":planned.to_string(),"remaining_units_hours":remaining.to_string()}),
        // Fixed Units before the rate: under the standard table (B05) a Units/Time edit then keeps Units and sets Duration.
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_units"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1"}),
    ] {
        reviewed_seed::run(&mut s, cmd);
    }
    let mut doc = s.document().clone();
    doc.input.calendar.working_weekdays = (1..=7).collect();
    doc.input.calendar.work_intervals = vec![["08:00".into(), "16:00".into()]];
    let day = NaiveDate::from_ymd_opt(2074, 1, 2).unwrap();
    doc.input.calendar.exceptions = (0..closed_days).map(|n| {
        json!({"kind":"sam_dated_override_v1","date":(day+TimeDelta::days(n)).to_string(),"work_intervals":[]})
    }).collect();
    Session::new(doc).unwrap()
}

fn request(bytes: &[u8]) -> ResourcePreviewRequest {
    serde_json::from_value(json!({"kind":"sam_resource_dependent_preview_v1","document_sha256":sha256(bytes),"activity_id":"A","rates":[{"resource_id":"R","units_per_hour":"1","drives_activity":true}]})).unwrap()
}

#[test]
fn resource_horizon_refuses_planned_and_remaining_from_original_data_date() {
    for (planned, remaining, phase) in [(13, 12, "Planned finish"), (12, 13, "Remaining finish")] {
        let s = fixture(planned, remaining, 3659);
        let before = json!(s.state());
        let bytes = serde_json::to_vec(s.document()).unwrap();
        let req = request(&bytes);
        let direct = sam_engine::preview_resource_windows(
            &s.document().input,
            &s.document().settings,
            &s.document().resource_directory,
            "A",
            &req.rates,
)
.unwrap_err();
        let explicit =
            preview_resource_dependent(&bytes, &serde_json::to_vec(&req).unwrap()).unwrap_err();
        let saved = preview_saved_resource_rates(&bytes, "A").unwrap_err();
        assert_eq!(direct, explicit);
        assert_eq!(saved, explicit);
        assert!(saved.contains("Activity A, resource R"), "{saved}");
        assert!(saved.contains(phase), "{saved}");
        assert!(
            saved.contains("3660-day preview horizon from Data Date"),
            "{saved}"
);
        assert!(!saved.contains("Float"), "{saved}");
        assert_eq!(json!(s.state()), before);
        assert_eq!(serde_json::to_vec(s.document()).unwrap(), bytes);
    }
}

#[test]
fn resource_horizon_inclusive_boundary_and_hour_below_preserve_exact_dates() {
    // Literal expected endpoints, specified independently of WorkCalendar arithmetic.
    for (hours, finish) in [(11, "2084-01-10 11:00"), (12, "2084-01-10 12:00")] {
        let s = fixture(hours, hours, 3659);
        let bytes = serde_json::to_vec(s.document()).unwrap();
        let req = request(&bytes);
        let explicit =
            preview_resource_dependent(&bytes, &serde_json::to_vec(&req).unwrap()).unwrap();
        let saved = preview_saved_resource_rates(&bytes, "A").unwrap();
        assert_eq!(json!(explicit.preview), json!(saved.preview));
        let window = &saved.preview.assignment_windows[0];
        assert_eq!(window.start, "2084-01-09 08:00");
        assert_eq!(window.planned_finish, finish);
        assert_eq!(window.remaining_finish, finish);
        assert!(!saved.preview.schedule_integrated && !saved.preview.compat_parity_verified);
    }
}

#[test]
fn resource_horizon_rejects_work_starting_after_deadline_without_changing_inputs() {
    let mut doc = json!(fixture(1, 1, 3660).document());
    doc["input"]["calendar"]["work_intervals"] = json!([["13:00", "16:00"]]);
    let bytes = serde_json::to_vec(&doc).unwrap();
    let error = preview_saved_resource_rates(&bytes, "A").unwrap_err();
    assert!(
        error.contains("Start exceeds the 3660-day preview horizon from Data Date"),
        "{error}"
);
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), doc);
}
