//! The shared Admin Categories dictionaries (SAM's own server, ADMINISTRATION-014 part 2). Any signed-in account
//! reads the saved set (a project's Editor chooses values from it); only a server administrator changes it, through
//! a Preview and a Commit that carries the expected revision and the Preview's SHA-256. Revision 0 is the built-in
//! set and is not stored. The assignment guard of SAM's model applies here too: a Commit that removes or renames a
//! value the stored projects still use saves nothing. Stored project work is never rewritten by a change here.
use crate::{authz::{authorize_active, authorize_admin}, error::Failure, store::{Account, Store}};
use sam_commands::{admin_categories::{self, Request}, lan::PreviewCommit};
use sam_domain::categories::{Saved, Usage};
use serde_json::{Value, json};
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises Commits of this module with each other.
const LOCK: i64 = 0x5341_4d50_4341_5431;

async fn load(tx: &Transaction<'_>, lock: bool) -> Result<Saved, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(&format!("SELECT revision, payload, sha256 FROM sam_admin_categories WHERE only_row{suffix}"), &[]).await? else {
        return Ok(Saved::default());
    };
    let (revision, payload, digest): (i64, Value, String) = (row.get(0), row.get(1), row.get(2));
    let saved: Saved = sam_domain::strict_json::parse(&serde_json::to_vec(&payload)?).map_err(Failure::Invalid)?;
    if saved.revision != revision || digest != sam_domain::sha256(&serde_json::to_vec(&saved)?) {
        return Err(Failure::Invariant("The saved Admin Categories failed their integrity check."));
    }
    saved.validate().map_err(Failure::Invalid)?;
    Ok(saved)
}

fn stage(before: &Saved, request: &Request) -> Result<admin_categories::Preview, Failure> {
    if request.change.expected_revision != before.revision {
        return Err(Failure::CategoriesConflict(before.revision));
    }
    admin_categories::preview_against(before, request).map_err(Failure::Invalid)
}

/// What the head revision of every stored project still uses (notebook topics of activity notes, Risk Categories of risks, document
/// categories and statuses of work products and documents, and WBS category values of WBS elements (UI-02); the other lists have no stored
/// consumers yet).
async fn usage(tx: &Transaction<'_>) -> Result<Usage, Failure> {
    let rows = tx
.query(
            "SELECT r.state_payload FROM sam_projects p
             JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)",
            &[],
)
.await?;
    let mut total = Usage::default();
    for row in rows {
        // Read the notes straight from the stored state, as `usage_from_documents` does from a document: a state
        // with no document or no notes uses nothing, and unreadable JSON is an error (never a silent pass).
        let state: Value = serde_json::from_slice(row.get::<_, &[u8]>(0))?;
        for note in state.pointer("/document/activity_notes").and_then(Value::as_array).into_iter().flatten() {
            if let Some(name) = note.get("topic").and_then(Value::as_str) {
                total.notebook_topics.insert(name.to_string());
            }
        }
        // Risk Categories of the project's risk records (same read as `sam_domain::risk::categories_in_use`).
        for record in state.pointer("/document/project_risks").and_then(Value::as_array).into_iter().flatten() {
            if record.get("kind").and_then(Value::as_str) == Some(sam_domain::risk::RISK_KIND) {
                if let Some(name) = record.get("category").and_then(Value::as_str) {
                    total.risk_categories.insert(name.to_string());
                }
            }
        }
        // Document categories and statuses of work products and documents (UI-07; same read as
        // `sam_domain::activity_details::document_names_in_use`).
        // WBS category values of WBS elements (UI-02; same read as `sam_domain::wbs_category::categories_in_use`).
        for value in state.pointer("/document/wbs_categories").and_then(Value::as_object).into_iter().flat_map(|m| m.values()) {
            if let Some(name) = value.as_str() {
                total.wbs_values.insert(name.to_string());
            }
        }
        if let Some(records) = state.pointer("/document/activity_details").and_then(Value::as_array) {
            let (categories, statuses) = sam_domain::activity_details::document_names_in_use(records);
            total.document_categories.extend(categories);
            total.document_status.extend(statuses);
        }
        // Baseline Types of the project's baselines.
        for baseline in state.pointer("/baselines").and_then(Value::as_object).into_iter().flat_map(|m| m.values()) {
            if let Some(name) = baseline.get("baseline_type").and_then(Value::as_str) {
                total.baseline_types.insert(name.to_string());
            }
        }
    }
    Ok(total)
}

impl Store {
    /// The saved set for any enabled account.
    pub(crate) async fn read_admin_categories(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let saved = load(&tx, false).await?;
        tx.commit().await?;
        Ok(json!(saved))
    }

    /// A Preview for an administrator. It also names what the assignment guard would refuse (`refusals`), so the
    /// reviewer sees a blocked change before trying to commit it.
    pub(crate) async fn preview_admin_categories(&self, actor: &Account, request: &Request) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let before = load(&tx, false).await?;
        let preview = stage(&before, request)?;
        let refusals = admin_categories::refusals(&before, request, &usage(&tx).await?);
        tx.commit().await?;
        let mut value = json!(preview);
        value["refusals"] = json!(refusals);
        Ok(value)
    }

    /// Writes nothing unless the caller is still an administrator, the set is at the expected revision, the
    /// recomputed Preview equals the approved one and no stored project uses a value the change removes or renames.
    pub(crate) async fn commit_admin_categories(&self, actor: &Account, commit: &PreviewCommit<Request>) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
        authorize_admin(&tx, actor, true).await?;
        let before = load(&tx, true).await?;
        let preview = stage(&before, &commit.request)?;
        if preview.preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let reasons = admin_categories::refusals(&before, &commit.request, &usage(&tx).await?);
        if !reasons.is_empty() {
            return Err(Failure::Invalid(format!("The change would break assignments. Nothing was saved. {}", reasons.join(" "))));
        }
        let payload = serde_json::to_value(&preview.after)?;
        let digest = sam_domain::sha256(&serde_json::to_vec(&preview.after)?);
        tx.execute(
            "INSERT INTO sam_admin_categories (only_row, revision, payload, sha256, updated_by) VALUES (true, $1, $2, $3, $4)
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
