//! Global security profiles and user OBS assignments (ADMINISTRATION-001, -002) on SAM's own server.
//!
//! - An administration route is open to a SAM administrator (sam_admins) and to an account whose global
//!   profile is a superuser or holds the route's global privilege (`Account::global`, from
//!   `authz::route_global`). `authz::authorize_admin` asks `allows` here, so every handler keeps its check.
//! - A user's OBS assignment gives its project security profile on every project whose responsible manager
//!   is that OBS element or one below it. Those grants are written into sam_project_memberships with
//!   `granted_by_obs`, so every existing access query sees them; `sync` rewrites them after a change of the
//!   assignments, of the OBS, or of a project's responsible manager. An explicit grant always wins. An empty
//!   `granted_by_obs` marks a role the whole team has (team_access.rs); an OBS assignment wins over it.
use crate::{authz::authorize_admin, error::Failure, store::{Account, Store}};
use sam_domain::global_security::{Change, Settings, ancestors};
use sam_commands::lan::PreviewCommit;
use sam_domain::workspace::ProjectState;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::{IsolationLevel, Transaction};

pub(crate) const LOCK: i64 = 0x5341_4d50_4753_4331;

/// Serialize global-privilege checks with profile edits when publishing another operation.
pub(crate) async fn authorize_privilege(
    tx: &Transaction<'_>, actor: &Account, privilege: &'static str, lock: bool,
) -> Result<(), Failure> {
    if lock {
        tx.query_one("SELECT pg_advisory_xact_lock_shared($1)", &[&LOCK]).await?;
    }
    // A3: authorize_admin checks and locks the active service token or password session.
    match authorize_admin(tx, &Account { global: Some(privilege), ..actor.clone() }, lock).await {
        Err(Failure::AdminRequired) => {
            let label = sam_domain::global_security::GLOBAL_PRIVILEGES.iter()
.find(|(id, _)| *id == privilege).map_or(privilege, |(_, label)| *label);
            Err(Failure::GlobalPrivilegeRequired(label))
        }
        other => other,
    }
}

pub(crate) async fn load(tx: &Transaction<'_>, lock: bool) -> Result<Settings, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(&format!("SELECT revision, payload, sha256 FROM sam_global_security WHERE only_row{suffix}"), &[]).await? else {
        return Ok(Settings::default());
    };
    let (revision, payload, digest): (i64, Value, String) = (row.get(0), row.get(1), row.get(2));
    let saved: Settings = sam_domain::strict_json::parse(&serde_json::to_vec(&payload)?).map_err(Failure::Invalid)?;
    if saved.revision != revision || digest != sam_domain::sha256(&serde_json::to_vec(&saved)?) {
        return Err(Failure::Invariant("The saved global security settings failed their integrity check."));
    }
    saved.validate().map_err(Failure::Invalid)?;
    Ok(saved)
}

/// Whether the account's global profile opens the route it came in on.
pub(crate) async fn allows(tx: &Transaction<'_>, account: &Account, lock: bool) -> Result<bool, Failure> {
    if lock {
        tx.query_opt("SELECT 1 FROM sam_global_security WHERE only_row FOR SHARE", &[]).await?;
    }
    Ok(load(tx, false).await?.allows(&account.id, account.global))
}

/// The responsible manager each project names (its `project` key), from the head revisions.
pub(crate) async fn managers(tx: &Transaction<'_>) -> Result<BTreeMap<String, String>, Failure> {
    let rows = tx
.query(
            // What the list of projects keeps about a version (store/catalog.rs) says it; otherwise the project itself is read.
            "SELECT p.project_id, CASE WHEN kept.project_id IS NULL THEN r.state_payload END, kept.line->>'manager' FROM sam_projects p
             JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
             LEFT JOIN sam_project_listing kept ON (kept.project_id, kept.revision, kept.format) = (p.project_id, p.head_revision, $1)",
            &[&crate::store::LISTING_FORMAT],
)
.await?;
    let mut out = BTreeMap::new();
    for row in rows {
        let Some(payload) = row.get::<_, Option<&[u8]>>(1) else {
            if let Some(m) = row.get::<_, Option<String>>(2) { out.insert(row.get::<_, String>(0), m); }
            continue;
        };
        let state: Value = serde_json::from_slice(payload)?;
        if let Some(m) = state.pointer("/document/project_record/responsible_managers/project").and_then(Value::as_str) {
            out.insert(row.get::<_, String>(0), m.to_owned());
        }
    }
    Ok(out)
}

/// Rewrite the OBS-derived grants: of every project, or of `only` with the state just saved.
pub(crate) async fn sync(tx: &Transaction<'_>, only: Option<(&str, &ProjectState)>) -> Result<(), Failure> {
    let settings = load(tx, false).await?;
    let obs = crate::obs::load_directory(tx).await?;
    let projects: BTreeMap<String, String> = match only {
        Some((id, state)) => state
.document
.project_record
.as_ref()
.and_then(|r| r.responsible_managers.get("project").cloned())
.map(|m| BTreeMap::from([(id.to_owned(), m)]))
.unwrap_or_default(),
        None => managers(tx).await?,
    };
    match only {
        Some((id, _)) => tx.execute("DELETE FROM sam_project_memberships WHERE granted_by_obs <> '' AND project_id = $1", &[&id]).await?,
        None => tx.execute("DELETE FROM sam_project_memberships WHERE granted_by_obs <> ''", &[]).await?,
    };
    let accounts: BTreeSet<String> = settings.user_obs.iter().map(|u| u.account.clone()).collect();
    for (project, manager) in &projects {
        let chain = ancestors(&obs, manager);
        for account in &accounts {
            if let Some((element, profile)) = settings.obs_profile(account, &chain) {
                tx.execute(
                    "INSERT INTO sam_project_memberships (project_id, account_id, profile, granted_by_obs)
                     VALUES ($1, $2, $3, $4) ON CONFLICT (project_id, account_id) DO UPDATE
                         SET profile = excluded.profile, granted_by_obs = excluded.granted_by_obs
                         WHERE sam_project_memberships.granted_by_obs = ''",
                    &[project, account, &profile, &element],
)
.await?;
            }
        }
    }
    // Whoever is left without a role gets the team's, when the server shares its projects with the whole team.
    crate::team_access::project(tx, only.map(|(id, _)| id)).await
}

impl Store {
    pub(crate) async fn read_global_security(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let settings = load(&tx, false).await?;
        let accounts: Vec<String> = tx.query("SELECT account_id FROM sam_accounts a WHERE deleted_at IS NULL AND NOT EXISTS (SELECT 1 FROM sam_guests g WHERE g.account_id = a.account_id) ORDER BY account_id", &[]).await?.into_iter().map(|r| r.get(0)).collect();
        let project_profiles: Vec<String> =
            tx.query("SELECT profile_name FROM sam_security_profiles ORDER BY profile_name", &[]).await?.into_iter().map(|r| r.get(0)).collect();
        tx.commit().await?;
        Ok(json!({"settings": settings, "accounts": accounts, "project_profiles": project_profiles}))
    }

    pub(crate) async fn preview_global_security(&self, actor: &Account, change: &Change) -> Result<Value, Failure> {
        self.review_global_security(actor, change, None).await
    }

    pub(crate) async fn commit_global_security(&self, actor: &Account, approval: &PreviewCommit<Change>) -> Result<Value, Failure> {
        // Serializable: a cancellation for a read/write dependency runs the Commit again (store::serializable).
        crate::store::serializable(|| self.review_global_security(actor, &approval.request, Some(&approval.preview_sha256))).await
    }

    async fn review_global_security(&self, actor: &Account, change: &Change, approved: Option<&str>) -> Result<Value, Failure> {
        let commit = approved.is_some();
        let mut client = self.pool().get().await?;
        let tx = if commit {
            let tx = client.build_transaction().isolation_level(IsolationLevel::Serializable).start().await?;
            tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
            tx
        } else {
            client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?
        };
        // A3: authorize_admin checks and, on Commit, locks the active service token or password session.
        authorize_admin(&tx, actor, commit).await?;
        let before = load(&tx, commit).await?;
        // Only current accounts can receive global privileges (a deleted name is kept for history only).
        let accounts: BTreeSet<String> = tx.query("SELECT account_id FROM sam_accounts a WHERE deleted_at IS NULL AND NOT EXISTS (SELECT 1 FROM sam_guests g WHERE g.account_id = a.account_id)", &[]).await?.into_iter().map(|r| r.get(0)).collect();
        let profiles: BTreeSet<String> = tx.query("SELECT profile_name FROM sam_security_profiles", &[]).await?.into_iter().map(|r| r.get(0)).collect();
        let directory = crate::obs::load_directory(&tx).await?;
        let obs: BTreeSet<String> = directory.nodes.keys().cloned().collect();
        let after = before.apply(change, &accounts, &profiles, &obs).map_err(Failure::Invalid)?;
        for place in &change.add_user_obs { crate::seats::require_profile_fits(&tx, &place.account, &place.profile).await?; }
        let affected_projects = if before.user_obs != after.user_obs { Some(managers(&tx).await?) } else { None };
        let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(
            "global-security", &actor.id, change, &after, directory.revision, &affected_projects,
))?);
        match approved {
            None => return Ok(json!({"settings": after, "preview_sha256": preview_sha256})),
            Some(hash) if hash != preview_sha256 => return Err(Failure::PreviewMismatch),
            Some(_) => {}
        }
        save(&tx, &after, &actor.id).await?;
        sync(&tx, None).await?;
        let review = json!({"actor": actor.id, "revision": after.revision, "preview_sha256": preview_sha256});
        let request_digest = Sha256::digest(serde_json::to_vec(&(change, &actor.id))?);
        crate::store::migration::record_reviewed_receipt(&tx, "sam-global-security-review", &preview_sha256, &request_digest, &review).await?;
        tx.commit().await?;
        Ok(json!({"saved": true, "settings": after}))
    }
}

pub(crate) async fn save(tx: &Transaction<'_>, settings: &Settings, actor: &str) -> Result<(), Failure> {
    let payload = serde_json::to_value(settings)?;
    let digest = sam_domain::sha256(&serde_json::to_vec(settings)?);
    tx.execute(
        "INSERT INTO sam_global_security (only_row, revision, payload, sha256, updated_by) VALUES (true, $1, $2, $3, $4)
         ON CONFLICT (only_row) DO UPDATE SET revision = excluded.revision, payload = excluded.payload,
             sha256 = excluded.sha256, updated_by = excluded.updated_by, updated_at = statement_timestamp()",
        &[&settings.revision, &payload, &digest, &actor],
).await?;
    Ok(())
}

