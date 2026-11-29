//! UN/CEFACT project schedule and cost report (EXCHANGE-010): export of a saved project, local or on the
//! shared server, and a checker for any such file. Export only. See the project documentation. Outputs are create-only.
use sam_commands::{Session, uncefact_exchange::now_stamp};
use sam_exchange::uncefact::{self, Template};
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler workspace export-uncefact DB ID NEW_XML [TEMPLATE.json]\n  sam-scheduler lan export-uncefact ORIGIN PROJECT_ID NEW_XML [TEMPLATE.json]\n  sam-scheduler uncefact-check FILE\nUN/CEFACT CostScheduleReportDocument XML, built to SAM's own specification from the 22 UN/CEFACT export data map, from the project's saved schedule and project baseline; export only, no import, no compatibility claimed. The optional template JSON supplies the fields the data map leaves \"to be entered in the template\". CreationDateTime is the time of the export (UTC). uncefact-check validates any such file. See the project documentation. Outputs create-only.";

fn template(file: Option<&&str>) -> Result<Template, String> {
    match file {
        Some(path) => Template::from_json(&sam_compare::read_bounded(Path::new(path))?),
        None => Ok(Template::default()),
    }
}

/// The same export from a session opened from SQLite or from the shared server.
pub fn export_session(session: &Session, file: &str, template_file: Option<&&str>) -> Result<(), String> {
    let report = session.export_uncefact(Path::new(file), &template(template_file)?, &now_stamp()?)?;
    super::print_json(&report)
}

/// `lan export-uncefact`: the client writes the file; the server is not asked to.
pub fn run_lan(args: &[&str]) -> Result<(), String> {
    let (origin, id, file, tpl) = match args {
        [origin, id, file] => (origin, id, file, None),
        [origin, id, file, tpl] => (origin, id, file, Some(tpl)),
        _ => return Err(format!("Use:\n{HELP}")),
    };
    let opened = Client::from_env(origin)?.open(id).map_err(|e| e.to_string())?.project;
    let session = Session::from_persisted_state(opened.state, opened.revision)?;
    export_session(&session, file, tpl)
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["workspace", "export-uncefact", db, id, file, rest @ ..] if rest.len() <= 1 => {
            let store = Workspace::open(Path::new(db))?;
            export_session(&Session::open(&store, id)?, file, rest.first())?;
        }
        ["uncefact-check", file] => {
            super::print_json(&uncefact::validate(&sam_compare::read_bounded(Path::new(file))?)?)?;
        }
        _ => return Err(format!("Incorrect UN/CEFACT command arguments.\n{HELP}")),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_arguments_are_refused_before_anything_is_opened() {
        assert!(run(&["uncefact-check"]).is_err());
        assert!(run(&["workspace", "export-uncefact", "db"]).is_err());
        assert!(run_lan(&["origin"]).is_err());
    }
}
