//! The workspace's project portfolios (STRUCTURE-002): one revisioned, digest-checked row, created on
//! first save, so older workspaces open with none. A standalone file has no accounts: the actor is
//! `locks::local_actor` and acts as the administrator of its own file (any portfolio may be changed).
use super::{MAX_PAYLOAD, Workspace, error, integrity};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{portfolios::{Change, Directory, Listing, ProjectFacts, eps_path, facts_of}, sha256, strict_json};
use std::collections::BTreeSet;

pub(super) fn read(connection: &Connection) -> Result<Directory, String> {
    let exists: bool = connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='project_portfolios')", [], |row| row.get(0))
.map_err(error)?;
    if !exists {
        return Ok(Directory::default());
    }
    let stored: Option<(String, String)> = connection
.query_row("SELECT payload, sha256 FROM project_portfolios WHERE only_row=1", [], |row| Ok((row.get(0)?, row.get(1)?)))
.optional()
.map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved project portfolios are missing.")?;
    integrity(&payload, &digest).map_err(|_| "The saved project portfolios failed their integrity check.")?;
    let directory: Directory = strict_json::parse(payload.as_bytes())?;
    directory.validate()?;
    Ok(directory)
}

impl Workspace {
    /// Every saved portfolio (revision 0 and none before the first save).
    pub fn portfolios(&self) -> Result<Directory, String> {
        read(&self.connection)
    }

    /// What each project of the workspace offers a filter rule: name, status, EPS path and project codes.
    pub fn portfolio_facts(&self) -> Result<Vec<ProjectFacts>, String> {
        let eps = self.eps_directory()?;
        let mut out = Vec::new();
        for p in self.list()? {
            let record = self.load(&p.id)?;
            let mut facts = facts_of(&record.state);
            facts.eps_path = eps_path(&eps, &p.id);
            out.push(facts);
        }
        Ok(out)
    }

    /// The portfolios with their current members.
    pub fn portfolio_listing(&self) -> Result<Listing, String> {
        Ok(self.portfolios()?.visible(&crate::locks::local_actor(), true, &self.portfolio_facts()?))
    }

    /// Save a change in one immediate transaction; refused if the revision moved, a chosen project
    /// does not exist or the result is invalid.
    pub fn apply_portfolios(&mut self, change: &Change) -> Result<Directory, String> {
        let known: BTreeSet<String> = self.list()?.into_iter().map(|p| p.id).collect();
        let actor = crate::locks::local_actor();
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let next = read(&tx)?.apply(change, &actor, true, &known)?;
        let payload = serde_json::to_string(&next).map_err(error)?;
        if payload.len() > MAX_PAYLOAD {
            return Err("The project portfolios are too large.".into());
        }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS project_portfolios (
                only_row INTEGER PRIMARY KEY CHECK (only_row=1),
                payload TEXT NOT NULL,
                sha256 TEXT NOT NULL
) STRICT;",
)
.map_err(error)?;
        tx.execute(
            "INSERT INTO project_portfolios(only_row, payload, sha256) VALUES (1, ?1, ?2)
             ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
            params![payload, digest],
)
.map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(next)
    }
}
