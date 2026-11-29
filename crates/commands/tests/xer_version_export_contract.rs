//! XER export in the standard older versions through the reviewed Preview and Commit route: the default entry is the
//! export SAM always wrote (same file, same approval), an older version writes the standard file for it, and an approval is
//! only good for the version it was given for. The conversion itself is checked against the standard files in
//! crates/exchange/tests/xer_version_contract.rs.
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

fn open() -> (PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("sam-xer-version-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The 25.12 release's own export of a project whose role has three dated rates (evidence xv-roles2).
    let bytes = std::fs::read(
        [env!("CARGO_MANIFEST_DIR"), "..", "exchange", "tests", "fixtures", "xer-versions", "xv-roles2", "v2512.xer"]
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

#[test]
fn default_version_keeps_the_old_export_and_approval_and_older_versions_follow_compat() {
    let (dir, session) = open();
    let date = "2026-11-22";
    let old = session.preview_xer_export(&dir.join("a.xer"), date, "USD", None, Mode::Inputs).unwrap();
    let same = session
.preview_xer_export_version(&dir.join("a.xer"), date, "USD", None, Mode::Inputs, xer_version::DEFAULT)
.unwrap();
    assert_eq!(old.approval_sha256, same.approval_sha256);
    assert_eq!(old.report.sha256, same.report.sha256);

    let older = session
.preview_xer_export_version(&dir.join("b.xer"), date, "USD", None, Mode::Inputs, "8.1")
.unwrap();
    assert_ne!(older.approval_sha256, old.approval_sha256);
    assert_eq!(older.report.target_version, "8.1");
    // An approval given for 8.1 is not good for 15.2 or for the default.
    assert!(session
.commit_xer_export_version(&dir.join("b.xer"), date, "USD", None, Mode::Inputs, "15.2", &older.approval_sha256)
.is_err());
    assert!(session
.commit_xer_export(&dir.join("b.xer"), date, "USD", None, Mode::Inputs, &older.approval_sha256)
.is_err());
    session
.commit_xer_export_version(&dir.join("b.xer"), date, "USD", None, Mode::Inputs, "8.1", &older.approval_sha256)
.unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(dir.join("b.xer")).unwrap()).into_owned();
    assert!(text.starts_with("ERMHDR\t8.1\t"), "{}", &text[..40]);
    assert!(text.contains("%T\tROLELIMIT"), "dated role rates go to ROLELIMIT");

    assert!(session
.preview_xer_export_version(&dir.join("c.xer"), date, "USD", None, Mode::Inputs, "22.12 or later")
.is_err());
    let _ = std::fs::remove_dir_all(dir);
}
