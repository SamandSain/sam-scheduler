//! SDEF files on a SAM project (EXCHANGE-009): preview and import of an SDEF file, and SDEF
//! export, on the same Session routes for SQLite and, through `lan export-sdef`, the shared
//! server's projects. One project; SAM's own reading of the layout, not run through the standard utilities.
use sam_commands::Session;
use sam_exchange::{msp_xml, project_import::ImportContext};
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler workspace preview-sdef FILE CONTEXT.json\n  sam-scheduler workspace import-sdef DB FILE CONTEXT.json\n  sam-scheduler workspace export-sdef DB ID NEW_SDEF\n  sam-scheduler lan export-sdef ORIGIN PROJECT_ID NEW_SDEF\nSDEF (Standard Data Exchange Format), one project, no resources; anything SDEF cannot carry is refused. Outputs create-only. See the project documentation.";

fn checked(file: &str, context: &str) -> Result<(msp_xml::MspPreview, Session), String> {
    let context: ImportContext = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(context))?)?;
    sam_commands::sdef_exchange::import_check(sam_compare::read_bounded(Path::new(file))?, context)
}

/// Write the project as an SDEF file to a new path. Shared by SQLite and the client.
pub fn export_session(session: &Session, path: &Path) -> Result<(), String> {
    super::print_json(&session.export_sdef(path)?)
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["workspace", "preview-sdef", file, context] => super::print_json(&checked(file, context)?.0.report)?,
        ["workspace", "import-sdef", db, file, context] => {
            let (imported, mut session) = checked(file, context)?;
            let mut store = Workspace::open(Path::new(db))?;
            let revision = session.save(&mut store)?;
            super::print_json(&serde_json::json!({"revision": revision, "import": imported.report}))?;
        }
        ["workspace", "export-sdef", db, id, file] => {
            let store = Workspace::open(Path::new(db))?;
            export_session(&Session::open(&store, id)?, Path::new(file))?;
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
