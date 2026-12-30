//! Unattended XER import and export in one batch (EXCHANGE-015), plus the one-project export the shared
//! server's `xer-export` job uses (CONTROLS-014-SAM-JOBS).
//!
//! A batch is one strict JSON file (`sam_xer_batch_v1`) naming a SQLite workspace and an ordered list of import and
//! export jobs. The whole file is validated before anything runs, so a bad file changes nothing. Each job then runs
//! on the same Session routes as `workspace import-xer`, `import-xer-actions` and `export-xer` /
//! `export-source` / `export-xer-names` / `export-xer-source-edits`; a failed job leaves its own project and file
//! untouched, and the batch carries on unless `stop_on_error` is set (the rest are then reported "skipped"). The
//! log lists every job with the digest and size of the file it read or wrote and the project and revision it
//! touched. Exit codes follow the CLI's convention: 0 every job succeeded, 2 the file or the workspace could not be
//! used (nothing ran), 4 at least one job failed. This is SAM's own specification: The standard batch configuration is not
//! established, so no parity is claimed.
use crate::{Result, Session, xer_import_actions::{ImportAction, import_with_actions}};
use sam_exchange::{TextEncoding, project_import::ImportContext, xml_import};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, path::{Path, PathBuf}};

pub const SCHEMA: &str = "sam_xer_batch_v1";
pub const LOG_SCHEMA: &str = "sam_xer_batch_log_v1";
pub const MAX_JOBS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Route {
    /// The unchanged original file (an imported project only).
    Source,
    /// The ordinary schedule export (a native project needs an export date and a currency).
    Schedule,
    /// Explicitly omit SAM calculation results.
    Inputs,
    /// The original file with only supported name edits written back.
    Names,
    /// The original file with only supported Activity ID and code edits written back.
    ActivityIds,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Job {
    ImportXer {
        id: String,
        file: String,
        encoding: String,
        context: ImportContext,
        /// The project IDs to take from the file; omitted means every project in it.
        #[serde(default)]
        projects: Option<Vec<String>>,
        /// What to do when a selected project is already stored: only `replace` or `create_new` (the default).
        #[serde(default)]
        existing: Option<ImportAction>,
        /// Optional approval from the same import options and destination.
        #[serde(default)]
        preview_sha256: Option<String>,
    },
    ExportXer {
        id: String,
        project: String,
        route: Route,
        #[serde(default)]
        export_date: Option<String>,
        #[serde(default)]
        currency: Option<String>,
        #[serde(default)]
        preview_sha256: Option<String>,
        file: String,
    },
}

impl Job {
    pub fn id(&self) -> &str {
        match self { Job::ImportXer { id, .. } | Job::ExportXer { id, .. } => id }
    }
    fn file(&self) -> &str {
        match self { Job::ImportXer { file, .. } | Job::ExportXer { file, .. } => file }
    }
    fn action(&self) -> &'static str {
        match self { Job::ImportXer { .. } => "import-xer", Job::ExportXer { .. } => "export-xer" }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema: String,
    /// The SQLite workspace file, relative to the folder of the batch file.
    pub workspace: String,
    #[serde(default)]
    pub stop_on_error: bool,
    pub jobs: Vec<Job>,
}

fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// Parse and validate a batch file. Refuses everything that could be known without running a job.
pub fn parse(bytes: &[u8]) -> Result<Config> {
    let config: Config = sam_domain::strict_json::parse(bytes).map_err(|e| format!("Read the batch file: {e}"))?;
    validate(&config)?;
    Ok(config)
}

pub fn validate(config: &Config) -> Result<()> {
    if config.schema != SCHEMA {
        return Err(format!("The batch file's schema is {SCHEMA}."));
    }
    if config.workspace.trim().is_empty() {
        return Err("Name the workspace file.".into());
    }
    if config.jobs.is_empty() || config.jobs.len() > MAX_JOBS {
        return Err(format!("A batch holds 1 to {MAX_JOBS} jobs."));
    }
    let mut ids = BTreeSet::new();
    let mut outputs = BTreeSet::new();
    for job in &config.jobs {
        if !plain_id(job.id()) {
            return Err(format!("Job ID {:?}: use 1 to 64 letters, digits, dot, dash or underscore, starting with a letter or digit.", job.id()));
        }
        if !ids.insert(job.id().to_owned()) {
            return Err(format!("Job ID {} is used twice.", job.id()));
        }
        if job.file().trim().is_empty() {
            return Err(format!("Job {}: name the file.", job.id()));
        }
        match job {
            Job::ImportXer { id, encoding, projects, existing, preview_sha256, .. } => {
                TextEncoding::parse(encoding).map_err(|e| format!("Job {id}: {e}"))?;
                if preview_sha256.as_ref().is_some_and(|hash| hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())) {
                    return Err(format!("Job {id}: preview_sha256 must contain 64 hexadecimal digits."));
                }
                if *existing == Some(ImportAction::Replace) && preview_sha256.is_none() {
                    return Err(format!("Job {id}: replace requires the destination's reviewed preview_sha256."));
                }
                if let Some(list) = projects {
                    let unique: BTreeSet<_> = list.iter().collect();
                    if list.is_empty() || unique.len() != list.len() || list.iter().any(|p| p.trim().is_empty()) {
                        return Err(format!("Job {id}: projects lists one or more distinct project IDs, or is left out for every project."));
                    }
                }
                if matches!(existing, Some(ImportAction::Exclude)) {
                    return Err(format!("Job {id}: existing is replace or create_new; choose the projects to leave out with projects."));
                }
            }
            Job::ExportXer { id, project, route, export_date, currency, preview_sha256, file } => {
                if project.trim().is_empty() {
                    return Err(format!("Job {id}: name the project."));
                }
                if !matches!(route, Route::Schedule | Route::Inputs)
                    && (export_date.is_some() || currency.is_some() || preview_sha256.is_some()) {
                    return Err(format!("Job {id}: export_date, currency and preview_sha256 belong to the schedule and inputs routes."));
                }
                if preview_sha256.as_ref().is_some_and(|hash| hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())) {
                    return Err(format!("Job {id}: preview_sha256 must contain 64 hexadecimal digits."));
                }
                if export_date.is_some() != currency.is_some() {
                    return Err(format!("Job {id}: give export_date and currency together."));
                }
                if !outputs.insert(file.clone()) {
                    return Err(format!("Job {id}: the file {file} is written by another job too."));
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ProjectResult {
    pub project_id: String,
    pub revision: i64,
    /// create_new, replace (import) or export
    pub action: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct JobResult {
    pub id: String,
    pub action: String,
    /// ok, failed or skipped
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub file: String,
    /// SHA-256 and size of the file this job read (import) or wrote (export).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_bytes: Option<usize>,
    pub projects: Vec<ProjectResult>,
    /// Import only: projects in the file the job left out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub import_notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_preview_sha256: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub export_warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Report {
    pub schema: &'static str,
    pub config_sha256: String,
    pub workspace: String,
    pub stop_on_error: bool,
    pub jobs: Vec<JobResult>,
    pub succeeded: usize,
    pub failed: usize,
    pub skipped: usize,
    pub exit_code: u8,
}

fn result(job: &Job, status: &str, error: Option<String>) -> JobResult {
    JobResult {
        id: job.id().into(), action: job.action().into(), status: status.into(), error, file: job.file().into(),
        file_sha256: None, file_bytes: None, projects: vec![], excluded: vec![], import_notes: vec![],
        export_preview_sha256: None, export_warnings: vec![],
    }
}

fn resolve(base: &Path, file: &str) -> PathBuf {
    let path = Path::new(file);
    if path.is_absolute() { path.to_path_buf() } else { base.join(path) }
}

#[cfg(feature = "local-store")]
fn run_import(store: &mut Workspace, base: &Path, job: &Job, out: &mut JobResult) -> Result<()> {
    let Job::ImportXer { file, encoding, context, projects, existing, preview_sha256, .. } = job else { return Err("Not an import job.".into()) };
    let path = resolve(base, file);
    let bytes = crate::read_xer_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() <= sam_exchange::xer_zip::MAX_ARCHIVE_BYTES {
        out.file_sha256 = Some(sam_domain::sha256(&bytes));
        out.file_bytes = Some(bytes.len());
    }
    let previews = crate::preview_workspace_xer_bytes(bytes, TextEncoding::parse(encoding)?, context.clone())?;
    let in_file: Vec<String> = previews.iter().map(|p| p.report.project_id.clone()).collect();
    let action = existing.unwrap_or(ImportAction::CreateNew);
    let mut choices = BTreeMap::new();
    if let Some(selected) = projects {
        if let Some(missing) = selected.iter().find(|p| !in_file.contains(p)) {
            return Err(format!("Project {missing} is not in {file}; the file holds {}.", in_file.join(", ")));
        }
        for id in &in_file {
            choices.insert(id.clone(), if selected.contains(id) { action } else { ImportAction::Exclude });
        }
    } else {
        for id in &in_file { choices.insert(id.clone(), action); }
    }
    out.import_notes = previews.iter().flat_map(|p| p.report.notes.iter().map(|note| format!("{}: {note}", p.report.project_id))).collect();
    let outcome = if let Some(approval) = preview_sha256 {
        crate::xer_import_actions::commit_reviewed(store, previews, &choices, approval)?
    } else {
        import_with_actions(store, previews, &choices)?
    };
    out.projects = outcome.imported.into_iter().map(|p| ProjectResult {
        project_id: p.project_id, revision: p.revision,
        action: match p.action { ImportAction::Replace => "replace", _ => "create_new" }.into(),
    }).collect();
    out.excluded = outcome.excluded;
    Ok(())
}

#[cfg(feature = "local-store")]
fn run_export(store: &Workspace, base: &Path, job: &Job, out: &mut JobResult) -> Result<()> {
    let Job::ExportXer { project, route, export_date, currency, preview_sha256, file, .. } = job else { return Err("Not an export job.".into()) };
    let session = Session::open(store, project)?;
    let path = resolve(base, file);
    if matches!(route, Route::Schedule | Route::Inputs) {
        let (date, currency) = export_fields(&session, export_date.as_deref(), currency.as_deref())?;
        let mode = if *route == Route::Schedule { crate::xer_export::Mode::Calculated } else { crate::xer_export::Mode::Inputs };
        let obs = store.obs()?;
        if let Some(approved) = preview_sha256 {
            let report = session.commit_xer_export(&path, date, currency, Some(&obs), mode, approved)?;
            out.file_sha256 = Some(report.sha256);
            out.file_bytes = Some(report.bytes);
            out.export_warnings = report.warnings;
        } else {
            let preview = session.preview_xer_export(&path, date, currency, Some(&obs), mode)?;
            out.export_preview_sha256 = Some(preview.approval_sha256);
            out.export_warnings = preview.report.warnings;
        }
        out.projects = vec![ProjectResult { project_id: project.clone(), revision: session.revision(),
            action: if preview_sha256.is_some() { "export" } else { "preview" }.into() }];
        return Ok(());
    }
    export_session(&session, *route, None, None, &path)?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    out.file_sha256 = Some(sam_domain::sha256(&bytes));
    out.file_bytes = Some(bytes.len());
    out.projects = vec![ProjectResult { project_id: project.clone(), revision: session.revision(), action: "export".into() }];
    Ok(())
}

/// One export on the route's Session call, with the XML-origin refusal every XER export has.
pub fn export_session(session: &Session, route: Route, date: Option<&str>, currency: Option<&str>, path: &Path) -> Result<()> {
    // A project from a Microsoft Project or SDEF file has no original XER; its schedule is written as any other.
    if !matches!(route, Route::Schedule) {
        session.document().source_xer.as_ref().map_or(Ok(()), xml_import::xer_export_guard)?;
    }
    match route {
        Route::Source => session.export_unchanged_source(path),
        Route::Names => session.export_xer_names(path).map(|_| ()),
        Route::ActivityIds => session.export_xer_source_edits(path).map(|_| ()),
        Route::Schedule => {
            let (date, currency) = export_fields(session, date, currency)?;
            session.export_xer(path, date, currency).map(|_| ())
        }
        Route::Inputs => Err("Inputs-only file export requires the reviewed export route.".into()),
    }
}

fn export_fields<'a>(session: &Session, date: Option<&'a str>, currency: Option<&'a str>) -> Result<(&'a str, &'a str)> {
    if session.document().source_xer.is_some() {
        return Ok((date.unwrap_or_default(), currency.unwrap_or_default()));
    }
    date.zip(currency).ok_or_else(|| "A native project's XER export needs an explicit date and currency.".into())
}

/// Run a validated batch against the workspace. `base` is the folder relative paths resolve against.
#[cfg(feature = "local-store")]
pub fn run(config: &Config, config_bytes: &[u8], base: &Path, store: &mut Workspace) -> Report {
    let mut jobs = Vec::new();
    let mut stopped = false;
    for job in &config.jobs {
        if stopped {
            jobs.push(result(job, "skipped", Some("An earlier job failed and stop_on_error is set.".into())));
            continue;
        }
        let mut out = result(job, "ok", None);
        let outcome = match job {
            Job::ImportXer { .. } => run_import(store, base, job, &mut out),
            Job::ExportXer { .. } => run_export(store, base, job, &mut out),
        };
        if let Err(error) = outcome {
            out.status = "failed".into();
            out.error = Some(error);
            out.projects.clear();
            out.excluded.clear();
            stopped = config.stop_on_error;
        }
        jobs.push(out);
    }
    let count = |s: &str| jobs.iter().filter(|j| j.status == s).count();
    let (succeeded, failed, skipped) = (count("ok"), count("failed"), count("skipped"));
    Report {
        schema: LOG_SCHEMA,
        config_sha256: sam_domain::sha256(config_bytes),
        workspace: config.workspace.clone(),
        stop_on_error: config.stop_on_error,
        jobs, succeeded, failed, skipped,
        exit_code: if failed > 0 { 4 } else { 0 },
    }
}

/// What the shared server's `xer-export` job wrote for one project.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct JobExport {
    pub sha256: String,
    pub bytes: usize,
    pub warnings: Vec<String>,
}

/// Export one shared project's XER for the `xer-export` job: the schedule route for a project that holds its
/// retained source (its saved schedule edits written into that source). A native project has no XER of its own
/// without an export date and currency, so it is refused with the reason; the job records it as skipped.
pub fn export_shared_project(current: crate::lan::ProjectRevision, path: &Path) -> Result<JobExport> {
    let session = Session::from_persisted_state(current.state, current.revision)?;
    if session.document().source_xer.is_none() {
        return Err("A project created in SAM has no retained source file; export it with lan export-xer and an explicit export date and currency.".into());
    }
    let (preview, bytes) = shared_plan(&session, path, None, None)?;
    crate::xer_export::publish(path, &bytes)?;
    Ok(JobExport { sha256: preview.report.sha256, bytes: preview.report.bytes, warnings: preview.report.warnings })
}

pub fn shared_plan(session: &Session, path: &Path, date: Option<&str>, currency: Option<&str>)
    -> Result<(crate::xer_export::Preview, Vec<u8>)> {
    let (date, currency) = export_fields(session, date, currency)?;
    let mode = if session.state().displayed_calculation().is_some() || session.document().source_xer.is_none() {
        crate::xer_export::Mode::Calculated
    } else {
        crate::xer_export::Mode::Inputs
    };
    session.stage_xer_export(path, date, currency, None, mode)
}

pub fn publish_shared_plan(path: &Path, preview: crate::xer_export::Preview, bytes: &[u8]) -> Result<JobExport> {
    if sam_domain::sha256(bytes) != preview.report.sha256 || bytes.len() != preview.report.bytes {
        return Err("The staged XER differs from its export preview.".into());
    }
    crate::xer_export::publish(path, bytes)?;
    Ok(JobExport { sha256: preview.report.sha256, bytes: preview.report.bytes, warnings: preview.report.warnings })
}
