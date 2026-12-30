//! XER export from a shared (Axum/PostgreSQL) project, through the same Session routes
//! as `workspace export-*`. The server holds the project state, including the retained
//! source bytes; the file is written by the client and never replaces an existing file.
use sam_lan_client::Client;
use std::path::Path;

pub const HELP: &str = "  lan export-xer ORIGIN PROJECT_ID source|names|activity-ids NEW_XER\n  lan export-xer ORIGIN PROJECT_ID schedule NEW_XER EXPORT_DATE CURRENCY calculated|inputs [version=XER_VERSION] [APPROVAL_CODE]";

pub const XML_HELP: &str = "  lan export-xml ORIGIN PROJECT_ID[,PROJECT_ID...] NEW_XML";

/// XML export from a shared project: the same Session export as `workspace export-xml`;
/// the client writes the file and the server is not asked to. Several IDs write one file (X9).
pub fn run_xml(args: &[&str]) -> Result<(), String> {
    let [origin, ids, file] = args else { return Err(format!("Use:
{XML_HELP}")) };
    let ids = super::xml_exchange::project_ids(ids)?;
    let client = Client::from_env(origin)?;
    let sessions = ids.into_iter().map(|id| {
        let opened = client.open(id).map_err(|e| super::lan::lan_words(&["open", origin, id], e.to_string()))?.project;
        sam_commands::Session::from_persisted_state(opened.state, opened.revision)
    }).collect::<Result<Vec<_>, String>>()?;
    match sessions.as_slice() {
        [session] => super::xml_exchange::export_session(session, Path::new(file)),
        _ => super::print_json(&sam_commands::xml_exchange::export_xml_set(&sessions, Path::new(file))?),
    }
}

pub fn run(args: &[&str]) -> Result<(), String> {
    let (origin, id, route, file, rest) = match args {
        [origin, id, route, file, rest @ ..] => (*origin, *id, *route, *file, rest),
        _ => return Err(format!("Use:\n{HELP}")),
    };
    let client = Client::from_env(origin)?;
    if let ("schedule", [date, currency, mode, approval @ ..]) = (route, rest) {
        if *mode == "calculated" && approval.len() <= 2 {
            if let Some(base) = client.export_base(id) {
                if serve_base(base, Path::new(file), date, currency, approval)? {
                    return Ok(());
                }
            }
        }
    }
    let opened = client.open(id).map_err(|e| e.to_string())?.project;
    let session = sam_commands::Session::from_persisted_state(opened.state, opened.revision)?;
    if route != "schedule" { super::xml_exchange::refuse_xer_export(&session)?; }
    let path = Path::new(file);
    match (route, rest) {
        ("source", []) => {
            session.export_unchanged_source(path)?;
            println!("Exported unchanged original source: {file}");
        }
        ("schedule", [date, currency, mode, approval @ ..]) => review(&session, path, date, currency, None, mode, approval)?,
        ("names", []) => super::print_json(&session.export_xer_names(path)?)?,
        ("activity-ids", []) => super::print_json(&session.export_xer_source_edits(path)?)?,
        _ => return Err(format!("Use:\n{HELP}")),
    }
    Ok(())
}

pub(crate) fn review(
    session: &sam_commands::Session, path: &Path, date: &str, currency: &str,
    obs: Option<&sam_domain::obs::Directory>, mode: &str, approval: &[&str],
) -> Result<(), String> {
    use sam_commands::xer_export::Mode;
    let mode = match mode {
        "calculated" => Mode::Calculated,
        "inputs" => Mode::Inputs,
        _ => return Err("Choose calculated or inputs for XER export.".into()),
    };
    let (version, approval) = match approval {
        [first, rest @ ..] if first.starts_with("version=") => (&first["version=".len()..], rest),
        _ => (session.default_xer_version(), approval),
    };
    match approval {
        [] => super::print_json(&session.preview_xer_export_version(path, date, currency, obs, mode, version)?),
        // A last word that is no code is named as that, as in every other command.
        [approved] => {
            super::direct_review::check_shape(approved)?;
            super::print_json(&session.commit_xer_export_version(path, date, currency, obs, mode, version, approved)?)
        }
        _ => Err("Supply one XER export approval SHA-256.".into()),
    }
}

/// `review` for a project opened without the check of its saved results: the check runs on its own
/// thread while the export is built, and nothing is printed or written until it passes. False means the saved results
/// are not what `open` would keep; the caller then opens the project the ordinary way and calls `review`.
pub(crate) fn review_overlapped(
    store: &sam_storage::Workspace, session: &sam_commands::Session, check_owed: bool, path: &Path, date: &str, currency: &str,
    obs: Option<&sam_domain::obs::Directory>, mode: &str, approval: &[&str],
) -> Result<bool, String> {
    use sam_commands::xer_export::Mode;
    let mode = match mode {
        "calculated" => Mode::Calculated,
        "inputs" => Mode::Inputs,
        _ => return Err("Choose calculated or inputs for XER export.".into()),
    };
    let (version, approval) = match approval {
        [first, rest @ ..] if first.starts_with("version=") => (&first["version=".len()..], rest),
        _ => (session.default_xer_version(), approval),
    };
    if approval.len() > 1 {
        return Err("Supply one XER export approval SHA-256.".into());
    }
    if let [approved] = approval {
        super::direct_review::check_shape(approved)?;
    }
    let globals = sam_exchange::project_import::current_global_data();
    std::thread::scope(|scope| {
        let state = session.state();
        let check = if check_owed {
            std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || {
                let _scope = globals.as_ref().map(sam_exchange::project_import::enter_global_data);
                sam_commands::Session::check_pending_calculation(state)
            }).ok()
        } else {
            None
        };
        let ready_check = || match check {
            Some(handle) => {
                sam_exchange::trace_phase("waiting for check");
                let result = handle.join().unwrap_or_else(|_| Err("Checking the saved calculation failed".to_owned()));
                sam_exchange::trace_phase("check joined");
                result
            }
            None if check_owed => sam_commands::Session::check_pending_calculation(state),
            None => Ok(true),
        };
        let ready = || {
            // The workspace's integrity check ran beside the whole build: it comes first.
            store.require_integrity()?;
            ready_check()
        };
        match approval {
            [] => match session.preview_xer_export_version_after(path, date, currency, obs, mode, version, ready)? {
                Some(preview) => super::print_json(&preview).map(|()| true),
                None => Ok(false),
            },
            [approved] => match session.commit_xer_export_version_after(path, date, currency, obs, mode, version, approved, ready)? {
                Some(report) => super::print_json(&report).map(|()| true),
                None => Ok(false),
            },
            _ => unreachable!("one approval at most"),
        }
    })
}

/// `export-xer` served from the project's stored export base when one belongs to its exact head revision.
/// True when it printed or wrote the result; false when the export must be built from the project. The integrity check
/// of the workspace is awaited before anything is served.
pub(crate) fn export_from_base(
    store: &sam_storage::Workspace, id: &str, path: &Path, date: &str, currency: &str, mode: &str, approval: &[&str],
) -> Result<bool, String> {
    use sam_commands::xer_export::Mode;
    let (version, approval) = match approval {
        [first, rest @ ..] if first.starts_with("version=") => (Some(&first["version=".len()..]), rest),
        _ => (None, approval),
    };
    if mode != "calculated" || approval.len() > 1 {
        return Ok(false);
    }
    // No stored base: nothing is served, and the integrity check keeps running beside the rebuild.
    if !store.has_export_base(id) {
        return Ok(false);
    }
    store.require_integrity()?;
    let mut found = store.export_base(id)?;
    // than build the same file a second time.
    if found.is_none() {
        let revision = store.head_stamp(id)?.0;
        if sam_commands::xer_export::wait_for_base_build(store.path(), id, revision) {
            found = store.export_base(id)?;
        }
    }
    let Some(base) = found else { return Ok(false) };
    let obs = store.obs()?;
    let Some((preview, bytes)) = sam_commands::xer_export::export_from_base(base, path, date, currency, Mode::Calculated, version, Some(&obs))? else {
        return Ok(false);
    };
    match approval {
        [] => super::print_json(&preview).map(|()| true),
        [approved] => {
            super::direct_review::check_shape(approved)?;
            if preview.approval_sha256 != *approved {
                return Err("The export preview changed. Review it again before saving the XER. Nothing was saved.".into());
            }
            sam_commands::xer_export::publish_export(path, &bytes)?;
            super::print_json(&preview.report).map(|()| true)
        }
        _ => Ok(false),
    }
}

/// Prints or writes an export from a base the server returned; false when the base does not apply (version, engine or
/// OBS differ), so the caller builds the export from the project.
fn serve_base(
    base: sam_commands::xer_export::StoredExportBase, path: &Path, date: &str, currency: &str, approval: &[&str],
) -> Result<bool, String> {
    use sam_commands::xer_export::Mode;
    let (version, approval) = match approval {
        [first, rest @ ..] if first.starts_with("version=") => (Some(&first["version=".len()..]), rest),
        _ => (None, approval),
    };
    if approval.len() > 1 {
        return Ok(false);
    }
    let Some((preview, bytes)) = sam_commands::xer_export::export_from_base(base, path, date, currency, Mode::Calculated, version, None)? else {
        return Ok(false);
    };
    match approval {
        [] => super::print_json(&preview).map(|()| true),
        [approved] => {
            super::direct_review::check_shape(approved)?;
            if preview.approval_sha256 != *approved {
                return Err("The export preview changed. Review it again before saving the XER. Nothing was saved.".into());
            }
            sam_commands::xer_export::publish_export(path, &bytes)?;
            super::print_json(&preview.report).map(|()| true)
        }
        _ => Ok(false),
    }
}
