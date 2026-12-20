//! Saved analyses: one `window-analysis` record per analysis in the workspace's own database (save, list, load, delete,
//! copy, set notes), keyed by name and belonging to the workspace as a whole. A backup or a copy of the workspace carries
//! them. Each update's source and SHA-256 are in the record, so loading names a source that changed. Analyses saved by an
//! older SAM as files in a `window-analyses` folder beside the workspace are brought in once when the workspace is first
//! used (`crate::local_records`).
use super::report::{AnalystNote, Report, Source};
use super::Request;
use crate::Result;
use crate::local_records::WORKSPACE_SCOPE;
use crate::shared_records::{self as sr, Kind, RecordStore, SharedRecords};
use sam_domain::sha256;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

pub const SAVED_KIND: &str = "sam_window_analysis_saved_v1";
/// The ending of an analysis file in the folder of an older SAM (read when the old folders are brought in).
pub const SUFFIX: &str = ".window-analysis.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedAnalysis {
    pub kind: String,
    pub name: String,
    /// When it was last run (UTC, `YYYY-MM-DD HH:MM`).
    pub last_run: String,
    /// What was asked, so the analysis can be run again.
    pub request: Request,
    /// The result of the last run; absent for an analysis saved before it ran.
    pub report: Option<Report>,
}

/// One row of the Window Analyses list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    pub project_id: String,
    pub updates: usize,
    pub windows: usize,
    pub last_run: String,
}

/// An update whose source is not what the analysis read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangedSource {
    pub label: String,
    pub reason: String,
}

/// A saved analysis as opened.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Loaded {
    pub request: Request,
    pub report: Option<Report>,
    /// Sources changed, moved or deleted since the last run; empty when all are unchanged.
    pub changed: Vec<ChangedSource>,
}

/// The name an analysis is kept under: 1 to 80 letters, digits, spaces, dashes, underscores or dots.
pub fn clean_name(name: &str) -> Result<String> {
    sam_domain::safe_files::refuse_changed_characters("The analysis name", name, &['-', '_', '.'])?;
    let clean: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' }).collect();
    let clean = clean.trim_matches(|c| c == '.' || c == ' ').to_owned();
    if clean.is_empty() || clean.chars().count() > 80 {
        return Err("Name the analysis with 1 to 80 letters, digits, spaces, dashes, underscores or dots; any other character is refused, not changed.".into());
    }
    sam_domain::safe_files::check_name(&clean)?;
    Ok(clean)
}

/// The time now, UTC, labelled: `YYYY-MM-DD HH:MM UTC`.
fn now() -> String {
    let secs = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    chrono::DateTime::from_timestamp(secs, 0).map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default()
}

/// The workspace's records. Window Analyses belong to a local workspace; the shared server does not hold them.
fn records_of(store: &RecordStore) -> Result<Arc<dyn SharedRecords>> {
    if store.is_shared() {
        return Err("Window Analyses are saved in your own workspace, not on the shared server.".into());
    }
    Ok(store.records(WORKSPACE_SCOPE))
}

fn from_record(stored: &sr::Stored) -> Result<SavedAnalysis> {
    let saved: SavedAnalysis = sr::parse_body(Kind::WindowAnalysis, stored)?;
    if saved.kind != SAVED_KIND {
        return Err(format!("\"{}\" is not a saved Window Analysis.", stored.name));
    }
    Ok(saved)
}

fn read_in(store: &RecordStore, name: &str) -> Result<(String, sr::Stored, SavedAnalysis)> {
    let clean = clean_name(name)?;
    let stored = records_of(store)?.read(Kind::WindowAnalysis, &clean)?.ok_or_else(|| format!("There is no saved Window Analysis named \"{clean}\"."))?;
    let saved = from_record(&stored)?;
    Ok((clean, stored, saved))
}

/// Save an analysis (its request and, once run, its report) under `name`, replacing the one of that name. Returns the
/// name it is kept under.
pub fn save_in(store: &RecordStore, name: &str, request: &Request, report: Option<&Report>) -> Result<String> {
    let clean = clean_name(name)?;
    let records = records_of(store)?;
    let current = records.read(Kind::WindowAnalysis, &clean)?;
    if let Some(stored) = &current {
        from_record(stored)?;
    }
    let shown = request.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| clean.clone());
    let saved = SavedAnalysis { kind: SAVED_KIND.into(), name: shown, last_run: now(), request: request.clone(), report: report.cloned() };
    records.write(Kind::WindowAnalysis, &clean, current.as_ref().map(|c| c.revision), &sr::body_of(&saved)?, None)?;
    Ok(clean)
}

/// Whether an analysis is already saved under this name (the name is cleaned the way a save cleans it).
pub fn exists_in(store: &RecordStore, name: &str) -> Result<bool> {
    let clean = clean_name(name)?;
    Ok(records_of(store)?.read(Kind::WindowAnalysis, &clean)?.is_some())
}

/// The saved analyses, by name.
pub fn list_in(store: &RecordStore) -> Result<Vec<Listed>> {
    let mut out: Vec<Listed> = records_of(store)?
.list(Kind::WindowAnalysis)?
.iter()
.filter_map(|stored| {
            let saved = from_record(stored).ok()?;
            let (project_id, updates, windows) = match &saved.report {
                Some(r) => (r.project_id.clone(), r.summary.updates, r.summary.windows),
                None => (String::new(), saved.request.updates.len(), 0),
            };
            // The listed name is the one it is kept under, so opening, copying and deleting by it always find it.
            Some(Listed { name: stored.name.clone(), project_id, updates, windows, last_run: saved.last_run })
        })
.collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Load a saved analysis and name every update whose source is no longer what it read. A workspace revision is checked
/// when the workspace is named.
pub fn load_in(store: &RecordStore, name: &str, workspace: Option<&Path>) -> Result<(Request, Option<Report>, Vec<ChangedSource>)> {
    let (_, _, saved) = read_in(store, name)?;
    // A workspace revision is read from the local workspace; the browser has none.
    #[cfg(feature = "local-store")]
    let opened = workspace.and_then(|w| sam_storage::Workspace::open_read_only(w).ok());
    #[cfg(not(feature = "local-store"))]
    let _ = workspace;
    let mut changed = vec![];
    for update in saved.report.iter().flat_map(|r| &r.updates) {
        let now = match &update.source {
            Source::File { path } => match super::updates::read_file_bytes(Path::new(path)) {
                Ok(bytes) => Some(sha256(&bytes)),
                Err(_) => {
                    changed.push(ChangedSource { label: update.label.clone(), reason: format!("{path} is missing or cannot be read.") });
                    continue;
                }
            },
            #[cfg(feature = "local-store")]
            Source::Revision { project_id, revision: Some(r) } => opened.as_ref().and_then(|s| s.revision_payload(project_id, *r).ok()).map(|p| sha256(p.as_bytes())),
            _ => None,
        };
        if let Some(now) = now
            && now != update.source_sha256
        {
            changed.push(ChangedSource { label: update.label.clone(), reason: "The file has changed since the analysis was run.".into() });
        }
    }
    Ok((saved.request, saved.report, changed))
}

/// Delete a saved analysis by name.
pub fn delete_in(store: &RecordStore, name: &str) -> Result<()> {
    let (clean, stored, _) = read_in(store, name)?;
    records_of(store)?.delete(Kind::WindowAnalysis, &clean, stored.revision)
}

/// Copy an analysis under a new name ("NAME copy", "NAME copy 2"...); returns the new name.
pub fn copy_in(store: &RecordStore, name: &str) -> Result<String> {
    let (_, _, mut saved) = read_in(store, name)?;
    let records = records_of(store)?;
    let base = format!("{} copy", saved.name);
    let (mut shown, mut n) = (base.clone(), 2);
    while records.read(Kind::WindowAnalysis, &clean_name(&shown)?)?.is_some() {
        shown = format!("{base} {n}");
        n += 1;
    }
    let clean = clean_name(&shown)?;
    saved.name.clone_from(&shown);
    saved.request.name = Some(shown);
    records.write(Kind::WindowAnalysis, &clean, None, &sr::body_of(&saved)?, None)?;
    Ok(clean)
}

/// Rewrite only the analyst's notes (window ID, cause code and note) of a saved analysis, in the request and in the
/// report's windows.
pub fn set_notes_in(store: &RecordStore, name: &str, notes: &[(String, AnalystNote)]) -> Result<()> {
    let (clean, stored, mut saved) = read_in(store, name)?;
    saved.request.notes = notes.to_vec();
    if let Some(report) = &mut saved.report {
        for window in &mut report.windows {
            window.note = notes.iter().find(|(id, _)| *id == window.id).map(|(_, n)| n.clone());
        }
    }
    records_of(store)?.write(Kind::WindowAnalysis, &clean, Some(stored.revision), &sr::body_of(&saved)?, None).map(|_| ())
}
