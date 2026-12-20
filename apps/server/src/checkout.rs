//! Exclusive project access and check-out / check-in on SAM's own server (ADMINISTRATION-004 and -005, part 1).
//! SAM specification, not parity. The rules are `sam_commands::project_locks` (sam-storage locks.rs), the same
//! ones the standalone workspace applies; this module reads and writes the `sam_project_locks` row inside the
//! transaction that acts, and `require_unlocked` is called by the one shared project save (`Store::save_in`), so
//! every route that commits a project (single, group, schedule) honours a lock.
//!
//! Taking a lock or checking out needs every project privilege and full visibility: a lock holder may change any
//! part of the project, and a checked-out copy carries the whole project. Read access to the lock needs only View.
//! A server administrator can break any lock. Check-in saves the holder's copy as the next revision only while the
//! head is still the checked-out revision, and removes the lock in the same transaction.
use crate::{authz::{Privilege, authorize_admin, authorize_project}, error::Failure, store::{Account, ProjectAccess, Store}};
use sam_commands::{
    checkout_transfer::{self as transfer, Baselines, Generation, InRequest, OutPreview, OutRequest, Review, Shape, Source},
    lan::{PreviewCommit, ProjectRevision, state_digest},
    project_locks::{self, Lock, LockKind, Refusal},
};
use sam_domain::{privileges::AccessItem, workspace::ProjectState};
use serde_json::{Value, json};
use tokio_postgres::Transaction;

fn refuse(refusal: Refusal) -> Failure {
    Failure::ProjectLocked(refusal.message())
}

/// Locks the project's head row so a lock change and a save of the same project take turns, then reads the lock.
async fn load(tx: &Transaction<'_>, project_id: &str, for_update: bool) -> Result<(i64, Option<Lock>), Failure> {
    let head: i64 = tx.query_opt(
        "SELECT head_revision FROM sam_projects WHERE project_id = $1 AND converted_into IS NULL FOR NO KEY UPDATE", &[&project_id],
).await?.ok_or(Failure::NotFound)?.get(0);
    Ok((head, read_lock(tx, project_id, for_update).await?))
}

/// The project's lock row, if any; `for_update` also locks that row.
async fn read_lock(tx: &Transaction<'_>, project_id: &str, for_update: bool) -> Result<Option<Lock>, Failure> {
    let suffix = if for_update { " FOR UPDATE" } else { "" };
    let row = tx.query_opt(
        &format!("SELECT kind, holder_account_id, base_revision FROM sam_project_locks WHERE project_id = $1{suffix}"), &[&project_id],
).await?;
    Ok(match row {
        None => None,
        Some(row) => {
            let kind: String = row.get(0);
            let kind = LockKind::parse(&kind).ok_or(Failure::Invariant("A stored project lock has an unknown kind."))?;
            Some(Lock { project_id: project_id.into(), kind, holder: row.get(1), base_revision: row.get(2) })
        }
    })
}

/// An administrator's migration edit (ADMINISTRATION-004): refused while any lock stands, since it acts for no
/// holder. Release or break the lock first.
pub(crate) async fn require_no_lock(tx: &Transaction<'_>, project_id: &str) -> Result<(), Failure> {
    let (_, lock) = load(tx, project_id, false).await?;
    refuse_any_lock(project_id, lock)
}

/// The same refusal for a read-only Preview, which may not lock rows (PostgreSQL refuses FOR NO KEY UPDATE in a
/// read-only transaction): it only reads the lock row. The Commit checks again with `require_no_lock` under the
/// head row lock, so a lock taken after the Preview still refuses it with nothing written.
pub(crate) async fn require_no_lock_in_preview(tx: &Transaction<'_>, project_id: &str) -> Result<(), Failure> {
    let lock = read_lock(tx, project_id, false).await?;
    refuse_any_lock(project_id, lock)
}

/// The Preview's own look at the lock the save looks at: another account's exclusive access, or any check-out,
/// refuses a Preview of a change to the project at once, in the words of the save. Read-only, so it runs in a Preview's
/// read-only transaction; the Commit checks again under the head row lock (`require_unlocked`).
pub(crate) async fn require_writable_in_preview(tx: &Transaction<'_>, project_id: &str, account: &Account) -> Result<(), Failure> {
    let lock = read_lock(tx, project_id, false).await?;
    project_locks::write_gate(lock.as_ref(), &account.id).map_err(refuse)
}

fn refuse_any_lock(project_id: &str, lock: Option<Lock>) -> Result<(), Failure> {
    match lock {
        None => Ok(()),
        Some(lock) => Err(Failure::ProjectLocked(format!(
            "Project {project_id} is {} by {}; release or break the lock before changing it here. Nothing was saved.",
            if lock.kind == LockKind::CheckedOut { "checked out" } else { "opened exclusively" },
            lock.holder
))),
    }
}

/// Called inside `save_in`: refuses a commit by an account that may not write the project now.
pub(crate) async fn require_unlocked(tx: &Transaction<'_>, project_id: &str, account: &Account) -> Result<(), Failure> {
    let (_, lock) = load(tx, project_id, false).await?;
    project_locks::write_gate(lock.as_ref(), &account.id).map_err(refuse)
}

fn lock_json(lock: &Lock, you: &str) -> Value {
    json!({"project_id": lock.project_id, "kind": lock.kind.id(), "holder": lock.holder, "base_revision": lock.base_revision, "yours": lock.holder == you})
}

/// Every project privilege and full visibility: what a lock holder or a checked-out copy may touch.
pub(crate) fn require_whole_project(held: &crate::authz::Held, account: &Account) -> Result<(), Failure> {
    for privilege in Privilege::ALL {
        held.require(privilege)?;
    }
    held.require_extras(account)?;
    held.require_item(AccessItem::EditSecureCodes, "a lock or check-out covers the whole project, including secure codes")?;
    if !held.visibility().is_full() {
        return Err(Failure::Forbidden);
    }
    Ok(())
}

impl Store {
    /// Who holds the project, if anyone, and the head revision. Any account with View on the project.
    pub(crate) async fn lock_status(&self, account: &Account, project_id: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, account, project_id, Privilege::View, false).await?;
        let (head, lock) = load(&tx, project_id, false).await?;
        tx.commit().await?;
        let details = lock.as_ref().filter(|lock| lock.kind == LockKind::CheckedOut)
.map(|lock| sam_commands::baseline_fields::checkout_row(project_id, &lock.holder));
        Ok(json!({"project_id": project_id, "revision": head, "lock": lock.as_ref().map(|lock| lock_json(lock, &account.id)), "detail_fields": details}))
    }

    /// Take exclusive access. Checkout has its own reviewed transfer.
    pub(crate) async fn take_exclusive(&self, account: &Account, project_id: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, account, project_id, Privilege::View, true).await?;
        require_whole_project(&held, account)?;
        let (head, existing) = load(&tx, project_id, true).await?;
        let lock = project_locks::acquire(existing.as_ref(), project_id, LockKind::Exclusive, &account.id, head).map_err(refuse)?;
        write_lock(&tx, &lock).await?;
        tx.commit().await?;
        Ok(json!({"lock": lock_json(&lock, &account.id)}))
    }

    pub(crate) async fn preview_checkout(
        &self, account: &Account, project_id: &str, request: OutRequest,
) -> Result<OutPreview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let (preview, _) = stage_checkout(&tx, account, project_id, request).await?;
        tx.commit().await?;
        Ok(preview)
    }

    pub(crate) async fn commit_checkout(
        &self, account: &Account, project_id: &str, approval: PreviewCommit<OutRequest>,
) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let (preview, lock) = stage_checkout(&tx, account, project_id, approval.request).await?;
        require_review(&preview.review, &approval.preview_sha256)?;
        sam_domain::baselines::require_readable_admission(&preview.state).map_err(Failure::Invalid)?;
        let generation = serde_json::to_value(Generation {
            id: approval.preview_sha256.clone(), selection: preview.review.selection,
        })?;
        tx.execute(
            "INSERT INTO sam_checkout_generations (project_id, checkout) VALUES ($1, $2)
             ON CONFLICT (project_id) DO UPDATE SET checkout=excluded.checkout",
            &[&project_id, &generation],
).await?;
        write_lock(&tx, &lock).await?;
        tx.commit().await?;
        Ok(json!({"lock": lock_json(&lock, &account.id), "checkout_id": approval.preview_sha256}))
    }

    /// The holder lets go (for a check-out this abandons the copy), or, with `administrator`, any lock is broken.
    pub(crate) async fn release_lock(&self, account: &Account, project_id: &str, administrator: bool) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        if administrator {
            authorize_admin(&tx, account, true).await?;
        } else {
            authorize_project(&tx, account, project_id, Privilege::View, true).await?;
        }
        let (_, existing) = load(&tx, project_id, true).await?;
        let released = project_locks::release(existing.as_ref(), &account.id, administrator).map_err(refuse)?;
        tx.execute("DELETE FROM sam_project_locks WHERE project_id = $1", &[&project_id]).await?;
        tx.commit().await?;
        Ok(json!({"released": lock_json(&released, &account.id)}))
    }

    pub(crate) async fn preview_checkin(
        &self, account: &Account, project_id: &str, request: InRequest,
) -> Result<Review, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let (review, _) = stage_checkin(&tx, account, project_id, request).await?;
        tx.commit().await?;
        Ok(review)
    }

    /// Publish the reviewed state and release the lock in the same transaction.
    pub(crate) async fn commit_checkin(
        &self, account: &Account, project_id: &str, approval: PreviewCommit<InRequest>,
) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let (review, state) = stage_checkin(&tx, account, project_id, approval.request).await?;
        require_review(&review, &approval.preview_sha256)?;
        tx.execute("DELETE FROM sam_project_locks WHERE project_id = $1", &[&project_id]).await?;
        if review.payload_sha256 == review.source.sha256 {
            // A copy with no change since the check-out saves no revision: the lock is released and nothing else.
            tx.commit().await?;
            return Ok(json!({"checked_in": true, "revision": review.source.revision, "unchanged": true}));
        }
        let saved: ProjectRevision = Self::save_in(&tx, project_id, account, review.source.revision, state, true).await?;
        tx.commit().await?;
        Ok(json!({"checked_in": true, "revision": saved.revision}))
    }
}

fn require_review(review: &Review, approved: &str) -> Result<(), Failure> {
    if review.digest().map_err(Failure::Invalid)? != approved {
        return Err(Failure::PreviewMismatch);
    }
    Ok(())
}

async fn write_lock(tx: &Transaction<'_>, lock: &Lock) -> Result<(), Failure> {
    tx.execute(
        "INSERT INTO sam_project_locks (project_id, kind, holder_account_id, base_revision) VALUES ($1, $2, $3, $4)
         ON CONFLICT (project_id) DO UPDATE SET kind = excluded.kind, base_revision = excluded.base_revision",
        &[&lock.project_id, &lock.kind.id(), &lock.holder, &lock.base_revision],
).await?;
    Ok(())
}

async fn read_generation(tx: &Transaction<'_>, id: &str) -> Result<Option<Generation>, Failure> {
    tx.query_opt("SELECT checkout FROM sam_checkout_generations WHERE project_id=$1", &[&id])
.await?.map(|row| serde_json::from_value(row.get(0)).map_err(Into::into)).transpose()
}

async fn stage_checkout(
    tx: &Transaction<'_>, account: &Account, id: &str, request: OutRequest,
) -> Result<(OutPreview, Lock), Failure> {
    let held = authorize_project(tx, account, id, Privilege::View, true).await?;
    require_whole_project(&held, account)?;
    let (revision, existing) = load(tx, id, true).await?;
    let mut state = Store::load_in(tx, id, account, ProjectAccess::FullRead).await?.project.state;
    let source = Source {
        project: id.to_owned(), revision, sha256: state_digest(&state).map_err(Failure::Invalid)?, lock: existing,
        generation: read_generation(tx, id).await?,
    };
    let lock = source.check_out(&account.id).map_err(Failure::ProjectLocked)?;
    let inventory = transfer::inventory(&state, &request.selection);
    transfer::select(&mut state, &request.selection).map_err(Failure::Invalid)?;
    let review = Review {
        source, actor: account.id.clone(), location: request.location, origin: request.origin,
        selection: request.selection, before: None, after: Shape::of(&state, inventory),
        changed_fields: Vec::new(),
        payload_sha256: state_digest(&state).map_err(Failure::Invalid)?,
    };
    Ok((OutPreview { review, state }, lock))
}

async fn stage_checkin(
    tx: &Transaction<'_>, account: &Account, id: &str, mut request: InRequest,
) -> Result<(Review, ProjectState), Failure> {
    let held = authorize_project(tx, account, id, Privilege::EditActivities, true).await?;
    require_whole_project(&held, account)?;
    let (revision, lock) = load(tx, id, true).await?;
    project_locks::check_in(lock.as_ref(), &account.id, revision).map_err(refuse)?;
    if request.base_revision != revision {
        return Err(Failure::Conflict(revision));
    }
    if request.state.document.input.project.id != id {
        return Err(Failure::Invalid("The returned project has a different ID.".into()));
    }
    let original = Store::load_in(tx, id, account, ProjectAccess::FullRead).await?.project.state;
    let original_text = serde_json::to_string(&original)?;
    let source = Source {
        project: id.to_owned(), revision, sha256: sam_domain::sha256(original_text.as_bytes()), lock,
        generation: read_generation(tx, id).await?,
    };
    source.require_copy(request.generation.as_deref(), &request.selection).map_err(Failure::Invalid)?;
    transfer::restore_omitted(&original, &mut request.state, &request.selection).map_err(Failure::Invalid)?;
    // Keep the ordinary project's admission checks ahead of any lock or project write.
    let session = sam_commands::Session::from_persisted_state(request.state, revision).map_err(Failure::Invalid)?;
    sam_commands::resource_distribution::require_unplanned_recovery(session.document()).map_err(Failure::Invalid)?;
    sam_domain::structure_codes::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::thresholds::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::summaries::require_reviewed_admission(&session.state().summaries).map_err(Failure::Invalid)?;
    sam_domain::subject_udf::require_reviewed_admission(session.document()).map_err(Failure::Invalid)?;
    sam_domain::reflections::require_reviewed_admission(&session.state().reflections).map_err(Failure::Invalid)?;
    sam_commands::compat_conversion::require_conversion_record(session.document(), "Nothing was changed.").map_err(Failure::Invalid)?;
    let state = session.state().clone();
    // E2: offline check-in cannot change the schedule rules or their provenance.
    if original.document.native_compat != state.document.native_compat
        || original.document.settings.calculation_rules != state.document.settings.calculation_rules
        || original.document.settings.origin != state.document.settings.origin
        || original.document.settings.default_project != state.document.settings.default_project
    {
        return Err(Failure::Invalid("Schedule rules cannot change at offline check-in. Review the conversion on the shared project.".into()));
    }
    let text = serde_json::to_string(&state)?;
    let review = Review {
        source, actor: account.id.clone(), location: request.location, origin: request.origin,
        selection: request.selection,
        before: Some(Shape::of(&original, transfer::inventory(&original, &Baselines::All))),
        after: Shape::of(&state, transfer::inventory(&state, &Baselines::All)),
        changed_fields: transfer::changed_fields(&original_text, &text).map_err(Failure::Invalid)?,
        payload_sha256: sam_domain::sha256(text.as_bytes()),
    };
    Ok((review, state))
}
