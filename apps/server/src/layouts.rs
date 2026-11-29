//! Layout scopes on SAM's own server (INTERFACE-013 part 1): Activities layouts a SAM administrator makes
//! available to all users, or hands to one account, across projects. Any enabled account reads what it may see
//! (the global layouts and the ones handed to it) and may export them as a SAM PLF file; only a server
//! administrator changes them, through a Preview and a Commit that carries the Preview's SHA-256. The decisions
//! are `sam_domain::layout_scopes::plan`; this module reads the records, applies the planned writes in one
//! transaction under an advisory lock, and never touches a project's saved revisions.
use crate::{authz::{authorize_active, authorize_admin}, error::Failure, store::{Account, Store}};
use sam_commands::lan::PreviewCommit;
use sam_domain::layout_scopes::{self as ls, Listing, Plan, Preview, Receipt, Record, Refusal, Request, Scope, Write};
use sam_domain::plf::LayoutView;
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises Commits of this module with each other.
const LOCK: i64 = 0x5341_4d50_4c53_4331;

fn refuse(refusal: Refusal) -> Failure {
    match refusal {
        Refusal::NotAllowed(m) => Failure::LayoutDenied(m),
        Refusal::Stale { current, message } => Failure::LayoutStale { current, message },
        Refusal::Invalid(m) => Failure::Invalid(m),
    }
}

/// The records of one scope's book: every global layout and, when `target` is given or the reader is an
/// account, that account's layouts.
async fn read_book(tx: &Transaction<'_>, account: &str) -> Result<Vec<Record>, Failure> {
    let rows = tx.query(
        "SELECT scope, account_id, view, name, revision, updated_by, layout FROM sam_layout_scopes
         WHERE scope = 'global' OR account_id = $1
         ORDER BY scope COLLATE \"C\", account_id COLLATE \"C\", view COLLATE \"C\", name COLLATE \"C\"",
        &[&account],
).await?;
    rows.iter().map(|row| {
        let scope = Scope::parse(row.get::<_, &str>(0)).ok_or(Failure::Invariant("A stored layout has an unknown scope."))?;
        let view = LayoutView::parse(row.get::<_, &str>(2)).ok_or(Failure::Invariant("A stored layout has an unknown view."))?;
        let layout = serde_json::from_value(row.get::<_, serde_json::Value>(6))
.map_err(|_| Failure::Invariant("A stored layout is not a layout this server reads."))?;
        Ok(Record { scope, account: row.get(1), view, name: row.get(3), revision: row.get(4), updated_by: row.get(5), layout })
    }).collect()
}

async fn is_administrator(tx: &Transaction<'_>, account: &Account) -> Result<bool, Failure> {
    Ok(authorize_admin(tx, account, false).await.is_ok())
}

/// Plan against the committed records in `tx`; the target account of a handed layout must exist.
async fn stage(tx: &Transaction<'_>, actor: &Account, request: &Request) -> Result<Plan, Failure> {
    authorize_admin(tx, actor, false).await?;
    if request.scope == Scope::Account {
        let exists = tx.query_opt("SELECT 1 FROM sam_accounts WHERE account_id = $1", &[&request.account]).await?;
        if exists.is_none() {
            return Err(Failure::Invalid(format!("There is no account named \"{}\". Nothing was written.", request.account)));
        }
    }
    let book = read_book(tx, &request.account).await?;
    ls::plan(&book, &actor.id, true, request).map_err(refuse)
}

async fn apply(tx: &Transaction<'_>, plan: &Plan) -> Result<(), Failure> {
    for write in &plan.writes {
        match write {
            Write::Put { record } => {
                let layout = serde_json::to_value(&record.layout)?;
                let (scope, view) = (record.scope.id(), record.view.id());
                // The planner chose the revision from the records it read, under the same lock, so a
                // concurrent writer cannot have moved it.
                tx.execute(
                    "INSERT INTO sam_layout_scopes (scope, account_id, view, name, revision, updated_by, layout)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)
                     ON CONFLICT (scope, account_id, view, name) DO UPDATE
                       SET revision = excluded.revision, updated_by = excluded.updated_by, layout = excluded.layout",
                    &[&scope, &record.account, &view, &record.name, &record.revision, &record.updated_by, &layout],
).await?;
            }
            Write::Delete { scope, account, view, name, revision } => {
                let (scope, view) = (scope.id(), view.id());
                let removed = tx.execute(
                    "DELETE FROM sam_layout_scopes WHERE scope = $1 AND account_id = $2 AND view = $3 AND name = $4 AND revision = $5",
                    &[&scope, account, &view, name, revision],
).await?;
                if removed != 1 {
                    return Err(Failure::Invariant("A layout changed while it was being removed."));
                }
            }
        }
    }
    Ok(())
}

impl Store {
    /// What the account sees: all users' layouts and the ones handed to it.
    pub(crate) async fn layout_scopes_read(&self, actor: &Account) -> Result<Listing, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let administrator = is_administrator(&tx, actor).await?;
        let book = read_book(&tx, &actor.id).await?;
        tx.commit().await?;
        let records = ls::visible_to(&book, &actor.id).into_iter().cloned().collect();
        Ok(Listing { account: actor.id.clone(), administrator, records })
    }

    /// The same layouts as the bytes of a SAM PLF file.
    pub(crate) async fn layout_scopes_plf(&self, actor: &Account) -> Result<Vec<u8>, Failure> {
        let listing = self.layout_scopes_read(actor).await?;
        let file = ls::export(&listing.records, &actor.id).map_err(Failure::Invalid)?;
        file.to_bytes().map_err(Failure::Invalid)
    }

    pub(crate) async fn layout_scopes_preview(&self, actor: &Account, request: &Request) -> Result<Preview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let plan = stage(&tx, actor, request).await?;
        tx.commit().await?;
        ls::preview(request, &plan).map_err(Failure::Invalid)
    }

    /// Writes nothing unless the caller is still an administrator, the layouts are as the Preview read them and
    /// the recomputed Preview equals the approved one.
    pub(crate) async fn layout_scopes_commit(&self, actor: &Account, commit: &PreviewCommit<Request>) -> Result<Receipt, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
        authorize_admin(&tx, actor, true).await?;
        let plan = stage(&tx, actor, &commit.request).await?;
        let preview = ls::preview(&commit.request, &plan).map_err(Failure::Invalid)?;
        if preview.preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        apply(&tx, &plan).await?;
        tx.commit().await?;
        Ok(ls::receipt(&commit.request, &plan))
    }
}
