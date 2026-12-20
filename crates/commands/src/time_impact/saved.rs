//! Saved Time Impact Analyses: one `time-impact` record per analysis (save, list, open, delete, notes), in the
//! workspace's own database or on the shared server, so a backup or a copy of the workspace carries them and two
//! workspace files never share them. The record holds the update's source and SHA-256 (or workspace project and
//! revision), the fragment, the settings and the notes; opening names a source that has changed. Each body has
//! `"version": 1`; a newer version is refused in plain words and never overwritten. Analyses saved by an older SAM as
//! files in a `time-impact` folder beside the workspace are brought in once when the workspace is first used
//! (`crate::local_records`).
use super::report::{AnalystNote, Report, Request};
use crate::Result;
use crate::local_records::WORKSPACE_SCOPE;
use crate::shared_records::{self as sr, Kind, RecordStore};
use crate::window_analysis::report::Source;
use sam_domain::sha256;
use serde::{Deserialize, Serialize};
use std::path::Path;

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

/// The name an analysis is kept under (file-safe: the file stem locally, the record's name on a shared project).
pub fn clean_name(name: &str) -> Result<String> {
    sam_domain::safe_files::refuse_changed_characters("The analysis name", name, &[' ', '-', '_', '.', '(', ')'])?;
    let clean: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') { c } else { '_' }).collect();
    let clean = clean.trim_matches(|c| c == '.' || c == ' ').to_owned();
    if clean.is_empty() || clean.chars().count() > 80 {
        return Err("Name the analysis with 1 to 80 letters, digits, spaces, dashes, underscores, dots or round brackets; any other character is refused, not changed.".into());
    }
    sam_domain::safe_files::check_name(&clean)?;
    Ok(clean)
}

fn now() -> String {
    let secs = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    chrono::DateTime::from_timestamp(secs, 0).map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default()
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

fn opened_from(saved: SavedAnalysis, workspace: Option<&Path>) -> Result<Opened> {
    let update = &saved.report.update;
    let mut changed = vec![];
    match &update.source {
        Source::File { path: file } => match crate::window_analysis::updates::read_file_bytes(Path::new(file)) {
            Ok(bytes) if sha256(&bytes) != update.source_sha256 => {
                changed.push(ChangedSource { label: update.label.clone(), reason: format!("{file} has changed since the analysis was saved. Run it again to see the result on the file as it is now.") });
            }
            Ok(_) => {}
            Err(_) => changed.push(ChangedSource { label: update.label.clone(), reason: format!("{file} is missing or cannot be read.") }),
        },
        Source::Revision { project_id, revision: Some(r) } => {
            // Without the local store (the browser) there is no workspace to read a revision from.
            #[cfg(not(feature = "local-store"))]
            if workspace.is_some() {
                changed.push(ChangedSource { label: update.label.clone(), reason: format!("Revision {r} of {project_id} is not in this workspace.") });
            }
            #[cfg(feature = "local-store")]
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

// ---- The analyses through the records interface (the local workspace's database, or the shared server) ----

/// The analyses of a store: a local workspace's belong to the workspace as a whole, a shared project's to the project.
fn records_of(store: &RecordStore) -> std::sync::Arc<dyn sr::SharedRecords> {
    store.records(WORKSPACE_SCOPE)
}

/// A saved analysis read from a record: the body is the same JSON on a local workspace and on the shared server.
fn from_record(stored: &sr::Stored) -> Result<SavedAnalysis> {
    let saved: SavedAnalysis = sr::parse_body(Kind::TimeImpact, stored)?;
    if saved.kind != SAVED_KIND {
        return Err(format!("\"{}\" is not a saved Time Impact Analysis.", stored.name));
    }
    if saved.version > SAVED_VERSION {
        return Err(format!("\"{}\" was saved by a newer SAM Scheduler (version {}). Update SAM Scheduler to open it; nothing was changed.", stored.name, saved.version));
    }
    Ok(saved)
}

fn listed_of(saved: SavedAnalysis) -> Listed {
    Listed {
        name: saved.name,
        event: saved.report.event.clone(),
        update_label: saved.report.update.label.clone(),
        delay_days: saved.report.delay.map(|d| d.days),
        saved_at: saved.saved_at,
    }
}

fn missing(clean: &str) -> String {
    format!("There is no saved analysis named \"{clean}\".")
}

/// The saved analyses, by name.
pub fn list_in(store: &RecordStore) -> Result<Vec<Listed>> {
    let mut out: Vec<Listed> = records_of(store).list(Kind::TimeImpact)?.iter().filter_map(|s| from_record(s).ok()).map(listed_of).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Open a saved analysis by name; also returns the revision read, to give back to `save_in` so a change someone else made
/// meanwhile is refused rather than overwritten.
pub fn open_in(store: &RecordStore, name: &str, workspace: Option<&Path>) -> Result<(Opened, Option<i64>)> {
    let clean = clean_name(name)?;
    let stored = records_of(store).read(Kind::TimeImpact, &clean)?.ok_or_else(|| missing(&clean))?;
    Ok((opened_from(from_record(&stored)?, workspace.or_else(|| store.workspace()))?, Some(stored.revision)))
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
/// nothing is written. None replaces whatever is saved now. Notes already saved are kept unless `notes` names others.
/// Returns the revision now stored.
pub fn save_with_request_in(
    store: &RecordStore, name: &str, request: &Request, report: &Report, notes: Option<&[AnalystNote]>, opened_revision: Option<i64>,
) -> Result<Option<i64>> {
    let records = records_of(store);
    let clean = clean_name(name)?;
    // The save refuses the notes it could not write to a workbook later (a bell character) and a note of any length.
    for note in notes.unwrap_or(&[]) {
        sam_domain::safe_files::refuse_disguising_note("The note", &note.text, 5000)?;
    }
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

/// Save a result under its own name (as `save_with_request_in`), through a store. Returns the name it is kept under.
pub fn save_in(store: &RecordStore, report: &Report, opened_revision: Option<i64>) -> Result<String> {
    let clean = clean_name(&report.name)?;
    save_with_request_in(store, &clean, &request_of(report), report, None, opened_revision)?;
    Ok(clean)
}

/// Whether an analysis is already saved under this name (the name is cleaned the way a save cleans it).
pub fn exists_in(store: &RecordStore, name: &str) -> Result<bool> {
    let clean = clean_name(name)?;
    Ok(records_of(store).read(Kind::TimeImpact, &clean)?.is_some())
}

/// Delete a saved analysis by name.
pub fn delete_in(store: &RecordStore, name: &str, opened_revision: Option<i64>) -> Result<()> {
    let clean = clean_name(name)?;
    let records = records_of(store);
    let stored = records.read(Kind::TimeImpact, &clean)?.ok_or_else(|| missing(&clean))?;
    from_record(&stored)?;
    records.delete(Kind::TimeImpact, &clean, opened_revision.unwrap_or(stored.revision))
}

/// Rewrite only the analyst's notes of a saved analysis, by name.
pub fn set_notes_in(store: &RecordStore, name: &str, notes: &[AnalystNote], opened_revision: Option<i64>) -> Result<Option<i64>> {
    let clean = clean_name(name)?;
    let records = records_of(store);
    let stored = records.read(Kind::TimeImpact, &clean)?.ok_or_else(|| missing(&clean))?;
    let mut saved = from_record(&stored)?;
    saved.notes = notes.to_vec();
    saved.report.analyst_notes = notes.to_vec();
    records.write(Kind::TimeImpact, &clean, Some(opened_revision.unwrap_or(stored.revision)), &sr::body_of(&saved)?, None).map(|w| Some(w.revision))
}

/// A digest of what is stored under a name now (its revision and body), none when there is no such analysis; the agent's
/// Preview and Commit use it to tell that the saved analysis is still the one the Preview read.
pub fn stored_digest(store: &RecordStore, name: &str) -> Result<Option<String>> {
    let clean = clean_name(name)?;
    Ok(records_of(store).read(Kind::TimeImpact, &clean)?.map(|s| sam_domain::sha256(format!("{}|{}", s.revision, s.body).as_bytes())))
}
