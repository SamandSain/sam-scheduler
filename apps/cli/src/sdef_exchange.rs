//! SDEF files on a SAM project (EXCHANGE-009): preview and import of an SDEF file, and SDEF
//! export, on the same Session routes for SQLite and, through `lan export-sdef`, the shared
//! server's projects. One project; SAM's own reading of the layout, not run through the standard utilities.
use sam_commands::Session;
use sam_exchange::{msp_xml, project_import::ImportContext};
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler workspace preview-sdef FILE CONTEXT.json\n  sam-scheduler workspace import-sdef DB FILE CONTEXT.json [APPROVAL_CODE]\n  sam-scheduler workspace export-sdef DB ID NEW_SDEF\n  sam-scheduler lan export-sdef ORIGIN PROJECT_ID NEW_SDEF\nSDEF (Standard Data Exchange Format), one current schedule with its costs, early and late dates, float and its standard activity codes (schedule the project first; an import takes no resources). Baselines stay in SAM. Unsupported schedule data stops the export; what SDEF has no place for is counted in the report. Outputs create-only. See the project documentation.";

fn checked(file: &str, context: &str) -> Result<(msp_xml::MspPreview, Session), String> {
    let context: ImportContext = sam_compare::read_json(Path::new(context))?;
    sam_commands::sdef_exchange::import_check(sam_compare::read_bounded(Path::new(file))?, context)
}

/// Write the project as an SDEF file to a new path. Shared by SQLite and the client.
pub fn export_session(session: &Session, path: &Path) -> Result<(), String> {
    super::print_json(&session.export_sdef(path)?)
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["workspace", "preview-sdef", file, context] => {
            let (imported, session) = checked(file, context)?;
            let approval = sam_commands::msp_exchange::approval(&imported, &session)?;
            super::print_json(&serde_json::json!({"import": imported.report, "preview_sha256": approval}))?;
        }
        ["workspace", "import-sdef", db, file, context, approved] => {
            super::direct_review::check_shape(approved)?;
            let (imported, mut session) = checked(file, context)?;
            if sam_commands::msp_exchange::approval(&imported, &session)? != *approved {
                return Err("SDEF import changed. Review the current Preview. Nothing was saved.".into());
            }
            super::direct_review::require_new_project(db, &session.document().input.project.id)?;
            let mut store = Workspace::open(Path::new(db))?;
            let revision = session.save(&mut store)?;
            super::print_json(&serde_json::json!({"revision": revision, "import": imported.report}))?;
        }
        ["workspace", "export-sdef", db, id, file] => {
            let store = Workspace::open(Path::new(db))?;
            export_session(&Session::open(&store, id)?, Path::new(file))?;
        }
        ["workspace", "import-sdef", db, file, context] => {
            let (imported, session) = checked(file, context)?;
            super::direct_review::require_new_project(db, &session.document().input.project.id)?;
            let approval = sam_commands::msp_exchange::approval(&imported, &session)?;
            super::print_json(&serde_json::json!({
                "import": imported.report, "preview_sha256": approval, "saved": false,
                "next": format!("Nothing was saved. To save exactly this, run the same command again with --approve {approval} added at the end."),
            }))?;
        }
        _ => return Err(format!("Incorrect SDEF exchange command arguments.\n{HELP}")),
    }
    Ok(0)
}

/// SDEF export from a shared project: the same Session export; the client writes the file.
pub fn run_lan(args: &[&str]) -> Result<(), String> {
    let [origin, id, file] = args else { return Err("Use:\n  lan export-sdef ORIGIN PROJECT_ID NEW_SDEF".to_owned()) };
    let opened = sam_lan_client::Client::from_env(origin)?.open(id).map_err(|e| e.to_string())?.project;
    let session = Session::from_persisted_state(opened.state, opened.revision)?;
    export_session(&session, Path::new(file))
}
