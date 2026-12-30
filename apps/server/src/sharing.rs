//! Sharing one project: the Share window's people, the project's link, and guests.
//!
//! What somebody may do stays an ordinary role on the project (sam_project_memberships), so every route, the hiding of
//! costs and the live view check it as they always did. This module only decides which role that is: `settle` writes the
//! rows from what was given in the Share window. A guest is an account outside the team. It gets nothing but the projects
//! shared with it: no team role (team_access.rs), no company lists, no new projects (`admit`).
//!
use crate::{
    accounts::ACCOUNT_LOCK,
    authz::{self, Held, Need, Privilege, authorize_admin, authorize_project},
    class,
    error::Failure,
    identity::record_audit,
    passwords, seats, settings,
    store::{Account, ProjectAccess, Store, token_digest},
    team_access,
};
use axum::http::Method;
use sam_domain::{
    privileges::AccessItem,
    sharing::{Change, Changed, Opened, Person, Role, Sharing, Team, is_email},
};
use serde::Serialize;
use tokio_postgres::{IsolationLevel, Transaction};

/// The most people one project can be shared with. The live view holds 100 of them at a time.
const MOST_SHARES: i64 = 500;
/// The most sign-ins through one project's link that can be open at once (each lasts twelve hours).
const MOST_LINK_SESSIONS: i64 = 5000;
const COMMENTER: &str = "Viewer who comments";
const TOGETHER: &str = "Your teacher decides who works together in this class. You can share with somebody outside it.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guest {
    /// Somebody outside the team, with an account of their own here.
    Person,
    /// Whoever opened a project's link without signing in. They share one account, so nothing personal is kept for them.
    Link,
}

impl Guest {
    pub(crate) fn parse(kind: Option<&str>) -> Option<Self> {
        match kind { Some("person") => Some(Self::Person), Some("link") => Some(Self::Link), _ => None }
    }
}

// Tests turn it on for one test only, as the seat limit does (seats.rs).
#[cfg(test)]
tokio::task_local! { pub(crate) static TEST_OUTSIDE: bool; }

fn parse(text: &str) -> Result<bool, String> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "yes" | "true" => Ok(true),
        "0" | "off" | "no" | "false" => Ok(false),
        _ => Err(format!("SAM_SHARE_OUTSIDE must be on or off, not {text:?}.")),
    }
}

/// `SAM_SHARE_OUTSIDE`: whether projects can be shared with people who have no account on this server.
pub(crate) fn outside() -> bool {
    #[cfg(test)]
    if let Ok(on) = TEST_OUTSIDE.try_with(|on| *on) { return on; }
    settings::var("SAM_SHARE_OUTSIDE").and_then(|text| parse(&text).ok()).unwrap_or(false)
}

/// A plain-words problem with the setting; `None` when it is fine.
pub(crate) fn settings_problem() -> Option<String> { settings::var("SAM_SHARE_OUTSIDE").and_then(|text| parse(&text).err()) }

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

// ---------------------------------------------------------------------------------------------------------------
// What a guest may ask the server for
// ---------------------------------------------------------------------------------------------------------------

/// What a person outside the team may ask beside their projects.
const GUEST_ROUTES: &[&str] = &[
    "projects", "links/open", "currencies", "preferences", "consent", "consent/acknowledge", "session/logout",
    "me/preferences", "me/preferences/preview", "me/preferences/commit", "me/personal-info",
];
/// Parts of a project that belong to the team that holds it: its people, other projects made from it, and working copies.
const TEAM_ONLY: &[&str] = &["copy", "reflection-project", "rename", "delete", "offline", "lock-", "issue-notify", "activity-owner", "record-merge", "progress-links", "owner-link", "calendar-from"];
/// What somebody who only followed a link may send. They read the rest with GET, and nothing here saves anything.
const LINK_POSTS: &[&str] = &["check-schedule", "role-limits", "project-detail", "reports-run"];

/// Refuses a guest what is not theirs, before the request is read. The project's own access checks come on top of it.
pub(crate) fn admit(guest: Guest, need: Need, pattern: &str, method: &Method) -> Result<(), Failure> {
    let route = pattern.strip_prefix("/api/v1/").unwrap_or(pattern);
    let reads = matches!(*method, Method::GET | Method::HEAD);
    let fine = match need {
        Need::Project(_) => {
            let part = route.strip_prefix("projects/{id}").map(|part| part.trim_start_matches('/'));
            match (guest, part) {
                (_, Some(part)) if TEAM_ONLY.iter().any(|only| part.starts_with(only)) => false,
                (Guest::Person, _) => true,
                (Guest::Link, Some(part)) => if reads { !["discussion", "revisions", "trend"].iter().any(|theirs| part.starts_with(theirs)) } else { LINK_POSTS.contains(&part) },
                (Guest::Link, None) => false,
            }
        }
        Need::Authenticated => match guest {
            Guest::Person => GUEST_ROUTES.contains(&route),
            Guest::Link => (reads && matches!(route, "projects" | "currencies" | "preferences" | "consent" | "me/preferences")) || route == "session/logout",
        },
        _ => false,
    };
    if fine { return Ok(()); }
    Err(match guest {
        Guest::Person => invalid("This is for the team that shares the project with you. You have the projects they shared, and nothing else of theirs."),
        Guest::Link => invalid("Sign in first. You opened this project with a link, so you can look at it and nothing is saved."),
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Roles and the rows behind them
// ---------------------------------------------------------------------------------------------------------------

fn role_of(held: &Held) -> Role {
    if held.has(Privilege::EditActivities) { Role::Editor }
    else if held.require_item(AccessItem::PostComments, "").is_ok() { Role::Commenter }
    else { Role::Viewer }
}

fn role(id: &str) -> Role { Role::parse(id).unwrap_or(Role::Viewer) }

/// Writes the role rows of the shares of `project`, of `account`, or of both. A guest sees costs only where the project
/// shows them, and edits only when the cloud site says their plan allows it; until then they comment. A person on the team
/// who has a viewer seat comments too. A role from an OBS assignment stays.
async fn settle(tx: &Transaction<'_>, project: Option<&str>, account: Option<&str>) -> Result<(), Failure> {
    let profile = format!(
        "CASE WHEN g.account_id IS NULL THEN
                  CASE WHEN s.role = 'viewer' THEN 'Viewer'
                       WHEN s.role = 'editor' AND NOT EXISTS (SELECT 1 FROM sam_account_seats t WHERE t.account_id = s.account_id AND t.seat = 'viewer') THEN 'Editor'
                       ELSE '{COMMENTER}' END
              WHEN s.role = 'editor' AND g.may_edit THEN CASE WHEN p.show_costs THEN 'Editor' ELSE 'Editor, costs hidden' END
              WHEN s.role = 'viewer' THEN CASE WHEN p.show_costs THEN 'Viewer' ELSE 'Viewer, costs hidden' END
              ELSE CASE WHEN p.show_costs THEN '{COMMENTER}' ELSE '{COMMENTER}, costs hidden' END END");
    tx.execute(&format!(
        "INSERT INTO sam_project_memberships (project_id, account_id, profile)
         SELECT s.project_id, s.account_id, {profile} FROM sam_project_shares s
         JOIN sam_project_sharing p ON p.project_id = s.project_id
         JOIN sam_accounts a ON a.account_id = s.account_id AND a.deleted_at IS NULL
         LEFT JOIN sam_guests g ON g.account_id = s.account_id
         WHERE ($1::text IS NULL OR s.project_id = $1) AND ($2::text IS NULL OR s.account_id = $2)
         ON CONFLICT (project_id, account_id) DO UPDATE SET profile = excluded.profile, granted_by_obs = NULL
         WHERE coalesce(sam_project_memberships.granted_by_obs, '') = ''
           AND (sam_project_memberships.profile <> excluded.profile OR sam_project_memberships.granted_by_obs IS NOT NULL)"),
        &[&project, &account]).await?;
    Ok(())
}

async fn give(tx: &Transaction<'_>, project: &str, account: &str, role: Role, by_link: bool, by: &str) -> Result<(), Failure> {
    let many: i64 = tx.query_one("SELECT count(*) FROM sam_project_shares WHERE project_id = $1 AND account_id <> $2", &[&project, &account]).await?.get(0);
    if many >= MOST_SHARES { return Err(invalid(format!("A project can be shared with at most {MOST_SHARES} people. Remove somebody first."))); }
    tx.execute(
        "INSERT INTO sam_project_shares (project_id, account_id, role, by_link, shared_by) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (project_id, account_id) DO UPDATE SET role = excluded.role, by_link = excluded.by_link, shared_by = excluded.shared_by,
             since = statement_timestamp()", &[&project, &account, &role.id(), &by_link, &by]).await?;
    Ok(())
}

/// Shares a project with somebody on the team as its editor, without the Share window: a teacher has what the class works on.
pub(crate) async fn give_editor(tx: &Transaction<'_>, project: &str, account: &str, by: &str) -> Result<(), Failure> {
    tx.execute("INSERT INTO sam_project_sharing (project_id) VALUES ($1) ON CONFLICT (project_id) DO NOTHING", &[&project]).await?;
    give(tx, project, account, Role::Editor, false, by).await?;
    settle(tx, Some(project), None).await
}

/// The link of a project no longer works, and whoever came by it no longer has the project.
async fn close_link(tx: &Transaction<'_>, project: &str, link_account: Option<&str>) -> Result<(), Failure> {
    tx.execute("UPDATE sam_project_sharing SET link_role = NULL, link_token = NULL WHERE project_id = $1", &[&project]).await?;
    let came: Vec<String> = tx.query("SELECT account_id FROM sam_project_shares WHERE project_id = $1 AND by_link", &[&project]).await?.iter().map(|row| row.get(0)).collect();
    for account in came.iter().map(String::as_str).chain(link_account) { take(tx, project, account).await?; }
    if let Some(account) = link_account { passwords::revoke_sessions(tx, account).await?; }
    Ok(())
}

/// A student may no longer send links: the links on what they started stop, and whoever they let in from outside the class no longer has
/// it. Their questions by phone stop too.
pub(crate) async fn stop_links_of(tx: &Transaction<'_>, account: &str) -> Result<(), Failure> {
    let open = tx.query(
        "SELECT p.project_id, p.link_account FROM sam_project_sharing p JOIN sam_project_revisions r ON r.project_id = p.project_id AND r.revision = 1
         WHERE p.link_token IS NOT NULL AND r.editor_account_id = $1", &[&account]).await?;
    for row in &open { close_link(tx, row.get(0), row.get(1)).await?; }
    let guests = tx.query("SELECT s.project_id, s.account_id FROM sam_project_shares s JOIN sam_guests g ON g.account_id = s.account_id WHERE s.shared_by = $1", &[&account]).await?;
    for row in &guests { take(tx, row.get(0), row.get(1)).await?; }
    tx.execute("UPDATE sam_progress_links SET token = NULL WHERE made_by = $1", &[&account]).await?;
    Ok(())
}

/// Takes the project away from an account again. A person on the team keeps what the whole team has.
pub(crate) async fn take(tx: &Transaction<'_>, project: &str, account: &str) -> Result<(), Failure> {
    tx.execute("DELETE FROM sam_project_shares WHERE project_id = $1 AND account_id = $2", &[&project, &account]).await?;
    tx.execute("DELETE FROM sam_project_memberships WHERE project_id = $1 AND account_id = $2 AND granted_by_obs IS NULL", &[&project, &account]).await?;
    team_access::project(tx, Some(project)).await
}

/// The rules of the project's sharing, before anybody has shared it too.
struct Rules { costs: bool, editors: bool, link: Option<Role>, token: Option<String>, link_account: Option<String> }

async fn rules(tx: &Transaction<'_>, project: &str) -> Result<Rules, Failure> {
    let row = tx.query_opt("SELECT show_costs, editors_share, link_role, link_token, link_account FROM sam_project_sharing WHERE project_id = $1", &[&project]).await?;
    Ok(row.map_or(Rules { costs: false, editors: false, link: None, token: None, link_account: None }, |row| Rules {
        costs: row.get(0), editors: row.get(1), link: row.get::<_, Option<&str>>(2).and_then(Role::parse), token: row.get(3), link_account: row.get(4),
    }))
}

struct Standing { decides: bool, shares: bool, owner: Option<String> }

async fn standing(tx: &Transaction<'_>, account: &Account, held: &Held, project: &str, rules: &Rules, lock: bool) -> Result<Standing, Failure> {
    let owner: Option<String> = tx.query_opt("SELECT editor_account_id FROM sam_project_revisions WHERE project_id = $1 AND revision = 1", &[&project]).await?.and_then(|row| row.get(0));
    let edits = held.has(Privilege::EditActivities);
    let admin = match authorize_admin(tx, account, lock).await { Ok(()) => true, Err(Failure::AdminRequired) => false, Err(error) => return Err(error) };
    let decides = admin || (edits && owner.as_deref() == Some(account.id.as_str()));
    // In a class the teacher says who may send links. Whoever may shares what they work on, alone or with their group.
    if class::on() && !admin {
        let may = class::sends_links(tx, &account.id).await?;
        return Ok(Standing { decides: decides && may, shares: edits && may, owner });
    }
    Ok(Standing { decides, shares: decides || (edits && rules.editors), owner })
}

async fn read(tx: &Transaction<'_>, account: &Account, project: &str, lock: bool) -> Result<Sharing, Failure> {
    let held = authorize_project(tx, account, project, Privilege::View, lock).await?;
    let rules = rules(tx, project).await?;
    let standing = standing(tx, account, &held, project, &rules, lock).await?;
    let rows = tx.query(
        "SELECT m.account_id, nullif(btrim(i.display_name), ''), i.email, sp.profile_name, sp.privileges, m.granted_by_obs,
                g.kind IS NOT NULL, coalesce(s.by_link, false), coalesce(s.role = 'editor', false)
         FROM sam_project_memberships m JOIN sam_security_profiles sp ON sp.profile_name = m.profile
         JOIN sam_accounts a ON a.account_id = m.account_id AND NOT a.disabled
         LEFT JOIN sam_account_info i ON i.account_id = m.account_id LEFT JOIN sam_guests g ON g.account_id = m.account_id
         LEFT JOIN sam_project_shares s ON s.project_id = m.project_id AND s.account_id = m.account_id
         WHERE m.project_id = $1 AND (m.granted_by_obs IS DISTINCT FROM '' OR m.account_id = $2 OR m.account_id = $3)
           AND g.kind IS DISTINCT FROM 'link' AND NOT (lower(m.account_id) = ANY($4))
         ORDER BY m.account_id IS DISTINCT FROM $2, lower(coalesce(nullif(btrim(i.display_name), ''), i.email, m.account_id)), m.account_id",
        &[&project, &standing.owner, &account.id, &seats::exempt()]).await?;
    let mut people = Vec::with_capacity(rows.len());
    for row in &rows {
        let id: String = row.get(0);
        let (owner, you) = (standing.owner.as_ref() == Some(&id), id == account.id);
        // Who else has it is for those who decide about it. The others see whose project it is, and themselves.
        if !(standing.shares || you || (owner && account.guest != Some(Guest::Link))) { continue; }
        let role = role_of(&Held::from_row_with_roots(row.get(3), row.get(4), None)?);
        let (guest, given_edit): (bool, bool) = (row.get(6), row.get(8));
        let email = row.get::<_, Option<String>>(2).filter(|_| standing.shares || you);
        // Somebody who was invited and has not signed in yet is known by their address.
        let name = row.get::<_, Option<String>>(1).or_else(|| email.clone().filter(|_| guest)).unwrap_or_else(|| id.clone());
        people.push(Person {
            name, email, role, owner, you, guest, by_link: row.get(7),
            fixed: row.get::<_, Option<&str>>(5).is_some_and(|obs| !obs.is_empty()), waits_to_edit: guest && given_edit && role != Role::Editor, account: id,
        });
    }
    let team = if team_access::on() { Team::Everybody } else if team_access::covers(true) { Team::Administrators } else { Team::Nobody };
    Ok(Sharing {
        people, team, link: rules.link, token: rules.token.filter(|_| standing.shares), show_costs: rules.costs, editors_share: rules.editors,
        outside: outside(), can_share: standing.shares, can_decide: standing.decides,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// The Share window
// ---------------------------------------------------------------------------------------------------------------

struct Found { id: String, name: String, guest: bool }

/// The account a typed name or address stands for, if there is one.
async fn find(tx: &Transaction<'_>, who: &str, by_name: bool) -> Result<Option<Found>, Failure> {
    let rows = tx.query(
        "SELECT a.account_id, coalesce(nullif(btrim(i.display_name), ''), CASE WHEN g.kind IS NOT NULL THEN i.email END, a.account_id), g.kind IS NOT NULL, a.disabled,
                CASE WHEN lower(a.account_id) = lower($1) THEN 0 WHEN lower(i.email) = lower($1) THEN 1 ELSE 2 END AS how
         FROM sam_accounts a LEFT JOIN sam_account_info i ON i.account_id = a.account_id LEFT JOIN sam_guests g ON g.account_id = a.account_id
         WHERE a.deleted_at IS NULL AND g.kind IS DISTINCT FROM 'link' AND NOT (lower(a.account_id) = ANY($3))
           AND (lower(a.account_id) = lower($1) OR lower(i.email) = lower($1) OR ($2 AND lower(btrim(i.display_name)) = lower($1)))
         ORDER BY how, g.kind IS NOT NULL, a.disabled, a.account_id LIMIT 2", &[&who, &by_name, &seats::exempt()]).await?;
    let Some(first) = rows.first() else { return Ok(None) };
    if first.get::<_, i32>(4) == 2 && rows.len() > 1 { return Err(invalid(format!("More than one person here is called {who}. Type their email address."))); }
    let name: String = first.get(1);
    if first.get(3) { return Err(invalid(format!("{name}'s account on this server is switched off. An administrator can switch it on again."))); }
    Ok(Some(Found { id: first.get(0), name, guest: first.get(2) }))
}

/// Makes the account of somebody outside the team. They sign in with Sam&Sain Cloud, so it has neither a password nor a
/// token. Everybody in a project sees account names (who saved what), so this one tells no more than the first part of the
/// address: dana@example.com is dana.guest.
async fn make_guest(tx: &Transaction<'_>, email: &str, name: Option<&str>, by: &str) -> Result<Found, Failure> {
    let email = email.to_lowercase();
    let kept: String = email.split('@').next().unwrap_or_default().chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '.' }).take(40).collect();
    let plain = format!("{}.guest", Some(kept.trim_matches(|c: char| !c.is_ascii_alphanumeric())).filter(|kept| !kept.is_empty()).unwrap_or("a"));
    let mut id = plain.clone();
    // A deleted account keeps its name for the history it wrote, so its person gets another one.
    let mut n = 1;
    while tx.query_opt("SELECT 1 FROM sam_accounts WHERE lower(account_id) = lower($1)", &[&id]).await?.is_some() {
        n += 1;
        id = format!("{plain}-{n}");
    }
    tx.execute("INSERT INTO sam_accounts (account_id) VALUES ($1)", &[&id]).await?;
    seats::save_seat(tx, &id, seats::VIEWER).await?;
    tx.execute("INSERT INTO sam_guests (account_id, kind) VALUES ($1, 'person')", &[&id]).await?;
    tx.execute("INSERT INTO sam_account_info (account_id, display_name, email) VALUES ($1, $2, $3)", &[&id, &name, &email]).await?;
    record_audit(tx, by, &id, "guest-add", 0, 1, "A guest: opens only the projects shared with them.").await?;
    Ok(Found { name: name.map_or(email, str::to_owned), id, guest: true })
}

/// The account everybody shares who opens this project's link without signing in. Its name begins as no person's can
/// (sam_lan_client::sharing::is_visitor).
async fn link_account(tx: &Transaction<'_>, project: &str, by: &str) -> Result<String, Failure> {
    let id = format!("link-{}", &passwords::opaque_id()?[..12]);
    tx.execute("INSERT INTO sam_accounts (account_id) VALUES ($1)", &[&id]).await?;
    seats::save_seat(tx, &id, seats::VIEWER).await?;
    tx.execute("INSERT INTO sam_guests (account_id, kind) VALUES ($1, 'link')", &[&id]).await?;
    tx.execute("INSERT INTO sam_account_info (account_id, display_name) VALUES ($1, 'Guest')", &[&id]).await?;
    tx.execute("UPDATE sam_project_sharing SET link_account = $2 WHERE project_id = $1", &[&project, &id]).await?;
    record_audit(tx, by, &id, "guest-add", 0, 1, &format!("Whoever opens the link of project {project} without signing in.")).await?;
    Ok(id)
}

/// "can edit", as in "Dana can edit this project now."
fn does(role: Role) -> &'static str { match role { Role::Viewer => "can look at", Role::Commenter => "can look at and comment on", Role::Editor => "can edit" } }

/// The words for giving `role` to somebody, and why not when that is so.
async fn require_seat(tx: &Transaction<'_>, who: &Found, role: Role) -> Result<(), Failure> {
    if role == Role::Editor && !who.guest && seats::seat_of(tx, &who.id).await? == seats::VIEWER {
        return Err(Failure::ViewerSeat(format!("{} has a viewer place on your team, so they cannot edit. An administrator can give them an editor place. Choose Viewer or Commenter until then.", who.name)));
    }
    Ok(())
}

async fn listed(tx: &Transaction<'_>, project: &str, account: &str) -> Result<Found, Failure> {
    let row = tx.query_opt(
        "SELECT coalesce(nullif(btrim(i.display_name), ''), CASE WHEN g.kind IS NOT NULL THEN i.email END, m.account_id), g.kind IS NOT NULL, coalesce(m.granted_by_obs, '') <> '', g.kind = 'link'
         FROM sam_project_memberships m LEFT JOIN sam_account_info i ON i.account_id = m.account_id LEFT JOIN sam_guests g ON g.account_id = m.account_id
         WHERE m.project_id = $1 AND m.account_id = $2 FOR UPDATE OF m", &[&project, &account]).await?
.filter(|row| row.get::<_, Option<bool>>(3) != Some(true))
.ok_or_else(|| invalid("That person no longer has this project."))?;
    let name: String = row.get(0);
    if row.get(2) { return Err(invalid(format!("{name}'s role comes from the company's OBS. An administrator changes it there."))); }
    Ok(Found { id: account.into(), name, guest: row.get(1) })
}

/// The other projects this one holds data of, such as those it was scheduled with or a baseline came from. The server opens it
/// only for somebody who has those too (store::require_read_scope).
async fn beside(tx: &Transaction<'_>, actor: &Account, project: &str) -> Result<Vec<String>, Failure> {
    match Store::load_in(tx, project, actor, ProjectAccess::FullRead).await {
        Ok(loaded) => Ok(sam_commands::lan::project_read_scope(&loaded.project.state).map_err(Failure::Invalid)?.into_keys().collect()),
        Err(Failure::NotFound) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

async fn change(tx: &Transaction<'_>, actor: &Account, project: &str, change: &Change) -> Result<String, Failure> {
    let held = authorize_project(tx, actor, project, Privilege::View, true).await?;
    let now = rules(tx, project).await?;
    let standing = standing(tx, actor, &held, project, &now, true).await?;
    if !standing.shares && class::on() { return Err(invalid("Your teacher decides who may send links. Ask for it if you need one.")); }
    if !standing.shares { return Err(invalid("Only the owner of this project and administrators can share it.")); }
    let of_the_class = class::on() && match authorize_admin(tx, actor, true).await { Ok(()) => false, Err(Failure::AdminRequired) => true, Err(error) => return Err(error) };
    if !standing.decides && matches!(change, Change::Costs { .. } | Change::EditorsShare { .. }) {
        return Err(invalid("Only the owner of this project and administrators decide this."));
    }
    let not_these = |id: &str| {
        if id == actor.id { return Err(invalid("You cannot change your own access. The owner or an administrator can.")); }
        if standing.owner.as_deref() == Some(id) { return Err(invalid("This is the owner of the project, who keeps it.")); }
        Ok(())
    };
    tx.execute("INSERT INTO sam_project_sharing (project_id) VALUES ($1) ON CONFLICT (project_id) DO NOTHING", &[&project]).await?;
    let (subject, words) = match change {
        Change::Add { who, role } => {
            let typed = who.trim();
            if typed.is_empty() || typed.chars().count() > 254 || typed.chars().any(char::is_control) { return Err(invalid("Type the person's email address.")); }
            // A guest who shares it on names people by address, so they cannot try out who is on the team.
            let person = match find(tx, typed, actor.guest.is_none()).await? {
                Some(person) => person,
                None if !is_email(typed) => return Err(invalid(format!("There is nobody called {typed} on this server. Type their email address."))),
                None if !outside() => return Err(invalid(format!("Nobody on this server has the address {typed}, and this server shares projects only with its own team. An administrator can make them an account."))),
                None => make_guest(tx, typed, None, &actor.id).await?,
            };
            if person.id == actor.id { return Err(invalid("You have this project already.")); }
            if of_the_class && !person.guest { return Err(invalid(TOGETHER)); }
            if standing.owner.as_ref() == Some(&person.id) { return Err(invalid(format!("{} owns this project.", person.name))); }
            let has = tx.query_opt(
                "SELECT sp.profile_name, sp.privileges, coalesce(m.granted_by_obs, '') <> '', s.role FROM sam_project_memberships m
                 JOIN sam_security_profiles sp ON sp.profile_name = m.profile
                 LEFT JOIN sam_project_shares s ON s.project_id = m.project_id AND s.account_id = m.account_id
                 WHERE m.project_id = $1 AND m.account_id = $2", &[&project, &person.id]).await?;
            if let Some(row) = has {
                let holds = match row.get::<_, Option<&str>>(3) { Some(given) => self::role(given), None => role_of(&Held::from_row_with_roots(row.get(0), row.get(1), None)?) };
                if holds >= *role { return Err(invalid(format!("{} {} this project already.", person.name, does(holds)))); }
                if row.get(2) { return Err(invalid(format!("{}'s role comes from the company's OBS. An administrator changes it there.", person.name))); }
            }
            require_seat(tx, &person, *role).await?;
            give(tx, project, &person.id, *role, false, &actor.id).await?;
            let mut words = format!("{} {} this project now.", person.name, does(*role));
            let needed = beside(tx, actor, project).await?;
            let there: Vec<String> = tx.query("SELECT project_id FROM sam_project_memberships WHERE account_id = $1 AND project_id = ANY($2)", &[&person.id, &needed]).await?.iter().map(|row| row.get(0)).collect();
            let missing: Vec<&str> = needed.iter().filter(|id| !there.contains(id)).map(String::as_str).collect();
            if !missing.is_empty() { words += &format!(" It also holds data of {}. Share that with them too, or this project does not open for them.", missing.join(", ")); }
            (person.id, words)
        }
        Change::Role { account, role } => {
            not_these(account)?;
            let person = listed(tx, project, account).await?;
            if of_the_class && !person.guest { return Err(invalid(TOGETHER)); }
            require_seat(tx, &person, *role).await?;
            give(tx, project, account, *role, false, &actor.id).await?;
            (person.id, format!("{} {} this project now.", person.name, does(*role)))
        }
        Change::Remove { account } => {
            not_these(account)?;
            let person = listed(tx, project, account).await?;
            if of_the_class && !person.guest { return Err(invalid(TOGETHER)); }
            take(tx, project, account).await?;
            let still = tx.query_opt("SELECT 1 FROM sam_project_memberships WHERE project_id = $1 AND account_id = $2", &[&project, account]).await?.is_some();
            let words = if still { format!("{} has this project only as part of the team now.", person.name) } else { format!("{} can no longer open this project.", person.name) };
            (person.id, words)
        }
        Change::Link { role: Some(role) } => {
            let needed = beside(tx, actor, project).await?;
            if !needed.is_empty() { return Err(invalid(format!("This project also holds data of {}, and a link opens one project only. Add people by name instead, here and there.", needed.join(", ")))); }
            let account = match &now.link_account { Some(account) => account.clone(), None => link_account(tx, project, &actor.id).await? };
            let token = match &now.token { Some(token) => token.clone(), None => passwords::opaque_id()? };
            tx.execute("UPDATE sam_project_sharing SET link_role = $2, link_token = $3 WHERE project_id = $1", &[&project, &role.id(), &token]).await?;
            // The link's own account only ever looks; whoever may do more signs in and gets the link's role by name.
            give(tx, project, &account, Role::Viewer, false, &actor.id).await?;
            tx.execute("UPDATE sam_project_shares SET role = $2, since = statement_timestamp() WHERE project_id = $1 AND by_link AND role <> $2", &[&project, &role.id()]).await?;
            (account, match (outside(), role) {
                (false, _) => format!("Anyone on this server with the link {} this project.", does(*role)),
                (true, Role::Viewer) => "Anyone with the link can look at this project.".into(),
                (true, _) => format!("Anyone with the link can look at this project, and {} it when they sign in.", if *role == Role::Editor { "edit" } else { "comment on" }),
            })
        }
        Change::Link { role: None } => {
            close_link(tx, project, now.link_account.as_deref()).await?;
            (now.link_account.clone().unwrap_or_else(|| actor.id.clone()), "The link no longer works. Only the people listed can open this project.".into())
        }
        Change::Costs { shown } => {
            tx.execute("UPDATE sam_project_sharing SET show_costs = $2 WHERE project_id = $1", &[&project, shown]).await?;
            // From here on is what `undo` may trust: a change made while costs showed is not taken back while they do not.
            tx.execute("UPDATE sam_project_shares SET since = statement_timestamp() WHERE project_id = $1", &[&project]).await?;
            (actor.id.clone(), if *shown { "People outside your team see costs and rates now." } else { "People outside your team no longer see costs and rates." }.into())
        }
        Change::EditorsShare { on } => {
            tx.execute("UPDATE sam_project_sharing SET editors_share = $2 WHERE project_id = $1", &[&project, on]).await?;
            (actor.id.clone(), if *on { "Editors can share this project now." } else { "Only you and administrators can share this project now." }.into())
        }
    };
    settle(tx, Some(project), None).await?;
    // For the messages the cloud site sends, so nothing has to read whole projects for a name later.
    tx.execute("UPDATE sam_project_sharing SET project_name = coalesce((SELECT convert_from(r.state_payload, 'UTF8')::json #>> '{document,name}'
                 FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision) WHERE p.project_id = $1), '')
                 WHERE project_id = $1", &[&project]).await?;
    let revision: i64 = tx.query_one("SELECT revision FROM sam_accounts WHERE account_id = $1", &[&subject]).await?.get(0);
    record_audit(tx, &actor.id, &subject, "share-project", revision, revision, &format!("{project}: {words}")).await?;
    Ok(words)
}

/// One guest's place on a project, for the cloud site: it writes to the person and lists the project for them.
#[derive(Serialize)]
pub(crate) struct Told { email: String, project: String, name: String, role: String, shared_by: String, since: String }

impl Store {
    pub(crate) async fn read_sharing(&self, account: &Account, project: &str) -> Result<Sharing, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let sharing = read(&tx, account, project, false).await?;
        tx.commit().await?;
        Ok(sharing)
    }

    pub(crate) async fn change_sharing(&self, account: &Account, project: &str, wanted: &Change) -> Result<Changed, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&ACCOUNT_LOCK]).await?;
        let message = change(&tx, account, project, wanted).await?;
        let sharing = read(&tx, account, project, false).await?;
        tx.commit().await?;
        // Whoever lost the project is out of its live view at once, not at the next look.
        if self.live.busy() { self.live_access().await?; }
        Ok(Changed { sharing, message })
    }

    /// Every project shared with a guest, for the service account of Sam&Sain Cloud.
    pub(crate) async fn shares_with_guests(&self, actor: &Account) -> Result<Vec<Told>, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let rows = tx.query(
            "SELECT i.email, s.project_id, p.project_name, s.role,
                    coalesce(nullif(btrim(b.display_name), ''), s.shared_by), to_char(s.since AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
             FROM sam_project_shares s JOIN sam_guests g ON g.account_id = s.account_id AND g.kind = 'person'
             JOIN sam_accounts a ON a.account_id = s.account_id AND NOT a.disabled
             JOIN sam_account_info i ON i.account_id = s.account_id AND i.email IS NOT NULL
             JOIN sam_project_sharing p ON p.project_id = s.project_id
             LEFT JOIN sam_account_info b ON b.account_id = s.shared_by
             ORDER BY s.project_id COLLATE \"C\", i.email COLLATE \"C\"", &[]).await?;
        tx.commit().await?;
        Ok(rows.iter().map(|row| Told {
            email: row.get(0), project: row.get(1), name: row.get(2), role: row.get(3), shared_by: row.get(4), since: row.get(5),
        }).collect())
    }

    // -----------------------------------------------------------------------------------------------------------
    // Opening a link
    // -----------------------------------------------------------------------------------------------------------

    /// Opens a link without signing in: a session that looks at that one project and saves nothing.
    pub(crate) async fn link_login(&self, token: &str) -> Result<LinkSession, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let row = tx.query_opt("SELECT project_id, link_account FROM sam_project_sharing WHERE link_token = $1 FOR SHARE", &[&token]).await?.ok_or(Failure::LinkClosed)?;
        let (project, account): (String, String) = (row.get(0), row.get::<_, Option<String>>(1).ok_or(Failure::LinkClosed)?);
        // A server that keeps to its own team, or that asks everybody to accept a notice, has to know who this is.
        let notice = tx.query_opt("SELECT 1 FROM sam_consent_versions v WHERE v.enabled AND v.version = (SELECT max(version) FROM sam_consent_versions)", &[]).await?;
        if !outside() || notice.is_some() { return Err(invalid("Sign in to open this link.")); }
        tx.execute("DELETE FROM sam_password_sessions WHERE account_id = $1 AND expires_at <= statement_timestamp()", &[&account]).await?;
        let open: i64 = tx.query_one("SELECT count(*) FROM sam_password_sessions WHERE account_id = $1", &[&account]).await?.get(0);
        if open >= MOST_LINK_SESSIONS { return Err(invalid("Too many people have this link open now. Sign in to open it, or try again later.")); }
        let session = passwords::opaque_id()?;
        let digest = token_digest(&session).ok_or(Failure::Invariant("A generated session credential was invalid."))?;
        tx.execute("INSERT INTO sam_password_sessions (account_id, token_digest, expires_at) VALUES ($1, $2, statement_timestamp() + interval '12 hours')", &[&account, &digest.as_slice()]).await?;
        tx.commit().await?;
        Ok(LinkSession { account_id: account, token: session, project })
    }

    /// Opens a link as the person who is signed in: the project is theirs to open from now on, with the link's role.
    pub(crate) async fn open_link(&self, account: &Account, token: &str) -> Result<Opened, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&ACCOUNT_LOCK]).await?;
        authz::authorize_active_for_write(&tx, account).await?;
        let opened = follow(&tx, &account.id, token).await?;
        tx.commit().await?;
        Ok(opened)
    }
}

#[derive(Serialize)]
pub(crate) struct LinkSession { account_id: String, token: String, project: String }

/// Gives `account` the project of an open link, unless they can do as much in it already.
async fn follow(tx: &Transaction<'_>, account: &str, token: &str) -> Result<Opened, Failure> {
    let row = tx.query_opt("SELECT project_id, link_role FROM sam_project_sharing WHERE link_token = $1 FOR SHARE", &[&token]).await?.ok_or(Failure::LinkClosed)?;
    let (project, mut wanted): (String, Role) = (row.get(0), role(row.get(1)));
    // Who works together in a class is the teacher's to say, not a link's: one student looks at another's work with it, and comments.
    if class::on() && guest_of(tx, account).await?.is_none() { wanted = wanted.min(Role::Commenter); }
    let holds = |row: &tokio_postgres::Row| Ok::<_, Failure>(role_of(&Held::from_row_with_roots(row.get(0), row.get(1), None)?));
    const HELD: &str = "SELECT sp.profile_name, sp.privileges, s.role FROM sam_project_memberships m JOIN sam_security_profiles sp ON sp.profile_name = m.profile
         LEFT JOIN sam_project_shares s ON s.project_id = m.project_id AND s.account_id = m.account_id WHERE m.project_id = $1 AND m.account_id = $2";
    let has = tx.query_opt(HELD, &[&project, &account]).await?;
    let enough = match &has {
        Some(row) => row.get::<_, Option<&str>>(2).map_or(holds(row)?, role) >= wanted,
        None => false,
    };
    if !enough {
        // The link's role, but never one that a viewer place on the team cannot hold: settle makes that a commenter.
        give(tx, &project, account, wanted, true, account).await?;
        settle(tx, Some(&project), Some(account)).await?;
    }
    let row = tx.query_opt(HELD, &[&project, &account]).await?.ok_or(Failure::NotFound)?;
    Ok(Opened { role: holds(&row)?, project })
}

// ---------------------------------------------------------------------------------------------------------------
// Signing in with Sam&Sain Cloud (cloud_sign_in.rs)
// ---------------------------------------------------------------------------------------------------------------

/// Who a pass is about, as the cloud site knows them.
pub(crate) struct Known<'a> { pub(crate) email: &'a str, pub(crate) name: Option<&'a str> }

/// A person outside the team signs in: the account a project was shared with, or a new one when they come with a link.
/// Returns the account and its revision. Whoever has nothing here is told so, and nothing is kept.
pub(crate) async fn guest_signs_in(tx: &Transaction<'_>, who: &Known<'_>, may_edit: bool, link: Option<&str>) -> Result<(String, i64), Failure> {
    if !outside() { return Err(invalid("This server is for its own team. Ask them for an invitation.")); }
    if !is_email(who.email) { return Err(Failure::CloudPassRefused); }
    let row = tx.query_opt(
        "SELECT g.account_id, a.disabled, g.may_edit FROM sam_guests g JOIN sam_accounts a ON a.account_id = g.account_id AND a.deleted_at IS NULL
         JOIN sam_account_info i ON i.account_id = g.account_id WHERE g.kind = 'person' AND lower(i.email) = lower($1) ORDER BY g.account_id LIMIT 1 FOR UPDATE OF a, g", &[&who.email]).await?;
    let nothing = || invalid(format!("Nothing on this server is shared with {}. Ask for the project to be shared with this address, or sign in with the address it was shared with.", who.email));
    let id = match row {
        Some(row) => {
            if row.get(1) { return Err(Failure::CloudPassRefused); }
            let id: String = row.get(0);
            tx.execute("UPDATE sam_account_info SET display_name = coalesce($2, display_name), updated_at = statement_timestamp() WHERE account_id = $1 AND display_name IS DISTINCT FROM coalesce($2, display_name)", &[&id, &who.name]).await?;
            if row.get::<_, bool>(2) != may_edit {
                tx.execute("UPDATE sam_guests SET may_edit = $2 WHERE account_id = $1", &[&id, &may_edit]).await?;
                settle(tx, None, Some(&id)).await?;
            }
            id
        }
        None => {
            let Some(token) = link else { return Err(nothing()) };
            // Look before making an account: a closed link makes nobody.
            tx.query_opt("SELECT 1 FROM sam_project_sharing WHERE link_token = $1", &[&token]).await?.ok_or(Failure::LinkClosed)?;
            let made = make_guest(tx, who.email, who.name, "link").await?;
            tx.execute("UPDATE sam_guests SET may_edit = $2 WHERE account_id = $1", &[&made.id, &may_edit]).await?;
            made.id
        }
    };
    if let Some(token) = link {
        // The person may have other projects here, so a link that was closed meanwhile does not stop the sign-in.
        match follow(tx, &id, token).await { Ok(_) | Err(Failure::LinkClosed) => {} Err(error) => return Err(error) }
    }
    if tx.query_opt("SELECT 1 FROM sam_project_shares WHERE account_id = $1 LIMIT 1", &[&id]).await?.is_none() { return Err(nothing()); }
    Ok((id.clone(), tx.query_one("SELECT revision FROM sam_accounts WHERE account_id = $1", &[&id]).await?.get(0)))
}

/// A person on the team signs in: their name and address are kept, so a project can be shared with either. What was shared
/// with that address before they joined becomes theirs, and the guest account it was kept in ends.
pub(crate) async fn member_signs_in(tx: &Transaction<'_>, id: &str, who: &Known<'_>) -> Result<(), Failure> {
    if !is_email(who.email) { return Ok(()); }
    let email = who.email.to_lowercase();
    tx.execute(
        "INSERT INTO sam_account_info (account_id, display_name, email) VALUES ($1, $2, $3)
         ON CONFLICT (account_id) DO UPDATE SET display_name = coalesce(excluded.display_name, sam_account_info.display_name), email = excluded.email, updated_at = statement_timestamp()
         WHERE sam_account_info.source IS NULL AND (sam_account_info.email IS DISTINCT FROM excluded.email OR sam_account_info.display_name IS DISTINCT FROM excluded.display_name)",
        &[&id, &who.name, &email]).await?;
    let guests = tx.query(
        "SELECT g.account_id FROM sam_guests g JOIN sam_accounts a ON a.account_id = g.account_id AND a.deleted_at IS NULL AND NOT a.disabled
         JOIN sam_account_info i ON i.account_id = g.account_id WHERE g.kind = 'person' AND lower(i.email) = $1 FOR UPDATE OF a", &[&email]).await?;
    for row in &guests {
        let guest: String = row.get(0);
        for share in tx.query("SELECT project_id, role, by_link, shared_by FROM sam_project_shares WHERE account_id = $1", &[&guest]).await? {
            let project: String = share.get(0);
            let given = tx.query_opt("SELECT 1 FROM sam_project_memberships WHERE project_id = $1 AND account_id = $2 AND granted_by_obs IS DISTINCT FROM ''", &[&project, &id]).await?;
            if given.is_none() { give(tx, &project, id, role(share.get(1)), share.get(2), share.get(3)).await?; }
            take(tx, &project, &guest).await?;
        }
        passwords::revoke_sessions(tx, &guest).await?;
        let revision: i64 = tx.query_one("UPDATE sam_accounts SET disabled = true, revision = revision + 1 WHERE account_id = $1 RETURNING revision", &[&guest]).await?.get(0);
        record_audit(tx, id, &guest, "guest-joined", revision - 1, revision, &format!("Joined the team as {id}, who has their projects now.")).await?;
    }
    if !guests.is_empty() { settle(tx, None, Some(id)).await?; }
    Ok(())
}

/// Whether an account is a guest, for the windows that manage the team's accounts.
pub(crate) async fn guest_of(tx: &Transaction<'_>, id: &str) -> Result<Option<Guest>, Failure> {
    Ok(tx.query_opt("SELECT kind FROM sam_guests WHERE account_id = $1", &[&id]).await?.and_then(|row| Guest::parse(row.get(0))))
}

/// An administrator gave or took this person's role somewhere else: what the Share window had given no longer counts.
pub(crate) async fn forget(tx: &Transaction<'_>, project: &str, account: &str) -> Result<(), Failure> {
    tx.execute("DELETE FROM sam_project_shares WHERE project_id = $1 AND account_id = $2", &[&project, &account]).await?;
    Ok(())
}

/// Somebody who does not see everything may take their own change back only when it was made with what they may see now.
pub(crate) async fn may_undo(tx: &Transaction<'_>, held: &Held, account: &str, project: &str, revision: i64) -> Result<bool, Failure> {
    if held.visibility().is_full() { return Ok(true); }
    Ok(tx.query_opt(
        "SELECT 1 FROM sam_project_shares s JOIN sam_project_revisions r ON r.project_id = s.project_id AND r.revision = $3
         WHERE s.project_id = $1 AND s.account_id = $2 AND r.saved_at >= s.since", &[&project, &account, &revision]).await?.is_some())
}

#[cfg(test)]
#[path = "sharing_tests.rs"]
mod tests;
