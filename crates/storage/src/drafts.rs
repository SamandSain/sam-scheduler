//! Durable desktop drafts (ADMINISTRATION-010-SAM-RECOVERY, desktop half). SAM's own behaviour.
//!
//! A draft is the desktop's uncommitted work, kept in a small file beside the workspace database
//! (`<workspace file name>.drafts/`) so a killed or crashed desktop can offer it back. It is never
//! a saved revision: the project's stored head and history are not touched by anything here.
//!
//! Two kinds exist. A standalone draft holds the whole uncommitted project state and the revision
//! it was made on. A shared-duration draft holds the one pending Original Duration edit of a shared
//! project (what the shared desktop can stage), the server it came from and the revision it was
//! made on. Each file is written to a temporary name, flushed and renamed over the old one, so a
//! stop while writing leaves the previous complete draft (or none), never half of a new one.
use sam_domain::workspace::ProjectState;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const DRAFT_VERSION: u64 = 1;
const STANDALONE: &str = "standalone";
const SHARED_DURATION: &str = "shared-duration";
/// A draft file larger than a stored project plus its wrapper is not read.
const MAX_DRAFT_BYTES: u64 = 17 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct StandaloneDraft {
    pub project_id: String,
    /// The stored revision this work started from.
    pub base_revision: i64,
    pub state: ProjectState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedDurationDraft {
    pub origin: String,
    pub project_id: String,
    /// The shared revision this edit was staged on.
    pub base_revision: i64,
    pub activity_id: String,
    /// Original Duration before the edit and as edited, in whole minutes (the `Hours` unit).
    pub original_minutes: u32,
    pub minutes: u32,
}

/// How a saved draft relates to the project's stored head now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The head is still the revision the draft started from.
    Current,
    /// The head moved on (another save, another client, a restore) since the draft started.
    Stale { head: i64 },
    /// The project is no longer stored.
    ProjectGone,
}

pub fn fit(base_revision: i64, head: Option<i64>) -> Fit {
    match head {
        None => Fit::ProjectGone,
        Some(head) if head == base_revision => Fit::Current,
        Some(head) => Fit::Stale { head },
    }
}

/// The folder that holds a workspace's drafts.
pub fn drafts_dir(workspace: &Path) -> PathBuf {
    let mut name = workspace.file_name().unwrap_or_default().to_os_string();
    name.push(".drafts");
    workspace.with_file_name(name)
}

fn fnv(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn readable(text: &str) -> String {
    text.chars().filter(char::is_ascii_alphanumeric).take(24).collect()
}

pub fn standalone_path(workspace: &Path, project_id: &str) -> PathBuf {
    drafts_dir(workspace).join(format!("standalone-{}-{}.json", readable(project_id), fnv(project_id)))
}

pub fn shared_path(workspace: &Path, origin: &str, project_id: &str) -> PathBuf {
    drafts_dir(workspace).join(format!("shared-{}-{}-{}.json", fnv(origin), readable(project_id), fnv(project_id)))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("A draft needs a folder")?;
    fs::create_dir_all(dir).map_err(|error| format!("Cannot create the draft folder {}: {error}", dir.display()))?;
    let temporary = path.with_extension("json.part");
    let result = (|| {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    result.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("Cannot write the draft {}: {error}", path.display())
    })
}

fn read_value(path: &Path) -> Result<Option<Value>, String> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot read the draft {}: {error}", path.display())),
    };
    if meta.len() > MAX_DRAFT_BYTES {
        return Err(format!("The draft {} is larger than a stored project can be; it was left in place.", path.display()));
    }
    let bytes = fs::read(path).map_err(|error| format!("Cannot read the draft {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes)
.map(Some)
.map_err(|error| format!("The draft {} cannot be read ({error}); it was left in place.", path.display()))
}

fn field<'a>(value: &'a Value, name: &str, path: &Path) -> Result<&'a Value, String> {
    value.get(name).ok_or_else(|| format!("The draft {} has no {name}; it was left in place.", path.display()))
}

fn text(value: &Value, name: &str, path: &Path) -> Result<String, String> {
    field(value, name, path)?
.as_str()
.map(str::to_owned)
.ok_or_else(|| format!("The draft {} has an unreadable {name}; it was left in place.", path.display()))
}

fn number(value: &Value, name: &str, path: &Path) -> Result<i64, String> {
    field(value, name, path)?
.as_i64()
.ok_or_else(|| format!("The draft {} has an unreadable {name}; it was left in place.", path.display()))
}

fn check_header(value: &Value, kind: &str, path: &Path) -> Result<(), String> {
    if value.get("version").and_then(Value::as_u64) != Some(DRAFT_VERSION) || value.get("kind").and_then(Value::as_str) != Some(kind) {
        return Err(format!("The draft {} is not a version {DRAFT_VERSION} {kind} draft; it was left in place.", path.display()));
    }
    Ok(())
}

pub fn write_standalone(workspace: &Path, draft: &StandaloneDraft) -> Result<(), String> {
    let value = json!({
        "version": DRAFT_VERSION,
        "kind": STANDALONE,
        "project_id": draft.project_id,
        "base_revision": draft.base_revision,
        "state": draft.state,
    });
    let bytes = serde_json::to_vec(&value).map_err(|error| error.to_string())?;
    write_atomic(&standalone_path(workspace, &draft.project_id), &bytes)
}

pub fn read_standalone(workspace: &Path, project_id: &str) -> Result<Option<StandaloneDraft>, String> {
    let path = standalone_path(workspace, project_id);
    let Some(value) = read_value(&path)? else { return Ok(None) };
    check_header(&value, STANDALONE, &path)?;
    let stored_id = text(&value, "project_id", &path)?;
    if stored_id != project_id {
        return Err(format!("The draft {} belongs to project {stored_id}; it was left in place.", path.display()));
    }
    let state: ProjectState = serde_json::from_value(field(&value, "state", &path)?.clone())
.map_err(|error| format!("The draft {} holds a project state this build cannot read ({error}); it was left in place.", path.display()))?;
    Ok(Some(StandaloneDraft { project_id: stored_id, base_revision: number(&value, "base_revision", &path)?, state }))
}

pub fn remove_standalone(workspace: &Path, project_id: &str) -> Result<(), String> {
    remove(&standalone_path(workspace, project_id))
}

pub fn write_shared_duration(workspace: &Path, draft: &SharedDurationDraft) -> Result<(), String> {
    let value = json!({
        "version": DRAFT_VERSION,
        "kind": SHARED_DURATION,
        "origin": draft.origin,
        "project_id": draft.project_id,
        "base_revision": draft.base_revision,
        "activity_id": draft.activity_id,
        "original_minutes": draft.original_minutes,
        "minutes": draft.minutes,
    });
    let bytes = serde_json::to_vec(&value).map_err(|error| error.to_string())?;
    write_atomic(&shared_path(workspace, &draft.origin, &draft.project_id), &bytes)
}

pub fn read_shared_duration(workspace: &Path, origin: &str, project_id: &str) -> Result<Option<SharedDurationDraft>, String> {
    let path = shared_path(workspace, origin, project_id);
    let Some(value) = read_value(&path)? else { return Ok(None) };
    check_header(&value, SHARED_DURATION, &path)?;
    let stored_origin = text(&value, "origin", &path)?;
    let stored_id = text(&value, "project_id", &path)?;
    if stored_origin != origin || stored_id != project_id {
        return Err(format!("The draft {} belongs to {stored_id} on {stored_origin}; it was left in place.", path.display()));
    }
    let minutes = |name: &str| -> Result<u32, String> {
        u32::try_from(number(&value, name, &path)?).map_err(|_| format!("The draft {} has an out of range {name}; it was left in place.", path.display()))
    };
    Ok(Some(SharedDurationDraft {
        origin: stored_origin,
        project_id: stored_id,
        base_revision: number(&value, "base_revision", &path)?,
        activity_id: text(&value, "activity_id", &path)?,
        original_minutes: minutes("original_minutes")?,
        minutes: minutes("minutes")?,
    }))
}

pub fn remove_shared_duration(workspace: &Path, origin: &str, project_id: &str) -> Result<(), String> {
    remove(&shared_path(workspace, origin, project_id))
}

fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Cannot remove the draft {}: {error}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("sam-drafts-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn fit_names_current_stale_and_gone() {
        assert_eq!(fit(4, Some(4)), Fit::Current);
        assert_eq!(fit(4, Some(6)), Fit::Stale { head: 6 });
        assert_eq!(fit(4, None), Fit::ProjectGone);
    }

    #[test]
    fn standalone_draft_round_trips_and_is_removed() {
        let root = folder("standalone");
        let workspace = root.join("work.db");
        let draft = StandaloneDraft { project_id: "P1".into(), base_revision: 3, state: crate::tests::sample() };
        assert!(read_standalone(&workspace, "P1").unwrap().is_none());
        write_standalone(&workspace, &draft).unwrap();
        let again = StandaloneDraft { base_revision: 4, ..draft.clone() };
        write_standalone(&workspace, &again).unwrap();
        let read = read_standalone(&workspace, "P1").unwrap().unwrap();
        assert_eq!(read.base_revision, 4);
        assert_eq!(serde_json::to_string(&read.state).unwrap(), serde_json::to_string(&draft.state).unwrap());
        assert!(read_standalone(&workspace, "P2").unwrap().is_none());
        assert!(!standalone_path(&workspace, "P1").with_extension("json.part").exists());
        remove_standalone(&workspace, "P1").unwrap();
        remove_standalone(&workspace, "P1").unwrap();
        assert!(read_standalone(&workspace, "P1").unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn unreadable_drafts_are_reported_and_left_in_place() {
        let root = folder("corrupt");
        let workspace = root.join("work.db");
        let path = standalone_path(&workspace, "P1");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{\"version\":1,\"kind\":\"standalone\",\"project_id\":\"P1\"").unwrap();
        let message = read_standalone(&workspace, "P1").unwrap_err();
        assert!(message.contains("left in place"), "{message}");
        assert!(path.exists());
        fs::write(&path, b"{\"version\":9,\"kind\":\"standalone\"}").unwrap();
        assert!(read_standalone(&workspace, "P1").unwrap_err().contains("version 1"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn shared_duration_draft_round_trips_per_server_and_project() {
        let root = folder("shared");
        let workspace = root.join("work.db");
        let draft = SharedDurationDraft {
            origin: "http://lan:8080".into(),
            project_id: "P1".into(),
            base_revision: 7,
            activity_id: "A100".into(),
            original_minutes: 480,
            minutes: 990,
        };
        write_shared_duration(&workspace, &draft).unwrap();
        assert_eq!(read_shared_duration(&workspace, "http://lan:8080", "P1").unwrap(), Some(draft.clone()));
        assert_eq!(read_shared_duration(&workspace, "http://other:8080", "P1").unwrap(), None);
        remove_shared_duration(&workspace, "http://lan:8080", "P1").unwrap();
        assert_eq!(read_shared_duration(&workspace, "http://lan:8080", "P1").unwrap(), None);
        let _ = fs::remove_dir_all(root);
    }
}
