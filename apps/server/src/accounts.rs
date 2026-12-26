//! SAM account lifecycle (SAM-only; this is not the standard Admin > Users and is not the standard security profiles).
//!
//! A server administrator creates an account, disables and re-enables it, rotates or revokes its token,
//! grants, changes and removes its project roles (viewer or editor) and makes or removes administrators.
//! Every change goes through a Preview and a Commit that carries the account's expected revision and
//! the Preview's SHA-256. A new token is made by the server, returned once in the Commit answer and
//! stored only as a SHA-256 digest. Every request is checked against the database, so a disabled
//! account, a revoked token or a replaced token is refused on the next request, also on a connection
//! that is already open.
use crate::{error::Failure, seats, store::{Account, Store, builtin_profile_for_role, token_digest}};
use sam_commands::lan::PreviewCommit;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio_postgres::{IsolationLevel, Transaction};

mod deletion;

/// Serialises Commits of this module so the last-administrator guard cannot be raced by two Commits.
pub(crate) const ACCOUNT_LOCK: i64 = 0x5341_4d41_4343_5431;
pub(crate) const MAX_NAME_CHARS: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AccountRequest {
    pub(crate) action: String,
    pub(crate) account_id: String,
    pub(crate) expected_revision: i64,
    /// Opaque reference to a password hash staged on this server for this review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) credential_ref: Option<String>,
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    /// The older request field: viewer or editor, meaning the built-in profile of that name. Give this or `profile`, not both.
    #[serde(default)]
    pub(crate) role: Option<String>,
    /// The name of a security profile (grant and change-role).
    #[serde(default)]
    pub(crate) profile: Option<String>,
    /// The resource IDs a grant is limited to (set-resource-roots); absent or empty means every resource.
    #[serde(default)]
    pub(crate) resource_roots: Option<Vec<String>>,
    /// The seat, editor or viewer: given for set-seat, and optionally for create (the default is editor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) seat: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Grant {
    project_id: String,
    profile: String,
    /// The older two-value role name, present only for the built-in profiles Viewer and Editor.
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    /// The resources the grant is limited to (ADMINISTRATION-002 part 2); absent means every resource.
    #[serde(skip_serializing_if = "Option::is_none")]
    resource_roots: Option<Vec<String>>,
    /// The role is the whole team's, not given to this account on purpose (team_access.rs); present only when true.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    team: bool,
}

/// The canonical resource access list of a set-resource-roots request: sorted, `None` when it names no resource.
fn canonical_roots(request: &AccountRequest) -> Result<Option<Vec<String>>, Failure> {
    let Some(ids) = request.resource_roots.as_deref().filter(|ids| !ids.is_empty()) else { return Ok(None) };
    sam_domain::privileges::validate_roots(ids).map_err(invalid)?;
    let mut ids = ids.to_vec();
    ids.sort();
    Ok(Some(ids))
}

fn legacy_role(profile: &str) -> Option<&'static str> {
    match profile { "Viewer" => Some("viewer"), "Editor" => Some("editor"), _ => None }
}

fn grant_of(project_id: String, profile: String) -> Grant {
    Grant { role: legacy_role(&profile), project_id, profile, resource_roots: None, team: false }
}

/// The profile a grant request names: `profile` as written, or `role` as the built-in profile of that name.
fn requested_profile(request: &AccountRequest) -> Result<Option<String>, Failure> {
    match (request.role.as_deref(), request.profile.as_deref()) {
        (None, None) => Ok(None),
        (Some(_), Some(_)) => Err(invalid("Give a role (viewer or editor) or a profile name, not both.")),
        (Some(role), None) => builtin_profile_for_role(role).map(|name| Some(name.to_string()))
.ok_or_else(|| invalid("The project role must be viewer or editor. To give another security profile, name it with profile.")),
        (None, Some(profile)) if profile.is_empty() || profile.trim() != profile => Err(invalid("Give the profile name with no surrounding spaces.")),
        (None, Some(profile)) => Ok(Some(profile.to_string())),
    }
}

async fn require_profile(tx: &Transaction<'_>, name: &str, lock: bool) -> Result<(), Failure> {
    let sql = if lock { "SELECT 1 FROM sam_security_profiles WHERE profile_name = $1 FOR SHARE" } else { "SELECT 1 FROM sam_security_profiles WHERE profile_name = $1" };
    tx.query_opt(sql, &[&name]).await?.map(|_| ()).ok_or_else(|| invalid(format!("There is no security profile {name}. List the profiles first.")))
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct AccountView {
    account_id: String,
    disabled: bool,
    deleted: bool,
    has_token: bool,
    has_password: bool,
    administrator: bool,
    /// editor or viewer (an account that was never given a seat is an editor).
    seat: String,
    revision: i64,
    grants: Vec<Grant>,
}

#[derive(Serialize)]
pub(crate) struct AccountPreview {
    request: AccountRequest,
    current_revision: i64,
    new_revision: i64,
    before: Option<AccountView>,
    after: AccountView,
    effects: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    removed_access: Option<deletion::Access>,
}

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }
/// "an" before a seat name that starts with a vowel ("an editor"), "a" before the rest ("a viewer").
fn seat_article(seat: &str) -> &'static str {
    if seat.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" }
}

/// The rule for a new account name: 1 to 64 characters, letters, digits, dot, dash, underscore or at sign,
/// starting with a letter or digit. Names are unique ignoring letter case.
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_NAME_CHARS
        && name.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'@'))
}

fn validate(request: &AccountRequest) -> Result<(), Failure> {
    let project = request.project_id.as_deref();
    let chosen = requested_profile(request)?;
    let role = chosen.as_deref();
    match (request.action.as_str(), project, role) {
        ("create", None, None) => {
            if !valid_name(&request.account_id) {
                return Err(invalid("An account name is 1 to 64 letters, digits, dot, dash, underscore or at sign and starts with a letter or digit."));
            }
        }
        ("disable" | "enable" | "rotate-token" | "revoke-token" | "set-password" | "change-password"
         | "revoke-password" | "revoke-sessions" | "make-admin" | "remove-admin" | "set-seat" | "delete", None, None) => {}
        ("grant" | "change-role", Some(project), Some(role)) => {
            if project.is_empty() { return Err(invalid("Give the project ID.")); }
            let _ = role;
        }
        ("remove-grant", Some(project), None) => {
            if project.is_empty() { return Err(invalid("Give the project ID.")); }
        }
        ("set-resource-roots", Some(project), None) => {
            if project.is_empty() { return Err(invalid("Give the project ID.")); }
            canonical_roots(request)?;
        }
        ("set-resource-roots", _, _) => return Err(invalid("Setting resource access takes a project ID and a list of resource IDs (an empty list means every resource), and no role or profile.")),
        ("grant" | "change-role", _, _) => return Err(invalid("A grant and a role change take a project ID and a role (viewer or editor) or a profile name.")),
        ("remove-grant", _, _) => return Err(invalid("Removing a project role takes a project ID and no role.")),
        ("create" | "disable" | "enable" | "rotate-token" | "revoke-token" | "set-password" | "change-password"
         | "revoke-password" | "revoke-sessions" | "make-admin" | "remove-admin" | "set-seat" | "delete", _, _) => {
            return Err(invalid("This action takes an account ID only: leave out the project ID and the role."));
        }
        _ => return Err(invalid(format!("Unknown SAM account action {:?}. Nothing was saved.", request.action))),
    }
    match (request.action.as_str(), request.seat.as_deref()) {
        ("create", None) => {}
        ("create" | "set-seat", Some(seat)) if seats::valid_seat(seat) => {}
        ("create" | "set-seat", _) => return Err(invalid("The seat is editor or viewer.")),
        (_, Some(_)) => return Err(invalid("A seat belongs to the actions create and set-seat only.")),
        (_, None) => {}
    }
    if request.action == "set-seat" && request.seat.is_none() { return Err(invalid("Give the seat: editor or viewer.")); }
    if request.resource_roots.is_some() && request.action != "set-resource-roots" {
        return Err(invalid("A resource access list belongs to the action set-resource-roots only."));
    }
    if request.account_id.is_empty() || request.account_id.trim() != request.account_id {
        return Err(invalid("Give the account ID with no surrounding spaces."));
    }
    match (request.action.as_str(), request.credential_ref.as_deref()) {
        ("create" | "set-password" | "change-password", Some(reference)) if token_digest(reference).is_some() => {}
        ("set-password" | "change-password", None) => return Err(invalid("Preview the password first.")),
        (_, Some(_)) => return Err(invalid("This request does not have a valid password review reference.")),
        (_, None) => {}
    }
    Ok(())
}

use crate::authz::authorize_admin as require_admin;

async fn view(tx: &Transaction<'_>, id: &str, lock: bool, lock_grants: bool) -> Result<Option<AccountView>, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(&format!(
        "SELECT account_id, disabled, token_digest IS NOT NULL, revision, password_hash IS NOT NULL,
                deleted_at IS NOT NULL
         FROM sam_accounts WHERE account_id = $1{suffix}"), &[&id]).await? else { return Ok(None) };
    let administrator = tx.query_opt("SELECT 1 FROM sam_admins WHERE account_id = $1", &[&id]).await?.is_some();
    let seat = seats::seat_of(tx, id).await?;
    let grant_suffix = if lock_grants { " FOR UPDATE" } else { "" };
    let grants = tx.query(&format!("SELECT project_id, profile, resource_roots, granted_by_obs = '' FROM sam_project_memberships
        WHERE account_id = $1 ORDER BY project_id COLLATE \"C\"{grant_suffix}"), &[&id]).await?
.iter().map(|r| Grant { resource_roots: r.get(2), team: r.get::<_, Option<bool>>(3) == Some(true), ..grant_of(r.get(0), r.get(1)) }).collect();
    Ok(Some(AccountView {
        account_id: row.get(0), disabled: row.get(1), has_token: row.get(2),
        administrator, seat, revision: row.get(3), has_password: row.get(4), deleted: row.get(5), grants,
    }))
}

/// Usable administrators other than `except`: enabled, with a token or password.
async fn other_usable_admins(tx: &Transaction<'_>, except: &str) -> Result<i64, Failure> {
    Ok(tx.query_one(
        "SELECT count(*) FROM sam_admins ad JOIN sam_accounts a ON a.account_id = ad.account_id
         WHERE NOT a.disabled AND (a.token_digest IS NOT NULL OR a.password_hash IS NOT NULL)
         AND a.account_id <> $1", &[&except]).await?.get(0))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccountScope { Administration, OwnPassword }

async fn stage(tx: &Transaction<'_>, actor: &Account, request: &AccountRequest, lock: bool, scope: AccountScope) -> Result<AccountPreview, Failure> {
    let action = request.action.as_str();
    if lock {
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&ACCOUNT_LOCK]).await?;
        if action == "delete" {
            // Take this before either account row lock, in the order used by global security saves.
            tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::global_security::LOCK]).await?;
        }
    }
    match scope {
        AccountScope::Administration if request.action != "change-password" => require_admin(tx, actor, lock).await?,
        AccountScope::OwnPassword if request.action == "change-password" && request.account_id == actor.id => {
            if lock { crate::authz::authorize_active_for_write(tx, actor).await?; }
            else { crate::authz::authorize_active(tx, actor).await?; }
        }
        _ => return Err(Failure::AdminRequired),
    }
    validate(request)?;
    let id = request.account_id.as_str();
    let before = view(tx, id, lock, lock && action == "delete").await?;
    if scope == AccountScope::Administration && let Some(guest) = crate::sharing::guest_of(tx, id).await? {
        let fine = guest == crate::sharing::Guest::Person && matches!(action, "delete" | "disable" | "enable" | "revoke-sessions");
        if !fine {
            return Err(invalid(format!("{id} is a guest, who has only the projects shared with them. Change that in the project's Share window, or invite the person to the team.")));
        }
    }
    let mut administrator_target = false;
    if scope == AccountScope::Administration && matches!(action,
        "make-admin" | "remove-admin" | "disable" | "enable" | "rotate-token" | "revoke-token"
        | "set-password" | "revoke-password" | "revoke-sessions" | "delete")
    {
        // A delegated user manager may administer ordinary accounts but cannot take over
        // an administrator's account or promote a new administrator.
        if lock {
            tx.query_opt("SELECT 1 FROM sam_global_security WHERE only_row FOR SHARE", &[]).await?;
        }
        administrator_target = before.as_ref().is_some_and(|account| account.administrator)
            || crate::global_security::load(tx, false).await?.allows(id, None);
        if administrator_target || action == "make-admin" {
            let mut administrator = actor.clone();
            administrator.global = None;
            require_admin(tx, &administrator, lock).await?;
        }
    }
    let mut effects = Vec::new();
    let mut removed_access = None;
    let after = if action == "create" {
        if before.as_ref().is_some_and(|account| account.deleted) {
            return Err(invalid("The deleted SAM account name is reserved for history."));
        }
        if before.is_some() { return Err(invalid("An account with this name already exists.")); }
        let same_ignoring_case = tx.query_opt("SELECT 1 FROM sam_accounts WHERE lower(account_id) = lower($1)", &[&id]).await?.is_some();
        if same_ignoring_case { return Err(invalid("An account with this name, ignoring letter case, already exists.")); }
        if request.expected_revision != 0 { return Err(invalid("A new account expects revision 0.")); }
        let has_password = request.credential_ref.is_some();
        let credential = if has_password { "a SAM password" } else { "a new token that is shown once when you commit" };
        let seat = request.seat.clone().unwrap_or_else(|| seats::EDITOR.to_string());
        if seat == seats::EDITOR { seats::require_room(tx, id).await?; }
        effects.push(format!("Creates account {id} at revision 1, enabled, with {} {seat} seat, {} and {credential}.", seat_article(&seat),
            if crate::team_access::on() { "the team's role on every project" } else { "no project roles" }));
        AccountView { account_id: id.into(), disabled: false, deleted: false, has_token: !has_password, has_password,
            administrator: false, seat, revision: 1, grants: Vec::new() }
    } else {
        let Some(current) = before.clone() else { return Err(invalid(format!("There is no account {id}."))) };
        if request.expected_revision != current.revision { return Err(Failure::AccountConflict(current.revision)); }
        if current.deleted { return Err(invalid("The deleted SAM account name is reserved for history.")); }
        let mut after = current.clone();
        after.revision += 1;
        let loses_use = match action {
            "disable" | "remove-admin" => true,
            "revoke-token" => !current.has_password,
            "revoke-password" => !current.has_token,
            _ => false,
        };
        let usable_admin = current.administrator && !current.disabled && (current.has_token || current.has_password);
        if ((loses_use && usable_admin) || (action == "delete" && administrator_target))
            && other_usable_admins(tx, id).await? == 0
        {
            return Err(invalid("This is the last usable administrator. Enable another administrator with a token or password first."));
        }
        match action {
            "delete" => {
                let access = deletion::stage(tx, id, &actor.id, lock).await?;
                access.describe(id, &current, &mut effects);
                removed_access = Some(access);
                after.disabled = true;
                after.deleted = true;
                after.has_token = false;
                after.has_password = false;
                after.administrator = false;
                after.grants.clear();
            }
            "disable" => {
                if current.disabled { return Err(invalid(format!("Account {id} is already disabled."))); }
                after.disabled = true;
                effects.push(format!("Disables account {id}, ends its password sessions and blocks sign-in. Its project roles and credentials are kept."));
            }
            "enable" => {
                if !current.disabled { return Err(invalid(format!("Account {id} is not disabled."))); }
                if current.seat == seats::EDITOR { seats::require_room(tx, id).await?; }
                after.disabled = false;
                effects.push(if current.has_token || current.has_password {
                    format!("Enables account {id}. Its existing credentials can be used to sign in.")
                } else {
                    format!("Enables account {id}. It has no token, so rotate its token before it can sign in.")
                });
            }
            "rotate-token" => {
                after.has_token = true;
                effects.push(format!("Replaces the token of account {id} with a new one that is shown once when you commit. The old token is refused from the next request on."));
                if current.disabled { effects.push(format!("Account {id} stays disabled until you enable it.")); }
            }
            "revoke-token" => {
                if !current.has_token { return Err(invalid(format!("Account {id} has no token to revoke."))); }
                after.has_token = false;
                effects.push(format!("Revokes the token of account {id}: it is refused from the next request on, and the account has no token until you rotate one."));
            }
            "set-password" | "change-password" => {
                if action == "change-password" && !current.has_password { return Err(Failure::InvalidPassword); }
                after.has_password = true;
                let operation = if current.has_password { "Replaces the password" } else { "Sets the initial password" };
                if action == "change-password" {
                    effects.push(format!("{operation} for {id}. The sign-in that makes this change stays open; every other password session of the account ends."));
                } else {
                    effects.push(format!("{operation} for {id} and ends all its password sessions."));
                }
            }
            "revoke-password" => {
                if !current.has_password { return Err(invalid("This account has no password to revoke.")); }
                after.has_password = false;
                effects.push(format!("Revokes password sign-in for {id} and ends all its password sessions."));
            }
            "revoke-sessions" => {
                effects.push(format!("Ends all password sessions for {id}. The account can sign in again."));
            }
            "grant" | "change-role" | "remove-grant" => {
                let project = request.project_id.as_deref().unwrap_or_default();
                let grant = current.grants.iter().find(|g| g.project_id == project);
                let (held, team) = (grant.map(|g| g.profile.clone()), grant.is_some_and(|g| g.team));
                let project_exists = tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[&project]).await?.is_some();
                match (action, held.as_deref()) {
                    ("grant", Some(role)) => return Err(invalid(format!("Account {id} already has the profile {role} on project {project}. Use change-role."))),
                    ("grant", None) => {
                        if !project_exists { return Err(invalid(format!("There is no project {project}."))); }
                        let role = requested_profile(request)?.unwrap_or_default();
                        require_profile(tx, &role, lock).await?;
                        seats::require_profile_fits(tx, id, &role).await?;
                        effects.push(format!("Gives account {id} the profile {role} on project {project}, with its privileges as the profile holds them at Commit."));
                        after.grants.push(grant_of(project.into(), role));
                        after.grants.sort_by(|a, b| a.project_id.as_bytes().cmp(b.project_id.as_bytes()));
                    }
                    ("change-role", None) | ("remove-grant", None) => return Err(invalid(format!("Account {id} has no grant on project {project}."))),
                    ("change-role", Some(old)) => {
                        let role = requested_profile(request)?.unwrap_or_default();
                        if old == role { return Err(invalid(format!("Account {id} already has the profile {role} on project {project}."))); }
                        require_profile(tx, &role, lock).await?;
                        seats::require_profile_fits(tx, id, &role).await?;
                        effects.push(format!("Changes the profile of account {id} on project {project} from {old} to {role}."));
                        for grant in after.grants.iter_mut().filter(|g| g.project_id == project) {
                            *grant = Grant { resource_roots: grant.resource_roots.take(), ..grant_of(project.into(), role.clone()) };
                        }
                    }
                    _ if team && !crate::team_access::on() => return Err(invalid(format!("Administrators can open every project on this server, so account {id} keeps this one. Give the account another role on it, or take away its administrator right."))),
                    _ if team => return Err(invalid(format!("The whole team can open every project, so account {id} keeps this one. Give the account another role on it, or turn off team access."))),
                    _ if crate::team_access::covers(after.administrator) => {
                        effects.push(format!("Removes the profile {} of account {id} on project {project}. The account has its role on every project again.", held.unwrap_or_default()));
                        after.grants.retain(|g| g.project_id != project);
                    }
                    _ => {
                        effects.push(format!("Removes the profile {} of account {id} on project {project}. The account can no longer open it.", held.unwrap_or_default()));
                        after.grants.retain(|g| g.project_id != project);
                    }
                }
            }
            "set-resource-roots" => {
                let project = request.project_id.as_deref().unwrap_or_default();
                let roots = canonical_roots(request)?;
                let Some(grant) = after.grants.iter_mut().find(|g| g.project_id == project) else {
                    return Err(invalid(format!("Account {id} has no grant on project {project}.")));
                };
                if grant.resource_roots == roots {
                    return Err(invalid(format!("Account {id} already has this resource access on project {project}.")));
                }
                effects.push(match &roots {
                    Some(list) => format!("Limits account {id} on project {project} to the resources {} (a request that names another resource is refused, and the project answers show no other resource).", list.join(", ")),
                    None => format!("Gives account {id} access to every resource of project {project}."),
                });
                grant.resource_roots = roots;
                grant.team = false;
            }
            "make-admin" => {
                if current.administrator { return Err(invalid(format!("Account {id} is already an administrator."))); }
                seats::require_admin_allowed(tx, id).await?;
                after.administrator = true;
                effects.push(format!("Makes account {id} a SAM administrator."));
            }
            "set-seat" => {
                let seat = request.seat.clone().unwrap_or_default();
                if current.seat == seat { return Err(invalid(if seat == seats::VIEWER { format!("Account {id} already has a viewer seat.") } else { format!("Account {id} already has an editor seat.") })); }
                if seat == seats::EDITOR {
                    if !current.disabled { seats::require_room(tx, id).await?; }
                    effects.push(format!("Gives account {id} an editor seat, so it can be given write rights."));
                } else {
                    seats::require_can_become_viewer(tx, id).await?;
                    effects.push(format!("Gives account {id} a viewer seat: it can be given read-only profiles only and cannot be an administrator."));
                }
                after.seat = seat;
            }
            "remove-admin" => {
                if !current.administrator { return Err(invalid(format!("Account {id} is not an administrator."))); }
                after.administrator = false;
                effects.push(format!("Removes the administrator role from account {id}."));
            }
            _ => return Err(Failure::Invariant("Unknown validated account action.")),
        }
        after
    };
    Ok(AccountPreview { request: request.clone(), current_revision: before.as_ref().map_or(0, |b| b.revision), new_revision: after.revision, before, after, effects, removed_access })
}

fn preview_digest(preview: &AccountPreview) -> Result<String, Failure> {
    let mut bytes = serde_json::to_vec(preview)?;
    if let Some(access) = &preview.removed_access {
        bytes.extend_from_slice(&access.session_fingerprint);
    }
    Ok(sam_domain::sha256(&bytes))
}

pub(crate) async fn new_token(tx: &Transaction<'_>) -> Result<(String, [u8; 32]), Failure> {
    // PostgreSQL's strong random generator: two version-4 UUIDs, hashed to a 64-character lowercase hex token.
    let seed: String = tx.query_one("SELECT gen_random_uuid()::text || gen_random_uuid()::text", &[]).await?.get(0);
    let token: String = Sha256::digest(seed.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
    let digest = token_digest(&token).ok_or(Failure::Invariant("A generated token was not canonical."))?;
    Ok((token, digest))
}

impl Store {
    pub(crate) async fn list_accounts(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        require_admin(&tx, actor, false).await?;
        // A deleted account keeps its name for history only and is not listed (A3 account deletion).
        let identities = tx.query(
            "SELECT a.account_id, i.display_name, g.kind = 'person' FROM sam_accounts a LEFT JOIN sam_account_info i USING (account_id)
             LEFT JOIN sam_guests g USING (account_id)
             WHERE a.deleted_at IS NULL AND g.kind IS DISTINCT FROM 'link' ORDER BY a.account_id COLLATE \"C\"", &[],
).await?;
        let global = crate::global_security::load(&tx, false).await?;
        let mut views = Vec::with_capacity(identities.len());
        for identity in &identities {
            let id: &str = identity.get(0);
            let Some(view) = view(&tx, id, false, false).await? else { continue; };
            let mut fields = vec![sam_commands::baseline_fields::user_row(
                id,
                identity.get(1),
                global.accounts.get(id).map(String::as_str)
.unwrap_or(sam_domain::global_security::NO_GLOBAL_PRIVILEGES),
)];
            fields.extend(view.grants.iter().map(|grant| {
                sam_commands::baseline_fields::project_security_profile_row(&grant.project_id, &grant.profile)
            }));
            let mut value = serde_json::to_value(view)?;
            value["detail_fields"] = serde_json::to_value(fields)?;
            if identity.get::<_, Option<bool>>(2) == Some(true) { value["guest"] = Value::Bool(true); }
            views.push(value);
        }
        tx.commit().await?;
        Ok(Value::Array(views))
    }

    /// The editor count against SAM_MAX_EDITORS, for an administrator.
    pub(crate) async fn seat_summary(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        require_admin(&tx, actor, false).await?;
        let summary = seats::summary(&tx).await?;
        tx.commit().await?;
        Ok(summary)
    }

    pub(crate) async fn preview_account(&self, actor: &Account, request: &AccountRequest) -> Result<Value, Failure> {
        if request.credential_ref.is_some() { return Err(Failure::PreviewMismatch); }
        self.preview_account_in(actor, request, AccountScope::Administration).await
    }

    async fn preview_account_in(&self, actor: &Account, request: &AccountRequest, scope: AccountScope) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let preview = stage(&tx, actor, request, false, scope).await?;
        tx.commit().await?;
        let digest = preview_digest(&preview)?;
        let mut value = serde_json::to_value(&preview)?;
        value["preview_sha256"] = Value::String(digest);
        Ok(value)
    }

    pub(crate) async fn preview_password(
        &self, actor: &Account, mut request: AccountRequest, password: String, scope: AccountScope,
) -> Result<Value, Failure> {
        let allowed = match scope {
            AccountScope::Administration => matches!(request.action.as_str(), "create" | "set-password"),
            AccountScope::OwnPassword => request.action == "change-password",
        };
        if !allowed || request.credential_ref.is_some() { return Err(invalid("Select an account password action.")); }
        if !crate::passwords::valid_username(&request.account_id) {
            return Err(invalid("Password sign-in requires an account name of at most 1024 UTF-8 bytes."));
        }
        let reference = crate::passwords::opaque_id()?;
        request.credential_ref = Some(reference.clone());
        let preview = self.preview_account_in(actor, &request, scope).await?;
        let hash = self.passwords.prepare(password).await?;
        let sha = preview["preview_sha256"].as_str().ok_or(Failure::Invariant("An account preview digest is missing."))?;
        self.passwords.stage(reference, actor, sha.to_owned(), hash)?;
        Ok(preview)
    }

    pub(crate) async fn preview_own_password(&self, actor: &Account, current_password: String, password: String) -> Result<Value, Failure> {
        let revision = self.verify_current_password(actor, current_password).await?;
        let request = AccountRequest { action: "change-password".into(), account_id: actor.id.clone(), expected_revision: revision,
            credential_ref: None, project_id: None, role: None, profile: None, resource_roots: None, seat: None };
        self.preview_password(actor, request, password, AccountScope::OwnPassword).await
    }

    /// Writes nothing unless the administrator is still an administrator, the account is at the expected
    /// revision and the recomputed Preview equals the approved one.
    pub(crate) async fn commit_account(&self, actor: &Account, commit: &PreviewCommit<AccountRequest>) -> Result<Value, Failure> {
        self.commit_account_in(actor, commit, AccountScope::Administration).await
    }

    pub(crate) async fn commit_account_in(&self, actor: &Account, commit: &PreviewCommit<AccountRequest>, scope: AccountScope) -> Result<Value, Failure> {
        let request = &commit.request;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let preview = stage(&tx, actor, request, true, scope).await?;
        if preview_digest(&preview)? != commit.preview_sha256 { return Err(Failure::PreviewMismatch); }
        let password = request.credential_ref.as_deref()
.map(|reference| self.passwords.reviewed(reference, actor, &commit.preview_sha256)).transpose()?;
        let id = request.account_id.as_str();
        let mut token = None;
        match request.action.as_str() {
            "delete" => deletion::commit(&tx, id, &actor.id).await?,
            "create" => {
                if let Some(password) = &password {
                    tx.execute("INSERT INTO sam_accounts (account_id) VALUES ($1)", &[&id]).await?;
                    password.save(&tx, id).await?;
                    seats::save_seat(&tx, id, &preview.after.seat).await?;
                } else {
                    let (made, digest) = new_token(&tx).await?;
                    tx.execute("INSERT INTO sam_accounts (account_id, token_digest) VALUES ($1, $2)", &[&id, &digest.as_slice()]).await?;
                    seats::save_seat(&tx, id, &preview.after.seat).await?;
                    token = Some(made);
                }
            }
            "rotate-token" => {
                let (made, digest) = new_token(&tx).await?;
                tx.execute("UPDATE sam_accounts SET token_digest = $2, revision = revision + 1 WHERE account_id = $1", &[&id, &digest.as_slice()]).await?;
                token = Some(made);
            }
            action => {
                let project = request.project_id.as_deref().unwrap_or_default();
                let profile = requested_profile(request)?.unwrap_or_default();
                let role = profile.as_str();
                if matches!(action, "grant" | "change-role") { require_profile(&tx, role, true).await?; }
                match action {
                    "disable" => {
                        tx.execute("UPDATE sam_accounts SET disabled = true WHERE account_id = $1", &[&id]).await?;
                        crate::passwords::revoke_sessions(&tx, id).await?;
                    }
                    "enable" => { tx.execute("UPDATE sam_accounts SET disabled = false WHERE account_id = $1", &[&id]).await?; }
                    "revoke-token" => { tx.execute("UPDATE sam_accounts SET token_digest = NULL WHERE account_id = $1", &[&id]).await?; }
                    "set-password" | "change-password" => {
                        password.as_ref().ok_or(Failure::PreviewMismatch)?.save(&tx, id).await?;
                        if action == "change-password" {
                            // The person changing their own password keeps the sign-in they changed it from.
                            crate::passwords::revoke_other_sessions(&tx, id, &actor.token_digest).await?;
                        } else {
                            crate::passwords::revoke_sessions(&tx, id).await?;
                        }
                    }
                    "revoke-password" => {
                        tx.execute("UPDATE sam_accounts SET password_algorithm = NULL, password_iterations = NULL,
                            password_salt = NULL, password_hash = NULL WHERE account_id = $1", &[&id]).await?;
                        crate::passwords::revoke_sessions(&tx, id).await?;
                    }
                    "revoke-sessions" => crate::passwords::revoke_sessions(&tx, id).await?,
                    "grant" => {
                        // The project must still exist and stay while the grant is written.
                        tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1 FOR SHARE", &[&project]).await?
.ok_or_else(|| invalid(format!("There is no project {project}.")))?;
                        tx.execute("INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ($1, $2, $3)", &[&project, &id, &role]).await?;
                    }
                    "change-role" => { tx.execute("UPDATE sam_project_memberships SET profile = $3, granted_by_obs = NULL WHERE project_id = $1 AND account_id = $2", &[&project, &id, &role]).await?; }
                    "remove-grant" => { tx.execute("DELETE FROM sam_project_memberships WHERE project_id = $1 AND account_id = $2", &[&project, &id]).await?; }
                    "set-resource-roots" => {
                        let roots = canonical_roots(request)?;
                        tx.execute("UPDATE sam_project_memberships SET resource_roots = $3, granted_by_obs = NULL WHERE project_id = $1 AND account_id = $2", &[&project, &id, &roots]).await?;
                    }
                    "set-seat" => {
                        seats::save_seat(&tx, id, &preview.after.seat).await?;
                        if preview.after.seat == seats::VIEWER { crate::organization::became_viewer(&tx, id, &actor.id).await?; }
                    }
                    "make-admin" => { tx.execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&id]).await?; }
                    "remove-admin" => { tx.execute("DELETE FROM sam_admins WHERE account_id = $1", &[&id]).await?; }
                    _ => return Err(Failure::Invariant("Unknown staged account action.")),
                }
                if matches!(action, "grant" | "change-role" | "remove-grant") { crate::sharing::forget(&tx, project, id).await?; }
                tx.execute("UPDATE sam_accounts SET revision = revision + 1 WHERE account_id = $1", &[&id]).await?;
            }
        }
        if request.action != "delete" { crate::team_access::account(&tx, id).await?; }
        let after = view(&tx, id, false, false).await?.ok_or(Failure::Invariant("A committed account disappeared."))?;
        if request.action == "delete" && after != preview.after { return Err(Failure::PreviewMismatch); }
        crate::identity::record_audit(&tx, &actor.id, id, &request.action, request.expected_revision, after.revision, &preview.effects.join(" ")).await?;
        tx.commit().await?;
        if let Some(reference) = &request.credential_ref { self.passwords.discard(reference); }
        let mut value = serde_json::to_value(&preview)?;
        value["after"] = serde_json::to_value(&after)?;
        value["saved"] = Value::Bool(true);
        if let Some(token) = token {
            value["token"] = Value::String(token);
            value["token_notice"] = Value::String("This token is shown once and is not stored. Keep it now.".into());
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(action: &str, project: Option<&str>, role: Option<&str>) -> AccountRequest {
        AccountRequest { action: action.into(), account_id: "ann".into(), expected_revision: 1, credential_ref: None, project_id: project.map(Into::into), role: role.map(Into::into), profile: None, resource_roots: None, seat: None }
    }

    #[test]
    fn account_names_follow_the_stated_rule() {
        for ok in ["a", "ann", "Ann.Lee", "a_b-c@d", &"x".repeat(64)] { assert!(valid_name(ok), "{ok}"); }
        for bad in ["", " ann", "ann ", "_ann", "-ann", ".ann", "an n", "an/n", "ann\n", &"x".repeat(65), "été"] { assert!(!valid_name(bad), "{bad:?}"); }
    }

    #[test]
    fn each_action_takes_only_its_own_fields() {
        for ok in [("disable", None, None), ("delete", None, None), ("grant", Some("p"), Some("viewer")), ("change-role", Some("p"), Some("editor")), ("remove-grant", Some("p"), None)] {
            validate(&request(ok.0, ok.1, ok.2)).unwrap_or_else(|e| panic!("{ok:?}: {e}"));
        }
        for bad in [("disable", Some("p"), None), ("grant", Some("p"), None), ("grant", None, Some("viewer")), ("grant", Some("p"), Some("owner")),
                    ("remove-grant", Some("p"), Some("viewer")), ("delete", Some("p"), None), ("create", None, Some("viewer"))] {
            assert!(validate(&request(bad.0, bad.1, bad.2)).is_err(), "{bad:?}");
        }
        let mut spaced = request("disable", None, None);
        spaced.account_id = " ann".into();
        assert!(validate(&spaced).is_err());
    }

    #[test]
    fn unknown_request_fields_are_refused() {
        let text = r#"{"action":"disable","account_id":"a","expected_revision":1,"token":"x"}"#;
        assert!(sam_domain::strict_json::parse::<AccountRequest>(text.as_bytes()).is_err());
    }
}
