#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn row() -> Value {
    json!({"kind":"sam_activity_expense_v1","id":"E","activity_id":"A","name":"Permit","vendor":"Town","planned_units":"2.50","price_per_unit":{"currency":"CAD","amount":"0.125"},"actual_cost":{"currency":"CAD","amount":"1.0001"},"remaining_cost":{"currency":"CAD","amount":"0.20"}})
}
fn cmd(expense: Value, replace: bool) -> Value {
    json!({"command":"save_expense","expense":expense,"replace":replace})
}
fn setup() -> (Session, Workspace) {
    let mut s = Session::new(new_document("EX", "Expenses", "2130-01-10 08:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),
);
    s.schedule().unwrap();
    let path = std::env::temp_dir().join(format!(
        "sam-ex-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    (s, w)
}
#[test]
fn exact_report_preserves_inputs_and_requires_commit() {
    let (mut s, mut w) = setup();
    let calc = json!(s.state().calculation);
    apply(&mut s, cmd(row(), false));
    assert!(s.expense_report().unwrap_err().contains("Commit"));
    assert_eq!(json!(s.state().calculation), calc);
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let r = json!(s.expense_report().unwrap());
    assert_eq!(r["rows"][0]["planned"]["amount"], "0.3125");
    assert_eq!(r["rows"][0]["at_completion"]["amount"], "1.2001");
    assert_eq!(r["rows"][0]["input"], row());
    assert_eq!(json!(s.state()), before);
    assert_eq!(
        json!(Session::open(&w, "EX").unwrap().expense_report().unwrap()),
        r
);
}
#[test]
fn unknown_zero_currency_and_extreme_products_remain_distinct() {
    let (mut s, mut w) = setup();
    let mut v = row();
    v["planned_units"] = Value::Null;
    v["actual_cost"]["amount"] = json!("0");
    v["remaining_cost"]["currency"] = json!("USD");
    apply(&mut s, cmd(v.clone(), false));
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    assert!(r["rows"][0]["planned"].is_null());
    assert!(r["rows"][0]["at_completion"].is_null());
    v["planned_units"] = json!("999999999999999999");
    v["price_per_unit"]["amount"] = json!("999999999999999999");
    v["remaining_cost"] = json!({"currency":"CAD","amount":"0.000"});
    apply(&mut s, cmd(v, true));
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    assert_eq!(
        r["rows"][0]["planned"]["amount"],
        "999999999999999998000000000000000001"
);
    assert_eq!(r["rows"][0]["at_completion"]["amount"], "0");
    let mut v = row();
    v["actual_cost"]["amount"] = json!("999999999999999999");
    v["remaining_cost"]["amount"] = json!("999999999999999999");
    apply(&mut s, cmd(v, true));
    s.save(&mut w).unwrap();
    assert_eq!(
        json!(s.expense_report().unwrap())["rows"][0]["at_completion"]["amount"],
        "1999999999999999998"
);
}
#[test]
fn invalid_money_ids_and_replacement_are_atomic() {
    let (mut s, _) = setup();
    apply(&mut s, cmd(row(), false));
    let original = json!(s.state());
    for (field, value) in [
        ("id", json!("bad id")),
        ("activity_id", json!("absent")),
        ("name", json!("")),
        ("planned_units", json!("-1")),
        ("planned_units", json!("1e2")),
        ("planned_units", json!("1.0000000001")),
        ("vendor", json!("bad\nvendor")),
    ] {
        let mut v = row();
        v[field] = value;
        assert!(
            s.execute(serde_json::from_value(cmd(v, true)).unwrap())
.is_err()
);
        assert_eq!(json!(s.state()), original);
    }
    for c in [
        cmd(row(), false),
        json!({"command":"remove_expense","id":"absent"}),
    ] {
        assert!(s.execute(serde_json::from_value(c).unwrap()).is_err());
        assert_eq!(json!(s.state()), original);
    }
    let mut v = row();
    v["price_per_unit"]["currency"] = json!("cad");
    assert!(
        s.execute(serde_json::from_value(cmd(v, true)).unwrap())
.is_err()
);
    let mut v = row();
    v["surprise"] = json!(1);
    assert!(serde_json::from_value::<sam_commands::Command>(cmd(v, true)).is_err());
    let mut v = cmd(row(), true);
    v.as_object_mut().unwrap().remove("replace");
    assert!(serde_json::from_value::<sam_commands::Command>(v).is_err());
    assert_eq!(json!(s.state()), original);
}
#[test]
fn rename_remaps_and_delete_requires_explicit_removal_with_undo() {
    let (mut s, _) = setup();
    apply(&mut s, cmd(row(), false));
    let before = json!(s.state());
    assert!(
        s.execute(serde_json::from_value(json!({"command":"delete_activity","id":"A"})).unwrap())
.is_err()
);
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"B","name":"Renamed","wbs":"ROOT","duration_hours":8}),
);
    assert_eq!(s.document().activity_expenses[0]["activity_id"], "B");
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    apply(&mut s, json!({"command":"remove_expense","id":"E"}));
    apply(&mut s, json!({"command":"delete_activity","id":"B"}));
    assert!(s.document().input.activities.is_empty());
}
#[test]
fn opaque_records_stay_recoverable_but_block_reference_edits_and_reports() {
    let (s, mut w) = setup();
    let mut d = s.document().clone();
    let opaque = json!({"kind":"vendor_future_expense","id":"?","payload":["A",1,{"x":"raw"}]});
    d.activity_expenses.push(opaque.clone());
    let mut s = Session::new(d).unwrap();
    for v in [
        cmd(row(), false),
        json!({"command":"remove_expense","id":"?"}),
        json!({"command":"delete_activity","id":"A"}),
        json!({"command":"upsert_activity","previous_id":"A","id":"B","name":"Renamed","wbs":"ROOT","duration_hours":8}),
    ] {
        assert!(s.execute(serde_json::from_value(v).unwrap()).is_err());
        assert_eq!(s.document().activity_expenses[0], opaque);
    }
    // Use a separate project for persistence; don't overwrite the existing head.
    let path = w.path().with_extension("opaque.db");
    w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    let s = Session::open(&w, "EX").unwrap();
    assert!(s.expense_report().unwrap_err().contains("Unrecognized"));
    assert_eq!(s.document().activity_expenses[0], opaque);
}
#[test]
fn known_malformed_duplicates_dangling_and_source_combinations_refuse() {
    let (s, _) = setup();
    for values in [
        vec![row(), row()],
        vec![{
            let mut v = row();
            v["activity_id"] = json!("absent");
            v
        }],
        vec![{
            let mut v = row();
            v["actual_cost"]["amount"] = json!("-1");
            v
        }],
    ] {
        let mut d = s.document().clone();
        d.activity_expenses = values;
        assert!(Session::new(d).is_err());
    }
    let mut d = s.document().clone();
    d.activity_expenses.push(row());
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(b"private"),
        bytes: b"private".to_vec(),
    });
    assert!(Session::new(d).is_ok());
}
#[test]
fn native_persistence_baseline_performance_and_cas_preserve_identity() {
    let (mut s, mut w) = setup();
    apply(&mut s, cmd(row(), false));
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Expense inputs").unwrap();
    s.save(&mut w).unwrap();
    let request=serde_json::from_value(json!({"baseline_id":id,"expected_revision":s.revision(),"data_date":"2130-01-10 08:00","performance":[{"activity_id":"A","percent":"0"}]})).unwrap();
    s.stage_performance_inputs(&request, false).unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let mut concurrent = Session::open(&w, "EX").unwrap();
    let mut v = row();
    v["name"] = json!("Revised");
    apply(&mut s, cmd(v, true));
    assert!(s.saved_earned_value().is_err());
    assert_eq!(json!(s.state().baselines), before["baselines"]);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.saved_earned_value().is_ok());
    assert!(s.redo());
    s.save(&mut w).unwrap();
    assert!(s.saved_earned_value().unwrap_err().contains("stale"));
    apply(
        &mut concurrent,
        json!({"command":"remove_expense","id":"E"}),
);
    assert!(concurrent.save(&mut w).is_err());
    let reopened = Session::open(&w, "EX").unwrap();
    assert_eq!(json!(reopened.state().baselines), before["baselines"]);
    assert_eq!(reopened.document().activity_expenses[0]["name"], "Revised");
}
#[test]
fn all_xer_writers_refuse_expense_loss() {
    let (mut s, _) = setup();
    apply(&mut s, cmd(row(), false));
    // Since X3/X4 the new-project writer carries expenses as PROJCOST with their exact amounts
    //; the retained-source writers still refuse them.
    let bytes = sam_exchange::project_export::export(s.document(), "2130-01-10", "CAD").unwrap().bytes;
    let xer = String::from_utf8(bytes).unwrap();
    let projcost = xer.split("%T\t").find(|t| t.starts_with("PROJCOST")).expect("PROJCOST table");
    let fields: Vec<_> = projcost.lines().nth(1).unwrap().split('\t').collect();
    let rows: Vec<Vec<_>> = projcost.lines().filter(|l| l.starts_with("%R")).map(|l| l.split('\t').collect()).collect();
    assert_eq!(rows.len(), 1);
    let cell = |name: &str| rows[0][fields.iter().position(|f| *f == name).unwrap()];
    assert_eq!((cell("cost_name"), cell("vendor_name"), cell("act_cost"), cell("remain_cost"), cell("cost_per_qty"), cell("target_qty")),
        ("Permit", "Town", "1.0001", "0.20", "0.125", "2.50"));
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
}

#[test]
fn storage_and_required_fields_refuse_silent_loss() {
    let (s, mut w) = setup();
    let before = json!(w.load("EX").unwrap().state);
    let mut invalid = s.state().clone();
    let mut v = row();
    v["activity_id"] = json!("gone");
    invalid.document.activity_expenses.push(v);
    assert!(w.save(s.revision(), &invalid).is_err());
    assert_eq!(json!(w.load("EX").unwrap().state), before);
    for field in [
        "actual_cost",
        "remaining_cost",
        "planned_units",
        "price_per_unit",
    ] {
        let mut v = row();
        v.as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<sam_commands::Command>(cmd(v, true)).is_err());
    }
}

#[test]
fn expenses_invalidate_accepted_scenario_with_notice_and_preserve_saved_layouts() {
    let (mut s, mut w) = setup();
    for v in [
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8","remaining_units_hours":"8"}),
    ] {
        apply(&mut s, v);
    }
    s.schedule().unwrap();
    s.save_activity_layout("Saved", Default::default(), false)
.unwrap();
    s.save(&mut w).unwrap();
    let request=serde_json::to_vec(&json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&serde_json::to_vec(s.document()).unwrap()),"priorities":[{"activity_id":"A","priority":0}]})).unwrap();
    let proposal = s.prepare_leveling(&request).unwrap();
    let backup = w.path().with_extension("level-backup.db");
    s.accept_leveling(&mut w, &serde_json::to_vec(&proposal).unwrap(), &backup)
.unwrap();
    let before = json!(s.state());
    apply(&mut s, cmd(row(), false));
    assert!(s.state().accepted_leveling.is_none());
    assert!(
        s.notices()
.iter()
.any(|n| n.contains("Accepted leveling scenario removed"))
);
    assert_eq!(json!(s.state().calculation), before["calculation"]);
    assert_eq!(
        json!(s.state().activity_layouts),
        before["activity_layouts"]
);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    s.save(&mut w).unwrap();
    let s = Session::open(&w, "EX").unwrap();
    assert!(s.state().accepted_leveling.is_none());
    assert_eq!(json!(s.state().calculation), before["calculation"]);
}

#[test]
fn accrual_endpoints_exact_zero_and_unknown_preserve_legacy_and_baselines() {
    let (mut s, mut w) = setup();
    let id = s.capture_baseline("Before accrual").unwrap();
    s.save(&mut w).unwrap();
    let baseline = json!(s.state().baselines);
    let calc = json!(s.state().calculation);
    let mut v = row();
    v["accrual_type"] = json!("start_of_activity");
    apply(&mut s, cmd(v.clone(), false));
    assert!(s.expense_report().is_err());
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    let e = &r["rows"][0]["planned_accrual"]["event"];
    assert_eq!(e["date"], "2130-01-10 08:00");
    assert_eq!(e["amount"], json!({"currency":"CAD","amount":"0.3125"}));
    assert!(r["rows"][0]["planned_accrual"]["unavailable"].is_null());
    let before = json!(s.state());
    v["accrual_type"] = json!("end_of_activity");
    v["planned_units"] = json!("0.00");
    apply(&mut s, cmd(v.clone(), true));
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    assert_eq!(
        r["rows"][0]["planned_accrual"]["event"]["date"],
        "2130-01-10 17:00"
);
    assert_eq!(
        r["rows"][0]["planned_accrual"]["event"]["amount"]["amount"],
        "0"
);
    assert_eq!(json!(s.state().calculation), calc);
    assert_eq!(json!(s.state().baselines), baseline);
    assert!(s.state().baselines.contains_key(&id));
    let mut legacy = row();
    legacy["name"] = json!("Legacy client edit");
    apply(&mut s, cmd(legacy, true));
    assert_eq!(
        s.document().activity_expenses[0]["accrual_type"],
        "end_of_activity"
);
    v["accrual_type"] = json!("unspecified");
    apply(&mut s, cmd(v.clone(), true));
    s.save(&mut w).unwrap();
    assert!(json!(s.expense_report().unwrap())["rows"][0]["planned_accrual"]["event"].is_null());
    v["accrual_type"] = json!("start_of_activity");
    v["planned_units"] = Value::Null;
    apply(&mut s, cmd(v, true));
    s.save(&mut w).unwrap();
    let reopened = Session::open(&w, "EX").unwrap();
    let r = json!(reopened.expense_report().unwrap());
    assert!(r["rows"][0]["planned_accrual"]["event"].is_null());
    assert!(
        r["rows"][0]["planned_accrual"]["unavailable"]
.as_str()
.unwrap()
.contains("unknown")
);
    assert_eq!(json!(reopened.state().baselines), baseline);
}

#[test]
fn accrual_uniform_missing_schedule_and_progress_never_infer_dates() {
    let (mut s, mut w) = setup();
    let mut v = row();
    v["accrual_type"] = json!("uniform_over_activity");
    apply(&mut s, cmd(v.clone(), false));
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    assert!(r["rows"][0]["planned_accrual"]["event"].is_null());
    // Uniform is now supported under the explicit local working-hour profile.
    assert!(r["rows"][0]["planned_accrual"]["unavailable"].is_null());
    assert_eq!(
        r["rows"][0]["planned_accrual"]["distribution"]["total"]["amount"],
        "5/16"
);
    v["accrual_type"] = json!("start_of_activity");
    apply(&mut s, cmd(v, true));
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Task","wbs":"ROOT","duration_hours":7}),
);
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    assert!(r["rows"][0]["planned_accrual"]["event"].is_null());
    assert!(
        r["rows"][0]["planned_accrual"]["unavailable"]
.as_str()
.unwrap()
.contains("Schedule")
);
    assert_eq!(r["rows"][0]["planned"]["amount"], "0.3125");
    apply(
        &mut s,
        json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2130-01-10 08:00","actual_finish":null,"remaining_duration_hours":4}),
);
    s.schedule_at("2130-01-10 12:00").unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let r = json!(s.expense_report().unwrap());
    assert!(r["rows"][0]["planned_accrual"]["event"].is_null());
    assert!(
        r["rows"][0]["planned_accrual"]["unavailable"]
.as_str()
.unwrap()
.contains("unstarted")
);
    assert_eq!(json!(s.state()), before);
    assert_eq!(r["rows"][0]["input"]["actual_cost"], row()["actual_cost"]);
}

#[test]
fn accrual_unknown_types_fail_without_silent_clear_or_mutation() {
    let (mut s, mut w) = setup();
    apply(&mut s, cmd(row(), false));
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    assert!(
        before["document"]["activity_expenses"][0]
.get("accrual_type")
.is_none()
);
    for bad in [json!("future"), json!(42), json!({})] {
        let mut v = row();
        v["accrual_type"] = bad;
        assert!(serde_json::from_value::<sam_commands::Command>(cmd(v.clone(), true)).is_err());
        let mut d = s.document().clone();
        d.activity_expenses = vec![v];
        assert!(Session::new(d).is_err());
    }
    assert_eq!(json!(s.state()), before);
}

#[test]
fn accrual_accepted_leveling_is_not_silently_replaced_by_cpm() {
    let (mut s, mut w) = setup();
    let mut v = row();
    v["accrual_type"] = json!("end_of_activity");
    apply(&mut s, cmd(v, false));
    s.save(&mut w).unwrap();
    let request = serde_json::to_vec(&json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&serde_json::to_vec(s.document()).unwrap()),"priorities":[{"activity_id":"A","priority":0}]})).unwrap();
    let proposal = s.prepare_leveling(&request).unwrap();
    let backup = w.path().with_extension("accrual-level-backup.db");
    s.accept_leveling(&mut w, &serde_json::to_vec(&proposal).unwrap(), &backup)
.unwrap();
    let before = json!(s.state());
    let r = json!(s.expense_report().unwrap());
    assert!(r["rows"][0]["planned_accrual"]["event"].is_null());
    assert!(
        r["rows"][0]["planned_accrual"]["unavailable"]
.as_str()
.unwrap()
.contains("leveling")
);
    assert_eq!(json!(s.state()), before);
}
