//! parity claimed). The rules are `sam_commands::record_merge` and the server's record-merge routes through
//! `sam_lan_client`; this file only parses arguments and prints.
use sam_commands::record_merge::{Commit, Request};
use sam_domain::workspace::ProjectState;
use sam_lan_client::Client;
use std::collections::BTreeMap;

pub const HELP: &str = "Record merge of a shared edit refused because another user saved first (SAM only):
  merge preview SERVER_ORIGIN PROJECT_ID BASE_REVISION STATE.json [PATH=mine|theirs ...]
  merge commit SERVER_ORIGIN PROJECT_ID BASE_REVISION STATE.json HEAD_REVISION APPROVAL_CODE [PATH=mine|theirs ...]
STATE.json is the whole project as your edit made it at BASE_REVISION. `preview` merges it onto the project as it is now
and lists the conflicts (a value both sides changed differently); it writes nothing. `commit` saves the reviewed merge as
the next revision, and saves nothing when the project moved again, the digest differs or a conflict has no choice.
Merging needs every project privilege and full visibility on the project (SAM's rule). SAM_LAN_TOKEN names the account.";

fn state(path: &str) -> Result<ProjectState, String> {
    sam_compare::read_json(std::path::Path::new(path))
}

fn revision(text: &str, what: &str) -> Result<i64, String> {
    text.parse().map_err(|_| format!("{what} must be a whole number, not {text}."))
}

fn choices(raw: &[&str]) -> Result<BTreeMap<String, String>, String> {
    raw.iter().map(|choice| {
        let (path, side) = choice.rsplit_once('=').ok_or_else(|| format!("{choice} is not PATH=mine or PATH=theirs."))?;
        if side != "mine" && side != "theirs" {
            return Err(format!("{choice}: the choice is mine or theirs."));
        }
        Ok((path.to_owned(), side.to_owned()))
    }).collect()
}

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    sam_commands::on_command_stack(|| run_inner(args))
}

fn run_inner(args: &[&str]) -> Result<u8, String> {
    match args {
        ["preview", origin, id, base, path, rest @ ..] => {
            let request = Request { base_revision: revision(base, "BASE_REVISION")?, state: state(path)?, resolutions: choices(rest)? };
            let preview = Client::from_env(origin)?.record_merge_preview(id, &request).map_err(|e| e.to_string())?;
            println!("{}", preview.sentence);
            for conflict in &preview.conflicts {
                println!("  {} {}", conflict.path, conflict.sentence);
            }
            println!("Head revision {}; preview {}.", preview.head_revision, preview.preview_sha256);
            if !preview.unresolved.is_empty() {
                println!("Give a choice for each of these, then preview again:");
                for path in &preview.unresolved {
                    println!("  {path}=mine or {path}=theirs");
                }
                return Ok(2);
            }
            println!("Nothing was saved. Commit with: merge commit {origin} {id} {base} {path} {} {}", preview.head_revision, preview.preview_sha256);
            Ok(0)
        }
        ["commit", origin, id, base, path, head, sha, rest @ ..] => {
            let commit = Commit {
                request: Request { base_revision: revision(base, "BASE_REVISION")?, state: state(path)?, resolutions: choices(rest)? },
                head_revision: revision(head, "HEAD_REVISION")?,
                preview_sha256: (*sha).to_owned(),
            };
            let saved = Client::from_env(origin)?.record_merge_commit(id, &commit).map_err(|e| e.to_string())?;
            println!("Saved the merge of {id} as revision {}.", saved.revision);
            if let Some(note) = sam_commands::record_merge::schedule_note(&saved.state) {
                println!("{note}");
            }
            Ok(0)
        }
        _ => Err(HELP.into()),
    }
}
