//! XER export defaults to the version the project came from: a project read from a 15.2 release or 8.1 file
//! is offered that version first and writes it back in the standard layout for it (dated role limits in ROLELIMIT); one read from
//! a 25.12 file, or any project written by SAM, defaults to "25.12 or later"; any other version can be chosen and
//! converts from the retained file's own layout.
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::{TextEncoding, xer_version};
use sam_storage::Workspace;
use std::path::PathBuf;

fn context() -> sam_exchange::project_import::ImportContext {
    serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap()
}

fn open(tag: &str, fixture: &str) -> (PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("sam-xer-default-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = std::fs::read(
        [env!("CARGO_MANIFEST_DIR"), "..", "exchange", "tests", "fixtures", "xer-versions", "xv-roles2", fixture]
.iter()
.collect::<PathBuf>(),
)
.unwrap();
    let file = dir.join("input.xer");
    std::fs::write(&file, bytes).unwrap();
    let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context()).unwrap();
    let mut store = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut store, previews.iter().map(|p| p.document.clone()).collect()).unwrap();
    let id = previews[0].document.input.project.id.clone();
    let session = Session::open(&store, &id).unwrap();
    (dir, session)
}

fn export(session: &Session, dir: &PathBuf, name: &str, version: Option<&str>) -> String {
    let path = dir.join(name);
    let date = "2026-11-22";
    let preview = match version {
        Some(v) => session.preview_xer_export_version(&path, date, "USD", None, Mode::Inputs, v).unwrap(),
        None => session.preview_xer_export(&path, date, "USD", None, Mode::Inputs).unwrap(),
    };
    match version {
        Some(v) => session.commit_xer_export_version(&path, date, "USD", None, Mode::Inputs, v, &preview.approval_sha256).unwrap(),
        None => session.commit_xer_export(&path, date, "USD", None, Mode::Inputs, &preview.approval_sha256).unwrap(),
    };
    String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned()
}

#[test]
fn a_project_from_a_15_2_file_writes_15_2_by_default_and_can_write_any_other_version() {
    let (dir, session) = open("152", "v152.xer");
    assert_eq!(session.source_release(), Some(sam_domain::compat_version::Release::new(15, 2)));
    assert_eq!(session.default_xer_version(), "15.2");
    let default = export(&session, &dir, "default.xer", None);
    assert!(default.starts_with("ERMHDR\t15.2\t"), "{}", &default[..40]);
    assert!(default.contains("%T\tROLELIMIT"));
    // Chosen: the current layout (dated rates in ROLERATE, no ROLELIMIT, stamp 25.12) and an older one.
    let current = export(&session, &dir, "current.xer", Some(xer_version::DEFAULT));
    assert!(current.starts_with("ERMHDR\t25.12\t"));
    assert!(!current.contains("ROLELIMIT"));
    assert_eq!(current.matches("%R\t10").count() >= 3, true);
    let eight = export(&session, &dir, "eight.xer", Some("8.1"));
    assert!(eight.starts_with("ERMHDR\t8.1\t"));
    assert_eq!(eight.matches("%T\tROLELIMIT").count(), 1, "ROLELIMIT is written once");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_project_from_a_25_12_file_defaults_to_the_current_layout() {
    let (dir, session) = open("2512", "v2512.xer");
    assert_eq!(session.source_release(), Some(sam_domain::compat_version::P25_12));
    assert_eq!(session.default_xer_version(), xer_version::DEFAULT);
    let default = export(&session, &dir, "default.xer", None);
    assert!(default.starts_with("ERMHDR\t25.12\t"));
    assert!(!default.contains("ROLELIMIT"));
    let _ = std::fs::remove_dir_all(dir);
}
