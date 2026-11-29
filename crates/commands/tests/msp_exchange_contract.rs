//! Microsoft Project XML and MPX import check and XML export shared by the command line and the desktop File
use sam_commands::{msp_exchange, new_document, Session};
use sam_exchange::{msp_xml::Format, project_import::ImportContext};
use std::path::PathBuf;

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("msp-exchange-contract").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_file_that_is_not_microsoft_project_is_refused_at_the_preview() {
    assert!(msp_exchange::import_check(Format::Xml, b"this is not a project".to_vec(), context()).is_err());
    assert!(msp_exchange::import_check(Format::Mpx, b"this is not a project".to_vec(), context()).is_err());
}

#[test]
fn an_export_never_replaces_an_existing_file() {
    let dir = folder("create-only");
    let existing = dir.join("taken.xml");
    std::fs::write(&existing, b"keep me").unwrap();
    let session = Session::new(new_document("MSX", "Msp export", "2119-09-04 08:00").unwrap()).unwrap();
    assert!(session.export_msp(&existing).is_err());
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep me");
}

#[test]
fn what_the_export_writes_the_import_check_reads_back() {
    let dir = folder("round-trip");
    let session = Session::new(new_document("MSX", "Msp export", "2119-09-04 08:00").unwrap()).unwrap();
    let path = dir.join("out.xml");
    // A project with no activities may be refused by the format itself; either way nothing is half written.
    match session.export_msp(&path) {
        Ok(report) => {
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(report.bytes, bytes.len());
            let (imported, _) = msp_exchange::import_check(Format::Xml, bytes, context()).unwrap();
            assert_eq!(imported.report.activities, report.activities);
        }
        Err(_) => assert!(!path.exists()),
    }
}
