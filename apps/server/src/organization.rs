//! The organization of a company in Sam&Sain Cloud: groups inside groups (divisions, offices, teams), each with who leads it, its
//! people and its projects. Somebody in a group opens its projects and those of the groups inside it, and loses them when they
//! leave it. The page is the cloud site's; it asks here with the person's own sign-in.
//!
//! Nothing of its own is kept. A group is an element of the OBS (obs.rs), a project is in the group it names as its responsible
//! manager, and a person's place is an OBS assignment (global_security.rs), so SAM's own windows show and change the same things,
//! and access follows as it always has. An administrator changes everything; whoever leads a group looks after its people and
//! after all of the groups inside it.
use crate::{authz::{self, authorize_active_for_write, authorize_admin}, error::Failure, global_security, identity::record_audit, obs, seats, store::{Account, Store, xer_sources}, team_access};
use sam_domain::{global_security::{Settings, UserObs, ancestors}, obs::{Directory, Node}, workspace::ProjectState};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::{IsolationLevel, Transaction};

/// The profile of whoever leads a group: everything an editor may do.
pub(crate) const LEAD: &str = "Group lead";
const DEEPEST: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Role { Lead, Planner, Viewer }

const PROFILES: [(&str, Role, bool); 5] = [
    (LEAD, Role::Lead, true), ("Editor", Role::Planner, true), ("Editor, costs hidden", Role::Planner, false),
    ("Viewer who comments", Role::Viewer, true), ("Viewer who comments, costs hidden", Role::Viewer, false),
];

/// The profiles a place in a group brings. When an account becomes one that only looks, these change with it.
pub(crate) fn profiles() -> Vec<&'static str> { PROFILES.iter().map(|p| p.0).collect() }

fn profile(role: Role, costs: bool) -> &'static str {
    PROFILES.iter().find(|(_, r, c)| *r == role && (*c == costs || role == Role::Lead)).map_or(LEAD, |(name, ..)| *name)
}

#[derive(Debug, Serialize)]
pub(crate) struct Organization {
    you: String,
    admin: bool,
    /// The whole team opens every project, whatever group it is in (team_access.rs).
    everybody: bool,
    groups: Vec<Group>,
    people: Vec<Person>,
    projects: Vec<Project>,
}

#[derive(Debug, Serialize)]
struct Group {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    inside: Option<String>,
    people: Vec<Place>,
    /// How many projects are in this very group, those the person who asks cannot open included.
    projects: usize,
    /// Whoever asks may change its people, and what is inside it.
    yours: bool,
}

#[derive(Debug, Serialize)]
struct Place {
    account: String,
    /// None for a profile somebody chose in SAM's own window; `profile` says which.
    role: Option<Role>,
    costs: bool,
    profile: String,
}

#[derive(Debug, Serialize)]
struct Person {
    account: String,
    name: String,
    /// Has a viewer's place in the plan, so can only look.
    viewer: bool,
    admin: bool,
    /// Projects given to this person alone, which no group takes away.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    own: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Project {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Change {
    AddGroup { name: String, inside: Option<String> },
    RenameGroup { group: String, name: String },
    MoveGroup { group: String, inside: Option<String> },
    RemoveGroup { group: String },
    /// Puts somebody in a group or changes what they do there.
    Person { account: String, group: String, role: Role, #[serde(default)] costs: bool },
    RemovePerson { account: String, group: String },
    MovePerson { account: String, from: String, to: String },
    Project { project: String, group: Option<String> },
}

fn invalid(text: impl Into<String>) -> Failure { Failure::Invalid(text.into()) }

/// What decides who may change what: the groups, the places of people in them, and whether the person who asks is an administrator.
struct Standing { directory: Directory, settings: Settings, you: String, admin: bool }

impl Standing {
    async fn read(tx: &Transaction<'_>, account: &Account, lock: bool) -> Result<Self, Failure> {
        let admin = match authorize_admin(tx, account, lock).await { Ok(()) => true, Err(Failure::AdminRequired) => false, Err(other) => return Err(other) };
        Ok(Self { directory: obs::load_directory(tx).await?, settings: global_security::load(tx, lock).await?, you: account.id.clone(), admin })
    }

    fn leads(&self, group: &str) -> bool { self.settings.user_obs.iter().any(|u| u.account == self.you && u.obs == group && u.profile == LEAD) }

    /// Leads the group itself or one it is inside of.
    fn looks_after(&self, group: &str) -> bool { self.admin || ancestors(&self.directory, group).iter().any(|id| self.leads(id)) }

    /// Decides over the group itself: an administrator, or whoever leads a group it is inside of.
    fn above(&self, group: &str) -> bool { self.admin || ancestors(&self.directory, group).iter().skip(1).any(|id| self.leads(id)) }

    fn group(&self, id: &str) -> Result<&Node, Failure> { self.directory.nodes.get(id).ok_or_else(|| invalid("That group is not there any more. Look at the page again.")) }

    fn require(&self, may: bool, text: &str) -> Result<(), Failure> { if may { Ok(()) } else { Err(invalid(text)) } }

    fn place(&self, account: &str, group: &str) -> Option<&UserObs> { self.settings.user_obs.iter().find(|u| u.account == account && u.obs == group) }

    /// A name for a new group that no other in the same place has.
    fn free_name(&self, name: &str, inside: Option<&str>, but: Option<&str>) -> Result<String, Failure> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() || name.len() > 100 || name.chars().any(char::is_control) { return Err(invalid("Give the group a name of up to 100 characters.")); }
        if self.directory.nodes.iter().any(|(id, n)| Some(id.as_str()) != but && n.parent.as_deref() == inside && n.name.to_lowercase() == name.to_lowercase()) {
            return Err(invalid(format!("There is a group called {name} here already.")));
        }
        Ok(name)
    }

    /// An ID people can read in SAM's own window: TORONTO-OFFICE.
    fn new_id(&self, name: &str) -> String {
        let plain: String = name.to_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let plain = plain.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
        let plain: String = if plain.is_empty() { "GROUP".into() } else { plain.chars().take(30).collect() };
        (1..).map(|n| if n == 1 { plain.clone() } else { format!("{plain}-{n}") }).find(|id| !self.directory.nodes.contains_key(id)).unwrap_or(plain)
    }
}

/// Who is on the team: no guests, no deleted or switched-off accounts, none that only looks after the server.
async fn team(tx: &Transaction<'_>) -> Result<Vec<Person>, Failure> {
    let rows = tx.query(
        "SELECT a.account_id, coalesce(nullif(btrim(i.display_name), ''), a.account_id), coalesce(s.seat = 'viewer', false), EXISTS (SELECT 1 FROM sam_admins d WHERE d.account_id = a.account_id),
                ARRAY(SELECT m.project_id FROM sam_project_memberships m WHERE m.account_id = a.account_id AND m.granted_by_obs IS NULL ORDER BY m.project_id)
         FROM sam_accounts a LEFT JOIN sam_account_info i USING (account_id) LEFT JOIN sam_account_seats s USING (account_id)
         WHERE a.deleted_at IS NULL AND NOT a.disabled AND NOT (lower(a.account_id) = ANY($1)) AND NOT EXISTS (SELECT 1 FROM sam_guests g WHERE g.account_id = a.account_id)
         ORDER BY lower(coalesce(nullif(btrim(i.display_name), ''), a.account_id)), a.account_id", &[&seats::exempt()]).await?;
    Ok(rows.iter().map(|row| Person { account: row.get(0), name: row.get(1), viewer: row.get(2), admin: row.get(3), own: row.get(4) }).collect())
}

/// A person whose account becomes one that only looks keeps their groups and only looks there too.
pub(crate) async fn became_viewer(tx: &Transaction<'_>, id: &str, actor: &str) -> Result<(), Failure> {
    let mut settings = global_security::load(tx, true).await?;
    let mine: Vec<UserObs> = settings.user_obs.iter().filter(|u| u.account == id && PROFILES.iter().any(|(name, role, _)| *name == u.profile && *role != Role::Viewer)).cloned().collect();
    if mine.is_empty() { return Ok(()); }
    for was in mine {
        let costs = PROFILES.iter().any(|(name, _, costs)| *name == was.profile && *costs);
        settings.user_obs.remove(&was);
        settings.user_obs.insert(UserObs { profile: profile(Role::Viewer, costs).into(), ..was });
    }
    settings.revision += 1;
    global_security::save(tx, &settings, actor).await?;
    global_security::sync(tx, None).await
}

/// The one group whose schedules this person makes, for a new project that names none.
pub(crate) async fn own_group(tx: &Transaction<'_>, account: &str) -> Result<Option<String>, Failure> {
    let settings = global_security::load(tx, false).await?;
    let mut mine = settings.user_obs.into_iter().filter(|u| u.account == account && PROFILES.iter().any(|(name, role, _)| *name == u.profile && *role != Role::Viewer));
    Ok(match (mine.next(), mine.next()) { (Some(one), None) => Some(one.obs), _ => None })
}

impl Store {
    pub(crate) async fn groups(&self) -> Result<Directory, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        let found = obs::load_directory(&tx).await?;
        tx.commit().await?;
        Ok(found)
    }

    pub(crate) async fn organization(&self, account: &Account) -> Result<Organization, Failure> {
        let catalog = self.project_catalog(account).await?;
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authz::authorize_active(&tx, account).await?;
        let standing = Standing::read(&tx, account, false).await?;
        let mut within: BTreeMap<String, usize> = BTreeMap::new();
        for group in global_security::managers(&tx).await?.into_values() { *within.entry(group).or_default() += 1; }
        let mut people = team(&tx).await?;
        tx.commit().await?;
        // Whoever is neither an administrator nor leads a group sees the groups they are in, and what these are inside of.
        let seen: BTreeSet<&String> = standing.directory.nodes.keys().filter(|id| standing.looks_after(id) || standing.place(&account.id, id).is_some()).collect();
        let shown: BTreeSet<String> = seen.iter().flat_map(|id| ancestors(&standing.directory, id)).collect();
        let on_team: BTreeSet<String> = people.iter().map(|p| p.account.clone()).collect();
        let mut nodes: Vec<(&String, &Node)> = standing.directory.nodes.iter().filter(|(id, _)| shown.contains(*id)).collect();
        nodes.sort_by(|(a, m), (b, n)| (m.seq, m.name.to_lowercase(), a).cmp(&(n.seq, n.name.to_lowercase(), b)));
        let groups: Vec<Group> = nodes.into_iter().map(|(id, node)| Group {
            id: id.clone(), name: node.name.clone(), inside: node.parent.clone(), yours: standing.looks_after(id),
            projects: if seen.contains(id) { within.get(id).copied().unwrap_or(0) } else { 0 },
            people: standing.settings.user_obs.iter().filter(|u| &u.obs == id && seen.contains(id) && on_team.contains(&u.account)).map(|u| {
                let known = PROFILES.iter().find(|(name, ..)| *name == u.profile);
                Place { account: u.account.clone(), role: known.map(|k| k.1), costs: known.is_none_or(|k| k.2), profile: u.profile.clone() }
            }).collect(),
        }).collect();
        if !groups.iter().any(|g| g.yours) && !standing.admin {
            let named: BTreeSet<&str> = groups.iter().flat_map(|g| g.people.iter().map(|p| p.account.as_str())).chain([account.id.as_str()]).collect();
            people.retain(|p| named.contains(p.account.as_str()));
        }
        if !standing.admin { for p in &mut people { p.own.clear(); } }
        let projects = catalog.projects.into_iter().map(|p| Project { id: p.id, name: p.name, group: p.manager.filter(|m| standing.directory.nodes.contains_key(m)) }).collect();
        Ok(Organization { you: account.id.clone(), admin: standing.admin, everybody: team_access::on(), groups, people, projects })
    }

    pub(crate) async fn change_organization(&self, account: &Account, change: &Change) -> Result<Organization, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        // Accounts first, and who may do what before the groups, as everywhere that changes several of them: in another order this and
        // somebody's import wait for each other for ever.
        for lock in [crate::accounts::ACCOUNT_LOCK, global_security::LOCK, obs::LOCK] { tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&lock]).await?; }
        authorize_active_for_write(&tx, account).await?;
        let mut standing = Standing::read(&tx, account, true).await?;
        match change {
            Change::Project { project, group } => self.move_project(&tx, account, &standing, project, group.as_deref()).await?,
            Change::Person { .. } | Change::RemovePerson { .. } | Change::MovePerson { .. } => {
                change_people(&tx, account, &mut standing, change).await?;
                standing.settings.revision += 1;
                standing.settings.validate().map_err(Failure::Invalid)?;
                global_security::save(&tx, &standing.settings, &account.id).await?;
                global_security::sync(&tx, None).await?;
            }
            _ => {
                let used = global_security::managers(&tx).await?;
                if change_groups(&mut standing, change, &used)? {
                    standing.settings.revision += 1;
                    global_security::save(&tx, &standing.settings, &account.id).await?;
                }
                standing.directory.revision += 1;
                standing.directory.validate().map_err(Failure::Invalid)?;
                obs::save_obs(&tx, account, &standing.directory).await?;
            }
        }
        tx.commit().await?;
        drop(client);
        self.organization(account).await
    }

    /// The project's next version names the group. Nothing else in it changes, and nothing has to be calculated again.
    async fn move_project(&self, tx: &Transaction<'_>, account: &Account, standing: &Standing, project: &str, group: Option<&str>) -> Result<(), Failure> {
        if let Some(group) = group { standing.group(group)?; }
        let row = tx.query_opt("SELECT head_revision, converted_into IS NOT NULL FROM sam_projects WHERE project_id = $1 FOR UPDATE", &[&project]).await?.ok_or(Failure::NotFound)?;
        let revision: i64 = row.get(0);
        if row.get(1) { return Err(invalid("This project became a baseline of another one, so it is in no group.")); }
        let payload: Vec<u8> = tx.query_one("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project, &revision]).await?.get(0);
        let mut state: ProjectState = serde_json::from_slice(&xer_sources::materialize(tx, &payload).await?)?;
        let mut record = sam_domain::project_record::effective(&state.document);
        let now = record.responsible_managers.get("project").filter(|id| standing.directory.nodes.contains_key(*id)).cloned();
        if now.as_deref() == group { return Ok(()); }
        if !standing.admin {
            // Between groups they look after; one that is in no group only if they work on it.
            if now.is_none() { authz::authorize_project(tx, account, project, authz::Privilege::EditActivities, true).await?; }
            standing.require(now.as_deref().is_none_or(|id| standing.looks_after(id)) && group.is_some_and(|id| standing.looks_after(id)), "You can move projects between the groups you lead. For any other, ask an administrator.")?;
        }
        crate::checkout::require_unlocked(tx, project, account).await?;
        match group { Some(group) => record.responsible_managers.insert("project".into(), group.to_owned()), None => record.responsible_managers.remove("project") };
        state.document.project_record = Some(record);
        let next = revision.checked_add(1).ok_or(Failure::Invariant("Project revisions exhausted."))?;
        tx.execute("UPDATE sam_projects SET head_revision = $2 WHERE project_id = $1", &[&project, &next]).await?;
        xer_sources::insert_revision(tx, project, next, &serde_json::to_vec(&state)?, &state, Some(&account.id)).await?;
        crate::agents::attribute(tx, account, project, next).await?;
        global_security::sync(tx, Some((project, &state))).await
    }
}

async fn change_people(tx: &Transaction<'_>, account: &Account, standing: &mut Standing, change: &Change) -> Result<(), Failure> {
    let (who, out, into) = match change {
        Change::Person { account, group, role, costs } => (account, None, Some((group, Some((*role, *costs))))),
        Change::RemovePerson { account, group } => (account, Some(group), None),
        Change::MovePerson { account, from, to } => (account, Some(from), Some((to, None))),
        _ => return Err(Failure::Invariant("Not a change of people.")),
    };
    let person = team(tx).await?.into_iter().find(|p| &p.account == who).ok_or_else(|| invalid("That person is not on the team any more. Look at the page again."))?;
    const LEADS: &str = "Who leads a group is decided by an administrator, or by whoever leads the group it is inside of.";
    const NOT_YOURS: &str = "You can change the people of the groups you lead. For any other, ask an administrator.";
    let mut was = None;
    if let Some(from) = out {
        standing.group(from)?;
        standing.require(standing.looks_after(from), NOT_YOURS)?;
        let place = standing.place(who, from).cloned().ok_or_else(|| invalid(format!("{} is not in that group any more.", person.name)))?;
        standing.require(place.profile != LEAD || standing.above(from), LEADS)?;
        standing.settings.user_obs.remove(&place);
        was = Some(place.profile);
    }
    if let Some((to, wanted)) = into {
        standing.group(to)?;
        standing.require(standing.looks_after(to), NOT_YOURS)?;
        let now = standing.place(who, to).cloned();
        if now.is_some() && wanted.is_none() { return Err(invalid(format!("{} is in that group already.", person.name))); }
        // Somebody moved does the same in the next group, but leads it only when that is said.
        let next = match wanted {
            Some((role, costs)) => profile(role, costs).to_owned(),
            None => match was { Some(p) if p == LEAD => profile(Role::Planner, true).to_owned(), Some(p) => p, None => return Err(Failure::Invariant("Nobody was moved.")) },
        };
        standing.require((next != LEAD && now.as_ref().is_none_or(|u| u.profile != LEAD)) || standing.above(to), LEADS)?;
        if person.viewer && !PROFILES.iter().any(|(name, role, _)| *name == next && *role == Role::Viewer) {
            return Err(Failure::ViewerSeat(format!("{} has a place that only looks. Change that on the Team page first.", person.name)));
        }
        if next == LEAD {
            tx.execute("INSERT INTO sam_security_profiles (profile_name, builtin, privileges) SELECT $1, true, privileges FROM sam_security_profiles WHERE profile_name = 'Editor' ON CONFLICT DO NOTHING", &[&LEAD]).await?;
        }
        if let Some(now) = now { standing.settings.user_obs.remove(&now); }
        standing.settings.user_obs.insert(UserObs { account: who.clone(), obs: to.clone(), profile: next });
    }
    let revision: i64 = tx.query_one("SELECT revision FROM sam_accounts WHERE account_id = $1", &[who]).await?.get(0);
    record_audit(tx, &account.id, who, "organization", revision, revision, "Changed a person's place in the organization.").await
}

/// Whether the places of people changed as well.
fn change_groups(standing: &mut Standing, change: &Change, projects: &BTreeMap<String, String>) -> Result<bool, Failure> {
    const NOT_YOURS: &str = "You can change what is inside the groups you lead. For any other, ask an administrator.";
    let last = |standing: &Standing, inside: Option<&str>| standing.directory.nodes.values().filter(|n| n.parent.as_deref() == inside).map(|n| n.seq).max().unwrap_or(0).saturating_add(10);
    match change {
        Change::AddGroup { name, inside } => {
            if let Some(inside) = inside {
                standing.group(inside)?;
                if ancestors(&standing.directory, inside).len() >= DEEPEST { return Err(invalid(format!("Groups go {DEEPEST} deep at most."))); }
            }
            standing.require(inside.as_deref().map_or(standing.admin, |id| standing.looks_after(id)), NOT_YOURS)?;
            let name = standing.free_name(name, inside.as_deref(), None)?;
            let node = Node { name: name.clone(), description: String::new(), parent: inside.clone(), seq: last(standing, inside.as_deref()) };
            let id = standing.new_id(&name);
            standing.directory.nodes.insert(id, node);
        }
        Change::RenameGroup { group, name } => {
            let inside = standing.group(group)?.parent.clone();
            standing.require(standing.above(group), NOT_YOURS)?;
            let name = standing.free_name(name, inside.as_deref(), Some(group))?;
            if let Some(node) = standing.directory.nodes.get_mut(group) { node.name = name; }
        }
        Change::MoveGroup { group, inside } => {
            let name = standing.group(group)?.name.clone();
            if let Some(inside) = inside {
                standing.group(inside)?;
                if ancestors(&standing.directory, inside).contains(group) { return Err(invalid("A group cannot be inside itself.")); }
            }
            standing.require(standing.above(group) && inside.as_deref().map_or(standing.admin, |id| standing.looks_after(id)), NOT_YOURS)?;
            standing.free_name(&name, inside.as_deref(), Some(group))?;
            let seq = last(standing, inside.as_deref());
            if let Some(node) = standing.directory.nodes.get_mut(group) { node.parent.clone_from(inside); node.seq = seq; }
        }
        Change::RemoveGroup { group } => {
            standing.group(group)?;
            standing.require(standing.above(group), NOT_YOURS)?;
            if standing.directory.nodes.values().any(|n| n.parent.as_ref() == Some(group)) { return Err(invalid("There are groups inside this one. Move or remove them first.")); }
            let left = projects.values().filter(|g| *g == group).count();
            if left > 0 { return Err(invalid(format!("{} in this group. Move {} to another first.", if left == 1 { "One project is".into() } else { format!("{left} projects are") }, if left == 1 { "it" } else { "them" }))); }
            standing.directory.nodes.remove(group);
            standing.directory.eps_managers.retain(|_, g| g != group);
            let before = standing.settings.user_obs.len();
            standing.settings.user_obs.retain(|u| &u.obs != group);
            return Ok(standing.settings.user_obs.len() != before);
        }
        _ => return Err(Failure::Invariant("Not a change of groups.")),
    }
    Ok(false)
}
