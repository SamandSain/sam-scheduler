#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn account(id: &str, name: &str, replace: bool) -> Value {
    json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":id,"name":name,"description":"Test account","parent_id":null},"replace":replace})
}
fn expense() -> Value {
    json!({"kind":"sam_activity_expense_v1","id":"E","activity_id":"A","name":"Permit","vendor":"","planned_units":"2.5","price_per_unit":{"currency":"CAD","amount":"4.08"},"actual_cost":null,"remaining_cost":null,"cost_account":{"kind":"account","id":"C"}})
}
fn put(e: Value, replace: bool) -> Value {
    json!({"command":"save_expense","expense":e,"replace":replace})
}
fn setup() -> (Session, Workspace) {
    let mut s = Session::new(new_document("ACC", "Accounts", "2141-02-06 08:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),
);
    s.schedule().unwrap();
    let path = std::env::temp_dir().join(format!(
        "sam-account-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
));
    let mut w = Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    (s, w)
}
fn reject(s: &mut Session, v: Value) {
    let before = json!(s.state());
    assert!(s.execute(serde_json::from_value(v).unwrap()).is_err());
    assert_eq!(json!(s.state()), before);
}
fn child(id: &str, parent: Option<&str>, replace: bool) -> Value {
    let mut v = account(id, "Shared name", replace);
    v["account"]["parent_id"] = json!(parent);
    v
}
#[test]
fn hierarchy_reparent_cycle_and_child_removal_are_atomic() {
    let (mut s, mut w) = setup();
    for v in [
        child("ROOT-A", None, false),
        child("ROOT-B", None, false),
        child("BRANCH", Some("ROOT-A"), false),
        child("LEAF", Some("BRANCH"), false),
    ] {
        apply(&mut s, v);
    }
    for v in [
        child("ROOT-A", Some("LEAF"), true),
        child("BRANCH", Some("BRANCH"), true),
        child("LEAF", Some("root-a"), true),
        child("ROOT-A", Some("MISSING"), true),
        json!({"command":"remove_cost_account","id":"BRANCH"}),
    ] {
        reject(&mut s, v);
    }
    apply(&mut s, child("LEAF", Some("ROOT-B"), true));
    apply(
        &mut s,
        json!({"command":"remove_cost_account","id":"BRANCH"}),
);
    s.save(&mut w).unwrap();
    let saved = json!(s.state());
    assert_eq!(saved["document"]["cost_accounts"][2]["parent_id"], "ROOT-B");
    assert_eq!(json!(Session::open(&w, "ACC").unwrap().state()), saved);
    let mut bad = s.state().clone();
    bad.document.cost_accounts[1]["parent_id"] = json!("LEAF");
    assert!(w.save(s.revision(), &bad).is_err());
    assert_eq!(json!(w.load("ACC").unwrap().state), saved);
    let mut missing = child("LEAF", None, true);
    missing["account"]
.as_object_mut()
.unwrap()
.remove("parent_id");
    assert!(serde_json::from_value::<sam_commands::Command>(missing).is_err());
}
#[test]
fn assignment_does_not_infer_defaults_and_unknown_assignments_block_changes() {
    let (mut s, _) = setup();
    apply(&mut s, child("C", None, false));
    let mut e = expense();
    e.as_object_mut().unwrap().remove("cost_account");
    apply(&mut s, put(e, false));
    assert!(
        s.document().activity_expenses[0]
.get("cost_account")
.is_none()
);
    let mut d = s.document().clone();
    d.input.activities[0]
.resources
.push(json!({"kind":"future_assignment","cost_account":"C"}));
    let mut opaque = Session::new(d).unwrap();
    reject(&mut opaque, child("C", None, true));
    reject(
        &mut opaque,
        json!({"command":"remove_cost_account","id":"C"}),
);
}
#[test]
fn account_assignment_rename_legacy_clear_undo_and_reopen() {
    let (mut s, mut w) = setup();
    let calc = json!(s.state().calculation);
    apply(&mut s, account("C", "Permits", false));
    apply(&mut s, put(expense(), false));
    assert!(s.expense_report().is_err());
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    apply(&mut s, account("C", "Licences", true));
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    assert_eq!(r["rows"][0]["cost_account_name"], "Licences");
    assert_eq!(r["rows"][0]["planned"]["amount"], "10.2");
    assert_eq!(r["rows"][0]["input"], expense());
    let mut e = expense();
    e.as_object_mut().unwrap().remove("cost_account");
    e["name"] = json!("New name");
    apply(&mut s, put(e.clone(), true));
    assert_eq!(
        s.document().activity_expenses[0]["cost_account"],
        expense()["cost_account"]
);
    e["cost_account"] = Value::Null;
    apply(&mut s, put(e.clone(), true));
    assert_eq!(
        s.document().activity_expenses[0]["cost_account"],
        expense()["cost_account"]
);
    reject(&mut s, json!({"command":"remove_cost_account","id":"C"}));
    e["cost_account"] = json!({"kind":"unassigned"});
    apply(&mut s, put(e, true));
    apply(&mut s, json!({"command":"remove_cost_account","id":"C"}));
    assert!(s.undo());
    assert_eq!(s.document().cost_accounts.len(), 1);
    assert!(s.redo());
    s.save(&mut w).unwrap();
    let reopened = Session::open(&w, "ACC").unwrap();
    assert_eq!(json!(reopened.state()), json!(s.state()));
    assert_eq!(json!(s.state().calculation), calc);
    assert_eq!(before["document"]["cost_accounts"][0]["name"], "Permits");
    assert!(
        s.expense_report().unwrap().rows[0]
.cost_account_name
.is_none()
);
}
#[test]
fn account_collisions_references_and_replace_are_atomic() {
    let (mut s, _) = setup();
    apply(&mut s, account("C", "Permits", false));
    for v in [
        account("c", "Other", false),
        account("C", "Again", false),
        account("X", "Missing", true),
        account("C", " space ", true),
        account("C", "", true),
        account("C", "Line\nbreak", true),
        json!({"command":"remove_cost_account","id":"missing"}),
    ] {
        reject(&mut s, v);
    }
    let mut e = expense();
    e["cost_account"]["id"] = json!("c");
    reject(&mut s, put(e, false));
    let mut e = expense();
    e["cost_account"]["extra"] = json!(1);
    assert!(serde_json::from_value::<sam_commands::Command>(put(e, false)).is_err());
    let mut e = expense();
    e["cost_account"] = json!({"kind":"future"});
    assert!(serde_json::from_value::<sam_commands::Command>(put(e, false)).is_err());
}
#[test]
fn account_unknowns_native_preservation_and_storage_guards() {
    let (s, w) = setup();
    let mut w = Workspace::create(&w.path().with_extension("opaque.db")).unwrap();
    let mut d = s.document().clone();
    let opaque = json!({"kind":"future_account","id":"C","refs":["A"]});
    d.cost_accounts.push(opaque.clone());
    let mut unknown = Session::new(d).unwrap();
    unknown.save(&mut w).unwrap();
    assert!(unknown.expense_report().is_err());
    reject(&mut unknown, account("D", "Known", false));
    reject(&mut unknown, put(expense(), false));
    reject(&mut unknown, json!({"command":"delete_activity","id":"A"}));
    reject(
        &mut unknown,
        json!({"command":"upsert_activity","previous_id":"A","id":"B","name":"Task","wbs":"ROOT","duration_hours":8}),
);
    assert_eq!(
        Session::open(&w, "ACC").unwrap().document().cost_accounts[0],
        opaque
);
    let original = json!(w.load("ACC").unwrap().state);
    let mut bad = unknown.state().clone();
    bad.document.cost_accounts = vec![
        json!({"kind":"sam_cost_account_v1","id":"C","name":"Good","description":"","parent_id":null,"extra":0}),
    ];
    assert!(w.save(unknown.revision(), &bad).is_err());
    assert_eq!(json!(w.load("ACC").unwrap().state), original);
    let mut d = s.document().clone();
    d.activity_expenses.push(expense());
    assert!(Session::new(d).is_err());
    let mut d = s.document().clone();
    d.cost_accounts
.push(account("C", "Permits", false)["account"].clone());
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(b"private"),
        bytes: b"private".to_vec(),
    });
    assert!(Session::new(d).is_ok());
    let mut d = s.document().clone();
    d.activity_expenses
.push(json!({"kind":"future_expense","account_ref":"C"}));
    let mut s = Session::new(d).unwrap();
    reject(&mut s, account("C", "Permits", false));
}
#[test]
fn account_baselines_performance_cas_and_raw_capsules() {
    let (mut s, mut w) = setup();
    apply(&mut s, account("C", "Permits", false));
    apply(&mut s, put(expense(), false));
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Original accounts").unwrap();
    s.save(&mut w).unwrap();
    let request=serde_json::from_value(json!({"baseline_id":id,"expected_revision":s.revision(),"data_date":"2141-02-06 08:00","performance":[{"activity_id":"A","percent":"0"}]})).unwrap();
    s.stage_performance_inputs(&request, false).unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let mut concurrent = Session::open(&w, "ACC").unwrap();
    apply(&mut s, account("C", "Licences", true));
    assert!(s.saved_earned_value().is_err());
    assert_eq!(json!(s.state().baselines), before["baselines"]);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.saved_earned_value().is_ok());
    assert!(s.redo());
    s.save(&mut w).unwrap();
    apply(&mut concurrent, account("C", "Old edit", true));
    assert!(concurrent.save(&mut w).is_err());
    let reopened = Session::open(&w, "ACC").unwrap();
    assert_eq!(json!(reopened.state()), json!(s.state()));
    assert!(reopened.saved_earned_value().is_err());
}
#[test]
fn account_only_xer_guard_and_legacy_empty_bytes() {
    let (mut s, _) = setup();
    assert!(json!(s.document()).get("cost_accounts").is_none());
    apply(&mut s, account("C", "Permits", false));
    // Cost accounts are written to XER (ACCOUNT) since X-A2.
    let written = sam_exchange::project_export::export(s.document(), "2141-02-06", "CAD").unwrap();
    assert!(String::from_utf8_lossy(&written.bytes).contains("%T\tACCOUNT"));
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
}
#[test]
fn account_edit_invalidates_leveling_with_notice_and_undo() {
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
    let req=serde_json::to_vec(&json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&serde_json::to_vec(s.document()).unwrap()),"priorities":[{"activity_id":"A","priority":0}]})).unwrap();
    let p = s.prepare_leveling(&req).unwrap();
    let backup = w.path().with_extension("level-backup.db");
    s.accept_leveling(&mut w, &serde_json::to_vec(&p).unwrap(), &backup)
.unwrap();
    let before = json!(s.state());
    apply(&mut s, account("C", "Permits", false));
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
    assert!(
        Session::open(&w, "ACC")
.unwrap()
.state()
.accepted_leveling
.is_none()
);
}
