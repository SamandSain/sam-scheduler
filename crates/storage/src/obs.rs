//! The workspace's OBS (STRUCTURE-004): one revisioned, digest-checked row, created on first save, so
//! older workspaces open with an empty OBS. An element a project names as a responsible manager, or an
//! EPS node's manager, cannot be removed.
use super::{MAX_PAYLOAD, Workspace, error, integrity, record_commit};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{obs::{Change, Directory, used_by}, sha256, strict_json};
use std::collections::BTreeSet;

pub(super) fn read(connection: &Connection) -> Result<Directory, String> {
    let exists: bool = connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='enterprise_obs')", [], |row| row.get(0))
.map_err(error)?;
    if !exists {
        return Ok(Directory::default());
    }
    let stored: Option<(String, String)> = connection
.query_row("SELECT payload, sha256 FROM enterprise_obs WHERE only_row=1", [], |row| Ok((row.get(0)?, row.get(1)?)))
.optional()
.map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved OBS is missing.")?;
    integrity(&payload, &digest).map_err(|_| "The saved OBS failed its integrity check.")?;
    let directory: Directory = strict_json::parse(payload.as_bytes())?;
    directory.validate()?;
    Ok(directory)
}

impl Workspace {
    /// The saved OBS (revision 0 and no elements before the first save).
    pub fn obs(&self) -> Result<Directory, String> {
        read(&self.connection)
    }

    /// The OBS elements the workspace's projects name as responsible managers.
    pub fn obs_in_use(&self) -> Result<BTreeSet<String>, String> {
        Self::obs_in_use_from(&self.connection)
    }

    fn obs_in_use_from(connection: &Connection) -> Result<BTreeSet<String>, String> {
        let mut out = BTreeSet::new();
        let mut query = connection.prepare("SELECT project_id FROM projects").map_err(error)?;
        for id in query.query_map([], |row| row.get::<_, String>(0)).map_err(error)? {
            out.extend(used_by(&Self::load_head(connection, &id.map_err(error)?)?.state.document));
        }
        Ok(out)
    }

    /// Save a change in one immediate transaction; refused if the revision moved, an element in use
    /// would be removed or the result is invalid.
    pub fn apply_obs(&mut self, change: &Change) -> Result<Directory, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let before = record_commit::stored_digest(&tx, record_commit::OBS)?;
        let in_use = Self::obs_in_use_from(&tx)?;
        let next = read(&tx)?.apply(change, &in_use)?;
        write(&tx, &next)?;
        let after = record_commit::stored_digest(&tx, record_commit::OBS)?;
        let committed = Self::finish_commit(tx);
        self.confirmed_record(committed, record_commit::OBS, before.as_deref(), after.as_deref())?;
        Ok(next)
    }
}


pub(super) fn write(connection: &Connection, next: &Directory) -> Result<(), String> {
    let payload = serde_json::to_string(&next).map_err(error)?;
    if payload.len() > MAX_PAYLOAD {
        return Err("The OBS is too large.".into());
    }
    let digest = sha256(payload.as_bytes());
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS enterprise_obs (
            only_row INTEGER PRIMARY KEY CHECK (only_row=1),
            payload TEXT NOT NULL,
            sha256 TEXT NOT NULL
) STRICT;",
)
.map_err(error)?;
    connection.execute(
        "INSERT INTO enterprise_obs(only_row, payload, sha256) VALUES (1, ?1, ?2)
         ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
        params![payload, digest],
)
.map_err(error)?;
    Ok(())
}
