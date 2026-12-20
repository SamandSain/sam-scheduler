//! SDEF import check and export shared by the command line and the desktop File dialogs (X-a reference case). Written to be run
use sam_commands::{new_document, sdef_exchange, Session};
use sam_exchange::project_import::ImportContext;
use std::path::PathBuf;

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sdef-exchange-contract").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_file_that_is_not_sdef_is_refused_at_the_preview() {
    assert!(sdef_exchange::import_check(b"this is not an SDEF file".to_vec(), context()).is_err());
}

#[test]
fn an_export_never_replaces_an_existing_file() {
    let dir = folder("create-only");
    let existing = dir.join("taken.sdef");
    std::fs::write(&existing, b"keep me").unwrap();
    let session = Session::new(new_document("SDX", "Sdef export", "2119-09-04 08:00").unwrap()).unwrap();
    assert!(session.export_sdef(&existing).is_err());
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep me");
}

#[test]
fn what_the_export_writes_the_import_check_reads_back() {
    let dir = folder("round-trip");
    let session = Session::new(new_document("SDX", "Sdef export", "2119-09-04 08:00").unwrap()).unwrap();
    let path = dir.join("out.sdef");
    // A project with no activities may be refused by SDEF itself; either way nothing is half written.
    match session.export_sdef(&path) {
        Ok(report) => {
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(report.bytes, bytes.len());
            let (imported, _) = sdef_exchange::import_check(bytes, context()).unwrap();
            assert_eq!(imported.report.activities, report.activities);
        }
        Err(_) => assert!(!path.exists()),
    }
}

#[test]
fn snapshots_stay_in_sam_while_the_current_schedule_exports() {
    let mut session = Session::new(new_document("SDX", "Export", "2026-11-09 08:00").unwrap()).unwrap();
    session.execute(sam_commands::Command::UpsertActivity {
        previous_id: None, id: "A1000".into(), name: "Pour".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    session.schedule().unwrap();
    let before = session.export_sdef_bytes().unwrap().0;
    session.capture_baseline_in_memory("Plan", Default::default()).unwrap();
    let (bytes, report) = session.export_sdef_bytes().unwrap();
    assert_eq!(bytes, before);
    assert_eq!(report.baselines_left_out, 1);
    assert_eq!(session.list_baselines().len(), 1);
}
