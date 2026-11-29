//! assertions pin SAM's documented choices, not behaviour.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, lan::ProjectRevision, new_document, risk_network};
use sam_exchange::{TextEncoding, XerDocument};
use serde_json::{Value, json};

fn base() -> (test_temp::TempDir, Session) {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("xchg-risks.db")).unwrap();
    let mut s = Session::new(new_document("XR1", "Risk exchange", "2025-01-06 08:00").unwrap()).unwrap();
    let c: Command = serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A1","name":"A1","wbs":"ROOT","duration_hours":8})).unwrap();
    s.execute(c).unwrap();
    s.save(&mut w).unwrap();
    (temp, s)
}

fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}

fn risk_change(id: &str, extra: Value) -> Value {
    let mut r = json!({"id":id,"name":"Risk","description":"","status":"open"});
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    json!({"command":"save_risk","replace":false,"risk":r})
}

#[test]
fn the_export_writes_prorisk_and_the_import_reads_it_back_with_sam_only_fields() {
    let (temp, s) = base();
    let request: risk_network::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [
        risk_change("R1", json!({"probability":"High","cost_impact":"Low","schedule_impact":"Very High","cost_exposure":"1000.50","activity_ids":["A1"],"response_plan":"Order early"})),
        risk_change("R2", json!({"status":"closed"})),
    ]})).unwrap();
    let staged = risk_network::stage(current(&s), &request).unwrap();
    let path = temp.path().join("risks.xer");
    staged.export_xer(&path, "2025-01-06", "USD").unwrap();
    let x = XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap();
    let table = x.table("PROJRISK").unwrap();
    let col = |name: &str| table.field(name).unwrap();
    let row = table.rows.iter().find(|r| r[col("risk_code")] == "R1").unwrap();
    // High is level value 4 and Very High 5 in SAM's default matrix (unverified against the expected result).
    assert_eq!((row[col("pre_rsp_prblty")].as_str(), row[col("pre_rsp_schd_prblty")].as_str()), ("H", "VH"));
    assert_eq!(row[col("response_text")], "Order early");
    assert_eq!(table.rows.len(), 2);
    // SAMRISK carries only the risk holding what PRORISK cannot (R1); R2 appears in PRORISK alone.
    assert_eq!(x.table("SAMRISK").unwrap().rows.len(), 1);
    let back = sam_exchange::risk_xer::risks_from_xer(&x).unwrap();
    let r1 = back.risks.iter().find(|r| r.id == "R1").unwrap();
    assert_eq!((r1.probability.as_deref(), r1.cost_impact.as_deref(), r1.cost_exposure.as_deref()), (Some("High"), Some("Low"), Some("1000.50")));
    assert_eq!(r1.activity_ids, ["A1"]);
    assert!(r1.compat.is_some());
    assert_eq!(back.risks.len(), 2, "one register, not two");
}

fn finance_session() -> Session {
    let mut s = Session::new(new_document("QTY1", "WBS quantities", "2025-01-06 08:00").unwrap()).unwrap();
    let save = |record: Value| json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":false}});
    for c in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Activity","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}),
        save(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Fiscal"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PA","calendar_id":"FY","name":"Dec","start":"2024-12-01","end":"2024-12-31"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PB","calendar_id":"FY","name":"Jan","start":"2025-01-01","end":"2025-01-31"})),
        save(json!({"kind":"sam_wbs_resource_qty_v1","wbs_id":"ROOT","resource_id":"L","rows":[
            {"week_start":"2025-01-06","month_start":"2025-01-01","qty":"12.5","period_id1":"PB","qty1":"12.5"},
            {"week_start":"2025-01-13","month_start":"2025-01-01","qty":"0"}
        ]})),
    ] {
        reviewed_seed::run(&mut s, c);
    }
    s
}

#[test]
fn wbs_quantities_export_as_wbsrsrc_qty_with_their_join_and_read_back_unchanged() {
    let s = finance_session();
    let bytes = sam_exchange::project_export::export(s.document(), "2025-01-06", "CAD").unwrap().bytes;
    let x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let join = x.table("WBSRSRC").unwrap();
    assert_eq!(join.rows.len(), 1);
    let qty = x.table("WBSRSRC_QTY").unwrap();
    let col = |name: &str| qty.field(name).unwrap();
    assert_eq!(qty.rows.len(), 2);
    let first = &qty.rows[0];
    assert_eq!((first[col("wbsrsrc_id")].as_str(), first[col("week_start")].as_str(), first[col("month_start")].as_str()), ("5001", "2025-01-06 00:00", "2025-01-01 00:00"));
    assert_eq!((first[col("qty")].as_str(), first[col("fin_qty1")].as_str(), first[col("fin_dates_id1")].as_str()), ("12.5", "12.5", "9002"));
    // A zero bucket stays zero (zero versus blank is unverified against the expected result).
    assert_eq!(qty.rows[1][col("qty")], "0");
    let back = sam_exchange::wbs_qty_xer::from_xer(&x).unwrap();
    assert_eq!(back.records.len(), 1);
    let sam_domain::finance::Record::WbsResourceQty { resource_id, rows, .. } = &back.records[0] else { panic!("not a WBS quantity") };
    assert_eq!(resource_id.as_deref(), Some("L"));
    assert_eq!(rows.iter().map(|r| r.qty.as_str()).collect::<Vec<_>>(), ["12.5", "0"]);
    assert_eq!(rows[0].source["wbsrsrc_id"], "5001");
}

#[test]
fn a_project_without_risks_or_quantities_writes_neither_table() {
    let (_temp, s) = base();
    let bytes = sam_exchange::project_export::export(s.document(), "2025-01-06", "USD").unwrap().bytes;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(!text.contains("%T\tPROJRISK") && !text.contains("%T\tRISKTYPE") && !text.contains("%T\tWBSRSRC"));
}
