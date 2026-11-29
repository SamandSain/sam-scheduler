//! CLI for timesheet approval: a local workspace or SAM's shared server, and reading
//! EPPM timesheets through the database adapter into an import action.

use sam_commands::{
    lan::PreviewCommit,
    timesheet_approval::{self, Action, Request},
};
use sam_domain::timesheets::Levels;
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "  timesheets local WORKSPACE ACTOR list | preview REQUEST.json | commit REQUEST.json REVIEWED_SHA256
  timesheets server ORIGIN list | preview REQUEST.json | commit REQUEST.json REVIEWED_SHA256
Timesheet approval (SAM's Tools > Approvals > Timesheets): REQUEST.json holds expected_revision,
idempotency_key, stamp (YYYY-MM-DD HH:MM:SS) and action: approve or reject (timesheet, as_role resource_manager or
project_manager, optional reason), add_note, assign_delegate (scope, delegate; assigned inactive), activate_delegate,
deactivate_delegate, remove_delegate (id), or import (timesheets). Commit saves only the reviewed Preview; history is
append-only. ACTOR names who approves in a local workspace; on the server it is the signed-in account.
  timesheets eppm-read PERIOD_ID none|one|two DATABASE
Reads one EPPM timesheet period through the database adapter (DATABASE as for eppm db) and prints an import action;
EPPM status codes are kept as read. Approval rules are not yet verified.";

pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["local", workspace, actor, rest @ ..] => {
            let path = Path::new(workspace);
            match rest {
                ["list"] => super::print_json(&timesheet_approval::read(&Workspace::open_read_only(path)?, actor)?)?,
                ["preview", request] => super::print_json(&timesheet_approval::preview(&Workspace::open_read_only(path)?, actor, &request_from(request)?)?)?,
                ["commit", request, reviewed] => {
                    let approval = PreviewCommit { request: request_from(request)?, preview_sha256: (*reviewed).to_owned() };
                    super::print_json(&timesheet_approval::commit(&mut Workspace::open(path)?, actor, &approval)?)?;
                }
                _ => return Err(HELP.into()),
            }
        }
        ["server", origin, rest @ ..] => {
            let client = Client::from_env(origin)?;
            match rest {
                ["list"] => super::print_json(&client.timesheet_approvals().map_err(|e| e.to_string())?)?,
                ["preview", request] => super::print_json(&client.preview_timesheet_approval(&request_from(request)?).map_err(|e| e.to_string())?)?,
                ["commit", request, reviewed] => {
                    let approval = PreviewCommit { request: request_from(request)?, preview_sha256: (*reviewed).to_owned() };
                    super::print_json(&client.commit_timesheet_approval(&approval).map_err(|e| e.to_string())?)?;
                }
                _ => return Err(HELP.into()),
            }
        }
        ["eppm-read", period, levels, database @ ..] => {
            let period: i64 = period.parse().map_err(|_| "Use the EPPM timesheet period ID (TSDATES.ts_id)")?;
            let levels = match *levels {
                "none" => Levels::None,
                "one" => Levels::One,
                "two" => Levels::Two,
                _ => return Err("Approval levels are none, one or two".into()),
            };
            super::eppm::with_database(database, |provider, rest| {
                if !rest.is_empty() {
                    return Err(HELP.into());
                }
                let rows = timesheet_approval::read_eppm(provider, period)?;
                super::print_json(&Action::Import { timesheets: timesheet_approval::from_eppm(&rows, levels) })
            })?;
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}

fn request_from(path: &str) -> Result<Request, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("Could not read {path}: {error}"))?;
    sam_domain::strict_json::parse(text.as_bytes())
}
