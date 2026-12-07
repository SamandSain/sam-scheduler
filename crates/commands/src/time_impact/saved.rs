//! Saved Time Impact Analyses: one JSON file per analysis in `<workspace folder>\time-impact\` (save, list, open,
//! delete, notes). Decided: a file beside the workspace, not a database table, because it needs no schema change and an
//! analysis stays with its workspace. The file holds the update's source and SHA-256 (or workspace project and
//! revision), the fragment, the settings and the notes; opening names a source that has changed. Each file has
//! `"version": 1`; a newer version is refused in plain words and never overwritten.
use super::report::{AnalystNote, Report, Request};
use crate::Result;
use crate::shared_records::{self as sr, Kind, RecordStore};
use crate::window_analysis::report::Source;
use sam_domain::sha256;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "time-impact";
pub const SAVED_KIND: &str = "sam_time_impact_saved_v1";
pub const SAVED_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedAnalysis {
    pub kind: String,
    pub version: u32,
    pub name: String,
    /// When it was last saved (UTC, `YYYY-MM-DD HH:MM`).
    pub saved_at: String,
    /// What was asked (the update's source, the fragment, the settings), so the analysis can be run again.
    pub request: Request,
    /// The result when it was saved (it carries the update's fingerprint).
    pub report: Report,
    pub notes: Vec<AnalystNote>,
}

/// One row of the saved analyses list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub path: PathBuf,
    pub name: String,
    pub event: String,
    pub update_label: String,
    pub delay_days: Option<f64>,
    pub saved_at: String,
}

/// A source that is not what the analysis read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangedSource {
    pub label: String,
    pub reason: String,
}

/// A saved analysis as opened.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Opened {
    pub request: Request,
    pub report: Report,
    pub notes: Vec<AnalystNote>,
    /// Sources changed, moved or deleted since the analysis was saved; empty when unchanged.
    pub changed: Vec<ChangedSource>,
}

/// The folder analyses are kept in, beside the workspace file.
pub fn folder(workspace_db: &Path) -> PathBuf {
    workspace_db.parent().map(Path::to_path_buf).unwrap_or_default().join(FOLDER)
}

/// The file an analysis of this name is kept in, inside `folder`.
pub fn path_for(folder: &Path, name: &str) -> Result<PathBuf> {
    Ok(folder.join(format!("{}.json", clean_name(name)?)))
}

/// The name an analysis is kept under (file-safe: the file stem locally, the record's name on a shared project).
pub fn clean_name(name: &str) -> Result<String> {
    let clean: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') { c } else { '_' }).collect();
    let clean = clean.trim_matches(|c| c == '.' || c == ' ').to_owned();
    if clean.is_empty() || clean.chars().count() > 80 {
        return Err("Name the analysis with 1 to 80 letters, digits, spaces, dashes or underscores.".into());
    }
    Ok(clean)
}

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
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("{}: not a saved Time Impact Analysis ({e}).", path.display()))?;
    if value.get("kind").and_then(|k| k.as_str()) != Some(SAVED_KIND) {
        return Err(format!("{}: not a saved Time Impact Analysis.", path.display()));
    }
    let version = value.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0);
    if version > u64::from(SAVED_VERSION) {
        return Err(format!("{}: saved by a newer SAM Scheduler (file version {version}). Update SAM Scheduler to open it; the file was not changed.", path.display()));
    }
    serde_json::from_value(value).map_err(|e| format!("{}: not a saved Time Impact Analysis ({e}).", path.display()))
}

/// Refuse to replace a file a newer version wrote.
fn check_replaceable(path: &Path) -> Result<()> {
    if path.exists() { read(path).map(|_| ()) } else { Ok(()) }
}

/// Save an analysis and its result to `path`, replacing an earlier save of the same name. Notes already in the file are
/// kept unless `notes` names others.
pub fn save_with_request(path: &Path, request: &Request, report: &Report, notes: Option<&[AnalystNote]>) -> Result<()> {
    check_replaceable(path)?;
    let kept = match notes {
        Some(n) => n.to_vec(),
        None => read(path).map(|s| s.notes).unwrap_or_else(|_| report.analyst_notes.clone()),
    };
    let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
    let mut report = report.clone();
    report.analyst_notes = kept.clone();
    write_whole(path, &SavedAnalysis { kind: SAVED_KIND.into(), version: SAVED_VERSION, name, saved_at: now(), request: request.clone(), report, notes: kept })
}

/// The request a report was made from, rebuilt from the report (what the desktop has after a run).
fn request_of(report: &Report) -> Request {
    use super::report::{Fragment, FragmentActivity, FragmentTie};
    Request {
        name: Some(report.name.clone()),
        update: report.update.source.clone(),
        event: report.event.clone(),
        notice_date: report.notice_date.clone(),
        fragment: Fragment {
            activities: report.activities.iter().map(|a| FragmentActivity { id: a.id.clone(), name: a.name.clone(), duration_days: a.duration.days, calendar: Some(a.calendar.clone()) }).collect(),
            ties: report.ties.iter().map(|t| FragmentTie { predecessor: t.predecessor.clone(), successor: t.successor.clone(), tie_type: t.tie_type.clone(), lag_days: t.lag.days }).collect(),
        },
        milestones: report.settings.milestones_chosen.clone(),
        calendar: None,
        import_context: None,
    }
}

/// Save a result into `folder` under its own name (file-safe), replacing an earlier file of that name; returns the file.
pub fn save(folder: &Path, report: &Report) -> Result<PathBuf> {
    let path = path_for(folder, &report.name)?;
    save_with_request(&path, &request_of(report), report, None)?;
    Ok(path)
}

pub fn list(folder: &Path) -> Vec<Listed> {
    let Ok(entries) = std::fs::read_dir(folder) else { return vec![] };
    let mut out: Vec<Listed> = entries
.flatten()
.map(|e| e.path())
.filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
.filter_map(|path| {
            let saved = read(&path).ok()?;
            Some(Listed {
                path,
                name: saved.name,
                event: saved.report.event.clone(),
                update_label: saved.report.update.label.clone(),
                delay_days: saved.report.delay.map(|d| d.days),
                saved_at: saved.saved_at,
            })
        })
.collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Open a saved analysis and name the source if it is no longer what the analysis read. A workspace revision is checked
/// when the workspace is named.
pub fn open(path: &Path, workspace: Option<&Path>) -> Result<Opened> {
    opened_from(read(path)?, workspace)
}

fn opened_from(saved: SavedAnalysis, workspace: Option<&Path>) -> Result<Opened> {
    let update = &saved.report.update;
    let mut changed = vec![];
    match &update.source {
        Source::File { path: file } => match std::fs::read(file) {
            Ok(bytes) if sha256(&bytes) != update.source_sha256 => {
                changed.push(ChangedSource { label: update.label.clone(), reason: format!("{file} has changed since the analysis was saved. Run it again to see the result on the file as it is now.") });
            }
            Ok(_) => {}
            Err(_) => changed.push(ChangedSource { label: update.label.clone(), reason: format!("{file} is missing or cannot be read.") }),
        },
        Source::Revision { project_id, revision: Some(r) } => {
            if let Some(w) = workspace {
                match sam_storage::Workspace::open_read_only(w).and_then(|s| s.revision_payload(project_id, *r)) {
                    Ok(p) if sha256(p.as_bytes()) != update.source_sha256 => {
                        changed.push(ChangedSource { label: update.label.clone(), reason: format!("Revision {r} of {project_id} is not what the analysis read.") });
                    }
                    Ok(_) => {}
                    Err(_) => changed.push(ChangedSource { label: update.label.clone(), reason: format!("Revision {r} of {project_id} is not in this workspace.") }),
                }
            }
        }
        _ => {}
    }
    Ok(Opened { request: saved.request, report: saved.report, notes: saved.notes, changed })
}

/// The saved analysis as the desktop opens it: its result, with a changed source named in the result's notes.
pub type Saved = Opened;

pub fn load(path: &Path, workspace: Option<&Path>) -> Result<Saved> {
    let mut opened = open(path, workspace)?;
    for c in &opened.changed {
        opened.report.notes.push(format!("{}: {}", c.label, c.reason));
    }
    Ok(opened)
}

pub fn delete(path: &Path) -> Result<()> {
    read(path)?;
    std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Rewrite only the analyst's notes of a saved analysis.
pub fn set_notes(path: &Path, notes: &[AnalystNote]) -> Result<()> {
    let mut saved = read(path)?;
    saved.notes = notes.to_vec();
    saved.report.analyst_notes = notes.to_vec();
    write_whole(path, &saved)
}

// ---- The same analyses through the records interface (a local workspace's files, or the shared server) ----

/// A saved analysis read from a shared record: the body is the same JSON as the local file.
fn from_record(stored: &sr::Stored) -> Result<SavedAnalysis> {
    let saved: SavedAnalysis = sr::parse_body(Kind::TimeImpact, stored)?;
    if saved.kind != SAVED_KIND {
        return Err(format!("\"{}\" on the shared project is not a saved Time Impact Analysis.", stored.name));
    }
    if saved.version > SAVED_VERSION {
        return Err(format!("\"{}\" was saved by a newer SAM Scheduler (version {}). Update SAM Scheduler to open it; nothing was changed.", stored.name, saved.version));
    }
    Ok(saved)
}

fn listed_of(saved: SavedAnalysis, path: PathBuf) -> Listed {
    Listed {
        path,
        name: saved.name,
        event: saved.report.event.clone(),
        update_label: saved.report.update.label.clone(),
        delay_days: saved.report.delay.map(|d| d.days),
        saved_at: saved.saved_at,
    }
}

/// The saved analyses of a project, by name. On a shared project `path` is empty: open one by its name.
pub fn list_in(store: &RecordStore) -> Result<Vec<Listed>> {
    match store {
        RecordStore::Local(workspace) => Ok(list(&folder(workspace))),
        RecordStore::Shared(records) => {
            let mut out: Vec<Listed> = records.list(Kind::TimeImpact)?.iter().filter_map(|s| from_record(s).ok()).map(|saved| listed_of(saved, PathBuf::new())).collect();
            out.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(out)
        }
    }
}

/// Open a saved analysis by name; also returns the revision read (a shared project's), to give back to `save_in` so a
/// change someone else made meanwhile is refused rather than overwritten.
pub fn open_in(store: &RecordStore, name: &str, workspace: Option<&Path>) -> Result<(Opened, Option<i64>)> {
    match store {
        RecordStore::Local(db) => Ok((open(&path_for(&folder(db), name)?, workspace.or(Some(db)))?, None)),
        RecordStore::Shared(records) => {
            let clean = clean_name(name)?;
            let stored = records.read(Kind::TimeImpact, &clean)?.ok_or_else(|| format!("There is no saved analysis named \"{clean}\" on this shared project."))?;
            Ok((opened_from(from_record(&stored)?, workspace)?, Some(stored.revision)))
        }
    }
}

/// `load` (the desktop's open: a changed source is named in the result's notes) through a store.
pub fn load_in(store: &RecordStore, name: &str, workspace: Option<&Path>) -> Result<(Saved, Option<i64>)> {
    let (mut opened, revision) = open_in(store, name, workspace)?;
    for c in &opened.changed {
        opened.report.notes.push(format!("{}: {}", c.label, c.reason));
    }
    Ok((opened, revision))
}

/// Save an analysis under `name`, replacing an earlier save of that name. `opened_revision` is the revision this save
/// builds on (from `open_in`): when someone else saved the analysis since, the save is refused in plain words and
/// nothing is written. None replaces whatever is saved now, as a local file does. Notes already saved are kept unless
/// `notes` names others. Returns the revision now stored (None locally).
pub fn save_with_request_in(
    store: &RecordStore, name: &str, request: &Request, report: &Report, notes: Option<&[AnalystNote]>, opened_revision: Option<i64>,
) -> Result<Option<i64>> {
    match store {
        RecordStore::Local(db) => {
            save_with_request(&path_for(&folder(db), name)?, request, report, notes)?;
            Ok(None)
        }
        RecordStore::Shared(records) => {
            let clean = clean_name(name)?;
            let current = records.read(Kind::TimeImpact, &clean)?;
            if let Some(stored) = &current {
                from_record(stored)?;
            }
            let kept = match (notes, &current) {
                (Some(n), _) => n.to_vec(),
                (None, Some(stored)) => from_record(stored).map(|s| s.notes).unwrap_or_else(|_| report.analyst_notes.clone()),
                (None, None) => report.analyst_notes.clone(),
            };
            let mut report = report.clone();
            report.analyst_notes = kept.clone();
            let saved = SavedAnalysis { kind: SAVED_KIND.into(), version: SAVED_VERSION, name: clean.clone(), saved_at: now(), request: request.clone(), report, notes: kept };
            let expected = match opened_revision {
                Some(r) => Some(r),
                None => current.as_ref().map(|c| c.revision),
            };
            records.write(Kind::TimeImpact, &clean, expected, &sr::body_of(&saved)?, None).map(|w| Some(w.revision))
        }
    }
}

/// Save a result under its own name (as `save`), through a store. Returns the name it is kept under.
pub fn save_in(store: &RecordStore, report: &Report, opened_revision: Option<i64>) -> Result<String> {
    let clean = clean_name(&report.name)?;
    save_with_request_in(store, &clean, &request_of(report), report, None, opened_revision)?;
    Ok(clean)
}

/// Delete a saved analysis by name.
pub fn delete_in(store: &RecordStore, name: &str, opened_revision: Option<i64>) -> Result<()> {
    match store {
        RecordStore::Local(db) => delete(&path_for(&folder(db), name)?),
        RecordStore::Shared(records) => {
            let clean = clean_name(name)?;
            let stored = records.read(Kind::TimeImpact, &clean)?.ok_or_else(|| format!("There is no saved analysis named \"{clean}\" on this shared project."))?;
            from_record(&stored)?;
            records.delete(Kind::TimeImpact, &clean, opened_revision.unwrap_or(stored.revision))
        }
    }
}

/// Rewrite only the analyst's notes of a saved analysis, by name.
pub fn set_notes_in(store: &RecordStore, name: &str, notes: &[AnalystNote], opened_revision: Option<i64>) -> Result<Option<i64>> {
    match store {
        RecordStore::Local(db) => {
            set_notes(&path_for(&folder(db), name)?, notes)?;
            Ok(None)
        }
        RecordStore::Shared(records) => {
            let clean = clean_name(name)?;
            let stored = records.read(Kind::TimeImpact, &clean)?.ok_or_else(|| format!("There is no saved analysis named \"{clean}\" on this shared project."))?;
            let mut saved = from_record(&stored)?;
            saved.notes = notes.to_vec();
            saved.report.analyst_notes = notes.to_vec();
            records.write(Kind::TimeImpact, &clean, Some(opened_revision.unwrap_or(stored.revision)), &sr::body_of(&saved)?, None).map(|w| Some(w.revision))
        }
    }
}
