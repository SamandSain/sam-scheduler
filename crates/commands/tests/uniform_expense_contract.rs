#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn row(units: Value, price: &str) -> Value {
    json!({"kind":"sam_activity_expense_v1","id":"U","activity_id":"A","name":"Uniform fee","vendor":"","planned_units":units,"price_per_unit":{"currency":"CAD","amount":price},"actual_cost":{"currency":"CAD","amount":"0.12300"},"remaining_cost":null,"accrual_type":"uniform_over_activity"})
}
fn setup(units: Value, price: &str) -> (Session, Workspace) {
    let mut s = Session::new(new_document("UE", "Uniform", "2146-01-03 09:00").unwrap()).unwrap();
    let mut c = s.document().input.calendar.clone();
    c.work_intervals = vec![
        ["09:00".into(), "12:00".into()],
        ["14:00".into(), "17:00".into()],
    ];
    c.exceptions =
        vec![json!({"kind":"sam_dated_override_v1","date":"2146-01-04","work_intervals":[]})];
    apply(&mut s, json!({"command":"calendar_update","calendar":c}));
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":7}),
);
    apply(
        &mut s,
        json!({"command":"save_expense","replace":false,"expense":row(units,price)}),
);
    let p = std::env::temp_dir().join(format!(
        "uniform-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&p).unwrap();
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    (s, w)
}
#[test]
fn uniform_exact_split_shifts_state_baseline_reopen_and_zero_unknown() {
    let (mut s, mut w) = setup(json!("1.000"), "0.01");
    let id = s.capture_baseline("Original").unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let r = json!(s.expense_report().unwrap());
    let d = &r["rows"][0]["planned_accrual"]["distribution"];
    assert_eq!(d["amount_per_hour"]["amount"], "1/700");
    assert_eq!(d["total"]["amount"], "1/100");
    assert_eq!(d["working_hours"], 7);
    assert_eq!(d["intervals"].as_array().unwrap().len(), 3);
    assert_eq!(d["intervals"][0]["working_hours"], 3);
    assert_eq!(d["intervals"][0]["amount"]["amount"], "3/700");
    assert_eq!(d["intervals"][1]["start"], "2146-01-03 14:00");
    assert_eq!(d["intervals"][2]["start"], "2146-01-05 09:00");
    assert_eq!(d["intervals"][2]["finish"], "2146-01-05 10:00");
    assert_eq!(json!(s.state()), before);
    assert_eq!(
        json!(Session::open(&w, "UE").unwrap().expense_report().unwrap()),
        r
);
    for units in [json!("0.000"), Value::Null] {
        apply(
            &mut s,
            json!({"command":"save_expense","replace":true,"expense":row(units.clone(),"0.01")}),
);
        assert!(s.expense_report().is_err());
        s.save(&mut w).unwrap();
        let r = json!(s.expense_report().unwrap());
        let a = &r["rows"][0]["planned_accrual"];
        if units.is_null() {
            assert!(a["distribution"].is_null());
            assert!(a["unavailable"].as_str().unwrap().contains("unknown"));
        } else {
            assert_eq!(a["distribution"]["total"]["amount"], "0");
            assert_eq!(a["distribution"]["intervals"].as_array().unwrap().len(), 3);
        }
        assert_eq!(json!(s.state().baselines)[&id], before["baselines"][&id]);
        assert_eq!(json!(s.state().calculation), before["calculation"]);
        assert_eq!(r["rows"][0]["input"]["actual_cost"]["amount"], "0.12300");
    }
}
#[test]
fn uniform_large_derived_product_and_small_exact_product() {
    for (q, p, total) in [
        (
            "999999999999999999",
            "999999999999999999",
            "999999999999999998000000000000000001",
),
        ("0.000000001", "0.000000001", "1/1000000000000000000"),
    ] {
        let (s, _) = setup(json!(q), p);
        let r = json!(s.expense_report().unwrap());
        let a = &r["rows"][0]["planned_accrual"];
        assert!(a["unavailable"].is_null(), "{a}");
        assert_eq!(a["distribution"]["total"]["amount"], total);
    }
}
#[test]
fn uniform_refuses_invalid_spans_without_partial_amounts() {
    let (s, _) = setup(json!("1"), "1");
    let doc = s.document();
    let e = sam_domain::expenses::ActivityExpense::read(&doc.activity_expenses[0]).unwrap();
    let c = &doc.input.calendar;
    for (n, start, end) in [
        (0, "2146-01-03 09:00", "2146-01-03 09:00"),
        (7, "2146-01-03 09:30", "2146-01-05 10:30"),
        (7, "2146-01-03 13:00", "2146-01-05 13:00"),
        (7, "2146-01-03 09:00", "2146-01-05 11:00"),
        (7, "2146-01-03 09:00", "2160-01-01 10:00"),
        (7, "2201-01-03 09:00", "2201-01-05 10:00"),
    ] {
        assert!(sam_engine::uniform_planned_expense(&e, c, n, start, end).is_err());
    }
    let mut unknown = c.clone();
    unknown.exceptions.push(json!({"kind":"unknown"}));
    assert!(
        sam_engine::uniform_planned_expense(
            &e,
            &unknown,
            7,
            "2146-01-03 09:00",
            "2146-01-05 10:00"
)
.is_err()
);
}
#[test]
fn uniform_stale_progress_and_leveling_keep_manual_amounts() {
    let (mut s, mut w) = setup(json!("1"), "1");
    let request=serde_json::to_vec(&json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&serde_json::to_vec(s.document()).unwrap()),"priorities":[{"activity_id":"A","priority":0}]})).unwrap();
    let proposal = s.prepare_leveling(&request).unwrap();
    let backup = w.path().with_extension("backup.db");
    s.accept_leveling(&mut w, &serde_json::to_vec(&proposal).unwrap(), &backup)
.unwrap();
    let r = json!(s.expense_report().unwrap());
    assert!(
        r["rows"][0]["planned_accrual"]["unavailable"]
.as_str()
.unwrap()
.contains("leveling")
);
    assert!(r["rows"][0]["planned_accrual"]["distribution"].is_null());
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),
);
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    assert!(
        r["rows"][0]["planned_accrual"]["unavailable"]
.as_str()
.unwrap()
.contains("Schedule")
);
    apply(
        &mut s,
        json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2146-01-03 09:00","actual_finish":null,"remaining_duration_hours":5}),
);
    s.schedule_at("2146-01-03 12:00").unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let r = json!(s.expense_report().unwrap());
    assert!(
        r["rows"][0]["planned_accrual"]["unavailable"]
.as_str()
.unwrap()
.contains("unstarted")
);
    assert!(r["rows"][0]["planned_accrual"]["distribution"].is_null());
    assert_eq!(r["rows"][0]["planned"]["amount"], "1");
    assert_eq!(json!(s.state()), before);
}
