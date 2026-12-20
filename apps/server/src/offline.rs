//! Deliberate offline shared editing on SAM's own server (ADMINISTRATION-019, part 1). SAM specification, not
//! parity. The rules (what works offline, the three-way reconciliation, the conflict list) are
//! `sam_commands::offline` (sam-storage offline.rs); this module holds the server's records and routes.
//!
//! A server administrator enables a project and enables each account that may work offline. An enabled account
//! with every project privilege and full visibility (a cached copy carries the whole project, as a check-out does)
//! takes the project as of its head revision and works from its cache. On reconnect the server rechecks all of that
//! inside one transaction, merges the offline copy onto the project as it is then (the copy's base revision is read
//! back from the project's own history), and either saves the merge as the next revision through the one shared save
//! (so a lock, the profile and the revision check all apply) or answers with the conflicts and saves nothing.
//! Each reconciliation that saves is recorded in `sam_offline_history`.
use crate::{authz::{Privilege, authorize_admin, authorize_project}, checkout::require_whole_project, error::Failure, store::{Account, ProjectAccess, Store}};
use sam_commands::{Session, offline::{self, Operation, parse_choices}};
use sam_domain::workspace::ProjectState;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tokio_postgres::Transaction;

/// Administrator change: enable or disable offline editing for one project or one account.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetOffline {
    /// `project` or `account`.
    kind: String,
    id: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reconnect {
    /// The revision the offline copy was taken at.
    base_revision: i64,
    /// The offline copy as edited.
    state: ProjectState,
    /// The user's choice for each conflict listed by an earlier answer, by path.
    #[serde(default)]
    resolutions: BTreeMap<String, String>,
}

fn refused(message: &str) -> Failure {
    Failure::Invalid(message.to_string())
}

fn operations() -> Value {
    Value::Array(Operation::ALL.iter().map(|op| {
        json!({"id": op.id(), "label": op.label(), "available_offline": offline::check_operation(*op).is_ok()})
    }).collect())
}

/// The same admission a new project passes (Store::seed), so an offline copy cannot carry what the server refuses to hold.
pub(crate) fn admit(state: ProjectState, revision: i64) -> Result<ProjectState, Failure> {
    let session = Session::from_persisted_state(state, revision).map_err(Failure::Invalid)?;
    sam_commands::resource_distribution::require_unplanned_recovery(&session.state().document).map_err(Failure::Invalid)?;
    sam_domain::structure_codes::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::thresholds::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::summaries::require_reviewed_admission(&session.state().summaries).map_err(Failure::Invalid)?;
    sam_domain::subject_udf::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::reflections::require_reviewed_admission(&session.state().reflections).map_err(Failure::Invalid)?;
    sam_commands::compat_conversion::require_conversion_record(session.document(), "Nothing was changed.").map_err(Failure::Invalid)?;
    Ok(session.state().clone())
}

/// (project enabled, account eligible), read in the acting transaction.
async fn enablement(tx: &Transaction<'_>, project_id: &str, account_id: &str) -> Result<(bool, bool), Failure> {
    let row = tx.query_one(
        "SELECT EXISTS (SELECT 1 FROM sam_offline_projects WHERE project_id = $1),
                EXISTS (SELECT 1 FROM sam_offline_accounts WHERE account_id = $2)",
        &[&project_id, &account_id],
).await?;
    Ok((row.get(0), row.get(1)))
}

async fn require_enabled(tx: &Transaction<'_>, project_id: &str, account_id: &str) -> Result<(), Failure> {
    let (project, eligible) = enablement(tx, project_id, account_id).await?;
    if !project {
        return Err(refused("Offline editing is not enabled for this project. A SAM administrator enables it."));
    }
    if !eligible {
        return Err(refused("This account is not allowed to work offline. A SAM administrator enables offline editing for the account."));
    }
    Ok(())
}

pub(crate) async fn head_for_update(tx: &Transaction<'_>, project_id: &str) -> Result<i64, Failure> {
    Ok(tx.query_opt(
        "SELECT head_revision FROM sam_projects WHERE project_id = $1 FOR NO KEY UPDATE", &[&project_id],
).await?.ok_or(Failure::NotFound)?.get(0))
}

async fn state_at(tx: &Transaction<'_>, project_id: &str, revision: i64) -> Result<ProjectState, Failure> {
    let row = tx.query_opt(
        "SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project_id, &revision],
).await?.ok_or_else(|| refused("The revision this offline copy was taken from is no longer kept, so it cannot be reconciled."))?;
    let payload = crate::store::xer_sources::materialize(tx, row.get(0)).await?;
    Ok(serde_json::from_slice(&payload)?)
}

impl Store {
    /// Enablement, the caller's own session, the operations that need the server, and the reconciliation history.
    /// Any account with View on the project.
    pub(crate) async fn offline_status(&self, account: &Account, project_id: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, account, project_id, Privilege::View, false).await?;
        let head: i64 = tx.query_opt("SELECT head_revision FROM sam_projects WHERE project_id = $1", &[&project_id])
.await?.ok_or(Failure::NotFound)?.get(0);
        let (project_enabled, account_eligible) = enablement(&tx, project_id, &account.id).await?;
        let session = tx.query_opt(
            "SELECT base_revision FROM sam_offline_sessions WHERE project_id = $1 AND account_id = $2", &[&project_id, &account.id],
).await?.map(|row| row.get::<_, i64>(0));
        let history = tx.query(
            "SELECT history_id, account_id, base_revision, head_before, saved_revision, offline_changes, conflicts_settled
             FROM sam_offline_history WHERE project_id = $1 ORDER BY history_id DESC LIMIT 20", &[&project_id],
).await?.iter().map(|row| json!({
            "id": row.get::<_, i64>(0), "account": row.get::<_, String>(1), "base_revision": row.get::<_, i64>(2),
            "head_before": row.get::<_, i64>(3), "saved_revision": row.get::<_, i64>(4),
            "offline_changes": row.get::<_, i64>(5), "conflicts_settled": row.get::<_, Value>(6),
        })).collect::<Vec<_>>();
        tx.commit().await?;
        Ok(json!({
            "project_id": project_id, "revision": head, "project_enabled": project_enabled, "account_eligible": account_eligible,
            "can_work_offline": project_enabled && account_eligible, "session_base_revision": session,
            "operations": operations(), "history": history,
        }))
    }

    /// Take the project's offline copy: the project as of its head, recorded as this account's offline session.
    pub(crate) async fn offline_start(&self, account: &Account, project_id: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, account, project_id, Privilege::View, true).await?;
        require_whole_project(&held, account)?;
        require_enabled(&tx, project_id, &account.id).await?;
        let head = head_for_update(&tx, project_id).await?;
        let loaded = Self::load_in(&tx, project_id, account, ProjectAccess::FullRead).await?;
        tx.execute(
            "INSERT INTO sam_offline_sessions (project_id, account_id, base_revision) VALUES ($1, $2, $3)
             ON CONFLICT (project_id, account_id) DO UPDATE SET base_revision = excluded.base_revision, started_at = statement_timestamp()",
            &[&project_id, &account.id, &head],
).await?;
        tx.commit().await?;
        Ok(json!({"base_revision": head, "scope": [project_id], "project": loaded.project, "operations": operations()}))
    }

    /// Give up the offline session. The server's project is untouched; the client discards its cache.
    pub(crate) async fn offline_cancel(&self, account: &Account, project_id: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, account, project_id, Privilege::View, true).await?;
        let removed = tx.execute(
            "DELETE FROM sam_offline_sessions WHERE project_id = $1 AND account_id = $2", &[&project_id, &account.id],
).await?;
        tx.commit().await?;
        Ok(json!({"cancelled": removed > 0}))
    }

    /// Reconcile the offline copy with the project now. Saves only when no conflict is left unresolved.
    pub(crate) async fn offline_reconnect(&self, account: &Account, project_id: &str, request: Reconnect) -> Result<Value, Failure> {
        let mine = admit(request.state, request.base_revision)?;
        if mine.document.input.project.id != project_id {
            return Err(refused("The offline copy is not this project."));
        }
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        // The permission recheck: the route's write privilege, every project privilege, full visibility, and the
        // administrator's enablement as they are now, not as they were when the copy was taken.
        let held = authorize_project(&tx, account, project_id, Privilege::EditActivities, true).await?;
        require_whole_project(&held, account)?;
        require_enabled(&tx, project_id, &account.id).await?;
        let session = tx.query_opt(
            "SELECT base_revision FROM sam_offline_sessions WHERE project_id = $1 AND account_id = $2 FOR UPDATE", &[&project_id, &account.id],
).await?.map(|row| row.get::<_, i64>(0));
        if session != Some(request.base_revision) {
            return Err(refused("This account has no offline session at that revision, so the copy cannot be reconciled. Start again online."));
        }
        let head = head_for_update(&tx, project_id).await?;
        let base_state = state_at(&tx, project_id, request.base_revision).await?;
        let head_state = if head == request.base_revision { base_state.clone() } else { state_at(&tx, project_id, head).await? };
        let (base_value, mine_value, head_value) = (serde_json::to_value(&base_state)?, serde_json::to_value(&mine)?, serde_json::to_value(&head_state)?);
        let choices = parse_choices(&request.resolutions).map_err(Failure::Invalid)?;
        let reconciled = offline::reconcile(&base_value, &mine_value, &head_value, &choices);
        let conflicts: Vec<Value> = reconciled.conflicts.iter().map(offline::Conflict::to_value).collect();
        let sentence = offline::sentence(&reconciled, request.base_revision, head);
        if !reconciled.unresolved.is_empty() {
            // Nothing is saved: the answer lists the conflicts and the transaction ends with the session unchanged.
            return Ok(json!({
                "reconciled": false, "base_revision": request.base_revision, "head": head,
                "conflicts": conflicts, "unresolved": reconciled.unresolved, "sentence": sentence,
            }));
        }
        let merged: ProjectState = serde_json::from_value(reconciled.merged.clone())
.map_err(|error| Failure::Invalid(format!("The reconciled project is not a valid project: {error}")))?;
        let merged = admit(merged, head)?;
        let changed = serde_json::to_value(&merged)? != head_value;
        // No new revision is made when nothing differs: the sentence must not say one was saved.
        let sentence = if changed { sentence } else { offline::unchanged_sentence(head) };
        // The same rule as the online merge commit: a project set to schedule automatically is saved calculated.
        let merged = crate::record_merge::calculated(merged, head);
        let saved = Self::save_in(&tx, project_id, account, head, merged, changed).await?;
        tx.execute("DELETE FROM sam_offline_sessions WHERE project_id = $1 AND account_id = $2", &[&project_id, &account.id]).await?;
        let settled = Value::Array(conflicts.clone());
        let offline_changes = i64::try_from(reconciled.offline_changes).map_err(|_| Failure::Invariant("Offline change count overflow."))?;
        tx.execute(
            "INSERT INTO sam_offline_history (project_id, account_id, base_revision, head_before, saved_revision, offline_changes, conflicts_settled)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            &[&project_id, &account.id, &request.base_revision, &head, &saved.revision, &offline_changes, &settled],
).await?;
        tx.commit().await?;
        Ok(json!({
            "reconciled": true, "revision": saved.revision, "head_before": head, "offline_changes": reconciled.offline_changes,
            "conflicts": conflicts, "sentence": sentence,
        }))
    }

    /// Administrator: every enabled project, every eligible account and every open offline session.
    pub(crate) async fn admin_offline_list(&self, account: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_admin(&tx, account, false).await?;
        let answer = Self::offline_listing(&tx).await?;
        tx.commit().await?;
        Ok(answer)
    }

    async fn offline_listing(tx: &Transaction<'_>) -> Result<Value, Failure> {
        let projects: Vec<String> = tx.query("SELECT project_id FROM sam_offline_projects ORDER BY project_id COLLATE \"C\"", &[]).await?
.iter().map(|row| row.get(0)).collect();
        let accounts: Vec<String> = tx.query("SELECT account_id FROM sam_offline_accounts ORDER BY account_id COLLATE \"C\"", &[]).await?
.iter().map(|row| row.get(0)).collect();
        let sessions: Vec<Value> = tx.query(
            "SELECT project_id, account_id, base_revision FROM sam_offline_sessions ORDER BY project_id COLLATE \"C\", account_id COLLATE \"C\"", &[],
).await?.iter().map(|row| json!({"project_id": row.get::<_, String>(0), "account_id": row.get::<_, String>(1), "base_revision": row.get::<_, i64>(2)})).collect();
        Ok(json!({"projects": projects, "accounts": accounts, "sessions": sessions}))
    }

    /// Administrator: enable or disable offline editing for a project or an account. Disabling does not end a
    /// session; the user's reconnect is refused until it is enabled again, and the cache is kept.
    pub(crate) async fn admin_offline_set(&self, account: &Account, request: SetOffline) -> Result<Value, Failure> {
        if request.id.is_empty() {
            return Err(refused("Name the project or account."));
        }
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_admin(&tx, account, true).await?;
        match request.kind.as_str() {
            "project" => {
                if tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[&request.id]).await?.is_none() {
                    return Err(Failure::NotFound);
                }
                if request.enabled {
                    tx.execute("INSERT INTO sam_offline_projects (project_id, enabled_by) VALUES ($1, $2) ON CONFLICT DO NOTHING", &[&request.id, &account.id]).await?;
                } else {
                    tx.execute("DELETE FROM sam_offline_projects WHERE project_id = $1", &[&request.id]).await?;
                }
            }
            "account" => {
                if tx.query_opt("SELECT 1 FROM sam_accounts WHERE account_id = $1 AND deleted_at IS NULL FOR SHARE", &[&request.id]).await?.is_none() {
                    return Err(refused("There is no such SAM account."));
                }
                if request.enabled {
                    tx.execute("INSERT INTO sam_offline_accounts (account_id, enabled_by) VALUES ($1, $2) ON CONFLICT DO NOTHING", &[&request.id, &account.id]).await?;
                } else {
                    tx.execute("DELETE FROM sam_offline_accounts WHERE account_id = $1", &[&request.id]).await?;
                }
            }
            _ => return Err(refused("The kind is project or account.")),
        }
        let answer = Self::offline_listing(&tx).await?;
        tx.commit().await?;
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::compat_conversion::{CONVERTED_ORIGIN, RESOURCE_COPY_ORIGIN};

    /// A reviewed XER resource copy as `resource_copy::build` saves it: the rules and the file's
    /// Schedule Options (both progress flags Y, as in the retained gentrial1-02, 04 and 09), no source
    /// file, no typed native record (the XER import has none) and the copy's own label.
    fn resource_copy(id: &str) -> ProjectState {
        let mut doc = sam_commands::new_document(id, "Reviewed resource copy", "2027-01-04 08:00").unwrap();
        doc.native_compat = None;
        doc.settings.origin = RESOURCE_COPY_ORIGIN.into();
        doc.settings.progress_mode = "source:unmapped_progress_combination".into();
        Session::new(doc).unwrap().state().clone()
    }

    /// the one `Store::seed` uses): the copy is admitted as earlier builds admitted it, and the same
    /// value on a native or converted project is still refused with nothing changed.
    #[test]
    fn a_resource_copy_holding_a_value_the_compat_rules_do_not_cover_is_admitted_and_a_native_one_is_not() {
        let copy = resource_copy("M1COPY");
        let admitted = admit(copy.clone(), 1).unwrap();
        assert_eq!(admitted.document.settings.progress_mode, "source:unmapped_progress_combination");
        let mut native = copy.clone();
        native.document.native_compat = Some(sam_domain::workspace::NativeCompat::Created);
        let mut converted = copy;
        converted.document.settings.origin = CONVERTED_ORIGIN.into();
        for (label, state) in [("native", native), ("converted", converted)] {
            match admit(state, 1) {
                Err(Failure::Invalid(why)) => assert!(why.contains("do not cover") && why.contains("Nothing was changed"), "{label}: {why}"),
                Err(other) => panic!("{label}: refused for another reason: {other:?}"),
                Ok(_) => panic!("{label}: admitted"),
            }
        }
    }

    /// The same on the server's seed (PostgreSQL only).
    #[tokio::test]
    async fn the_server_seeds_a_resource_copy_holding_a_value_the_compat_rules_do_not_cover() {
        let Some(store) = Store::connect_test_database().await else { return };
        let id = format!("M1SEED{}", std::process::id());
        assert_eq!(store.seed(resource_copy(&id)).await.unwrap(), id);
        let mut native = resource_copy(&format!("M1NATIVE{}", std::process::id()));
        native.document.native_compat = Some(sam_domain::workspace::NativeCompat::Created);
        match store.seed(native).await {
            Err(Failure::Invalid(why)) => assert!(why.contains("do not cover") && why.contains("Nothing was created"), "{why}"),
            Err(other) => panic!("refused for another reason: {other:?}"),
            Ok(_) => panic!("a native project holding the value was seeded"),
        }
    }
}
