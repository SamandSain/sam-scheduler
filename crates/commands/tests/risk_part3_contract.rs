//! CONTROLS-008 part 3 of 3: cost exposure, response plan, the exposure and schedule-impact analysis in the risk report,
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, lan::ProjectRevision, new_document, risk_network};
use serde_json::{Value, json};

fn base() -> (test_temp::TempDir, Session) {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("risks3.db")).unwrap();
    let mut s = Session::new(new_document("RSK3", "Risks 3", "2025-01-06 08:00").unwrap()).unwrap();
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

fn save(id: &str, status: &str, extra: Value) -> Value {
    let mut r = json!({"id":id,"name":"Risk","description":"","status":status});
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    json!({"command":"save_risk","replace":false,"risk":r})
}

fn request(s: &Session, changes: Value) -> risk_network::Request {
    serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap()
}

#[test]
fn live_exposure_is_summed_by_band_and_closed_or_rejected_risks_are_left_out() {
    let (_temp, s) = base();
    let r = request(&s, json!([
        save("R1", "open", json!({"probability":"High","schedule_impact":"Very High","cost_exposure":"1000.50","activity_ids":["A1"],"response_plan":"Order early"})),
        save("R2", "closed", json!({"probability":"High","schedule_impact":"Very High","cost_exposure":"200"})),
        save("R3", "proposed", json!({"cost_exposure":"99.5"})),
    ]));
    let staged = risk_network::stage(current(&s), &r).unwrap();
    let a = &risk_network::preview(&staged).unwrap().risk_report["analysis"];
    assert_eq!(a["live_cost_exposure"], "1100.00");
    assert_eq!(a["live_cost_exposure_by_band"]["High"], "1000.50");
    assert_eq!(a["live_cost_exposure_by_band"]["Unscored"], "99.50");
    assert_eq!(a["calculated"], false, "no calculation yet, so no float is shown");
    let r1 = a["risks"].as_array().unwrap().iter().find(|x| x["id"] == "R1").unwrap();
    assert_eq!(r1["linked_activities"][0]["activity"], "A1");
    assert!(r1["linked_activities"][0]["total_float_hours"].is_null());
}

#[test]
fn a_bad_exposure_amount_is_refused_and_saves_nothing() {
    let (_temp, s) = base();
    for bad in ["12.345", ".5", "1e3", "-1", "", "12.", "1,000"] {
        let r = request(&s, json!([save("R1", "open", json!({"cost_exposure": bad}))]));
        assert!(risk_network::stage(current(&s), &r).is_err(), "{bad:?} should be refused");
    }
    assert!(s.document().project_risks.is_empty());
}

#[test]
fn the_xer_export_carries_the_risk_tables_only_when_there_are_risks() {
    let (temp, s) = base();
    let plain = temp.path().join("plain.xer");
    s.export_xer(&plain, "2025-01-06", "USD").unwrap();
    assert!(!String::from_utf8_lossy(&std::fs::read(&plain).unwrap()).contains("SAMRISK"));
    let r = request(&s, json!([save("R1", "open", json!({"cost_exposure":"1000.50","response_plan":"Order early","activity_ids":["A1"]}))]));
    let staged = risk_network::stage(current(&s), &r).unwrap();
    let with = temp.path().join("with.xer");
    staged.export_xer(&with, "2025-01-06", "USD").unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&with).unwrap()).into_owned();
    assert!(text.contains("%T\tSAMRISK\r\n") && text.contains("1000.50") && text.contains("Order early"));
    assert!(text.contains("%T\tSAMRISKLVL\r\n"));
}
