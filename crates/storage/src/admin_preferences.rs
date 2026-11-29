//! The workspace's Admin Preferences: one revisioned, digest-checked row, created on first save
//! (like the EPS directory), so older workspaces open unchanged and read the built-in defaults.
use super::{MAX_PAYLOAD, Workspace, error, integrity, record_commit};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{admin_preferences::{Change, Plan, Preferences}, sha256, strict_json};

pub(super) fn read(connection: &Connection) -> Result<Preferences, String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='admin_preferences')",
        [], |row| row.get(0),
).map_err(error)?;
    if !exists {
        return Ok(Preferences::default());
    }
    let stored: Option<(String, String)> = connection.query_row(
        "SELECT payload, sha256 FROM admin_preferences WHERE only_row=1", [],
        |row| Ok((row.get(0)?, row.get(1)?)),
).optional().map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved Admin Preferences are missing.")?;
    integrity(&payload, &digest).map_err(|_| "Saved Admin Preferences failed their integrity check.")?;
    let preferences: Preferences = strict_json::parse(payload.as_bytes())?;
    preferences.validate()?;
    Ok(preferences)
}

impl Workspace {
    /// The saved preferences, or the built-in defaults (revision 0) when none were ever saved.
    pub fn admin_preferences(&self) -> Result<Preferences, String> {
        read(&self.connection)
    }

    /// Review a change against the saved preferences without saving anything.
    pub fn plan_admin_preferences(&self, change: &Change) -> Result<Plan, String> {
        read(&self.connection)?.plan(change)
    }

    /// Save a change in one immediate transaction; refused if the revision moved or the settings are invalid.
    pub fn apply_admin_preferences(&mut self, change: Change) -> Result<Preferences, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let before = record_commit::stored_digest(&tx, record_commit::ADMIN_PREFERENCES)?;
        let next = read(&tx)?.plan(&change)?.after;
        let payload = serde_json::to_string(&next).map_err(error)?;
        if payload.len() > MAX_PAYLOAD {
            return Err("Admin Preferences are too large.".into());
        }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch("CREATE TABLE IF NOT EXISTS admin_preferences (
            only_row INTEGER PRIMARY KEY CHECK (only_row=1),
            payload TEXT NOT NULL,
            sha256 TEXT NOT NULL
) STRICT;").map_err(error)?;
        tx.execute(
            "INSERT INTO admin_preferences(only_row, payload, sha256) VALUES (1, ?1, ?2)
             ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
            params![payload, digest],
).map_err(error)?;
        let committed = Self::finish_commit(tx);
        self.confirmed_record(committed, record_commit::ADMIN_PREFERENCES, before.as_deref(), Some(&digest))?;
        Ok(next)
    }
}
