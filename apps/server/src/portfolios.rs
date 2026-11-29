//! Shared project portfolios (STRUCTURE-002) on SAM's own server: one revisioned directory. Any
//! enabled account reads the portfolios it owns or that are shared with it (an administrator reads
//! all), each with the members among the projects that account may open, so a portfolio never
//! reveals a project its reader cannot see. An account adds portfolios (owned by it) and changes or
//! deletes its own; an administrator changes any. A change carries the revision it was read at.
use crate::{authz::{authorize_active, authorize_admin}, error::Failure, store::{Account, Store}};
use sam_domain::portfolios::{Change, Directory, Listing, ProjectFacts, facts_of};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises portfolio commits with each other.
const LOCK: i64 = 0x5341_4d50_5046_4c31;

async fn load(tx: &Transaction<'_>, lock: bool) -> Result<Directory, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(&format!("SELECT revision, payload, sha256 FROM sam_portfolios WHERE only_row{suffix}"), &[]).await? else {
        return Ok(Directory::default());
    };
    let (revision, payload, digest): (i64, Value, String) = (row.get(0), row.get(1), row.get(2));
    let saved: Directory = sam_domain::strict_json::parse(&serde_json::to_vec(&payload)?).map_err(Failure::Invalid)?;
    if saved.revision != revision || digest != sam_domain::sha256(&serde_json::to_vec(&saved)?) {
        return Err(Failure::Invariant("The saved project portfolios failed their integrity check."));
    }
    saved.validate().map_err(Failure::Invalid)?;
    Ok(saved)
}

/// The projects `actor` may open, with what a filter rule reads about each (name, status, project
/// codes and the EPS path of its migrated placement).
async fn facts(tx: &Transaction<'_>, actor: &Account) -> Result<Vec<ProjectFacts>, Failure> {
    let rows = tx
.query(
            "SELECT p.project_id, r.state_payload, e.source_namespace, e.eps_source_id
             FROM sam_active_credentials a
             JOIN sam_project_memberships m USING (account_id)
             JOIN sam_projects p USING (project_id)
             JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
             LEFT JOIN sam_migration_projects mp ON mp.project_id = p.project_id
             LEFT JOIN sam_migration_eps_placements e
               ON (e.source_namespace, e.project_source_id) = (mp.source_namespace, mp.source_id)
             WHERE a.account_id = $1 AND a.token_digest = $2
             ORDER BY p.project_id",
            &[&actor.id, &actor.token_digest.as_slice()],
)
.await?;
    let nodes: BTreeMap<(String, String), Option<String>> = tx
.query("SELECT source_namespace, source_id, parent_source_id FROM sam_migration_eps_nodes", &[])
.await?
.into_iter()
.map(|r| ((r.get::<_, String>(0), r.get::<_, String>(1)), r.get::<_, Option<String>>(2)))
.collect();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let payload = crate::store::xer_sources::materialize(tx, row.get(1)).await?;
        let state: sam_domain::workspace::ProjectState = serde_json::from_slice(&payload)?;
        let mut f = facts_of(&state);
        f.id = row.get(0);
        if let (Some(ns), Some(mut at)) = (row.get::<_, Option<String>>(2), row.get::<_, Option<String>>(3)) {
            loop {
                if f.eps_path.contains(&at) {
                    break;
                }
                f.eps_path.push(at.clone());
                match nodes.get(&(ns.clone(), at.clone())).cloned().flatten() {
                    Some(parent) => at = parent,
                    None => break,
                }
            }
        }
        out.push(f);
    }
    Ok(out)
}

async fn is_admin(tx: &Transaction<'_>, actor: &Account) -> Result<bool, Failure> {
    match authorize_admin(tx, actor, false).await {
        Ok(()) => Ok(true),
        Err(Failure::AdminRequired) => Ok(false),
        Err(e) => Err(e),
    }
}

impl Store {
    /// The portfolios `actor` may see, with their members among the projects it may open.
    pub(crate) async fn read_portfolios(&self, actor: &Account) -> Result<Listing, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let admin = is_admin(&tx, actor).await?;
        let directory = load(&tx, false).await?;
        let facts = facts(&tx, actor).await?;
        tx.commit().await?;
        Ok(directory.visible(&actor.id, admin, &facts))
    }

    /// Apply a change by `actor`: its own portfolios (or any, for an administrator); manual members must be
    /// projects `actor` may open. Nothing is saved when the revision moved or the result is invalid.
    pub(crate) async fn commit_portfolios(&self, actor: &Account, change: &Change) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
        crate::authz::authorize_active_for_write(&tx, actor).await?;
        let admin = is_admin(&tx, actor).await?;
        let before = load(&tx, true).await?;
        let facts = facts(&tx, actor).await?;
        let known: BTreeSet<String> = facts.iter().map(|f| f.id.clone()).collect();
        // A member the actor cannot see stays when it was already there.
        let mut allowed = known.clone();
        for p in &change.upsert {
            if let Some(old) = before.portfolios.get(&p.id) {
                allowed.extend(old.projects.iter().filter(|id| p.projects.contains(*id)).cloned());
            }
        }
        let after = before.apply(change, &actor.id, admin, &allowed).map_err(Failure::Invalid)?;
        let payload = serde_json::to_value(&after)?;
        let digest = sam_domain::sha256(&serde_json::to_vec(&after)?);
        tx.execute(
            "INSERT INTO sam_portfolios (only_row, revision, payload, sha256, updated_by) VALUES (true, $1, $2, $3, $4)
             ON CONFLICT (only_row) DO UPDATE SET revision = excluded.revision, payload = excluded.payload,
                 sha256 = excluded.sha256, updated_by = excluded.updated_by, updated_at = statement_timestamp()",
            &[&after.revision, &payload, &digest, &actor.id],
)
.await?;
        tx.commit().await?;
        Ok(json!({"saved": true, "revision": after.revision, "listing": after.visible(&actor.id, admin, &facts)}))
    }
}
