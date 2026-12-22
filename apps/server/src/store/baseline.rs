use super::{Account, ProjectAccess, Store, eps, insert_initial_project, migration::BATCH_LOCK, require_read_scope};
use crate::error::Failure;
use sam_commands::{BaselineRestore, baseline_conversion as conversion, lan::{BaselineRestoreReceipt, BaselineRestoreRequest, PreviewCommit, ProjectRevision}};
use sam_domain::{baselines::Baseline, sha256, strict_json, workspace::ProjectState};
use serde::Deserialize;
use tokio_postgres::Transaction;

impl Store {
    pub(crate) async fn commit_baseline_maintenance(
        &self, id: &str, account: &Account, mut approval: PreviewCommit<sam_commands::baseline_network::Request>,
) -> Result<ProjectRevision, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let held = crate::authz::authorize_project(&tx, account, id, account.write_privilege()?, true).await?;
        if approval.request.updates_baseline() && !held.visibility().is_full() {
            return Err(Failure::Forbidden);
        }
        let current = Self::load_in(&tx, id, account, ProjectAccess::Write).await?.project;
        if current.revision != approval.request.expected_revision {
            return Err(Failure::Conflict(current.revision));
        }
        if approval.request.uses_activity_options() {
            let mode = crate::user_preferences::load(&tx, &account.id, true).await?.settings.baseline_match;
            approval.request.set_match_mode(mode);
        }
        let (preview, changed) = tokio::task::spawn_blocking(move || {
            let (preview, changed) = sam_commands::baseline_network::preview(current, &approval.request).map_err(Failure::Invalid)?;
            if preview.preview_sha256 != approval.preview_sha256 {
                return Err(Failure::PreviewMismatch);
            }
            Ok((preview, changed))
        }).await.map_err(Failure::internal)??;
        let saved = Self::save_in(&tx, id, account, preview.project.revision, preview.project.state, changed).await?;
        tx.commit().await?;
        Ok(saved)
    }

    pub(crate) async fn preview_baseline_conversion(
        &self, id: &str, account: &Account, request: conversion::Request,
) -> Result<conversion::Preview, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
.read_only(true).start().await?;
        let (_, preview) = stage_conversion(&tx, id, account, &request, false).await?;
        tx.commit().await?;
        Ok(preview)
    }

    pub(crate) async fn commit_baseline_conversion(
        &self, id: &str, account: &Account, approval: PreviewCommit<conversion::Request>,
) -> Result<ProjectRevision, Failure> {
        // Serializable: a cancellation for a read/write dependency runs the Commit again (store::serializable).
        super::serializable(|| self.commit_baseline_conversion_once(id, account, &approval)).await
    }

    async fn commit_baseline_conversion_once(
        &self, id: &str, account: &Account, approval: &PreviewCommit<conversion::Request>,
) -> Result<ProjectRevision, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(tokio_postgres::IsolationLevel::Serializable).start().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        let (state, preview) = stage_conversion(&tx, id, account, &approval.request, true).await?;
        if preview.preview_sha256 != approval.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let saved = Self::save_in(&tx, id, account, preview.owner_revision, state, true).await?;
        for source in preview.converted {
            eps::retire_project_placement(&tx, &source.source_id).await?;
            let changed = tx.execute(
                "UPDATE sam_projects SET converted_into=$2, converted_baseline=$3, converted_placement=$4
                 WHERE project_id=$1 AND head_revision=$5 AND converted_into IS NULL",
                &[&source.source_id, &id, &source.baseline_id, &source.source_placement, &source.source_revision],
).await?;
            if changed != 1 {
                return Err(Failure::PreviewMismatch);
            }
        }
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(saved)
    }
}

async fn stage_conversion(
    tx: &Transaction<'_>, id: &str, account: &Account, request: &conversion::Request, commit: bool,
) -> Result<(ProjectState, conversion::Preview), Failure> {
    use crate::{authz::{Privilege, authorize_project}, checkout::{require_no_lock, require_whole_project}};
    request.validate(id).map_err(Failure::Invalid)?;
    let owner = Store::load_in(tx, id, account, ProjectAccess::Write).await?.project;
    if owner.revision != request.expected_revision {
        return Err(Failure::Conflict(owner.revision));
    }
    let mut sources = Vec::new();
    for source in request.sources.keys() {
        let loaded = Store::load_in(tx, source, account, ProjectAccess::FullRead).await?;
        require_whole_project(&loaded.held, account)?;
        if commit {
            let held = authorize_project(tx, account, source, Privilege::EditBaselines, true).await?;
            require_whole_project(&held, account)?;
            require_no_lock(tx, source).await?;
            require_read_scope(tx, account, &loaded.project.state, true).await?;
        }
        let placement = super::project_copy::baseline_conversion_placement(tx, source).await?;
        sources.push((loaded.project, placement));
    }
    let (state, preview) = conversion::stage(owner, request, sources).map_err(Failure::Invalid)?;
    require_read_scope(tx, account, &state, commit).await?;
    Ok((state, preview))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ImportedCapture {
    baseline_id: String,
    before: RevisionPayload,
    captured: RevisionPayload,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevisionPayload {
    revision: i64,
    sha256: String,
    payload: String,
}

impl RevisionPayload {
    fn state(&self) -> Result<ProjectState, Failure> {
        let bytes = self.payload.as_bytes();
        if sha256(bytes) != self.sha256 {
            return Err(Failure::Invalid("A baseline source revision checksum does not match its payload.".into()));
        }
        strict_json::parse(bytes).map_err(Failure::Invalid)
    }
}

pub(super) async fn admit_capture_history(
    tx: &Transaction<'_>,
    id: &str,
    current: &ProjectState,
    history: Vec<ImportedCapture>,
) -> Result<(), Failure> {
    let mut ids = std::collections::BTreeSet::new();
    for capture in history {
        if !ids.insert(capture.baseline_id.clone()) {
            return Err(Failure::Invalid("A migration cannot admit the same baseline twice.".into()));
        }
        let capsule = current.baselines.get(&capture.baseline_id)
.ok_or_else(|| Failure::Invalid("The baseline is absent from the current shared project.".into()))?;
        if capsule.inherited_from.is_some() {
            return Err(Failure::Invalid("Admit capture history on the baseline's owning project.".into()));
        }
        let snapshot = capsule.read(&capture.baseline_id, id).map_err(Failure::Invalid)?;
        let before = capture.before.state()?;
        let after = capture.captured.state()?;
        sam_commands::require_shared_activity_state(&before).map_err(Failure::Invalid)?;
        sam_commands::require_shared_activity_state(&after).map_err(Failure::Invalid)?;
        if capture.before.revision != snapshot.source_revision
            || capture.before.revision.checked_add(1) != Some(capture.captured.revision)
            || before.document.input.project.id != id
            || serde_json::to_vec(&before.document)? != serde_json::to_vec(&snapshot.document)?
            || serde_json::to_vec(&before.calculation)? != serde_json::to_vec(&snapshot.calculation)?
            || !records_capture(&before, after, &capture.baseline_id, capsule)?
        {
            return Err(Failure::Invalid("The source revisions do not record this baseline capture.".into()));
        }
        let before_bytes = capture.before.payload.as_bytes();
        let captured_bytes = capture.captured.payload.as_bytes();
        let args: &[&(dyn tokio_postgres::types::ToSql + Sync)] =
            &[&id, &capture.baseline_id, &snapshot.source_revision, &before_bytes, &captured_bytes];
        let inserted = tx.execute(
            "INSERT INTO sam_migrated_baseline_history
             (project_id, baseline_id, source_revision, before_payload, captured_payload)
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (project_id, baseline_id) DO NOTHING",
            args,
).await?;
        if inserted == 0 && tx.query_opt(
            "SELECT 1 FROM sam_migrated_baseline_history WHERE project_id = $1 AND baseline_id = $2
             AND source_revision = $3 AND before_payload = $4 AND captured_payload = $5",
            args,
).await?.is_none() {
            return Err(Failure::Invalid("Different source history is already recorded for this baseline.".into()));
        }
    }
    Ok(())
}

fn records_capture(before: &ProjectState, mut after: ProjectState, id: &str, capsule: &Baseline) -> Result<bool, Failure> {
    let Some(mut recorded) = after.baselines.remove(id) else { return Ok(false) };
    // A later Project ID change records the original owner beside the unchanged snapshot.
    if recorded.captured_as.is_none() && capsule.captured_as.as_ref() == Some(&before.document.input.project.id) {
        recorded.captured_as = capsule.captured_as.clone();
    }
    Ok(!before.baselines.contains_key(id)
        && &recorded == capsule
        && serde_json::to_vec(before)? == serde_json::to_vec(&after)?)
}

impl Store {
    pub(crate) async fn restore_baseline(
        &self,
        owner_id: &str,
        account: &Account,
        request: BaselineRestoreRequest,
) -> Result<BaselineRestoreReceipt, Failure> {
        let (owner, restored) = self.prepare_baseline_restore(owner_id, account, &request).await?;
        self.publish_baseline_restore(owner_id, account, request, owner, restored).await
    }

    pub(crate) async fn prepare_baseline_restore(
        &self, owner_id: &str, account: &Account, request: &BaselineRestoreRequest,
) -> Result<(ProjectState, ProjectState), Failure> {
        // Loading for write checks both locks before a caller can offer approval.
        let current = self.load(owner_id, account, ProjectAccess::Write).await?.project;
        if request.expected_revision != current.revision {
            return Err(Failure::Conflict(current.revision));
        }
        let capsule = current.state.baselines.get(&request.baseline_id)
.ok_or_else(|| Failure::Invalid(format!(
                "Project {owner_id} holds no saved baseline with the ID {:?}. `workspace baselines DB ID` lists them. Nothing was saved.",
                request.baseline_id
)))?.clone();
        let restore = BaselineRestore::prepare(current.state, &request.baseline_id, &request.destination_id)
.map_err(Failure::Invalid)?;
        let mut client = self.pool.get().await?;
        {
            // The restored project's ID fits the server's Admin Preferences, ID Lengths.
            let tx = client.transaction().await?;
            crate::admin_preferences::load(&tx, false).await?.settings.id_lengths
.check(sam_domain::admin_preferences::IdKind::Project, &request.destination_id).map_err(Failure::Invalid)?;
        }
        let source_revision = restore.source_revision();
        let capture_revision = source_revision
.checked_add(1)
.ok_or_else(|| Failure::Invalid("Invalid baseline capture revision.".into()))?;
        let rows = client.query(
            "SELECT state_payload FROM sam_project_revisions
             WHERE project_id = $1 AND revision BETWEEN $2 AND $3 ORDER BY revision",
            &[&owner_id, &source_revision, &capture_revision],
).await?;
        // A migrated capsule's local revision number can coincide with an
        // unrelated server revision. Require the recorded shared capture.
        let mut captured = None;
        if let [before, after] = rows.as_slice() {
            let before = serde_json::from_slice(&super::xer_sources::materialize(&**client, before.get(0)).await?)?;
            let after = serde_json::from_slice(&super::xer_sources::materialize(&**client, after.get(0)).await?)?;
            if records_capture(&before, after, &request.baseline_id, &capsule)? {
                captured = Some(before);
            }
        }
        let captured = match captured {
            Some(before) => before,
            None => {
                let row = client.query_opt(
                    "SELECT before_payload, captured_payload FROM sam_migrated_baseline_history
                     WHERE project_id = $1 AND baseline_id = $2 AND source_revision = $3",
                    &[&owner_id, &request.baseline_id, &source_revision],
).await?.ok_or_else(|| {
                    let message = if rows.len() == 2 {
                        "The shared history does not record this baseline capture."
                    } else {
                        "The shared capture history for this baseline is unavailable."
                    };
                    Failure::Invalid(message.into())
                })?;
                let before = serde_json::from_slice(row.get(0))?;
                if !records_capture(&before, serde_json::from_slice(row.get(1))?, &request.baseline_id, &capsule)? {
                    return Err(Failure::Invariant("Stored migrated baseline history does not match the shared baseline."));
                }
                before
            }
        };
        let (owner, restored) = tokio::task::spawn_blocking(move || restore.finish(captured))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        if client.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[&request.destination_id]).await?.is_some() {
            return Err(Failure::Invalid("A project with that destination ID already exists. Choose another ID. Nothing was saved.".into()));
        }
        Ok((owner, restored))
    }

    async fn publish_baseline_restore(
        &self, owner_id: &str, account: &Account, request: BaselineRestoreRequest, owner: ProjectState, restored: ProjectState,
) -> Result<BaselineRestoreReceipt, Failure> {
        let mut client = self.pool.get().await?;
        let bytes = serde_json::to_vec(&restored)?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        let owner = Self::save_in(&tx, owner_id, account, request.expected_revision, owner, true).await?;
        require_read_scope(&tx, account, &restored, true).await?;
        let destination = &request.destination_id;
        if !insert_initial_project(&tx, destination, &bytes).await? {
            return Err(Failure::Invalid("A project with that destination ID already exists.".into()));
        }
        tx.execute(
            "UPDATE sam_project_revisions SET editor_account_id = $2 WHERE project_id = $1 AND revision = 1",
            &[destination, &account.id],
).await?;
        crate::agents::attribute(&tx, account, destination, 1).await?;
        tx.execute(
            "INSERT INTO sam_project_memberships (project_id, account_id, profile)
             SELECT $2, account_id, profile FROM sam_project_memberships
             WHERE project_id = $1 AND (granted_by_obs IS DISTINCT FROM '' OR account_id = $3) ORDER BY account_id FOR SHARE",
            &[&owner_id, destination, &account.id],
).await?;
        crate::team_access::project(&tx, Some(destination)).await?;
        eps::place_restored_project(&tx, owner_id, destination, account).await?;
        // ADMINISTRATION-010: failure points on the restore's publishing commit.
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(BaselineRestoreReceipt {
            owner_revision: owner.revision,
            restored_project_id: request.destination_id,
            restored_revision: 1,
        })
    }
}
