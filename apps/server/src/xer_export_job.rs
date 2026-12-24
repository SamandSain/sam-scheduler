//! The scheduled XER export job (CONTROLS-014-SAM-JOBS, SAM-only; this is not the standard licensed Job Services mode).
//!
//! An `xer-export` job writes, into a new folder `xer-export-<run id>` under `SAM_XER_EXPORT_DIR`, the XER of every
//! shared project that the administrator who last set the job up can read
//! (the project's saved schedule edits written into that source, the same file `lan export-xer... schedule`
//! writes), plus `manifest.json` listing each file's project, revision, SHA-256 and size and each project skipped
//! with its reason. Native projects use explicit SAM_XER_EXPORT_DATE and SAM_XER_EXPORT_CURRENCY.
//! The folder is built under a `.partial-xer-export-` name and renamed when complete, so a
//! stopped server never leaves a half-written export looking finished. The standard job services are not established
//! for standalone Professional, so no parity is claimed.
use crate::{authz::{Need, Privilege}, error::Failure, store::{Account, ProjectAccess, Store}};
use sam_commands::xer_batch;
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
    revision: i64,
    file: String,
    sha256: String,
    bytes: usize,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct Skipped {
    project_id: String,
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

fn file_name(index: usize, project_id: &str) -> String {
    format!("{index:04}-{}.xer", sam_commands::send_project::safe_name(project_id))
}

pub(crate) async fn run(store: &Store, dir: Option<PathBuf>, run_id: i64) -> Result {
    let Some(dir) = dir else {
        return Result::Failed("This server has no XER export folder. Set SAM_XER_EXPORT_DIR for the server and retry.".into());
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
        let projects = client.query(crate::jobs::SCOPED_PROJECTS, &[&run_id]).await?;
        (runner, projects)
    };
    let Some(runner) = runner else {
        return Ok(Result::Failed("The administrator who last set this job up is no longer an enabled account. Edit the job so an enabled administrator owns it.".into()));
    };
    let Some(token_digest) = runner.get::<_, Option<&[u8]>>(1) else {
        return Ok(Result::Failed("The owner of this XER export job needs a service token. Edit the job as an enabled administrator with a service token.".into()));
    };
    let digest: [u8; 32] = token_digest.try_into()
.map_err(|_| Failure::Invariant("Invalid XER export job owner credential digest."))?;
    let account = job_account(runner.get(0), digest);
    let partial = dir.join(format!(".partial-xer-export-{run_id}"));
    let finished = dir.join(format!("xer-export-{run_id}"));
    if finished.exists() {
        return Ok(Result::Failed(format!("The folder {} already exists; an export is never written over another.", finished.display())));
    }
    let _ = std::fs::remove_dir_all(&partial);
    if let Err(e) = std::fs::create_dir_all(&partial) {
        return Ok(Result::Failed(format!("The export folder {} could not be used: {e}", dir.display())));
    }
    let (mut exported, mut skipped) = (Vec::<Written>::new(), Vec::<Skipped>::new());
    for (index, row) in projects.iter().enumerate() {
        let id: String = row.get(0);
        let cancelled: bool = store.pool().get().await?
.query_one("SELECT cancel_requested FROM sam_job_runs WHERE run_id = $1", &[&run_id]).await?.get(0);
        if cancelled {
            let _ = std::fs::remove_dir_all(&partial);
            return Ok(Result::Cancelled);
        }
        let file = file_name(index + 1, &id);
        match export_one(store, &account, &id, &partial.join(&file)).await {
            Ok((revision, out)) => exported.push(Written { project_id: id, revision, file, sha256: out.sha256, bytes: out.bytes, warnings: out.warnings }),
            Err(reason) => skipped.push(Skipped { project_id: id, reason }),
        }
    }
    let first_skip = skipped.first().map(|s| format!("{}: {}", s.project_id, s.reason));
    let (done, left) = (exported.len(), skipped.len());
    let manifest = Manifest { format: "sam_xer_export_manifest_v1", run_id, exported, skipped };
    let written = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())
.and_then(|bytes| std::fs::write(partial.join("manifest.json"), bytes).map_err(|e| e.to_string()))
.and_then(|()| std::fs::rename(&partial, &finished).map_err(|e| e.to_string()));
    if let Err(message) = written {
        let _ = std::fs::remove_dir_all(&partial);
        return Ok(Result::Failed(format!("The export could not be completed: {message}. Nothing from this run was kept.")));
    }
    let mut note = format!("xer-export-{run_id}: exported {done} project(s); skipped {left}.");
    if let Some(first) = first_skip {
        note.push_str(&format!(" First skipped: {}", clip(&first)));
    }
    Ok(Result::Done(note))
}

/// report the project's own export would give; None when there is none or it does not apply.
async fn export_from_base(store: &Store, account: &Account, id: &str, path: &Path) -> Option<std::result::Result<(i64, xer_batch::JobExport), String>> {
    let base = store.load_export_base(id, account).await.ok()??;
    let (revision, destination) = (base.revision, path.to_path_buf());
    let date = crate::settings::var("SAM_XER_EXPORT_DATE").unwrap_or_default();
    let currency = crate::settings::var("SAM_XER_EXPORT_CURRENCY").unwrap_or_default();
    let served = tokio::task::spawn_blocking(move || {
        sam_commands::xer_export::export_from_base(base, &destination, &date, &currency, sam_commands::xer_export::Mode::Calculated, None, None)
    }).await.ok()?;
    let (preview, bytes) = match served {
        Ok(Some(served)) => served,
        Ok(None) => return None,
        Err(reason) => return Some(Err(reason)),
    };
    if store.head_revision(id).await.ok()? != Some(revision) {
        return None;
    }
    let path = path.to_path_buf();
    let out = tokio::task::spawn_blocking(move || xer_batch::publish_shared_plan(&path, preview, &bytes)).await.ok()?;
    Some(out.map(|out| (revision, out)))
}

async fn export_one(store: &Store, account: &Account, id: &str, path: &Path) -> std::result::Result<(i64, xer_batch::JobExport), String> {
    if let Some(served) = export_from_base(store, account, id, path).await {
        return served;
    }
    let current = store.load(id, account, ProjectAccess::FullRead).await.map_err(|e| e.to_string())?.project;
    let revision = current.revision;
    let destination = path.to_path_buf();
    let (preview, bytes) = tokio::task::spawn_blocking(move || {
        let date = crate::settings::var("SAM_XER_EXPORT_DATE");
        let currency = crate::settings::var("SAM_XER_EXPORT_CURRENCY");
        let session = sam_commands::Session::from_persisted_state(current.state, current.revision)?;
        xer_batch::shared_plan(&session, &destination, date.as_deref(), currency.as_deref())
    }).await.map_err(|e| e.to_string())??;
    let head = store.load(id, account, ProjectAccess::FullRead).await.map_err(|e| e.to_string())?.project;
    if head.revision != revision {
        return Err("The project revision changed during XER preview.".into());
    }
    let path = path.to_path_buf();
    let out = tokio::task::spawn_blocking(move || xer_batch::publish_shared_plan(&path, preview, &bytes)).await.map_err(|e| e.to_string())??;
    Ok((revision, out))
}
