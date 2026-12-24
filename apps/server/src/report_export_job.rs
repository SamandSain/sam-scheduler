//! The scheduled report export job (INTERFACE-020 part 2, SAM-only; this is not the standard licensed Job Services
//! mode and not its the database report server).
//!
//! A `report-export` job writes, into a new folder `report-export-<run id>` under `SAM_REPORT_EXPORT_DIR`, one CSV
//! for every saved report (sam_reports) of every shared project that the administrator who last set the job up can
//! read in full, each run through the report's own fields, filter, grouping and sorting on the project's current
//! saved state, plus `manifest.json` listing each file's project, project revision, report, report revision,
//! a value a spreadsheet could read as a formula). The folder is built under a `.partial-report-export-` name and
//! renamed when complete, so a stopped server never leaves a half-written export looking finished.
use crate::{authz::{Need, Privilege}, error::Failure, store::{Account, Store}};
use sam_commands::shared_reports::{self, JobExport};
use serde::Serialize;
use std::path::{Path, PathBuf};

const SKIP_NOTE_CHARS: usize = 400;

pub(crate) enum Result {
    Done(String),
    Cancelled,
    Failed(String),
}

#[derive(Serialize)]
struct Written {
    project_id: String,
    project_revision: i64,
    report: String,
    report_revision: i64,
    file: String,
    sha256: String,
    bytes: usize,
    rows: usize,
    activities: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    baseline_context: Option<sam_commands::BaselineContext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    baseline_header: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    baseline_footer: Option<String>,
}

#[derive(Serialize)]
struct Skipped {
    project_id: String,
    report: Option<String>,
    reason: String,
}

#[derive(Serialize)]
struct Manifest {
    format: &'static str,
    run_id: i64,
    exported: Vec<Written>,
    skipped: Vec<Skipped>,
}

fn job_account(id: String, token_digest: [u8; 32]) -> Account {
    Account { id, token_digest, need: Need::Project(Privilege::View), global: None, also: Vec::new(), also_items: Vec::new(), resources: Vec::new(), guest: None }
}

fn clip(text: &str) -> String {
    let mut out: String = text.chars().take(SKIP_NOTE_CHARS).collect();
    if text.chars().count() > SKIP_NOTE_CHARS { out.push_str("..."); }
    out
}

fn file_name(index: usize, project_id: &str, report: &str) -> String {
    let (p, r) = (sam_commands::send_project::safe_name(project_id), sam_commands::send_project::safe_name(report));
    format!("{index:04}-{p}-{r}.csv")
}

pub(crate) async fn run(store: &Store, dir: Option<PathBuf>, run_id: i64) -> Result {
    let Some(dir) = dir else {
        return Result::Failed("This server has no report export folder. Set SAM_REPORT_EXPORT_DIR for the server and retry.".into());
    };
    match run_inner(store, &dir, run_id).await {
        Ok(result) => result,
        Err(error) => Result::Failed(error.to_string()),
    }
}

async fn run_inner(store: &Store, dir: &Path, run_id: i64) -> std::result::Result<Result, Failure> {
    let (runner, projects) = {
        let client = store.pool().get().await?;
        let runner = client.query_opt(
            "SELECT a.account_id, a.token_digest FROM sam_job_runs r
             JOIN sam_job_definitions d USING (job_id)
             JOIN sam_accounts a ON a.account_id = d.updated_by
             WHERE r.run_id = $1 AND NOT a.disabled", &[&run_id]).await?;
        let scoped: Vec<String> = client.query(crate::jobs::SCOPED_PROJECTS, &[&run_id]).await?.into_iter().map(|r| r.get(0)).collect();
        let projects = client.query("SELECT DISTINCT project_id FROM sam_reports WHERE project_id = ANY ($1) ORDER BY project_id", &[&scoped]).await?;
        (runner, projects)
    };
    let Some(runner) = runner else {
        return Ok(Result::Failed("The administrator who last set this job up is no longer an enabled account. Edit the job so an enabled administrator owns it.".into()));
    };
    let Some(token_digest) = runner.get::<_, Option<&[u8]>>(1) else {
        return Ok(Result::Failed("The owner of this report job needs a service token. Edit the job as an enabled administrator with a service token.".into()));
    };
    let digest: [u8; 32] = token_digest.try_into()
.map_err(|_| Failure::Invariant("Invalid report job owner credential digest."))?;
    let account = job_account(runner.get(0), digest);
    let partial = dir.join(format!(".partial-report-export-{run_id}"));
    let finished = dir.join(format!("report-export-{run_id}"));
    if finished.exists() {
        return Ok(Result::Failed(format!("The folder {} already exists; an export is never written over another.", finished.display())));
    }
    let _ = std::fs::remove_dir_all(&partial);
    if let Err(e) = std::fs::create_dir_all(&partial) {
        return Ok(Result::Failed(format!("The export folder {} could not be used: {e}", dir.display())));
    }
    let (mut exported, mut skipped) = (Vec::<Written>::new(), Vec::<Skipped>::new());
    let mut index = 0usize;
    for row in &projects {
        let id: String = row.get(0);
        let cancelled: bool = store.pool().get().await?
.query_one("SELECT cancel_requested FROM sam_job_runs WHERE run_id = $1", &[&run_id]).await?.get(0);
        if cancelled {
            let _ = std::fs::remove_dir_all(&partial);
            return Ok(Result::Cancelled);
        }
        // One load per project: its reports all run on the same saved revision.
        let (current, book, mode) = match store.report_snapshot(&id, &account).await {
            Ok(snapshot) => snapshot,
            Err(error) => {
                skipped.push(Skipped { project_id: id, report: None, reason: error.to_string() });
                continue;
            }
        };
        for record in book {
            index += 1;
            let file = file_name(index, &id, &record.name);
            let (current, name, definition, path) = (current.clone(), record.name.clone(), record.definition.clone(), partial.join(&file));
            let revision = current.revision;
            let made = tokio::task::spawn_blocking(move || shared_reports::export_csv_with_mode(current, &name, &definition, &path, mode))
.await.map_err(|e| e.to_string()).and_then(|r| r);
            match made {
                Ok(JobExport { sha256, bytes, rows, activities, baseline_context, baseline_header, baseline_footer }) => exported.push(Written {
                    project_id: id.clone(), project_revision: revision, report: record.name, report_revision: record.revision, file, sha256, bytes, rows, activities,
                    baseline_context, baseline_header, baseline_footer,
                }),
                Err(reason) => skipped.push(Skipped { project_id: id.clone(), report: Some(record.name), reason }),
            }
        }
    }
    let first_skip = skipped.first().map(|s| format!("{}{}: {}", s.project_id, s.report.as_ref().map(|r| format!(" / {r}")).unwrap_or_default(), s.reason));
    let (done, left) = (exported.len(), skipped.len());
    let manifest = Manifest { format: "sam_report_export_manifest_v1", run_id, exported, skipped };
    let written = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())
.and_then(|bytes| std::fs::write(partial.join("manifest.json"), bytes).map_err(|e| e.to_string()))
.and_then(|()| std::fs::rename(&partial, &finished).map_err(|e| e.to_string()));
    if let Err(message) = written {
        let _ = std::fs::remove_dir_all(&partial);
        return Ok(Result::Failed(format!("The export could not be completed: {message}. Nothing from this run was kept.")));
    }
    let mut note = format!("report-export-{run_id}: exported {done} report(s); skipped {left}.");
    if let Some(first) = first_skip {
        note.push_str(&format!(" First skipped: {}", clip(&first)));
    }
    Ok(Result::Done(note))
}
