//! The workspace's enterprise funding source dictionary (RESOURCES-012): one revisioned, digest-checked row,
//! created on first save (like the currency dictionary), so older workspaces open unchanged and read the
//! empty dictionary at revision 0.
use super::{MAX_PAYLOAD, Workspace, error, integrity, record_commit};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{finance_dictionary::{Change, Plan, Saved}, sha256, strict_json};

fn read(connection: &Connection) -> Result<Saved, String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='finance_dictionary')",
        [], |row| row.get(0),
).map_err(error)?;
    if !exists {
        return Ok(Saved::default());
    }
    let stored: Option<(String, String)> = connection.query_row(
        "SELECT payload, sha256 FROM finance_dictionary WHERE only_row=1", [],
        |row| Ok((row.get(0)?, row.get(1)?)),
).optional().map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved funding source dictionary is missing.")?;
    integrity(&payload, &digest).map_err(|_| "The saved funding source dictionary failed its integrity check.")?;
    let saved: Saved = strict_json::parse(payload.as_bytes())?;
    saved.validate()?;
    Ok(saved)
}

impl Workspace {
    /// The saved dictionary, or the empty one (revision 0) when none was ever saved.
    pub fn finance_dictionary(&self) -> Result<Saved, String> {
        read(&self.connection)
    }

    /// Review a change against the saved dictionary without saving anything.
    pub fn plan_finance_dictionary(&self, change: &Change) -> Result<Plan, String> {
        read(&self.connection)?.plan(change)
    }

    /// Save a change in one immediate transaction; refused if the revision moved or the dictionary is invalid.
    pub fn apply_finance_dictionary(&mut self, change: Change) -> Result<Saved, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let before = record_commit::stored_digest(&tx, record_commit::FINANCE)?;
        let next = read(&tx)?.plan(&change)?.after;
        let payload = serde_json::to_string(&next).map_err(error)?;
        if payload.len() > MAX_PAYLOAD {
            return Err("The funding source dictionary is too large.".into());
        }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch("CREATE TABLE IF NOT EXISTS finance_dictionary (
            only_row INTEGER PRIMARY KEY CHECK (only_row=1),
            payload TEXT NOT NULL,
            sha256 TEXT NOT NULL
) STRICT;").map_err(error)?;
        tx.execute(
            "INSERT INTO finance_dictionary(only_row, payload, sha256) VALUES (1, ?1, ?2)
             ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
            params![payload, digest],
).map_err(error)?;
        let committed = Self::finish_commit(tx);
        self.confirmed_record(committed, record_commit::FINANCE, before.as_deref(), Some(&digest))?;
        Ok(next)
    }
}
