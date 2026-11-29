use crate::{
    authz::{authorize_active, authorize_admin},
    error::Failure,
    store::{Account, Store},
};
use sam_commands::lan::PreviewCommit;
use sam_domain::cpp::{Change, Library, Review};
use tokio_postgres::{IsolationLevel, Transaction};

const LOCK: i64 = 0x5341_4d43_5050_4c42;

async fn load(tx: &Transaction<'_>) -> Result<Library, Failure> {
    let Some(row) = tx
.query_opt(
            "SELECT revision, payload, sha256 FROM sam_cpp_templates WHERE only_row",
            &[],
)
.await?
    else {
        return Ok(Library::default());
    };
    let (revision, payload, digest): (i64, serde_json::Value, String) =
        (row.get(0), row.get(1), row.get(2));
    let state: Library = serde_json::from_value(payload)?;
    if state.revision != revision || digest != sam_domain::sha256(&serde_json::to_vec(&state)?) {
        return Err(Failure::Invariant(
            "The saved CPP template library failed its integrity check.",
));
    }
    state.validate().map_err(Failure::Invalid)?;
    Ok(state)
}

impl Store {
    pub(crate) async fn cpp_templates(&self, actor: &Account) -> Result<Library, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client
.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start()
.await?;
        authorize_active(&tx, actor).await?;
        let state = load(&tx).await?;
        tx.commit().await?;
        Ok(state)
    }

    pub(crate) async fn preview_cpp_templates(
        &self,
        actor: &Account,
        request: &Change,
) -> Result<Review, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client
.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start()
.await?;
        authorize_admin(&tx, actor, false).await?;
        let state = load(&tx).await?;
        if state.revision != request.expected_revision {
            return Err(Failure::PreferencesConflict(state.revision));
        }
        let preview = state
.preview(request, &actor.id)
.map_err(Failure::Invalid)?;
        tx.commit().await?;
        Ok(preview)
    }

    pub(crate) async fn commit_cpp_templates(
        &self,
        actor: &Account,
        commit: &PreviewCommit<Change>,
) -> Result<Library, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        // Serialize both the initially absent library and changes to delegated global permissions.
        tx.query_one(
            "SELECT pg_advisory_xact_lock($1)",
            &[&crate::global_security::LOCK],
)
.await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK])
.await?;
        // A3: authorize_admin checks and locks the active service token or password session.
        authorize_admin(&tx, actor, true).await?;
        let state = load(&tx).await?;
        if state.revision != commit.request.expected_revision {
            return Err(Failure::PreferencesConflict(state.revision));
        }
        let review = state
.preview(&commit.request, &actor.id)
.map_err(Failure::Invalid)?;
        if review.preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let after = review.after;
        let payload = serde_json::to_value(&after)?;
        let digest = sam_domain::sha256(&serde_json::to_vec(&after)?);
        tx.execute(
            "INSERT INTO sam_cpp_templates (only_row, revision, payload, sha256, updated_by)
             VALUES (true, $1, $2, $3, $4)
             ON CONFLICT (only_row) DO UPDATE SET revision=excluded.revision, payload=excluded.payload,
                 sha256=excluded.sha256, updated_by=excluded.updated_by, updated_at=statement_timestamp()",
            &[&after.revision, &payload, &digest, &actor.id],
).await?;
        tx.commit().await?;
        Ok(after)
    }
}
