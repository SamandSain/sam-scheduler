//! The shared enterprise code dictionary (SAM's own server, STRUCTURE-005/006/007 part 1). Any signed-in account
//! reads it (a project's Editor needs it to copy a type); only a server administrator changes it, through a Preview
//! and a Commit that carries the expected revision and the Preview's SHA-256. Revision 0 is the empty dictionary
//! and is not stored. A project's own codes are never rewritten by it.
use crate::{authz::{authorize_active, authorize_admin}, error::Failure, store::{Account, Store}};
use sam_commands::{lan::{PreviewCommit, ProjectRevision}, structure_codes::enterprise::{self, Request}};
use sam_domain::enterprise_codes::Saved;
use serde_json::{Value, json};
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises Commits of this module with each other.
const LOCK: i64 = 0x5341_4d50_4543_4f31;

async fn load(tx: &Transaction<'_>, lock: bool) -> Result<Saved, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(&format!("SELECT revision, payload, sha256 FROM sam_enterprise_codes WHERE only_row{suffix}"), &[]).await? else {
        return Ok(Saved::default());
    };
    let (revision, payload, digest): (i64, Value, String) = (row.get(0), row.get(1), row.get(2));
    let saved: Saved = sam_domain::strict_json::parse(&serde_json::to_vec(&payload)?).map_err(Failure::Invalid)?;
    if saved.revision != revision || digest != sam_domain::sha256(&serde_json::to_vec(&saved)?) {
        return Err(Failure::Invariant("The saved enterprise code dictionary failed its integrity check."));
    }
    saved.validate().map_err(Failure::Invalid)?;
    Ok(saved)
}

fn stage(before: &Saved, request: &Request) -> Result<enterprise::Preview, Failure> {
    if request.change.expected_revision != before.revision {
        return Err(Failure::Invalid(format!(
            "The enterprise code dictionary is now at revision {}. Review it again before committing.", before.revision
)));
    }
    enterprise::preview_against(before, request).map_err(Failure::Invalid)
}

impl Store {
    pub(crate) async fn save_enterprise_code_copy(&self, actor: &Account, id: &str, project: ProjectRevision, changed: bool, source_revision: i64) -> Result<ProjectRevision, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&LOCK]).await?;
        if load(&tx, false).await?.revision != source_revision {
            return Err(Failure::PreviewMismatch);
        }
        let saved = Self::save_in(&tx, id, actor, project.revision, project.state, changed).await?;
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(saved)
    }

    /// The saved dictionary as the codes workflow reads it. The caller has already been authorised for the project.
    pub(crate) async fn enterprise_codes_saved(&self) -> Result<Saved, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let saved = load(&tx, false).await?;
        tx.commit().await?;
        Ok(saved)
    }

    /// The saved dictionary for any enabled account.
    pub(crate) async fn read_enterprise_codes(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let saved = load(&tx, false).await?;
        tx.commit().await?;
        Ok(json!(saved))
    }

    pub(crate) async fn preview_enterprise_codes(&self, actor: &Account, request: &Request) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let preview = stage(&load(&tx, false).await?, request)?;
        tx.commit().await?;
        Ok(json!(preview))
    }

    /// Writes nothing unless the caller is still an administrator, the dictionary is at the expected revision and
    /// the recomputed Preview equals the approved one.
    pub(crate) async fn commit_enterprise_codes(&self, actor: &Account, commit: &PreviewCommit<Request>) -> Result<Value, Failure> {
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
            "INSERT INTO sam_enterprise_codes (only_row, revision, payload, sha256, updated_by) VALUES (true, $1, $2, $3, $4)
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
