//! IPMDAR Schedule Performance Dataset (EXCHANGE-008 part 1): export of a saved project, local or
//! on the shared server, and a checker for any such file. See the project documentation. Outputs are create-only.
use sam_commands::Session;
use sam_exchange::ipmdar::{self, Metadata, Units};
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler workspace export-ipmdar-spd DB ID days|hours NEW_ZIP [METADATA.json]\n  sam-scheduler lan export-ipmdar-spd ORIGIN PROJECT_ID days|hours NEW_ZIP [METADATA.json]\n  sam-scheduler workspace export-ipmdar-cpd DB ID NEW_ZIP [METADATA.json]\n  sam-scheduler lan export-ipmdar-cpd ORIGIN PROJECT_ID NEW_ZIP [METADATA.json]\n  sam-scheduler ipmdar-check FILE\nIPMDAR Schedule Performance Dataset 1.0 (a ZIP of JSON tables), built to the published IPMDAR file format specification from the project's saved schedule and project baseline; SAM's own build, no compatibility claimed. The Contract Performance Dataset 1.0 is built from the saved performance inputs (earned value), the baseline's planned value and the budget-rate estimate at completion. ipmdar-check validates any such file of either kind. See the project documentation. Outputs create-only.";

fn metadata(file: Option<&&str>) -> Result<Metadata, String> {
    match file {
        Some(path) => Metadata::from_json(&sam_compare::read_bounded(Path::new(path))?),
        None => Ok(Metadata::default()),
    }
}

/// The same export from a session opened from SQLite or from the shared server.
pub fn export_session(session: &Session, units: &str, file: &str, metadata_file: Option<&&str>) -> Result<(), String> {
    let report = session.export_ipmdar_spd(Path::new(file), Units::parse(units)?, &metadata(metadata_file)?)?;
    super::print_json(&report)
}

/// The Contract Performance Dataset from a session opened from SQLite or from the shared server.
pub fn export_cpd_session(session: &Session, file: &str, metadata_file: Option<&&str>, obs: Option<&sam_domain::obs::Directory>) -> Result<(), String> {
    let report = session.export_ipmdar_cpd_with_obs(Path::new(file), &metadata(metadata_file)?, obs)?;
    super::print_json(&report)
}

/// `lan export-ipmdar-cpd`: the client writes the file; the server is not asked to.
pub fn run_lan_cpd(args: &[&str]) -> Result<(), String> {
    let (origin, id, file, meta) = match args {
        [origin, id, file] => (origin, id, file, None),
        [origin, id, file, meta] => (origin, id, file, Some(meta)),
        _ => return Err(format!("Use:\n{HELP}")),
    };
    let client = Client::from_env(origin)?;
    let opened = client.open(id).map_err(|e| e.to_string())?.project;
    let session = Session::from_persisted_state(opened.state, opened.revision)?;
    // The server's OBS gives control accounts their responsible managers (STRUCTURE-004); without it, the placeholder.
    let obs = client.obs().ok();
    export_cpd_session(&session, file, meta, obs.as_ref())
}

/// `lan export-ipmdar-spd`: the client writes the file; the server is not asked to.
pub fn run_lan(args: &[&str]) -> Result<(), String> {
    let (origin, id, units, file, meta) = match args {
        [origin, id, units, file] => (origin, id, units, file, None),
        [origin, id, units, file, meta] => (origin, id, units, file, Some(meta)),
        _ => return Err(format!("Use:\n{HELP}")),
    };
    let opened = Client::from_env(origin)?.open(id).map_err(|e| e.to_string())?.project;
    let session = Session::from_persisted_state(opened.state, opened.revision)?;
    export_session(&session, units, file, meta)
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["workspace", "export-ipmdar-spd", db, id, units, file, rest @ ..] if rest.len() <= 1 => {
            let store = Workspace::open(Path::new(db))?;
            export_session(&Session::open(&store, id)?, units, file, rest.first())?;
        }
        ["workspace", "export-ipmdar-cpd", db, id, file, rest @ ..] if rest.len() <= 1 => {
            let store = Workspace::open(Path::new(db))?;
            export_cpd_session(&Session::open(&store, id)?, file, rest.first(), store.obs().ok().as_ref())?;
        }
        ["ipmdar-check", file] => {
            super::print_json(&ipmdar::validate(&sam_compare::read_bounded(Path::new(file))?)?)?;
        }
        _ => return Err(format!("Incorrect IPMDAR command arguments.\n{HELP}")),
    }
    Ok(0)
}
