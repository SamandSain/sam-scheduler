//! DOCUMENT and TASKDOC of a SAM project's XER export are written as the 25.12 release writes them: its columns in its order, a
//! document made in the project with doc_seq_num 0, deliv_flag N, version 1, DM_Local and the export date, and a TASKDOC that
//! names the activity's WBS element with wp_flag N. The reference is capops3's export of a document assigned to A1010
//! (fixture compat-export-doc-assigned.xer). Written without a build; compile it, run it at the end.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::xer_export::Mode;
use sam_exchange::{TextEncoding, XerDocument};
use serde_json::json;

fn details(edit: serde_json::Value) -> sam_commands::Command {
    cmd(json!({"command":"edit_activity_details","edit":edit}))
}

#[test]
fn a_native_projects_documents_are_written_in_reference_columns_and_order() {
    let reference = XerDocument::parse(include_bytes!("fixtures/xer-documents/compat-export-doc-assigned.xer").to_vec(), TextEncoding::Windows1252).unwrap();
    let bench = Bench::native_network("DOC-EXP");
    bench.apply(details(json!({"operation":"save","replace":false,"record":{"kind":"sam_work_product_v1","id":"D1","name":"Plan","description":"Revision 2","location":"file:///Z:/never-open/plan.pdf","media_type":"application/pdf"}})));
    bench.apply(details(json!({"operation":"save","replace":false,"record":{"kind":"sam_work_product_link_v1","activity_id":"A","document_id":"D1"}})));
    let exported = bench.xer(Mode::Inputs);
    for name in ["DOCUMENT", "TASKDOC"] {
        assert_eq!(exported.doc.table(name).unwrap().fields, reference.table(name).unwrap().fields, "{name}: The standard columns in the standard order");
    }
    let document = exported.row("DOCUMENT", "doc_name", "Plan");
    assert_eq!(document["doc_seq_num"], "0");
    assert_eq!(document["deliv_flag"], "N");
    assert_eq!(document["version_name"], "1");
    assert_eq!(document["doc_mgmt_type"], "DM_Local");
    assert_eq!(document["doc_content"], "Revision 2");
    assert_eq!(document["doc_date"], format!("{EXPORT_DATE} 00:00"));
    let link = &exported.rows("TASKDOC")[0];
    assert_eq!(link["doc_id"], document["doc_id"]);
    assert!(!link["wbs_id"].is_empty(), "Source names the activity's WBS element: {link:?}");
    assert_eq!(link["wp_flag"], "N");
    assert!(!link["task_id"].is_empty());
}
