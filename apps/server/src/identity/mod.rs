//! SAM identity (ADM-IDENTITY, SAM's own server): the consent notice and each account's acknowledgement of every
//! version (ADMINISTRATION-012), the account's stored personal information, the account change log
//! (ADMINISTRATION-001), and provisioning accounts from an LDIF file (ADMINISTRATION-018).
//!
//! None of this is the standard Users dialog or the standard LDAP: SAM accounts hold tokens, and no directory is contacted. The
//! LDIF text is read and planned in `ldif.rs` and `plan.rs` (pure); this file reads and writes the database.
//! Every administrator change goes through a Preview and a Commit that carries the expected revision and the
//! Preview's SHA-256, and takes the account lock of accounts.rs, so it cannot race an account Commit.
pub(crate) mod consent;
pub(crate) mod ldif;
pub(crate) mod plan;

use crate::{
    accounts::{ACCOUNT_LOCK, new_token},
    authz::{authorize_active, authorize_admin},
    error::Failure,
    store::{Account, Store},
};
use sam_commands::lan::PreviewCommit;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises Commits of the consent notice with each other.
const CONSENT_LOCK: i64 = 0x5341_4d43_4f4e_5345;
/// The most audit rows one read returns.
const AUDIT_PAGE: i64 = 500;

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

/// Appends one row to the account change log. Called inside the transaction that makes the change, with the
/// account lock held, so ids are consecutive.
pub(crate) async fn record_audit(
    tx: &Transaction<'_>, actor: &str, account_id: &str, action: &str, from_revision: i64, to_revision: i64, summary: &str,
) -> Result<(), Failure> {
    tx.execute(
        "INSERT INTO sam_account_audit (audit_id, actor, account_id, action, from_revision, to_revision, summary)
         VALUES ((SELECT coalesce(max(audit_id), 0) + 1 FROM sam_account_audit), $1, $2, $3, $4, $5, $6)",
        &[&actor, &account_id, &action, &from_revision, &to_revision, &summary],
).await?;
    Ok(())
}

fn digest<T: Serialize>(value: &T) -> Result<String, Failure> {
    Ok(sam_domain::sha256(&serde_json::to_vec(value)?))
}

// ---------------------------------------------------------------------------------------------------------------
// Consent notice
// ---------------------------------------------------------------------------------------------------------------

async fn latest_notice(tx: &Transaction<'_>) -> Result<consent::Notice, Failure> {
    let Some(row) = tx.query_opt("SELECT version, enabled, message FROM sam_consent_versions ORDER BY version DESC LIMIT 1", &[]).await? else {
        return Ok(consent::Notice::none());
    };
    Ok(consent::Notice { version: row.get(0), enabled: row.get(1), message: row.get(2) })
}

#[derive(Serialize)]
struct ConsentPreview {
    request: consent::Request,
    current_revision: i64,
    new_revision: i64,
    before: consent::Notice,
    after: consent::Notice,
    effects: Vec<String>,
}

async fn stage_consent(tx: &Transaction<'_>, actor: &Account, request: &consent::Request, lock: bool) -> Result<ConsentPreview, Failure> {
    if lock {
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&CONSENT_LOCK]).await?;
    }
    authorize_admin(tx, actor, lock).await?;
    let before = latest_notice(tx).await?;
    if request.expected_revision != before.version {
        return Err(invalid(format!("The consent notice is now at revision {}. Read it again before changing it.", before.version)));
    }
    let (after, effects) = consent::plan(&before, request).map_err(Failure::Invalid)?;
    Ok(ConsentPreview { request: request.clone(), current_revision: before.version, new_revision: after.version, before, after, effects })
}

impl Store {
    /// The consent notice in force and this account's acknowledgements (any enabled account).
    pub(crate) async fn consent_status(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let notice = latest_notice(&tx).await?;
        let acks = own_acknowledgements(&tx, &actor.id).await?;
        let acknowledged = acks.iter().any(|a| a["version"] == json!(notice.version));
        tx.commit().await?;
        Ok(json!({
            "notice": notice,
            "acknowledged": !notice.enabled || acknowledged,
            "acknowledgement_required": notice.enabled && !acknowledged,
            "acknowledgements": acks,
        }))
    }

    /// Records that this account read the named version. Only the version in force can be acknowledged.
    pub(crate) async fn acknowledge_consent(&self, actor: &Account, version: i64) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        crate::authz::authorize_active_for_write(&tx, actor).await?;
        let notice = latest_notice(&tx).await?;
        if !notice.enabled {
            return Err(invalid("No consent notice is in force, so there is nothing to acknowledge."));
        }
        if notice.version != version {
            return Err(invalid(format!("The consent notice in force is version {}, not version {version}. Read it again.", notice.version)));
        }
        tx.execute("INSERT INTO sam_consent_acks (account_id, version) VALUES ($1, $2) ON CONFLICT DO NOTHING", &[&actor.id, &version]).await?;
        let acks = own_acknowledgements(&tx, &actor.id).await?;
        tx.commit().await?;
        Ok(json!({ "acknowledged": true, "version": version, "acknowledgements": acks }))
    }

    /// Whether this account must acknowledge a notice before it goes on. Called for every route except the consent
    /// routes. A disabled account or a stale token is refused earlier, at the token lookup.
    pub(crate) async fn require_consent(&self, actor: &Account) -> Result<(), Failure> {
        let client = self.pool().get().await?;
        let row = client.query_opt(
            "SELECT v.version FROM sam_consent_versions v
             WHERE v.enabled AND v.version = (SELECT max(version) FROM sam_consent_versions)
               AND NOT EXISTS (SELECT 1 FROM sam_consent_acks a WHERE a.account_id = $1 AND a.version = v.version)",
            &[&actor.id],
).await?;
        match row {
            Some(row) => Err(Failure::ConsentRequired(row.get(0))),
            None => Ok(()),
        }
    }

    /// Administrator view: the notice, every version saved, and every acknowledgement (who, which version, when).
    pub(crate) async fn admin_consent(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let notice = latest_notice(&tx).await?;
        let versions: Vec<Value> = tx.query(
            "SELECT version, enabled, message, changed_by, to_char(changed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM sam_consent_versions ORDER BY version", &[]).await?
.iter().map(|r| json!({"version": r.get::<_, i64>(0), "enabled": r.get::<_, bool>(1), "message": r.get::<_, String>(2), "changed_by": r.get::<_, String>(3), "changed_at": r.get::<_, String>(4)})).collect();
        let acknowledgements: Vec<Value> = tx.query(
            "SELECT account_id, version, to_char(acknowledged_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM sam_consent_acks ORDER BY version, account_id COLLATE \"C\"", &[]).await?
.iter().map(|r| json!({"account_id": r.get::<_, String>(0), "version": r.get::<_, i64>(1), "acknowledged_at": r.get::<_, String>(2)})).collect();
        let waiting: Vec<String> = if notice.enabled {
            tx.query(
                "SELECT account_id FROM sam_accounts a WHERE NOT disabled
                   AND NOT EXISTS (SELECT 1 FROM sam_consent_acks k WHERE k.account_id = a.account_id AND k.version = $1)
                 ORDER BY account_id COLLATE \"C\"", &[&notice.version]).await?
.iter().map(|r| r.get(0)).collect()
        } else { Vec::new() };
        tx.commit().await?;
        Ok(json!({ "notice": notice, "versions": versions, "acknowledgements": acknowledgements, "not_yet_acknowledged": waiting }))
    }

    pub(crate) async fn preview_consent(&self, actor: &Account, request: &consent::Request) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let preview = stage_consent(&tx, actor, request, false).await?;
        tx.commit().await?;
        let mut value = serde_json::to_value(&preview)?;
        value["preview_sha256"] = Value::String(digest(&preview)?);
        Ok(value)
    }

    /// Writes nothing unless the caller is still an administrator, the notice is at the expected revision and the
    /// recomputed Preview equals the approved one.
    pub(crate) async fn commit_consent(&self, actor: &Account, commit: &PreviewCommit<consent::Request>) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let preview = stage_consent(&tx, actor, &commit.request, true).await?;
        if digest(&preview)? != commit.preview_sha256 { return Err(Failure::PreviewMismatch); }
        tx.execute(
            "INSERT INTO sam_consent_versions (version, enabled, message, changed_by) VALUES ($1, $2, $3, $4)",
            &[&preview.after.version, &preview.after.enabled, &preview.after.message, &actor.id],
).await?;
        tx.commit().await?;
        let mut value = serde_json::to_value(&preview)?;
        value["saved"] = Value::Bool(true);
        Ok(value)
    }

    /// The account's own stored personal information (any enabled account): what SAM holds about it and nothing
    /// about anyone else.
    pub(crate) async fn personal_info(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let id = actor.id.as_str();
        let row = tx.query_one(
            "SELECT a.revision, i.display_name, i.email, i.source, to_char(i.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
             FROM sam_accounts a LEFT JOIN sam_account_info i USING (account_id) WHERE a.account_id = $1", &[&id]).await?;
        let administrator = tx.query_opt("SELECT 1 FROM sam_admins WHERE account_id = $1", &[&id]).await?.is_some();
        let grants: Vec<Value> = tx.query("SELECT project_id, profile FROM sam_project_memberships WHERE account_id = $1 ORDER BY project_id COLLATE \"C\"", &[&id]).await?
.iter().map(|r| json!({"project_id": r.get::<_, String>(0), "profile": r.get::<_, String>(1)})).collect();
        let acks = own_acknowledgements(&tx, id).await?;
        // The change log lines that name this account (what was changed, by whom, when), not the other accounts'.
        let history: Vec<Value> = tx.query(
            "SELECT audit_id, to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), actor, action, summary FROM sam_account_audit
             WHERE account_id = $1 ORDER BY audit_id DESC LIMIT $2", &[&id, &AUDIT_PAGE]).await?
.iter().map(|r| json!({"audit_id": r.get::<_, i64>(0), "at": r.get::<_, String>(1), "actor": r.get::<_, String>(2), "action": r.get::<_, String>(3), "summary": r.get::<_, String>(4)})).collect();
        tx.commit().await?;
        Ok(json!({
            "account_id": id,
            "revision": row.get::<_, i64>(0),
            "display_name": row.get::<_, Option<String>>(1),
            "email": row.get::<_, Option<String>>(2),
            "source": row.get::<_, Option<String>>(3),
            "information_updated_at": row.get::<_, Option<String>>(4),
            "administrator": administrator,
            "project_roles": grants,
            "consent_acknowledgements": acks,
            "account_history": history,
            "token_note": "SAM keeps only a digest of your token, never the token itself.",
        }))
    }

    /// The account change log, newest first. `account` limits it to one account; `before` pages back from an id.
    pub(crate) async fn account_audit(&self, actor: &Account, account: Option<&str>, before: Option<i64>) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let before = before.unwrap_or(i64::MAX);
        let rows = tx.query(
            "SELECT audit_id, to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), actor, account_id, action, from_revision, to_revision, summary
             FROM sam_account_audit WHERE audit_id < $1 AND ($2::text IS NULL OR lower(account_id) = lower($2)) ORDER BY audit_id DESC LIMIT $3",
            &[&before, &account, &AUDIT_PAGE]).await?;
        tx.commit().await?;
        let entries: Vec<Value> = rows.iter().map(|r| json!({
            "audit_id": r.get::<_, i64>(0), "at": r.get::<_, String>(1), "actor": r.get::<_, String>(2), "account_id": r.get::<_, String>(3),
            "action": r.get::<_, String>(4), "from_revision": r.get::<_, i64>(5), "to_revision": r.get::<_, i64>(6), "summary": r.get::<_, String>(7),
        })).collect();
        let next = if entries.len() as i64 == AUDIT_PAGE { entries.last().map(|e| e["audit_id"].clone()) } else { None };
        Ok(json!({ "entries": entries, "next_before": next }))
    }
}

async fn own_acknowledgements(tx: &Transaction<'_>, account: &str) -> Result<Vec<Value>, Failure> {
    Ok(tx.query(
        "SELECT version, to_char(acknowledged_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM sam_consent_acks WHERE account_id = $1 ORDER BY version", &[&account]).await?
.iter().map(|r| json!({"version": r.get::<_, i64>(0), "acknowledged_at": r.get::<_, String>(1)})).collect())
}

// ---------------------------------------------------------------------------------------------------------------
// LDIF provisioning
// ---------------------------------------------------------------------------------------------------------------

#[derive(Serialize)]
struct LdifPreview<'a> {
    request: LdifRequestView<'a>,
    plan: plan::Plan,
    effects: Vec<String>,
}

/// The request without the LDIF text (the text is large and its plan is in the Preview).
#[derive(Serialize)]
struct LdifRequestView<'a> {
    ldif_sha256: String,
    mapping: &'a plan::Mapping,
    default_grant: &'a Option<plan::DefaultGrant>,
    missing: plan::Missing,
    selected: &'a Option<Vec<String>>,
}

async fn stage_ldif<'a>(tx: &Transaction<'_>, actor: &Account, request: &'a plan::LdifRequest, lock: bool) -> Result<LdifPreview<'a>, Failure> {
    if lock {
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&ACCOUNT_LOCK]).await?;
    }
    authorize_admin(tx, actor, lock).await?;
    for attr in [&request.mapping.account, &request.mapping.display_name, &request.mapping.email] {
        if attr.is_empty() || !attr.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(invalid("A field mapping names an LDIF attribute: letters, digits and dashes only."));
        }
    }
    if let Some(grant) = &request.default_grant {
        tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[&grant.project_id]).await?
.ok_or_else(|| invalid(format!("There is no project {} for the default profile.", grant.project_id)))?;
        tx.query_opt("SELECT 1 FROM sam_security_profiles WHERE profile_name = $1", &[&grant.profile]).await?
.ok_or_else(|| invalid(format!("There is no security profile {}. List the profiles first.", grant.profile)))?;
    }
    let (entries, unreadable) = ldif::parse(&request.ldif).map_err(Failure::Invalid)?;
    let existing: Vec<plan::Existing> = tx.query(
        "SELECT a.account_id, i.display_name, i.email, coalesce(i.source = 'ldif', false), a.disabled, a.deleted_at IS NOT NULL
         FROM sam_accounts a LEFT JOIN sam_account_info i USING (account_id) ORDER BY a.account_id COLLATE \"C\"", &[]).await?
.iter().map(|r| plan::Existing { account_id: r.get(0), display_name: r.get(1), email: r.get(2),
            from_ldif: r.get(3), disabled: r.get(4), deleted: r.get(5) }).collect();
    let selected: Option<BTreeSet<String>> = request.selected.as_ref().map(|names| names.iter().cloned().collect());
    let plan = plan::plan(&entries, &unreadable, &request.mapping, &existing, request.missing, selected.as_ref());
    if let Some(names) = &selected {
        let known: BTreeSet<String> = plan.adds.iter().map(|a| a.account_id.to_lowercase())
.chain(plan.updates.iter().map(|u| u.account_id.to_lowercase()))
.chain(plan.missing.iter().map(|m| m.account_id.to_lowercase())).collect();
        if let Some(stray) = names.iter().find(|n| !known.contains(&n.to_lowercase())) {
            return Err(invalid(format!("{stray} is not an add, update or missing account of this import, so it cannot be selected.")));
        }
    }
    // The last-administrator rule of accounts.rs, for the whole set: the import may not leave no usable administrator.
    let disabling: Vec<&str> = plan.missing.iter().filter(|m| m.will_disable).map(|m| m.account_id.as_str()).collect();
    if !disabling.is_empty() {
        let (usable, usable_left): (i64, i64) = {
            let row = tx.query_one(
                "SELECT count(*), count(*) FILTER (WHERE NOT (a.account_id = ANY($1)))
                 FROM sam_admins ad JOIN sam_accounts a ON a.account_id = ad.account_id
                 WHERE NOT a.disabled AND (a.token_digest IS NOT NULL OR a.password_hash IS NOT NULL)",
                &[&disabling]).await?;
            (row.get(0), row.get(1))
        };
        if usable > 0 && usable_left == 0 {
            return Err(invalid("This import would disable every usable administrator. Deselect an administrator account, or make another account an administrator first."));
        }
    }
    let mut effects = Vec::new();
    for a in plan.adds.iter().filter(|a| a.selected) {
        effects.push(format!("Creates account {} at revision 1 with a new token shown once at Commit{}.", a.account_id,
            request.default_grant.as_ref().map_or(String::new(), |g| format!(", and the profile {} on project {}", g.profile, g.project_id))));
    }
    for u in plan.updates.iter().filter(|u| u.selected) {
        effects.push(format!("Updates the stored name and e-mail of account {} and records it as provisioned by LDIF.", u.account_id));
    }
    for g in plan.missing.iter().filter(|g| g.will_disable) {
        effects.push(format!("Disables account {} and ends its password sessions. An earlier import made the account and this list no longer holds it.", g.account_id));
    }
    let request_view = LdifRequestView {
        ldif_sha256: sam_domain::sha256(request.ldif.as_bytes()),
        mapping: &request.mapping, default_grant: &request.default_grant, missing: request.missing, selected: &request.selected,
    };
    Ok(LdifPreview { request: request_view, plan, effects })
}

impl Store {
    /// Shows what an LDIF import would do: the groups of the plan, the selection and the effects. Writes nothing.
    pub(crate) async fn preview_ldif(&self, actor: &Account, request: &plan::LdifRequest) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let preview = stage_ldif(&tx, actor, request, false).await?;
        tx.commit().await?;
        let mut value = serde_json::to_value(&preview)?;
        value["preview_sha256"] = Value::String(digest(&preview)?);
        Ok(value)
    }

    /// Applies the selected adds, updates and disables in one transaction. Writes nothing unless the recomputed
    /// Preview equals the approved one. New tokens are returned once.
    pub(crate) async fn commit_ldif(&self, actor: &Account, commit: &PreviewCommit<plan::LdifRequest>) -> Result<Value, Failure> {
        let request = &commit.request;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let preview = stage_ldif(&tx, actor, request, true).await?;
        if digest(&preview)? != commit.preview_sha256 { return Err(Failure::PreviewMismatch); }
        let actor_id = actor.id.as_str();
        let mut tokens = Vec::new();
        for add in preview.plan.adds.iter().filter(|a| a.selected) {
            let id = add.account_id.as_str();
            let (token, token_digest) = new_token(&tx).await?;
            // A new account has an editor seat: refuse it when the editor limit is full.
            crate::seats::require_room(&tx, id).await?;
            tx.execute("INSERT INTO sam_accounts (account_id, token_digest) VALUES ($1, $2)", &[&id, &token_digest.as_slice()]).await?;
            tx.execute("INSERT INTO sam_account_info (account_id, display_name, email, source) VALUES ($1, $2, $3, 'ldif')",
                &[&id, &add.fields.display_name, &add.fields.email]).await?;
            if let Some(grant) = &request.default_grant {
                tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1 FOR SHARE", &[&grant.project_id]).await?
.ok_or_else(|| invalid(format!("There is no project {}.", grant.project_id)))?;
                tx.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, $3)", &[&grant.project_id, &id, &grant.profile]).await?;
            }
            crate::team_access::account(&tx, id).await?;
            record_audit(&tx, actor_id, id, "ldif-add", 0, 1, &format!("Created from the LDIF entry {}.", add.dn)).await?;
            tokens.push(json!({"account_id": id, "token": token}));
        }
        for update in preview.plan.updates.iter().filter(|u| u.selected) {
            let id = update.account_id.as_str();
            tx.execute(
                "INSERT INTO sam_account_info (account_id, display_name, email, source) VALUES ($1, $2, $3, 'ldif')
                 ON CONFLICT (account_id) DO UPDATE SET display_name = $2, email = $3, source = 'ldif', updated_at = statement_timestamp()",
                &[&id, &update.after.display_name, &update.after.email]).await?;
            let revision: i64 = tx.query_one("UPDATE sam_accounts SET revision = revision + 1 WHERE account_id = $1 RETURNING revision", &[&id]).await?.get(0);
            record_audit(&tx, actor_id, id, "ldif-update", revision - 1, revision, &format!("Name and e-mail set from the LDIF entry {}.", update.dn)).await?;
        }
        for gone in preview.plan.missing.iter().filter(|g| g.will_disable) {
            let id = gone.account_id.as_str();
            let revision: i64 = tx.query_one("UPDATE sam_accounts SET disabled = true, revision = revision + 1 WHERE account_id = $1 RETURNING revision", &[&id]).await?.get(0);
            crate::passwords::revoke_sessions(&tx, id).await?;
            record_audit(&tx, actor_id, id, "ldif-disable", revision - 1, revision, "Disabled: an earlier LDIF import made the account and this list no longer holds it.").await?;
        }
        tx.commit().await?;
        let mut value = serde_json::to_value(&preview)?;
        value["saved"] = Value::Bool(true);
        value["new_tokens"] = Value::Array(tokens);
        value["token_notice"] = Value::String("Each new token is shown once and is not stored. Keep them now.".into());
        Ok(value)
    }
}
