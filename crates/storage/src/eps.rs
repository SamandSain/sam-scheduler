use super::{MAX_PAYLOAD, Workspace, error, integrity, record_commit};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use sam_domain::{eps::{Change, Directory}, sha256, strict_json, workspace::ProjectState};

pub(super) fn read(connection: &Connection) -> Result<Directory, String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='eps_directory')",
        [], |row| row.get(0),
).map_err(error)?;
    if !exists {
        return Ok(Directory::default());
    }
    let stored: Option<(String, String)> = connection.query_row(
        "SELECT payload, sha256 FROM eps_directory WHERE only_row=1", [],
        |row| Ok((row.get(0)?, row.get(1)?)),
).optional().map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved EPS directory is missing.")?;
    integrity(&payload, &digest).map_err(|_| "Saved EPS directory failed its integrity check.")?;
    let directory: Directory = strict_json::parse(payload.as_bytes())?;
    directory.validate()?;
    Ok(directory)
}

impl Workspace {
    pub fn eps_directory(&self) -> Result<Directory, String> {
        read(&self.connection)
    }

    /// First save of a reviewed native project, with its destination pinned.
    pub fn commit_project_creation(&mut self, state: &ProjectState, reviewed_eps: &Directory) -> Result<i64, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        if read(&tx)? != *reviewed_eps {
            return Err("The EPS destination changed after Preview. Preview the new project again.".into());
        }
        let revision = Self::save_in_transaction(&tx, 0, state)?;
        let attempted = [(state.document.input.project.id.clone(), 0, revision, state)];
        let committed = Self::finish_commit(tx);
        self.confirmed(committed, &attempted)?;
        Ok(revision)
    }

    /// Rename the EPS root in one transaction,
    /// confirmed like every EPS change (`record_commit::EPS`). Nodes, placements and order are untouched.
    pub fn rename_eps_root(&mut self, expected_revision: i64, id: &str, name: &str) -> Result<Directory, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let before = record_commit::stored_digest(&tx, record_commit::EPS)?;
        let current = read(&tx)?;
        let next = current.rename_root(expected_revision, id, name)?;
        if next != current {
            write(&tx, &next)?;
        }
        let after = record_commit::stored_digest(&tx, record_commit::EPS)?;
        let committed = Self::finish_commit(tx);
        self.confirmed_record(committed, record_commit::EPS, before.as_deref(), after.as_deref())?;
        Ok(next)
    }

    pub fn apply_eps(&mut self, change: Change) -> Result<Directory, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let before = record_commit::stored_digest(&tx, record_commit::EPS)?;
        let next = Self::apply_eps_in_transaction(&tx, change)?;
        let after = record_commit::stored_digest(&tx, record_commit::EPS)?;
        let committed = Self::finish_commit(tx);
        self.confirmed_record(committed, record_commit::EPS, before.as_deref(), after.as_deref())?;
        Ok(next)
    }

    /// Publish the detached owner, new project and inherited EPS placement together.
    pub fn save_baseline_restore(
        &mut self,
        owner_revision: i64,
        owner: &ProjectState,
        restored: &ProjectState,
) -> Result<(i64, i64), String> {
        if owner_revision < 1 || owner.document.input.project.id == restored.document.input.project.id {
            return Err("Restore requires a committed owner and a distinct destination project.".into());
        }
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let owner_saved = Self::save_in_transaction(&tx, owner_revision, owner)?;
        let restored_saved = Self::save_in_transaction(&tx, 0, restored)?;
        let directory = read(&tx)?;
        if let Some(node) = directory.placements.get(&owner.document.input.project.id) {
            Self::apply_eps_in_transaction(&tx, Change {
                expected_revision: directory.revision,
                nodes: Default::default(),
                placements: [(restored.document.input.project.id.clone(), node.clone())].into(),
                remove_nodes: Vec::new(),
                remove_placements: Vec::new(),
                order: None,
            })?;
        }
        // ADMINISTRATION-010: the restore publishes through the project save's commit step,
        // so an interrupted commit says which of the two projects is stored, as a project save does.
        // The EPS placement is in the same transaction, so it stands or falls with them.
        let attempted = [
            (owner.document.input.project.id.clone(), owner_revision, owner_saved, owner),
            (restored.document.input.project.id.clone(), 0, restored_saved, restored),
        ];
        let committed = Self::finish_commit(tx);
        self.confirmed(committed, &attempted)?;
        Ok((owner_saved, restored_saved))
    }

    pub(super) fn apply_eps_in_transaction(tx: &Transaction<'_>, change: Change) -> Result<Directory, String> {
        for project in change.placements.keys() {
            Self::require_active_project(tx, project)?;
        }
        let current = read(tx)?;
        let next = current.apply(change)?;
        {
            let mut exists = tx.prepare("SELECT EXISTS(SELECT 1 FROM projects WHERE project_id=?1)").map_err(error)?;
            for project in next.placements.keys() {
                if !exists.query_row([project], |row| row.get::<_, bool>(0)).map_err(error)? {
                    return Err(format!("Project {project} does not exist in this workspace."));
                }
            }
        }
        if next != current {
            write(tx, &next)?;
        }
        Ok(next)
    }
}

/// Store `next` as the workspace's EPS directory (the one row of eps_directory, with its digest).
fn write(tx: &Transaction<'_>, next: &Directory) -> Result<(), String> {
    let payload = serde_json::to_string(next).map_err(error)?;
    if payload.len() > MAX_PAYLOAD {
        return Err("EPS directory is too large.".into());
    }
    let digest = sha256(payload.as_bytes());
    tx.execute_batch("CREATE TABLE IF NOT EXISTS eps_directory (
        only_row INTEGER PRIMARY KEY CHECK (only_row=1),
        payload TEXT NOT NULL,
        sha256 TEXT NOT NULL
) STRICT;").map_err(error)?;
    tx.execute(
        "INSERT INTO eps_directory(only_row, payload, sha256) VALUES (1, ?1, ?2)
         ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
        params![payload, digest],
).map_err(error)?;
    Ok(())
}
