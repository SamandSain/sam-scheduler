use sam_commands::{Session, new_document};
use sam_domain::baselines::{Baseline, BaselineSlot};
use sam_storage::Workspace;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
#[test]
fn reserved_float_delta_is_read_only_and_survives_reopen() {
    let p = std::env::temp_dir().join(format!(
        "baseline-float-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&p).unwrap();
    let mut s = Session::new(new_document("FLT", "Float", "2167-04-04 08:00").unwrap()).unwrap();
    activity(&mut s, "LONG", 8);
    activity(&mut s, "SHORT", 3);
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Frozen float").unwrap();
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.save(&mut w).unwrap();
    let capsule = s.state().baselines[&id].clone();
    activity(&mut s, "LONG", 10);
    assert!(
        s.compare_baseline(BaselineSlot::Primary)
.unwrap()
.rows
.iter()
.all(|r| r.total_float_delta_hours.is_none())
);
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let report = s.compare_baseline(BaselineSlot::Primary).unwrap();
    let row = report
.rows
.iter()
.find(|r| r.activity_id == "SHORT")
.unwrap();
    assert_eq!(row.baseline.total_float_hours.as_deref(), Some("5"));
    assert_eq!(row.current.total_float_hours.as_deref(), Some("7"));
    assert_eq!(row.total_float_delta_hours, Some(2));
    let out = p.with_extension("comparison.json");
    s.export_baseline_comparison(BaselineSlot::Primary, &out)
.unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(out).unwrap()).unwrap(),
        json!(report)
);
    assert_eq!(json!(s.state()), before);
    assert_eq!(s.state().baselines[&id], capsule);
    assert_eq!(
        json!(
            Session::open(&w, "FLT")
.unwrap()
.compare_baseline(BaselineSlot::Primary)
.unwrap()
),
        json!(report)
);
}
#[test]
fn baseline_comparison_export_is_create_only_and_retains_state() {
    let (mut s, mut w, _id) = fixture();
    activity(&mut s, "A", 8);
    activity(&mut s, "C", 6);
    s.save(&mut w).unwrap();
    let s = Session::open(&w, "CMP").unwrap();
    let before = json!(s.state());
    let expected = json!(s.compare_baseline(BaselineSlot::Primary).unwrap());
    assert_eq!(expected["project_id"], "CMP");
    assert_eq!(expected["project_name"], "Comparison");
    let path = std::env::temp_dir().join(format!(
        "comparison-export-{}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    s.export_baseline_comparison(BaselineSlot::Primary, &path)
.unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        expected
);
    assert_eq!(expected["rows"][0]["planned_duration_delta_hours"], 5);
    assert_eq!(expected["rows"][2]["presence"], "added");
    assert!(expected["rows"][2]["planned_duration_delta_hours"].is_null());
    assert!(
        s.export_baseline_comparison(BaselineSlot::Primary, &path)
.is_err()
);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(json!(s.state()), before);
    let live_path = path.with_extension("live.json");
    s.export_baseline_comparison(BaselineSlot::Secondary, &live_path)
.unwrap();
    let live: serde_json::Value =
        serde_json::from_slice(&std::fs::read(live_path).unwrap()).unwrap();
    assert_eq!(live["project_id"], "CMP");
    assert_eq!(live["project_name"], "Comparison");
    assert!(live["baseline_id"].is_null());
}
#[test]
fn reserved_planned_duration_comparison_is_read_only_and_survives_reopen() {
    let p = std::env::temp_dir().join(format!(
        "baseline-duration-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&p).unwrap();
    let mut s = Session::new(new_document("DUR", "Duration", "2165-03-02 08:00").unwrap()).unwrap();
    activity(&mut s, "Q", 11);
    activity(&mut s, "R", 7);
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Frozen durations").unwrap();
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.save(&mut w).unwrap();
    let capsule = s.state().baselines[&id].clone();
    let mut state = s.state().clone();
    state.document.input.activities.retain(|a| a.id != "R");
    state.document.activity_names.remove("R");
    w.save(s.revision(), &state).unwrap();
    let mut s = Session::open(&w, "DUR").unwrap();
    activity(&mut s, "Q", 4);
    activity(&mut s, "S", 9);
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let report = s.compare_baseline(BaselineSlot::Primary).unwrap();
    let rows = report
.rows
.iter()
.map(|r| {
            (
                r.activity_id.as_str(),
                r.baseline_planned_duration_hours.map(|h| h.to_string()),
                r.current_planned_duration_hours.map(|h| h.to_string()),
                r.planned_duration_delta_hours.map(|h| h.to_string()),
)
        })
.collect::<Vec<_>>();
    assert_eq!(
        rows,
        vec![
            ("Q", Some("11".into()), Some("4".into()), Some("-7".into())),
            ("R", Some("7".into()), None, None),
            ("S", None, Some("9".into()), None)
        ]
);
    assert_eq!(json!(s.state()), before);
    assert_eq!(s.state().baselines[&id], capsule);
    assert_eq!(
        json!(
            Session::open(&w, "DUR")
.unwrap()
.compare_baseline(BaselineSlot::Primary)
.unwrap()
),
        json!(report)
);
}
fn fixture() -> (Session, Workspace, String) {
    let p = std::env::temp_dir().join(format!(
        "baseline-compare-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&p).unwrap();
    let mut d = new_document("CMP", "Comparison", "2115-07-01 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, h) in [("A", 3), ("B", 2)] {
        activity(&mut s, id, h);
    }
    s.execute(
        serde_json::from_value(json!({"command":"link","predecessor":"A","successor":"B"}))
.unwrap(),
)
.unwrap();
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Frozen").unwrap();
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.save(&mut w).unwrap();
    (s, w, id)
}
fn activity(s: &mut Session, id: &str, h: u32) {
    let old = s
.document()
.input
.activities
.iter()
.any(|a| a.id == id)
.then_some(id);
    s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":old,"id":id,"name":id,"wbs":"ROOT","duration_hours":h})).unwrap()).unwrap();
}
#[test]
fn paired_remaining_dates_are_frozen_and_minute_deltas_include_lunch() {
    let (mut s, mut w, id) = fixture();
    let frozen = s.state().baselines[&id].clone();
    activity(&mut s, "A", 5);
    let missing = s.compare_baseline(BaselineSlot::Primary).unwrap();
    assert!(missing.rows.iter().all(|r| r.current.remaining_start.is_none() && r.start_delta_elapsed_minutes.is_none()));
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let r = s.compare_baseline(BaselineSlot::Primary).unwrap();
    assert_eq!(
        r.rows[0].baseline.remaining_finish.as_deref(),
        Some("2115-07-01 11:00")
);
    assert_eq!(
        r.rows[0].current.remaining_finish.as_deref(),
        Some("2115-07-01 14:00")
);
    assert_eq!(r.rows[0].finish_delta_elapsed_minutes, Some(180));
    assert_eq!(r.rows[1].start_delta_elapsed_minutes, Some(180));
    assert_eq!(r.rows[1].finish_delta_elapsed_minutes, Some(120));
    assert_eq!(json!(s.state()), before);
    assert_eq!(s.state().baselines[&id], frozen);
    let reopened = Session::open(&w, "CMP").unwrap();
    assert_eq!(
        json!(reopened.compare_baseline(BaselineSlot::Primary).unwrap()),
        json!(r)
);
    assert!(
        s.compare_baseline(BaselineSlot::Secondary)
.unwrap()
.rows
.iter()
.all(|r| r.finish_delta_elapsed_minutes == Some(0))
);
}
#[test]
fn missing_rows_and_unscheduled_snapshots_never_create_zeroes() {
    let (s, mut w, id) = fixture();
    let mut state = s.state().clone();
    state.document.input.activities.retain(|a| a.id != "B");
    state.document.activity_names.remove("B");
    state.document.input.relationships.clear();
    state.calculation = None;
    w.save(s.revision(), &state).unwrap();
    let mut s = Session::open(&w, "CMP").unwrap();
    activity(&mut s, "C", 1);
    s.save(&mut w).unwrap();
    let unscheduled = s.capture_baseline("No calculation").unwrap();
    s.assign_baseline(BaselineSlot::Secondary, Some(&unscheduled))
.unwrap();
    s.schedule().unwrap();
    let r = s.compare_baseline(BaselineSlot::Primary).unwrap();
    assert_eq!(
        r.rows
.iter()
.map(|r| (r.activity_id.as_str(), r.presence))
.collect::<Vec<_>>(),
        vec![("A", "matched"), ("B", "removed"), ("C", "added")]
);
    assert_eq!(r.rows[1].current.remaining_start, None);
    assert_eq!(r.rows[2].baseline.remaining_start, None);
    assert!(r.rows[1].total_float_delta_hours.is_none());
    assert!(r.rows[2].total_float_delta_hours.is_none());
    assert_eq!(r.baseline_id, Some(id));
    assert!(
        s.compare_baseline(BaselineSlot::Secondary)
.unwrap()
.rows
.iter()
.all(|r| r.finish_delta_elapsed_minutes.is_none())
);
}
#[test]
fn comparison_float_rejects_noncanonical_missing_and_overflow_without_losing_pairs() {
    let (s, mut w, id) = fixture();
    for (old, expected) in [
        (Some("-3"), Some(3)),
        (Some("5"), Some(-5)),
        (Some("01"), None),
        (Some("1.0"), None),
        (None, None),
        (Some("-9223372036854775808"), None),
    ] {
        let mut state = s.state().clone();
        let mut frozen = s.baseline(&id).unwrap();
        let old_values = &mut frozen.calculation.as_mut().unwrap().activities[0].values;
        match old {
            Some(v) => {
                old_values.insert("total_float_hr_cnt".into(), v.into());
            }
            None => {
                old_values.remove("total_float_hr_cnt");
            }
        }
        let frozen = Baseline::capture(&frozen).unwrap();
        let frozen_id = frozen.id();
        state.baselines.insert(frozen_id.clone(), frozen);
        state
.baseline_assignments
.insert(BaselineSlot::Primary, frozen_id);
        w.save(w.load("CMP").unwrap().revision, &state).unwrap();
        let opened = Session::open(&w, "CMP").unwrap();
        let before = json!(opened.state());
        let report = opened.compare_baseline(BaselineSlot::Primary).unwrap();
        let row = report.rows.iter().find(|r| r.activity_id == "A").unwrap();
        assert_eq!(row.baseline.total_float_hours.as_deref(), old);
        assert_eq!(row.current.total_float_hours.as_deref(), Some("0"));
        assert_eq!(row.total_float_delta_hours, expected);
        if expected.is_none() {
            assert!(
                row.delta_unavailable
.as_deref()
.unwrap()
.contains("unavailable")
);
        }
        assert_eq!(json!(opened.state()), before);
    }
}
#[test]
fn completed_and_changed_status_refuse_float_and_export_the_same_report() {
    let (mut s, mut w, _) = fixture();
    s.execute(serde_json::from_value(json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2115-06-29 08:00","actual_finish":"2115-06-29 11:00","remaining_duration_hours":0})).unwrap()).unwrap();
    s.schedule().unwrap();
    let changed = s.compare_baseline(BaselineSlot::Primary).unwrap();
    let a = changed.rows.iter().find(|r| r.activity_id == "A").unwrap();
    assert_eq!(a.baseline_status.as_deref(), Some("not_started"));
    assert_eq!(a.current_status.as_deref(), Some("completed"));
    assert!(a.total_float_delta_hours.is_none());
    assert!(
        a.delta_unavailable
.as_deref()
.unwrap()
.contains("status differs")
);
    s.save(&mut w).unwrap();
    let completed = s.capture_baseline("Completed activity").unwrap();
    s.assign_baseline(BaselineSlot::Secondary, Some(&completed))
.unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let same = s.compare_baseline(BaselineSlot::Secondary).unwrap();
    let a = same.rows.iter().find(|r| r.activity_id == "A").unwrap();
    assert_eq!(a.baseline_status.as_deref(), Some("completed"));
    assert_eq!(a.current_status.as_deref(), Some("completed"));
    assert!(a.total_float_delta_hours.is_none());
    assert!(
        a.delta_unavailable
.as_deref()
.unwrap()
.contains("completed")
);
    let path = w.path().with_extension("completed-comparison.json");
    s.export_baseline_comparison(BaselineSlot::Secondary, &path)
.unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
        json!(same)
);
    assert_eq!(json!(s.state()), before);
    assert_eq!(
        json!(
            Session::open(&w, "CMP")
.unwrap()
.compare_baseline(BaselineSlot::Secondary)
.unwrap()
),
        json!(same)
);
}
#[test]
fn activity_calendar_mismatch_retains_pairs_and_blocks_deltas() {
    let (s, mut w, _) = fixture();
    let mut state = s.state().clone();
    let mut alternate = state.document.input.calendar.clone();
    alternate.id = "ALT".into();
    state.document.input.additional_calendars.push(alternate);
    state.calculation = None;
    w.save(s.revision(), &state).unwrap();
    let mut s = Session::open(&w, "CMP").unwrap();
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Two calendars").unwrap();
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.save(&mut w).unwrap();
    let mut state = s.state().clone();
    state
.document
.input
.activities
.iter_mut()
.find(|a| a.id == "A")
.unwrap()
.calendar = "ALT".into();
    state.calculation = None;
    w.save(s.revision(), &state).unwrap();
    let mut s = Session::open(&w, "CMP").unwrap();
    s.schedule().unwrap();
    let report = s.compare_baseline(BaselineSlot::Primary).unwrap();
    let a = report.rows.iter().find(|r| r.activity_id == "A").unwrap();
    assert!(a.baseline.total_float_hours.is_some());
    assert!(a.current.total_float_hours.is_some());
    assert!(a.total_float_delta_hours.is_none());
    assert!(a.start_delta_elapsed_minutes.is_none());
    assert!(a.delta_unavailable.as_deref().unwrap().contains("calendar"));
    let b = report.rows.iter().find(|r| r.activity_id == "B").unwrap();
    assert!(b.total_float_delta_hours.is_some());
    let path = w.path().with_extension("activity-calendar.json");
    s.export_baseline_comparison(BaselineSlot::Primary, &path)
.unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap(),
        json!(report)
);
}
#[test]
fn differing_historical_engine_and_calendars_keep_pairs_but_refuse_deltas() {
    let (s, mut w, id) = fixture();
    for engine in [true, false] {
        let mut state = s.state().clone();
        let mut b = s.baseline(&id).unwrap();
        if engine {
            b.calculation.as_mut().unwrap().engine_source_sha256 = "0".repeat(64);
        } else {
            b.document.input.calendar.hours_per_day = sam_domain::schedule::Hours::from_whole(7);
            b.calculation.as_mut().unwrap().input_sha256 = sam_domain::sha256(
                &serde_json::to_vec(&(&b.document.input, &b.document.resource_directory)).unwrap(),
);
        }
        let b = Baseline::capture(&b).unwrap();
        let changed = b.id();
        state.baselines.insert(changed.clone(), b);
        state
.baseline_assignments
.insert(BaselineSlot::Primary, changed);
        let rev = w.load("CMP").unwrap().revision;
        w.save(rev, &state).unwrap();
        let opened = Session::open(&w, "CMP").unwrap();
        let r = opened.compare_baseline(BaselineSlot::Primary).unwrap();
        assert!(r.rows.iter().all(|r| r.baseline.remaining_start.is_some()
            && r.finish_delta_elapsed_minutes.is_none()
            && r.total_float_delta_hours.is_none()));
        assert!(r.notices.iter().any(|n| n.contains(if engine {
            "engine or profile"
        } else {
            "calendars differ"
        })));
        assert!(
            r.notices
.iter()
.any(|n| n.contains("Date and total float deltas unavailable"))
);
        let path = w.path().with_extension(if engine {
            "engine.json"
        } else {
            "calendar.json"
        });
        opened
.export_baseline_comparison(BaselineSlot::Primary, &path)
.unwrap();
        let exported: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(exported, json!(r));
    }
}
#[test]
fn future_result_fields_preserve_raw_verification_names_and_export() {
    let (s, mut w, id) = fixture();
    let mut state = s.state().clone();
    let raw = &state.baselines[&id].snapshot_json;
    // Insert only a future result property; input/settings substrings remain byte-exact.
    let raw = raw.replacen(
        "\"calculation\":{",
        "\"calculation\":{\"future_result\":true,",
        1,
);
    let b = Baseline { snapshot_json: raw, inherited_from: None, xml_source: None, display_id: None, converted_from: None, captured_as: None, baseline_type: None, date_added: None, last_update: None, shown: None };
    let future = b.id();
    b.verify(&future, "CMP").unwrap();
    assert!(b.read(&future, "CMP").is_err());
    state.baselines.clear();
    state.baselines.insert(future.clone(), b.clone());
    state.baseline_assignments.clear();
    w.save(s.revision(), &state).unwrap();
    let mut opened = Session::open(&w, "CMP").unwrap();
    assert_eq!(opened.list_baselines()[0].name, "Frozen");
    assert!(
        opened
.capture_baseline(" Frozen ")
.unwrap_err()
.contains("already exists")
);
    assert!(
        opened
.assign_baseline(BaselineSlot::Primary, Some(&future))
.is_err()
);
    activity(&mut opened, "C", 1);
    opened.save(&mut w).unwrap();
    let path = w.path().with_extension("snapshot.json");
    opened.export_baseline(&future, &path).unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), b.snapshot_json);
}
