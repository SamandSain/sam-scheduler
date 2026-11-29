//! Project risk register commands (CONTROLS-008 part 3 of 3), local and shared. Reads are plain reports; every edit
//! goes through the reviewed Preview and Commit of `sam_commands::risk_network` (the same route as the server).
//! Local: `risks`, `preview-risks`, `commit-risks`, `risks-from-xer`, `risks-from-xml`. Shared: `risks-report`, `preview-risks`,
//! `commit-risks`. SAM's own register: no parity is claimed.
use sam_commands::{
    lan::{PreviewCommit, ProjectRevision},
    risk_network::{self, Change, Request},
    Session,
};
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::path::Path;

fn emit(report: &serde_json::Value, tail: &[&str], usage: &str) -> Result<u8, String> {
    match tail {
        [] => super::print_json(report)?,
        [output] => super::write_new(Path::new(output), &serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?)?,
        _ => return Err(usage.into()),
    }
    Ok(0)
}

fn read_request(file: &str) -> Result<Request, String> {
    sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)
}

/// The reviewed request an imported register makes (risks-from-xer, risks-from-xml): the file's matrix when it holds
/// one, then every risk, replacing the project's risk of the same ID. Written to `request_file`; nothing is saved.
fn import_request(session: &Session, imported: sam_exchange::risk_xer::Imported, request_file: &str) -> Result<u8, String> {
    let existing: Vec<String> = sam_domain::risk::risks_of(session.document())?.into_iter().map(|r| r.id.to_ascii_lowercase()).collect();
    let mut changes = Vec::new();
    if let Some(matrix) = imported.matrix.clone() {
        changes.push(Change::SaveRiskMatrix { matrix });
    }
    let (mut added, mut replaced) = (0, 0);
    for risk in imported.risks {
        let replace = existing.contains(&risk.id.to_ascii_lowercase());
        if replace {
            replaced += 1;
        } else {
            added += 1;
        }
        changes.push(Change::SaveRisk { risk, replace });
    }
    let request = Request { expected_revision: session.revision(), changes };
    super::write_new(Path::new(request_file), &serde_json::to_vec_pretty(&request).map_err(|e| e.to_string())?)?;
    super::print_json(&serde_json::json!({
        "request": request_file, "risks_added": added, "risks_replaced": replaced, "notes": imported.notes,
        "next": "Review it with preview-risks DB REQUEST.json; nothing is saved until commit-risks. Risks of the project that are not in the file stay as they are.",
    }))?;
    Ok(0)
}

/// Local commands; `None` when `args` is not one of them.
pub fn workspace(args: &[&str]) -> Option<Result<u8, String>> {
    match args {
        ["risks", path, id, tail @ ..] => Some((|| {
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = Session::open(&store, id)?;
            emit(&risk_network::report(&session)?, tail, "Use risks DB ID [NEW_JSON]")
        })()),
        [op @ ("preview-risks" | "commit-risks"), path, id, file, tail @ ..] => Some((|| {
            let approval = match (*op, tail) {
                ("preview-risks", []) => None,
                ("commit-risks", [identity]) => Some(*identity),
                _ => return Err("Use preview-risks DB ID REQUEST.json or commit-risks DB ID REQUEST.json PREVIEW_SHA256.".to_string()),
            };
            let store = Workspace::open_read_only(Path::new(path))?;
            let current = Session::open(&store, id)?;
            let request = read_request(file)?;
            let session = risk_network::stage(ProjectRevision { revision: current.revision(), state: current.state().clone() }, &request)?;
            let preview = risk_network::preview(&session)?;
            let Some(approval) = approval else {
                super::print_json(&preview)?;
                return Ok(0);
            };
            if approval != preview.preview_sha256 {
                return Err("Risk preview mismatch. Run Preview again before committing.".into());
            }
            drop(store);
            let revision = Workspace::open(Path::new(path))?.save_project_group([(session.revision(), session.state(), session.dirty())])?[0];
            super::print_json(&ProjectRevision { revision, state: session.state().clone() })?;
            Ok(0)
        })()),
        ["risks-from-xer", path, id, xer_file, encoding, request_file] => Some((|| {
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = Session::open(&store, id)?;
            let xer = sam_exchange::XerDocument::parse(sam_compare::read_bounded(Path::new(xer_file))?, sam_exchange::TextEncoding::parse(encoding)?)?;
            import_request(&session, sam_exchange::risk_xer::risks_from_xer(&xer)?, request_file)
        })()),
        // XML's Risk and ActivityRisk records (gapsF2b), read against the project's own scoring matrix.
        ["risks-from-xml", path, id, xml_file, request_file] => Some((|| {
            let store = Workspace::open_read_only(Path::new(path))?;
            let session = Session::open(&store, id)?;
            let matrix = sam_domain::risk::matrix_of(session.document())?;
            import_request(&session, sam_exchange::risk_xml::risks_from_xml(sam_compare::read_bounded(Path::new(xml_file))?, &matrix)?, request_file)
        })()),
        _ => None,
    }
}

/// Shared-project commands; `None` when `args` is not one of them.
pub fn lan(args: &[&str]) -> Option<Result<u8, String>> {
    match args {
        ["risks-report", origin, id, tail @ ..] => Some((|| {
            let opened = Client::from_env(origin)?.open(id).map_err(|e| e.to_string())?.project;
            let session = Session::from_persisted_state(opened.state, opened.revision)?;
            emit(&risk_network::report(&session)?, tail, "Use lan risks-report ORIGIN ID [NEW_JSON]")
        })()),
        ["preview-risks", origin, id, file] => Some((|| {
            super::print_json(&Client::from_env(origin)?.preview_risks(id, &read_request(file)?).map_err(|e| e.to_string())?)?;
            Ok(0)
        })()),
        ["commit-risks", origin, id, file, identity] => Some((|| {
            let request = PreviewCommit { request: read_request(file)?, preview_sha256: (*identity).into() };
            super::print_json(&Client::from_env(origin)?.commit_risks(id, &request).map_err(|e| e.to_string())?)?;
            Ok(0)
        })()),
        _ => None,
    }
}
