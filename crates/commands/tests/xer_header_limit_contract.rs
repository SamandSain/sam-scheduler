//! A run behaving as the 22.12 release writes an XER header that 22.12 release accepts. The 22.12 release refuses a file whose header
//! version is newer than itself ("A version 25.12 XER file cannot be imported."), so a project that came from a 25.12 file
//! and is exported under the 22.12 profile carries "22.12" in its header; under 25.12 or with no override it keeps 25.12.
//! One test, because the release is set for the whole process.
use sam_commands::{Session, xer_export::Mode};
use sam_domain::compat_version::{P22_12, P25_12, set_release_override};
use sam_exchange::TextEncoding;
use sam_storage::Workspace;
use std::path::PathBuf;

fn export_header(tag: &str) -> String {
    let dir = std::env::temp_dir().join(format!("sam-header-limit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = std::fs::read(
        [env!("CARGO_MANIFEST_DIR"), "..", "exchange", "tests", "fixtures", "xer-versions", "xv-roles2", "v2512.xer"]
.iter()
.collect::<PathBuf>(),
)
.unwrap();
    let file = dir.join("input.xer");
    std::fs::write(&file, bytes).unwrap();
    let context: sam_exchange::project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap();
    let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context).unwrap();
    let mut store = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut store, previews.iter().map(|p| p.document.clone()).collect()).unwrap();
    let id = previews[0].document.input.project.id.clone();
    let session = Session::open(&store, &id).unwrap();
    let out = dir.join("out.xer");
    let preview = session.preview_xer_export(&out, "2026-11-22", "USD", None, Mode::Inputs).unwrap();
    session.commit_xer_export(&out, "2026-11-22", "USD", None, Mode::Inputs, &preview.approval_sha256).unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    text.lines().next().unwrap().split('\t').nth(1).unwrap().to_owned()
}

#[test]
fn the_header_never_names_a_release_newer_than_the_one_the_run_behaves_as() {
    set_release_override(Some(P22_12));
    let old = export_header("old");
    set_release_override(Some(P25_12));
    let new = export_header("new");
    set_release_override(None);
    let plain = export_header("plain");
    assert_eq!(old, "22.12", "a 25.12 file exported for 22.12 carries a 22.12 header");
    assert_eq!(new, "25.12");
    assert_eq!(plain, "25.12", "no override: the project's own header");
}
