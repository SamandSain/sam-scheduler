//! UI-07 work product and document details: the details round-trip through the reviewed activity details
//! command, old records keep their bytes, a WBS delete that would orphan a WBS assignment is refused with no
//! change, and the Admin Categories guard counts the document categories and statuses in use.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{admin_categories, new_document, Session};
use sam_domain::activity_details::{self, DocumentDetails, Record};
use serde_json::json;

#[test]
fn document_details_round_trip_guard_wbs_delete_and_count_as_category_usage() {
    let mut s = Session::new(new_document("DOCS", "Documents", "2025-01-06 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"add_wbs","id":"W1","name":"Work","parent":"ROOT"}));
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,
        "record":{"kind":"sam_work_product_v1","id":"D0","name":"Old","description":"","location":"","media_type":""}}}));
    let plain = s.document().activity_details[0].clone();
    assert!(plain.get("details").is_none());

    let details = DocumentDetails {
        version: "3".into(), revision_date: "2025-01-10".into(),
        category: "Drawings".into(), status: "Approved".into(), work_product: true, wbs_ids: vec!["W1".into()],
    };
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,
        "record":{"kind":"sam_work_product_v1","id":"D1","name":"Plan","description":"","location":"","media_type":"","details": details}}}));
    let rows = activity_details::editable(s.document()).unwrap();
    assert!(rows.iter().any(|r| matches!(r, Record::Document { id, details: d, .. } if id == "D1" && *d == details)));
    assert_eq!(s.document().activity_details[0], plain);

    let before = json!(s.state());
    let refused = reviewed_seed::try_run(&mut s, json!({"command":"delete_wbs","id":"W1"})).unwrap_err();
    assert!(refused.contains("D1"), "{refused}");
    assert_eq!(json!(s.state()), before);

    let bad = reviewed_seed::try_run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":true,
        "record":{"kind":"sam_work_product_v1","id":"D1","name":"Plan","description":"","location":"","media_type":"","details":{"revision_date":"2025-13-01"}}}}));
    assert!(bad.is_err());
    assert_eq!(json!(s.state()), before);

    let usage = admin_categories::usage_from_documents(&[s.document()]);
    assert!(usage.document_categories.contains("Drawings") && usage.document_status.contains("Approved"));
}
