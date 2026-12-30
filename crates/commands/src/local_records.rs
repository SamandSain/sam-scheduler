//! A local workspace keeps its records in its own database (r34, audit findings 1, 2 and 9), through the same
//! `SharedRecords` interface a project on the shared server uses, so local and shared behave the same: the same
//! `plan_write` / `plan_delete` rules, the same refusals in plain words, the same revision numbers. Records of a project
//! are keyed by the project's ID; the records that belong to the whole workspace (saved Time Impact Analyses and Window
//! Analyses) are keyed by `WORKSPACE_SCOPE`.
//!
//! One difference is on purpose: the shared server limits a request to 16 MiB, so it keeps a body up to 2 MiB and an
//! attached file up to 10 MiB. A local workspace has no request to bound, so it keeps larger ones (the limits below)
//! rather than refusing a pack whose schedule file is a little over 10 MiB, which it kept before.
//!
//! Folders of an older SAM beside the workspace (`schedule-health`, `time-impact`, `submissions`, `window-analyses`) are
//! brought into the database once, the first time the workspace is used by this SAM; the old files are left as they were.
/// The "project" of a record that belongs to the whole workspace.
pub const WORKSPACE_SCOPE: &str = "";
/// The largest body a local workspace keeps, in bytes.
pub const LOCAL_MAX_BODY_BYTES: usize = 256 * 1024 * 1024;
/// The largest attached file (a submission's schedule copy) a local workspace keeps, in bytes.
pub const LOCAL_MAX_ATTACHMENT_BYTES: usize = 512 * 1024 * 1024;

// The records live in a local workspace's database (sam-storage); the browser build has no local workspace.
#[cfg(feature = "local-store")]
pub use local::*;
#[cfg(not(feature = "local-store"))]
pub use browser::LocalRecords;

#[cfg(feature = "local-store")]
mod local {
use super::{LOCAL_MAX_ATTACHMENT_BYTES, LOCAL_MAX_BODY_BYTES, WORKSPACE_SCOPE};
use crate::Result;
use crate::shared_records::{self as sr, Current, DeleteRequest, Kind, SharedRecords, Stored, Write, WriteRequest};
use sam_storage::Workspace;
use sam_storage::records::{META_SIDE_FOLDERS, RecordDecision, RecordMeta, RecordNew, RecordRow};
use std::path::{Path, PathBuf};

/// One project's (or the whole workspace's) records in a local workspace's database.
#[derive(Clone, Debug)]
pub struct LocalRecords {
    workspace: PathBuf,
    project: String,
}

impl LocalRecords {
    /// The records of `project` in the workspace file. Use `WORKSPACE_SCOPE` for the workspace's own records.
    pub fn new(workspace: &Path, project: &str) -> Self {
        Self { workspace: workspace.to_path_buf(), project: project.to_owned() }
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    /// The workspace opened for records; the first time this SAM uses it, the old side folders are brought in.
    fn open(&self) -> Result<Workspace> {
        let store = Workspace::open_for_records(&self.workspace).map_err(|e| format!("{}: {e}", self.workspace.display()))?;
        // Bringing the old folders in never stops the work in hand: a problem is said once per use and the old files stay.
        if let Err(e) = bring_in_side_folders(&store) {
            eprintln!("SAM Scheduler could not copy the saved work kept in folders beside {} into the workspace yet ({e}). The old files were not changed.", self.workspace.display());
        }
        if let Err(e) = store.bring_records_of_renamed_projects() {
            eprintln!("SAM Scheduler could not give the saved work of a renamed project its new ID in {} yet ({e}). Nothing was changed.", self.workspace.display());
        }
        Ok(store)
    }
}

fn stored_of(row: RecordRow) -> Result<Stored> {
    let body = serde_json::from_str(&row.body).map_err(|e| format!("{} \"{}\" is not readable ({e}).", sr_label(&row.kind), row.name))?;
    Ok(Stored {
        name: row.name,
        revision: row.revision,
        updated_by: row.updated_by,
        updated_at: row.updated_at,
        body,
        attachment_bytes: row.attachment_bytes,
        attachment: row.attachment,
    })
}

fn sr_label(kind: &str) -> String {
    let label = Kind::parse_local(kind).map_or("The record", Kind::label);
    let mut chars = label.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

fn current_of(meta: Option<&RecordMeta>) -> Option<Current> {
    meta.map(|m| Current { revision: m.revision, updated_by: m.updated_by.clone(), updated_at: m.updated_at.clone() })
}

fn refuse(refusal: sr::Refusal) -> String {
    match refusal {
        sr::Refusal::Invalid(m) => m,
        sr::Refusal::Stale { message, .. } => message,
    }
}

impl SharedRecords for LocalRecords {
    fn list(&self, kind: Kind) -> Result<Vec<Stored>> {
        // A workspace that cannot be opened for writing (a read only file) is still listed.
        let store = match self.open() {
            Ok(store) => store,
            Err(e) => Workspace::open_read_only(&self.workspace).map_err(|_| e)?,
        };
        store.records_list(&self.project, kind.as_str())?.into_iter().map(stored_of).collect()
    }

    fn read(&self, kind: Kind, name: &str) -> Result<Option<Stored>> {
        let store = match self.open() {
            Ok(store) => store,
            Err(e) => Workspace::open_read_only(&self.workspace).map_err(|_| e)?,
        };
        store.record_read(&self.project, kind.as_str(), name)?.map(stored_of).transpose()
    }

    fn write(&self, kind: Kind, name: &str, expected_revision: Option<i64>, body: &serde_json::Value, attachment: Option<&[u8]>) -> Result<Stored> {
        if attachment.is_some() && !kind.takes_attachment() {
            return Err(format!("{} keeps no attached file.", sr_label(kind.as_str())));
        }
        if let Some(bytes) = attachment
            && bytes.len() > LOCAL_MAX_ATTACHMENT_BYTES
        {
            return Err(format!("The schedule copy is larger than this workspace keeps ({} MB). Nothing was saved.", LOCAL_MAX_ATTACHMENT_BYTES / (1024 * 1024)));
        }
        let store = self.open()?;
        let request = WriteRequest { kind, name: name.to_owned(), expected_revision, body: body.clone(), attachment_base64: None };
        let row = store.record_change(&self.project, kind.as_str(), name, |meta| {
            let current = current_of(meta);
            // The attached file is kept as it is (not re-encoded): the rules that decide a write are the planner's.
            let Write::Put { revision, body, .. } = sr::plan_write_limits(current.as_ref(), &request, LOCAL_MAX_BODY_BYTES, LOCAL_MAX_ATTACHMENT_BYTES).map_err(refuse)? else {
                return Err("Not a write.".to_owned());
            };
            Ok(RecordDecision::Put(RecordNew {
                revision,
                updated_by: sam_storage::locks::local_actor(),
                updated_at: sr::now(),
                body: serde_json::to_string(&body).map_err(|e| e.to_string())?,
                attachment: attachment.map(<[u8]>::to_vec),
            }))
        })?;
        stored_of(row.ok_or("The record was not written.")?)
    }

    fn delete(&self, kind: Kind, name: &str, expected_revision: i64) -> Result<()> {
        let store = self.open()?;
        let request = DeleteRequest { kind, name: name.to_owned(), expected_revision };
        store.record_change(&self.project, kind.as_str(), name, |meta| {
            sr::plan_delete(current_of(meta).as_ref(), &request).map_err(refuse)?;
            Ok(RecordDecision::Delete)
        })?;
        Ok(())
    }
}

// ---- The old side folders, brought in once ----

/// The words a person reads after the old folders were brought in; none when this workspace has not been brought in.
pub fn side_folders_note(workspace: &Path) -> Option<String> {
    let store = Workspace::open_read_only(workspace).ok()?;
    store.meta_get(META_SIDE_FOLDERS).ok().flatten().filter(|n| !n.is_empty())
}

fn json_files(folder: &Path, suffix: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else { return vec![] };
    let mut out: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(suffix))).collect();
    out.sort();
    out
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Whether this workspace holds a record of this kind for this project.
fn holds(store: &Workspace, project: &str, kind: Kind) -> Result<bool> {
    Ok(!store.records_list(project, kind.as_str())?.is_empty())
}

/// Keep a record brought in from an old file, unless the workspace has a record of that name (never replaces one).
fn keep(store: &Workspace, project: &str, kind: Kind, name: &str, body: &serde_json::Value, attachment: Option<Vec<u8>>) -> Result<bool> {
    if sr::check_name(kind, name).is_err() {
        return Ok(false); // a name this SAM would not accept stays in the old folder
    }
    let text = serde_json::to_string(body).map_err(|e| e.to_string())?;
    let mut written = false;
    let outcome = store.record_change(project, kind.as_str(), name, |meta| {
        if meta.is_some() {
            return Err("exists".to_owned());
        }
        written = true;
        Ok(RecordDecision::Put(RecordNew { revision: 1, updated_by: sam_storage::locks::local_actor(), updated_at: sr::now(), body: text, attachment }))
    });
    match outcome {
        Ok(_) => Ok(written),
        Err(e) if e == "exists" => Ok(false),
        Err(e) => Err(e),
    }
}

/// Bring the folders of an older SAM beside the workspace into its database, once. A kind is brought in for a project
/// only when the workspace holds no record of that kind for it yet. The old files are never changed or removed, so an
/// older SAM still reads them. Returns the note for the person when something was brought in.
pub fn bring_in_side_folders(store: &Workspace) -> Result<Option<String>> {
    if store.meta_get(META_SIDE_FOLDERS)?.is_some() {
        return Ok(None);
    }
    let beside = store.path().parent().map(Path::to_path_buf).unwrap_or_default();
    let dirs = ["schedule-health", "time-impact", "submissions", "window-analyses"].map(|d| beside.join(d));
    if !dirs.iter().any(|d| d.is_dir()) {
        return Ok(None);
    }
    let (mut marks, mut settings, mut submissions, mut analyses, mut windows, mut skipped) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for project in store.list()? {
        let id = project.id;
        // Schedule Health's deliberate marks.
        let safe: String = id.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).collect();
        if let Some(value) = read_json(&beside.join("schedule-health").join(format!("{safe}.json"))) {
            let usable = value.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0) <= sr::BODY_VERSION && value.get("project").and_then(|p| p.as_str()) == Some(id.as_str());
            if !usable {
                skipped += 1;
            } else if !holds(store, &id, Kind::HealthMarks)? && keep(store, &id, Kind::HealthMarks, sr::MARKS_NAME, &value, None)? {
                marks += 1;
            }
        }
        // The pack settings and the submission records, with the copy of each submitted schedule.
        let pack = beside.join("submissions").join(crate::submission_pack::settings::file_safe(&id));
        if let Some(value) = read_json(&pack.join("pack-settings.json")) {
            if value.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0) > sr::BODY_VERSION {
                skipped += 1;
            } else if !holds(store, &id, Kind::PackSettings)? && keep(store, &id, Kind::PackSettings, sr::SETTINGS_NAME, &value, None)? {
                settings += 1;
            }
        }
        if pack.is_dir() && !holds(store, &id, Kind::Submission)? {
            let mut folders: Vec<PathBuf> = std::fs::read_dir(&pack).map(|e| e.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
            folders.sort();
            for folder in folders {
                let Some(mut value) = read_json(&folder.join("record.json")) else { continue };
                let readable = value.get("version").and_then(serde_json::Value::as_u64) == Some(1) && value.get("project_id").and_then(|p| p.as_str()) == Some(id.as_str());
                let Some(name) = value.get("name").and_then(|n| n.as_str()).map(str::to_owned).filter(|_| readable) else {
                    skipped += 1;
                    continue;
                };
                let copy = value.get("xer_copy").and_then(|c| c.as_str()).filter(|c| !c.is_empty()).map(PathBuf::from).filter(|p| p.is_file()).unwrap_or_else(|| folder.join(crate::submission_pack::record::XER_COPY));
                let bytes = std::fs::read(&copy).ok();
                if let Some(object) = value.as_object_mut() {
                    object.insert("xer_copy".into(), serde_json::Value::String(String::new()));
                }
                if keep(store, &id, Kind::Submission, &name, &value, bytes)? {
                    submissions += 1;
                }
            }
        }
    }
    // Saved analyses belong to the workspace as a whole, not to one project.
    if !holds(store, WORKSPACE_SCOPE, Kind::TimeImpact)? {
        for file in json_files(&beside.join("time-impact"), ".json") {
            let (Some(value), Some(stem)) = (read_json(&file), file.file_stem().and_then(|s| s.to_str())) else { continue };
            let usable = value.get("kind").and_then(|k| k.as_str()) == Some(crate::time_impact::saved::SAVED_KIND) && value.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0) <= u64::from(crate::time_impact::saved::SAVED_VERSION);
            if !usable {
                skipped += 1;
            } else if keep(store, WORKSPACE_SCOPE, Kind::TimeImpact, stem, &value, None)? {
                analyses += 1;
            }
        }
    }
    if !holds(store, WORKSPACE_SCOPE, Kind::WindowAnalysis)? {
        for file in json_files(&beside.join("window-analyses"), crate::window_analysis::saved::SUFFIX) {
            let (Some(value), Some(stem)) = (read_json(&file), file.file_name().and_then(|s| s.to_str()).map(|n| n.trim_end_matches(crate::window_analysis::saved::SUFFIX))) else { continue };
            if value.get("kind").and_then(|k| k.as_str()) != Some(crate::window_analysis::saved::SAVED_KIND) {
                skipped += 1;
            } else if keep(store, WORKSPACE_SCOPE, Kind::WindowAnalysis, stem, &value, None)? {
                windows += 1;
            }
        }
    }
    let total = marks + settings + submissions + analyses + windows;
    let mut note = String::new();
    if total > 0 {
        note = format!(
            "SAM Scheduler moved the saved work that was kept in folders beside this workspace into the workspace file itself ({marks} deliberate-mark list(s), {settings} pack setting(s), {submissions} submission record(s), {analyses} Time Impact Analysis/Analyses, {windows} Window Analysis/Analyses). \
             Backups and copies of the workspace now carry it. The old folders were not changed or removed, so an older SAM Scheduler still reads them. \
             If two workspace files shared one folder, each now holds its own copy of what the folder held, and they are separate from now on."
);
        if skipped > 0 {
            note.push_str(&format!(" {skipped} old file(s) could not be read by this SAM Scheduler (saved by a newer one or damaged) and were left where they are."));
        }
    }
    store.meta_set(META_SIDE_FOLDERS, &note)?;
    if !note.is_empty() {
        eprintln!("{note}");
        return Ok(Some(note));
    }
    Ok(None)
}
}

/// The browser build: no local workspace, so a local store answers that in plain words (a shared project's records are
/// the server's, through `RecordStore::Shared`).
#[cfg(not(feature = "local-store"))]
mod browser {
    use crate::Result;
    use crate::shared_records::{Kind, SharedRecords, Stored};
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;


    #[derive(Clone, Debug)]
    pub struct LocalRecords {
        workspace: PathBuf,
        project: String,
    }

    /// The browser has no workspace file: a project's records (saved analyses, health marks, submissions) are kept in
    /// this page's memory while it is open (19 Dec 2026: the browser try-out's Schedule refused with "There is no local
    /// workspace in the browser"). A company server's records go through `RecordStore::Shared` as before.
    type Key = (String, String, Kind, String);
    static RECORDS: Mutex<BTreeMap<Key, Stored>> = Mutex::new(BTreeMap::new());

    impl LocalRecords {
        pub fn new(workspace: &Path, project: &str) -> Self {
            LocalRecords { workspace: workspace.to_path_buf(), project: project.to_owned() }
        }

        pub fn workspace(&self) -> &Path {
            &self.workspace
        }

        fn key(&self, kind: Kind, name: &str) -> Key {
            (self.workspace.display().to_string(), self.project.clone(), kind, name.to_owned())
        }
    }

    fn records() -> std::sync::MutexGuard<'static, BTreeMap<Key, Stored>> {
        RECORDS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    impl SharedRecords for LocalRecords {
        fn list(&self, kind: Kind) -> Result<Vec<Stored>> {
            let (workspace, project) = (self.workspace.display().to_string(), self.project.clone());
            Ok(records()
.iter()
.filter(|((w, p, k, _), _)| *w == workspace && *p == project && *k == kind)
.map(|(_, stored)| Stored { attachment: None, ..stored.clone() })
.collect())
        }
        fn read(&self, kind: Kind, name: &str) -> Result<Option<Stored>> {
            Ok(records().get(&self.key(kind, name)).cloned())
        }
        fn write(&self, kind: Kind, name: &str, expected_revision: Option<i64>, body: &serde_json::Value, attachment: Option<&[u8]>) -> Result<Stored> {
            let mut all = records();
            let key = self.key(kind, name);
            let revision = match (all.get(&key), expected_revision) {
                (None, None) => 1,
                (Some(_), None) => return Err(format!("{name} already exists. Nothing was saved.").into()),
                (Some(old), Some(expected)) if old.revision == expected => old.revision + 1,
                (Some(_), Some(_)) => return Err(format!("{name} was changed since it was read. Nothing was saved.").into()),
                (None, Some(_)) => return Err(format!("{name} is no longer there. Nothing was saved.").into()),
            };
            let stored = Stored {
                name: name.to_owned(),
                revision,
                updated_by: "you".into(),
                updated_at: String::new(),
                body: body.clone(),
                attachment_bytes: attachment.map_or(0, |a| a.len() as u64),
                attachment: attachment.map(<[u8]>::to_vec),
            };
            all.insert(key, stored.clone());
            Ok(stored)
        }
        fn delete(&self, kind: Kind, name: &str, expected_revision: i64) -> Result<()> {
            let mut all = records();
            let key = self.key(kind, name);
            match all.get(&key) {
                Some(old) if old.revision == expected_revision => {
                    all.remove(&key);
                    Ok(())
                }
                Some(_) => Err(format!("{name} was changed since it was read. Nothing was deleted.").into()),
                None => Err(format!("{name} is no longer there.").into()),
            }
        }
    }
}
