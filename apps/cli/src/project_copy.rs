//! Reviewed project copy and project delete from the command line (STRUCTURE-015). SAM specification: copies
//! and deletes a project inside the Enterprise Projects window; here the same reviewed Preview and Commit run on a
//! standalone SQLite workspace or on SAM's own server. This file only parses and prints; the rules are
//! crates/commands project_copy.rs (workspace) and apps/server store/project_copy.rs (server).
//! `preview` writes a review file holding the request and the Preview's identity; `commit` reads it back, so the
//! commit is exactly what was reviewed and does nothing if the project changed since.
use sam_commands::{
    lan::PreviewCommit,
    project_copy::{CopyRequest, DeleteRequest, Options},
};
use sam_lan_client::Client;
use sam_storage::Workspace;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;

pub const HELP: &str = "Project copy and delete (SAM only):
  project-copy preview WORKSPACE_DB SOURCE_ID NEW_ID \"NEW NAME\" REVIEW.json [OPTION ...]
  project-copy commit WORKSPACE_DB REVIEW.json
  project-copy delete-preview WORKSPACE_DB PROJECT_ID REVIEW.json
  project-copy delete-commit WORKSPACE_DB REVIEW.json
  project-copy lan-preview SERVER_ORIGIN SOURCE_ID NEW_ID \"NEW NAME\" REVIEW.json [OPTION ...]
  project-copy lan-commit SERVER_ORIGIN REVIEW.json
  project-copy lan-delete-preview SERVER_ORIGIN PROJECT_ID REVIEW.json
  project-copy lan-delete-commit SERVER_ORIGIN REVIEW.json
OPTION: all, baselines, resources, finance, codes_and_fields, notes_and_details, issues (what the copy carries besides the
schedule; with none, the copy holds only the schedule data). A copy goes in the source's EPS node. A delete is refused while
the project is locked or other projects have relationships with its activities; on a server only an administrator deletes,
and only an account holding every privilege on the source copies. REVIEW.json is create-only.";

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    sam_commands::on_command_stack(|| run_inner(args))
}

#[derive(Serialize)]
struct Review<'a, T> {
    request: &'a T,
    preview_sha256: &'a str,
    /// The same code under the name every Preview uses; the commit reads the review file, not a typed code.
    approval_code: &'a str,
    lines: &'a [String],
}

#[derive(Deserialize)]
struct Approved<T> {
    request: T,
    preview_sha256: String,
}

pub(super) fn write_review<T: Serialize>(path: &str, request: &T, sha: &str, lines: &[String]) -> Result<(), String> {
    // The review file is written first, so a name that cannot be used (a device, a hidden character, a file that exists) is
    // refused before the plan is shown.
    let bytes = serde_json::to_vec_pretty(&Review { request, preview_sha256: sha, approval_code: sha, lines }).map_err(|e| e.to_string())?;
    super::write_new(Path::new(path), &bytes).map_err(|e| format!("{e} Nothing was saved."))?;
    for line in lines {
        println!("{line}");
    }
    println!("Nothing was saved. approval_code: {sha}");
    println!("Review file: {path}. To save exactly this, run the commit command with it: it holds the approval code, so none is typed after it.");
    Ok(())
}

pub(super) fn read_review<T: DeserializeOwned>(path: &str) -> Result<PreviewCommit<T>, String> {
    let bytes = sam_compare::read_json_bytes(Path::new(path))?;
    let approved: Approved<T> = serde_json::from_slice(&bytes).map_err(|e| format!("{path} is not a review file: {e}"))?;
    Ok(PreviewCommit { request: approved.request, preview_sha256: approved.preview_sha256 })
}

pub(super) fn options(words: &[&str]) -> Result<Options, String> {
    let mut chosen = Options::default();
    for word in words {
        match *word {
            "all" => chosen = Options::all(),
            "baselines" => chosen.baselines = true,
            "resources" => chosen.resources = true,
            "finance" => chosen.finance = true,
            "codes_and_fields" => chosen.codes_and_fields = true,
            "notes_and_details" => chosen.notes_and_details = true,
            "issues" => chosen.issues = true,
            other => return Err(format!("Unknown copy option {other}. Use all, baselines, resources, finance, codes_and_fields, notes_and_details or issues.")),
        }
    }
    Ok(chosen)
}

fn copy_request(source: &str, new_id: &str, name: &str, words: &[&str]) -> Result<CopyRequest, String> {
    Ok(CopyRequest { source: source.into(), new_id: new_id.into(), new_name: name.into(), options: options(words)? })
}

fn failed(error: sam_lan_client::RequestError) -> String {
    error.to_string()
}

#[inline(never)]
fn run_inner(args: &[&str]) -> Result<u8, String> {
    match args {
        ["preview", db, source, new_id, name, review, words @ ..] => {
            let request = copy_request(source, new_id, name, words)?;
            let preview = sam_commands::project_copy::copy_preview(&Workspace::open_read_only(Path::new(db))?, &request)?;
            write_review(review, &request, &preview.preview_sha256, &preview.lines)?;
        }
        ["commit", db, review] => {
            let approval = read_review::<CopyRequest>(review)?;
            let receipt = sam_commands::project_copy::copy_commit(&mut Workspace::open(Path::new(db))?, approval)?;
            println!("Copied {} (revision {}) from {} at revision {}.", receipt.project, receipt.revision, receipt.source, receipt.source_revision);
        }
        ["delete-preview", db, project, review] => {
            let request = DeleteRequest { project: (*project).into() };
            let preview = sam_commands::project_copy::delete_preview(&Workspace::open_read_only(Path::new(db))?, &request)?;
            write_review(review, &request, &preview.preview_sha256, &preview.lines)?;
        }
        ["delete-commit", db, review] => {
            let approval = read_review::<DeleteRequest>(review)?;
            let receipt = sam_commands::project_copy::delete_commit(&mut Workspace::open(Path::new(db))?, approval)?;
            println!(
                "Deleted {} with {} stored revisions{}; released {} global calendar bindings.",
                receipt.project, receipt.revisions_removed,
                if receipt.placement_removed { " and its EPS placement" } else { "" },
                receipt.calendar_bindings_released
);
        }
        ["lan-preview", origin, source, new_id, name, review, words @ ..] => {
            let request = copy_request(source, new_id, name, words)?;
            let preview = Client::from_env(origin)?.preview_project_copy(&request).map_err(failed)?;
            write_review(review, &request, &preview.preview_sha256, &preview.lines)?;
        }
        ["lan-commit", origin, review] => {
            let approval = read_review::<CopyRequest>(review)?;
            let receipt = Client::from_env(origin)?.commit_project_copy(&approval).map_err(failed)?;
            println!("Copied {} (revision {}) from {} at revision {}.", receipt.project, receipt.revision, receipt.source, receipt.source_revision);
        }
        ["lan-delete-preview", origin, project, review] => {
            let request = DeleteRequest { project: (*project).into() };
            let preview = Client::from_env(origin)?.preview_project_delete(&request).map_err(failed)?;
            write_review(review, &request, &preview.preview_sha256, &preview.lines)?;
        }
        ["lan-delete-commit", origin, review] => {
            let approval = read_review::<DeleteRequest>(review)?;
            let receipt = Client::from_env(origin)?.commit_project_delete(&approval).map_err(failed)?;
            println!(
                "Deleted {} with {} stored revisions{}; released {} global bindings.",
                receipt.project, receipt.revisions_removed,
                if receipt.placement_removed { " and its EPS placement" } else { "" },
                receipt.calendar_bindings_released
);
        }
        _ => return Err("These words do not fit any project-copy form. Use project-copy preview|commit|delete-preview|delete-commit, or the lan- forms; the commit forms take the review file the preview wrote (it holds the approval code), with no code or --approve after it. sam-scheduler help project-copy shows the arguments. Nothing was saved.".into()),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_words_choose_what_the_copy_carries() {
        assert_eq!(options(&[]).unwrap(), Options::default());
        assert_eq!(options(&["all"]).unwrap(), Options::all());
        let chosen = options(&["baselines", "issues"]).unwrap();
        assert!(chosen.baselines && chosen.issues && !chosen.resources && !chosen.finance);
        assert!(options(&["everything"]).unwrap_err().contains("Unknown copy option"));
    }

    #[test]
    fn a_review_file_round_trips_into_the_commit_that_was_previewed() {
        let request = copy_request("SRC", "CPY", "Copy of source", &["all"]).unwrap();
        let path = std::env::temp_dir().join(format!("pcd-review-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let path = path.to_str().unwrap().to_owned();
        write_review(&path, &request, "abc123", &["Copy project SRC.".to_owned()]).unwrap();
        let approval = read_review::<CopyRequest>(&path).unwrap();
        assert_eq!((approval.request, approval.preview_sha256.as_str()), (request, "abc123"));
        assert!(write_review(&path, &DeleteRequest { project: "SRC".into() }, "x", &[]).is_err(), "review files are create-only");
        let _ = std::fs::remove_file(&path);
    }
}
