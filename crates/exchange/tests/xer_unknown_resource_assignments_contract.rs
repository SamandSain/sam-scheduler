//! fixtures with TASKRSRC rows naming rsrc_id 5000 / 5001 and no RSRC table) exported none of their 104 TASKRSRC rows.
use sam_exchange::{TextEncoding, XerDocument};

fn file(resources: bool) -> Vec<u8> {
    let mut text = String::from("ERMHDR\t25.12\t2026-11-25\tProject\tadmin\tadmin\tdbxDatabaseNoName\tProject Management\tUSD\r\n");
    text += "%T\tPROJECT\r\n%F\tproj_id\tproj_short_name\tproject_flag\tclndr_id\r\n%R\t1000\tP1\tY\t1\r\n";
    text += "%T\tCALENDAR\r\n%F\tclndr_id\tclndr_name\tclndr_type\r\n%R\t1\tStandard\tCA_Base\r\n";
    if resources {
        text += "%T\tRSRC\r\n%F\trsrc_id\trsrc_short_name\trsrc_type\r\n%R\t5000\tR1\tRT_Labor\r\n";
    }
    text += "%T\tTASK\r\n%F\ttask_id\tproj_id\ttask_code\r\n%R\t1000000\t1000\tA1-1\r\n";
    text += "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\ttask_id\tproj_id\trsrc_id\trole_id\tremain_qty\r\n";
    text += "%R\t4000000\t1000000\t1000\t5000\t\t8\r\n";
    text += "%R\t4000001\t1000000\t1000\t\t77\t8\r\n";
    text += "%E\r\n";
    text.into_bytes()
}

fn assignment_ids(bytes: Vec<u8>) -> (Vec<String>, Vec<String>) {
    let (doc, notes) = XerDocument::parse_as_compat_loads(bytes, TextEncoding::Windows1252).expect("the file reads");
    let t = doc.table("TASKRSRC").expect("TASKRSRC");
    let id = t.field("taskrsrc_id").unwrap();
    (t.rows.iter().map(|r| r[id].clone()).collect(), notes)
}

#[test]
fn an_assignment_of_a_resource_the_file_does_not_define_is_not_loaded() {
    let (ids, notes) = assignment_ids(file(false));
    // The role-only row stays for the importer's own checks; the row naming rsrc_id 5000 is dropped.
    assert_eq!(ids, vec!["4000001".to_owned()]);
    assert!(notes.iter().any(|n| n.starts_with("1 TASKRSRC row(s) not loaded")), "{notes:?}");
}

#[test]
fn a_file_with_resource_rows_keeps_its_assignments() {
    let (ids, notes) = assignment_ids(file(true));
    assert_eq!(ids, vec!["4000000".to_owned(), "4000001".to_owned()]);
    assert!(!notes.iter().any(|n| n.contains("TASKRSRC row(s) not loaded")), "{notes:?}");
}
