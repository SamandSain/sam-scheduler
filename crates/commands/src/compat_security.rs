//! users and security (plan D3). Reads what grants the signed-in user and answers
//! what SAM may show and allow. SAM never edits users, profiles or OBS access, and never
//! reads stored passwords. When permission cannot be established the answer is a refusal.

#[cfg(feature = "local-store")]
use sam_storage::compat_admin::{Grid, TableSet};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const UNVERIFIED: &[&str] = &[
    "UACCESS.access_flag Y/N meaning and the effect of a row with a null wbs_id",
    "PROFPRIV.priv_num values are versioned; SAM maps none of them until a capture names them",
    "RSRCSEC.rsrc_id is a resource root: access to its descendants is assumed",
    "USERS.all_rsrc_access_flag Y grants every resource",
    "OBSPROJ is shown as OBS ownership only; USEROBS membership is outside the D3 table list",
    "restricted cost and code fields follow the global privileges, not a table read here",
];

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Grant {
    pub proj_id: i64,
    pub wbs_id: Option<i64>,
    pub allowed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Identity {
    pub user_id: i64,
    pub user_name: String,
    pub profile_id: Option<i64>,
    pub all_resources: bool,
    /// Global privilege numbers by version, with the standard allow flag.
    pub global_privileges: BTreeMap<i64, bool>,
    pub resource_roots: BTreeSet<i64>,
    pub grants: Vec<Grant>,
    /// OBS ids that own each project (and WBS), from OBSPROJ. Read-only diagnostics.
    pub obs_by_project: BTreeMap<i64, BTreeSet<i64>>,
    /// Tables this database did not have; their rules are then not established.
    pub missing_tables: Vec<String>,
    pub unverified: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Read,
    Write,
}

fn id(grid: &Grid, row: &[Option<String>], name: &str) -> Option<i64> {
    grid.get(row, name)?.trim().parse().ok()
}

fn yes(value: Option<&str>) -> bool {
    matches!(value.map(|v| v.trim().to_ascii_uppercase()).as_deref(), Some("Y" | "1" | "TRUE"))
}

/// Resolve the user by name (case-insensitive) and collect every grant that applies.
pub fn identity(tables: &TableSet, user_name: &str) -> Result<Identity, String> {
    let users = tables.grid("USERS").ok_or("The enterprise database has no USERS table; permission cannot be established")?;
    let matches: Vec<_> = users
.active()
.into_iter()
.filter(|row| users.get(row, "user_name").is_some_and(|name| name.eq_ignore_ascii_case(user_name)))
.collect();
    let row = match matches.as_slice() {
        [row] => *row,
        [] => return Err(format!("The database has no user named {user_name}; permission cannot be established")),
        _ => return Err(format!("The database has more than one user named {user_name}; permission cannot be established")),
    };
    let user_id = id(users, row, "user_id").ok_or("The enterprise user has no user_id")?;
    let profile_id = id(users, row, "prof_id");

    let mut global_privileges = BTreeMap::new();
    if let (Some(profile), Some(grid)) = (profile_id, tables.grid("PROFPRIV")) {
        for r in grid.active() {
            if id(grid, r, "prof_id") == Some(profile) {
                if let Some(number) = id(grid, r, "priv_num") {
                    global_privileges.insert(number, yes(grid.get(r, "allow_flag")));
                }
            }
        }
    }
    let mut resource_roots = BTreeSet::new();
    if let Some(grid) = tables.grid("RSRCSEC") {
        for r in grid.active() {
            if id(grid, r, "user_id") == Some(user_id) {
                resource_roots.extend(id(grid, r, "rsrc_id"));
            }
        }
    }
    let mut grants = Vec::new();
    if let Some(grid) = tables.grid("UACCESS") {
        for r in grid.rows.iter() {
            if id(grid, r, "user_id") == Some(user_id) {
                if let Some(proj_id) = id(grid, r, "proj_id") {
                    grants.push(Grant { proj_id, wbs_id: id(grid, r, "wbs_id"), allowed: yes(grid.get(r, "access_flag")) });
                }
            }
        }
    }
    let mut obs_by_project: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    if let Some(grid) = tables.grid("OBSPROJ") {
        for r in grid.rows.iter() {
            if let (Some(obs), Some(proj)) = (id(grid, r, "obs_id"), id(grid, r, "proj_id")) {
                obs_by_project.entry(proj).or_default().insert(obs);
            }
        }
    }
    Ok(Identity {
        user_id,
        user_name: users.get(row, "user_name").unwrap_or(user_name).to_owned(),
        profile_id,
        all_resources: yes(users.get(row, "all_rsrc_access_flag")),
        global_privileges,
        resource_roots,
        grants,
        obs_by_project,
        missing_tables: tables.missing.clone(),
        unverified: UNVERIFIED.to_vec(),
    })
}

impl Identity {
    /// A project is visible when any of its grants allows access. No grant means no access.
    pub fn may_see_project(&self, proj_id: i64) -> bool {
        self.grants.iter().any(|g| g.proj_id == proj_id && g.allowed)
    }

    /// A WBS-level grant (allow or deny) wins; otherwise the project decision applies.
    pub fn may_see_wbs(&self, proj_id: i64, wbs_id: i64) -> bool {
        self.grants
.iter()
.find(|g| g.proj_id == proj_id && g.wbs_id == Some(wbs_id))
.map_or_else(|| self.may_see_project(proj_id), |g| g.allowed)
    }

    /// `ancestors` are the resource's parent ids up to the root (from the resource hierarchy).
    pub fn may_see_resource(&self, rsrc_id: i64, ancestors: &[i64]) -> bool {
        self.all_resources
            || self.resource_roots.contains(&rsrc_id)
            || ancestors.iter().any(|a| self.resource_roots.contains(a))
    }

    /// Project ids from `all` this user may list.
    pub fn visible_projects(&self, all: &[i64]) -> Vec<i64> {
        all.iter().copied().filter(|p| self.may_see_project(*p)).collect()
    }

    /// Decide an operation. Writing needs project access and a global privilege whose number the
    /// caller has taken from a captured version table (`edit_privilege`); without one SAM refuses.
    pub fn allow(&self, action: Action, proj_id: i64, edit_privilege: Option<i64>) -> Result<(), String> {
        if !self.missing_tables.is_empty() {
            return Err(format!("Permission cannot be established: missing {}", self.missing_tables.join(", ")));
        }
        if !self.may_see_project(proj_id) {
            return Err(format!("The database grants {} no access to project {proj_id}", self.user_name));
        }
        if action == Action::Read {
            return Ok(());
        }
        match edit_privilege {
            None => Err("No captured privilege number is known for this edit; SAM refuses it".into()),
            Some(number) if self.global_privileges.get(&number) == Some(&true) => Ok(()),
            Some(number) => Err(format!("The profile {:?} does not allow privilege {number}", self.profile_id)),
        }
    }
}
