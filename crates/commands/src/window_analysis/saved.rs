//! Saved analyses: one JSON file per analysis in `<workspace folder>\window-analyses\` (save, list, load, delete, copy, set
//! notes). Decided: a file beside the workspace, not a database table, because it needs no schema change and an analysis
//! stays with its workspace. Each update's source and SHA-256 are in the file, so loading names a source that changed.
use super::report::{AnalystNote, Report, Source};
use super::Request;
use crate::Result;
use sam_domain::sha256;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "window-analyses";
pub const SAVED_KIND: &str = "sam_window_analysis_saved_v1";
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
    pub path: PathBuf,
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

/// The folder analyses are kept in, beside the workspace file.
pub fn folder(workspace_db: &Path) -> PathBuf {
    workspace_db.parent().map(Path::to_path_buf).unwrap_or_default().join(FOLDER)
}

/// The file an analysis of this name is kept in, inside `folder`.
pub fn path_for(folder: &Path, name: &str) -> Result<PathBuf> {
    let clean: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' }).collect();
    let clean = clean.trim_matches(|c| c == '.' || c == ' ').to_owned();
    if clean.is_empty() || clean.chars().count() > 80 {
        return Err("Name the analysis with 1 to 80 letters, digits, spaces, dashes or underscores.".into());
    }
    Ok(folder.join(format!("{clean}{SUFFIX}")))
}

/// The time now, UTC, `YYYY-MM-DD HH:MM`.
fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    chrono::DateTime::from_timestamp(secs, 0).map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

fn write_whole(path: &Path, saved: &SavedAnalysis) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let bytes = serde_json::to_vec_pretty(saved).map_err(|e| e.to_string())?;
    // Written whole beside the target and renamed into place, so an interrupted save never leaves half an analysis.
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, &bytes).map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("{}: {e}", path.display())
    })
}

fn read(path: &Path) -> Result<SavedAnalysis> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let saved: SavedAnalysis = serde_json::from_slice(&bytes).map_err(|e| format!("{}: not a saved Window Analysis ({e}).", path.display()))?;
    if saved.kind != SAVED_KIND {
        return Err(format!("{}: not a saved Window Analysis.", path.display()));
    }
    Ok(saved)
}

/// Save an analysis (its request and, once run, its report) to `path`, replacing the file there.
pub fn save(path: &Path, request: &Request, report: Option<&Report>) -> Result<()> {
    let name = request.name.clone().filter(|n| !n.trim().is_empty()).or_else(|| path.file_name().and_then(|n| n.to_str()).map(|n| n.trim_end_matches(SUFFIX).to_owned())).unwrap_or_default();
    write_whole(path, &SavedAnalysis { kind: SAVED_KIND.into(), name, last_run: now(), request: request.clone(), report: report.cloned() })
}

pub fn list(folder: &Path) -> Vec<Listed> {
    let Ok(entries) = std::fs::read_dir(folder) else { return vec![] };
    let mut out: Vec<Listed> = entries
.flatten()
.map(|e| e.path())
.filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(SUFFIX)))
.filter_map(|path| {
            let saved = read(&path).ok()?;
            let (project_id, updates, windows) = match &saved.report {
                Some(r) => (r.project_id.clone(), r.summary.updates, r.summary.windows),
                None => (String::new(), saved.request.updates.len(), 0),
            };
            Some(Listed { path, name: saved.name, project_id, updates, windows, last_run: saved.last_run })
        })
.collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Load a saved analysis and name every update whose source is no longer what it read. A workspace revision is checked
/// when the workspace is named.
pub fn load(path: &Path, workspace: Option<&Path>) -> Result<(Request, Option<Report>, Vec<ChangedSource>)> {
    let saved = read(path)?;
    let store = workspace.and_then(|w| sam_storage::Workspace::open(w).ok());
    let mut changed = vec![];
    for update in saved.report.iter().flat_map(|r| &r.updates) {
        let now = match &update.source {
            Source::File { path } => match std::fs::read(path) {
                Ok(bytes) => Some(sha256(&bytes)),
                Err(_) => {
                    changed.push(ChangedSource { label: update.label.clone(), reason: format!("{path} is missing or cannot be read.") });
                    continue;
                }
            },
            Source::Revision { project_id, revision: Some(r) } => store.as_ref().and_then(|s| s.revision_payload(project_id, *r).ok()).map(|p| sha256(p.as_bytes())),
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

pub fn delete(path: &Path) -> Result<()> {
    read(path)?;
    std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Copy an analysis beside itself under a new name ("NAME copy", "NAME copy 2"...); returns the new file.
pub fn copy(path: &Path) -> Result<PathBuf> {
    let mut saved = read(path)?;
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let base = format!("{} copy", saved.name);
    let (mut name, mut n) = (base.clone(), 2);
    let mut target = path_for(&folder, &name)?;
    while target.exists() {
        name = format!("{base} {n}");
        n += 1;
        target = path_for(&folder, &name)?;
    }
    saved.name.clone_from(&name);
    saved.request.name = Some(name);
    write_whole(&target, &saved)?;
    Ok(target)
}

/// Rewrite only the analyst's notes (window ID, cause code and note) of a saved analysis, in the request and in the
/// report's windows.
pub fn set_notes(path: &Path, notes: &[(String, AnalystNote)]) -> Result<()> {
    let mut saved = read(path)?;
    saved.request.notes = notes.to_vec();
    if let Some(report) = &mut saved.report {
        for window in &mut report.windows {
            window.note = notes.iter().find(|(id, _)| *id == window.id).map(|(_, n)| n.clone());
        }
    }
    write_whole(path, &saved)
}
