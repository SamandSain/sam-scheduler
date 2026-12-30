//! Reviewed project copy and guarded project delete on SAM's own server (STRUCTURE-015 part 2). SAM specification:
//! copies and deletes projects inside an the database database; this keeps the same reviewed Preview and Commit the
//! standalone workspace uses (`sam_commands::project_copy`) over PostgreSQL.
//!
//! Copy: any account that holds every project privilege, the access items and full visibility on the source (a copy
//! carries the whole project) may copy it. The copy is a new project at revision 1; the copier alone is granted it,
//! with the profile and resource roots held on the source. If the source sits in an EPS node and the copier manages
//! that namespace the copy is placed beside it; otherwise it is created unplaced and the Preview says so.
//! Delete: a server administrator only. Refused while the project is locked, has offline sessions, or other
//! projects hold relationships with its activities. Commit recomputes the Preview and does nothing if it differs.
use super::{Account, ProjectAccess, Store, eps, insert_initial_project, migration::BATCH_LOCK};
use crate::{authz::{Privilege, authorize_admin, authorize_project}, checkout::require_whole_project, error::Failure};
use sam_commands::{
    Session,
    lan::PreviewCommit,
    project_copy::{CopyPreview, CopyReceipt, CopyRequest, DeleteFacts, DeletePreview, DeleteReceipt, DeleteRequest, copy_preview_from_state, delete_preview_from_facts},
    reflection_project::{Request as ReflectionProjectRequest, stage_from_state as reflection_project_state},
};
use sam_domain::workspace::ProjectState;
use serde_json::json;
use tokio_postgres::{IsolationLevel, Transaction};

struct StagedCopy {
    preview: CopyPreview,
    state: ProjectState,
    /// The copier manages the source's EPS namespace, so the copy is placed beside the source.
    place: bool,
}

/// The same admission a new project passes (`Store::seed`), so a copy cannot carry what the server refuses to hold.
pub(super) fn admit(state: &ProjectState) -> Result<(), Failure> {
    sam_commands::resource_distribution::require_unplanned_recovery(&state.document).map_err(Failure::Invalid)?;
    let session = Session::from_persisted_state(state.clone(), 1).map_err(Failure::Invalid)?;
    sam_domain::structure_codes::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::thresholds::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::summaries::require_reviewed_admission(&session.state().summaries).map_err(Failure::Invalid)?;
    sam_domain::subject_udf::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::reflections::require_reviewed_admission(&session.state().reflections).map_err(Failure::Invalid)?;
    sam_commands::compat_conversion::require_conversion_record(session.document(), "Nothing was created.").map_err(Failure::Invalid)?;
    Ok(())
}

/// Reads the source and builds the copy and its Preview inside the caller's transaction.
/// With `reflection`, the copy is the working copy of the source's reflection (CONTROLS-005 part 3); `request` is then its copy request.
async fn stage_copy(tx: &Transaction<'_>, account: &Account, request: &CopyRequest, reflection: Option<&ReflectionProjectRequest>) -> Result<StagedCopy, Failure> {
    let loaded = Store::load_in(tx, &request.source, account, ProjectAccess::FullRead).await?;
    require_whole_project(&loaded.held, account)?;
    let taken = tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[&request.new_id]).await?.is_some();
    let mut notes = Vec::new();
    let mut place = false;
    let placement = tx.query_opt(
        "SELECT e.source_namespace, e.eps_source_id, n.name
         FROM sam_migration_eps_placements e
         JOIN sam_migration_projects p ON (e.source_namespace, e.project_source_id) = (p.source_namespace, p.source_id)
         JOIN sam_migration_eps_nodes n ON (n.source_namespace, n.source_id) = (e.source_namespace, e.eps_source_id)
         WHERE p.project_id = $1",
        &[&request.source],
).await?;
    match placement {
        None => notes.push("The source is not placed in an EPS node, so the copy is not placed in one either.".to_owned()),
        Some(row) => {
            let (namespace, node, name): (String, String, String) = (row.get(0), row.get(1), row.get(2));
            let manager = tx.query_opt(
                "SELECT 1 FROM sam_eps_managers g JOIN sam_active_credentials a USING (account_id)
                 WHERE g.source_namespace = $1 AND a.account_id = $2 AND a.token_digest = $3",
                &[&namespace, &account.id, &account.token_digest.as_slice()],
).await?.is_some();
            if manager {
                place = true;
                notes.push(format!("The copy is placed in EPS node {name} ({node}) of {namespace}, beside the source."));
            } else {
                notes.push(format!("The copy is not placed in an EPS node: only an EPS manager of {namespace} places projects, and this account is not one. An EPS manager can place it afterwards."));
            }
        }
    }
    notes.push(format!(
        "Only this account is granted the copy, with its profile {} and resource access on the source. A server administrator grants others.",
        loaded.held.profile
));
    // A new project's ID fits the server's Admin Preferences, ID Lengths.
    crate::admin_preferences::load(tx, false).await?.settings.id_lengths
.check(sam_domain::admin_preferences::IdKind::Project, &request.new_id).map_err(Failure::Invalid)?;
    let (preview, state) = match reflection {
        None => copy_preview_from_state(taken, &loaded.project.state, loaded.project.revision, request, &notes),
        Some(of) => reflection_project_state(taken, &loaded.project.state, loaded.project.revision, of, &notes),
    }.map_err(Failure::Invalid)?;
    Ok(StagedCopy { preview, state, place })
}

struct StagedDelete {
    preview: DeletePreview,
    bindings_released: usize,
}

async fn bound(tx: &Transaction<'_>, project: &str, kind: &str) -> Result<Vec<String>, Failure> {
    Ok(tx.query(
        "SELECT source_id FROM sam_company_projections WHERE project_id = $1 AND kind = $2 ORDER BY source_id",
        &[&project, &kind],
).await?.iter().map(|r| r.get(0)).collect())
}

/// Reads the project and everything that bears on deleting it inside the caller's transaction.
async fn stage_delete(tx: &Transaction<'_>, request: &DeleteRequest) -> Result<StagedDelete, Failure> {
    let id = request.project.as_str();
    let row = tx.query_opt(
        "SELECT p.head_revision, r.state_payload
         FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
         WHERE p.project_id = $1 AND p.converted_into IS NULL",
        &[&id],
).await?.ok_or(Failure::NotFound)?;
    let revision: i64 = row.get(0);
    let payload = super::xer_sources::materialize(tx, row.get(1)).await?;
    let state: ProjectState = serde_json::from_slice(&payload)?;
    let history: i64 = tx.query_one("SELECT count(*) FROM sam_project_revisions WHERE project_id = $1", &[&id]).await?.get(0);
    let mut refusals = Vec::new();
    if let Some(lock) = tx.query_opt("SELECT kind, holder_account_id FROM sam_project_locks WHERE project_id = $1", &[&id]).await? {
        let (kind, holder): (String, String) = (lock.get(0), lock.get(1));
        let words = if kind == "checked_out" { "checked out" } else { "held exclusively" };
        refusals.push(format!("The project is {words} by {holder}. Check it in or release it first."));
    }
    let offline: Vec<String> = tx.query(
        "SELECT account_id FROM sam_offline_sessions WHERE project_id = $1 ORDER BY account_id", &[&id],
).await?.iter().map(|r| r.get(0)).collect();
    if !offline.is_empty() {
        refusals.push(format!("Offline sessions are open on the project ({}). Reconnect or cancel them first.", offline.join(", ")));
    }
    // Other projects' saved heads: relationships with this project's activities, and baselines restored from it.
    let others = tx.query(
        "SELECT p.project_id,
                jsonb_path_exists(d.doc, '$.document.interproject_relationships[*] ? (@.predecessor.project == $id || @.successor.project == $id)',
                                  jsonb_build_object('id', $1::text)),
                ARRAY(SELECT b.key FROM jsonb_each(COALESCE(d.doc -> 'baselines', '{}'::jsonb)) b
                       WHERE b.value ->> 'inherited_from' = $1::text ORDER BY b.key)
         FROM sam_projects p
         JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision),
         LATERAL (SELECT convert_from(r.state_payload, 'UTF8')::jsonb AS doc) d
         WHERE p.project_id <> $1 AND p.converted_into IS NULL
         ORDER BY p.project_id",
        &[&id],
).await?;
    let mut linked = Vec::new();
    let mut inherited_elsewhere = Vec::new();
    for other in &others {
        let project: String = other.get(0);
        if other.get::<_, bool>(1) {
            linked.push(project.clone());
        }
        for baseline in other.get::<_, Vec<String>>(2) {
            inherited_elsewhere.push(format!("{project}: {baseline}"));
        }
    }
    if !linked.is_empty() {
        refusals.push(format!("Other projects have relationships with its activities ({}). Remove those relationships first.", linked.join(", ")));
    }
    let placement = tx.query_opt(
        "SELECT n.name || ' (' || e.eps_source_id || ')'
         FROM sam_migration_eps_placements e
         JOIN sam_migration_projects p ON (e.source_namespace, e.project_source_id) = (p.source_namespace, p.source_id)
         JOIN sam_migration_eps_nodes n ON (n.source_namespace, n.source_id) = (e.source_namespace, e.eps_source_id)
         WHERE p.project_id = $1",
        &[&id],
).await?.map(|r| r.get::<_, String>(0));
    let calendar_bindings = bound(tx, id, "calendar").await?;
    let resource_bindings = bound(tx, id, "resource").await?;
    let bindings_released = calendar_bindings.len() + resource_bindings.len();
    let facts = DeleteFacts {
        revision, name: state.document.name.clone(), history: history as usize, refusals, inherited_elsewhere,
        placement, calendar_bindings, resource_bindings,
    };
    let preview = delete_preview_from_facts(request, facts, &state).map_err(Failure::Invalid)?;
    Ok(StagedDelete { preview, bindings_released })
}

pub(super) async fn baseline_conversion_placement(tx: &Transaction<'_>, source: &str) -> Result<Option<String>, Failure> {
    let staged = stage_delete(tx, &DeleteRequest { project: source.into() }).await?;
    if !staged.preview.refusals.is_empty() {
        return Err(Failure::Invalid(format!("Project {source} cannot be converted. {}", staged.preview.refusals.join(" "))));
    }
    Ok(tx.query_opt(
        "SELECT json_build_array(e.source_namespace, e.eps_source_id)::text
         FROM sam_migration_eps_placements e
         JOIN sam_migration_projects p ON (e.source_namespace,e.project_source_id)=(p.source_namespace,p.source_id)
         WHERE p.project_id=$1",
        &[&source],
).await?.map(|row| row.get(0)))
}

impl Store {
    /// What a copy would carry and leave behind; stores nothing. Needs every privilege on the source.
    pub(crate) async fn preview_project_copy(&self, account: &Account, request: &CopyRequest) -> Result<CopyPreview, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let staged = stage_copy(&tx, account, request, None).await?;
        tx.commit().await?;
        Ok(staged.preview)
    }

    /// Store the reviewed copy as a new project, grant it to the copier and, where allowed, place it beside the source.
    pub(crate) async fn commit_project_copy(&self, account: &Account, commit: PreviewCommit<CopyRequest>) -> Result<CopyReceipt, Failure> {
        self.commit_staged_copy(account, &commit.request, &commit.preview_sha256, None).await
    }

    /// What making the source's reflection into a project would carry; stores nothing. Same privileges as a copy.
    pub(crate) async fn preview_reflection_project(&self, account: &Account, request: &ReflectionProjectRequest) -> Result<CopyPreview, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let staged = stage_copy(&tx, account, &request.copy_request(), Some(request)).await?;
        tx.commit().await?;
        Ok(staged.preview)
    }

    /// Store the reviewed reflection project (CONTROLS-005 part 3) exactly as a reviewed copy is stored.
    pub(crate) async fn commit_reflection_project(&self, account: &Account, commit: PreviewCommit<ReflectionProjectRequest>) -> Result<CopyReceipt, Failure> {
        self.commit_staged_copy(account, &commit.request.copy_request(), &commit.preview_sha256, Some(&commit.request)).await
    }

    async fn commit_staged_copy(&self, account: &Account, request: &CopyRequest, preview_sha256: &str, reflection: Option<&ReflectionProjectRequest>) -> Result<CopyReceipt, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        // The copy may be placed in the EPS tree, which every directory change serialises on.
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        let held = authorize_project(&tx, account, &request.source, Privilege::View, true).await?;
        require_whole_project(&held, account)?;
        // A save of the source waits until the copy is committed, so the Preview and the copy are one revision.
        tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1 FOR SHARE", &[&request.source]).await?.ok_or(Failure::NotFound)?;
        let staged = stage_copy(&tx, account, request, reflection).await?;
        if staged.preview.preview_sha256 != preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        admit(&staged.state)?;
        let id = request.new_id.as_str();
        let bytes = serde_json::to_vec(&staged.state)?;
        if !insert_initial_project(&tx, id, &bytes).await? {
            return Err(Failure::Invalid(format!("Project {id} already exists. Nothing was copied.")));
        }
        tx.execute("UPDATE sam_project_revisions SET editor_account_id = $2 WHERE project_id = $1 AND revision = 1", &[&id, &account.id]).await?;
        crate::agents::attribute(&tx, account, id, 1).await?;
        tx.execute(
            "INSERT INTO sam_project_memberships (project_id, account_id, profile, resource_roots)
             SELECT $1, account_id, profile, resource_roots FROM sam_project_memberships WHERE project_id = $2 AND account_id = $3",
            &[&id, &request.source, &account.id],
).await?;
        crate::team_access::project(&tx, Some(id)).await?;
        let placed = if staged.place { eps::place_copied_project(&tx, &request.source, id).await?.is_some() } else { false };
        tx.execute(
            "INSERT INTO sam_project_copy_log (action, project_id, source_project_id, project_name, account_id, revision, detail)
             VALUES ('copy', $1, $2, $3, $4, 1, $5)",
            &[&id, &request.source, &request.new_name, &account.id,
              &json!({"source_revision": staged.preview.source_revision, "preview_sha256": staged.preview.preview_sha256, "placed": placed, "reflection": reflection.map(|of| of.reflection.as_str())})],
).await?;
        tx.commit().await?;
        Ok(CopyReceipt { project: id.to_owned(), revision: 1, source: request.source.clone(), source_revision: staged.preview.source_revision })
    }

    /// A whole copy of `source` for `account`, who need not be able to open it: the caller has decided that they get one
    /// (exercises.rs) and holds BATCH_LOCK.
    pub(crate) async fn copy_for(tx: &Transaction<'_>, account: &Account, source: &str, new_id: &str, new_name: &str) -> Result<(), Failure> {
        let row = tx.query_opt(
            "SELECT p.head_revision, r.state_payload FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
             WHERE p.project_id = $1 AND p.converted_into IS NULL FOR SHARE OF p", &[&source]).await?.ok_or(Failure::NotFound)?;
        let revision: i64 = row.get(0);
        let state: ProjectState = serde_json::from_slice(&super::xer_sources::materialize(tx, row.get(1)).await?)?;
        let (id, name) = (new_id.to_owned(), new_name.to_owned());
        let mark = crate::class::mark();
        let copy = tokio::task::spawn_blocking(move || sam_commands::exercises::own_copy(&state, &id, &name, mark.as_deref()))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        admit(&copy)?;
        if !insert_initial_project(tx, new_id, &serde_json::to_vec(&copy)?).await? { return Err(Failure::ProjectIdTaken(new_id.into())); }
        tx.execute("UPDATE sam_project_revisions SET editor_account_id = $2 WHERE project_id = $1 AND revision = 1", &[&new_id, &account.id]).await?;
        tx.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')", &[&new_id, &account.id]).await?;
        crate::team_access::project(tx, Some(new_id)).await?;
        crate::global_security::sync(tx, Some((new_id, &copy))).await?;
        let placed = eps::place_copied_project(tx, source, new_id).await?.is_some();
        tx.execute(
            "INSERT INTO sam_project_copy_log (action, project_id, source_project_id, project_name, account_id, revision, detail) VALUES ('copy', $1, $2, $3, $4, 1, $5)",
            &[&new_id, &source, &new_name, &account.id, &json!({"source_revision": revision, "placed": placed, "exercise": true})]).await?;
        Ok(())
    }

    /// What a delete would remove and every reason it is refused; deletes nothing. Server administrators only.
    pub(crate) async fn preview_project_delete(&self, account: &Account, request: &DeleteRequest) -> Result<DeletePreview, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, account, false).await?;
        let staged = stage_delete(&tx, request).await?;
        tx.commit().await?;
        Ok(staged.preview)
    }

    /// Delete the reviewed project with its history, grants, layouts, discussion, locks, offline records, company
    /// bindings and EPS placement in one transaction. Nothing is deleted if the Preview differs or has a refusal.
    pub(crate) async fn commit_project_delete(&self, account: &Account, commit: PreviewCommit<DeleteRequest>) -> Result<DeleteReceipt, Failure> {
        let id = commit.request.project.as_str();
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        authorize_admin(&tx, account, true).await?;
        // No save of the project can slip in between the Preview below and the delete.
        tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1 FOR UPDATE", &[&id]).await?.ok_or(Failure::NotFound)?;
        let staged = stage_delete(&tx, &commit.request).await?;
        if staged.preview.preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        if !staged.preview.refusals.is_empty() {
            return Err(Failure::Invalid(format!("Project {id} was not deleted. {}", staged.preview.refusals.join(" "))));
        }
        let placement_removed = eps::release_project_mapping(&tx, id).await?;
        for table in ["sam_layouts", "sam_reports", "sam_shared_records", "sam_activity_posts", "sam_activity_read_state", "sam_activity_owners", "sam_project_locks",
                      "sam_offline_history", "sam_offline_sessions", "sam_offline_projects", "sam_project_memberships", "sam_project_shares", "sam_project_sharing"] {
            tx.execute(&format!("DELETE FROM {table} WHERE project_id = $1"), &[&id]).await?;
        }
        // The head row and its revision rows point at each other (the head foreign key is deferred to commit).
        let sources: Vec<String> = tx.query(
            "SELECT DISTINCT sha256 FROM sam_revision_xer_sources WHERE project_id = $1 ORDER BY sha256",
            &[&id],
).await?.iter().map(|row| row.get(0)).collect();
        let removed = tx.execute("DELETE FROM sam_project_revisions WHERE project_id = $1", &[&id]).await?;
        for digest in sources {
            tx.execute(
                "DELETE FROM sam_xer_sources s WHERE s.sha256 = $1 AND NOT EXISTS
                 (SELECT 1 FROM sam_revision_xer_sources r WHERE r.sha256 = s.sha256)",
                &[&digest],
).await?;
        }
        tx.execute("DELETE FROM sam_projects WHERE project_id = $1", &[&id]).await?;
        tx.execute(
            "INSERT INTO sam_project_copy_log (action, project_id, source_project_id, project_name, account_id, revision, detail)
             VALUES ('delete', $1, NULL, $2, $3, $4, $5)",
            &[&id, &staged.preview.name, &account.id, &staged.preview.revision,
              &json!({"revisions_removed": removed, "preview_sha256": staged.preview.preview_sha256, "placement_removed": placement_removed})],
).await?;
        tx.commit().await?;
        Ok(DeleteReceipt {
            project: id.to_owned(),
            revisions_removed: removed as usize,
            placement_removed,
            calendar_bindings_released: staged.bindings_released,
        })
    }
}
