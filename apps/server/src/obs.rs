//! The shared OBS (STRUCTURE-004) on SAM's own server: one revisioned tree. Any enabled account reads it
//! (to choose a responsible manager); only a server administrator changes it, as the standard behaviour keeps the OBS to its
//! global Edit OBS privilege. An element a stored project names as a responsible manager, or an EPS node's
//! manager, cannot be removed.
use crate::{authz::{authorize_active, authorize_admin}, error::Failure, store::{Account, Store}};
use sam_domain::obs::{Change, Directory};
use sam_commands::{lan::PreviewCommit, obs_xer::{ImportPreview, preview_import}};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises OBS commits with each other.
pub(crate) const LOCK: i64 = 0x5341_4d50_4f42_5331;

async fn load(tx: &Transaction<'_>, lock: bool) -> Result<Directory, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(&format!("SELECT revision, payload, sha256 FROM sam_obs WHERE only_row{suffix}"), &[]).await? else {
        return Ok(Directory::default());
    };
    let (revision, payload, digest): (i64, Value, String) = (row.get(0), row.get(1), row.get(2));
    let saved: Directory = sam_domain::strict_json::parse(&serde_json::to_vec(&payload)?).map_err(Failure::Invalid)?;
    if saved.revision != revision || digest != sam_domain::sha256(&serde_json::to_vec(&saved)?) {
        return Err(Failure::Invariant("The saved OBS failed its integrity check."));
    }
    saved.validate().map_err(Failure::Invalid)?;
    Ok(saved)
}

/// The OBS elements the head revision of every stored project names as a responsible manager.
async fn in_use(tx: &Transaction<'_>) -> Result<BTreeSet<String>, Failure> {
    let rows = tx
.query(
            "SELECT r.state_payload FROM sam_projects p
             JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)",
            &[],
)
.await?;
    let mut out = BTreeSet::new();
    for row in rows {
        let state: Value = serde_json::from_slice(row.get::<_, &[u8]>(0))?;
        if let Some(map) = state.pointer("/document/project_record/responsible_managers").and_then(Value::as_object) {
            out.extend(map.values().filter_map(Value::as_str).map(str::to_owned));
        }
    }
    Ok(out)
}

/// The saved OBS, for other modules (global security derives project access from it).
pub(crate) async fn load_directory(tx: &Transaction<'_>) -> Result<Directory, Failure> {
    load(tx, false).await
}

impl Store {
    pub(crate) async fn read_obs(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let saved = load(&tx, false).await?;
        tx.commit().await?;
        Ok(json!(saved))
    }

    pub(crate) async fn commit_obs(&self, actor: &Account, change: &Change) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
        authorize_admin(&tx, actor, true).await?;
        let before = load(&tx, true).await?;
        let after = before.apply(change, &in_use(&tx).await?).map_err(Failure::Invalid)?;
        save_obs(&tx, actor, &after).await?;
        tx.commit().await?;
        Ok(json!({"saved": true, "obs": after}))
    }

    pub(crate) async fn preview_obs_import(&self, actor: &Account, change: &Change) -> Result<ImportPreview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let before = load(&tx, false).await?;
        let preview = preview_import(&before, change).map_err(Failure::Invalid)?;
        tx.commit().await?;
        Ok(preview)
    }

    pub(crate) async fn commit_obs_import(&self, actor: &Account, approved: &PreviewCommit<Change>) -> Result<Directory, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
        tx.query_opt("SELECT 1 FROM sam_global_security WHERE only_row FOR SHARE", &[]).await?;
        authorize_admin(&tx, actor, true).await?;
        let before = load(&tx, true).await?;
        let preview = preview_import(&before, &approved.request).map_err(Failure::Invalid)?;
        if preview.preview_sha256 != approved.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        save_obs(&tx, actor, &preview.after).await?;
        tx.commit().await?;
        Ok(preview.after)
    }
}

pub(crate) async fn save_obs(tx: &Transaction<'_>, actor: &Account, after: &Directory) -> Result<(), Failure> {
    write_directory(tx, actor, after).await?;
    // Moving or removing elements changes which projects a user's OBS assignment reaches.
    crate::global_security::sync(tx, None).await
}

pub(crate) async fn write_directory(tx: &Transaction<'_>, actor: &Account, after: &Directory) -> Result<(), Failure> {
    let payload = serde_json::to_value(after)?;
    let digest = sam_domain::sha256(&serde_json::to_vec(after)?);
    tx.execute(
        "INSERT INTO sam_obs (only_row, revision, payload, sha256, updated_by) VALUES (true, $1, $2, $3, $4)
         ON CONFLICT (only_row) DO UPDATE SET revision = excluded.revision, payload = excluded.payload,
             sha256 = excluded.sha256, updated_by = excluded.updated_by, updated_at = statement_timestamp()",
        &[&after.revision, &payload, &digest, &actor.id],
)
.await?;
    Ok(())
}
