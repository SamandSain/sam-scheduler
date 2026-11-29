//! Activity code rules on the shared server (CODES-DICT-2).
//!
//! 1. Secure assignments. A global change, a reflection edit or merge, and Paste write activity code assignments
//!    through the commands they replay, so whether a request needs the access item edit_secure_codes is decided
//!    from what staging changed (`sam_commands::privilege_checks::SecureAssignments`), checked at Preview against
//!    the grant read in a loading transaction and required again inside the saving transaction.
//! 2. The company activity code dictionaries: the Global and EPS scoped types of a source namespace, read and
//!    changed by a server administrator (or, for the EPS-scoped non-secure types of its namespace, an EPS manager)
//!    through a reviewed Preview and Commit that carries the Preview's SHA-256.
use crate::{
    error::Failure,
    store::{Account, COMPANY_BATCH_LOCK, Store, authorize_company_actor},
};
use sam_commands::{
    company_activity_codes::{Change, Directory, Entry, Preview, Request, Scope, preview_against},
    lan::PreviewCommit,
    privilege_checks::SecureAssignments,
};
use sam_domain::{activity_codes::ActivityCode, privileges::AccessItem, workspace::ProjectDocument};
use serde_json::Value;
use std::collections::BTreeSet;
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises Commits of the company activity code dictionaries with each other.
pub(crate) const LOCK: i64 = 0x5341_4d50_4341_4344;

/// Administrators manage the whole dictionary. The EPS grant is limited to its named namespace.
pub(crate) async fn dictionary_authority(tx: &Transaction<'_>, actor: &Account, namespace: &str, lock: bool) -> Result<bool, Failure> {
    match authorize_company_actor(tx, Some(actor), lock).await {
        Ok(()) => Ok(true),
        Err(Failure::AdminRequired) => {
            crate::authz::authorize_eps_manager(tx, namespace, actor, lock).await?;
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

fn scoped_directory(mut directory: Directory, administrator: bool, request: Option<&Request>) -> Result<Directory, Failure> {
    if administrator {
        return Ok(directory);
    }
    if let Some(request) = request {
        for change in &request.changes {
            let id = match change {
                Change::SaveType { scope: Scope::Eps { .. }, definition, .. } if !definition.secure => &definition.id,
                Change::RemoveType { id, .. } => id,
                Change::SaveType { .. } => return Err(Failure::AdminRequired),
            };
            if directory.entries.iter().any(|entry| entry.definition.id.eq_ignore_ascii_case(id)
                && (entry.scope == Scope::Global || entry.definition.secure))
            {
                return Err(Failure::AdminRequired);
            }
        }
    }
    directory.entries.retain(|entry| entry.scope != Scope::Global);
    Ok(directory)
}

/// The secure types and assignments of a document before a request is staged; None when it has no secure type.
pub(crate) fn secure_snapshot(document: &ProjectDocument) -> Option<SecureAssignments> {
    SecureAssignments::of(document)
}

/// Why the staged document needs edit_secure_codes, from the snapshot taken before staging.
pub(crate) fn secure_reason(snapshot: Option<SecureAssignments>, staged: &ProjectDocument) -> Option<String> {
    snapshot.and_then(|before| before.reason_after(staged))
}

/// Preview-time check: the grant, read in its own loading transaction, must hold edit_secure_codes when the
/// staged request assigns or clears a value of a secure type. Nothing is written either way.
pub(crate) async fn require_secure(store: &Store, account: &Account, id: &str, because: &Option<String>) -> Result<(), Failure> {
    if let Some(because) = because {
        store.load_secure_checked(id, account, |_| Some(because.clone())).await?;
    }
    Ok(())
}

/// The account for the saving transaction, which requires the item again with the grant locked.
pub(crate) fn with_secure(account: &Account, because: Option<String>) -> Account {
    account.requiring_items(because.map(|because| (AccessItem::EditSecureCodes, because)).into_iter().collect())
}

async fn read(tx: &Transaction<'_>, namespace: &str, lock: bool) -> Result<Directory, Failure> {
    let suffix = if lock { " FOR UPDATE OF o" } else { "" };
    let rows = tx.query(
        &format!(
            "SELECT o.definition, o.revision, o.eps_owner_source_id,
                    (SELECT count(*) FROM sam_company_projections b
                      WHERE (b.source_namespace, b.kind, b.source_id) = (o.source_namespace, o.kind, o.source_id))
             FROM sam_company_objects o
             WHERE o.source_namespace = $1 AND o.kind = 'activity_code' ORDER BY o.source_id{suffix}"
),
        &[&namespace],
).await?;
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let (definition, revision, owner, bound): (Value, i64, Option<String>, i64) = (row.get(0), row.get(1), row.get(2), row.get(3));
        let definition: ActivityCode = ActivityCode::read(&definition).map_err(|_| Failure::Invariant("A saved company activity code type is not a recognized definition."))?;
        let scope = owner.map_or(Scope::Global, |owner_source_id| Scope::Eps { owner_source_id });
        entries.push(Entry { scope, revision, bound_projects: u32::try_from(bound).unwrap_or(u32::MAX), definition });
    }
    Ok(Directory { namespace: namespace.into(), entries })
}

async fn eps_nodes(tx: &Transaction<'_>, namespace: &str) -> Result<BTreeSet<String>, Failure> {
    let rows = tx.query("SELECT source_id FROM sam_migration_eps_nodes WHERE source_namespace = $1", &[&namespace]).await?;
    Ok(rows.into_iter().map(|row| row.get(0)).collect())
}

fn stage(before: &Directory, nodes: &BTreeSet<String>, request: &Request) -> Result<Preview, Failure> {
    preview_against(before, request, nodes).map_err(Failure::Invalid)
}

impl Store {
    /// The namespace's company activity code types (an EPS manager sees only the EPS-scoped ones).
    pub(crate) async fn read_company_activity_codes(&self, actor: &Account, namespace: &str) -> Result<Directory, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let admin = dictionary_authority(&tx, actor, namespace, false).await?;
        let directory = scoped_directory(read(&tx, namespace, false).await?, admin, None)?;
        tx.commit().await?;
        Ok(directory)
    }

    /// Review a change against the saved dictionary; writes nothing.
    pub(crate) async fn preview_company_activity_codes(&self, actor: &Account, request: &Request) -> Result<Preview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let admin = dictionary_authority(&tx, actor, &request.namespace, false).await?;
        let before = scoped_directory(read(&tx, &request.namespace, false).await?, admin, Some(request))?;
        let nodes = eps_nodes(&tx, &request.namespace).await?;
        let preview = stage(&before, &nodes, request)?;
        tx.commit().await?;
        Ok(preview)
    }

    /// Writes nothing unless the caller is still an administrator and the recomputed Preview equals the approved
    /// one under the dictionary's row locks. The saved rows are exactly the Preview's `after` entries that differ
    /// from `before`; a type bound to projects is never rewritten.
    pub(crate) async fn commit_company_activity_codes(&self, actor: &Account, commit: &PreviewCommit<Request>) -> Result<Preview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&COMPANY_BATCH_LOCK]).await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
        let request = &commit.request;
        let admin = dictionary_authority(&tx, actor, &request.namespace, true).await?;
        let before = scoped_directory(read(&tx, &request.namespace, true).await?, admin, Some(request))?;
        let nodes = eps_nodes(&tx, &request.namespace).await?;
        let preview = stage(&before, &nodes, request)?;
        if preview.preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        for saved in &before.entries {
            if !preview.after.entries.iter().any(|entry| entry.definition.id == saved.definition.id) {
                tx.execute(
                    "DELETE FROM sam_company_objects WHERE source_namespace = $1 AND kind = 'activity_code' AND source_id = $2",
                    &[&request.namespace, &saved.definition.id],
).await?;
            }
        }
        for entry in &preview.after.entries {
            if before.entries.iter().any(|saved| saved.definition.id == entry.definition.id && saved.revision == entry.revision) {
                continue;
            }
            let definition = serde_json::to_value(&entry.definition)?;
            let owner: Option<&str> = match &entry.scope {
                Scope::Global => None,
                Scope::Eps { owner_source_id } => Some(owner_source_id),
            };
            tx.execute(
                "INSERT INTO sam_company_objects (source_namespace, kind, source_id, revision, definition, eps_owner_source_id)
                 VALUES ($1, 'activity_code', $2, $3, $4, $5)
                 ON CONFLICT (source_namespace, kind, source_id) DO UPDATE
                 SET revision = excluded.revision, definition = excluded.definition",
                &[&request.namespace, &entry.definition.id, &entry.revision, &definition, &owner],
).await?;
        }
        tx.commit().await?;
        Ok(preview)
    }
}
