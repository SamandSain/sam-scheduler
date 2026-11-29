//! The stored export base: the XER file an imported, scheduled project exports, kept beside the
//! revision it was made from so that exporting it again does not rebuild it. See DESIGN-export-base.md in the
use super::{Workspace, error, sha256, EXPORT_BASE_SCHEMA};
use rusqlite::{OptionalExtension, params};

/// A base to store with the Schedule save that creates its revision.
pub struct NewExportBase {
    pub mode: String,
    pub version: String,
    pub obs_sha256: String,
    pub engine_sha256: String,
    /// SHA-256 of the compact JSON of the saved state, as the export's approval digest uses it.
    pub state_digest: String,
    /// The export report as JSON.
    pub report: String,
    pub bytes: Vec<u8>,
}

/// A base read back, already checked against the project's current head and against its own digest.
pub struct StoredExportBase {
    pub revision: i64,
    pub mode: String,
    pub version: String,
    pub obs_sha256: String,
    pub engine_sha256: String,
    pub state_digest: String,
    pub report: String,
    pub bytes: Vec<u8>,
}

impl Workspace {
    /// `save_serialized` that also stores `base` in the same transaction (the base is built by `base` while the
    /// revision is written; None stores none and removes an earlier one).
    pub fn save_serialized_with_export_base(
        &mut self, expected: i64, state: &sam_domain::workspace::ProjectState, payload: &str,
        base: impl FnOnce() -> Option<NewExportBase>,
) -> Result<i64, String> {
        let digest = sha256(payload.as_bytes());
        let tx = self.connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(error)?;
        let revision = Self::save_payload_in_transaction(&tx, expected, state, Some((payload, &digest)))?;
        let id = &state.document.input.project.id;
        let version: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(error)?;
        if version >= EXPORT_BASE_SCHEMA {
            tx.execute("DELETE FROM export_base WHERE project_id=?1", [id]).map_err(error)?;
        }
        if let Some(base) = base() {
            Self::ensure_schema_in(&tx, EXPORT_BASE_SCHEMA)?;
            tx.execute(
                "INSERT OR REPLACE INTO export_base(project_id,revision,head_sha256,obs_sha256,engine_sha256,mode,version,state_digest,report,bytes_sha256,bytes) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![id, revision, digest, base.obs_sha256, base.engine_sha256, base.mode, base.version, base.state_digest, base.report, sha256(&base.bytes), base.bytes],
).map_err(error)?;
        }
        let attempted = [(id.clone(), expected, revision, state)];
        let committed = Self::finish_commit(tx);
        self.confirmed(committed, &attempted)?;
        Ok(revision)
    }

    /// True when a stored export base row exists for the project (not read, not checked).
    pub fn has_export_base(&self, project: &str) -> bool {
        let version: i32 = self.connection.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap_or(0);
        version >= EXPORT_BASE_SCHEMA
            && self.connection.query_row("SELECT 1 FROM export_base WHERE project_id=?1", [project], |_| Ok(())).optional().ok().flatten().is_some()
    }

    /// The head revision and head payload digest of a project: the stamp a base must carry.
    pub fn head_stamp(&self, project: &str) -> Result<(i64, String), String> {
        self.connection
.query_row("SELECT revision, sha256 FROM projects WHERE project_id=?1", [project], |r| Ok((r.get(0)?, r.get(1)?)))
.map_err(error)
    }

    /// Stores `base` for the head `(revision, head_sha256)` only if that is still the project's head when the
    /// transaction runs (a Schedule or any save in between makes it stale and nothing is written). True when stored.
    pub fn store_export_base_for_head(&mut self, project: &str, revision: i64, head_sha256: &str, base: NewExportBase) -> Result<bool, String> {
        let tx = self.connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(error)?;
        let head: Option<(i64, String)> = tx
.query_row("SELECT revision, sha256 FROM projects WHERE project_id=?1", [project], |r| Ok((r.get(0)?, r.get(1)?)))
.optional()
.map_err(error)?;
        if head != Some((revision, head_sha256.to_owned())) {
            return Ok(false);
        }
        Self::ensure_schema_in(&tx, EXPORT_BASE_SCHEMA)?;
        tx.execute(
            "INSERT OR REPLACE INTO export_base(project_id,revision,head_sha256,obs_sha256,engine_sha256,mode,version,state_digest,report,bytes_sha256,bytes) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![project, revision, head_sha256, base.obs_sha256, base.engine_sha256, base.mode, base.version, base.state_digest, base.report, sha256(&base.bytes), base.bytes],
).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(true)
    }

    /// The stored base of a project when it belongs to the project's head exactly (revision and head digest) and its
    /// bytes still match their own digest; None otherwise (also for a workspace older than schema 6).
    pub fn export_base(&self, project: &str) -> Result<Option<StoredExportBase>, String> {
        let version: i32 = self.connection.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(error)?;
        if version < EXPORT_BASE_SCHEMA {
            return Ok(None);
        }
        let row = self.connection.query_row(
            "SELECT b.revision,b.head_sha256,b.obs_sha256,b.engine_sha256,b.mode,b.version,b.state_digest,b.report,b.bytes_sha256,b.bytes,p.revision,p.sha256 \
             FROM export_base b JOIN projects p ON p.project_id=b.project_id WHERE b.project_id=?1",
            [project],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?,
                r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?, r.get::<_, Vec<u8>>(9)?,
                r.get::<_, i64>(10)?, r.get::<_, String>(11)?)),
).optional().map_err(error)?;
        let Some((revision, head, obs, engine, mode, file_version, state_digest, report, bytes_sha, bytes, head_revision, head_sha)) = row else { return Ok(None) };
        if revision != head_revision || head != head_sha || sha256(&bytes) != bytes_sha {
            return Ok(None);
        }
        Ok(Some(StoredExportBase { revision, mode, version: file_version, obs_sha256: obs, engine_sha256: engine, state_digest, report, bytes }))
    }
}
