//! gapsF2b: risks in SAM's XML exchange (XML's Risk and ActivityRisk elements, refapibo 22.12 RiskType): a SAM
//! project's risks written by the XML export, read back by `risk_xml::risks_from_xml` with the same fields, and under
use sam_commands::{Command, Session, new_document};
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use serde_json::json;

fn project() -> Session {
    let mut s = Session::new(new_document("RXML", "Risk XML", "2025-01-06 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A1","name":"Dig","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"PAT","name":"Pat","resource_type":"labor"}),
        json!({"command":"save_risk","replace":false,"risk":{"id":"RK1","name":"Late permit","description":"Text","status":"managed",
            "category":"Design","owner_resource_id":"PAT","date_identified":"2026-03-02","cause":"Late drawings","effect":"Delay",
            "probability":"High","cost_impact":"Very High","response_plan":"Apply early","activity_ids":["A1"],
            "risk_type":"threat","response_type":"Reduce","post_probability":"Low","post_cost_impact":"Low","notes":"Call weekly"}}),
    ] {
        // tfR2: add_resource is a reviewed command now; setup replays it through the reviewed stage (test-support/reviewed_seed.rs).
        reviewed_seed::run(&mut s, c);
    }
    s
}

#[test]
fn a_projects_risks_go_to_compat_xml_and_read_back_the_same() {
    let s = project();
    let export = s.export_xml_bytes().unwrap();
    let text = String::from_utf8(export.bytes.clone()).unwrap();
    assert!(text.contains("<Risk>") && text.contains("<ActivityRisk>"), "{text}");
    assert!(text.contains("<PreResponseProbability>High</PreResponseProbability>") && text.contains("<Status>Managed</Status>") && text.contains("<Type>Threat</Type>"));
    assert!(!export.report.not_written.iter().any(|n| n.starts_with("PRORISK")), "{:?}", export.report.not_written);
    let matrix = sam_domain::risk::matrix_of(s.document()).unwrap();
    let back = sam_exchange::risk_xml::risks_from_xml(export.bytes.clone(), &matrix).unwrap();
    let mine = &sam_domain::risk::risks_of(s.document()).unwrap()[0];
    let r = &back.risks[0];
    assert_eq!((r.id.as_str(), r.name.as_str(), r.status, r.risk_type, r.response_type.as_deref()), ("RK1", "Late permit", mine.status, mine.risk_type, Some("Reduce")));
    assert_eq!((r.probability.as_deref(), r.cost_impact.as_deref(), r.post_probability.as_deref(), r.post_cost_impact.as_deref()),
        (Some("High"), Some("Very High"), Some("Low"), Some("Low")));
    assert_eq!((r.cause.as_str(), r.effect.as_str(), r.notes.as_str(), r.response_plan.as_str()), ("Late drawings", "Delay", "Call weekly", "Apply early"));
    assert_eq!((r.category.as_deref(), r.date_identified.as_deref(), r.activity_ids.as_slice()), (Some("Design"), Some("2026-03-02"), &["A1".to_string()][..]));
    // Another release's namespace reads the same (the 22.12 release's).
    let older = sam_exchange::xml_namespace::swap_release(&text, "25.12", "22.12");
    let again = sam_exchange::risk_xml::risks_from_xml(older.into_bytes(), &matrix).unwrap();
    assert_eq!(again.risks, back.risks);
}

#[test]
fn values_compat_xml_cannot_hold_are_named_not_guessed() {
    let mut s = project();
    let long = "x".repeat(300);
    let command: Command = serde_json::from_value(json!({"command":"save_risk","replace":true,"risk":{"id":"RK1","name":"Late permit",
        "description":"","status":"closed","response_plan":long}})).unwrap();
    s.execute(command).unwrap();
    let export = s.export_xml_bytes().unwrap();
    let notes = export.report.not_written.join("\n");
    assert!(notes.contains("longer than XML's 255 characters"), "{notes}");
    assert!(notes.contains("status Closed is not a valid status"), "{notes}");
}
