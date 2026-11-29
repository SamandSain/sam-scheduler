#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::earned_value::EarnedValueRequest;
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn path(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "sam-si-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
))
}
fn fixture(price: &str, units: &str) -> (Session, Workspace, EarnedValueRequest) {
    let mut s =
        Session::new(new_document("SI", "Indicators", "2158-01-02 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":units,"remaining_units_hours":units}),
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":price}}),
    ] {
        apply(&mut s, v);
    }
    s.schedule().unwrap();
    let mut w = Workspace::create(&path("db")).unwrap();
    s.save(&mut w).unwrap();
    let baseline_id = s.capture_baseline("Frozen").unwrap();
    s.save(&mut w).unwrap();
    apply(
        &mut s,
        json!({"command":"project_details","name":"Indicators","planned_start":"2158-01-02 08:00","data_date":"2158-01-02 12:00"}),
);
    s.save(&mut w).unwrap();
    let request = serde_json::from_value(json!({"baseline_id":baseline_id,"expected_revision":s.revision(),"data_date":"2158-01-02 12:00","performance":[{"activity_id":"A","percent":"50"}]})).unwrap();
    (s, w, request)
}
#[test]
fn frozen_wbs_inputs_keep_current_only_and_unknown_activities_explicit() {
    let (mut s, mut w, mut r) = fixture("0.01", "1");
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"Added","wbs":"ROOT","duration_hours":8}),
);
    s.save(&mut w).unwrap();
    r.expected_revision = s.revision();
    let before = json!(s.state());
    let report = json!(s.wbs_schedule_indicator_inputs(&r).unwrap());
    assert_eq!(report["wbs"][0]["direct_activity_ids"], json!(["A"]));
    assert_eq!(
        report["wbs"][0]["subtree"]["earned"]["total"]["amount"],
        "1/200"
);
    assert_eq!(
        report["wbs"][0]["subtree"]["planned_value"]["total"]["amount"],
        "1/200"
);
    assert_eq!(
        report["wbs"][0]["subtree"]["schedule_variance"]["amount"],
        "0"
);
    assert_eq!(
        report["wbs"][0]["subtree"]["schedule_performance_index"],
        "1"
);
    assert!(
        report["activities"]["rows"]
.as_array()
.unwrap()
.iter()
.any(|row| row["activity_id"] == "B" && row["presence"] == "added")
);
    r.performance.clear();
    let unknown = json!(s.wbs_schedule_indicator_inputs(&r).unwrap());
    // With no manual performance percent, B34 uses the standard "activity percent complete" technique: the activity's own
    // % Complete gives the earned value.
    assert!(!unknown["wbs"][0]["subtree"]["earned"]["total"].is_null());
    assert_eq!(
        unknown["wbs"][0]["subtree"]["earned"]["unknown_activity_ids"],
        json!([])
);
    assert_eq!(json!(s.state()), before);
}
#[test]
fn signed_exact_variance_all_signs_and_large_derived_integers() {
    for (price, units, expected) in [
        ("0.01", "1", ["-1/200", "0", "1/200"]),
        (
            "80000000000000000",
            "12.5",
            ["-500000000000000000", "0", "500000000000000000"],
),
    ] {
        let (s, _, mut r) = fixture(price, units);
        for ((percent, sv), spi) in ["0", "50", "100"]
.into_iter()
.zip(expected)
.zip(["0", "1", "2"])
        {
            r.performance[0].percent = Some(percent.into());
            let report = s.schedule_indicators(&r).unwrap();
            let a = &report.rows[0];
            assert_eq!(a.schedule_variance.as_ref().unwrap().amount, sv);
            assert_eq!(a.schedule_performance_index.as_deref(), Some(spi));
        }
    }
}
#[test]
fn zero_and_missing_inputs_never_invent_a_ratio_or_money() {
    let (s, _, mut r) = fixture("0", "1");
    let a = s.schedule_indicators(&r).unwrap().rows.remove(0);
    assert_eq!(a.schedule_variance.unwrap().amount, "0");
    assert!(a.schedule_performance_index.is_none());
    assert!(a.notices.iter().any(|x| x.contains("zero")));
    r.performance.clear();
    let a = s.schedule_indicators(&r).unwrap().rows.remove(0);
    // With no manual performance percent, B34 uses the standard "activity percent complete" technique: the activity's own
    // % Complete gives the earned value.
    assert!(a.earned.is_some());
}
#[test]
fn join_rejects_identity_and_membership_drift_and_refuses_currency_conversion() {
    let (s, _, r) = fixture("0.01", "1");
    let report = s.schedule_indicators(&r).unwrap();
    for field in [
        "project_id",
        "baseline_name",
        "document_sha256",
        "state_sha256",
        "engine_source_sha256",
    ] {
        let mut bad = json!(report.planned_value);
        bad[field] = json!("different");
        assert!(
            sam_engine::schedule_indicators(
                &report.earned_cost,
                &serde_json::from_value(bad).unwrap()
)
.is_err()
);
    }
    for field in ["baseline_revision", "current_revision"] {
        let mut bad = json!(report.planned_value);
        bad[field] = json!(999);
        assert!(
            sam_engine::schedule_indicators(
                &report.earned_cost,
                &serde_json::from_value(bad).unwrap()
)
.is_err()
);
    }
    for (field, value) in [
        ("baseline_id", json!("other")),
        ("data_date", json!("2158-01-02 13:00")),
        ("expected_revision", json!(999)),
    ] {
        let mut bad = json!(report.planned_value);
        bad["request"][field] = value;
        assert!(
            sam_engine::schedule_indicators(
                &report.earned_cost,
                &serde_json::from_value(bad).unwrap()
)
.is_err()
);
    }
    for mode in 0..4 {
        let mut bad = json!(report.planned_value);
        match mode {
            0 => bad["rows"] = json!([]),
            1 => {
                let row = bad["rows"][0].clone();
                bad["rows"].as_array_mut().unwrap().push(row);
            }
            2 => bad["rows"][0]["activity_id"] = json!("unmatched"),
            _ => bad["rows"][0]["planned_value"]["currency"] = json!("USD"),
        }
        let result = sam_engine::schedule_indicators(
            &report.earned_cost,
            &serde_json::from_value(bad).unwrap(),
);
        if mode < 3 {
            assert!(result.is_err());
        } else {
            let a = result.unwrap().remove(0);
            assert!(a.schedule_variance.is_none() && a.schedule_performance_index.is_none());
            assert!(a.notices[0].contains("currencies differ"));
        }
    }
    let mut e = json!(report.earned_cost);
    let row = e["rows"][0].clone();
    e["rows"].as_array_mut().unwrap().push(row);
    assert!(
        sam_engine::schedule_indicators(&serde_json::from_value(e).unwrap(), &report.planned_value)
.is_err()
);
}
#[test]
fn read_only_saved_route_export_reopen_and_request_guards() {
    let (mut s, mut w, mut r) = fixture("0.01", "1");
    s.stage_performance_inputs(&r, false).unwrap();
    s.save(&mut w).unwrap();
    r.expected_revision = s.revision();
    let before = json!(s.state());
    let rev = s.revision();
    let saved = s.saved_schedule_indicators().unwrap();
    let wbs_saved = json!(s.saved_wbs_schedule_indicators().unwrap());
    let explicit = json!(s.wbs_schedule_indicator_inputs(&r).unwrap());
    assert_eq!(wbs_saved["wbs"], explicit["wbs"]);
    assert_eq!(wbs_saved["activities"], json!(saved));
    assert!(explicit["activities"]["earned_cost"]["saved_inputs"].is_null());
    assert!(wbs_saved["activities"]["earned_cost"]["saved_inputs"].is_object());
    let wbs_out = path("wbs-export.json");
    s.export_saved_wbs_schedule_indicators(&wbs_out).unwrap();
    let wbs_bytes = std::fs::read(&wbs_out).unwrap();
    assert!(s.export_wbs_schedule_indicators(&r, &wbs_out).is_err());
    assert_eq!(std::fs::read(&wbs_out).unwrap(), wbs_bytes);
    assert_eq!(
        serde_json::from_slice::<Value>(&wbs_bytes).unwrap(),
        wbs_saved
);
    assert_eq!(
        json!(saved.rows),
        json!(s.schedule_indicators(&r).unwrap().rows)
);
    assert!(saved.earned_cost.saved_inputs.is_some());
    let out = path("export.json");
    s.export_saved_schedule_indicators(&out).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(s.export_saved_schedule_indicators(&out).is_err());
    assert_eq!(std::fs::read(&out).unwrap(), bytes);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!(saved)
);
    assert_eq!(
        json!(
            Session::open(&w, "SI")
.unwrap()
.saved_schedule_indicators()
.unwrap()
),
        json!(saved)
);
    assert_eq!(json!(s.state()), before);
    assert_eq!(s.revision(), rev);
    let mut bad = r.clone();
    bad.expected_revision -= 1;
    assert!(
        s.schedule_indicators(&bad)
.unwrap_err()
.contains("Revision")
);
    bad = r.clone();
    bad.data_date = "2158-01-02 13:00".into();
    assert!(
        s.schedule_indicators(&bad)
.unwrap_err()
.contains("Data Date")
);
    bad = r.clone();
    bad.baseline_id = "0".repeat(64);
    assert!(s.schedule_indicators(&bad).is_err());
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":null}),
);
    assert!(s.schedule_indicators(&r).unwrap_err().contains("Commit"));
    assert!(
        s.saved_schedule_indicators()
.unwrap_err()
.contains("Commit")
);
    s.save(&mut w).unwrap();
    assert!(s.saved_schedule_indicators().unwrap_err().contains("stale"));
    assert!(
        s.saved_wbs_schedule_indicators()
.err()
.unwrap()
.contains("stale")
);
    assert_eq!(
        json!(s.state().performance_inputs),
        before["performance_inputs"]
);
}
#[test]
fn old_source_and_missing_frozen_calculation_never_gain_planned_figures() {
    let (s, mut w, r) = fixture("0.01", "1");
    for missing in [false, true] {
        let mut b = s.baseline(&r.baseline_id).unwrap();
        if missing {
            b.calculation = None;
        } else {
            b.calculation.as_mut().unwrap().engine_source_sha256 = "0".repeat(64);
        }
        let b = sam_domain::baselines::Baseline::capture(&b).unwrap();
        let id = b.id();
        let mut state = s.state().clone();
        state.baselines.insert(id.clone(), b);
        w.save(w.load("SI").unwrap().revision, &state).unwrap();
        let s = Session::open(&w, "SI").unwrap();
        let before = json!(s.state());
        let mut r = r.clone();
        r.baseline_id = id;
        r.expected_revision = s.revision();
        let a = s.schedule_indicators(&r).unwrap().rows.remove(0);
        assert!(
            a.earned.is_some()
                && a.planned_value.is_none()
                && a.schedule_variance.is_none()
                && a.schedule_performance_index.is_none()
);
        assert_eq!(json!(s.state()), before);
    }
}
#[test]
fn saved_source_pin_is_not_silently_migrated() {
    let (mut s, mut w, r) = fixture("0.01", "1");
    s.stage_performance_inputs(&r, false).unwrap();
    s.save(&mut w).unwrap();
    let mut state = s.state().clone();
    state
.performance_inputs
.as_mut()
.unwrap()
.engine_source_sha256 = "0".repeat(64);
    w.save(s.revision(), &state).unwrap();
    let s = Session::open(&w, "SI").unwrap();
    assert!(
        s.saved_schedule_indicators()
.unwrap_err()
.contains("old calculation source")
);
    assert_eq!(
        json!(s.state().performance_inputs),
        json!(state.performance_inputs)
);
}

#[test]
fn reserved_nested_removed_mixed_and_current_tree_drift() {
    let mut s = Session::new(new_document("DRIFT", "Drift", "2159-02-05 08:00").unwrap()).unwrap();
    for (id, parent) in [
        ("MID", "ROOT"),
        ("LEAF", "MID"),
        ("OTHER", "ROOT"),
        ("EMPTY", "MID"),
        ("SINGLE", "ROOT"),
    ] {
        apply(
            &mut s,
            json!({"command":"add_wbs","id":id,"name":id,"parent":parent}),
);
    }
    for (id, wbs, currency, price) in [
        ("A", "MID", "CAD", "0.12"),
        ("B", "LEAF", "CAD", "0.20"),
        ("C", "MID", "USD", "0.30"),
        ("Z", "OTHER", "CAD", "0"),
        ("D", "SINGLE", "CAD", "0.14"),
    ] {
        for v in [
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":wbs,"duration_hours":8}),
            json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}),
            json!({"command":"add_resource_assignment","activity_id":id,"resource_id":id,"planned_units_hours":"1","remaining_units_hours":"1"}),
            json!({"command":"set_resource_price","resource_id":id,"price":{"currency":currency,"amount":price}}),
        ] {
            apply(&mut s, v);
        }
    }
    s.schedule().unwrap();
    let mut w = Workspace::create(&path("drift-db")).unwrap();
    s.save(&mut w).unwrap();
    let baseline_id = s.capture_baseline("Frozen drift").unwrap();
    s.save(&mut w).unwrap();
    let frozen = json!(s.baseline(&baseline_id).unwrap());
    for v in [
        json!({"command":"remove_resource_assignment","activity_id":"B","resource_id":"B"}),
        json!({"command":"delete_activity","id":"B"}),
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Moved","wbs":"OTHER","duration_hours":8}),
        json!({"command":"upsert_activity","previous_id":null,"id":"NEW","name":"Added","wbs":"LEAF","duration_hours":8}),
        json!({"command":"edit_wbs","id":"MID","name":"Renamed","parent":"ROOT"}),
        json!({"command":"project_details","name":"Drift","planned_start":"2159-02-05 08:00","data_date":"2159-02-05 12:00"}),
    ] {
        apply(&mut s, v);
    }
    s.save(&mut w).unwrap();
    let r: EarnedValueRequest = serde_json::from_value(json!({"baseline_id":baseline_id,"expected_revision":s.revision(),"data_date":"2159-02-05 12:00","performance":[{"activity_id":"A","percent":"25"},{"activity_id":"C","percent":"75"},{"activity_id":"D","percent":"25"},{"activity_id":"Z","percent":"50"}]})).unwrap();
    let before = json!(s.state());
    let report = json!(s.wbs_schedule_indicator_inputs(&r).unwrap());
    let row = |id: &str| {
        report["wbs"]
.as_array()
.unwrap()
.iter()
.find(|x| x["wbs_id"] == id)
.unwrap()
    };
    assert_eq!(row("MID")["direct_activity_ids"], json!(["A", "C"]));
    assert_eq!(row("MID")["baseline_name"], "MID");
    assert_eq!(row("LEAF")["direct_activity_ids"], json!(["B"]));
    assert_eq!(
        row("LEAF")["subtree"]["earned"]["unknown_activity_ids"],
        json!(["B"])
);
    assert!(row("MID")["direct"]["earned"]["total"].is_null());
    assert!(row("MID")["direct"]["schedule_variance"].is_null());
    assert!(row("OTHER")["direct"]["schedule_performance_index"].is_null());
    assert_eq!(
        row("SINGLE")["direct"]["schedule_variance"]["amount"],
        "-7/200"
);
    assert_eq!(row("SINGLE")["direct"]["schedule_performance_index"], "1/2");
    assert!(row("EMPTY")["subtree"]["earned"]["total"].is_null());
    assert!(
        report["activities"]["rows"]
.as_array()
.unwrap()
.iter()
.any(|x| x["activity_id"] == "NEW" && x["presence"] == "added")
);
    assert_eq!(json!(s.state()), before);
    assert_eq!(json!(s.baseline(&r.baseline_id).unwrap()), frozen);
    if let Ok(dir) = std::env::var("SAM_INDICATOR_EVIDENCE") {
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        for (name, value) in [
            ("baseline.json", frozen),
            ("state.json", before),
            ("report.json", report),
        ] {
            let file = std::fs::OpenOptions::new()
.write(true)
.create_new(true)
.open(dir.join(name))
.unwrap();
            serde_json::to_writer_pretty(file, &value).unwrap();
        }
    }
}
