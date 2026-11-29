#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn category(id: &str, name: &str, replace: bool) -> Value {
    json!({"command":"save_expense_category","category":{"kind":"sam_expense_category_v1","id":id,"name":name},"replace":replace})
}
fn expense() -> Value {
    json!({"kind":"sam_activity_expense_v1","id":"E","activity_id":"A","name":"Permit","vendor":"","planned_units":"2.5","price_per_unit":{"currency":"CAD","amount":"4.08"},"actual_cost":null,"remaining_cost":null,"category":{"kind":"category","id":"C"}})
}
fn put(e: Value, replace: bool) -> Value {
    json!({"command":"save_expense","expense":e,"replace":replace})
}
fn setup() -> (Session, Workspace) {
    let mut s =
        Session::new(new_document("CAT", "Categories", "2137-02-04 08:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}),
);
    s.schedule().unwrap();
    let path = std::env::temp_dir().join(format!(
        "sam-cat-{}-{}.db",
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
#[test]
fn category_assignment_rename_legacy_clear_undo_and_reopen() {
    let (mut s, mut w) = setup();
    let calc = json!(s.state().calculation);
    apply(&mut s, category("C", "Permits", false));
    apply(&mut s, put(expense(), false));
    assert!(s.expense_report().is_err());
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    apply(&mut s, category("C", "Licences", true));
    s.save(&mut w).unwrap();
    let r = json!(s.expense_report().unwrap());
    assert_eq!(r["rows"][0]["category_name"], "Licences");
    assert_eq!(r["rows"][0]["planned"]["amount"], "10.2");
    assert_eq!(r["rows"][0]["input"], expense());
    let mut e = expense();
    e.as_object_mut().unwrap().remove("category");
    e["name"] = json!("New name");
    apply(&mut s, put(e.clone(), true));
    assert_eq!(
        s.document().activity_expenses[0]["category"],
        expense()["category"]
);
    e["category"] = Value::Null;
    apply(&mut s, put(e.clone(), true));
    assert_eq!(
        s.document().activity_expenses[0]["category"],
        expense()["category"]
);
    reject(
        &mut s,
        json!({"command":"remove_expense_category","id":"C"}),
);
    e["category"] = json!({"kind":"unassigned"});
    apply(&mut s, put(e, true));
    apply(
        &mut s,
        json!({"command":"remove_expense_category","id":"C"}),
);
    assert!(s.undo());
    assert_eq!(s.document().expense_categories.len(), 1);
    assert!(s.redo());
    s.save(&mut w).unwrap();
    let reopened = Session::open(&w, "CAT").unwrap();
    assert_eq!(json!(reopened.state()), json!(s.state()));
    assert_eq!(json!(s.state().calculation), calc);
    assert_eq!(
        before["document"]["expense_categories"][0]["name"],
        "Permits"
);
    assert!(s.expense_report().unwrap().rows[0].category_name.is_none());
}
#[test]
fn category_collisions_references_and_replace_are_atomic() {
    let (mut s, _) = setup();
    apply(&mut s, category("C", "Permits", false));
    for v in [
        category("c", "Other", false),
        category("D", "pERmits", false),
        category("C", "Again", false),
        category("X", "Missing", true),
        category("C", " space ", true),
        category("C", "", true),
        category("C", "Line\nbreak", true),
        json!({"command":"remove_expense_category","id":"missing"}),
    ] {
        reject(&mut s, v);
    }
    let mut e = expense();
    e["category"]["id"] = json!("c");
    reject(&mut s, put(e, false));
    let mut e = expense();
    e["category"]["extra"] = json!(1);
    assert!(serde_json::from_value::<sam_commands::Command>(put(e, false)).is_err());
    let mut e = expense();
    e["category"] = json!({"kind":"future"});
    assert!(serde_json::from_value::<sam_commands::Command>(put(e, false)).is_err());
}
#[test]
fn category_unknowns_native_preservation_and_storage_guards() {
    let (s, w) = setup();
    let mut w = Workspace::create(&w.path().with_extension("opaque.db")).unwrap();
    let mut d = s.document().clone();
    let opaque = json!({"kind":"future_category","id":"C","refs":["A"]});
    d.expense_categories.push(opaque.clone());
    let mut unknown = Session::new(d).unwrap();
    unknown.save(&mut w).unwrap();
    assert!(unknown.expense_report().is_err());
    reject(&mut unknown, category("D", "Known", false));
    reject(&mut unknown, put(expense(), false));
    reject(&mut unknown, json!({"command":"delete_activity","id":"A"}));
    reject(
        &mut unknown,
        json!({"command":"upsert_activity","previous_id":"A","id":"B","name":"Task","wbs":"ROOT","duration_hours":8}),
);
    assert_eq!(
        Session::open(&w, "CAT")
.unwrap()
.document()
.expense_categories[0],
        opaque
);
    let original = json!(w.load("CAT").unwrap().state);
    let mut bad = unknown.state().clone();
    bad.document.expense_categories =
        vec![json!({"kind":"sam_expense_category_v1","id":"C","name":"Good","extra":0})];
    assert!(w.save(unknown.revision(), &bad).is_err());
    assert_eq!(json!(w.load("CAT").unwrap().state), original);
    let mut d = s.document().clone();
    d.activity_expenses.push(expense());
    assert!(Session::new(d).is_err());
    let mut d = s.document().clone();
    d.expense_categories
.push(category("C", "Permits", false)["category"].clone());
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(b"private"),
        bytes: b"private".to_vec(),
    });
    assert!(Session::new(d).is_ok());
    let mut d = s.document().clone();
    d.activity_expenses
.push(json!({"kind":"future_expense","category_ref":"C"}));
    let mut s = Session::new(d).unwrap();
    reject(&mut s, category("C", "Permits", false));
}
#[test]
fn category_baselines_performance_cas_and_raw_capsules() {
    let (mut s, mut w) = setup();
    apply(&mut s, category("C", "Permits", false));
    apply(&mut s, put(expense(), false));
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Original categories").unwrap();
    s.save(&mut w).unwrap();
    let request=serde_json::from_value(json!({"baseline_id":id,"expected_revision":s.revision(),"data_date":"2137-02-04 08:00","performance":[{"activity_id":"A","percent":"0"}]})).unwrap();
    s.stage_performance_inputs(&request, false).unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let mut concurrent = Session::open(&w, "CAT").unwrap();
    apply(&mut s, category("C", "Licences", true));
    assert!(s.saved_earned_value().is_err());
    assert_eq!(json!(s.state().baselines), before["baselines"]);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.saved_earned_value().is_ok());
    assert!(s.redo());
    s.save(&mut w).unwrap();
    apply(&mut concurrent, category("C", "Old edit", true));
    assert!(concurrent.save(&mut w).is_err());
    let reopened = Session::open(&w, "CAT").unwrap();
    assert_eq!(json!(reopened.state()), json!(s.state()));
    assert!(reopened.saved_earned_value().is_err());
}
#[test]
fn category_only_xer_guard_and_legacy_empty_bytes() {
    let (mut s, _) = setup();
    assert!(json!(s.document()).get("expense_categories").is_none());
    apply(&mut s, category("C", "Permits", false));
    // Since X3/X4 the new-project writer carries expense categories as COSTTYPE;
    // the retained-source writers still refuse them.
    let bytes = sam_exchange::project_export::export(s.document(), "2137-02-04", "CAD").unwrap().bytes;
    let xer = String::from_utf8(bytes).unwrap();
    let costtype = xer.split("%T\t").find(|t| t.starts_with("COSTTYPE")).expect("COSTTYPE table");
    assert!(costtype.lines().any(|l| l.starts_with("%R") && l.split('\t').any(|c| c == "Permits")), "{costtype}");
    assert!(sam_exchange::source_names::export(s.document()).is_err());
    assert!(sam_exchange::source_codes::export(s.document()).is_err());
}
#[test]
fn category_edit_invalidates_leveling_with_notice_and_undo() {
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
    apply(&mut s, category("C", "Permits", false));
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
        Session::open(&w, "CAT")
.unwrap()
.state()
.accepted_leveling
.is_none()
);
}
