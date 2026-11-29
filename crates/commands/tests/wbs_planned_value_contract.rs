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
    let mut s =
        Session::new(new_document("WBS", "Frozen WBS", "2154-05-06 08:00").unwrap()).unwrap();
    for (id, parent) in [
        ("MID", "ROOT"),
        ("LEAF", "MID"),
        ("OTHER", "ROOT"),
        ("EMPTY", "MID"),
    ] {
        apply(
            &mut s,
            json!({"command":"add_wbs","id":id,"name":id,"parent":parent}),
);
    }
    for (id, wbs, price) in [
        ("A", "ROOT", "0.01"),
        ("B", "MID", "0.02"),
        ("C", "LEAF", "0.03"),
        ("Z", "OTHER", "0"),
    ] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":wbs,"duration_hours":8}),
);
        apply(
            &mut s,
            json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}),
);
        apply(
            &mut s,
            json!({"command":"add_resource_assignment","activity_id":id,"resource_id":id,"planned_units_hours":"1","remaining_units_hours":"1"}),
);
        apply(
            &mut s,
            json!({"command":"set_resource_price","resource_id":id,"price":{"currency":"CAD","amount":price}}),
);
    }
    s.schedule().unwrap();
    let path = std::env::temp_dir().join(format!(
        "sam-wbs-pv-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    let baseline_id = s.capture_baseline("Frozen tree").unwrap();
    s.save(&mut w).unwrap();
    apply(
        &mut s,
        json!({"command":"project_details","name":"Current","planned_start":"2154-05-06 08:00","data_date":"2154-05-06 09:00"}),
);
    s.save(&mut w).unwrap();
    let r = PlannedValueRequest {
        baseline_id,
        expected_revision: s.revision(),
        data_date: s.document().input.project.data_date.clone(),
    };
    (s, w, r)
}
fn report(s: &Session, r: &PlannedValueRequest) -> Value {
    json!(s.wbs_planned_value(r).unwrap())
}
fn row<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["wbs"]
.as_array()
.unwrap()
.iter()
.find(|r| r["wbs_id"] == id)
.unwrap()
}
#[test]
fn frozen_tree_direct_subtree_conservation_and_empty_zero() {
    let (mut s, mut w, mut r) = fixture();
    let before = json!(s.state());
    let v = report(&s, &r);
    assert_eq!(
        row(&v, "ROOT")["subtree"]["budget"]["total"]["amount"],
        "3/50"
);
    assert_eq!(
        row(&v, "ROOT")["subtree"]["planned_value"]["total"]["amount"],
        "3/400"
);
    assert_eq!(row(&v, "MID")["direct_activity_ids"], json!(["B"]));
    assert_eq!(row(&v, "MID")["subtree"]["activity_count"], 2);
    assert_eq!(
        row(&v, "MID")["subtree"]["budget"]["total"]["amount"],
        "1/20"
);
    assert!(row(&v, "EMPTY")["subtree"]["budget"]["total"].is_null());
    assert_eq!(
        row(&v, "EMPTY")["subtree"]["budget"]["known_by_currency"],
        json!([])
);
    assert_eq!(
        row(&v, "OTHER")["subtree"]["budget"]["total"]["amount"],
        "0"
);
    assert_eq!(json!(s.state()), before);
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"C","id":"C","name":"Moved","wbs":"OTHER","duration_hours":8}),
);
    apply(
        &mut s,
        json!({"command":"edit_wbs","id":"MID","name":"Changed","parent":"ROOT"}),
);
    s.save(&mut w).unwrap();
    r.expected_revision = s.revision();
    let moved = report(&Session::open(&w, "WBS").unwrap(), &r);
    assert_eq!(v["wbs"], moved["wbs"]);
    assert_eq!(json!(s.state().baselines), before["baselines"]);
}
fn changed(
    s: &Session,
    w: &mut Workspace,
    r: &PlannedValueRequest,
    f: impl FnOnce(&mut sam_domain::baselines::BaselineContent),
) -> (Session, PlannedValueRequest) {
    let mut b = s.baseline(&r.baseline_id).unwrap();
    f(&mut b);
    // These synthetic alternate capsules deliberately have no frozen dates.
    b.calculation = None;
    let cap = sam_domain::baselines::Baseline::capture(&b).unwrap();
    let id = cap.id();
    let mut state = s.state().clone();
    state.baselines.insert(id.clone(), cap);
    w.save(w.load("WBS").unwrap().revision, &state).unwrap();
    let s = Session::open(w, "WBS").unwrap();
    let r = PlannedValueRequest {
        baseline_id: id,
        expected_revision: s.revision(),
        data_date: r.data_date.clone(),
    };
    (s, r)
}
#[test]
fn unknown_mixed_currency_and_missing_dates_propagate_separately() {
    let (s, mut w, r) = fixture();
    let (s, r) = changed(&s, &mut w, &r, |b| {
        b.document
.resource_directory
.iter_mut()
.find(|x| x.id == "B")
.unwrap()
.flat_price_per_hour = None;
        b.document
.resource_directory
.iter_mut()
.find(|x| x.id == "Z")
.unwrap()
.flat_price_per_hour
.as_mut()
.unwrap()
.currency = "USD".into();
    });
    let v = report(&s, &r);
    let root = &row(&v, "ROOT")["subtree"];
    assert_eq!(root["budget"]["unknown_activity_ids"], json!(["B"]));
    assert!(root["budget"]["total"].is_null());
    assert_eq!(
        root["budget"]["known_by_currency"],
        json!([{"currency":"CAD","amount":"1/25"},{"currency":"USD","amount":"0"}])
);
    assert_eq!(
        root["planned_value"]["unknown_activity_ids"],
        json!(["A", "B", "C", "Z"])
);
    assert_eq!(
        row(&v, "LEAF")["subtree"]["budget"]["total"]["amount"],
        "3/100"
);
    assert!(row(&v, "LEAF")["subtree"]["planned_value"]["total"].is_null());
}
#[test]
fn wbs_guards_and_create_only_export_preserve_state() {
    let (mut s, _, r) = fixture();
    let before = json!(s.state());
    let mut bad = r.clone();
    bad.expected_revision -= 1;
    assert!(s.wbs_planned_value(&bad).unwrap_err().contains("Revision"));
    bad = r.clone();
    bad.data_date = "2154-05-07 08:00".into();
    assert!(s.wbs_planned_value(&bad).unwrap_err().contains("Data Date"));
    bad = r.clone();
    bad.baseline_id = "absent".into();
    assert!(s.wbs_planned_value(&bad).is_err());
    let out = std::env::temp_dir().join(format!(
        "wbs-export-{}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    s.export_wbs_planned_value(&r, &out).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(s.export_wbs_planned_value(&r, &out).is_err());
    assert_eq!(std::fs::read(&out).unwrap(), bytes);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        report(&s, &r)
);
    assert_eq!(json!(s.state()), before);
    apply(
        &mut s,
        json!({"command":"edit_wbs","id":"MID","name":"Dirty","parent":"ROOT"}),
);
    assert!(s.wbs_planned_value(&r).unwrap_err().contains("Commit"));
}
#[test]
fn derived_large_integer_totals_do_not_use_input_decimal_bounds() {
    let (s, _, r) = fixture();
    let b = s.baseline(&r.baseline_id).unwrap();
    let mut rows = s.planned_value(&r).unwrap().rows;
    for row in &mut rows {
        row.budget.as_mut().unwrap().amount = "1000000000000000000000000000000".into();
    }
    let out = sam_engine::wbs_planned_value(&b.document, &rows).unwrap();
    assert_eq!(
        out.iter()
.find(|r| r.wbs_id == "ROOT")
.unwrap()
.subtree
.budget
.total
.as_ref()
.unwrap()
.amount,
        "4000000000000000000000000000000"
);
    for row in &mut rows {
        row.budget.as_mut().unwrap().amount = u128::MAX.to_string();
    }
    assert!(sam_engine::wbs_planned_value(&b.document, &rows).is_err());
}
#[test]
fn rollup_rejects_incomplete_rows_or_malformed_tree() {
    let (s, _, r) = fixture();
    let b = s.baseline(&r.baseline_id).unwrap();
    let mut rows = s.planned_value(&r).unwrap().rows;
    rows.pop();
    assert!(sam_engine::wbs_planned_value(&b.document, &rows).is_err());
    let rows = s.planned_value(&r).unwrap().rows;
    let mut d = b.document.clone();
    d.input.wbs[1].parent = Some("LEAF".into());
    assert!(sam_engine::wbs_planned_value(&d, &rows).is_err());
    let mut d = b.document.clone();
    d.input.activities[0].wbs = "MISSING".into();
    assert!(sam_engine::wbs_planned_value(&d, &rows).is_err());
    let mut rows = s.planned_value(&r).unwrap().rows;
    rows[0].activity_id = rows[1].activity_id.clone();
    assert!(sam_engine::wbs_planned_value(&b.document, &rows).is_err());
}

#[test]
fn mixed_known_currencies_including_zero_have_no_combined_total() {
    let (s, _, r) = fixture();
    let b = s.baseline(&r.baseline_id).unwrap();
    let mut rows = s.planned_value(&r).unwrap().rows;
    let zero = rows.iter_mut().find(|r| r.activity_id == "Z").unwrap();
    zero.budget.as_mut().unwrap().currency = "USD".into();
    zero.planned_value.as_mut().unwrap().currency = "USD".into();
    let out = sam_engine::wbs_planned_value(&b.document, &rows).unwrap();
    let root = &out.iter().find(|r| r.wbs_id == "ROOT").unwrap().subtree;
    for amount in [&root.budget, &root.planned_value] {
        assert!(amount.total.is_none());
        assert!(amount.unknown_activity_ids.is_empty());
        assert_eq!(amount.known_by_currency.len(), 2);
        assert!(
            amount
.notices
.iter()
.any(|s| s.contains("mixed currencies"))
);
    }
    let mut empty = b.document;
    empty.input.activities.clear();
    empty.activity_names.clear();
    let out = sam_engine::wbs_planned_value(&empty, &[]).unwrap();
    assert!(
        out.iter()
.all(|r| r.subtree.activity_count == 0 && r.subtree.budget.total.is_none())
);
}
