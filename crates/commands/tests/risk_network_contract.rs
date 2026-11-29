//! CONTROLS-008 part 2 of 3: the reviewed risk Request, stage and Preview (the server and desktop share them).
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, lan::ProjectRevision, new_document, risk_network};
use serde_json::{Value, json};

/// A session whose state is saved, as the reviewed routes require (staging refuses unsaved work).
fn base() -> (test_temp::TempDir, Session) {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("risks.db")).unwrap();
    let mut s = Session::new(new_document("RSK", "Risks", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A1", "A2"] {
        let c: Command = serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8})).unwrap();
        s.execute(c).unwrap();
    }
    s.save(&mut w).unwrap();
    (temp, s)
}

fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}

fn request(revision: i64, changes: Value) -> risk_network::Request {
    serde_json::from_value(json!({"expected_revision": revision, "changes": changes})).unwrap()
}

fn save(id: &str, extra: Value, replace: bool) -> Value {
    let mut r = json!({"id":id,"name":"Late permit","description":"","status":"open"});
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    json!({"command":"save_risk","replace":replace,"risk":r})
}

#[test]
fn staging_scores_the_register_and_the_preview_hash_is_stable() {
    let (_temp, s) = base();
    let r = request(s.revision(), json!([save("R1", json!({"probability":"High","schedule_impact":"Very High","activity_ids":["A1"]}), false)]));
    let staged = risk_network::stage(current(&s), &r).unwrap();
    let a = risk_network::preview(&staged).unwrap();
    let b = risk_network::preview(&staged).unwrap();
    assert_eq!(a.preview_sha256, b.preview_sha256);
    assert_eq!(a.risk_report["register"][0]["score"], 20);
    assert_eq!(a.risk_report["register"][0]["band"], "High");
    assert!(s.document().project_risks.is_empty(), "staging leaves the source untouched");
}

#[test]
fn an_empty_or_stale_request_and_a_bad_link_save_nothing() {
    let (_temp, s) = base();
    assert!(risk_network::stage(current(&s), &request(s.revision(), json!([]))).is_err());
    assert!(risk_network::stage(current(&s), &request(s.revision() + 1, json!([save("R1", json!({}), false)]))).is_err());
    let bad = request(s.revision(), json!([save("R1", json!({}), false), save("R2", json!({"activity_ids":["ZZ"]}), false)]));
    assert!(risk_network::stage(current(&s), &bad).is_err());
    assert!(s.document().project_risks.is_empty());
}

#[test]
fn remove_and_matrix_changes_follow_the_same_guards() {
    let (_temp, s) = base();
    let staged = risk_network::stage(current(&s), &request(s.revision(), json!([save("R1", json!({"probability":"High"}), false)]))).unwrap();
    // A matrix that drops the level in use is refused.
    let mut matrix = sam_domain::risk::RiskMatrix::default();
    matrix.probability.retain(|l| l.label != "High");
    let r = request(staged.revision(), json!([{"command":"save_risk_matrix","matrix":matrix}]));
    assert!(risk_network::stage(current(&staged), &r).is_err());
    let r = request(staged.revision(), json!([{"command":"remove_risk","id":"R1"}]));
    let after = risk_network::stage(current(&staged), &r).unwrap();
    assert_eq!(risk_network::report(&after).unwrap()["register"], json!([]));
}
