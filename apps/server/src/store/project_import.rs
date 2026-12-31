//! Reviewed XER/XML admission and replacement with the same staged state as the local import.
use super::{Account, Store, insert_initial_project, migration, origins_match};
use crate::{
    authz::{Privilege, authorize_add_projects, authorize_admin, authorize_project},
    checkout,
    error::Failure,
    global_security, obs,
};
use sam_commands::{
    lan::{PreviewCommit, project_read_scope},
    obs_import::{self, AccessChange, AccessGrant, FileRequest, FileSource, SharedPreview, WorkbookProject, WorkbookReview},
};
use sam_domain::{
    global_security::{Settings, ancestors},
    obs::Directory,
    workspace::ProjectState,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::{IsolationLevel, Transaction};

const RECEIPTS: &str = "sam-reviewed-compat-file-import";

impl Store {
    pub(crate) async fn preview_project_import(
        &self,
        actor: &Account,
        request: &FileRequest,
) -> Result<SharedPreview, Failure> {
        // Serializable: a cancellation for a read/write dependency runs the review again (store::serializable).
        super::serializable(|| self.review_project_import(actor, request, None)).await
    }

    pub(crate) async fn commit_project_import(
        &self,
        actor: &Account,
        request: &PreviewCommit<FileRequest>,
) -> Result<SharedPreview, Failure> {
        super::serializable(|| self.review_project_import(actor, &request.request, Some(&request.preview_sha256)))
.await
    }

    async fn review_project_import(
        &self,
        actor: &Account,
        request: &FileRequest,
        approved: Option<&str>,
) -> Result<SharedPreview, Failure> {
        let (mut members, policy) = request.members().map_err(Failure::Invalid)?;
        let commit = approved.is_some();
        let mut connection = self.pool().get().await?;
        let tx = connection
.build_transaction()
.isolation_level(IsolationLevel::Serializable)
.read_only(!commit)
.start()
.await?;
        if commit {
            for lock in [migration::BATCH_LOCK, global_security::LOCK, obs::LOCK] {
                tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&lock])
.await?;
            }
        }
        // N34: an XLSX import needs the Import XLSX global privilege; other imports need an administrator, unless the file
        // only adds projects and editors add projects on this server.
        let adds_only = !request.is_xlsx() && members.iter().all(|(revision, _)| *revision == 0);
        if request.is_xlsx() {
            global_security::authorize_privilege(&tx, actor, sam_domain::global_security::IMPORT_XLSX, commit).await?;
        } else if adds_only {
            authorize_add_projects(&tx, actor, commit).await?;
        } else {
            authorize_admin(&tx, actor, commit).await?;
        }
        if commit {
            // The settings row controls global profiles and the effective OBS grants.
            tx.query_opt(
                "SELECT 1 FROM sam_global_security WHERE only_row FOR SHARE",
                &[],
)
.await?;
        }
        if !request.is_xlsx() && members.iter().any(|(revision, _)| *revision == 0) {
            // Edit OBS can participate in a fully authorized replacement. Creating a
            // project and its first explicit grant requires provisioning authority.
            let provisioning = Account {
                global: None,
..actor.clone()
            };
            if adds_only { authorize_add_projects(&tx, &provisioning, commit).await?; }
            else { authorize_admin(&tx, &provisioning, commit).await?; }
        }
        let receipt_digest = Sha256::digest(serde_json::to_vec(&(&actor.id, request, approved))?);
        if let Some(token) = approved {
            if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Failure::PreviewMismatch);
            }
            if let Some(receipt) =
                migration::reviewed_receipt(&tx, RECEIPTS, token, receipt_digest.as_ref()).await?
            {
                tx.commit().await?;
                return Ok(receipt);
            }
        }

        // r35-B: a project of the file whose ID this server already stores is added as a new project under the next
        // free ID (ID-1, ID-2,...) when the request asks for it; renamed here, before anything is staged.
        let copy_notes = if request.new_copies.is_empty() {
            Vec::new()
        } else {
            if request.is_xlsx() {
                return Err(Failure::Invalid("A workbook import cannot add projects as copies.".into()));
            }
            let stored: BTreeSet<String> = tx
.query("SELECT project_id FROM sam_projects", &[])
.await?
.into_iter()
.map(|row| row.get::<_, String>(0))
.collect();
            obs_import::add_copies(&mut members, &request.new_copies, &stored).map_err(Failure::Invalid)?
        };
        let mut before = BTreeMap::new();
        let ordered: BTreeMap<_, _> = members
.iter()
.map(|(revision, d)| (&d.input.project.id, *revision))
.collect();
        for (id, expected) in ordered {
            let sql = "SELECT p.head_revision, r.state_payload FROM sam_projects p
                JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
                WHERE p.project_id = $1";
            let row = if commit {
                tx.query_opt(&format!("{sql} FOR UPDATE OF p"), &[id])
.await?
            } else {
                tx.query_opt(sql, &[id]).await?
            };
            let revision = row.as_ref().map_or(0, |r| r.get(0));
            if row.is_some() && expected == 0 {
                return Err(Failure::Invalid(format!(
                    "Project {id} already exists. Choose an explicit replacement revision."
)));
            }
            if row.is_some() {
                let held = authorize_project(&tx, actor, id, Privilege::View, commit).await?;
                checkout::require_whole_project(&held, actor)?;
            }
            if revision != expected {
                return Err(Failure::GroupConflict {
                    project: id.clone(),
                    revision,
                });
            }
            if let Some(row) = row {
                // The Preview's transaction is read-only and may not lock the head row; the Commit locks it.
                if commit {
                    checkout::require_no_lock(&tx, id).await?;
                } else {
                    checkout::require_no_lock_in_preview(&tx, id).await?;
                }
                // A retained XER is stored once and the revision keeps only its digest: materialize before reading,
                // as every other typed read of a saved project does.
                let payload = super::xer_sources::materialize(&*tx, row.get(1)).await?;
                before.insert(id.clone(), (revision, serde_json::from_slice(&payload)?));
            }
        }

        let current_obs = obs::load_directory(&tx).await?;
        let mut staged =
            obs_import::stage(&current_obs, &before, &members, policy).map_err(Failure::Invalid)?;
        staged.preview.notes.extend(copy_notes);
        let obs_changed = !staged.change.upsert.is_empty();
        if request.is_xlsx() && obs_changed {
            return Err(Failure::Invariant("An XLSX import cannot change the OBS directory."));
        }
        // An editor's file may bring its own OBS elements along, and leaves the ones the company has as they are.
        if adds_only && staged.change.upsert.keys().any(|id| current_obs.nodes.contains_key(id)) {
            match authorize_admin(&tx, actor, false).await {
                Err(Failure::AdminRequired) => return Err(Failure::Invalid("This file would change OBS elements the company already has, which only a SAM administrator does. Choose Keep Existing, or ask an administrator. Nothing was saved.".into())),
                other => other?,
            }
        }
        let after_obs = if obs_changed {
            current_obs
.apply_project_import(&staged.change)
.map_err(Failure::Invalid)?
        } else {
            current_obs
        };
        require_scope(&tx, actor, &staged.states, commit).await?;
        let settings = global_security::load(&tx, false).await?;
        let access_changes =
            project_access(&tx, actor, &staged.preview, &settings, &after_obs).await?;
        let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(
            "sam-shared-source-file-import-v1",
            &actor.id,
            request,
            &staged.preview.preview_sha256,
            &settings,
            &access_changes,
))?);
        // One approval code only: the inner Preview carries the same code the Commit accepts (a reader of the printed
        // Preview used to find two different codes and the inner one failed the Commit with preview_mismatch).
        let mut import = staged.preview;
        import.preview_sha256 = preview_sha256.clone();
        let preview = SharedPreview {
            import,
            access_changes,
            workbook: match &request.source {
                FileSource::Xlsx { bytes, .. } => Some(WorkbookReview {
                    sha256: sam_domain::sha256(bytes),
                    bytes: bytes.len(),
                    projects: staged.states.iter().map(|state| {
                        let input = &state.document.input;
                        WorkbookProject {
                            id: input.project.id.clone(),
                            activities: input.activities.len(),
                            relationships: input.relationships.len(),
                            wbs_rows: input.wbs.len(),
                        }
                    }).collect(),
                }),
                _ => None,
            },
            preview_sha256,
        };
        if let Some(token) = approved {
            if token != preview.preview_sha256 {
                return Err(Failure::PreviewMismatch);
            }
            let file = match &request.source { FileSource::Xer { bytes, .. } | FileSource::Xml { bytes } => Some(sam_domain::sha256(bytes)), FileSource::Xlsx { .. } => None };
            for (project, state) in preview.import.projects.iter().zip(&staged.states) {
                let id = &project.project;
                // A project set to schedule automatically is calculated when it is saved, as every later save is
                //.
                let calculated;
                let state = if state.calculation.is_none() && state.document.settings.automatic_scheduling {
                    calculated = crate::record_merge::calculated(state.clone(), project.expected_revision);
                    &calculated
                } else {
                    state
                };
                let bytes = serde_json::to_vec(state)?;
                if project.expected_revision == 0 {
                    if !insert_initial_project(&tx, id, &bytes).await? {
                        return Err(Failure::PreviewMismatch);
                    }
                    tx.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, 'Editor')",
                        &[id, &actor.id]).await?;
                    // Whoever brings a project in owns it, as whoever makes one does (sharing.rs).
                    tx.execute("UPDATE sam_project_revisions SET editor_account_id = $2 WHERE project_id = $1 AND revision = 1", &[id, &actor.id]).await?;
                } else {
                    let current = project.expected_revision;
                    let next = current
.checked_add(1)
.ok_or(Failure::Invariant("Project revisions exhausted."))?;
                    if tx.execute("UPDATE sam_projects SET head_revision = $3 WHERE project_id = $1 AND head_revision = $2",
                        &[id, &current, &next]).await? != 1 {
                        return Err(Failure::PreviewMismatch);
                    }
                    // Stored like every other revision: the XER once in sam_xer_sources, its roles recorded.
                    super::xer_sources::insert_revision(&tx, id, next, &bytes, state, Some(&actor.id)).await?;
                }
                super::bring_in::came_from(&tx, id, project.expected_revision + 1, file.as_deref()).await?;
            }
            if obs_changed {
                obs::write_directory(&tx, actor, &after_obs).await?;
            }
            for state in &staged.states {
                global_security::sync(&tx, Some((&state.document.input.project.id, state))).await?;
            }
            migration::record_reviewed_receipt(
                &tx,
                RECEIPTS,
                token,
                receipt_digest.as_ref(),
                &preview,
)
.await?;
        }
        tx.commit().await?;
        Ok(preview)
    }
}

async fn require_scope(
    tx: &Transaction<'_>,
    actor: &Account,
    states: &[ProjectState],
    lock: bool,
) -> Result<(), Failure> {
    let selected: BTreeMap<_, _> = states
.iter()
.map(|s| (&s.document.input.project.id, &s.document))
.collect();
    for state in states {
        sam_domain::baselines::require_readable_admission(state).map_err(Failure::Invalid)?;
        sam_domain::structure_codes::require_reviewed_admission(&state.document)
.map_err(Failure::Invalid)?;
        sam_domain::thresholds::require_reviewed_admission(&state.document)
.map_err(Failure::Invalid)?;
        sam_domain::subject_udf::require_reviewed_admission(&state.document)
.map_err(Failure::Invalid)?;
        sam_commands::resource_distribution::require_unplanned_recovery(&state.document)
.map_err(Failure::Invalid)?;
        for (id, required) in project_read_scope(state).map_err(Failure::Invalid)? {
            if let Some(peer) = selected.get(&id) {
                let origins: BTreeSet<_> = [&peer.source_xer, &peer.original_source_xer]
.into_iter()
.flatten()
.map(|source| source.sha256.clone())
.collect();
                if !required.is_subset(&origins) {
                    return Err(Failure::NotFound);
                }
            } else {
                authorize_project(tx, actor, &id, Privilege::View, lock).await?;
                let sql = "SELECT p.project_id,
                    convert_from(r.state_payload, 'UTF8')::jsonb #>> '{document,original_source_xer,sha256}',
                    convert_from(r.state_payload, 'UTF8')::jsonb #>> '{document,source_xer,sha256}'
                    FROM sam_projects p JOIN sam_project_revisions r
                    ON (r.project_id, r.revision) = (p.project_id, p.head_revision) WHERE p.project_id = $1";
                let row = if lock {
                    tx.query_opt(&format!("{sql} FOR SHARE OF p"), &[&id])
.await?
                } else {
                    tx.query_opt(sql, &[&id]).await?
                };
                if row.is_none_or(|row| !origins_match(&row, &required)) {
                    return Err(Failure::NotFound);
                }
            }
        }
    }
    Ok(())
}

async fn project_access(
    tx: &Transaction<'_>,
    actor: &Account,
    preview: &obs_import::Preview,
    settings: &Settings,
    after_obs: &Directory,
) -> Result<Vec<AccessChange>, Failure> {
    let accounts: BTreeSet<_> = settings.user_obs.iter().map(|u| &u.account).collect();
    let mut changes = Vec::new();
    for project in &preview.projects {
        let before: BTreeMap<String, AccessGrant> = tx.query(
            "SELECT account_id, profile, granted_by_obs FROM sam_project_memberships WHERE project_id = $1 AND granted_by_obs IS DISTINCT FROM ''",
            &[&project.project],
).await?.into_iter().map(|r| {
            (r.get(0), AccessGrant { profile: r.get(1), obs: r.get(2) })
        }).collect();
        let mut after: BTreeMap<_, _> = before
.iter()
.filter(|(_, grant)| grant.obs.is_none())
.map(|(id, grant)| (id.clone(), grant.clone()))
.collect();
        if project.expected_revision == 0 {
            after.insert(
                actor.id.clone(),
                AccessGrant {
                    profile: "Editor".into(),
                    obs: None,
                },
);
        }
        if let Some(manager) = project.managers.get("project") {
            let chain = ancestors(after_obs, manager);
            for account in &accounts {
                if let Some((element, profile)) = settings.obs_profile(account, &chain) {
                    after.entry((*account).clone()).or_insert(AccessGrant {
                        profile,
                        obs: Some(element),
                    });
                }
            }
        }
        let ids: BTreeSet<_> = before.keys().chain(after.keys()).collect();
        for account in ids {
            if before.get(account) != after.get(account) {
                changes.push(AccessChange {
                    project: project.project.clone(),
                    account: account.clone(),
                    before: before.get(account).cloned(),
                    after: after.get(account).cloned(),
                });
            }
        }
    }
    Ok(changes)
}
