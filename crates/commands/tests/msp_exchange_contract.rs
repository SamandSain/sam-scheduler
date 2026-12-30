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

/// Microsoft Project shows a file's dates the moment it is open. A project from there that schedules automatically has dates at once,
/// with nothing to undo; one that does not is left as it is, and so is a project that came from somewhere else.
#[test]
fn a_project_from_microsoft_project_opens_with_its_dates() {
    use sam_commands::Command;
    let mut made = Session::new(new_document("MSD", "Msp dates", "2119-09-04 08:00").unwrap()).unwrap();
    for id in ["1", "2"] {
        made.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    made.execute(Command::Link { predecessor: "1".into(), successor: "2".into() }).unwrap();
    let path = folder("first-dates").join("out.xml");
    made.export_msp(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let open = |automatic| {
        let context = ImportContext { automatic_scheduling: automatic, ..context() };
        let mut session = msp_exchange::import_check(Format::Xml, bytes.clone(), context).unwrap().1;
        msp_exchange::first_dates(&mut session);
        session
    };
    let there = open(true);
    let finish = there.scheduled_finish().expect("dates at once").to_owned();
    assert!(finish.starts_with("2119-09-05"), "{finish}");
    assert!(!there.can_undo());
    assert!(open(false).state().calculation.is_none());
    made.execute(Command::Settings { settings: { let mut s = made.document().settings.clone(); s.automatic_scheduling = true; s } }).ok();
    msp_exchange::first_dates(&mut made);
    assert!(made.state().calculation.is_none(), "a project made in SAM is not touched");
}

/// File > Export, Send Project and Save to SAM Cloud ask nobody for a date and a currency where a project came in from a file. One from
/// Microsoft Project is written as a new XER, which has both: it was refused ("Export date must be YYYY-MM-DD") until 29 Dec 2026.
#[test]
fn a_project_from_microsoft_project_goes_out_as_an_xer_without_a_date_being_asked_for() {
    use sam_commands::{Command, xer_export::Mode};
    let mut made = Session::new(new_document("MSD", "Msp dates", "2119-09-04 08:00").unwrap()).unwrap();
    for id in ["1", "2"] {
        made.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    made.execute(Command::Link { predecessor: "1".into(), successor: "2".into() }).unwrap();
    let dir = folder("out-as-xer");
    made.export_msp(&dir.join("out.xml")).unwrap();
    let mut session = msp_exchange::import_check(Format::Xml, std::fs::read(dir.join("out.xml")).unwrap(), context()).unwrap().1;
    let version = session.default_xer_version();
    let path = dir.join("out.xer");
    let out = |session: &Session, mode| {
        let preview = session.preview_xer_export_version(&path, "", "", None, mode, version).unwrap();
        String::from_utf8(session.commit_xer_export_version_bytes(&path, "", "", None, mode, version, &preview.approval_sha256).unwrap().1).unwrap()
    };
    assert_eq!(out(&session, Mode::Inputs).lines().filter(|l| l.contains("Task ")).count(), 2);
    session.schedule().unwrap();
    let xer = out(&session, Mode::Calculated);
    assert!(xer.contains("2119-09-05") && xer.contains("%T\tTASKPRED"), "{xer}");
    assert!(sam_commands::send_project::build(&session, "", None, None, true).unwrap().attachment_bytes > 1000);
    // Every other way out takes it as well.
    for (way, out) in [
        ("XML", session.export_xml_bytes().map(|x| x.bytes.len())),
        ("MPP", session.export_mpp_bytes().map(|x| x.0.len())),
        ("MPX", session.export_mpx_bytes(false).map(|x| x.0.len())),
        ("Excel", session.export_xlsx_bytes("2119-09-04", "USD").map(|x| x.0.len())),
        ("SAM project", sam_commands::schd::pack(&session, None, "0.0.0").map(|x| x.0.len())),
        ("CSV", session.export_csv_bytes().map(|x| x.len())),
    ] {
        assert!(out.as_ref().is_ok_and(|n| *n > 100), "{way}: {out:?}");
    }
    // A date and a currency somebody gives are still checked.
    assert!(session.preview_xer_export_version(&path, "tomorrow", "USD", None, Mode::Inputs, version).unwrap_err().to_string().contains("YYYY-MM-DD"));
}
