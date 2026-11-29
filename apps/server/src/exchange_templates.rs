//! Personal and shared exchange templates with revision-bound review.
use crate::{
    authz::authorize_active,
    error::Failure,
    global_security,
    store::{Account, Store},
};
use sam_commands::{
    exchange_templates::{Catalog, Preview, Request},
    lan::PreviewCommit,
};
use sam_domain::global_security::EDIT_LEGACY_TEMPLATES;
use sha2::{Digest, Sha256};
use tokio_postgres::{IsolationLevel, Transaction};

const LOCK: i64 = 0x5341_4d50_4554_504c;

async fn load(tx: &Transaction<'_>) -> Result<Catalog, Failure> {
    match tx
.query_opt(
            "SELECT revision, payload FROM sam_exchange_template_catalog WHERE only_row",
            &[],
)
.await?
    {
        Some(row) => {
            let revision: i64 = row.get(0);
            let catalog: Catalog = serde_json::from_value(row.get(1))?;
            if catalog.revision != revision {
                return Err(Failure::Invariant(
                    "Exchange template catalog revision mismatch.",
));
            }
            Ok(catalog)
        }
        None => Ok(Catalog::default()),
    }
}

impl Store {
    pub(crate) async fn read_exchange_templates(
        &self,
        actor: &Account,
) -> Result<Catalog, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client
.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start()
.await?;
        authorize_active(&tx, actor).await?;
        Ok(load(&tx).await?.visible(&actor.id))
    }

    pub(crate) async fn preview_exchange_template(
        &self,
        actor: &Account,
        request: &Request,
) -> Result<Preview, Failure> {
        self.review_exchange_template(actor, request, None).await
    }

    pub(crate) async fn commit_exchange_template(
        &self,
        actor: &Account,
        approval: &PreviewCommit<Request>,
) -> Result<Preview, Failure> {
        self.review_exchange_template(actor, &approval.request, Some(&approval.preview_sha256))
.await
    }

    async fn review_exchange_template(
        &self,
        actor: &Account,
        request: &Request,
        approved: Option<&str>,
) -> Result<Preview, Failure> {
        let commit = approved.is_some();
        let mut client = self.pool().get().await?;
        let tx = if commit {
            let tx = client.transaction().await?;
            tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK])
.await?;
            tx
        } else {
            client
.build_transaction()
.isolation_level(IsolationLevel::RepeatableRead)
.read_only(true)
.start()
.await?
        };
        match global_security::authorize_privilege(
            &tx,
            actor,
            request.change.key().family.privilege(),
            commit,
)
.await
        {
            Err(refused @ Failure::GlobalPrivilegeRequired(_)) => {
                match global_security::authorize_privilege(
                    &tx,
                    actor,
                    EDIT_LEGACY_TEMPLATES,
                    commit,
)
.await
                {
                    Err(Failure::GlobalPrivilegeRequired(_)) => return Err(refused),
                    result => result?,
                }
            }
            other => other?,
        }
        let (next, preview) = load(&tx)
.await?
.stage(&actor.id, request)
.map_err(Failure::Invalid)?;
        let Some(hash) = approved else {
            return Ok(preview);
        };
        if hash != preview.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        tx.execute(
            "INSERT INTO sam_exchange_template_catalog (only_row, revision, payload, updated_by) VALUES (true, $1, $2, $3)
             ON CONFLICT (only_row) DO UPDATE SET revision = excluded.revision, payload = excluded.payload, updated_by = excluded.updated_by",
            &[&next.revision, &serde_json::to_value(&next)?, &actor.id],
).await?;
        let review = serde_json::json!({
            "actor": actor.id,
            "revision": preview.revision,
            "key": request.change.key(),
            "preview_sha256": preview.preview_sha256
        });
        let request_digest = Sha256::digest(serde_json::to_vec(&(request, &actor.id))?);
        crate::store::migration::record_reviewed_receipt(
            &tx,
            "sam-exchange-template-review",
            hash,
            &request_digest,
            &review,
)
.await?;
        tx.commit().await?;
        Ok(preview)
    }
}
