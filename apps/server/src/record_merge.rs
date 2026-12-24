//! Record-level merging of concurrent shared edits on SAM's own server. The rules are
//! `sam_commands::record_merge` (a three-way merge with a conflict list); this module reads the three states in one
//! transaction and saves the merge through the one shared save (`Store::save_in`), so the lock, the profile and the
//! revision check all apply. SAM specification, not parity.
//!
//! A merge saves a whole project state, so it needs what a check-in and an offline reconnect need: the route's
//! write privilege, every project privilege and full visibility (SAM's choice; a narrower editor refreshes and makes
//! the change again). Preview writes nothing. Commit repeats the merge under the project's row lock and saves only
//! when the project is still at the revision the Preview merged onto and the digest matches. A project set to schedule
//! automatically has its dates calculated before the merge is saved (`calculated`).
use crate::{
    authz::{Privilege, authorize_project},
    checkout::require_whole_project,
    error::Failure,
    offline::{admit, head_for_update},
    store::{Account, Store},
};
use sam_commands::lan::{ProjectRevision, ScheduleRequest};
use sam_commands::record_merge::{self, Commit, Preview, Request, Undo, Undone};
use sam_domain::workspace::ProjectState;
use tokio_postgres::Transaction;

async fn state_at(tx: &Transaction<'_>, project_id: &str, revision: i64) -> Result<ProjectState, Failure> {
    let row = tx.query_opt(
        "SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project_id, &revision],
).await?.ok_or_else(|| Failure::Invalid(format!(
        "Revision {revision}, which your edit was made at, is no longer kept, so the edit cannot be merged. Refresh and make the change again."
)))?;
    let payload = crate::store::xer_sources::materialize(tx, row.get(0)).await?;
    Ok(serde_json::from_slice(&payload)?)
}

/// Read the three states and plan the merge, in the caller's transaction.
async fn planned(
    tx: &Transaction<'_>, account: &Account, project_id: &str, request: &Request, mine: &ProjectState, head: i64,
) -> Result<record_merge::Planned, Failure> {
    let base = state_at(tx, project_id, request.base_revision).await?;
    let theirs = if head == request.base_revision { base.clone() } else { state_at(tx, project_id, head).await? };
    record_merge::plan(project_id, &account.id, request.base_revision, head, &base, mine, &theirs, &request.resolutions)
.map_err(Failure::Invalid)
}

/// The merged project with its dates calculated when the project is set to schedule automatically. A client that edits
/// such a project calculates before it saves, and the server's own saves (jobs, Apply Actuals) do the same with this
/// one engine call (`sam_commands::lan::schedule_project`, the project's own options and data date). A project that is
/// not set to schedule automatically is saved uncalculated, as an ordinary edit of it is: Schedule is a separate,
/// reviewed step. A calculation that cannot be made (for example a resource review is still required) leaves the merge
/// saved uncalculated rather than refusing it; the saved project then says so (`record_merge::schedule_note`).
pub(crate) fn calculated(merged: ProjectState, head: i64) -> ProjectState {
    if !merged.document.settings.automatic_scheduling {
        return merged;
    }
    let current = ProjectRevision { revision: head, state: merged.clone() };
    let request = ScheduleRequest { expected_revision: head, edit: None, data_date: None, options: None };
    sam_commands::lan::schedule_project(current, request, Default::default()).unwrap_or(merged)
}

impl Store {
    /// Preview: the merge of the user's edit onto the project now, with its conflicts. Writes nothing.
    pub(crate) async fn record_merge_preview(&self, account: &Account, project_id: &str, request: Request) -> Result<Preview, Failure> {
        let mine = admit(request.state.clone(), request.base_revision)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, account, project_id, Privilege::EditActivities, false).await?;
        require_whole_project(&held, account)?;
        let head: i64 = tx.query_opt("SELECT head_revision FROM sam_projects WHERE project_id = $1", &[&project_id])
.await?.ok_or(Failure::NotFound)?.get(0);
        let planned = planned(&tx, account, project_id, &request, &mine, head).await?;
        // A Preview never writes: the transaction ends without a commit.
        tx.rollback().await?;
        Ok(planned.preview)
    }

    /// Takes one saved change of the caller's own back out of the project as it is now, in one step. It reverses only values
    /// that change set, so it needs no more than the change did: editing the project, and seeing as much of it as then.
    pub(crate) async fn undo_own_change(&self, account: &Account, project_id: &str, request: Undo) -> Result<Undone, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, account, project_id, Privilege::EditActivities, true).await?;
        if !crate::sharing::may_undo(&tx, &held, &account.id, project_id, request.revision).await? { return Err(Failure::Forbidden); }
        let head = head_for_update(&tx, project_id).await?;
        let saved_by = tx.query_opt(
            "SELECT editor_account_id FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project_id, &request.revision],
).await?.and_then(|row| row.get::<_, Option<String>>(0));
        if request.revision < 2 || saved_by.as_deref() != Some(account.id.as_str()) {
            return Err(Failure::Invalid("Only a saved change of your own can be undone.".into()));
        }
        let after = state_at(&tx, project_id, request.revision).await?;
        let before = state_at(&tx, project_id, request.revision - 1).await?;
        let now = if head == request.revision { after.clone() } else { state_at(&tx, project_id, head).await? };
        let (merged, kept) = record_merge::undo(project_id, &account.id, request.revision, head, &before, &after, &now).map_err(Failure::Invalid)?;
        let Some(merged) = merged else {
            tx.rollback().await?;
            return Ok(Undone { project: ProjectRevision { revision: head, state: now }, changed: false, kept });
        };
        let merged = admit(merged, head)?;
        let merged = if merged.calculation.is_some() { merged } else { calculated(merged, head) };
        let project = Self::save_in(&tx, project_id, account, head, merged, true).await?;
        tx.commit().await?;
        Ok(Undone { project, changed: true, kept })
    }

    /// Commit: the same merge, under the project's row lock, saved as the next revision. Zero writes when the project
    /// moved again since the Preview, the digest differs, a conflict is left, or a permission was lost.
    pub(crate) async fn record_merge_commit(&self, account: &Account, project_id: &str, commit: Commit) -> Result<ProjectRevision, Failure> {
        let mine = admit(commit.request.state.clone(), commit.request.base_revision)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, account, project_id, Privilege::EditActivities, true).await?;
        require_whole_project(&held, account)?;
        let head = head_for_update(&tx, project_id).await?;
        if head != commit.head_revision {
            return Err(Failure::Conflict(head));
        }
        let planned = planned(&tx, account, project_id, &commit.request, &mine, head).await?;
        if planned.preview.preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let Some(merged) = planned.merged else {
            return Err(Failure::Invalid(format!(
                "{} conflicts still need a choice (mine or theirs). Nothing was saved.", planned.preview.unresolved.len()
)));
        };
        let merged = calculated(admit(merged, head)?, head);
        let saved = Self::save_in(&tx, project_id, account, head, merged, planned.preview.changes_project).await?;
        tx.commit().await?;
        Ok(saved)
    }
}
