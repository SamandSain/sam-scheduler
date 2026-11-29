//! The workspace's timesheet approval book: one revisioned, digest-checked row,
//! created on the first save, so older workspaces open unchanged and read an empty book (revision 0).
//! A save stages the change against the row read inside the same immediate transaction, so two
//! writers cannot both save from the same revision.
use super::{MAX_PAYLOAD, Workspace, error, integrity, record_commit};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{sha256, strict_json, timesheets::Book};

pub(super) fn read(connection: &Connection) -> Result<Book, String> {
    let exists: bool = connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='timesheet_approvals')", [], |row| row.get(0))
.map_err(error)?;
    if !exists {
        return Ok(Book::default());
    }
    let stored: Option<(String, String)> = connection
.query_row("SELECT payload, sha256 FROM timesheet_approvals WHERE only_row=1", [], |row| Ok((row.get(0)?, row.get(1)?)))
.optional()
.map_err(error)?;
    let Some((payload, digest)) = stored else { return Ok(Book::default()) };
    integrity(&payload, &digest).map_err(|_| "The saved timesheets failed their integrity check.")?;
    strict_json::parse(payload.as_bytes())
}

impl Workspace {
    /// The saved timesheet book, or an empty one (revision 0).
    pub fn timesheet_book(&self) -> Result<Book, String> {
        read(&self.connection)
    }

    /// Stage and save in one immediate transaction. `stage` receives the book as saved now and
    /// returns the next book, whose revision must be one higher; any error saves nothing.
    pub fn apply_timesheet_book(&mut self, stage: &mut dyn FnMut(&Book) -> Result<Book, String>) -> Result<Book, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let before = record_commit::stored_digest(&tx, record_commit::TIMESHEETS)?;
        let current = read(&tx)?;
        let next = stage(&current)?;
        if Some(next.revision) != current.revision.checked_add(1) {
            return Err("The timesheet book must move one revision per save. Nothing was saved.".into());
        }
        let payload = serde_json::to_string(&next).map_err(error)?;
        if payload.len() > MAX_PAYLOAD {
            return Err("The timesheets are too large to save.".into());
        }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS timesheet_approvals (
                only_row INTEGER PRIMARY KEY CHECK (only_row=1),
                payload TEXT NOT NULL,
                sha256 TEXT NOT NULL
) STRICT;",
)
.map_err(error)?;
        tx.execute(
            "INSERT INTO timesheet_approvals(only_row, payload, sha256) VALUES (1, ?1, ?2)
             ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
            params![payload, digest],
)
.map_err(error)?;
        let committed = Self::finish_commit(tx);
        self.confirmed_record(committed, record_commit::TIMESHEETS, before.as_deref(), Some(&digest))?;
        Ok(next)
    }
}
