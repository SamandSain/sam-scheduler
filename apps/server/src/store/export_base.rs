//! The stored export base on the shared server.
//!
//! After a Schedule save, a background task builds the calculated XER of the saved head the way the `xer-export` job and
//! `lan export-xer... schedule` would (no OBS directory, no override) and keeps it in `sam_export_bases` while that
//! revision is still the project's head. A shared export of the unchanged head reads it instead of loading and decoding
//! the whole project. It is read only after the same sign-in, membership and privilege checks as a full read, and only for
//! a project whose read scope names no other project.
use super::{Account, ProjectAccess, Store};
use crate::error::Failure;
use sam_commands::{Session, xer_export::{NewExportBase, StoredExportBase}};
use sam_domain::workspace::ProjectState;
use tokio_postgres::IsolationLevel;

/// The base to keep for a saved head, or None when this project's export cannot be kept.
fn build(state: ProjectState, revision: i64) -> Option<NewExportBase> {
    Session::from_persisted_state(state, revision).ok()?.new_shared_export_base()
}

impl Store {
    /// Builds and keeps the export base of a just-saved head. Never fails a save: any problem leaves no base, and an
    /// export then builds the file as before.
    pub(crate) fn keep_export_base_after_save(&self, id: &str, saved: &sam_commands::lan::ProjectRevision) {
        let (store, id, revision) = (self.clone(), id.to_owned(), saved.revision);
        tokio::spawn(async move {
            // The state is read back as an export will read it, so the base's state digest (and the approval built from
            // it) equals the one a rebuild gives.
            let Ok(Some(state)) = store.stored_head_state(&id, revision).await else { return };
            let Ok(Some(base)) = tokio::task::spawn_blocking(move || build(state, revision)).await else { return };
            let _ = store.store_export_base(&id, revision, base).await;
        });
    }

    /// The stored state of `revision` when it is still the project's head (no account checks: used only to build a cache).
    async fn stored_head_state(&self, id: &str, revision: i64) -> Result<Option<ProjectState>, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let row = tx.query_opt(
            "SELECT r.state_payload FROM sam_projects p JOIN sam_project_revisions r ON r.project_id = p.project_id AND r.revision = p.head_revision
             WHERE p.project_id = $1 AND p.head_revision = $2 AND p.converted_into IS NULL", &[&id, &revision]).await?;
        let Some(row) = row else { return Ok(None) };
        let payload = super::xer_sources::materialize(&*tx, row.get(0)).await?;
        let state: ProjectState = serde_json::from_slice(&payload)?;
        tx.commit().await?;
        Ok(Some(state))
    }

    /// Stores `base` as the base of `revision` only if that is still the project's head when the statement runs.
    pub(crate) async fn store_export_base(&self, id: &str, revision: i64, base: NewExportBase) -> Result<bool, Failure> {
        let client = self.pool().get().await?;
        let bytes_sha256 = sam_domain::sha256(&base.bytes);
        let rows = client.execute(
            "INSERT INTO sam_export_bases (project_id, revision, mode, version, obs_sha256, engine_sha256, state_digest, report, bytes_sha256, bytes)
             SELECT p.project_id, p.head_revision, $3::text, $4::text, $5::text, $6::text, $7::text, $8::text, $9::text, $10::bytea FROM sam_projects p
             WHERE p.project_id = $1 AND p.head_revision = $2 AND p.converted_into IS NULL
             ON CONFLICT (project_id) DO UPDATE SET revision = EXCLUDED.revision, mode = EXCLUDED.mode, version = EXCLUDED.version,
               obs_sha256 = EXCLUDED.obs_sha256, engine_sha256 = EXCLUDED.engine_sha256, state_digest = EXCLUDED.state_digest,
               report = EXCLUDED.report, bytes_sha256 = EXCLUDED.bytes_sha256, bytes = EXCLUDED.bytes
             WHERE sam_export_bases.revision <= EXCLUDED.revision",
            &[&id, &revision, &base.mode, &base.version, &base.obs_sha256, &base.engine_sha256, &base.state_digest, &base.report, &bytes_sha256, &base.bytes],
).await?;
        Ok(rows == 1)
    }

    /// The stored base of the project's current head for an account that may read the whole project, or None.
    pub(crate) async fn load_export_base(&self, id: &str, account: &Account) -> Result<Option<StoredExportBase>, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let required = account.privilege_for(ProjectAccess::FullRead)?;
        crate::authz::authorize_project(&tx, account, id, required, false).await?;
        let row = tx.query_opt(
            "SELECT b.revision, b.mode, b.version, b.obs_sha256, b.engine_sha256, b.state_digest, b.report, b.bytes_sha256, b.bytes
             FROM sam_project_memberships m
             JOIN sam_active_credentials a ON a.account_id = m.account_id
             JOIN sam_projects p ON p.project_id = m.project_id
             JOIN sam_export_bases b ON b.project_id = p.project_id AND b.revision = p.head_revision
             WHERE m.project_id = $1 AND a.account_id = $2 AND a.token_digest = $3 AND p.converted_into IS NULL",
            &[&id, &account.id, &account.token_digest.as_slice()],
).await?;
        tx.commit().await?;
        let Some(row) = row else { return Ok(None) };
        let bytes: Vec<u8> = row.get(8);
        if sam_domain::sha256(&bytes) != row.get::<_, String>(7) {
            return Ok(None);
        }
        Ok(Some(StoredExportBase {
            revision: row.get(0), mode: row.get(1), version: row.get(2), obs_sha256: row.get(3), engine_sha256: row.get(4),
            state_digest: row.get(5), report: row.get(6), bytes,
        }))
    }

    /// The project's head revision, read cheaply (the xer-export job checks it did not move).
    pub(crate) async fn head_revision(&self, id: &str) -> Result<Option<i64>, Failure> {
        let client = self.pool().get().await?;
        Ok(client.query_opt("SELECT head_revision FROM sam_projects WHERE project_id = $1", &[&id]).await?.map(|row| row.get(0)))
    }
}
