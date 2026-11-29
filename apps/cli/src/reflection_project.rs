//! A reflection as its own project, from the command line (CONTROLS-005 part 3). SAM specification: The standard behaviour keeps a
//! reflection as a separate project in the EPS; SAM publishes the reflection's working copy as a new project through
//! the reviewed project copy, on a standalone SQLite workspace or on SAM's own server. This file only parses and
//! prints; the rule is crates/commands reflection_project.rs. The review file is the one project-copy uses.
use super::project_copy::{options, read_review, write_review};
use sam_commands::reflection_project::Request;
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "Reflection as its own project (SAM only):
  reflection-project preview WORKSPACE_DB SOURCE_ID REFLECTION_ID NEW_ID \"NEW NAME\" REVIEW.json [OPTION ...]
  reflection-project commit WORKSPACE_DB REVIEW.json
  reflection-project lan-preview SERVER_ORIGIN SOURCE_ID REFLECTION_ID NEW_ID \"NEW NAME\" REVIEW.json [OPTION ...]
  reflection-project lan-commit SERVER_ORIGIN REVIEW.json
OPTION: as project-copy (all, baselines, resources, finance, codes_and_fields, notes_and_details, issues). The new project is a
snapshot of the reflection's working copy beside the source, unscheduled; the source and its reflection are not changed.";

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    sam_commands::on_command_stack(|| run_inner(args))
}

fn request(source: &str, reflection: &str, new_id: &str, name: &str, words: &[&str]) -> Result<Request, String> {
    Ok(Request { source: source.into(), reflection: reflection.into(), new_id: new_id.into(), new_name: name.into(), options: options(words)? })
}

fn received(receipt: &sam_commands::project_copy::CopyReceipt) {
    println!("Created {} (revision {}) from the reflection of {} at revision {}.", receipt.project, receipt.revision, receipt.source, receipt.source_revision);
}

#[inline(never)]
fn run_inner(args: &[&str]) -> Result<u8, String> {
    match args {
        ["preview", db, source, reflection, new_id, name, review, words @ ..] => {
            let request = request(source, reflection, new_id, name, words)?;
            let preview = sam_commands::reflection_project::preview(&Workspace::open_read_only(Path::new(db))?, &request)?;
            write_review(review, &request, &preview.preview_sha256, &preview.lines)?;
        }
        ["commit", db, review] => {
            let approval = read_review::<Request>(review)?;
            received(&sam_commands::reflection_project::commit(&mut Workspace::open(Path::new(db))?, approval)?);
        }
        ["lan-preview", origin, source, reflection, new_id, name, review, words @ ..] => {
            let request = request(source, reflection, new_id, name, words)?;
            let preview = Client::from_env(origin)?.preview_reflection_project(&request).map_err(|e| e.to_string())?;
            write_review(review, &request, &preview.preview_sha256, &preview.lines)?;
        }
        ["lan-commit", origin, review] => {
            let approval = read_review::<Request>(review)?;
            received(&Client::from_env(origin)?.commit_reflection_project(&approval).map_err(|e| e.to_string())?);
        }
        _ => return Err("Use reflection-project preview|commit or lan-preview|lan-commit. Run help for the arguments.".into()),
    }
    Ok(0)
}
