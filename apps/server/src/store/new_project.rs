use super::{Account, Store, eps, insert_initial_project, migration::BATCH_LOCK};
use crate::{admin_preferences, authz::{authorize_add_projects, authorize_eps_manager}, error::Failure, obs};
use sam_commands::lan::PreviewCommit;
use sam_domain::{new_project::{self, Preview, Receipt, Request}, workspace::ProjectState};
use tokio_postgres::{IsolationLevel, Transaction};

async fn stage(
    tx: &Transaction<'_>, actor: &Account, request: &Request, lock: bool,
) -> Result<(ProjectState, Preview), Failure> {
    let eps = if let Some(placement) = &request.placement {
        let namespace = placement.namespace.as_deref()
.ok_or_else(|| Failure::Invalid("Choose an EPS namespace and node on the server.".into()))?;
        match authorize_eps_manager(tx, namespace, actor, lock).await {
            Err(Failure::EpsForbidden) => authorize_add_projects(tx, actor, lock).await?,
            other => other?,
        }
        eps::read(tx, namespace).await?.into_directory()
    } else {
        authorize_add_projects(tx, actor, lock).await?;
        Default::default()
    };
    if tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[&request.id]).await?.is_some() {
        return Err(Failure::Invalid("Project ID already exists. Choose a different ID.".into()));
    }
    // A new project is in the group of whoever makes it, when that is one group (organization.rs).
    let mut request = request.clone();
    if request.manager.is_none() { request.manager = crate::organization::own_group(tx, &actor.id).await?; }
    let request = &request;
    let state = sam_commands::new_project::state(request).map_err(Failure::Invalid)?;
    let preview = new_project::preview(
        request, &state, &eps, &obs::load_directory(tx).await?, &admin_preferences::load(tx, false).await?,
).map_err(Failure::Invalid)?;
    Ok((state, preview))
}

impl Store {
    pub(crate) async fn preview_new_project(&self, actor: &Account, request: &Request) -> Result<Preview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let (_, preview) = stage(&tx, actor, request, false).await?;
        tx.commit().await?;
        Ok(preview)
    }

    pub(crate) async fn commit_new_project(
        &self, actor: &Account, approval: &PreviewCommit<Request>,
) -> Result<Receipt, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        for lock in [BATCH_LOCK, obs::LOCK, admin_preferences::LOCK] {
            tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&lock]).await?;
        }
        let request = &approval.request;
        let (state, preview) = stage(&tx, actor, request, true).await?;
        if preview.preview_sha256 != approval.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let id = request.id.as_str();
        if !insert_initial_project(&tx, id, &serde_json::to_vec(&state)?).await? {
            return Err(Failure::Invalid("Project ID already exists. Choose a different ID.".into()));
        }
        tx.execute(
            "UPDATE sam_project_revisions SET editor_account_id = $2 WHERE project_id = $1 AND revision = 1",
            &[&id, &actor.id],
).await?;
        crate::agents::attribute(&tx, actor, id, 1).await?;
        if let Some(placement) = &request.placement {
            if let Some(namespace) = &placement.namespace {
                eps::place_new_project(&tx, namespace, &placement.node, id).await?;
            }
        }
        crate::global_security::sync(&tx, Some((id, &state))).await?;
        // Theirs, whatever the team opens. In a group they work in they have it from there, and leave it behind with the group.
        let from_group = state.document.project_record.as_ref().and_then(|r| r.responsible_managers.get("project"));
        let theirs = crate::organization::own_group(&tx, &actor.id).await?;
        if theirs.is_none() || theirs.as_ref() != from_group {
            tx.execute(
                "INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')
                 ON CONFLICT (project_id, account_id) DO UPDATE SET profile = excluded.profile, granted_by_obs = NULL",
                &[&id, &actor.id],
).await?;
        }
        tx.commit().await?;
        Ok(Receipt { project: request.id.clone(), revision: 1 })
    }
}
