#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::earned_value::{EarnedValueRequest, EarnedValueRow};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn apply(s: &mut Session, value: Value) {
    reviewed_seed::run(s, value);
}
fn fixture() -> (Session, Workspace, EarnedValueRequest) {
    let mut s =
        Session::new(new_document("EV", "Earned cost", "2118-01-12 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"2.40"}}),
    ] {
        apply(&mut s, v);
    }
    let path = std::env::temp_dir().join(format!(
        "sam-ev-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut store = Workspace::create(&path).unwrap();
    s.save(&mut store).unwrap();
    let baseline_id = s.capture_baseline("Frozen budget").unwrap();
    s.save(&mut store).unwrap();
    apply(
        &mut s,
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2118-01-11 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"2","remaining_units_hours":"8"}]}),
);
    apply(
        &mut s,
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"currency":"CAD","amount":"10"}}),
);
    s.save(&mut store).unwrap();
    let req = serde_json::from_value(json!({"baseline_id":baseline_id,"expected_revision":s.revision(),"data_date":"2118-01-12 08:00","performance":[{"activity_id":"A","percent":"25"}]})).unwrap();
    (s, store, req)
}
fn row(s: &Session, r: &EarnedValueRequest) -> EarnedValueRow {
    s.earned_value(r).unwrap().rows.remove(0)
}

#[test]
fn saved_performance_inputs_reopen_undo_clear_and_preserve_other_state() {
    let (mut s, mut store, r) = fixture();
    let before = json!(s.state());
    s.stage_performance_inputs(&r, false).unwrap();
    let staged = json!(s.state());
    assert!(s.remove_baseline(&r.baseline_id).unwrap_err().contains("performance"));
    assert_eq!(json!(s.state()), staged);
    for key in [
        "document",
        "baselines",
        "calculation",
        "baseline_assignments",
    ] {
        assert_eq!(staged[key], before[key]);
    }
    assert!(s.saved_earned_value().unwrap_err().contains("Commit"));
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), staged);
    s.save(&mut store).unwrap();
    let mut s = Session::open(&store, "EV").unwrap();
    assert_eq!(
        s.saved_earned_value().unwrap().rows[0]
.earned
.as_ref()
.unwrap()
.amount,
        "15/2"
);
    assert_eq!(
        s.state()
.performance_inputs
.as_ref()
.unwrap()
.request
.expected_revision,
        r.expected_revision
);
    assert_eq!(
        s.saved_earned_value().unwrap().current_revision,
        s.revision()
);
    s.clear_performance_inputs().unwrap();
    assert!(s.state().performance_inputs.is_none());
    assert!(s.undo());
    assert!(s.state().performance_inputs.is_some());
    assert!(s.redo());
    s.save(&mut store).unwrap();
    assert!(
        Session::open(&store, "EV")
.unwrap()
.state()
.performance_inputs
.is_none()
);
}

#[test]
fn saved_performance_stays_recoverable_but_stale_documents_refuse_numbers() {
    let (mut s, mut store, r) = fixture();
    s.stage_performance_inputs(&r, false).unwrap();
    s.save(&mut store).unwrap();
    let saved_revision = s.revision();
    let saved = json!(s.state().performance_inputs);
    for command in [
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"currency":"CAD","amount":"11"}}),
        json!({"command":"project_details","name":"Earned cost","planned_start":"2118-01-12 08:00","data_date":"2118-01-13 08:00"}),
        json!({"command":"upsert_activity","previous_id":"A","id":"RENAMED","name":"Task","wbs":"ROOT","duration_hours":8}),
    ] {
        apply(&mut s, command);
        s.save(&mut store).unwrap();
        let reopened = Session::open(&store, "EV").unwrap();
        assert_eq!(json!(reopened.state().performance_inputs), saved);
        assert!(reopened.saved_earned_value().unwrap_err().contains("stale"));
        assert!(s.undo());
        s.save(&mut store).unwrap();
        assert!(s.saved_earned_value().is_ok());
    }
    s.clear_performance_inputs().unwrap();
    s.save(&mut store).unwrap();
    let mut recovered = Session::recover(&store, "EV", saved_revision).unwrap();
    recovered.save(&mut store).unwrap();
    assert_eq!(json!(recovered.state().performance_inputs), saved);
    assert!(recovered.saved_earned_value().is_ok());
}

#[test]
fn saved_performance_revision_changes_and_conflicts_are_explicit() {
    let (mut s, mut store, mut r) = fixture();
    assert!(s.stage_performance_inputs(&r, true).is_err());
    s.stage_performance_inputs(&r, false).unwrap();
    s.save(&mut store).unwrap();
    let mut loser = Session::open(&store, "EV").unwrap();
    r.expected_revision = s.revision();
    assert!(s.stage_performance_inputs(&r, false).is_err());
    r.performance[0].percent = Some("0".into());
    s.stage_performance_inputs(&r, true).unwrap();
    s.save(&mut store).unwrap();
    loser.clear_performance_inputs().unwrap();
    let loser_state = json!(loser.state());
    assert!(loser.save(&mut store).is_err());
    assert_eq!(json!(loser.state()), loser_state);
    assert_eq!(
        Session::open(&store, "EV")
.unwrap()
.saved_earned_value()
.unwrap()
.rows[0]
.earned
.as_ref()
.unwrap()
.amount,
        "0"
);
    let saved = json!(s.state().performance_inputs);
    s.assign_baseline(
        sam_domain::baselines::BaselineSlot::Primary,
        Some(&r.baseline_id),
)
.unwrap();
    s.save(&mut store).unwrap();
    assert!(s.saved_earned_value().is_ok());
    assert_eq!(json!(s.state().performance_inputs), saved);
}

#[test]
fn saved_performance_storage_validates_structure_and_retains_old_source() {
    let (mut s, mut store, r) = fixture();
    s.stage_performance_inputs(&r, false).unwrap();
    s.save(&mut store).unwrap();
    let head = s.revision();
    for field in ["document_sha256", "engine_source_sha256"] {
        let mut bad = json!(s.state());
        bad["performance_inputs"][field] = json!("bad");
        let bad = serde_json::from_value(bad).unwrap();
        assert!(store.save(head, &bad).is_err());
    }
    let mut bad = s.state().clone();
    bad.performance_inputs.as_mut().unwrap().request.performance[0].percent =
        Some("100.001".into());
    assert!(store.save(head, &bad).is_err());
    let mut bad = s.state().clone();
    bad.performance_inputs.as_mut().unwrap().request.baseline_id = "0".repeat(64);
    assert!(store.save(head, &bad).is_err());
    let mut old = s.state().clone();
    old.performance_inputs
.as_mut()
.unwrap()
.engine_source_sha256 = "0".repeat(64);
    store.save(head, &old).unwrap();
    let reopened = Session::open(&store, "EV").unwrap();
    assert!(!reopened.dirty());
    assert!(
        reopened
.saved_earned_value()
.unwrap_err()
.contains("source")
);
    assert_eq!(
        json!(reopened.state().performance_inputs),
        json!(old.performance_inputs)
);
}

#[test]
fn saved_performance_invalid_replacement_does_not_change_state_or_history() {
    let (mut s, mut store, mut r) = fixture();
    s.stage_performance_inputs(&r, false).unwrap();
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    let before = json!(s.state());
    r.performance.push(r.performance[0].clone());
    assert!(s.stage_performance_inputs(&r, true).is_err());
    assert_eq!(json!(s.state()), before);
    assert!(!s.dirty());
    assert_eq!(store.load("EV").unwrap().revision, s.revision());
}

#[test]
fn derived_large_fractional_total_survives_saved_inputs_without_reparsing() {
    let (mut s, mut store, mut r) = fixture();
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"80000000000000000.1"}}),
);
    s.save(&mut store).unwrap();
    r.baseline_id = s.capture_baseline("Large fractional budget").unwrap();
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    r.performance[0].percent = Some("50".into());
    let before = json!(s.state());
    let report = s.earned_value(&r).unwrap();
    let a = &report.rows[0];
    assert_eq!(a.budget.as_ref().unwrap().amount, "4000000000000000005/4");
    assert_eq!(a.earned.as_ref().unwrap().amount, "4000000000000000005/8");
    assert_eq!(
        a.cost_variance.as_ref().unwrap().amount,
        "3999999999999999925/8"
);
    assert_eq!(
        a.cost_performance_index.as_deref(),
        Some("800000000000000001/16")
);
    assert_eq!(json!(s.state()), before);
    s.stage_performance_inputs(&r, false).unwrap();
    s.save(&mut store).unwrap();
    let reopened = Session::open(&store, "EV").unwrap();
    assert_eq!(
        json!(reopened.saved_earned_value().unwrap().rows),
        json!(report.rows)
);
}

#[test]
fn true_checked_fraction_overflow_refuses_atomically_before_persisting() {
    let (mut s, mut store, mut r) = fixture();
    apply(
        &mut s,
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":null}),
);
    apply(
        &mut s,
        json!({"command":"assigned_activity_progress","id":"A","status":"not_started","actual_start":null,"actual_finish":null,"remaining_duration_hours":8,"assignments":[{"resource_id":"R","actual_units_hours":"0","remaining_units_hours":"12.5"}]}),
);
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"999999999999999999"}}),
);
    apply(
        &mut s,
        json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"999999999999999999","remaining_units_hours":"8"}),
);
    s.save(&mut store).unwrap();
    r.baseline_id = s.capture_baseline("Overflow discriminator").unwrap();
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    r.performance[0].percent = Some("99.999999999".into());
    let before = json!(s.state());
    let payload = store.revision_payload("EV", s.revision()).unwrap();
    assert!(s.earned_value(&r).unwrap_err().contains("arithmetic range"));
    assert!(
        s.stage_performance_inputs(&r, false)
.unwrap_err()
.contains("arithmetic range")
);
    assert_eq!(json!(s.state()), before);
    assert!(!s.dirty());
    assert_eq!(store.revision_payload("EV", s.revision()).unwrap(), payload);
    // The inputs and budget fit: only this non-cancellable fractional output overflows.
    r.performance[0].percent = Some("0".into());
    assert_eq!(row(&s, &r).earned.unwrap().amount, "0");
}

#[test]
fn legacy_state_omits_saved_inputs_and_input_only_export_is_explicit() {
    let (mut s, mut store, r) = fixture();
    let legacy = serde_json::to_vec(s.state()).unwrap();
    assert!(!String::from_utf8_lossy(&legacy).contains("performance_inputs"));
    let restored: sam_domain::workspace::ProjectState =
        sam_domain::strict_json::parse(&legacy).unwrap();
    assert_eq!(serde_json::to_vec(&restored).unwrap(), legacy);
    s.stage_performance_inputs(&r, false).unwrap();
    s.save(&mut store).unwrap();
    let output = std::env::temp_dir().join(format!(
        "ev-no-loss-{}.json",
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    // SAM's own project file keeps them since 0.4.8 (it refused a project that had any).
    s.export_project(&output).unwrap();
    let read = sam_commands::import_session(&output).unwrap();
    assert_eq!(serde_json::to_vec(read.state()).unwrap(), serde_json::to_vec(s.state()).unwrap());
    std::fs::remove_file(&output).unwrap();
}
#[test]
fn frozen_budget_exact_variance_and_index_survive_current_price_edits_and_reopen() {
    let (mut s, mut store, mut r) = fixture();
    let capsule = s.state().baselines[&r.baseline_id].snapshot_json.clone();
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"99"}}),
);
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    let s = Session::open(&store, "EV").unwrap();
    let before = json!(s.state());
    let report = s.earned_value(&r).unwrap();
    let a = &report.rows[0];
    assert_eq!(a.budget.as_ref().unwrap().amount, "30");
    assert_eq!(a.earned.as_ref().unwrap().amount, "15/2");
    assert_eq!(a.actual.as_ref().unwrap().amount, "10");
    assert_eq!(a.cost_variance.as_ref().unwrap().amount, "-5/2");
    assert_eq!(a.cost_performance_index.as_deref(), Some("3/4"));
    assert_eq!(s.state().baselines[&r.baseline_id].snapshot_json, capsule);
    assert_eq!(json!(s.state()), before);
    assert!(!s.dirty());
    assert_eq!(report.baseline_id, r.baseline_id);
    assert_eq!(report.request.performance[0].percent.as_deref(), Some("25"));
    assert_eq!(report.current_revision, s.revision());
}
#[test]
fn absent_and_zero_inputs_are_distinct_and_zero_denominator_is_undefined() {
    let (mut s, mut store, mut r) = fixture();
    r.performance.clear();
    let a = row(&s, &r);
    // With no manual performance percent, B34 uses the standard "activity percent complete" technique: the activity's own
    // % Complete gives the earned value.
    assert!(a.budget.is_some() && a.earned.is_some() && a.performance_percent.is_some());
    r.performance = serde_json::from_value(json!([{"activity_id":"A","percent":"0"}])).unwrap();
    let a = row(&s, &r);
    assert_eq!(a.earned.unwrap().amount, "0");
    assert_eq!(a.cost_variance.unwrap().amount, "-10");
    assert_eq!(a.cost_performance_index.as_deref(), Some("0"));
    for amount in [None, Some("0")] {
        apply(
            &mut s,
            json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":amount.map(|a|json!({"currency":"CAD","amount":a}))}),
);
        s.save(&mut store).unwrap();
        r.expected_revision = s.revision();
        let a = row(&s, &r);
        assert_eq!(a.actual.is_some(), amount.is_some());
        assert_eq!(a.cost_variance.is_some(), amount.is_some());
        assert!(a.cost_performance_index.is_none());
        assert!(!a.notices.is_empty());
    }
}
#[test]
fn invalid_and_stale_requests_refuse_without_state_changes() {
    let (mut s, _store, r) = fixture();
    let before = json!(s.state());
    let mut cases = vec![];
    let mut x = r.clone();
    x.expected_revision -= 1;
    cases.push(x);
    let mut x = r.clone();
    x.data_date = "2118-01-13 08:00".into();
    cases.push(x);
    let mut x = r.clone();
    x.baseline_id = "missing".into();
    cases.push(x);
    let mut x = r.clone();
    x.performance.push(x.performance[0].clone());
    cases.push(x);
    let mut x = r.clone();
    x.performance[0].activity_id = "unknown".into();
    cases.push(x);
    for p in ["100.000000001", "-1", "1/4", "1e2", " 25", "NaN"] {
        let mut x = r.clone();
        x.performance[0].percent = Some(p.into());
        cases.push(x);
    }
    for x in cases {
        assert!(s.earned_value(&x).is_err());
        assert_eq!(json!(s.state()), before);
    }
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":null}),
);
    assert!(s.earned_value(&r).unwrap_err().contains("Commit"));
    assert!(sam_domain::strict_json::parse::<EarnedValueRequest>(br#"{"baseline_id":"x","baseline_id":"y","expected_revision":1,"data_date":"x","performance":[]}"#).is_err());
}
#[test]
fn baseline_missing_prices_and_dated_prices_never_become_zero_budgets() {
    let (mut s, mut store, mut r) = fixture();
    for dated in [false, true] {
        apply(
            &mut s,
            json!({"command":"set_resource_price","resource_id":"R","price":null}),
);
        if dated {
            apply(
                &mut s,
                json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[{"effective":"2118-01-01 00:00","price_per_hour":{"currency":"CAD","amount":"2"}}]}),
);
        }
        s.save(&mut store).unwrap();
        r.baseline_id = s
.capture_baseline(if dated { "Dated" } else { "Missing" })
.unwrap();
        s.save(&mut store).unwrap();
        r.expected_revision = s.revision();
        let a = row(&s, &r);
        assert!(a.budget.is_none() && a.earned.is_none());
        assert!(a.actual.is_some());
    }
}
#[test]
fn mismatched_currencies_keep_paired_money_and_hide_invalid_comparisons() {
    let (mut s, mut store, mut r) = fixture();
    apply(
        &mut s,
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"currency":"USD","amount":"10"}}),
);
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    let a = row(&s, &r);
    assert_eq!(a.earned.unwrap().currency, "CAD");
    assert_eq!(a.actual.unwrap().currency, "USD");
    assert!(a.cost_variance.is_none() && a.cost_performance_index.is_none());
}
#[test]
fn one_sided_and_empty_activities_are_visible_without_inferred_money() {
    let (mut s, mut store, mut r) = fixture();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"RENAMED","name":"Renamed","wbs":"ROOT","duration_hours":8}),
);
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    r.performance.clear();
    let report = s.earned_value(&r).unwrap();
    assert_eq!(report.rows.len(), 2);
    assert_eq!(report.rows[0].presence, "removed");
    assert!(report.rows[0].budget.is_some());
    assert_eq!(report.rows[1].presence, "added");
    assert!(report.rows[1].actual.is_some());
    assert!(report.rows.iter().all(|a| a.earned.is_none()));
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"EMPTY","name":"Empty","wbs":"ROOT","duration_hours":8}),
);
    s.save(&mut store).unwrap();
    r.baseline_id = s.capture_baseline("Empty budget").unwrap();
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    let report = s.earned_value(&r).unwrap();
    let a = report
.rows
.iter()
.find(|a| a.activity_id == "EMPTY")
.unwrap();
    assert!(a.budget.is_none() && a.actual.is_none());
}

#[test]
fn incomplete_or_mixed_assignment_totals_never_publish_partial_sums() {
    let (mut s, _original_store, mut r) = fixture();
    // Add the second assignment while unstarted, before capturing the two-resource budget.
    let mut d = s.document().clone();
    d.input.activities[0].status = "not_started".into();
    d.input.activities[0].actual_start = None;
    d.input.activities[0].remaining_duration_hours = None;
    d.input.activities[0].resources[0]
.as_object_mut()
.unwrap()
.remove("actual_cost");
    d.input.activities[0].resources[0]
.as_object_mut()
.unwrap()
.remove("actual_units_hours");
    d.input.activities[0].resources[0].as_object_mut().unwrap().retain(|name, _| name != "actual_start" && name != "actual_finish");
    s = Session::new(d).unwrap();
    // Separate store: preserve the first fixture's saved baseline/revisions.
    let path = std::env::temp_dir().join(format!(
        "sam-ev-mixed-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut store = Workspace::create(&path).unwrap();
    apply(
        &mut s,
        json!({"command":"add_resource","id":"S","name":"Other crew","resource_type":"nonlabor"}),
);
    apply(
        &mut s,
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"S","planned_units_hours":"1","remaining_units_hours":"1"}),
);
    s.save(&mut store).unwrap();
    r.baseline_id = s.capture_baseline("Two resources missing price").unwrap();
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    assert!(row(&s, &r).budget.is_none());
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"S","price":{"currency":"USD","amount":"5"}}),
);
    s.save(&mut store).unwrap();
    r.baseline_id = s.capture_baseline("Mixed budget").unwrap();
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    assert!(row(&s, &r).budget.is_none());
    // Explicit zeros still need all currencies and all assignments accounted for.
    apply(
        &mut s,
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"currency":"CAD","amount":"0"}}),
);
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    assert!(row(&s, &r).actual.is_none());
    apply(
        &mut s,
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"S","cost":{"currency":"USD","amount":"0"}}),
);
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    assert!(row(&s, &r).actual.is_none());
    apply(
        &mut s,
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"S","cost":{"currency":"CAD","amount":"0"}}),
);
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    assert_eq!(row(&s, &r).actual.unwrap().amount, "0");
}

#[test]
fn opaque_assignments_refuse_reporting_and_preserve_baseline_raw_export() {
    let (s, _store, _r) = fixture();
    let mut d = s.document().clone();
    d.input.activities[0].resources = vec![json!({"kind":"unknown_expense","amount":"123"})];
    d.input.activities[0].status = "not_started".into();
    d.input.activities[0].actual_start = None;
    d.input.activities[0].remaining_duration_hours = None;
    let mut s = Session::new(d).unwrap();
    let path = std::env::temp_dir().join(format!(
        "sam-ev-opaque-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut store = Workspace::create(&path).unwrap();
    s.save(&mut store).unwrap();
    let baseline_id = s.capture_baseline("Opaque retained").unwrap();
    s.save(&mut store).unwrap();
    let req = EarnedValueRequest {
        baseline_id: baseline_id.clone(),
        expected_revision: s.revision(),
        data_date: s.document().input.project.data_date.clone(),
        performance: vec![],
    };
    let before = json!(s.state());
    assert!(s.earned_value(&req).is_err());
    assert_eq!(json!(s.state()), before);
    let raw = path.with_extension("json");
    s.export_baseline(&baseline_id, &raw).unwrap();
    assert_eq!(
        sam_domain::sha256(&std::fs::read(raw).unwrap()),
        baseline_id
);
}

#[test]
fn report_export_is_create_only_and_keeps_original_request_and_state() {
    let (s, _store, r) = fixture();
    let path = std::env::temp_dir().join(format!(
        "sam-ev-report-{}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let before = json!(s.state());
    s.export_earned_value(&r, &path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(s.export_earned_value(&r, &path).is_err());
    assert_eq!(bytes, std::fs::read(&path).unwrap());
    assert_eq!(json!(s.state()), before);
    let report: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        report["request_sha256"],
        sam_domain::sha256(&serde_json::to_vec(&r).unwrap())
);
    assert_eq!(
        report["document_sha256"],
        sam_domain::sha256(&serde_json::to_vec(s.document()).unwrap())
);
    assert_eq!(
        report["state_sha256"],
        sam_domain::sha256(&serde_json::to_vec(s.state()).unwrap())
);
}

#[test]
fn derived_products_over_input_digit_limit_remain_exact_including_zero_performance() {
    let (mut s, mut store, mut r) = fixture();
    // 12.5 times 80000000000000000 = 10^18; both inputs valid.
    apply(
        &mut s,
        json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"CAD","amount":"80000000000000000"}}),
);
    s.save(&mut store).unwrap();
    r.baseline_id = s.capture_baseline("Large budget").unwrap();
    s.save(&mut store).unwrap();
    r.expected_revision = s.revision();
    for (percent, earned, variance, index) in [
        (
            "50",
            "500000000000000000",
            "499999999999999990",
            "50000000000000000",
),
        ("0", "0", "-10", "0"),
        (
            "100",
            "1000000000000000000",
            "999999999999999990",
            "100000000000000000",
),
    ] {
        r.performance[0].percent = Some(percent.into());
        let a = row(&s, &r);
        assert_eq!(a.budget.unwrap().amount, "1000000000000000000");
        assert_eq!(a.earned.unwrap().amount, earned);
        assert_eq!(a.cost_variance.unwrap().amount, variance);
        assert_eq!(a.cost_performance_index.as_deref(), Some(index));
    }
}

#[test]
fn derived_actual_and_budget_sums_exceeding_input_limit_remain_exact() {
    let (s, _store, _r) = fixture();
    let mut d = s.document().clone();
    let mut extra = d.resource_directory[0].clone();
    extra.id = "S".into();
    d.resource_directory.push(extra);
    let mut extra = d.input.activities[0].resources[0].clone();
    extra["resource_id"] = json!("S");
    d.input.activities[0].resources.push(extra);
    for r in &mut d.resource_directory {
        r.flat_price_per_hour.as_mut().unwrap().amount = "500000000000000000".into();
    }
    for r in &mut d.input.activities[0].resources {
        r["planned_units_hours"] = json!("1");
        r["actual_cost"]["amount"] = json!("500000000000000000");
    }
    let mut s = Session::new(d).unwrap();
    let path = std::env::temp_dir().join(format!(
        "sam-ev-large-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut store = Workspace::create(&path).unwrap();
    s.save(&mut store).unwrap();
    let baseline_id = s.capture_baseline("Large sums").unwrap();
    s.save(&mut store).unwrap();
    let mut r = EarnedValueRequest {
        baseline_id,
        expected_revision: s.revision(),
        data_date: s.document().input.project.data_date.clone(),
        performance: serde_json::from_value(json!([{"activity_id":"A","percent":"50"}])).unwrap(),
    };
    let a = row(&s, &r);
    assert_eq!(a.budget.unwrap().amount, "1000000000000000000");
    assert_eq!(a.actual.unwrap().amount, "1000000000000000000");
    assert_eq!(a.cost_variance.unwrap().amount, "-500000000000000000");
    assert_eq!(a.cost_performance_index.as_deref(), Some("1/2"));
    r.performance[0].percent = Some("0".into());
    let a = row(&s, &r);
    assert_eq!(a.earned.unwrap().amount, "0");
    assert_eq!(a.cost_variance.unwrap().amount, "-1000000000000000000");
    assert_eq!(a.cost_performance_index.as_deref(), Some("0"));
}
