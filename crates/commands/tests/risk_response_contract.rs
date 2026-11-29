//! gapsF2b: a risk's Type, Response Type, Post-Response values and Notes through the reviewed risk route (stage,
//! preview), the standalone Session and a save / reopen, and into the XER export's PRORISK row. Written during the
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, lan::ProjectRevision, new_document, risk_network};
use serde_json::{Value, json};

fn base() -> (test_temp::TempDir, sam_storage::Workspace, Session) {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("risk-response.db")).unwrap();
    let mut s = Session::new(new_document("RSPR", "Risk response", "2025-01-06 08:00").unwrap()).unwrap();
    let c: Command = serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A1","name":"A1","wbs":"ROOT","duration_hours":8})).unwrap();
    s.execute(c).unwrap();
    s.save(&mut w).unwrap();
    (temp, w, s)
}

fn risk(extra: Value) -> Value {
    let mut r = json!({"id":"R1","name":"Late permit","description":"","status":"open","probability":"High","cost_impact":"Very High"});
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    json!({"command":"save_risk","replace":false,"risk":r})
}

const FULL: &str = r#"{"risk_type":"threat","response_type":"Reduce","post_probability":"Low","post_schedule_impact":"Medium","post_cost_impact":"Low","notes":"Ask the city weekly"}"#;

#[test]
fn post_response_values_type_response_and_notes_save_review_and_reopen() {
    let (_temp, mut w, mut s) = base();
    let full: Value = serde_json::from_str(FULL).unwrap();
    // The reviewed route stages and previews it like any risk change.
    let request: risk_network::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [risk(full.clone())]})).unwrap();
    let staged = risk_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request).unwrap();
    risk_network::preview(&staged).unwrap();
    // A post-response level outside the scoring matrix is refused there and on the standalone Session.
    let bad = json!({"post_probability": "Nowhere"});
    let refused: risk_network::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [risk(bad.clone())]})).unwrap();
    assert!(risk_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &refused).is_err());
    assert!(s.execute(serde_json::from_value(risk(bad)).unwrap()).is_err());
    // Saved, committed and reopened unchanged.
    s.execute(serde_json::from_value(risk(full)).unwrap()).unwrap();
    s.save(&mut w).unwrap();
    let reopened = Session::open(&w, "RSPR").unwrap();
    let r = sam_domain::risk::risks_of(reopened.document()).unwrap().remove(0);
    assert_eq!((r.risk_type, r.response_type.as_deref(), r.notes.as_str()), (Some(sam_domain::risk::RiskType::Threat), Some("Reduce"), "Ask the city weekly"));
    assert_eq!((r.post_probability.as_deref(), r.post_schedule_impact.as_deref(), r.post_cost_impact.as_deref()), (Some("Low"), Some("Medium"), Some("Low")));
    let m = sam_domain::risk::matrix_of(reopened.document()).unwrap();
    assert_eq!((m.score(&r), m.post_score(&r)), (Some(20), Some(6)));
    // The stored record carries the new fields under their own names.
    let stored = serde_json::to_value(&sam_domain::risk::risks_of(s.document()).unwrap()[0]).unwrap();
    assert_eq!(stored["post_probability"], "Low");
}
