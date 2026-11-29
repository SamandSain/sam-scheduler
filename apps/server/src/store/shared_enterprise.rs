//! Enterprise data shared by the projects of SAM's shared server:
//! an edit of a resource's code or field, a code type or a Global or EPS activity code in one imported project
//! changes the same object in every other project of the server that holds it. The Preview lists every such project
//! (`shared_followers`, bound into the route's Preview identity), and the Commit saves the project and all of them in
//! one PostgreSQL transaction (`save_shared`), each at the revision its Preview read, or nothing at all.
use super::{Account, Store, migration::BATCH_LOCK, xer_sources};
use crate::{authz::{self, Privilege}, error::Failure};
use sam_commands::{enterprise_sharing::{self, Follower}, lan::ProjectRevision};
use sam_domain::workspace::ProjectState;
use std::sync::Arc;
use tokio_postgres::IsolationLevel;

/// The head revision and saved state of a project, read inside `tx`.
async fn head(tx: &tokio_postgres::Transaction<'_>, id: &str) -> Result<Option<(i64, ProjectState)>, Failure> {
    let Some(row) = tx.query_opt(
        "SELECT p.head_revision, r.state_payload FROM sam_projects p
         JOIN sam_project_revisions r ON r.project_id = p.project_id AND r.revision = p.head_revision
         WHERE p.project_id = $1 AND p.converted_into IS NULL",
        &[&id],
).await? else { return Ok(None) };
    let revision: i64 = row.get(0);
    let payload: &[u8] = row.get(1);
    let bytes = xer_sources::materialize(tx, payload).await?;
    Ok(Some((revision, serde_json::from_slice(&bytes)?)))
}

impl Store {
    /// The other projects of the server that hold an enterprise object `after` (the staged state of project `id`)
    /// changes, each with the same change made, read in one snapshot. A project this account cannot open that holds
    /// the object refuses the change without being named; one it may open but not edit refuses at the Commit.
    pub(crate) async fn shared_followers(&self, account: &Account, id: &str, after: &ProjectState) -> Result<Vec<Follower>, Failure> {
        if !sam_commands::adopt::eligible(&after.document) {
            return Ok(Vec::new());
        }
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let Some((_, stored)) = head(&tx, id).await? else { return Err(Failure::NotFound) };
        let staged = after.clone();
        let plan = tokio::task::spawn_blocking(move || enterprise_sharing::plan(&stored, &staged))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        let Some(plan) = plan else {
            tx.commit().await?;
            return Ok(Vec::new());
        };
        let plan = Arc::new(plan);
        let ids: Vec<String> = tx.query(
            "SELECT project_id FROM sam_projects WHERE converted_into IS NULL AND project_id <> $1 ORDER BY project_id",
            &[&id],
).await?.iter().map(|row| row.get(0)).collect();
        let mut followers = Vec::new();
        // One project at a time: each may hold a large retained file.
        for other in ids {
            let Some((revision, state)) = head(&tx, &other).await? else { continue };
            let plan = plan.clone();
            let follower = tokio::task::spawn_blocking(move || plan.follow(revision, &state))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
            let Some(follower) = follower else { continue };
            if authz::authorize_project(&tx, account, &other, Privilege::View, false).await.is_err() {
                return Err(Failure::Invalid("Another project on this server that this account cannot open holds the same enterprise data, so the change cannot be made there too. Nothing was saved.".into()));
            }
            followers.push(follower);
        }
        tx.commit().await?;
        Ok(followers)
    }

    /// The staged project and every follower in one transaction, in the group saves' lock order: the project at its
    /// staged revision, each follower at the revision its Preview read (a stale one refuses as a Preview mismatch), and
    /// each saved with this account's own write privilege there. Any refusal saves nothing.
    pub(crate) async fn save_shared(
        &self, account: &Account, id: &str, project: ProjectRevision, changed: bool, followers: Vec<Follower>,
) -> Result<ProjectRevision, Failure> {
        if followers.is_empty() {
            return self.save_checked(id, account, project.revision, project.state, changed).await;
        }
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&BATCH_LOCK]).await?;
        let mut ids: Vec<&str> = followers.iter().map(|f| f.project.as_str()).chain(std::iter::once(id)).collect();
        ids.sort_unstable();
        ids.dedup();
        let rows = tx.query(
            "SELECT project_id, head_revision FROM sam_projects WHERE project_id = ANY($1) AND converted_into IS NULL
             ORDER BY project_id FOR NO KEY UPDATE",
            &[&ids],
).await?;
        if rows.len() != ids.len() {
            return Err(Failure::NotFound);
        }
        for row in rows {
            let project_id: &str = row.get(0);
            let current: i64 = row.get(1);
            if project_id == id {
                if current != project.revision {
                    return Err(Failure::Conflict(current));
                }
            } else if followers.iter().any(|f| f.project == project_id && f.revision != current) {
                return Err(Failure::PreviewMismatch);
            }
        }
        let saved = Self::save_in(&tx, id, account, project.revision, project.state, changed).await?;
        for follower in followers {
            let member = follower.project.clone();
            Self::save_in(&tx, &member, account, follower.revision, follower.state, follower.changed)
.await.map_err(|error| error.for_group_member(&member))?;
            fault_point!("pg:group-after-member")?;
        }
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(saved)
    }
}
