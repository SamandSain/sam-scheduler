//! XLSX exchange (EXCHANGE-007 part 1): a project's XER tables as an Excel workbook, on the same
//! Session routes for SQLite and, through `lan export-xlsx`, the shared server's projects.
//! See the project documentation. Outputs are create-only.
use sam_commands::{Session, xlsx_exchange as project};
use sam_exchange::{project_import::ImportContext, xlsx, xlsx_compat, xlsx_template};
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler workspace preview-xlsx FILE CONTEXT.json [template T]\n  sam-scheduler workspace preview-xlsx-import DB FILE CONTEXT.json [template T]\n  sam-scheduler workspace import-xlsx DB FILE CONTEXT.json APPROVED_SHA256 [template T]\n  sam-scheduler workspace export-xlsx DB ID EXPORT_DATE CURRENCY NEW_XLSX [subjects | template T]\n  sam-scheduler lan export-xlsx ORIGIN PROJECT_ID EXPORT_DATE CURRENCY NEW_XLSX [subjects | template T]\n  sam-scheduler xer-to-xlsx XER NEW_XLSX [subjects | template T]\n  sam-scheduler xlsx-to-xer XLSX NEW_XER [template T]\n  sam-scheduler xlsx-template [NAME]\n  sam-scheduler lan preview-xlsx ORIGIN FILE CONTEXT.json [template T]\n  sam-scheduler lan commit-xlsx ORIGIN FILE CONTEXT.json APPROVED_SHA256 [template T]\n  sam-scheduler workspace|lan export-wbs-xlsx DB_OR_ORIGIN PROJECT NEW_XLSX\n  sam-scheduler workspace|lan preview-wbs-xlsx DB_OR_ORIGIN PROJECT REVISION XLSX\n  sam-scheduler workspace|lan commit-wbs-xlsx DB_OR_ORIGIN PROJECT REVISION XLSX APPROVED_SHA256\nXLSX: with the last word `source` the default template layout (TASK, TASKPRED, PROJCOST, RSRC, TASKRSRC, USERDATA; write-only); otherwise SAM's own layout (one worksheet per XER table, field names in row 1, the XER header on the _SAM sheet), or with the last word `subjects` one worksheet per subject with display column titles; neither is the Excel layout. With `template T` (a SAM template JSON file, or builtin:NAME) only the template's worksheets and columns are written, and the same template reads such a workbook back; `xlsx-template` lists the built-in templates or prints one. A template is SAM's own idea, not a source template file. Import reads the first two layouts without being told. Import runs the ordinary XER import on the XER rebuilt from the workbook. See the project documentation. Outputs create-only.";

/// A template argument: a template file, or `builtin:NAME`.
fn load_template(spec: &str, client: Option<&Client>) -> Result<xlsx_template::Template, String> {
    if spec.starts_with("shared:") || spec.starts_with("personal:") {
        return client.ok_or("Catalog templates require a shared server.")?.excel_template(spec);
    }
    match spec.strip_prefix("builtin:") {
        Some(name) => xlsx_template::builtin(name),
        None => xlsx_template::Template::parse(&sam_compare::read_bounded(Path::new(spec))?),
    }
}

/// The optional words after the fixed arguments of an import: nothing, or `template T`.
fn import_template(extra: &[&str], client: Option<&Client>) -> Result<Option<xlsx_template::Template>, String> {
    match extra {
        [] => Ok(None),
        ["template", spec] => load_template(spec, client).map(Some),
        _ => Err(format!("The only words allowed after the arguments are `template T`.\n{HELP}")),
    }
}

fn preview(file: &str, context: &str, template: Option<&xlsx_template::Template>) -> Result<(Vec<sam_exchange::project_import::Preview>, xlsx::XlsxImportReport), String> {
    let context: ImportContext = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(context))?)?;
    let bytes = sam_compare::read_bounded(Path::new(file))?;
    match template {
        Some(template) => project::preview_workspace_xlsx_template(&bytes, template, context),
        None => project::preview_workspace_xlsx(&bytes, context),
    }
}

/// How an export lays the workbook out.
pub enum Layout {
    Tables,
    Subjects,
    Compat,
    Template(xlsx_template::Template),
}

/// The same export from a session opened from SQLite or from the shared server.
pub fn export_session(session: &Session, date: &str, currency: &str, file: &str, layout: &Layout) -> Result<(), String> {
    if let Some(source) = &session.document().source_xer {
        sam_exchange::xml_import::xer_export_guard(source)?;
    }
    match layout {
        Layout::Subjects => super::print_json(&session.export_xlsx_subjects(Path::new(file), date, currency)?),
        Layout::Compat => super::print_json(&session.export_xlsx_compat(Path::new(file), date, currency)?),
        Layout::Tables => super::print_json(&session.export_xlsx(Path::new(file), date, currency)?),
        Layout::Template(template) => super::print_json(&session.export_xlsx_template(Path::new(file), date, currency, template)?),
    }
}

/// The optional last words: nothing for the tables layout, `subjects`, or `template T`.
fn layout_word(extra: &[&str], client: Option<&Client>) -> Result<Layout, String> {
    match extra {
        [] => Ok(Layout::Tables),
        ["subjects"] => Ok(Layout::Subjects),
        ["source"] => Ok(Layout::Compat),
        ["template", spec] => Ok(Layout::Template(load_template(spec, client)?)),
        _ => Err(format!("The only words allowed after the file are `subjects`, `source` or `template T`.\n{HELP}")),
    }
}

/// `lan export-xlsx`: the client writes the file; the server is not asked to.
pub fn run_lan(args: &[&str]) -> Result<(), String> {
    let [origin, id, date, currency, file, extra @ ..] = args else { return Err(format!("Use:\n{HELP}")) };
    let client = Client::from_env(origin)?;
    let layout = layout_word(extra, Some(&client))?;
    let opened = client.open(id).map_err(|e| e.to_string())?.project;
    let session = Session::from_persisted_state(opened.state, opened.revision)?;
    export_session(&session, date, currency, file, &layout)
}

pub(crate) fn workbook_request(file: &str, context: &str, extra: &[&str], client: Option<&Client>) -> Result<sam_commands::obs_import::FileRequest, String> {
    let context: ImportContext = sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(context))?)?;
    Ok(sam_commands::obs_import::FileRequest {
        source: sam_commands::obs_import::FileSource::Xlsx {
            bytes: sam_compare::read_bounded(Path::new(file))?,
            template: import_template(extra, client)?,
        },
        context,
        expected_revisions: Default::default(), new_copies: Default::default(),
    })
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        [mode @ ("workspace" | "lan"), "export-wbs-xlsx", scope, id, out] => {
            let session = if *mode == "workspace" {
                Session::open(&Workspace::open(Path::new(scope))?, id)?
            } else {
                let project = sam_lan_client::Client::from_env(scope)?.open(id).map_err(|e| e.to_string())?.project;
                Session::from_persisted_state(project.state, project.revision)?
            };
            session.export_wbs_xlsx(Path::new(out))?;
        }
        [mode @ ("workspace" | "lan"), action @ ("preview-wbs-xlsx" | "commit-wbs-xlsx"), scope, id, revision, file, tail @ ..] => {
            let expected_revision = revision.parse().map_err(|_| "Use the target project's numeric revision.")?;
            let request = sam_commands::wbs_xlsx::Request { expected_revision, workbook: sam_compare::read_bounded(Path::new(file))? };
            let approved = match (*action, tail) {
                ("preview-wbs-xlsx", []) => None,
                ("commit-wbs-xlsx", [hash]) => Some(*hash),
                _ => return Err("Preview takes a revision and workbook. Commit also takes the approved SHA256.".into()),
            };
            if *mode == "workspace" {
                let mut store = Workspace::open(Path::new(scope))?;
                super::print_json(&sam_commands::wbs_xlsx::local(&mut store, id, &request, approved)?)?;
            } else {
                let client = sam_lan_client::Client::from_env(scope)?;
                if let Some(hash) = approved {
                    super::print_json(&client.commit_wbs_xlsx(id, &sam_commands::wbs_xlsx::approval(request, hash)).map_err(|e| e.to_string())?)?;
                } else {
                    super::print_json(&client.preview_wbs_xlsx(id, &request).map_err(|e| e.to_string())?)?;
                }
            }
        }
        ["workspace", "preview-xlsx", file, context, extra @ ..] => {
            let (mut previews, report) = preview(file, context, import_template(extra, None)?.as_ref())?;
            let projects = if previews.len() == 1 {
                serde_json::json!(previews.remove(0).report)
            } else {
                serde_json::json!({"projects": previews.into_iter().map(|p| p.report).collect::<Vec<_>>()})
            };
            super::print_json(&serde_json::json!({"workbook": report, "import": projects}))?;
        }
        ["workspace", "preview-xlsx-import", db, file, context, extra @ ..] => {
            let request = workbook_request(file, context, extra, None)?;
            super::print_json(&request.preview_local_workbook(&Workspace::open(Path::new(db))?)?)?;
        }
        ["workspace", "import-xlsx", db, file, context, hash, extra @ ..] => {
            let request = workbook_request(file, context, extra, None)?;
            let mut store = Workspace::open(Path::new(db))?;
            super::print_json(&request.commit_local_workbook(&mut store, hash)?)?;
        }
        ["workspace", "export-xlsx", db, id, date, currency, file, extra @ ..] => {
            let layout = layout_word(extra, None)?;
            let store = Workspace::open(Path::new(db))?;
            export_session(&Session::open(&store, id)?, date, currency, file, &layout)?;
        }
        ["xer-to-xlsx", xer, out, extra @ ..] => {
            let xer = sam_compare::read_bounded(Path::new(xer))?;
            let export = match layout_word(extra, None)? {
                Layout::Subjects => xlsx::export_subjects(&xer)?,
                Layout::Tables => xlsx::export(&xer)?,
                Layout::Compat => xlsx_compat::export(&xer)?,
                Layout::Template(template) => xlsx_template::export(&xer, &template)?,
            };
            sam_commands::write_new(Path::new(out), &export.bytes)?;
            super::print_json(&export.report)?;
        }
        ["xlsx-template"] => {
            let names: Vec<&str> = xlsx_template::BUILTIN.iter().map(|(n, _)| *n).collect();
            super::print_json(&serde_json::json!({"builtin_templates": names}))?;
        }
        ["xlsx-template", name] => {
            let (_, text) = xlsx_template::BUILTIN.iter().find(|(n, _)| n == name).ok_or_else(|| format!("No built-in template named \"{name}\""))?;
            println!("{text}");
        }
        ["xlsx-to-xer", file, out, extra @ ..] => {
            let bytes = sam_compare::read_bounded(Path::new(file))?;
            let imported = match import_template(extra, None)? {
                Some(template) => xlsx_template::to_xer(&bytes, &template)?,
                None => xlsx::to_xer(&bytes)?,
            };
            sam_commands::write_new(Path::new(out), &imported.xer)?;
            super::print_json(&imported.report)?;
        }
        _ => return Err(format!("Incorrect XLSX exchange command arguments.\n{HELP}")),
    }
    Ok(0)
}
