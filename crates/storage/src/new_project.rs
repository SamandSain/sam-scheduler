use super::{Workspace, admin_preferences, eps, error, obs};
use rusqlite::{Connection, TransactionBehavior};
use sam_domain::{
    eps::Change,
    new_project::{self, Preview, Receipt, Request},
    workspace::ProjectState,
};

fn stage(connection: &Connection, request: &Request, state: &ProjectState) -> Result<Preview, String> {
    if request.placement.as_ref().is_some_and(|placement| placement.namespace.is_some()) {
        return Err("Choose an EPS node in this workspace.".into());
    }
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE project_id = ?1)", [&request.id], |row| row.get(0),
).map_err(error)?;
    if exists {
        return Err("Project ID already exists. Choose a different ID.".into());
    }
    new_project::preview(request, state, &eps::read(connection)?, &obs::read(connection)?, &admin_preferences::read(connection)?)
}

impl Workspace {
    pub fn preview_new_project(&self, request: &Request, state: &ProjectState) -> Result<Preview, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        stage(&tx, request, state)
    }

    pub fn commit_new_project(
        &mut self, request: &Request, state: &ProjectState, approved: &str,
) -> Result<Receipt, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        if stage(&tx, request, state)?.preview_sha256 != approved {
            return Err("The project or its directory changed after Preview. Nothing was saved.".into());
        }
        let revision = Self::save_in_transaction(&tx, 0, state)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS local_project_creation (
                project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
                date_added TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;",
).map_err(error)?;
        tx.execute("INSERT INTO local_project_creation (project_id) VALUES (?1)", [&request.id]).map_err(error)?;
        if let Some(placement) = &request.placement {
            Self::apply_eps_in_transaction(&tx, Change {
                expected_revision: eps::read(&tx)?.revision,
                placements: [(request.id.clone(), placement.node.clone())].into(),
                nodes: Default::default(), remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None,
            })?;
        }
        let result = Self::finish_commit(tx);
        self.confirmed(result, &[(request.id.clone(), 0, revision, state)])?;
        Ok(Receipt { project: request.id.clone(), revision })
    }

    pub fn local_project_creation_dates(&self) -> Result<std::collections::BTreeMap<String, String>, String> {
        let exists: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'local_project_creation')",
            [], |row| row.get(0),
).map_err(error)?;
        if !exists {
            return Ok(Default::default());
        }
        let mut query = self.connection.prepare("SELECT project_id, date_added FROM local_project_creation").map_err(error)?;
        query.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).map_err(error)?
.collect::<Result<_, _>>().map_err(error)
    }
}
