//! The record of a built pack: a `submission` record (body version 1, named by the pack) in the workspace's own database,
//! or on the shared server, with a copy of the pack's XER as its attached file. The next pack compares against the newest
//! record, Window Analysis can add one as an update, and Schedule Reports reads `data_date` from it for Progress This
//! Period.
use crate::Result;
use crate::shared_records::{self as sr, Kind, RecordStore};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const RECORD_VERSION: u32 = 1;
/// The name the copy of the pack's XER had in the folder of an older SAM (read when the old folders are brought in).
pub const XER_COPY: &str = "schedule-copy.xer";

/// One file of the pack as recorded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFile {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub version: u32,
    /// "UP04, May 2027".
    pub name: String,
    pub project_id: String,
    /// The update's data date, `YYYY-MM-DD`.
    pub data_date: String,
    /// When the pack was built (local time), `YYYY-MM-DD HH:MM`.
    pub packed_at: String,
    /// The folder the pack was built into.
    pub folder: String,
    pub files: Vec<RecordedFile>,
    /// Empty: the copy of the pack's schedule file is the record's attached file (`xer_copy_in`). Records of an older SAM
    /// held the path of a file beside the workspace here; they are brought into the workspace when it is first used.
    pub xer_copy: String,
    /// "9 of 14 checks pass" (the health summary at the time), empty when the report was not run.
    pub health: String,
}

/// The recorded packs of a project in a local workspace, newest first (packed time, then data date). A record from a newer
/// SAM or one that cannot be read is left out, never changed.
pub fn list(workspace: &Path, project_id: &str) -> Vec<Record> {
    list_in(&RecordStore::local(workspace), project_id).unwrap_or_default()
}

/// Whether a pack of this name is already recorded in a local workspace.
pub fn exists(workspace: &Path, project_id: &str, name: &str) -> bool {
    exists_in(&RecordStore::local(workspace), project_id, name).unwrap_or(false)
}

// ---- The records through the records interface (the local workspace's database, or the shared server) ----

fn sort_newest_first(out: &mut [Record]) {
    out.sort_by(|a, b| (b.packed_at.as_str(), b.data_date.as_str(), b.name.as_str()).cmp(&(a.packed_at.as_str(), a.data_date.as_str(), a.name.as_str())));
}

/// The recorded packs of a project, newest first, through a store. On a shared project every person of the team sees
/// the same list; `xer_copy` is empty there (the copy is the record's attached file: see `xer_copy_file_in`).
pub fn list_in(store: &RecordStore, project_id: &str) -> Result<Vec<Record>> {
    let mut out: Vec<Record> = store
.records(project_id)
.list(Kind::Submission)?
.iter()
.filter_map(|s| sr::parse_body::<Record>(Kind::Submission, s).ok())
.filter(|r| r.version == RECORD_VERSION && r.project_id == project_id)
.collect();
    sort_newest_first(&mut out);
    Ok(out)
}

/// Whether a pack of this name is already recorded, through a store.
pub fn exists_in(store: &RecordStore, project_id: &str, name: &str) -> Result<bool> {
    Ok(store.records(project_id).read(Kind::Submission, name)?.is_some_and(|s| sr::parse_body::<Record>(Kind::Submission, &s).is_ok_and(|r| r.project_id == project_id)))
}

/// Record a pack and keep the copy of its schedule file with it; refuses when the pack is already recorded. Returns
/// where it was kept.
pub fn save_in(store: &RecordStore, record: &Record, xer: &[u8]) -> Result<String> {
    sr::check_name(Kind::Submission, &record.name)?;
    let mut record = record.clone();
    record.version = RECORD_VERSION;
    record.xer_copy = String::new();
    store.records(&record.project_id).write(Kind::Submission, &record.name, None, &sr::body_of(&record)?, Some(xer))?;
    Ok(if store.is_shared() { "the shared project".into() } else { "the workspace".into() })
}

/// The schedule copy of a recorded pack as bytes, through a store.
pub fn xer_copy_in(store: &RecordStore, record: &Record) -> Result<Vec<u8>> {
    store
.records(&record.project_id)
.read(Kind::Submission, &record.name)?
.and_then(|s| s.attachment)
.ok_or_else(|| format!("{} is recorded, but the workspace holds no schedule file for it.", record.name))
}

/// A file holding the schedule copy of a recorded pack: the copy is written into `folder` (named after the pack) and that
/// file returned, for the places that read a file (the compare, and Window Analysis adding the submission as an update).
pub fn xer_copy_file_in(store: &RecordStore, record: &Record, folder: &Path) -> Result<PathBuf> {
    let bytes = xer_copy_in(store, record)?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join(format!("{}.xer", super::settings::file_safe(&record.name)));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}
