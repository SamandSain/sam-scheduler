//! The workspace user's preferences (INTERFACE-019): one revisioned, digest-checked row created on the first save,
//! so older workspaces open unchanged and read the built-in defaults (revision 0). Separate from the Admin
//! Preferences and from every project revision; saving touches no project.
use super::{MAX_PAYLOAD, Workspace, error, integrity};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{sha256, strict_json, user_preferences::{Change, Preferences}};

fn read(connection: &Connection) -> Result<Preferences, String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='user_preferences')",
        [], |row| row.get(0),
).map_err(error)?;
    if !exists {
        return Ok(Preferences::default());
    }
    let stored: Option<(String, String)> = connection.query_row(
        "SELECT payload, sha256 FROM user_preferences WHERE only_row=1", [],
        |row| Ok((row.get(0)?, row.get(1)?)),
).optional().map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved User Preferences are missing.")?;
    integrity(&payload, &digest).map_err(|_| "Saved User Preferences failed their integrity check.")?;
    let preferences: Preferences = strict_json::parse(payload.as_bytes())?;
    preferences.validate()?;
    Ok(preferences)
}

impl Workspace {
    /// The saved preferences, or the built-in defaults (revision 0) when none were ever saved.
    pub fn user_preferences(&self) -> Result<Preferences, String> {
        read(&self.connection)
    }

    /// Save a change in one immediate transaction; refused if the revision moved, the settings are invalid or
    /// nothing changes. Returns the saved record and the plain-words lines of what changed.
    pub fn apply_user_preferences(&mut self, change: &Change) -> Result<(Preferences, Vec<String>), String> {
        self.save_user_preferences(change, None)
    }

    pub fn commit_user_preferences(&mut self, change: &Change, preview_sha256: &str) -> Result<(Preferences, Vec<String>), String> {
        self.save_user_preferences(change, Some(preview_sha256))
    }

    fn save_user_preferences(&mut self, change: &Change, approval: Option<&str>) -> Result<(Preferences, Vec<String>), String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let reviewed = read(&tx)?.approved(change, approval)?;
        let (next, lines) = (reviewed.preferences, reviewed.lines);
        let payload = serde_json::to_string(&next).map_err(error)?;
        if payload.len() > MAX_PAYLOAD {
            return Err("User Preferences are too large.".into());
        }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch("CREATE TABLE IF NOT EXISTS user_preferences (
            only_row INTEGER PRIMARY KEY CHECK (only_row=1),
            payload TEXT NOT NULL,
            sha256 TEXT NOT NULL
) STRICT;").map_err(error)?;
        tx.execute(
            "INSERT INTO user_preferences(only_row, payload, sha256) VALUES (1, ?1, ?2)
             ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
            params![payload, digest],
).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok((next, lines))
    }
}
