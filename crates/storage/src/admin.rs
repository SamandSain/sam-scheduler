//! Workspace administration. SAM's own specification after
//! The 22.12 release's database administration help (standalone database creation, upgrade and backup), not an observed
//! capture.
//!
//! - Schema status: the workspace's schema version, the newest this build knows and the upgrades still to run.
//! - Upgrade: a consistent backup to a new file first, then every pending schema step in one immediate
//!   transaction; a stop part way leaves the old schema (the transaction rolls back) and the backup.
//! - Rotated backup: a consistent backup named `<workspace stem>-YYYYMMDD-HHMMSS.sambackup` in a chosen folder,
//!   keeping the newest `keep` of that workspace's rotated backups there and removing older ones (only files of
//!   exactly that name pattern are ever removed).
//! - Single-project restore: a project's head from a backup workspace becomes a new revision of the same project
//!   here (history is kept, so the restore itself can be undone by restoring the earlier revision), or a new
//!   project when this workspace does not hold it.
use super::{EXPORT_BASE_SCHEMA, GLOBAL_CALENDAR_SCHEMA, PACKED_HISTORY_SCHEMA, XER_SOURCE_LIMIT_SCHEMA, XER_SOURCE_SCHEMA, Workspace, error};
use rusqlite::{Transaction, TransactionBehavior};
use std::path::{Path, PathBuf};

/// The newest schema this build writes.
pub const LATEST_SCHEMA: i32 = EXPORT_BASE_SCHEMA;

/// One schema step: the version it reaches and what it adds.
const STEPS: [(i32, &str, &str); 5] = [(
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
)];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SchemaStatus {
    pub version: i32,
    pub latest: i32,
    /// The steps an upgrade would run, in order.
    pub pending: Vec<String>,
    pub integrity: String,
}

/// The backup files of one workspace's rotation in `folder`, newest name first.
fn rotated(folder: &Path, stem: &str) -> Result<Vec<PathBuf>, String> {
    let prefix = format!("{stem}-");
    let mut found = vec![];
    for entry in std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(error)?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(rest) = name.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".sambackup")) else { continue };
        // YYYYMMDD-HHMMSS, optionally -N when two backups share a second.
        let stamp = rest.split('-').take(2).collect::<Vec<_>>();
        if stamp.len() == 2 && stamp[0].len() == 8 && stamp[1].len() == 6 && stamp.iter().all(|s| s.bytes().all(|b| b.is_ascii_digit())) && path.is_file() {
            found.push(path);
        }
    }
    found.sort();
    found.reverse();
    Ok(found)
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

    /// A consistent backup into `folder`, named after this workspace and the current UTC second, keeping the newest
    /// `keep` (at least one) of this workspace's rotated backups there. Returns the new file and the removed ones.
    pub fn backup_rotated(&self, folder: &Path, keep: usize) -> Result<(PathBuf, Vec<PathBuf>), String> {
        if keep == 0 {
            return Err("Keep at least one backup.".into());
        }
        if !folder.is_dir() {
            return Err(format!("{} is not a folder.", folder.display()));
        }
        let stem = self.path.file_stem().and_then(|s| s.to_str()).unwrap_or("workspace").to_owned();
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(error)?.as_secs();
        let stamp = chrono::DateTime::from_timestamp(i64::try_from(seconds).map_err(error)?, 0)
.ok_or("The current time is out of range")?
.format("%Y%m%d-%H%M%S")
.to_string();
        let mut target = folder.join(format!("{stem}-{stamp}.sambackup"));
        let mut n = 2;
        while target.exists() {
            target = folder.join(format!("{stem}-{stamp}-{n}.sambackup"));
            n += 1;
        }
        self.backup(&target)?;
        let mut removed = vec![];
        for old in rotated(folder, &stem)?.into_iter().skip(keep) {
            std::fs::remove_file(&old).map_err(|e| format!("Backup made at {}, but the older backup {} could not be removed: {e}", target.display(), old.display()))?;
            removed.push(old);
        }
        Ok((target, removed))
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
        match (here, expected) {
            (true, Some(revision)) => self.save(revision, &record.state),
            (true, None) => Err(format!("This workspace already holds {project}; restore it as a new revision with its current revision number.")),
            (false, None) => Ok(self.create_projects([&record.state])?[0]),
            (false, Some(_)) => Err(format!("This workspace does not hold {project}; restore it as a new project.")),
        }
    }
}
