//! The one place that decides who may do what on the shared SAM server (SAM-only security profiles).
//!
//! A project grant names a security profile: a named set of the privileges below. Each route needs
//! exactly one thing (`route_need`): a project privilege, a server administrator, an EPS manager of a
//! namespace, or only an enabled account. Every check re-reads the database inside the transaction
//! that acts, so a disabled account, a replaced token, a changed profile or a removed grant is decided
//! at that moment. A route that `route_need` does not list is refused (default deny).
use crate::{error::Failure, store::{Account, Store}};
use tokio_postgres::IsolationLevel;
use sam_domain::privileges::{AccessItem, ResourceRoots, Visibility};
use std::collections::BTreeSet;
use tokio_postgres::Transaction;

/// The fixed list of project privileges. Profiles are sets of these; the order is the display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Privilege {
    View,
    EditActivities,
    Schedule,
    EditResources,
    EditCosts,
    EditCodes,
    EditBaselines,
    EditLayouts,
}

impl Privilege {
    pub(crate) const ALL: [Privilege; 8] = [
        Self::View, Self::EditActivities, Self::Schedule, Self::EditResources,
        Self::EditCosts, Self::EditCodes, Self::EditBaselines, Self::EditLayouts,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::EditActivities => "edit_activities",
            Self::Schedule => "schedule",
            Self::EditResources => "edit_resources",
            Self::EditCosts => "edit_costs",
            Self::EditCodes => "edit_codes",
            Self::EditBaselines => "edit_baselines",
            Self::EditLayouts => "edit_layouts",
        }
    }

    /// Plain words that finish "does not include the privilege to...".
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::View => "view the project",
            Self::EditActivities => "edit activities, relationships, WBS and calendars",
            Self::Schedule => "schedule the project and set scheduling and leveling options",
            Self::EditResources => "edit resources, availability and assignments",
            Self::EditCosts => "edit costs and finance",
            Self::EditCodes => "edit codes and user-defined fields",
            Self::EditBaselines => "edit baselines",
            Self::EditLayouts => "share layouts with the project",
        }
    }

    pub(crate) fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|privilege| privilege.id() == id)
    }
}

/// What a route needs. Exactly one per route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    PasswordLogin,
    Project(Privilege),
    Administrator,
    /// An administrator, or an editor where editors add projects (team_access.rs).
    AddProjects,
    EpsManager,
    /// Any enabled account, answering only with its own grants.
    Authenticated,
}

/// The route table (ROUTE-TABLE.md). The key is the path pattern given to `Router::route`.
pub(crate) fn route_need(pattern: &str) -> Option<Need> {
    let pattern = sam_domain::legacy_names::route(pattern);
    use Privilege::*;
    let project = |privilege| Some(Need::Project(privilege));
    if let Some(rest) = pattern.strip_prefix("/api/v1/projects/{id}") {
        return match rest {
            "/check-schedule" | "/export-base" | "/performance-fields" | "/role-limits" | "/project-detail"
            // The 0.4 features' records (r25): reading needs View (and full visibility, which the store requires).
            | "/shared-records" | "/shared-record" => project(View),
            "" | "/lock" | "/trend" | "/revisions" | "/revisions/{revision}" | "/revisions/{revision}/state" | "/lock-exclusive" | "/lock-check-out" | "/lock-check-out-preview" | "/lock-release" | "/offline" | "/offline-start" | "/offline-cancel"
            | "/layouts" | "/layouts-preview" | "/layouts-own" | "/calendar-conversion" | "/calendar-used-by"
            | "/reports" | "/reports-run"
            | "/discussion" | "/discussion-read" | "/discussion-summary"
            // Who is here and what changes, while the project is open (live.rs).
            | "/live" | "/steps"
            // Who has it. Changing that is for its owner and administrators, which sharing.rs decides.
            | "/sharing"
            | "/issue-notify" | "/issue-notify-members" | "/issue-notify-history" => project(View),
            "/reports-preview" | "/reports-reviewed" => project(EditLayouts),
            "/cpp-export-preview" | "/cpp-export" => project(View),
            "/baselines" | "/baseline-maintenance-preview" | "/baseline-maintenance" | "/restore-baseline" | "/restore-baseline-preview"
            | "/baseline-conversion-preview" | "/baseline-conversion" => project(EditBaselines),
            "/finance-network-preview" | "/finance-network" | "/cost-network-preview" | "/cost-network" => project(EditCosts),
            "/udfs-preview" | "/udfs" | "/codes-preview" | "/codes" | "/activity-codes-preview" | "/activity-codes"
            | "/activity-udfs-preview" | "/activity-udfs" => project(EditCodes),
            "/global-change-preview" | "/global-change" | "/reflection-preview" | "/reflection" | "/summary-preview" | "/summary"
            | "/thresholds-preview" | "/thresholds" | "/risks-preview" | "/risks" | "/controls-network-preview" | "/controls-network"
            | "/project-record-preview" | "/project-record" | "/top-down-preview" | "/top-down"
            // A new Project ID is a Project Details edit, as the project-record route.
            | "/rename-preview" | "/rename"
            | "/activity-network-preview" | "/activity-network" | "/activity-network-now" | "/wbs-preview" | "/wbs" | "/calendars-preview" | "/calendars"
            | "/wbs-xlsx-preview" | "/wbs-xlsx"
            | "/edit-schedule-preview" | "/edit-schedule" | "/activity-owner"
            // Writing or deleting a record of the 0.4 features (marks, saved analyses, submissions, pack settings).
            | "/shared-record-write" | "/shared-record-delete" => project(EditActivities),
            "/resource-network-preview" | "/resource-network" | "/resource-availability-preview" | "/resource-availability"
            | "/resource-distribution-preview" | "/resource-distribution" => project(EditResources),
            "/schedule-preview" | "/schedule" => project(Schedule),
            // Progress by phone: who may change the schedule asks for progress and takes it.
            "/progress-links" | "/progress-links/{link}" => project(EditActivities),
            "/owner-link" => project(EditActivities),
            // Another project's calendar in the place of this one's, as a change of the calendar itself.
            "/calendar-from" => project(EditActivities),
            // Check-in saves a whole project state, so it is a write route (save_in needs a write privilege); the handler
            // then requires every privilege and full visibility, because a copy may hold any kind of change.
            "/lock-check-in" | "/lock-check-in-preview" => project(EditActivities),
            // Bringing an earlier version back saves a whole project through save_in; the handler then requires every privilege
            // and full visibility, as a check-in does.
            "/revisions/{revision}/restore-preview" | "/revisions/{revision}/restore" => project(EditActivities),
            // Reconnect saves a merged whole project through save_in, so it is a write route; the handler then
            // requires every privilege and full visibility, as a check-in does, and rechecks the enablement.
            "/offline-reconnect" => project(EditActivities),
            // Record merge saves a merged whole project through save_in, so both routes are
            // write routes; the handler then requires every privilege and full visibility, as a check-in does.
            "/record-merge-preview" | "/record-merge" => project(EditActivities),
            // Takes back a change the same account saved (record_merge.rs, undo_own_change).
            "/undo" => project(EditActivities),
            "/lock-break" => Some(Need::Administrator),
            // Reviewed copy (STRUCTURE-015 part 2): the handler requires every privilege and full visibility on the source,
            // because a copy carries the whole project. Delete is destructive and server-wide: administrators only.
            "/copy-preview" | "/copy" | "/reflection-project-preview" | "/reflection-project" => project(View),
            "/delete-preview" | "/delete" => Some(Need::Administrator),
            _ => None,
        };
    }
    match pattern {
        "/api/v1/project-checker" => Some(Need::Authenticated),
        // Whoever may add projects brings theirs; everything there is the person's own (bring.rs).
        "/api/v1/bring" | "/api/v1/bring/{id}" | "/api/v1/bring/{id}/file" | "/api/v1/bring/{id}/read" | "/api/v1/bring/{id}/go" | "/api/v1/bring/{id}/access" | "/api/v1/bring/{id}/columns" => Some(Need::AddProjects),
        "/api/v1/new-project" | "/api/v1/new-project-preview" | "/api/v1/new-project-file"
        | "/api/v1/planner-profiles" | "/api/v1/planner-profiles-preview" => Some(Need::Authenticated),
        // The company's home lists what the person may open; the handler reads the same catalog.
        "/api/v1/home" | "/api/v1/now" | "/api/v1/pool" | "/api/v1/standards" | "/api/v1/table-link" | "/api/v1/updates" | "/api/v1/organization" | "/api/v1/projects" | "/api/v1/eps" | "/api/v1/currencies" | "/api/v1/layout-scopes" | "/api/v1/layout-scopes/plf"
        | "/api/v1/preferences" | "/api/v1/enterprise-codes" | "/api/v1/company-calendar-used-by" => Some(Need::Authenticated),
        "/api/v1/session/login" | "/api/v1/session/ldap-login" | "/api/v1/session/cloud-login" | "/api/v1/session/link" | "/api/v1/session/methods" => Some(Need::PasswordLogin),
        "/api/v1/links/open" => Some(Need::Authenticated),
        // Exercises of a class: everybody reads what is there for them, starts and hands in; the handler asks for an
        // administrator to put one up, and what the class handed in is for administrators.
        "/api/v1/exercises" => Some(Need::Authenticated),
        "/api/v1/admin/exercises/{id}" | "/api/v1/admin/exercises/{id}/groups" | "/api/v1/admin/exercises/{id}/work/{project}" => Some(Need::Administrator),
        "/api/v1/admin/shares" | "/api/v1/admin/week" | "/api/v1/admin/night" | "/api/v1/admin/update-news" => Some(Need::Administrator),
        "/api/v1/session/logout" | "/api/v1/me/password" | "/api/v1/me/password-preview" => Some(Need::Authenticated),
        // Portfolios (STRUCTURE-002): each account reads and changes its own; the handler decides ownership.
        "/api/v1/portfolios" | "/api/v1/cpp-templates" => Some(Need::Authenticated),
        // Timesheet approval: every enabled account reads the timesheets it may see and acts as the approver
        // the routes had no mapping).
        "/api/v1/admin/timesheet-approvals" | "/api/v1/admin/timesheet-approvals-preview" => Some(Need::Authenticated),
        // OBS (STRUCTURE-004): every account reads it; administrators change it.
        "/api/v1/obs" => Some(Need::Authenticated),
        "/api/v1/admin/obs" | "/api/v1/admin/obs-import" | "/api/v1/admin/obs-import-preview" => Some(Need::Administrator),
        // The store then asks for an administrator when the file replaces a project or changes the OBS.
        "/api/v1/admin/source-import" | "/api/v1/admin/source-import-preview" => Some(Need::AddProjects),
        "/api/v1/admin/global-security" | "/api/v1/admin/global-security-preview"
        | "/api/v1/admin/cpp-templates" | "/api/v1/admin/cpp-templates-preview" => Some(Need::Administrator),
        "/api/v1/xlsx-import" | "/api/v1/xlsx-import-preview" | "/api/v1/exchange-templates"
        | "/api/v1/exchange-templates-preview" => Some(Need::Authenticated),
        "/api/v1/admin-categories" => Some(Need::Authenticated),
        "/api/v1/funding-dictionary" => Some(Need::Authenticated),
        "/api/v1/project-groups/open" => project(View),
        "/api/v1/project-groups/schedule" | "/api/v1/project-groups/schedule-preview" | "/api/v1/project-groups/options" | "/api/v1/project-groups/options-preview"
        | "/api/v1/project-groups/conversion-preview" | "/api/v1/project-groups/conversion"
        | "/api/v1/project-groups/leveling-options"
        | "/api/v1/project-groups/leveling-preview" | "/api/v1/project-groups/leveling" => project(Schedule),
        "/api/v1/eps/directory" | "/api/v1/eps/directory/preview" => Some(Need::EpsManager),
        // A1 STRUCTURE-008: administrators manage the whole dictionary and an EPS manager the EPS-scoped types of
        // its own namespace, so the door admits only those two (Need::EpsManager); the store then decides the
        // named namespace and the scope of each change inside its transaction.
        "/api/v1/admin/company-activity-codes" | "/api/v1/admin/company-activity-codes-preview" => Some(Need::EpsManager),
        "/api/v1/admin/jobs" | "/api/v1/admin/jobs-preview" | "/api/v1/admin/jobs/{id}/run" | "/api/v1/admin/job-runs"
        | "/api/v1/admin/job-runs/{run}" | "/api/v1/admin/job-runs/{run}/cancel" | "/api/v1/admin/job-runs/{run}/retry"
        | "/api/v1/admin/accounts" | "/api/v1/admin/accounts-preview" | "/api/v1/admin/accounts/password-preview" | "/api/v1/admin/seats"
        | "/api/v1/admin/profiles" | "/api/v1/admin/profiles-preview"
        | "/api/v1/admin/currencies" | "/api/v1/admin/currencies-preview"
        | "/api/v1/admin/admin-categories" | "/api/v1/admin/admin-categories-preview"
        | "/api/v1/admin/layout-scopes" | "/api/v1/admin/layout-scopes-preview"
        | "/api/v1/admin/preferences" | "/api/v1/admin/preferences-preview"
        | "/api/v1/admin/enterprise-codes" | "/api/v1/admin/enterprise-codes-preview"
        | "/api/v1/admin/company-calendars" | "/api/v1/admin/company-calendars-preview"
        | "/api/v1/admin/funding-dictionary" | "/api/v1/admin/funding-dictionary-preview"
        | "/api/v1/admin/offline"
        | "/api/v1/admin/accounts-audit" | "/api/v1/admin/consent" | "/api/v1/admin/consent-preview"
        | "/api/v1/admin/ldif-preview" | "/api/v1/admin/ldif"
        | "/api/v1/admin/ldap" | "/api/v1/admin/ldap-preview" => Some(Need::Administrator),
        "/api/v1/consent" | "/api/v1/consent/acknowledge" | "/api/v1/me/personal-info" => Some(Need::Authenticated),
        "/api/v1/me/preferences" | "/api/v1/me/preferences/preview" | "/api/v1/me/preferences/commit"
        | "/api/v1/me/mail" | "/api/v1/me/mail/test" => Some(Need::Authenticated),
        _ => None,
    }
}

/// The profile an account holds on a project, read inside the acting transaction.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub(crate) profile: String,
    privileges: BTreeSet<Privilege>,
    /// The access items the profile holds (see costs, see proficiency, see resources, edit secure codes). They are
    /// stored in the profile's one privilege list beside the privileges (migration 014).
    items: BTreeSet<AccessItem>,
    /// The resource access roots of this grant (ADMINISTRATION-002 part 2): every resource, or only those named.
    roots: ResourceRoots,
}

impl Held {
    #[cfg(test)]
    pub(crate) fn from_row(profile: String, ids: Vec<String>) -> Result<Self, Failure> {
        Self::from_row_with_roots(profile, ids, None)
    }

    /// The profile's stored list holds privileges and access items; `roots` is the grant's resource access list.
    pub(crate) fn from_row_with_roots(profile: String, ids: Vec<String>, roots: Option<Vec<String>>) -> Result<Self, Failure> {
        let mut privileges = BTreeSet::new();
        let mut items = BTreeSet::new();
        for id in &ids {
            match (Privilege::parse(id), AccessItem::parse(id)) {
                (Some(privilege), _) => { privileges.insert(privilege); }
                (None, Some(item)) => { items.insert(item); }
                (None, None) => return Err(Failure::Invariant("A stored security profile names a privilege this server does not know.")),
            }
        }
        Ok(Self { profile, privileges, items, roots: ResourceRoots::from_list(roots) })
    }

    pub(crate) fn require_item(&self, item: AccessItem, because: &str) -> Result<(), Failure> {
        if self.items.contains(&item) { return Ok(()); }
        Err(Failure::AccessItemRequired { profile: self.profile.clone(), item, because: because.to_string() })
    }

    /// What this grant lets its holder see (visibility.rs removes the rest from every project response).
    pub(crate) fn visibility(&self) -> Visibility {
        Visibility::from_items(&self.items, self.roots.clone())
    }

    /// The access items and resources a request's commands need, from the account (Account::requiring_items,
    /// Account::touching), required in the transaction that acts.
    pub(crate) fn require_extras(&self, account: &Account) -> Result<(), Failure> {
        for (item, because) in &account.also_items {
            if !self.items.contains(item) {
                return Err(Failure::AccessItemRequired { profile: self.profile.clone(), item: *item, because: because.clone() });
            }
        }
        let visibility = self.visibility();
        // A profile without see_resources holds no resource at all: name that missing item, not the grant's roots.
        if !visibility.resources && !account.resources.is_empty() {
            return Err(Failure::AccessItemRequired {
                profile: self.profile.clone(), item: AccessItem::SeeResources,
                because: format!("it writes resource {}", account.resources.join(", ")),
            });
        }
        let outside: Vec<String> = account.resources.iter().filter(|id| !visibility.allows_resource(id)).cloned().collect();
        if outside.is_empty() { Ok(()) } else { Err(Failure::ResourceOutsideRoots { profile: self.profile.clone(), resources: outside }) }
    }

    pub(crate) fn has(&self, privilege: Privilege) -> bool {
        self.privileges.contains(&privilege)
    }

    /// True when the profile holds any privilege beyond viewing.
    pub(crate) fn can_change_anything(&self) -> bool {
        self.privileges.iter().any(|privilege| *privilege != Privilege::View)
    }

    /// The privilege and access-item ids this profile holds, comma-separated, for the `sam-project-access` header
    /// the desktop reads to hide the modules the account may not see (display only; the server enforces).
    pub(crate) fn access_header(&self) -> String {
        self.privileges.iter().map(|p| p.id()).chain(self.items.iter().map(|i| i.id())).collect::<Vec<_>>().join(",")
    }

    /// `all`, or how many resources this grant is limited to (`sam-resource-roots` header).
    pub(crate) fn roots_header(&self) -> String {
        match &self.roots {
            ResourceRoots::All => "all".to_owned(),
            ResourceRoots::Only(ids) => ids.len().to_string(),
        }
    }

    /// The older two-value role name that the shared clients still read: editor when the profile can change anything.
    pub(crate) fn client_role(&self) -> &'static str {
        if self.can_change_anything() { "editor" } else { "viewer" }
    }

    /// Every privilege a request's commands need (command_privileges.rs), the first missing one named.
    pub(crate) fn require_all(&self, needs: &[(Privilege, String)]) -> Result<(), Failure> {
        for (privilege, because) in needs {
            if !self.has(*privilege) {
                return Err(Failure::CommandPrivilegeRequired { profile: self.profile.clone(), privilege: *privilege, because: because.clone() });
            }
        }
        Ok(())
    }

    pub(crate) fn require(&self, privilege: Privilege) -> Result<(), Failure> {
        if self.has(privilege) {
            Ok(())
        } else {
            Err(Failure::PrivilegeRequired { profile: self.profile.clone(), privilege, view_only: !self.can_change_anything() })
        }
    }
}

/// The account's profile on `project`, which must hold `required`. Nothing is returned for a disabled
/// account, a token that is no longer the account's token, or a project the account has no grant on
/// (the project then looks absent). `lock` makes a concurrent change of the grant, the account or the
/// profile wait for this transaction, or this transaction wait for it.
pub(crate) async fn authorize_project(
    tx: &Transaction<'_>, account: &Account, project: &str, required: Privilege, lock: bool,
) -> Result<Held, Failure> {
    if !credential_is_active(tx, account, lock).await? { return Err(Failure::NotFound); }
    let query = "SELECT sp.profile_name, sp.privileges, m.resource_roots
                 FROM sam_project_memberships m
                 JOIN sam_projects p ON p.project_id = m.project_id
                 JOIN sam_security_profiles sp ON sp.profile_name = m.profile
                 WHERE m.project_id = $1 AND m.account_id = $2 AND p.converted_into IS NULL";
    let sql = if lock { format!("{query} FOR SHARE OF m, sp") } else { query.to_string() };
    let row = tx.query_opt(&sql, &[&project, &account.id]).await?
.ok_or(Failure::NotFound)?;
    let held = Held::from_row_with_roots(row.get(0), row.get(1), row.get(2))?;
    held.require(required)?;
    Ok(held)
}

/// A server administrator that is enabled and presents its current token.
pub(crate) async fn authorize_admin(tx: &Transaction<'_>, account: &Account, lock: bool) -> Result<(), Failure> {
    if !credential_is_active(tx, account, lock).await? { return Err(Failure::AdminRequired); }
    let query = "SELECT 1 FROM sam_admins WHERE account_id = $1";
    let sql = if lock { format!("{query} FOR SHARE") } else { query.to_string() };
    if tx.query_opt(&sql, &[&account.id]).await?.is_some() {
        return Ok(());
    }
    // A global profile that is a superuser, or holds the route's global privilege (ADMINISTRATION-002).
    if crate::global_security::allows(tx, account, lock).await? {
        return Ok(());
    }
    Err(Failure::AdminRequired)
}

/// The global privilege an administration route needs, which a global security profile can grant.
pub(crate) fn route_global(pattern: &str) -> Option<&'static str> {
    let pattern = sam_domain::legacy_names::route(pattern);
    if matches!(pattern,
        "/api/v1/xlsx-import" | "/api/v1/xlsx-import-preview"
        | "/api/v1/projects/{id}/wbs-xlsx" | "/api/v1/projects/{id}/wbs-xlsx-preview")
    {
        return Some(sam_domain::global_security::IMPORT_XLSX);
    }
    let area = pattern.strip_prefix("/api/v1/admin/")?;
    let base = area.split('/').next().unwrap_or(area).trim_end_matches("-preview");
    Some(match base {
        "accounts" | "identity" | "ldif" => "edit_users",
        "profiles" | "global-security" => "edit_security_profiles",
        "obs" | "obs-import" | "source-import" => "edit_obs",
        "enterprise-codes" | "company-activity-codes" => "edit_global_codes",
        "company-calendars" | "calendars" => "edit_global_calendars",
        "currencies" => "edit_currencies",
        "admin-categories" => "edit_admin_categories",
        "preferences" => "edit_admin_preferences",
        "cpp-templates" => sam_domain::cpp::MANAGE,
        "funding-dictionary" => "edit_funding_sources",
        "layout-scopes" => "edit_global_layouts",
        "jobs" | "job-runs" => "edit_job_services",
        _ => return None,
    })
}

/// Who may make a project: an administrator, or an editor on a server where editors add projects.
pub(crate) async fn authorize_add_projects(tx: &Transaction<'_>, account: &Account, lock: bool) -> Result<(), Failure> {
    match authorize_admin(tx, account, lock).await {
        Err(Failure::AdminRequired) => {
            if credential_is_active(tx, account, lock).await? && crate::team_access::is_adding_editor(tx, &account.id).await? { Ok(()) }
            else { Err(Failure::AdminRequired) }
        }
        other => other,
    }
}

/// An EPS manager of `namespace` that is enabled and presents its current token.
pub(crate) async fn authorize_eps_manager(
    tx: &Transaction<'_>, namespace: &str, account: &Account, lock: bool,
) -> Result<(), Failure> {
    if !credential_is_active(tx, account, lock).await? { return Err(Failure::EpsForbidden); }
    let sql = "SELECT 1 FROM sam_eps_managers WHERE source_namespace = $1 AND account_id = $2";
    let query = if lock { format!("{sql} FOR SHARE") } else { sql.to_owned() };
    if tx.query_opt(&query, &[&namespace, &account.id]).await?.is_some() { return Ok(()); }
    // An administrator manages every EPS namespace of the server (a customer's administrators are made later
    // through the admin API, and the setup account is the operations account), so no manager row is needed.
    match authorize_admin(tx, account, lock).await {
        Ok(()) => Ok(()),
        Err(Failure::AdminRequired) => Err(Failure::EpsForbidden),
        Err(error) => Err(error),
    }
}

/// Check the credential after taking the account lock. Reset, disable and logout take the
/// conflicting account lock before revoking sessions, so a writer sees the result of either order.
async fn credential_is_active(tx: &Transaction<'_>, account: &Account, lock: bool) -> Result<bool, Failure> {
    let params: &[&(dyn tokio_postgres::types::ToSql + Sync)] = &[&account.id, &account.token_digest.as_slice()];
    if lock {
        let row = tx.query_opt(
            "SELECT coalesce(token_digest = $2, false) FROM sam_accounts
             WHERE account_id = $1 AND NOT disabled FOR SHARE",
            params,
).await?;
        let Some(row) = row else { return Ok(false); };
        if row.get::<_, bool>(0) { return Ok(true); }
        // Lock the session row too, so a serializable import cannot use a session deleted after its snapshot.
        return Ok(tx.query_opt(
            "SELECT 1 FROM sam_password_sessions WHERE account_id = $1 AND token_digest = $2
             AND expires_at > statement_timestamp() FOR SHARE",
            params,
).await?.is_some() || tx.query_opt(
            "SELECT 1 FROM sam_agent_grants WHERE account_id = $1 AND token_digest = $2
             AND least(access_until, expires_at) > statement_timestamp() FOR SHARE", params,
).await?.is_some());
    }
    Ok(tx.query_opt(
        "SELECT 1 FROM sam_active_credentials WHERE account_id = $1 AND token_digest = $2",
        params,
).await?.is_some())
}

/// Any enabled account with its current credential.
pub(crate) async fn authorize_active(tx: &Transaction<'_>, account: &Account) -> Result<(), Failure> {
    credential_is_active(tx, account, false).await?.then_some(()).ok_or(Failure::Unauthorized)
}

pub(crate) async fn authorize_active_for_write(tx: &Transaction<'_>, account: &Account) -> Result<(), Failure> {
    credential_is_active(tx, account, true).await?.then_some(()).ok_or(Failure::Unauthorized)
}

impl Store {
    /// The check at the door: a route that needs a project privilege or the administrator is refused before its
    /// body is read, from its own transaction. `project` is the `{id}` of a single-project route. Group routes,
    /// EPS routes and the other routes are decided inside their transactions. Every transaction that then acts
    /// authorizes again, so this check only moves a refusal earlier.
    pub(crate) async fn authorize_at_the_door(&self, account: &Account, project: Option<&str>) -> Result<(), Failure> {
        let (privilege, admin) = match account.need {
            Need::Project(privilege) => (Some(privilege), false),
            Need::Administrator => (None, true),
            Need::Authenticated if account.global.is_some() => (None, false),
            Need::EpsManager => return self.eps_door(account).await,
            Need::AddProjects => {
                let mut client = self.pool().get().await?;
                let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
                authorize_add_projects(&tx, account, false).await?;
                return Ok(tx.commit().await?);
            }
            Need::Authenticated => return Ok(()),
            Need::PasswordLogin => return Err(Failure::UnmappedRoute),
        };
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        if admin {
            authorize_admin(&tx, account, false).await?;
        } else {
            if let Some(global) = account.global {
                crate::global_security::authorize_privilege(&tx, account, global, false).await?;
            }
            if let (Some(privilege), Some(project)) = (privilege, project) {
                authorize_project(&tx, account, project, privilege, false).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// The door of an EPS-manager route: an enabled administrator, an enabled account that manages at least one
    /// EPS namespace, or an editor that may add projects and so has to see where they go. Any other account is refused before the body is read; the handler then decides the named
    /// namespace inside its own transaction.
    async fn eps_door(&self, account: &Account) -> Result<(), Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        if !credential_is_active(&tx, account, false).await? {
            return Err(Failure::EpsForbidden);
        }
        let allowed = match authorize_add_projects(&tx, account, false).await {
            Ok(()) => true,
            Err(Failure::AdminRequired) => tx
.query_opt("SELECT 1 FROM sam_eps_managers WHERE account_id = $1 LIMIT 1", &[&account.id])
.await?
.is_some(),
            Err(error) => return Err(error),
        };
        tx.commit().await?;
        if allowed { Ok(()) } else { Err(Failure::EpsForbidden) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privilege_ids_round_trip_and_are_unique() {
        let ids: BTreeSet<_> = Privilege::ALL.iter().map(|p| p.id()).collect();
        assert_eq!(ids.len(), Privilege::ALL.len());
        for privilege in Privilege::ALL {
            assert_eq!(Privilege::parse(privilege.id()), Some(privilege));
            assert!(!privilege.label().is_empty());
        }
        assert_eq!(Privilege::parse("manage_grants"), None);
    }

    /// Every `.route("/api/v1/...")` line of api.rs has a mapping, and the mapping has no stale entry
    /// that api.rs does not route. A route someone appends without a mapping fails here and is refused at run time.
    #[test]
    fn every_route_of_the_router_has_exactly_one_mapping() {
        let source = include_str!("api.rs");
        let routes: Vec<&str> = source.lines().filter_map(|line| {
            let rest = line.trim_start().strip_prefix(".route(\"")?;
            let path = &rest[..rest.find('"')?];
            path.starts_with("/api/v1").then_some(path)
        }).collect();
        assert!(routes.len() >= 60, "found {}", routes.len());
        for path in &routes {
            assert!(route_need(path).is_some(), "{path} has no privilege mapping");
        }
        assert_eq!(route_need("/api/v1/projects/{id}/not-a-route"), None);
        assert_eq!(route_need("/api/v1/unknown"), None);
    }

    #[test]
    fn mapping_follows_the_route_table() {
        use Privilege::*;
        let need = |p| route_need(p).unwrap();
        assert_eq!(need("/api/v1/projects/{id}"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/wbs"), Need::Project(EditActivities));
        assert_eq!(need("/api/v1/projects/{id}/wbs-preview"), Need::Project(EditActivities));
        assert_eq!(need("/api/v1/projects/{id}/schedule"), Need::Project(Schedule));
        assert_eq!(need("/api/v1/projects/{id}/layouts-preview"), Need::Project(View));
        assert_eq!(need("/api/v1/project-groups/leveling"), Need::Project(Schedule));
        assert_eq!(need("/api/v1/project-groups/options"), Need::Project(Schedule));
        assert_eq!(need("/api/v1/project-groups/options-preview"), Need::Project(Schedule));
        assert_eq!(need("/api/v1/eps/directory"), Need::EpsManager);
        assert_eq!(need("/api/v1/admin/profiles"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/currencies"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/currencies-preview"), Need::Administrator);
        assert_eq!(need("/api/v1/currencies"), Need::Authenticated);
        assert_eq!(need("/api/v1/admin/admin-categories"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/admin-categories-preview"), Need::Administrator);
        assert_eq!(need("/api/v1/admin-categories"), Need::Authenticated);
        assert_eq!(need("/api/v1/funding-dictionary"), Need::Authenticated);
        assert_eq!(need("/api/v1/admin/funding-dictionary"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/funding-dictionary-preview"), Need::Administrator);
        assert_eq!(need("/api/v1/projects/{id}/lock"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/revisions"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/revisions/{revision}"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/revisions/{revision}/state"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/lock-exclusive"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/lock-check-out"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/lock-release"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/lock-check-in"), Need::Project(EditActivities));
        assert_eq!(need("/api/v1/projects/{id}/lock-break"), Need::Administrator);
        assert_eq!(need("/api/v1/layout-scopes"), Need::Authenticated);
        assert_eq!(need("/api/v1/admin/layout-scopes"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/layout-scopes-preview"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/preferences"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/preferences-preview"), Need::Administrator);
        assert_eq!(need("/api/v1/preferences"), Need::Authenticated);
        assert_eq!(need("/api/v1/me/preferences"), Need::Authenticated);
        assert_eq!(need("/api/v1/me/mail"), Need::Authenticated);
        assert_eq!(need("/api/v1/me/mail/test"), Need::Authenticated);
        assert_eq!(need("/api/v1/enterprise-codes"), Need::Authenticated);
        assert_eq!(need("/api/v1/admin/enterprise-codes"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/enterprise-codes-preview"), Need::Administrator);
        assert_eq!(need("/api/v1/admin/company-activity-codes"), Need::EpsManager);
        assert_eq!(need("/api/v1/admin/company-activity-codes-preview"), Need::EpsManager);
        // A global profile that holds edit_global_codes counts as an administrator there, as on enterprise codes.
        for path in ["/api/v1/admin/company-activity-codes", "/api/v1/admin/company-activity-codes-preview",
                     "/api/v1/admin/enterprise-codes", "/api/v1/admin/enterprise-codes-preview"] {
            assert_eq!(route_global(path), Some("edit_global_codes"), "{path}");
        }
        assert_eq!(need("/api/v1/projects/{id}/offline"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/offline-start"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/offline-cancel"), Need::Project(View));
        assert_eq!(need("/api/v1/projects/{id}/offline-reconnect"), Need::Project(EditActivities));
        assert_eq!(need("/api/v1/projects/{id}/record-merge-preview"), Need::Project(EditActivities));
        assert_eq!(need("/api/v1/projects/{id}/record-merge"), Need::Project(EditActivities));
        assert_eq!(need("/api/v1/admin/offline"), Need::Administrator);
        assert_eq!(need("/api/v1/projects"), Need::Authenticated);
    }

    /// Round 2 R3 finding 2: an account with no grants reads nothing it should not. Every /api/v1/admin route needs an
    /// administrator (or an EPS manager) except the two timesheet-approval routes, which are open to any enabled account
    /// because the store answers each with only the sheets and delegates that account owns, manages or was given.
    #[test]
    fn every_admin_route_refuses_an_account_with_no_grants_except_the_scoped_timesheet_routes() {
        let source = include_str!("api.rs");
        let admin_routes: Vec<&str> = source.lines().filter_map(|line| {
            let rest = line.trim_start().strip_prefix(".route(\"")?;
            let path = &rest[..rest.find('"')?];
            path.starts_with("/api/v1/admin/").then_some(path)
        }).collect();
        assert!(admin_routes.len() >= 30, "found {}", admin_routes.len());
        let scoped_by_the_store = ["/api/v1/admin/timesheet-approvals", "/api/v1/admin/timesheet-approvals-preview"];
        for path in &admin_routes {
            let need = route_need(path).unwrap_or_else(|| panic!("{path} has no privilege mapping"));
            if scoped_by_the_store.contains(path) {
                assert_eq!(need, Need::Authenticated, "{path}");
            } else if ["/api/v1/admin/source-import", "/api/v1/admin/source-import-preview"].contains(path) {
                // An administrator, or an editor where SAM_EDITORS_ADD_PROJECTS is on; everybody else is refused at the door
                // (passwords/tests.rs, editors_add_projects_only_where_the_setting_says_so...).
                assert_eq!(need, Need::AddProjects, "{path}");
            } else {
                assert!(matches!(need, Need::Administrator | Need::EpsManager), "{path} must be refused to an account with no grants, found {need:?}");
            }
        }
        // The one open read answers a stranger with nothing: no timesheet and no delegate, whatever the book holds.
        let book = sam_domain::timesheets::Book { revision: 3, ..Default::default() };
        let seen = sam_commands::timesheet_approval::visible(&book, "no-grant-account");
        assert!(seen.timesheets.is_empty() && seen.delegates.is_empty());
    }

    #[test]
    fn a_built_in_viewer_and_editor_reproduce_the_two_roles() {
        let viewer = Held::from_row("Viewer".into(), vec!["view".into()]).unwrap();
        assert_eq!(viewer.client_role(), "viewer");
        assert!(viewer.require(Privilege::View).is_ok());
        assert!(matches!(viewer.require(Privilege::EditActivities), Err(Failure::PrivilegeRequired { view_only: true, .. })));
        let editor = Held::from_row("Editor".into(), Privilege::ALL.iter().map(|p| p.id().to_string()).collect()).unwrap();
        assert_eq!(editor.client_role(), "editor");
        assert!(Privilege::ALL.iter().all(|p| editor.require(*p).is_ok()));
        assert!(Held::from_row("X".into(), vec!["bogus".into()]).is_err());
    }
}
