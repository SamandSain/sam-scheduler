//! Microsoft Project files on a SAM project (EXCHANGE-005 XML, EXCHANGE-006 MPX): preview and
//! import of.mpp, MSPDI XML or MPX, and export of.mpp or MSPDI XML (as the new file is named), on the same Session routes for SQLite and,
//! through `lan export-msp`, the shared server's projects. MPX is read only.
use sam_commands::Session;
use sam_exchange::{msp_xml, project_import::ImportContext};
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler workspace preview-msp xml|mpp|mpx FILE CONTEXT.json\n  sam-scheduler workspace import-msp xml DB FILE CONTEXT.json [APPROVAL_CODE]\n  sam-scheduler workspace import-msp mpp DB FILE CONTEXT.json [APPROVAL_CODE]\n  sam-scheduler workspace import-msp mpx DB FILE CONTEXT.json [APPROVAL_CODE]\n  sam-scheduler workspace export-msp DB ID NEW_FILE(.mpp or .xml)\n  sam-scheduler workspace export-mpx DB ID NEW_MPX [--resources-only]\n  sam-scheduler lan export-msp ORIGIN PROJECT_ID NEW_FILE(.mpp or .xml)\n  sam-scheduler lan export-mpx ORIGIN PROJECT_ID NEW_MPX [--resources-only]\nMicrosoft Project files, .mpp, XML and MPX, import and export: one project with its resources and assignments; anything else is refused. Outputs create-only.";

fn checked(format: &str, file: &str, context: &str) -> Result<(msp_xml::MspPreview, Session), String> {
    let format = msp_xml::Format::parse(format)?;
    let context: ImportContext = sam_compare::read_json(Path::new(context))?;
    sam_commands::msp_exchange::import_check(format, sam_compare::read_bounded(Path::new(file))?, context)
}

/// Write the project for Microsoft Project to a new file,.mpp or XML as it is named. Shared by SQLite and the client.
pub fn export_session(session: &Session, path: &Path) -> Result<(), String> {
    super::print_json(&session.export_msp(path)?)
}

/// True when the stored project came from a Microsoft Project file (false when it cannot be opened).
pub fn came_from_msp(db: &str, id: &str) -> bool {
    Workspace::open_read_only(Path::new(db))
.ok()
.and_then(|store| Session::open(&store, id).ok())
.is_some_and(|session| session.document().source_xer.as_ref().is_some_and(|s| matches!(msp_xml::origin(s), Ok(Some(_)))))
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["workspace", "preview-msp", format, file, context] => {
            let (imported, session) = checked(format, file, context)?;
            let approval = sam_commands::msp_exchange::approval(&imported, &session)?;
            super::print_json(&serde_json::json!({"import": imported.report, "preview_sha256": approval}))?;
        }
        ["workspace", "import-msp", format @ ("xml" | "mpp" | "mpx"), db, file, context, approved] => {
            super::direct_review::check_shape(approved)?;
            let (imported, mut session) = checked(format, file, context)?;
            if sam_commands::msp_exchange::approval(&imported, &session)? != *approved {
                return Err(format!("Microsoft Project {} import changed. Review the current Preview. Nothing was saved.", match *format { "mpx" => "MPX", "mpp" => ".mpp", _ => "XML" }));
            }
            super::direct_review::require_new_project(db, &session.document().input.project.id)?;
            let mut store = Workspace::open(Path::new(db))?;
            let revision = session.save(&mut store)?;
            super::print_json(&serde_json::json!({"revision": revision, "import": imported.report}))?;
        }
        // The first run of the import is its Preview, as for every other import: it shows what would be added and the code, and
        // saves nothing.
        ["workspace", "import-msp", format, db, file, context] => {
            let (imported, session) = checked(format, file, context)?;
            super::direct_review::require_new_project(db, &session.document().input.project.id)?;
            let approval = sam_commands::msp_exchange::approval(&imported, &session)?;
            super::print_json(&serde_json::json!({
                "import": imported.report, "preview_sha256": approval, "saved": false,
                "next": format!("Nothing was saved. To save exactly this, run the same command again with --approve {approval} added at the end."),
            }))?;
        }
        ["workspace", "export-msp", db, id, file] => {
            let store = Workspace::open(Path::new(db))?;
            export_session(&Session::open(&store, id)?, Path::new(file))?;
        }
        ["workspace", "export-mpx", db, id, file, rest @ ..] => {
            let resources_only = matches!(rest, ["--resources-only"]);
            if !rest.is_empty() && !resources_only {
                return Err(format!("Incorrect Microsoft Project exchange command arguments.\n{HELP}"));
            }
            let store = Workspace::open(Path::new(db))?;
            super::print_json(&Session::open(&store, id)?.export_mpx(Path::new(file), resources_only)?)?;
        }
        _ => return Err(format!("Incorrect Microsoft Project exchange command arguments.\n{HELP}")),
    }
    Ok(0)
}

/// MPX export from a shared project (EXCHANGE-006): the same Session export; the client writes the file.
pub fn run_lan_mpx(args: &[&str]) -> Result<(), String> {
    let (origin, id, file, resources_only) = match args {
        [origin, id, file] => (origin, id, file, false),
        [origin, id, file, "--resources-only"] => (origin, id, file, true),
        _ => return Err("Use:\n  lan export-mpx ORIGIN PROJECT_ID NEW_MPX [--resources-only]".into()),
    };
    let opened = sam_lan_client::Client::from_env(origin)?.open(id).map_err(|e| e.to_string())?.project;
    let session = Session::from_persisted_state(opened.state, opened.revision)?;
    super::print_json(&session.export_mpx(Path::new(file), resources_only)?)
}

/// Microsoft Project export from a shared project: the same Session export; the client writes the file.
pub fn run_lan(args: &[&str]) -> Result<(), String> {
    let [origin, id, file] = args else { return Err(format!("Use:\n  lan export-msp ORIGIN PROJECT_ID NEW_FILE(.mpp or .xml)")) };
    let opened = sam_lan_client::Client::from_env(origin)?.open(id).map_err(|e| e.to_string())?.project;
    let session = Session::from_persisted_state(opened.state, opened.revision)?;
    export_session(&session, Path::new(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mspdi_commit_requires_the_approved_file_and_leaves_an_existing_project_unchanged() {
        let dir = std::env::temp_dir().join(format!("sam-mspdi-review-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("project.xml");
        let context_file = dir.join("context.json");
        let db = dir.join("workspace.db");
        let mut xml = String::from("<Project xmlns=\"http://schemas.microsoft.com/project\"><Name>Rates</Name><StartDate>2026-11-02T08:00:00</StartDate><CalendarUID>1</CalendarUID><Calendars><Calendar><UID>1</UID><Name>Standard</Name><IsBaseCalendar>1</IsBaseCalendar><WeekDays>");
        for day in 1..=7 {
            xml.push_str(&format!("<WeekDay><DayType>{day}</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>08:00:00</FromTime><ToTime>16:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>"));
        }
        xml.push_str("</WeekDays></Calendar></Calendars><Tasks><Task><UID>1</UID><ID>1</ID><Name>Dig</Name><Duration>PT8H0M0S</Duration></Task></Tasks></Project>");
        std::fs::write(&source, &xml).unwrap();
        std::fs::write(&context_file, r#"{"automatic_scheduling":false,"level_during_scheduling":false,"recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":false}"#).unwrap();
        let source_arg = source.to_str().unwrap();
        let context_arg = context_file.to_str().unwrap();
        let db_arg = db.to_str().unwrap();
        let (preview, session) = checked("xml", source_arg, context_arg).unwrap();
        let approved = sam_commands::msp_exchange::approval(&preview, &session).unwrap();
        // Imports save into an existing workspace (Workspace::open never creates a file).
        Workspace::create(&db).unwrap();
        let execute = || run(&["workspace", "import-msp", "xml", db_arg, source_arg, context_arg, &approved]);
        std::fs::write(&source, xml.replace("Dig", "Changed")).unwrap();
        assert!(execute().unwrap_err().contains("changed"));
        assert!(Workspace::open_read_only(&db).unwrap().list().unwrap().is_empty(), "a refused import saves no project");
        std::fs::write(&source, xml).unwrap();
        execute().unwrap();
        assert!(execute().is_err());
        let store = Workspace::open_read_only(&db).unwrap();
        let saved = Session::open(&store, &preview.report.project_id).unwrap();
        assert_eq!(saved.revision(), 1);
        assert_eq!(saved.document().activity_names["1"], "Dig");
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// nothing for writing, so a missing file stops it and no workspace is created.
    #[test]
    fn an_mpx_import_without_its_code_is_a_preview_and_saves_nothing() {
        let error = run(&["workspace", "import-msp", "mpx", "missing-workspace.db", "missing.mpx", "missing.json"]).unwrap_err();
        assert!(!error.is_empty(), "{error}");
        assert!(!std::path::Path::new("missing-workspace.db").exists());
    }
}
