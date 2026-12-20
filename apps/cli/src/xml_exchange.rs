//! Editable XML on a SAM project (EXCHANGE-004-XML-TASK-PROFILE): preview, import and
//! source-preserving export, on the same Session routes for SQLite and, through
//! `lan export-xml`, the shared server's projects.
use sam_commands::Session;
use sam_exchange::{project_import::ImportContext, xml_import};
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler workspace preview-xml FILE CONTEXT.json\n  sam-scheduler workspace import-xml DB FILE CONTEXT.json [replace=REVISION|replace=CODE:REVISION[,CODE:REVISION]|copy=CODE[,CODE]] [APPROVAL_CODE]\n  sam-scheduler workspace export-xml DB ID[,ID...] NEW_FILE\n  sam-scheduler lan export-xml ORIGIN PROJECT_ID[,PROJECT_ID...] NEW_FILE\nXML file of one or several projects (a plain .xml, or a .zip holding one; an export to a name ending .zip is zipped). Each project takes its own part of the file with the baselines it owns. Import prints the reviewed projects and Project baseline plans before saving. copy=CODE adds the project as a new one named CODE-1, CODE-2, ... when the workspace already stores CODE (copy=* for every project). Several IDs export one file. Outputs create-only.";

pub(super) fn project_ids(list: &str) -> Result<Vec<&str>, String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut ids = Vec::new();
    for id in list.split(',') {
        if id.trim().is_empty() {
            return Err("A project ID is missing. Put one ID between commas and remove any extra comma. Nothing was written.".into());
        }
        if !seen.insert(id.to_ascii_lowercase()) {
            return Err(format!("Project {id} is listed twice. Choose each project once. Nothing was written."));
        }
        ids.push(id);
    }
    Ok(ids)
}

#[test]
fn xml_lists_require_distinct_nonempty_project_ids() {
    for list in ["A,", ",A", "A,,B", "A,a"] {
        assert!(project_ids(list).is_err());
    }
    assert_eq!(project_ids("A,B").unwrap(), ["A", "B"]);
}

fn context(path: &str) -> Result<ImportContext, String> {
    sam_compare::read_json(Path::new(path))
}

/// Write the project's XML to a new file (or a one-entry.zip): the retained bytes when nothing changed, or the
/// retained bytes with only the edited elements rewritten. Shared by SQLite and the client; the rules are in
/// `sam_commands::xml_exchange`, which the desktop uses too.
pub fn export_session(session: &Session, path: &Path) -> Result<(), String> {
    super::print_json(&session.export_xml(path)?)
}

/// A Microsoft Project or SDEF project holds a typed projection and no XER: every XER export refuses it. An XML project
/// exports the XER form of its projection (schemacov3).
pub fn refuse_xer_export(session: &Session) -> Result<(), String> {
    session.document().source_xer.as_ref().map_or(Ok(()), xml_import::xer_export_guard)
}
/// True when the stored project came from XML (false when it cannot be opened: the ordinary route reports that).
pub fn came_from_xml(db: &str, id: &str) -> bool {
    Workspace::open_read_only(Path::new(db))
.ok()
.and_then(|store| Session::open(&store, id).ok())
.is_some_and(|session| session.came_from_xml())
}

/// `replace=REVISION` for a file of one project; `replace=CODE:REVISION[,CODE:REVISION]` names each replaced project
/// of a multi-project file (X9). An unnamed project must be new.
fn replacements(option: &str, projects: &[String]) -> Result<std::collections::BTreeMap<String, i64>, String> {
    let positive = |text: &str| text.parse::<i64>().ok().filter(|r| *r > 0).ok_or("Replace requires a positive project revision");
    if let [only] = projects {
        if !option.contains(':') {
            return Ok([(only.clone(), positive(option)?)].into());
        }
    }
    let mut out = std::collections::BTreeMap::new();
    for item in option.split(',') {
        let (code, revision) = item.split_once(':').ok_or("Replace in a multi-project file takes CODE:REVISION for each replaced project")?;
        if !projects.iter().any(|p| p == code) {
            return Err(format!("Project {code} is not in the XML."));
        }
        if out.insert(code.to_owned(), positive(revision)?).is_some() {
            return Err(format!("Project {code} is named twice."));
        }
    }
    Ok(out)
}

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["workspace", "preview-xml", file, context_file] => {
            let mut reports = sam_commands::xml_exchange::preview_xml_packet(Path::new(file), context(context_file)?)?;
            if reports.len() == 1 { super::print_json(&reports.remove(0))? } else { super::print_json(&reports)? }
        }
        ["workspace", "import-xml", db, file, context_file, options @ ..] if options.len() <= 2 => {
            let previews = sam_commands::xml_exchange::import_packet_check(Path::new(file), context(context_file)?)?;
            let projects: Vec<String> = previews.iter().map(|p| p.document.input.project.id.clone()).collect();
            let mut copies = std::collections::BTreeSet::new();
            let (revisions, approved) = match options {
                [option, rest @ ..] if option.starts_with("replace=") => (replacements(&option[8..], &projects)?, rest),
                [option, rest @ ..] if option.starts_with("copy=") => {
                    copies = if &option[5..] == "*" { projects.iter().cloned().collect() } else {
                        let mut named = std::collections::BTreeSet::new();
                        for piece in option[5..].split(',') {
                            if piece.trim().is_empty() {
                                return Err(format!("{option} has a comma with no project ID beside it. Give project IDs separated by single commas, or *. Nothing was saved."));
                            }
                            if !named.insert(piece.to_owned()) {
                                return Err(format!("{option} names project {piece} more than once. Name each project once. Nothing was saved."));
                            }
                        }
                        named
                    };
                    (Default::default(), rest)
                }
                _ => (Default::default(), options),
            };
            if approved.len() > 1 {
                return Err("Supply one approved Preview SHA-256.".into());
            }
            let mut store = Workspace::open(Path::new(db))?;
            let mut members: Vec<_> = previews.iter()
.map(|p| (revisions.get(&p.document.input.project.id).copied().unwrap_or(0), p.document.clone())).collect();
            let stored = store.list()?.into_iter().map(|p| p.id).collect();
            sam_commands::obs_import::add_copies(&mut members, &copies, &stored)?;
            if super::workspace::obs_import_review(&mut store, members.clone(), Default::default(), approved)? { return Ok(0); }
            // Without review details there is still a Preview and an approval code (round-2 finding R1): a single new project
            // shows its import report and the code, saves nothing, and is saved by the same command with the code added.
            let ([(0, _)], [preview]) = (members.as_slice(), previews.as_slice()) else {
                return Err("This XML import needs the reviewed Preview. Nothing was saved.".into());
            };
            let shown = sam_commands::obs_import::preview_always(&store, &members, Default::default())?;
            super::print_json(&serde_json::json!({"preview_sha256": shown.preview_sha256, "import": preview.report, "written": false, "next": "Nothing was saved. To save exactly this, run the same command again with --approve and the preview_sha256 added at the end."}))?;
        }
        ["workspace", "export-xml", db, ids, file] if ids.contains(',') => {
            let store = Workspace::open(Path::new(db))?;
            let sessions = project_ids(ids)?.into_iter().map(|id| Session::open(&store, id)).collect::<Result<Vec<_>, _>>()?;
            super::print_json(&sam_commands::xml_exchange::export_xml_set(&sessions, Path::new(file))?)?;
        }
        ["workspace", "export-xml", db, id, file] => {
            let store = Workspace::open(Path::new(db))?;
            export_session(&Session::open(&store, id)?, Path::new(file))?;
        }
        _ => return Err(format!("Incorrect XML exchange command arguments.\n{HELP}")),
    }
    Ok(0)
}
