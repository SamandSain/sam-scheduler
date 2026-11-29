#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta, Timelike};
use sam_commands::{Session, new_document, preview_resource_deadline};
use sam_domain::sha256;
use serde_json::{Value, json};

#[test]
fn resource_deadline_matches_independent_hour_slots_at_gaps_and_closures() {
    let mut doc = json!(fixture().document());
    doc["input"]["calendar"]["exceptions"] =
        json!([{"kind":"sam_dated_override_v1","date":"2026-11-10","work_intervals":[]}]);
    doc["input"]["additional_calendars"][0]["exceptions"] =
        json!([{"kind":"sam_dated_override_v1","date":"2026-11-12","work_intervals":[]}]);
    let date = |v: &str| NaiveDateTime::parse_from_str(v, "%Y-%m-%d %H:%M").unwrap();
    let data = date("2026-11-09 08:00");
    let first = date("2026-10-26 00:00");
    let fmt = |v: NaiveDateTime| v.format("%Y-%m-%d %H:%M").to_string();
    let slots: Vec<Vec<_>> = (0..2)
.map(|r| {
            (0..24 * 28)
.map(|h| first + TimeDelta::hours(h))
.filter(|d| {
                    d.weekday().number_from_monday() <= 5
                        && if r == 0 {
                            d.date().to_string() != "2026-11-10"
                                && ((8..12).contains(&d.hour()) || (13..17).contains(&d.hour()))
                        } else {
                            d.date().to_string() != "2026-11-12" && (18..22).contains(&d.hour())
                        }
                })
.collect()
        })
.collect();
    // 120 literal civil-hour caps, both resources, both planned/remaining work.
    for h in 0..120 {
        let cap = data + TimeDelta::hours(h);
        let r = run(&doc, &fmt(cap)).unwrap();
        for (i, hours) in slots.iter().enumerate() {
            let early: Vec<_> = hours.iter().copied().filter(|t| *t >= data).collect();
            let late: Vec<_> = hours
.iter()
.copied()
.filter(|t| *t + TimeDelta::hours(1) <= cap)
.collect();
            for (phase, n) in if i == 0 {
                [("planned", 6), ("remaining", 4)]
            } else {
                [("planned", 3), ("remaining", 2)]
            } {
                let start = late[late.len() - n];
                let finish = late[late.len() - 1] + TimeDelta::hours(1);
                let low = start.min(early[0]);
                let high = start.max(early[0]);
                let magnitude = hours.iter().filter(|t| **t >= low && **t < high).count() as i64;
                let margin = if start < early[0] {
                    -magnitude
                } else {
                    magnitude
                };
                let w = &r["deadline"]["assignment_windows"][i][phase];
                assert_eq!(w["latest_start"], fmt(start), "{h} {i} {phase}");
                assert_eq!(w["latest_finish"], fmt(finish));
                assert_eq!(w["start_margin_hours"], margin);
                assert_eq!(
                    w["meets_finish_by"],
                    early[n - 1] + TimeDelta::hours(1) <= cap
);
            }
        }
    }
}

#[test]
fn resource_deadline_backward_horizon_is_inclusive_and_never_reset() {
    let mut doc = json!(fixture().document());
    let day = NaiveDate::from_ymd_opt(2074, 1, 2).unwrap();
    doc["input"]["project"]["data_date"] = json!("2074-01-02 12:00");
    doc["input"]["project"]["planned_start"] = json!("2074-01-02 12:00");
    doc["input"]["calendar"]["working_weekdays"] = json!([1, 2, 3, 4, 5, 6, 7]);
    doc["input"]["calendar"]["work_intervals"] = json!([["08:00", "16:00"]]);
    doc["input"]["calendar"]["exceptions"] = json!((1..3660).map(|i| json!({"kind":"sam_dated_override_v1","date":(day-TimeDelta::days(i)).to_string(),"work_intervals":[]})).collect::<Vec<_>>());
    for phase in ["planned_units_hours", "remaining_units_hours"] {
        doc["input"]["activities"][0]["resources"][0][phase] = json!("8");
    }
    let expected = (day - TimeDelta::days(3660))
.and_hms_opt(12, 0, 0)
.unwrap()
.format("%Y-%m-%d %H:%M")
.to_string();
    let r = run(&doc, "2074-01-02 12:00").unwrap();
    assert_eq!(
        r["deadline"]["assignment_windows"][0]["planned"]["latest_start"],
        expected
);
    assert_eq!(
        r["deadline"]["assignment_windows"][0]["planned"]["start_margin_hours"],
        -8
);
    for phase in ["planned_units_hours", "remaining_units_hours"] {
        let mut bad = doc.clone();
        bad["input"]["activities"][0]["resources"][0][phase] = json!("9");
        let e = run(&bad, "2074-01-02 12:00").unwrap_err();
        assert!(
            e.contains("Activity A, resource D")
                && e.contains("latest start exceeds the +/-3660-day"),
            "{e}"
);
    }
    // Delayed first work can make the early-to-latest span longer than 3660
    // days even though both endpoints respect the original Data Date bound.
    doc["input"]["calendar"]["exceptions"].as_array_mut().unwrap().extend((0..2).map(|i|json!({"kind":"sam_dated_override_v1","date":(day+TimeDelta::days(i)).to_string(),"work_intervals":[]})));
    for phase in ["planned_units_hours", "remaining_units_hours"] {
        doc["input"]["activities"][0]["resources"][0][phase] = json!("4");
    }
    let r = run(&doc, "2074-01-02 12:00").unwrap();
    assert_eq!(
        r["deadline"]["assignment_windows"][0]["planned"]["latest_start"],
        expected
);
    assert_eq!(
        r["deadline"]["assignment_windows"][0]["planned"]["start_margin_hours"],
        -4
);
}

fn fixture() -> Session {
    let mut s = Session::new(new_document("BACK", "Backward windows", "2026-11-09 08:00").unwrap())
.unwrap();
    let mut night = s.document().input.calendar.clone();
    night.id = "NIGHT".into();
    night.work_intervals = vec![["18:00".into(), "22:00".into()]];
    for cmd in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_calendar","calendar":night}),
    ] {
        reviewed_seed::run(&mut s, cmd);
    }
    for (id, cal) in [("D", "STANDARD-5D"), ("N", "NIGHT")] {
        for cmd in [
            json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}),
            json!({"command":"assign_resource_calendar","resource_id":id,"calendar_id":cal}),
            json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":"6","remaining_units_hours":"4"}),
        ] {
            reviewed_seed::run(&mut s, cmd);
        }
    }
    s
}
fn request(bytes: &[u8], cap: &str) -> Value {
    json!({"kind":"sam_resource_deadline_request_v1","finish_by":cap,"scenario":{
        "kind":"sam_resource_dependent_preview_v1","document_sha256":sha256(bytes),"activity_id":"A",
        "rates":[{"resource_id":"N","units_per_hour":"2.00","drives_activity":true},{"resource_id":"D","units_per_hour":"1","drives_activity":true}]}})
}
fn run(doc: &Value, cap: &str) -> Result<Value, String> {
    let bytes = serde_json::to_vec(doc).unwrap();
    preview_resource_deadline(&bytes, &serde_json::to_vec(&request(&bytes, cap)).unwrap())
.map(|r| json!(r))
}
#[test]
fn resource_deadline_exact_separate_windows_and_signed_margins_preserve_state() {
    let mut s = fixture();
    s.schedule().unwrap();
    let before = json!(s.state());
    let flags = (s.dirty(), s.can_undo(), s.can_redo());
    let doc = json!(s.document());
    for (cap, expected, feasible) in [
        (
            "2026-11-10 20:00",
            [
                ("2026-11-10 10:00", "2026-11-10 17:00", 10),
                ("2026-11-09 21:00", "2026-11-10 20:00", 3),
            ],
            true,
),
        (
            "2026-11-09 08:00",
            [
                ("2026-11-06 10:00", "2026-11-06 17:00", -6),
                ("2026-11-06 19:00", "2026-11-06 22:00", -3),
            ],
            false,
),
    ] {
        let r = run(&doc, cap).unwrap();
        assert_eq!(r["deadline"]["planned_meets_finish_by"], feasible);
        assert_eq!(r["deadline"]["remaining_meets_finish_by"], feasible);
        for (i, (start, finish, margin)) in expected.iter().enumerate() {
            let w = &r["deadline"]["assignment_windows"][i]["planned"];
            assert_eq!(w["latest_start"], *start);
            assert_eq!(w["latest_finish"], *finish);
            assert_eq!(w["start_margin_hours"], *margin);
            assert_eq!(w["meets_finish_by"], feasible);
        }
        assert_eq!(r["preview"]["schedule_integrated"], false);
        assert_eq!(r["preview"]["source_parity_verified"], false);
        assert!(!r.to_string().contains("total_float"));
    }
    let r = run(&doc, "2026-11-10 20:00").unwrap();
    for (i, start, margin) in [(0, "2026-11-10 13:00", 12), (1, "2026-11-10 18:00", 4)] {
        assert_eq!(
            r["deadline"]["assignment_windows"][i]["remaining"]["latest_start"],
            start
);
        assert_eq!(
            r["deadline"]["assignment_windows"][i]["remaining"]["start_margin_hours"],
            margin
);
    }
    assert_eq!(json!(s.state()), before);
    assert_eq!((s.dirty(), s.can_undo(), s.can_redo()), flags);
}

#[test]
fn resource_deadline_caps_and_backward_endpoints_are_bounded() {
    let doc = json!(fixture().document());
    for cap in [
        "2026-11-09 07:00",
        "2026-11-09 08:30",
        "2036-11-16 09:00",
        "2201-01-01 08:00",
    ] {
        assert!(run(&doc, cap).is_err(), "{cap}");
    }
    // The exact civil cap is admitted, even when each resource snaps earlier.
    assert!(run(&doc, "2036-11-16 08:00").is_ok());
    let mut lower = doc.clone();
    lower["input"]["project"]["data_date"] = json!("1900-01-01 08:00");
    lower["input"]["project"]["planned_start"] = json!("1900-01-01 08:00");
    let e = run(&lower, "1900-01-01 08:00").unwrap_err();
    assert!(
        e.contains("Activity A, resource D") && e.contains("1900..2200"),
        "{e}"
);
}

#[test]
fn resource_deadline_reuses_hash_source_opaque_and_schedule_guards() {
    let mut s = fixture();
    let doc = json!(s.document());
    let bytes = serde_json::to_vec(&doc).unwrap();
    for case in 0..7 {
        let mut req = request(&bytes, "2026-11-10 20:00");
        match case {
            0 => req["scenario"]["document_sha256"] = json!("0".repeat(64)),
            1 => req["scenario"]["rates"][0]["drives_activity"] = json!(false),
            2 => req["scenario"]["rates"][0]["units_per_hour"] = json!("5"),
            3 => req["unknown"] = json!(true),
            4 => req["kind"] = json!("wrong"),
            5 => req["scenario"]["rates"][0]["unknown"] = json!(true),
            _ => req["scenario"]["rates"].as_array_mut().unwrap().clear(),
        }
        assert!(
            preview_resource_deadline(&bytes, &serde_json::to_vec(&req).unwrap()).is_err(),
            "case {case}"
);
    }
    for case in 0..6 {
        let mut d = doc.clone();
        match case {
            0 => d["input"]["calendar"]["exceptions"] = json!([{"unknown":true}]),
            1 => d["input"]["activities"][0]["resources"][0]["unknown"] = json!(1),
            2 => d["input"]["activities"][0]["status"] = json!("in_progress"),
            3 => d["resource_directory"][0]["calendar_id"] = Value::Null,
            4 => d["input"]["activities"][0]["constraints"] = json!([{"kind":"unknown"}]),
            _ => d["input"]["project"]["must_finish_by"] = json!("2026-11-10 20:00"),
        }
        assert!(run(&d, "2026-11-10 20:00").is_err(), "case {case}");
    }
    let mut source = s.document().clone();
    source.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sha256(b"original"),
        bytes: b"original".to_vec(),
    });
    assert!(
        run(&json!(source), "2026-11-10 20:00")
.unwrap_err()
.contains("local documents only")
);
    reviewed_seed::run(&mut s, json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}));
    assert!(run(&json!(s.document()), "2026-11-10 20:00").is_ok());
    let before = json!(s.state());
    assert!(s.schedule().is_err());
    assert_eq!(json!(s.state()), before);
}
