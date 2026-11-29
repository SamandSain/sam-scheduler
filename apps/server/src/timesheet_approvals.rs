//! Timesheet approval on SAM's shared server: one revisioned book of timesheets and
//! delegates, read scoped to the signed-in account, changed only through a reviewed Preview and a
//! Commit of exactly that Preview under an advisory lock, with a reviewed receipt. The account ID is
//! the approver identity; importing EPPM timesheets needs the Import Timesheets global privilege.
use crate::{
    authz::authorize_active,
    error::Failure,
    global_security,
    store::{Account, Store},
};
use sam_commands::{
    lan::PreviewCommit,
    timesheet_approval::{self, Action, Preview, Request},
};
use sam_domain::timesheets::Book;
use sha2::{Digest, Sha256};
use tokio_postgres::{IsolationLevel, Transaction};

const LOCK: i64 = 0x5341_4d54_5341_5050;

async fn load(tx: &Transaction<'_>) -> Result<Book, Failure> {
    match tx.query_opt("SELECT revision, payload FROM sam_timesheet_approvals WHERE only_row", &[]).await? {
        Some(row) => {
            let revision: i64 = row.get(0);
            let book: Book = serde_json::from_value(row.get(1))?;
            if book.revision != revision {
                return Err(Failure::Invariant("Timesheet approval revision mismatch."));
            }
            Ok(book)
        }
        None => Ok(Book::default()),
    }
}

impl Store {
    pub(crate) async fn read_timesheet_approvals(&self, actor: &Account) -> Result<Book, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        Ok(timesheet_approval::visible(&load(&tx).await?, &actor.id))
    }

    pub(crate) async fn preview_timesheet_approval(&self, actor: &Account, request: &Request) -> Result<Preview, Failure> {
        self.review_timesheet_approval(actor, request, None).await
    }

    pub(crate) async fn commit_timesheet_approval(&self, actor: &Account, approval: &PreviewCommit<Request>) -> Result<Preview, Failure> {
        self.review_timesheet_approval(actor, &approval.request, Some(&approval.preview_sha256)).await
    }

    async fn review_timesheet_approval(&self, actor: &Account, request: &Request, approved: Option<&str>) -> Result<Preview, Failure> {
        let commit = approved.is_some();
        let mut client = self.pool().get().await?;
        let tx = if commit {
            let tx = client.transaction().await?;
            tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
            tx
        } else {
            client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?
        };
        authorize_active(&tx, actor).await?;
        if matches!(request.action, Action::Import { .. }) {
            global_security::authorize_privilege(&tx, actor, sam_domain::global_security::IMPORT_TIMESHEETS, commit).await?;
        }
        let (next, preview) = timesheet_approval::stage(&load(&tx).await?, &actor.id, request).map_err(Failure::Invalid)?;
        let Some(hash) = approved else {
            return Ok(preview);
        };
        if hash != preview.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        tx.execute(
            "INSERT INTO sam_timesheet_approvals (only_row, revision, payload, updated_by) VALUES (true, $1, $2, $3)
             ON CONFLICT (only_row) DO UPDATE SET revision = excluded.revision, payload = excluded.payload, updated_by = excluded.updated_by",
            &[&next.revision, &serde_json::to_value(&next)?, &actor.id],
)
.await?;
        let review = serde_json::json!({
            "actor": actor.id,
            "revision": preview.revision,
            "idempotency_key": request.idempotency_key,
            "preview_sha256": preview.preview_sha256
        });
        let request_digest = Sha256::digest(serde_json::to_vec(&(request, &actor.id))?);
        crate::store::migration::record_reviewed_receipt(&tx, "sam-timesheet-approval-review", hash, &request_digest, &review).await?;
        tx.commit().await?;
        Ok(preview)
    }
}
