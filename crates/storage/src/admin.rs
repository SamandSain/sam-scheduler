//! Workspace administration. SAM's own specification after
//! The 22.12 release's database administration help (standalone database creation, upgrade and backup), not an observed
//! capture.
//!
//! - Schema status: the workspace's schema version, the newest this build knows and the upgrades still to run.
//! - Upgrade: a consistent backup to a new file first, then every pending schema step in one immediate
//!   transaction; a stop part way leaves the old schema (the transaction rolls back) and the backup.
//! - Rotated backup: a consistent backup named `<workspace stem>-<first 8 of the workspace ID>-YYYYMMDD-HHMMSS.sambackup`
//!   in a chosen folder, keeping the newest `keep` of that workspace's rotated backups there and removing older ones.
//!   Only a backup whose own workspace ID (read from the file) is this workspace's is ever removed; one made by an older
//!   SAM, with no ID, is left in place and counted.
//! - Single-project restore: a project's head from a backup workspace becomes a new revision of the same project
//!   here (history is kept, so the restore itself can be undone by restoring the earlier revision), or a new
//!   project when this workspace does not hold it.
use super::{EXPORT_BASE_SCHEMA, GLOBAL_CALENDAR_SCHEMA, PACKED_HISTORY_SCHEMA, RECORDS_SCHEMA, XER_SOURCE_LIMIT_SCHEMA, XER_SOURCE_SCHEMA, Workspace, error};
use rusqlite::{Transaction, TransactionBehavior};
use std::path::{Path, PathBuf};

/// The newest schema this build writes.
pub const LATEST_SCHEMA: i32 = RECORDS_SCHEMA;

/// One schema step: the version it reaches and what it adds.
const STEPS: [(i32, &str, &str); 6] = [(
    GLOBAL_CALENDAR_SCHEMA,
    "Global calendars with project bindings (older SAM builds refuse an upgraded workspace)",
    "CREATE TABLE IF NOT EXISTS global_calendar_heads(id TEXT PRIMARY KEY NOT NULL,revision INTEGER NOT NULL,payload TEXT NOT NULL,sha256 TEXT NOT NULL) STRICT; \
     CREATE TABLE IF NOT EXISTS global_calendar_revisions(id TEXT NOT NULL,revision INTEGER NOT NULL,payload TEXT NOT NULL,sha256 TEXT NOT NULL,PRIMARY KEY(id,revision)) STRICT;",
), (
    XER_SOURCE_SCHEMA,
    "Shared retained XER bytes with immutable per-revision references",
    include_str!("../migrations/003-xer-sources.sql"),
), (
    XER_SOURCE_LIMIT_SCHEMA,
    "Retained XER sources up to 256 MiB (older SAM builds refuse an upgraded workspace)",
    include_str!("../migrations/004-xer-source-limit.sql"),
), (
    PACKED_HISTORY_SCHEMA,
    "Large history rows stored deflated (older SAM builds refuse an upgraded workspace)",
    "SELECT 1;",
), (
    EXPORT_BASE_SCHEMA,
    "Stored export base: the XER file of a scheduled imported project, kept beside its revision (older SAM builds refuse an upgraded workspace)",
    "CREATE TABLE IF NOT EXISTS export_base(project_id TEXT PRIMARY KEY NOT NULL,revision INTEGER NOT NULL,head_sha256 TEXT NOT NULL,obs_sha256 TEXT NOT NULL,engine_sha256 TEXT NOT NULL,mode TEXT NOT NULL,version TEXT NOT NULL,state_digest TEXT NOT NULL,report TEXT NOT NULL,bytes_sha256 TEXT NOT NULL,bytes BLOB NOT NULL) STRICT;",
), (
    RECORDS_SCHEMA,
    "Submissions, saved analyses, deliberate marks and pack settings kept in the workspace itself, with the workspace's permanent ID (older SAM builds refuse an upgraded workspace)",
    super::records::RECORDS_SQL,
)];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SchemaStatus {
    pub version: i32,
    pub latest: i32,
    /// The steps an upgrade would run, in order.
    pub pending: Vec<String>,
    pub integrity: String,
}

impl SchemaStatus {
    /// What the window says about the version, in plain words. A workspace starts at the oldest version on purpose and
    /// SAM raises it by itself, one step at a time, the first time a feature needs the newer layout, so older SAM versions
    /// can open a workspace that does not use the newer features. So a pending step is not a problem and needs no action.
    pub fn plain_words(&self) -> Vec<String> {
        if self.pending.is_empty() {
            return vec!["Nothing is waiting: this workspace is at the newest version.".to_owned()];
        }
        vec![
            "Nothing needs doing. SAM applies the steps below by itself, only when you first use a feature that needs one. Until then older SAM versions can still open this workspace.".to_owned(),
            "Optional: Back Up and Upgrade applies every step now. After that, older SAM versions will no longer open this workspace. The backup you name keeps the old version.".to_owned(),
        ]
    }
}

/// The rotated backups in `folder` that carry this workspace's name, and how they relate to this workspace.
struct Rotation {
    /// Backups whose own workspace ID (read from the file) is this workspace's, newest name first.
    mine: Vec<PathBuf>,
    /// Backups of this name that cannot be told apart from another workspace's (no ID in the file, or an older file
    /// name without one): never removed.
    left_in_place: usize,
}

/// Whether the digits are `YYYYMMDD` and `HHMMSS`.
fn is_stamp(date: &str, time: &str) -> bool {
    date.len() == 8 && time.len() == 6 && date.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit())
}

/// The rotated backups of `workspace_id` in `folder`. A file counts as this workspace's only when its name is
/// `<stem>-<first 8 of the ID>-YYYYMMDD-HHMMSS[-N].sambackup` and the ID inside the file is the whole ID. A file of an
/// older name (`<stem>-YYYYMMDD-HHMMSS`) or one whose ID cannot be read may be anyone's, so it is counted and left alone.
fn rotated(folder: &Path, stem: &str, workspace_id: &str) -> Result<Rotation, String> {
    let prefix = format!("{stem}-");
    let short = &workspace_id[..workspace_id.len().min(8)];
    let (mut mine, mut left_in_place) = (vec![], 0usize);
    for entry in std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(error)?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(rest) = name.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".sambackup")) else { continue };
        if !path.is_file() {
            continue;
        }
        let parts = rest.split('-').collect::<Vec<_>>();
        if parts.len() >= 2 && is_stamp(parts[0], parts[1]) {
            // The name before workspaces had IDs.
            left_in_place += 1;
        } else if parts.len() >= 3 && parts[0].len() == 8 && parts[0].bytes().all(|b| b.is_ascii_hexdigit()) && is_stamp(parts[1], parts[2]) {
            if parts[0] != short {
                continue; // another workspace's backup of the same file name
            }
            match crate::records::workspace_id_of_file(&path) {
                Some(id) if id == workspace_id => mine.push(path),
                Some(_) => {} // the same short ID by chance, but another workspace
                None => left_in_place += 1,
            }
        }
    }
    mine.sort();
    mine.reverse();
    Ok(Rotation { mine, left_in_place })
}

/// What a rotated backup did.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct RotatedBackup {
    pub backup: PathBuf,
    pub removed: Vec<PathBuf>,
    /// Backups of the same file name that were not removed because they cannot be shown to be this workspace's
    /// (made by an older SAM, or by another workspace).
    pub older_left_in_place: usize,
    /// Plain words for the person: what was kept and removed, and what was left alone.
    pub message: String,
}

impl Workspace {
    fn user_version(&self) -> Result<i32, String> {
        self.connection.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(error)
    }

    /// The schema version, the newest this build knows, the pending upgrade steps and the integrity check.
    pub fn schema_status(&self) -> Result<SchemaStatus, String> {
        let version = self.user_version()?;
        let integrity: String = self.connection.query_row("PRAGMA integrity_check", [], |r| r.get(0)).map_err(error)?;
        let pending = STEPS.iter().filter(|(to, ..)| *to > version).map(|(to, what, _)| format!("Schema {to}: {what}")).collect();
        Ok(SchemaStatus { version, latest: LATEST_SCHEMA, pending, integrity })
    }

    /// Back up to `backup` (a new file), then run every pending schema step in one immediate transaction. Refuses
    /// when nothing is pending or the backup cannot be made; a failure in a step changes nothing.
    pub fn upgrade(&mut self, backup: &Path) -> Result<SchemaStatus, String> {
        let before = self.user_version()?;
        if !STEPS.iter().any(|(to, ..)| *to > before) {
            return Err(format!("The workspace is already at schema {before}, the newest this build knows. Nothing was changed."));
        }
        self.backup(backup).map_err(|e| format!("The upgrade needs a backup first and none was made: {e}"))?;
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        Self::ensure_schema_in(&tx, LATEST_SCHEMA).map_err(|e| format!(
            "{e}. The schema upgrade was rolled back and the backup is {}.", backup.display(),
))?;
        tx.commit().map_err(error)?;
        self.schema_status()
    }

    pub(super) fn ensure_schema_in(tx: &Transaction<'_>, target: i32) -> Result<(), String> {
        let current: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(error)?;
        for (to, _, sql) in STEPS.iter().filter(|(to, ..)| (current + 1..=target).contains(to)) {
            tx.execute_batch(sql).map_err(|e| format!("Schema step {to} failed: {e}"))?;
            tx.pragma_update(None, "user_version", to).map_err(error)?;
        }
        Ok(())
    }

    /// A consistent backup into `folder`, named after this workspace, the first 8 characters of its permanent ID and the
    /// current UTC second, keeping the newest `keep` (at least one) of this workspace's rotated backups there. Only
    /// backups whose own ID is this workspace's are ever removed. Returns the new file and the removed ones.
    pub fn backup_rotated(&self, folder: &Path, keep: usize) -> Result<(PathBuf, Vec<PathBuf>), String> {
        self.backup_rotated_report(folder, keep).map(|r| (r.backup, r.removed))
    }

    /// `backup_rotated`, with how many older backups were left in place and a sentence for the person.
    pub fn backup_rotated_report(&self, folder: &Path, keep: usize) -> Result<RotatedBackup, String> {
        if keep == 0 {
            return Err("Keep at least one backup.".into());
        }
        if !folder.is_dir() {
            return Err(format!("The folder {} does not exist (or is a file). backup-rotate does not make it: create the folder first, then run the command again. Nothing was backed up.", folder.display()));
        }
        let stem = self.path.file_stem().and_then(|s| s.to_str()).unwrap_or("workspace").to_owned();
        let id = self.workspace_id()?;
        let short = id[..id.len().min(8)].to_owned();
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(error)?.as_secs();
        let stamp = chrono::DateTime::from_timestamp(i64::try_from(seconds).map_err(error)?, 0)
.ok_or("The current time is out of range")?
.format("%Y%m%d-%H%M%S")
.to_string();
        let mut target = folder.join(format!("{stem}-{short}-{stamp}.sambackup"));
        let mut n = 2;
        while target.exists() {
            target = folder.join(format!("{stem}-{short}-{stamp}-{n}.sambackup"));
            n += 1;
        }
        self.backup(&target)?;
        let found = rotated(folder, &stem, &id)?;
        let mut removed = vec![];
        for old in found.mine.into_iter().skip(keep) {
            std::fs::remove_file(&old).map_err(|e| format!("Backup made at {}, but the older backup {} could not be removed: {e}", target.display(), old.display()))?;
            // Journal files an earlier read-only open may have left beside it go with it.
            for suffix in ["-wal", "-shm", "-journal"] {
                let mut side = old.clone().into_os_string();
                side.push(suffix);
                let _ = std::fs::remove_file(std::path::PathBuf::from(side));
            }
            removed.push(old);
        }
        let mut message = format!("Backup made at {}. Kept the newest {keep} of this workspace's backups here; removed {}.", target.display(), removed.len());
        if found.left_in_place > 0 {
            message.push_str(&format!(
                " {} older backup{} of the same file name {} left in place: {} cannot be shown to belong to this workspace. Delete {} yourself if {} not needed.",
                found.left_in_place,
                if found.left_in_place == 1 { "" } else { "s" },
                if found.left_in_place == 1 { "was" } else { "were" },
                if found.left_in_place == 1 { "it" } else { "they" },
                if found.left_in_place == 1 { "it" } else { "them" },
                if found.left_in_place == 1 { "it is" } else { "they are" },
));
        }
        Ok(RotatedBackup { backup: target, removed, older_left_in_place: found.left_in_place, message })
    }

    /// The project IDs a backup workspace holds (read only).
    pub fn backup_projects(backup: &Path) -> Result<Vec<String>, String> {
        Ok(Workspace::open_read_only(backup)?.list()?.into_iter().map(|s| s.id).collect())
    }

    /// Restore one project from a backup workspace: its saved head becomes a new revision of the same project here
    /// when `expected` is this workspace's head revision of it, or a new project when this workspace does not hold
    /// it (`expected` None). Returns the new revision.
    pub fn restore_project_from(&mut self, backup: &Path, project: &str, expected: Option<i64>) -> Result<i64, String> {
        if std::fs::canonicalize(backup).ok() == std::fs::canonicalize(&self.path).ok() {
            return Err("Choose a backup file, not the open workspace.".into());
        }
        let source = Workspace::open_read_only(backup)?;
        let record = source.load(project).map_err(|e| format!("The backup has no readable project {project}: {e}"))?;
        let backed_up_obs = source.obs()?;
        drop(source);
        let here = self.list()?.into_iter().any(|s| s.id == project);
        // r19: the project's responsible managers are OBS elements of the workspace it came from; a workspace that lacks them gets those
        // elements (and their ancestors) from the backup before it is created as a new project, so the restored project exports and edits like the original.
        if !here && expected.is_none() {
            let mut upsert = std::collections::BTreeMap::new();
            let kept = self.obs()?;
            for id in sam_domain::obs::used_by(&record.state.document) {
                let mut at = Some(id);
                while let Some(id) = at {
                    let Some(node) = backed_up_obs.nodes.get(&id) else { break };
                    if kept.nodes.contains_key(&id) || upsert.contains_key(&id) {
                        break;
                    }
                    at = node.parent.clone();
                    upsert.insert(id, node.clone());
                }
            }
            if !upsert.is_empty() {
                self.apply_obs(&sam_domain::obs::Change { expected_revision: kept.revision, upsert, ..Default::default() })
.map_err(|e| format!("The project's responsible managers could not be restored with it: {e}"))?;
            }
        }
        let revision = match (here, expected) {
            (true, Some(revision)) => self.save(revision, &record.state)?,
            (true, None) => return Err(format!("This workspace already holds {project}; restore it as a new revision with its current revision number.")),
            (false, None) => self.create_projects([&record.state])?[0],
            (false, Some(_)) => return Err(format!("This workspace does not hold {project}; restore it as a new project.")),
        };
        // The project's saved marks, submissions and settings come back with it (none already here is replaced).
        self.restore_records_of(backup, project).map_err(|e| format!("{project} was restored, but its saved marks, submissions and settings could not be copied from the backup: {e}"))?;
        Ok(revision)
    }
}

#[cfg(test)]
mod words_tests {
    use super::*;

    /// A brand-new workspace is at schema 1 by design; the window says nothing needs doing and offers the upgrade as optional.
    #[test]
    fn a_new_workspace_is_told_nothing_needs_doing() {
        let d = std::env::temp_dir().join(format!("sam-admin-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ws = Workspace::create(&d.join("a.sam")).unwrap();
        let status = ws.schema_status().unwrap();
        assert_eq!(status.version, 1);
        let words = status.plain_words().join(" ");
        assert!(words.contains("Nothing needs doing") && words.contains("by itself") && words.contains("Optional") && words.contains("no longer open"), "{words}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
