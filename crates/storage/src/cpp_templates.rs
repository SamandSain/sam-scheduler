use super::{MAX_PAYLOAD, Workspace, error, integrity, record_commit};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{
    cpp::{Change, Library, Review},
    sha256, strict_json,
};

fn read(connection: &Connection) -> Result<Library, String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='cpp_templates')",
        [], |row| row.get(0),
).map_err(error)?;
    if !exists {
        return Ok(Library::default());
    }
    let (payload, digest): (String, String) = connection
.query_row(
            "SELECT payload, sha256 FROM cpp_templates WHERE only_row=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
)
.optional()
.map_err(error)?
.ok_or("The CPP template library is missing")?;
    integrity(&payload, &digest)?;
    let saved: Library = strict_json::parse(payload.as_bytes())?;
    saved.validate()?;
    Ok(saved)
}

impl Workspace {
    pub fn cpp_templates(&self) -> Result<Library, String> {
        read(&self.connection)
    }

    pub fn preview_cpp_templates(&self, change: &Change) -> Result<Review, String> {
        let scope = self
.path
.canonicalize()
.map_err(error)?
.to_string_lossy()
.into_owned();
        self.cpp_templates()?.preview(change, &scope)
    }

    pub fn commit_cpp_templates(
        &mut self,
        change: &Change,
        approval: &str,
) -> Result<Library, String> {
        let scope = self
.path
.canonicalize()
.map_err(error)?
.to_string_lossy()
.into_owned();
        let tx = self
.connection
.transaction_with_behavior(TransactionBehavior::Immediate)
.map_err(error)?;
        let before = record_commit::stored_digest(&tx, record_commit::CPP_TEMPLATES)?;
        let after = read(&tx)?.approved(change, &scope, approval)?.after;
        let payload = serde_json::to_string(&after).map_err(error)?;
        if payload.len() > MAX_PAYLOAD {
            return Err("The CPP template library exceeds the storage limit".into());
        }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch("CREATE TABLE IF NOT EXISTS cpp_templates (
            only_row INTEGER PRIMARY KEY CHECK (only_row=1), payload TEXT NOT NULL, sha256 TEXT NOT NULL
) STRICT;").map_err(error)?;
        tx.execute(
            "INSERT INTO cpp_templates VALUES (1, ?1, ?2)
             ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
            params![payload, digest],
)
.map_err(error)?;
        let committed = Self::finish_commit(tx);
        self.confirmed_record(committed, record_commit::CPP_TEMPLATES, before.as_deref(), Some(&digest))?;
        Ok(after)
    }
}
