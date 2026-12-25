//! A whole SAM project from somebody's own computer, added to the server as a new project (Open Project > Copy to Cloud). What
//! arrives is SAM's project file (`Session::export_project_bytes`), with baselines, layouts and dates. Whoever may add projects
//! here may bring one in; it is then theirs, as a project they made on the server. An ID that is taken is never replaced.
use super::{Account, Store, insert_initial_project, migration::BATCH_LOCK, project_copy::admit};
use crate::{admin_preferences, authz::authorize_add_projects, error::Failure, obs};
use sam_commands::{Session, import_session_bytes, lan::BroughtIn};

impl Store {
    pub(crate) async fn bring_in(&self, actor: &Account, bytes: Vec<u8>, id: Option<String>) -> Result<BroughtIn, Failure> {
        let state = tokio::task::spawn_blocking(move || -> Result<_, String> {
            let mut session: Session = import_session_bytes(&bytes)?;
            if let Some(id) = id.filter(|id| *id != session.document().input.project.id) { session.as_new_project(&id)?; }
            if !session.document().interproject_relationships.is_empty() {
                return Err("This project has relationships with activities of other projects, which would point to nothing on the server. Remove them first, or copy the project within SAM without its external relationships.".into());
            }
            Ok(session.state().clone())
        }).await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        admit(&state)?;
        let id = state.document.input.project.id.clone();
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        for lock in [BATCH_LOCK, obs::LOCK, admin_preferences::LOCK] {
            tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&lock]).await?;
        }
        authorize_add_projects(&tx, actor, true).await?;
        if !insert_initial_project(&tx, &id, &serde_json::to_vec(&state)?).await? { return Err(Failure::ProjectIdTaken(id)); }
        tx.execute("UPDATE sam_project_revisions SET editor_account_id = $2 WHERE project_id = $1 AND revision = 1", &[&id, &actor.id]).await?;
        crate::agents::attribute(&tx, actor, &id, 1).await?;
        tx.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&id, &actor.id]).await?;
        crate::global_security::sync(&tx, Some((&id, &state))).await?;
        tx.commit().await?;
        Ok(BroughtIn { project_id: id, revision: 1, name: state.document.name })
    }
}
