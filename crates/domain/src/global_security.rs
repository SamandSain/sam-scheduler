//! Global security profiles and user OBS assignments (ADMINISTRATION-001, ADMINISTRATION-002) for SAM's
//! shared server, after the standard Admin > Security Profiles (global) and Admin > Users > Project
//! Access. The 22.12 release's PROFILE table ships the global
//! profiles <Admin Superuser>, <No Global Privileges>, View Global Data, Resource Manager, Edit Admin &
//! Config Data, All Except Users & Profiles, Administrator and Enter Time; USEROBS assigns a user to an
//! OBS element with a project security profile, which gives that profile on every project whose
//! responsible manager is that element or one below it. A standalone file has no accounts and no global
//! profiles.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const IMPORT_XLSX: &str = "import_xlsx";
pub const EDIT_PROJECT_TEMPLATES: &str = "edit_project_exchange_templates";
pub const EDIT_EXCEL_TEMPLATES: &str = "edit_excel_templates";
pub const EDIT_LEGACY_TEMPLATES: &str = "edit_exchange_templates_25_12";
/// timesheet rights in its timesheet approval settings (unverified equivalence).
pub const IMPORT_TIMESHEETS: &str = "import_timesheets";

/// SAM's global privileges, named after the standard, each guarding the administration area SAM has for it.
pub const GLOBAL_PRIVILEGES: &[(&str, &str)] = &[
    (crate::cpp::MANAGE, "Add/Edit/Delete CPP Templates"),
    ("edit_users", "Add/Edit/Delete Users"),
    ("edit_security_profiles", "Add/Edit/Delete Security Profiles"),
    ("edit_obs", "Add/Edit/Delete OBS"),
    ("edit_global_codes", "Add/Edit/Delete Global and EPS Codes"),
    ("edit_global_calendars", "Add/Edit/Delete Global Calendars"),
    ("edit_currencies", "Add/Edit/Delete Currencies"),
    ("edit_admin_categories", "Edit Admin Categories"),
    ("edit_admin_preferences", "Edit Admin Preferences"),
    ("edit_funding_sources", "Add/Edit/Delete Funding Sources"),
    ("edit_global_layouts", "Add/Edit/Delete Global Layouts"),
    ("edit_global_change_specifications", "Add/Edit/Delete Global Change Specifications for All Users"),
    ("edit_job_services", "Add/Edit/Delete Job Services"),
    (IMPORT_XLSX, "Import XLSX"),
    (EDIT_PROJECT_TEMPLATES, "Add/Edit/Delete Microsoft Templates"),
    (EDIT_EXCEL_TEMPLATES, "Add/Edit/Delete Excel Templates"),
    (EDIT_LEGACY_TEMPLATES, "Add/Edit/Delete Microsoft and Excel Templates (25.10?25.12 compatibility)"),
    (IMPORT_TIMESHEETS, "Import Timesheets from enterprise"),
];

pub const ADMIN_SUPERUSER: &str = "<Admin Superuser>";
pub const NO_GLOBAL_PRIVILEGES: &str = "<No Global Privileges>";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalProfile {
    /// Every global privilege, now and later.
    #[serde(default)]
    pub superuser: bool,
    #[serde(default)]
    pub privileges: BTreeSet<String>,
}

/// A user's place in the OBS with the project security profile it brings (USEROBS).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserObs {
    pub account: String,
    pub obs: String,
    pub profile: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub revision: i64,
    pub profiles: BTreeMap<String, GlobalProfile>,
    /// Account -> global profile name; an account not listed has <No Global Privileges>.
    #[serde(default)]
    pub accounts: BTreeMap<String, String>,
    #[serde(default)]
    pub user_obs: BTreeSet<UserObs>,
}

impl Default for Settings {
    /// The standard shipped global profiles with SAM's privileges.
    fn default() -> Self {
        // Newer privileges (spreadsheet exchange and templates, CPP templates) are not in the shipped profiles.
        let all: BTreeSet<String> = GLOBAL_PRIVILEGES.iter().map(|p| p.0)
.filter(|id| ![IMPORT_XLSX, EDIT_PROJECT_TEMPLATES, EDIT_EXCEL_TEMPLATES, EDIT_LEGACY_TEMPLATES, crate::cpp::MANAGE].contains(id))
.map(str::to_owned).collect();
        let without = |skip: &[&str]| all.iter().filter(|p| !skip.contains(&p.as_str())).cloned().collect::<BTreeSet<_>>();
        let of = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        let profiles = BTreeMap::from([
            (ADMIN_SUPERUSER.to_string(), GlobalProfile { superuser: true, privileges: BTreeSet::new() }),
            (NO_GLOBAL_PRIVILEGES.to_string(), GlobalProfile::default()),
            ("View Global Data".to_string(), GlobalProfile::default()),
            ("Resource Manager".to_string(), GlobalProfile { superuser: false, privileges: of(&["edit_global_calendars"]) }),
            (
                "Edit Admin & Config Data".to_string(),
                GlobalProfile {
                    superuser: false,
                    privileges: of(&[
                        "edit_obs", "edit_global_codes", "edit_global_calendars", "edit_currencies", "edit_admin_categories",
                        "edit_admin_preferences", "edit_funding_sources", "edit_global_layouts",
                    ]),
                },
),
            ("All Except Users & Profiles".to_string(), GlobalProfile { superuser: false, privileges: without(&["edit_users", "edit_security_profiles"]) }),
            ("Administrator".to_string(), GlobalProfile { superuser: false, privileges: all.clone() }),
            ("Enter Time".to_string(), GlobalProfile::default()),
        ]);
        Self { revision: 0, profiles, accounts: BTreeMap::new(), user_obs: BTreeSet::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    /// Profiles to add or replace.
    #[serde(default)]
    pub profiles: BTreeMap<String, GlobalProfile>,
    #[serde(default)]
    pub remove_profiles: Vec<String>,
    /// Account -> global profile name, or `null` for <No Global Privileges>.
    #[serde(default)]
    pub accounts: BTreeMap<String, Option<String>>,
    #[serde(default)]
    pub add_user_obs: Vec<UserObs>,
    #[serde(default)]
    pub remove_user_obs: Vec<UserObs>,
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        let known: BTreeSet<&str> = GLOBAL_PRIVILEGES.iter().map(|p| p.0).collect();
        if !self.profiles.get(ADMIN_SUPERUSER).is_some_and(|p| p.superuser) {
            return Err(format!("{ADMIN_SUPERUSER} must stay and stay a superuser"));
        }
        for (name, p) in &self.profiles {
            if name.trim().is_empty() || name.len() > 100 || name.chars().any(char::is_control) {
                return Err("A global profile name is 1 to 100 characters".into());
            }
            if let Some(bad) = p.privileges.iter().find(|x| !known.contains(x.as_str())) {
                return Err(format!("Global profile {name}: unknown privilege {bad}"));
            }
        }
        for (account, profile) in &self.accounts {
            if !self.profiles.contains_key(profile) {
                return Err(format!("Account {account}: global profile {profile} does not exist"));
            }
        }
        let mut per_obs = BTreeSet::new();
        for u in &self.user_obs {
            if u.account.is_empty() || u.obs.is_empty() || u.profile.is_empty() {
                return Err("A user OBS assignment names an account, an OBS element and a project profile".into());
            }
            if !per_obs.insert((u.account.clone(), u.obs.clone())) {
                return Err(format!("Account {} is assigned to OBS element {} twice", u.account, u.obs));
            }
        }
        Ok(())
    }

    /// Apply a change. `accounts` and `project_profiles` are what exist on the server, `obs` the OBS element IDs.
    pub fn apply(
        &self,
        change: &Change,
        accounts: &BTreeSet<String>,
        project_profiles: &BTreeSet<String>,
        obs: &BTreeSet<String>,
) -> Result<Settings, String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "The global security settings changed since they were read (revision {} now, {} expected). Read them again.",
                self.revision, change.expected_revision
));
        }
        let mut next = self.clone();
        for name in &change.remove_profiles {
            if name == ADMIN_SUPERUSER {
                return Err(format!("{ADMIN_SUPERUSER} cannot be deleted"));
            }
            if next.profiles.remove(name).is_none() {
                return Err(format!("Global profile {name} does not exist"));
            }
            if let Some((account, _)) = next.accounts.iter().find(|(_, p)| *p == name) {
                return Err(format!("Global profile {name} is assigned to {account}; assign another first"));
            }
        }
        for (name, p) in &change.profiles {
            next.profiles.insert(name.clone(), p.clone());
        }
        for (account, profile) in &change.accounts {
            if !accounts.contains(account) {
                return Err(format!("Account {account} does not exist"));
            }
            match profile {
                Some(p) if p != NO_GLOBAL_PRIVILEGES => {
                    next.accounts.insert(account.clone(), p.clone());
                }
                _ => {
                    next.accounts.remove(account);
                }
            }
        }
        for u in &change.remove_user_obs {
            if !next.user_obs.remove(u) {
                return Err(format!("Account {} has no assignment to OBS element {} with {}", u.account, u.obs, u.profile));
            }
        }
        for u in &change.add_user_obs {
            if !accounts.contains(&u.account) {
                return Err(format!("Account {} does not exist", u.account));
            }
            if !obs.contains(&u.obs) {
                return Err(format!("OBS element {} does not exist", u.obs));
            }
            if !project_profiles.contains(&u.profile) {
                return Err(format!("Project security profile {} does not exist", u.profile));
            }
            next.user_obs.insert(u.clone());
        }
        next.revision = self.revision + 1;
        next.validate()?;
        Ok(next)
    }

    /// Whether `account` holds `privilege` (or is a superuser) by its global profile.
    pub fn allows(&self, account: &str, privilege: Option<&str>) -> bool {
        let Some(profile) = self.accounts.get(account).and_then(|p| self.profiles.get(p)) else {
            return false;
        };
        profile.superuser || privilege.is_some_and(|x| profile.privileges.contains(x))
    }

    /// The project profile `account` gets on a project whose responsible manager is `manager`, from its
    /// OBS assignments: the assignment at the nearest element at or above the manager. `ancestors` lists the
    /// manager first, then each parent.
    pub fn obs_profile(&self, account: &str, ancestors: &[String]) -> Option<(String, String)> {
        for element in ancestors {
            if let Some(u) = self.user_obs.iter().find(|u| u.account == account && &u.obs == element) {
                return Some((u.obs.clone(), u.profile.clone()));
            }
        }
        None
    }
}

/// The manager first, then each parent, in an OBS directory.
pub fn ancestors(obs: &crate::obs::Directory, manager: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = Some(manager.to_string());
    while let Some(id) = at {
        if out.contains(&id) || !obs.nodes.contains_key(&id) {
            break;
        }
        at = obs.nodes[&id].parent.clone();
        out.push(id);
    }
    out
}
