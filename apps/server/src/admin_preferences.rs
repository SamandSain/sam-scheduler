//! The shared Admin Preferences record (SAM's own server, ADMINISTRATION-006 part 2). Any signed-in account reads the
//! saved preferences (consumers need the values); only a server administrator changes them, through a Preview and a
//! Commit that carries the expected revision and the Preview's SHA-256. Revision 0 is the built-in defaults and is
//! not stored.
use crate::{authz::{authorize_active, authorize_admin}, error::Failure, store::{Account, Store}};
use sam_commands::{admin_preferences::{self, Request}, lan::PreviewCommit};
use sam_domain::admin_preferences::Preferences;
use serde_json::{Value, json};
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises Commits of this module with each other.
pub(crate) const LOCK: i64 = 0x5341_4d50_4150_5246;

pub(crate) async fn load(tx: &Transaction<'_>, lock: bool) -> Result<Preferences, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(&format!("SELECT revision, payload, sha256 FROM sam_admin_preferences WHERE only_row{suffix}"), &[]).await? else {
        return Ok(Preferences::default());
    };
    let (revision, payload, digest): (i64, Value, String) = (row.get(0), row.get(1), row.get(2));
    let saved: Preferences = sam_domain::strict_json::parse(&serde_json::to_vec(&payload)?).map_err(Failure::Invalid)?;
    if saved.revision != revision || digest != sam_domain::sha256(&serde_json::to_vec(&saved)?) {
        return Err(Failure::Invariant("The saved Admin Preferences failed their integrity check."));
    }
    saved.validate().map_err(Failure::Invalid)?;
    Ok(saved)
}

fn stage(before: &Preferences, request: &Request) -> Result<admin_preferences::Preview, Failure> {
    if request.change.expected_revision != before.revision {
        return Err(Failure::PreferencesConflict(before.revision));
    }
    admin_preferences::preview_against(before, request).map_err(Failure::Invalid)
}

impl Store {
    /// The saved preferences for any enabled account.
    pub(crate) async fn read_admin_preferences(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let saved = load(&tx, false).await?;
        tx.commit().await?;
        Ok(json!(saved))
    }

    pub(crate) async fn preview_admin_preferences(&self, actor: &Account, request: &Request) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let preview = stage(&load(&tx, false).await?, request)?;
        tx.commit().await?;
        Ok(json!(preview))
    }

    /// Writes nothing unless the caller is still an administrator, the preferences are at the expected revision and
    /// the recomputed Preview equals the approved one.
    pub(crate) async fn commit_admin_preferences(&self, actor: &Account, commit: &PreviewCommit<Request>) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
        authorize_admin(&tx, actor, true).await?;
        let preview = stage(&load(&tx, true).await?, &commit.request)?;
        if preview.preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let payload = serde_json::to_value(&preview.after)?;
        let digest = sam_domain::sha256(&serde_json::to_vec(&preview.after)?);
        tx.execute(
            "INSERT INTO sam_admin_preferences (only_row, revision, payload, sha256, updated_by) VALUES (true, $1, $2, $3, $4)
             ON CONFLICT (only_row) DO UPDATE SET revision = excluded.revision, payload = excluded.payload,
                 sha256 = excluded.sha256, updated_by = excluded.updated_by, updated_at = statement_timestamp()",
            &[&preview.after.revision, &payload, &digest, &actor.id],
).await?;
        tx.commit().await?;
        let mut value = json!(preview);
        value["saved"] = Value::Bool(true);
        Ok(value)
    }
}
