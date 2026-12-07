//! The record of a built pack: `submissions\<file-safe project id>\<file-safe pack name>\record.json` (version 1) beside
//! the workspace, with a copy of the pack's XER kept beside it. The next pack compares against the newest record, Window
//! Analysis can add one as an update, and Schedule Reports reads `data_date` from it for Progress This Period.
use crate::Result;
use crate::shared_records::{self as sr, Kind, RecordStore};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const RECORD_VERSION: u32 = 1;
pub const RECORD_FILE: &str = "record.json";
/// The copy of the pack's XER kept beside the record.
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
    /// A copy of the pack's schedule file, kept beside this record so the next pack can compare against it.
    pub xer_copy: String,
    /// "9 of 14 checks pass" (the health summary at the time), empty when the report was not run.
    pub health: String,
}

/// The folder one pack's record is kept in.
pub fn dir(workspace: &Path, project_id: &str, name: &str) -> PathBuf {
    super::settings::project_folder(workspace, project_id).join(super::settings::file_safe(name))
}

fn read(path: &Path) -> Option<Record> {
    let bytes = std::fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    if value.get("version").and_then(serde_json::Value::as_u64)? != u64::from(RECORD_VERSION) {
        return None;
    }
    serde_json::from_value(value).ok()
}

/// The recorded packs of a project, newest first (packed time, then data date). A record from a newer SAM or one that
/// cannot be read is left out, never changed.
pub fn list(workspace: &Path, project_id: &str) -> Vec<Record> {
    let Ok(entries) = std::fs::read_dir(super::settings::project_folder(workspace, project_id)) else { return vec![] };
    let mut out: Vec<Record> = entries.flatten().filter_map(|e| read(&e.path().join(RECORD_FILE))).filter(|r| r.project_id == project_id).collect();
    out.sort_by(|a, b| (b.packed_at.as_str(), b.data_date.as_str(), b.name.as_str()).cmp(&(a.packed_at.as_str(), a.data_date.as_str(), a.name.as_str())));
    out
}

/// Whether a pack of this name is already recorded.
pub fn exists(workspace: &Path, project_id: &str, name: &str) -> bool {
    dir(workspace, project_id, name).join(RECORD_FILE).exists()
}

/// Writes the record and the XER copy; refuses when the pack is already recorded.
pub fn save(workspace: &Path, record: &Record, xer: &[u8]) -> Result<PathBuf> {
    let folder = dir(workspace, &record.project_id, &record.name);
    let file = folder.join(RECORD_FILE);
    if file.exists() {
        return Err(format!("{} is already recorded ({}). Choose another name for the pack.", record.name, file.display()));
    }
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut record = record.clone();
    record.version = RECORD_VERSION;
    record.xer_copy = folder.join(XER_COPY).display().to_string();
    crate::write_new(&folder.join(XER_COPY), xer)?;
    let bytes = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
    crate::write_new(&file, &bytes)?;
    Ok(file)
}

// ---- The same records through the records interface (a local workspace's files, or the shared server) ----

fn sort_newest_first(out: &mut [Record]) {
    out.sort_by(|a, b| (b.packed_at.as_str(), b.data_date.as_str(), b.name.as_str()).cmp(&(a.packed_at.as_str(), a.data_date.as_str(), a.name.as_str())));
}

/// The recorded packs of a project, newest first, through a store. On a shared project every person of the team sees
/// the same list; `xer_copy` is empty there (the copy is the record's attached file: see `xer_copy_file_in`).
pub fn list_in(store: &RecordStore, project_id: &str) -> Result<Vec<Record>> {
    match store {
        RecordStore::Local(workspace) => Ok(list(workspace, project_id)),
        RecordStore::Shared(records) => {
            let mut out: Vec<Record> = records
.list(Kind::Submission)?
.iter()
.filter_map(|s| sr::parse_body::<Record>(Kind::Submission, s).ok())
.filter(|r| r.version == RECORD_VERSION && r.project_id == project_id)
.collect();
            sort_newest_first(&mut out);
            Ok(out)
        }
    }
}

/// Whether a pack of this name is already recorded, through a store.
pub fn exists_in(store: &RecordStore, project_id: &str, name: &str) -> Result<bool> {
    match store {
        RecordStore::Local(workspace) => Ok(exists(workspace, project_id, name)),
        RecordStore::Shared(records) => Ok(records.read(Kind::Submission, name)?.is_some_and(|s| sr::parse_body::<Record>(Kind::Submission, &s).is_ok_and(|r| r.project_id == project_id))),
    }
}

/// Record a pack and keep the copy of its schedule file with it; refuses when the pack is already recorded. Returns
/// where it was kept (the record's file locally, "the shared project" on the server).
pub fn save_in(store: &RecordStore, record: &Record, xer: &[u8]) -> Result<String> {
    match store {
        RecordStore::Local(workspace) => save(workspace, record, xer).map(|p| p.display().to_string()),
        RecordStore::Shared(records) => {
            sr::check_name(Kind::Submission, &record.name)?;
            let mut record = record.clone();
            record.version = RECORD_VERSION;
            record.xer_copy = String::new();
            records.write(Kind::Submission, &record.name, None, &sr::body_of(&record)?, Some(xer))?;
            Ok("the shared project".into())
        }
    }
}

/// The schedule copy of a recorded pack as bytes, through a store.
pub fn xer_copy_in(store: &RecordStore, record: &Record) -> Result<Vec<u8>> {
    match store {
        RecordStore::Local(_) => std::fs::read(&record.xer_copy).map_err(|e| format!("{}: {e}", record.xer_copy)),
        RecordStore::Shared(records) => records
.read(Kind::Submission, &record.name)?
.and_then(|s| s.attachment)
.ok_or_else(|| format!("{} is recorded, but the shared project holds no schedule file for it.", record.name)),
    }
}

/// A file holding the schedule copy of a recorded pack: the record's own file locally; on a shared project the copy is
/// written into `folder` (named after the pack) and that file returned, for the places that read a file (the compare, and
/// Window Analysis adding the submission as an update).
pub fn xer_copy_file_in(store: &RecordStore, record: &Record, folder: &Path) -> Result<PathBuf> {
    match store {
        RecordStore::Local(_) => {
            let path = PathBuf::from(&record.xer_copy);
            if record.xer_copy.is_empty() || !path.exists() {
                return Err(format!("{} is recorded, but its schedule file ({}) is not there.", record.name, record.xer_copy));
            }
            Ok(path)
        }
        RecordStore::Shared(_) => {
            let bytes = xer_copy_in(store, record)?;
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            let path = folder.join(format!("{}.xer", super::settings::file_safe(&record.name)));
            std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(path)
        }
    }
}
