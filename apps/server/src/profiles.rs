//! SAM security profiles (SAM-only; these are not the standard global or project security profiles and are not assigned per OBS element).
//!
//! A profile is a named set of the privileges in `authz::Privilege`. A project grant names one profile
//! (set with the account requests in accounts.rs). Two built-in profiles, Viewer and Editor, carry exactly what
//! the two older roles did and cannot be changed or deleted. Only a server administrator creates, edits and
//! deletes profiles, through a Preview and a Commit that carries the profile's expected revision and the
//! Preview's SHA-256; a profile that a grant uses cannot be deleted. An edit reaches every grant that uses the
//! profile from the next request on, because every check reads the profile inside its own transaction.
use crate::{authz::{Privilege, authorize_admin}, error::Failure, store::{Account, Store}};
use sam_commands::lan::PreviewCommit;
use sam_domain::privileges::AccessItem;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_postgres::{IsolationLevel, Transaction};

/// Serialises Commits of this module with each other.
const PROFILE_LOCK: i64 = 0x5341_4d50_5246_4c31;
pub(crate) const MAX_NAME_CHARS: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProfileRequest {
    /// create, edit or delete
    pub(crate) action: String,
    pub(crate) profile_name: String,
    pub(crate) expected_revision: i64,
    /// The complete privilege list for create and edit (privilege IDs; it must include view). Absent for delete.
    #[serde(default)]
    pub(crate) privileges: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct ProfileView {
    profile_name: String,
    builtin: bool,
    privileges: Vec<String>,
    /// Project grants that use this profile.
    grants: i64,
    revision: i64,
}

#[derive(Serialize)]
pub(crate) struct ProfilePreview {
    request: ProfileRequest,
    current_revision: i64,
    new_revision: i64,
    before: Option<ProfileView>,
    after: Option<ProfileView>,
    effects: Vec<String>,
}

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

/// 1 to 64 characters: letters, digits, space, dot, dash and underscore; starts with a letter or digit, does not end with a space.
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_NAME_CHARS
        && name.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && !name.ends_with(' ')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'_' | b'.' | b'-'))
}

/// The privilege list as sorted IDs, or the plain-words reason it is not allowed.
fn canonical_privileges(ids: &[String]) -> Result<Vec<String>, Failure> {
    let mut parsed = Vec::with_capacity(ids.len());
    let mut items = Vec::new();
    for id in ids {
        // The list holds privileges and, beside them, the access items (see costs, see proficiency, see resources, edit secure codes).
        if let Some(item) = AccessItem::parse(id) {
            if items.contains(&item) { return Err(invalid(format!("The privilege {id} is listed twice."))); }
            items.push(item);
            continue;
        }
        let privilege = Privilege::parse(id).ok_or_else(|| {
            let known: Vec<_> = Privilege::ALL.iter().map(|p| p.id()).chain(AccessItem::ALL.iter().map(|i| i.id())).collect();
            invalid(format!("{id:?} is not a SAM privilege. The privileges are {}.", known.join(", ")))
        })?;
        if parsed.contains(&privilege) { return Err(invalid(format!("The privilege {id} is listed twice."))); }
        parsed.push(privilege);
    }
    if !parsed.contains(&Privilege::View) {
        return Err(invalid("A profile must include the privilege view: an account that cannot view a project cannot be granted it."));
    }
    if items.contains(&AccessItem::EditSecureCodes) && !parsed.contains(&Privilege::EditCodes) {
        return Err(invalid("The privilege edit_secure_codes needs edit_codes: it extends editing codes to the secure code types."));
    }
    let mut ids: Vec<String> = parsed.into_iter().map(|p| p.id().to_string()).chain(items.into_iter().map(|i| i.id().to_string())).collect();
    ids.sort();
    Ok(ids)
}

fn validate(request: &ProfileRequest) -> Result<Option<Vec<String>>, Failure> {
    match (request.action.as_str(), request.privileges.as_deref()) {
        ("create", Some(ids)) => {
            if !valid_name(&request.profile_name) {
                return Err(invalid("A profile name is 1 to 64 letters, digits, spaces, dots, dashes or underscores, starts with a letter or digit and does not end with a space."));
            }
            canonical_privileges(ids).map(Some)
        }
        ("edit", Some(ids)) => canonical_privileges(ids).map(Some),
        ("create" | "edit", None) => Err(invalid("Give the complete list of privileges for the profile.")),
        ("delete", None) => Ok(None),
        ("delete", Some(_)) => Err(invalid("Delete takes no privilege list.")),
        _ => Err(invalid("The action is create, edit or delete.")),
    }
}

fn words(ids: &[String]) -> String {
    ids.iter().filter_map(|id| Privilege::parse(id).map(|p| p.label()).or_else(|| AccessItem::parse(id).map(|i| i.label()))).collect::<Vec<_>>().join("; ")
}

async fn view(tx: &Transaction<'_>, name: &str, lock: bool) -> Result<Option<ProfileView>, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(&format!(
        "SELECT profile_name, builtin, privileges, revision FROM sam_security_profiles WHERE profile_name = $1{suffix}"), &[&name]).await? else { return Ok(None) };
    let grants: i64 = tx.query_one("SELECT count(*) FROM sam_project_memberships WHERE profile = $1", &[&name]).await?.get(0);
    Ok(Some(ProfileView { profile_name: row.get(0), builtin: row.get(1), privileges: row.get(2), grants, revision: row.get(3) }))
}

async fn stage(tx: &Transaction<'_>, actor: &Account, request: &ProfileRequest, lock: bool) -> Result<ProfilePreview, Failure> {
    if lock {
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&PROFILE_LOCK]).await?;
        // Before any row lock, in the order account Commits take them: an edit reads the seats of the accounts that hold the profile.
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
    }
    authorize_admin(tx, actor, lock).await?;
    let privileges = validate(request)?;
    let name = request.profile_name.as_str();
    let before = view(tx, name, lock).await?;
    let mut effects = Vec::new();
    let after = match request.action.as_str() {
        "create" => {
            if before.is_some() { return Err(invalid(format!("A profile named {name} already exists."))); }
            if tx.query_opt("SELECT 1 FROM sam_security_profiles WHERE lower(profile_name) = lower($1)", &[&name]).await?.is_some() {
                return Err(invalid("A profile with this name, ignoring letter case, already exists."));
            }
            if request.expected_revision != 0 { return Err(invalid("A new profile expects revision 0.")); }
            let privileges = privileges.unwrap_or_default();
            effects.push(format!("Creates profile {name} at revision 1 with these privileges: {}. It is held by no account until a grant names it.", words(&privileges)));
            Some(ProfileView { profile_name: name.into(), builtin: false, privileges, grants: 0, revision: 1 })
        }
        action => {
            let Some(current) = before.clone() else { return Err(invalid(format!("There is no profile {name}."))) };
            if current.builtin {
                return Err(invalid(format!("{name} is a built-in profile: it carries exactly what the project roles viewer and editor did and cannot be changed or deleted. Create another profile instead.")));
            }
            if request.expected_revision != current.revision { return Err(Failure::ProfileConflict(current.revision)); }
            if action == "edit" {
                let privileges = privileges.unwrap_or_default();
                if privileges == current.privileges { return Err(invalid(format!("Profile {name} already holds exactly these privileges."))); }
                let added: Vec<String> = privileges.iter().filter(|p| !current.privileges.contains(p)).cloned().collect();
                let removed: Vec<String> = current.privileges.iter().filter(|p| !privileges.contains(p)).cloned().collect();
                if crate::seats::allows_writing(&privileges) {
                    let viewers: Vec<String> = tx.query(
                        "SELECT m.account_id FROM sam_project_memberships m JOIN sam_account_seats s USING (account_id)
                         WHERE m.profile = $1 AND s.seat = 'viewer' GROUP BY m.account_id ORDER BY m.account_id COLLATE \"C\"", &[&name]).await?
.iter().map(|row| row.get(0)).collect();
                    if !viewers.is_empty() {
                        return Err(Failure::ViewerSeat(format!("Profile {name} is held by viewer-seat account(s) {}, and these privileges allow changing data. Give those accounts an editor seat or another profile first.", viewers.join(", "))));
                    }
                }
                if !added.is_empty() { effects.push(format!("Adds: {}.", words(&added))); }
                if !removed.is_empty() { effects.push(format!("Removes: {}.", words(&removed))); }
                effects.push(if current.grants == 0 {
                    "No project grant uses this profile yet.".to_string()
                } else {
                    format!("{} project grant(s) use this profile; their accounts get the new privileges from the next request on, including on a connection that is already open.", current.grants)
                });
                Some(ProfileView { privileges, revision: current.revision + 1, ..current })
            } else {
                if current.grants > 0 {
                    return Err(invalid(format!("Profile {name} is in use by {} project grant(s). Change or remove those grants first, then delete the profile.", current.grants)));
                }
                effects.push(format!("Deletes profile {name}. No project grant uses it."));
                None
            }
        }
    };
    let new_revision = after.as_ref().map_or(0, |a| a.revision);
    Ok(ProfilePreview { request: request.clone(), current_revision: before.as_ref().map_or(0, |b| b.revision), new_revision, before, after, effects })
}

fn preview_digest(preview: &ProfilePreview) -> Result<String, Failure> {
    Ok(sam_domain::sha256(&serde_json::to_vec(preview)?))
}

impl Store {
    pub(crate) async fn list_profiles(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let names: Vec<String> = tx.query("SELECT profile_name FROM sam_security_profiles ORDER BY builtin DESC, profile_name COLLATE \"C\"", &[]).await?
.iter().map(|row| row.get(0)).collect();
        let mut views = Vec::with_capacity(names.len());
        for name in &names {
            views.extend(view(&tx, name, false).await?);
        }
        tx.commit().await?;
        let privileges: Vec<Value> = Privilege::ALL.iter().map(|p| json!({"id": p.id(), "label": p.label()})).collect();
        let access_items: Vec<Value> = AccessItem::ALL.iter().map(|i| json!({"id": i.id(), "label": i.label()})).collect();
        Ok(json!({"privileges": privileges, "access_items": access_items, "profiles": views}))
    }

    pub(crate) async fn preview_profile(&self, actor: &Account, request: &ProfileRequest) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let preview = stage(&tx, actor, request, false).await?;
        tx.commit().await?;
        let digest = preview_digest(&preview)?;
        let mut value = serde_json::to_value(&preview)?;
        value["preview_sha256"] = Value::String(digest);
        Ok(value)
    }

    /// Writes nothing unless the caller is still an administrator, the profile is at the expected revision and
    /// the recomputed Preview equals the approved one.
    pub(crate) async fn commit_profile(&self, actor: &Account, commit: &PreviewCommit<ProfileRequest>) -> Result<Value, Failure> {
        let request = &commit.request;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let preview = stage(&tx, actor, request, true).await?;
        if preview_digest(&preview)? != commit.preview_sha256 { return Err(Failure::PreviewMismatch); }
        let name = request.profile_name.as_str();
        let after = preview.after.as_ref();
        match request.action.as_str() {
            "create" => {
                let privileges = &after.ok_or(Failure::Invariant("A create Preview had no profile."))?.privileges;
                tx.execute("INSERT INTO sam_security_profiles (profile_name, builtin, privileges) VALUES ($1, false, $2)", &[&name, privileges]).await?;
            }
            "edit" => {
                let privileges = &after.ok_or(Failure::Invariant("An edit Preview had no profile."))?.privileges;
                tx.execute("UPDATE sam_security_profiles SET privileges = $2, revision = revision + 1 WHERE profile_name = $1 AND NOT builtin", &[&name, privileges]).await?;
            }
            _ => {
                let removed = tx.execute("DELETE FROM sam_security_profiles WHERE profile_name = $1 AND NOT builtin", &[&name]).await?;
                if removed != 1 { return Err(Failure::Invariant("A profile that was to be deleted changed while it was being deleted.")); }
            }
        }
        let saved = view(&tx, name, false).await?;
        tx.commit().await?;
        let mut value = serde_json::to_value(&preview)?;
        value["after"] = serde_json::to_value(&saved)?;
        value["saved"] = Value::Bool(true);
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(action: &str, privileges: Option<&[&str]>) -> ProfileRequest {
        ProfileRequest { action: action.into(), profile_name: "Planner".into(), expected_revision: 0, privileges: privileges.map(|p| p.iter().map(|s| s.to_string()).collect()) }
    }

    #[test]
    fn profile_names_follow_the_stated_rule() {
        for ok in ["a", "Resource planner", "Site-2.v_1", &"x".repeat(64)] { assert!(valid_name(ok), "{ok}"); }
        for bad in ["", " a", "a ", "_a", "a/b", "a\n", &"x".repeat(65), "été"] { assert!(!valid_name(bad), "{bad:?}"); }
    }

    #[test]
    fn privilege_lists_are_validated_and_sorted() {
        assert_eq!(canonical_privileges(&["schedule".into(), "view".into()]).unwrap(), vec!["schedule", "view"]);
        assert!(canonical_privileges(&["schedule".into()]).is_err(), "view is required");
        assert!(canonical_privileges(&["view".into(), "view".into()]).is_err(), "duplicate");
        assert!(canonical_privileges(&["view".into(), "manage_grants".into()]).is_err(), "unknown");
        assert!(canonical_privileges(&[]).is_err());
        assert_eq!(canonical_privileges(&["see_costs".into(), "view".into(), "edit_codes".into(), "edit_secure_codes".into()]).unwrap(),
            vec!["edit_codes", "edit_secure_codes", "see_costs", "view"]);
        assert!(canonical_privileges(&["view".into(), "edit_secure_codes".into()]).is_err(), "secure codes extend edit codes");
        assert!(canonical_privileges(&["view".into(), "see_costs".into(), "see_costs".into()]).is_err());
    }

    #[test]
    fn each_action_takes_only_its_own_fields() {
        assert!(validate(&request("create", Some(&["view", "edit_costs"]))).is_ok());
        assert!(validate(&request("edit", Some(&["view"]))).is_ok());
        assert!(validate(&request("delete", None)).is_ok());
        assert!(validate(&request("delete", Some(&["view"]))).is_err());
        assert!(validate(&request("create", None)).is_err());
        assert!(validate(&request("rename", None)).is_err());
    }
}
