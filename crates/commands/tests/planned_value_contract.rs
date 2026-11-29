#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::planned_value::PlannedValueRequest;
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn fixture() -> (Session, Workspace, PlannedValueRequest) {
    let mut s = Session::new(new_document("PV", "Planned", "2150-01-05 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"1","remaining_units_hours":"1"}),
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"0.01"}}),
    ] {
        apply(&mut s, v);
    }
    s.schedule().unwrap();
    let path = std::env::temp_dir().join(format!(
        "sam-pv-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    let baseline_id = s.capture_baseline("Frozen").unwrap();
    s.save(&mut w).unwrap();
    let r = PlannedValueRequest {
        baseline_id,
        expected_revision: s.revision(),
        data_date: s.document().input.project.data_date.clone(),
    };
    (s, w, r)
}
fn cutoff(s: &mut Session, w: &mut Workspace, r: &mut PlannedValueRequest, date: &str) {
    apply(
        s,
        json!({"command":"project_details","name":"Planned","planned_start":"2150-01-05 08:00","data_date":date}),
);
    s.save(w).unwrap();
    r.expected_revision = s.revision();
    r.data_date = date.into();
}
#[test]
fn planned_value_fraction_clamp_and_read_only_reopen() {
    let (mut s, mut w, mut r) = fixture();
    let frozen = s.state().baselines.clone();
    for (date, amount, hours) in [
        ("2150-01-04 08:00", "0", 0),
        ("2150-01-05 09:00", "1/800", 1),
        ("2150-01-05 12:00", "1/200", 4),
        ("2150-01-06 18:00", "1/100", 8),
    ] {
        cutoff(&mut s, &mut w, &mut r, date);
        let before = json!(s.state());
        let report = s.planned_value(&r).unwrap();
        let row = &report.rows[0];
        assert_eq!(row.planned_value.as_ref().unwrap().amount, amount);
        assert_eq!(row.elapsed_working_hours, Some(hours));
        assert_eq!(row.budget.as_ref().unwrap().amount, "1/100");
        assert_eq!(json!(s.state()), before);
        assert_eq!(s.state().baselines, frozen);
        assert_eq!(
            json!(Session::open(&w, "PV").unwrap().planned_value(&r).unwrap()),
            json!(report)
);
    }
}
#[test]
fn planned_value_request_guards_and_export_collision() {
    let (mut s, _, r) = fixture();
    let before = json!(s.state());
    let mut bad = r.clone();
    bad.expected_revision -= 1;
    assert!(s.planned_value(&bad).unwrap_err().contains("Revision"));
    bad = r.clone();
    bad.data_date = "2150-01-05 09:00".into();
    assert!(s.planned_value(&bad).unwrap_err().contains("Data Date"));
    let out = std::env::temp_dir().join(format!(
        "pv-export-{}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    s.export_planned_value(&r, &out).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(s.export_planned_value(&r, &out).is_err());
    assert_eq!(std::fs::read(out).unwrap(), bytes);
    assert_eq!(json!(s.state()), before);
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":null}),
);
    assert!(s.planned_value(&r).unwrap_err().contains("Commit"));
}
#[test]
fn planned_value_frozen_budget_survives_current_price_calendar_and_performance() {
    let (mut s, mut w, mut r) = fixture();
    let ev = sam_domain::earned_value::EarnedValueRequest {
        baseline_id: r.baseline_id.clone(),
        expected_revision: r.expected_revision,
        data_date: r.data_date.clone(),
        performance: vec![],
    };
    s.stage_performance_inputs(&ev, false).unwrap();
    s.save(&mut w).unwrap();
    let pins = json!(s.state().performance_inputs);
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"USD","amount":"999"}}),
);
    let mut cal = s.document().input.calendar.clone();
    cal.work_intervals = vec![["10:00".into(), "11:00".into()]];
    apply(&mut s, json!({"command":"calendar_update","calendar":cal}));
    s.save(&mut w).unwrap();
    cutoff(&mut s, &mut w, &mut r, "2150-01-05 09:00");
    let report = s.planned_value(&r).unwrap();
    let row = &report.rows[0];
    assert_eq!(row.planned_value.as_ref().unwrap().amount, "1/800");
    assert_eq!(row.budget.as_ref().unwrap().currency, "CAD");
    assert_eq!(json!(s.state().performance_inputs), pins);
}

// Synthetic corruption cases get new capsules/IDs; original fixture bytes stay intact.
fn altered(
    s: &Session,
    w: &mut Workspace,
    r: &PlannedValueRequest,
    change: impl FnOnce(&mut sam_domain::baselines::BaselineContent),
) -> (Session, PlannedValueRequest) {
    let mut b = s.baseline(&r.baseline_id).unwrap();
    change(&mut b);
    if let Some(c) = b.calculation.as_mut() {
        c.input_sha256 = sam_domain::sha256(
            &serde_json::to_vec(&(&b.document.input, &b.document.resource_directory)).unwrap(),
);
        c.settings_sha256 = sam_domain::sha256(&serde_json::to_vec(&b.document.settings).unwrap());
    }
    let capsule = sam_domain::baselines::Baseline::capture(&b).unwrap();
    let id = capsule.id();
    let mut state = s.state().clone();
    state.baselines.insert(id.clone(), capsule);
    w.save(w.load("PV").unwrap().revision, &state).unwrap();
    let reopened = Session::open(w, "PV").unwrap();
    let req = PlannedValueRequest {
        baseline_id: id,
        expected_revision: reopened.revision(),
        data_date: r.data_date.clone(),
    };
    (reopened, req)
}
#[test]
fn planned_value_old_missing_and_ambiguous_frozen_dates_stay_unknown() {
    let (s, mut w, r) = fixture();
    for case in 0..8 {
        let (changed, req) = altered(&s, &mut w, &r, |b| {
            if case == 0 {
                b.calculation = None;
                return;
            }
            let c = b.calculation.as_mut().unwrap();
            match case {
                1 => c.engine_source_sha256 = "0".repeat(64),
                2 => c.activities.push(c.activities[0].clone()),
                3 => {
                    c.activities[0]
.values
.remove(sam_domain::assignments::RESULT_FIELD);
                }
                4..=6 => {
                    let key = sam_domain::assignments::RESULT_FIELD;
                    let mut windows: Value =
                        serde_json::from_str(&c.activities[0].values[key]).unwrap();
                    match case {
                        4 => windows[0]["finish"] = json!("2150-01-05 16:00"),
                        5 => windows = json!([]),
                        _ => {
                            let x = windows[0].clone();
                            windows.as_array_mut().unwrap().push(x);
                        }
                    }
                    c.activities[0]
.values
.insert(key.into(), windows.to_string());
                }
                _ => c.profile = "unknown".into(),
            }
        });
        let before = json!(changed.state());
        let report = changed.planned_value(&req).unwrap();
        assert!(report.rows[0].planned_value.is_none(), "case {case}");
        assert!(report.rows[0].baseline_start.is_none());
        assert!(report.rows[0].budget.is_some());
        assert_eq!(json!(changed.state()), before);
        assert_eq!(
            changed.state().baselines[&r.baseline_id],
            s.state().baselines[&r.baseline_id]
);
    }
}
#[test]
fn planned_value_zero_unknown_dated_mixed_and_large_derived_budget() {
    let (mut s, mut w, mut r) = fixture();
    cutoff(&mut s, &mut w, &mut r, "2150-01-05 12:00");
    for case in 0..6 {
        let (changed, req) = altered(&s, &mut w, &r, |b| match case {
            0 => {
                b.document.input.activities[0].resources[0]["planned_units_hours"] = json!("0.000")
            }
            1 => b.document.resource_directory[0].flat_price_per_hour = None,
            2 => {
                b.document.resource_directory[0].flat_price_per_hour = None;
                b.document.resource_directory[0].dated_prices=serde_json::from_value(json!([{"effective":"2150-01-05 08:00","price_per_hour":{"currency":"CAD","amount":"3"}}])).unwrap();
            }
            3 => {
                let mut extra = b.document.resource_directory[0].clone();
                extra.id = "S".into();
                extra.flat_price_per_hour.as_mut().unwrap().currency = "USD".into();
                b.document.resource_directory.push(extra);
                let mut assignment = b.document.input.activities[0].resources[0].clone();
                assignment["resource_id"] = json!("S");
                b.document.input.activities[0].resources.push(assignment);
            }
            4 => b.document.input.activities[0].resources.clear(),
            _ => {
                b.document.input.activities[0].resources[0]["planned_units_hours"] =
                    json!("999999999999999999");
                b.document.resource_directory[0]
.flat_price_per_hour
.as_mut()
.unwrap()
.amount = "999999999999999999".into();
            }
        });
        let report = changed.planned_value(&req).unwrap();
        let row = &report.rows[0];
        match case {
            0 => {
                assert_eq!(row.budget.as_ref().unwrap().amount, "0");
                assert_eq!(row.planned_value.as_ref().unwrap().amount, "0");
            }
            5 => {
                assert_eq!(
                    row.budget.as_ref().unwrap().amount,
                    "999999999999999998000000000000000001"
);
                assert_eq!(
                    row.planned_value.as_ref().unwrap().amount,
                    "999999999999999998000000000000000001/2"
);
            }
            _ => {
                assert!(row.budget.is_none(), "case {case}");
                assert!(row.planned_value.is_none());
            }
        }
    }
}
#[test]
fn planned_value_progress_unknown_records_and_minute_cutoff_refused() {
    let (s, mut w, r) = fixture();
    let (changed, req) = altered(&s, &mut w, &r, |b| {
        b.document.input.activities[0].status = "in_progress".into();
        b.document.input.activities[0].actual_start = Some("2150-01-04 08:00".into());
        b.document.input.activities[0].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(8));
        b.document.input.activities[0].resources[0]["actual_units_hours"] = json!("0");
    });
    assert!(
        changed.planned_value(&req).unwrap().rows[0]
.planned_value
.is_none()
);
    let (changed, req) = altered(&s, &mut w, &r, |b| {
        b.document.input.activities[0].resources = vec![json!({"kind":"opaque"})]
    });
    assert!(changed.planned_value(&req).is_err());
    let mut s = Session::open(&w, "PV").unwrap();
    let mut r = r.clone();
    cutoff(&mut s, &mut w, &mut r, "2150-01-05 09:30");
    assert!(s.planned_value(&r).unwrap_err().contains("whole-hour"));
}

#[test]
fn planned_value_large_budget_reduces_long_duration_fraction_before_multiplication() {
    let (original, _, _) = fixture();
    let mut doc = original.document().clone();
    doc.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    doc.input.calendar.work_intervals = vec![["08:00".into(), "18:00".into()]];
    doc.input.activities[0].duration_hours = sam_domain::schedule::Hours::from_whole(1000);
    for key in ["planned_units_hours", "remaining_units_hours"] {
        doc.input.activities[0].resources[0][key] = json!("999999999999999999");
    }
    doc.resource_directory[0]
.flat_price_per_hour
.as_mut()
.unwrap()
.amount = "999999999999999999".into();
    let mut s = Session::new(doc).unwrap();
    s.schedule().unwrap();
    let path = std::env::temp_dir().join(format!(
        "sam-pv-long-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    let baseline_id = s.capture_baseline("Large long-duration budget").unwrap();
    s.save(&mut w).unwrap();
    let mut r = PlannedValueRequest {
        baseline_id,
        expected_revision: s.revision(),
        data_date: s.document().input.project.data_date.clone(),
    };
    let frozen = s.state().baselines.clone();
    // Independent civil arithmetic: ten working hours each day; cutoff at the 50th/100th shift end.
    let first = chrono::NaiveDate::from_ymd_opt(2150, 1, 5).unwrap();
    for (days, hours, amount) in [
        (49, 500, "999999999999999998000000000000000001/2"),
        (99, 1000, "999999999999999998000000000000000001"),
    ] {
        let date = (first + chrono::TimeDelta::days(days))
.and_hms_opt(18, 0, 0)
.unwrap()
.format("%Y-%m-%d %H:%M")
.to_string();
        cutoff(&mut s, &mut w, &mut r, &date);
        let before = json!(s.state());
        let report = s.planned_value(&r).unwrap();
        assert_eq!(report.rows[0].elapsed_working_hours, Some(hours));
        assert_eq!(
            report.rows[0].planned_value.as_ref().unwrap().amount,
            amount
);
        assert_eq!(s.state().baselines, frozen);
        assert_eq!(json!(s.state()), before);
    }
}
