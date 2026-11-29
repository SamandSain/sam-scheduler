//! CONTROLS-008 part 1 of 3: the risk register, scoring matrix and their guards.
use sam_commands::{Command, Session, new_document, admin_categories};
use sam_domain::risk;
use serde_json::{Value, json};

fn run(s: &mut Session, v: Value) -> Result<(), String> { s.execute(serde_json::from_value(v).unwrap()).map(|_| ()) }
fn task(s: &mut Session, id: &str) {
    run(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8})).unwrap();
}
fn risk_cmd(id: &str, extra: Value, replace: bool) -> Value {
    let mut r = json!({"id":id,"name":"Late permit","description":"","status":"open"});
    for (k, v) in extra.as_object().unwrap() { r[k] = v.clone(); }
    json!({"command":"save_risk","replace":replace,"risk":r})
}
fn base() -> Session {
    let mut s = Session::new(new_document("RSK", "Risks", "2025-01-06 08:00").unwrap()).unwrap();
    task(&mut s, "A1");
    task(&mut s, "A2");
    s
}

#[test]
fn save_replace_remove_and_undo_are_atomic() {
    let mut s = base();
    run(&mut s, risk_cmd("R1", json!({}), false)).unwrap();
    let saved = s.document().project_risks.clone();
    assert_eq!(saved.len(), 1);
    assert!(run(&mut s, risk_cmd("r1", json!({}), false)).is_err(), "a duplicate ID needs an explicit replace");
    assert!(run(&mut s, risk_cmd("R9", json!({}), true)).is_err(), "replace of an unknown ID is refused");
    run(&mut s, risk_cmd("R1", json!({"name":"Renamed"}), true)).unwrap();
    assert_eq!(risk::risks_of(s.document()).unwrap()[0].name, "Renamed");
    assert!(run(&mut s, json!({"command":"remove_risk","id":"nope"})).is_err());
    run(&mut s, json!({"command":"remove_risk","id":"R1"})).unwrap();
    assert!(s.document().project_risks.is_empty());
    assert!(s.undo());
    assert_eq!(risk::risks_of(s.document()).unwrap()[0].name, "Renamed");
}

#[test]
fn references_are_checked() {
    let mut s = base();
    let before = s.document().project_risks.clone();
    for extra in [
        json!({"owner_resource_id":"NOBODY"}),
        json!({"activity_ids":["ZZ"]}),
        json!({"probability":"Certain"}),
        json!({"cost_impact":"Huge"}),
        json!({"date_identified":"2026-13-01"}),
    ] {
        assert!(run(&mut s, risk_cmd("R1", extra, false)).is_err());
        assert_eq!(s.document().project_risks, before);
    }
}

#[test]
fn register_scores_with_the_default_matrix_and_a_changed_one() {
    let mut s = base();
    run(&mut s, risk_cmd("B", json!({"probability":"High","cost_impact":"Low","schedule_impact":"Very High","category":"Schedule"}), false)).unwrap();
    run(&mut s, risk_cmd("A", json!({"probability":"Very Low","cost_impact":"Very Low"}), false)).unwrap();
    run(&mut s, risk_cmd("C", json!({}), false)).unwrap();
    let rows = risk::register(s.document()).unwrap();
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["A", "B", "C"]);
    assert_eq!((rows[0].score, rows[0].band.as_deref()), (Some(1), Some("Low")));
    assert_eq!((rows[1].score, rows[1].band.as_deref()), (Some(20), Some("High")));
    assert_eq!((rows[2].score, rows[2].band.clone()), (None, None));
    let mut m = risk::RiskMatrix::default();
    m.bands[1].min_score = 15;
    m.bands[2].min_score = 20;
    run_matrix(&mut s, m).unwrap();
    let rows = risk::register(s.document()).unwrap();
    assert_eq!(rows[1].band.as_deref(), Some("High"));
    assert!(risk::register_text(&rows).starts_with("Risk ID\tName"));
}

fn run_matrix(s: &mut Session, m: risk::RiskMatrix) -> Result<(), String> {
    s.execute(Command::SaveRiskMatrix { matrix: m }).map(|_| ())
}

#[test]
fn a_matrix_level_in_use_cannot_be_removed_or_renamed() {
    let mut s = base();
    run(&mut s, risk_cmd("R1", json!({"probability":"High","cost_impact":"Medium"}), false)).unwrap();
    let before = s.document().project_risks.clone();
    let mut renamed = risk::RiskMatrix::default();
    renamed.probability[3].label = "Probable".into();
    let err = run_matrix(&mut s, renamed).unwrap_err();
    assert!(err.contains("R1") && err.contains("High"), "{err}");
    assert_eq!(s.document().project_risks, before);
    let mut bad = risk::RiskMatrix::default();
    bad.bands[0].min_score = 3;
    assert!(run_matrix(&mut s, bad).is_err());
    assert_eq!(s.document().project_risks, before);
    let mut ok = risk::RiskMatrix::default();
    ok.probability[0].label = "Rare".into();
    run_matrix(&mut s, ok).unwrap();
    assert_eq!(risk::matrix_of(s.document()).unwrap().probability[0].label, "Rare");
}

#[test]
fn activity_links_block_delete_and_follow_a_renumber() {
    let mut s = base();
    run(&mut s, risk_cmd("R1", json!({"activity_ids":["A1"]}), false)).unwrap();
    let err = run(&mut s, json!({"command":"delete_activity","id":"A1"})).unwrap_err();
    assert!(err.contains("R1"), "{err}");
    run(&mut s, json!({"command":"delete_activity","id":"A2"})).unwrap();
    let mut doc = s.document().clone();
    let moved = [("A1".to_string(), "A9".to_string())].into();
    risk::remap_activity_links(&mut doc, &moved).unwrap();
    assert_eq!(risk::risks_of(&doc).unwrap()[0].activity_ids, ["A9"]);
}

#[test]
fn unrecognized_records_block_edits_and_are_kept() {
    let mut doc = new_document("OPQ", "Opaque", "2025-01-06 08:00").unwrap();
    let future = json!({"kind":"future_risk","payload":7});
    doc.project_risks.push(future.clone());
    let mut s = Session::new(doc).unwrap();
    assert!(run(&mut s, risk_cmd("R1", json!({}), false)).is_err());
    assert!(run(&mut s, json!({"command":"remove_risk","id":"R1"})).is_err());
    assert!(run_matrix(&mut s, risk::RiskMatrix::default()).is_err());
    assert_eq!(s.document().project_risks, vec![future]);
}

#[test]
fn a_risk_category_in_use_is_reported_for_the_admin_categories_guard() {
    let mut s = base();
    run(&mut s, risk_cmd("R1", json!({"category":"Schedule"}), false)).unwrap();
    let usage = admin_categories::usage_from_documents(&[s.document()]);
    assert!(usage.risk_categories.contains("Schedule"));
}
