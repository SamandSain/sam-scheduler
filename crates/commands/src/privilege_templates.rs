//! SAM privilege templates and what a reader's access shows (ADMINISTRATION-002 part 3, SAM-only).
//!
//! These are SAM's own specification for the shared server. They are not global profiles and not project
//! security profiles, and they claim no parity. Two small, pure pieces live here so the desktop and the
//! command line say the same words:
//!
//! * Templates: named starting points for a new SAM security profile ("Scheduler", "Cost controller"...).
//!   A template only names privilege and access-item ids; the administrator still reviews and commits the
//!   profile through the server's Preview, and the server stays the only authority on what a profile holds.
//! * Reader access: what the server told this client about the account's own profile on the open project
//!   (headers `sam-project-access` and `sam-resource-roots`), which modules that leaves visible, and the
//!   plain-words notice that says what a reader without an item does not see. The notice is display only:
//!   hiding a screen is a convenience, the server's refusals and redaction are the protection.
use sam_domain::privileges::AccessItem;
use std::collections::BTreeSet;

/// Response header with the comma-separated privilege and access-item ids the account's profile holds.
pub const ACCESS_HEADER: &str = "sam-project-access";
/// Response header with `all` or the number of resources the grant is limited to.
pub const ROOTS_HEADER: &str = "sam-resource-roots";

/// One starting point for a profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub purpose: &'static str,
    /// Privilege and access-item ids, in the order the server lists them.
    pub ids: &'static [&'static str],
}

pub const TEMPLATES: [Template; 6] = [
    Template {
        id: "reader",
        name: "Reader",
        purpose: "Looks at the schedule, resources and costs; changes nothing.",
        ids: &["view", "see_costs", "see_proficiency", "see_resources"],
    },
    Template {
        id: "reader_without_costs",
        name: "Reader without costs",
        purpose: "Looks at the schedule and resources; prices, costs, expenses and finance are removed from everything the account reads.",
        ids: &["view", "see_proficiency", "see_resources"],
    },
    Template {
        id: "scheduler",
        name: "Scheduler",
        purpose: "Plans and schedules the project, keeps baselines and shared layouts; sees resources but not costs.",
        ids: &["view", "edit_activities", "schedule", "edit_baselines", "edit_layouts", "see_resources", "post_comments"],
    },
    Template {
        id: "resource_manager",
        name: "Resource manager",
        purpose: "Edits resources, availability and assignments with their proficiency; no costs.",
        ids: &["view", "edit_resources", "see_proficiency", "see_resources", "post_comments"],
    },
    Template {
        id: "cost_controller",
        name: "Cost controller",
        purpose: "Edits costs and finance and sees them, with the resources they belong to.",
        ids: &["view", "edit_costs", "see_costs", "see_resources", "post_comments"],
    },
    Template {
        id: "code_steward",
        name: "Code steward",
        purpose: "Maintains codes and user-defined fields, including secure code types.",
        ids: &["view", "edit_codes", "edit_secure_codes", "see_resources", "post_comments"],
    },
];

pub fn template(id: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.id == id)
}

/// What a template gives against one server's privilege list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// The ids to tick, in the order the server offered them.
    pub chosen: Vec<String>,
    /// Template ids this server does not offer (an older server); they are left out and named to the administrator.
    pub not_offered: Vec<String>,
}

/// Choose the template's ids among the ids the server offered. Nothing the server did not offer is ever sent.
pub fn apply(template: &Template, offered: &[String]) -> Applied {
    let chosen = offered.iter().filter(|id| template.ids.contains(&id.as_str())).cloned().collect();
    let not_offered = template.ids.iter().filter(|id| !offered.iter().any(|o| o == *id)).map(|id| (*id).to_owned()).collect();
    Applied { chosen, not_offered }
}

/// Mistakes a profile with these ids would be refused for by the server (profiles.rs): it must hold `view`, and
/// `edit_secure_codes` needs `edit_codes`. Checked here so the administrator hears it before Review Changes.
pub fn problems(ids: &[String]) -> Vec<String> {
    let has = |id: &str| ids.iter().any(|i| i == id);
    let mut out = Vec::new();
    if !has("view") {
        out.push("A profile must include view: an account that cannot view a project cannot be granted it.".to_owned());
    }
    if has("edit_secure_codes") && !has("edit_codes") {
        out.push("Editing secure codes needs the privilege to edit codes in the same profile.".to_owned());
    }
    out
}

/// Combinations the server accepts but that leave the account working blind. Shown beside the checkboxes.
pub fn cautions(ids: &[String]) -> Vec<String> {
    let has = |id: &str| ids.iter().any(|i| i == id);
    let mut out = Vec::new();
    if has("edit_costs") && !has("see_costs") {
        out.push("Can edit costs and finance but not see them: every price, cost and expense is removed from what the account reads.".to_owned());
    }
    if has("edit_resources") && !has("see_resources") {
        out.push("Can edit resources but not see them: the Resources module shows nothing.".to_owned());
    }
    if has("post_comments") && !has("view") {
        out.push("Can post comments without viewing the project.".to_owned());
    }
    out
}

/// A part of the product a profile may hide completely. These are the three access items that remove data from a
/// reader's answers (domain `privileges::Visibility`); the other items and the eight privileges gate changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Module {
    Resources,
    Costs,
    Proficiency,
}

impl Module {
    pub const ALL: [Module; 3] = [Self::Resources, Self::Costs, Self::Proficiency];

    pub fn item(self) -> AccessItem {
        match self {
            Self::Resources => AccessItem::SeeResources,
            Self::Costs => AccessItem::SeeCosts,
            Self::Proficiency => AccessItem::SeeProficiency,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Resources => "Resources",
            Self::Costs => "Costs and finance",
            Self::Proficiency => "Proficiency",
        }
    }

    /// What a reader without this module does not see.
    pub fn hides(self) -> &'static str {
        match self {
            Self::Resources => "resources, their assignments and details",
            Self::Costs => "prices, costs, expenses and finance",
            Self::Proficiency => "resource proficiency and role-assignment minimums",
        }
    }
}

/// What the account's own profile holds on the open shared project, as the server's headers say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderAccess {
    ids: BTreeSet<String>,
    /// `None` when every resource is visible, otherwise how many resources the grant is limited to.
    roots: Option<usize>,
}

impl ReaderAccess {
    pub fn new(ids: impl IntoIterator<Item = impl Into<String>>, roots: Option<usize>) -> Self {
        Self { ids: ids.into_iter().map(Into::into).collect(), roots }
    }

    /// Parse the two header values. `None` for a malformed access list (an older server sends neither header, so the
    /// caller then has no access information and gates nothing).
    pub fn from_headers(access: &str, roots: Option<&str>) -> Option<Self> {
        let ids: BTreeSet<String> = access.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
        if ids.is_empty() || ids.iter().any(|id| !id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')) {
            return None;
        }
        let roots = match roots.map(str::trim) {
            None | Some("all") => None,
            Some(count) => Some(count.parse::<usize>().ok()?),
        };
        Some(Self { ids, roots })
    }

    pub fn has(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    pub fn sees(&self, module: Module) -> bool {
        self.has(module.item().id())
    }

    /// Resources the grant is limited to (`None` = every resource). A zero never occurs: an empty list means all.
    pub fn limited_to(&self) -> Option<usize> {
        self.roots
    }

    pub fn hidden(&self) -> Vec<Module> {
        Module::ALL.into_iter().filter(|m| !self.sees(*m)).collect()
    }

    /// True when nothing is removed from what this account reads.
    pub fn sees_everything(&self) -> bool {
        self.hidden().is_empty() && self.roots.is_none()
    }

    /// The plain-words notice for a screen or report header: what this account's reads leave out. `None` when
    /// nothing is left out.
    pub fn notice(&self) -> Option<String> {
        let mut parts: Vec<String> = self.hidden().into_iter().map(|m| format!("{} ({})", m.name().to_lowercase(), m.hides())).collect();
        if let Some(count) = self.roots {
            parts.push(format!("every resource except the {count} named for this account"));
        }
        if parts.is_empty() { None } else { Some(format!("Not shown to this account: {}.", parts.join("; "))) }
    }

    /// The same in a few words for a status bar.
    pub fn short_notice(&self) -> Option<String> {
        let mut parts: Vec<String> = self.hidden().into_iter().map(|m| m.name().to_lowercase()).collect();
        if let Some(count) = self.roots {
            parts.push(format!("resources limited to {count}"));
        }
        if parts.is_empty() { None } else { Some(format!("Hidden: {}", parts.join(", "))) }
    }

    /// The header values a server writes for this access (used by tests and by the server's own formatting).
    pub fn header_values(&self) -> (String, String) {
        (self.ids.iter().cloned().collect::<Vec<_>>().join(","), self.roots.map_or_else(|| "all".to_owned(), |n| n.to_string()))
    }
}

/// What a profile (a list of ids) shows and changes, for the administrator's preview beside the checkboxes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effects {
    pub shows: Vec<&'static str>,
    pub hides: Vec<&'static str>,
    pub changes: Vec<&'static str>,
}

/// The areas a ticked privilege lets an account change, in the words of the Project menus.
fn change_area(id: &str) -> Option<&'static str> {
    Some(match id {
        "edit_activities" => "activities, relationships, WBS and calendars",
        "schedule" => "scheduling and leveling",
        "edit_resources" => "resources, availability and assignments",
        "edit_costs" => "costs and finance",
        "edit_codes" => "codes and user-defined fields",
        "edit_baselines" => "baselines",
        "edit_layouts" => "shared layouts",
        "post_comments" => "the activity Discussion",
        _ => return None,
    })
}

pub fn effects(ids: &[String]) -> Effects {
    let access = ReaderAccess::new(ids.iter().cloned(), None);
    Effects {
        shows: Module::ALL.into_iter().filter(|m| access.sees(*m)).map(Module::name).collect(),
        hides: Module::ALL.into_iter().filter(|m| !access.sees(*m)).map(Module::name).collect(),
        changes: ids.iter().filter_map(|id| change_area(id)).collect(),
    }
}

/// What stays unbuilt for ADMINISTRATION-002, in words a screen or a report may show.
pub const NOT_BUILT: [&str; 5] = [
    "Global security profiles and the per-OBS project security profiles",
    "Admin Superuser and Project Superuser",
    "Per-field privileges",
    "An audit log of who read or changed what",
    "A resource hierarchy with branch access roots",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn every_template_is_acceptable_to_the_server() {
        for t in TEMPLATES {
            let own = ids(t.ids);
            assert_eq!(problems(&own), Vec::<String>::new(), "{}", t.id);
            for id in t.ids {
                assert!(
                    AccessItem::parse(id).is_some() || change_area(id).is_some() || *id == "view",
                    "{} names an unknown id {id}",
                    t.id
);
            }
        }
        let mut seen = BTreeSet::new();
        assert!(TEMPLATES.iter().all(|t| seen.insert(t.id)), "template ids are unique");
    }

    #[test]
    fn a_template_applies_in_the_servers_order_and_names_what_an_older_server_lacks() {
        let offered = ids(&["view", "edit_activities", "see_costs", "see_resources"]);
        let applied = apply(template("scheduler").unwrap(), &offered);
        assert_eq!(applied.chosen, ids(&["view", "edit_activities", "see_resources"]));
        assert_eq!(applied.not_offered, ids(&["schedule", "edit_baselines", "edit_layouts", "post_comments"]));
    }

    #[test]
    fn the_server_refusals_are_heard_first() {
        assert_eq!(problems(&ids(&["edit_codes"])).len(), 1);
        assert_eq!(problems(&ids(&["view", "edit_secure_codes"])).len(), 1);
        assert!(problems(&ids(&["view", "edit_codes", "edit_secure_codes"])).is_empty());
        assert_eq!(cautions(&ids(&["view", "edit_costs"])).len(), 1);
        assert!(cautions(&ids(&["view", "edit_costs", "see_costs"])).is_empty());
    }

    #[test]
    fn headers_round_trip_and_gate_modules() {
        let access = ReaderAccess::from_headers("view,edit_activities,see_proficiency", Some("all")).unwrap();
        assert!(access.sees(Module::Proficiency));
        assert!(!access.sees(Module::Costs) && !access.sees(Module::Resources));
        assert_eq!(access.hidden(), vec![Module::Resources, Module::Costs]);
        assert!(access.notice().unwrap().contains("prices, costs, expenses and finance"));
        assert_eq!(access.short_notice().as_deref(), Some("Hidden: resources, costs and finance"));
        let (list, roots) = access.header_values();
        assert_eq!(ReaderAccess::from_headers(&list, Some(&roots)), Some(access));
    }

    #[test]
    fn full_access_has_no_notice_and_roots_limit_the_resources_only() {
        let full = ReaderAccess::from_headers("view,see_costs,see_proficiency,see_resources", None).unwrap();
        assert!(full.sees_everything() && full.notice().is_none() && full.short_notice().is_none());
        let limited = ReaderAccess::from_headers("view,see_costs,see_proficiency,see_resources", Some("3")).unwrap();
        assert!(!limited.sees_everything() && limited.limited_to() == Some(3));
        assert!(limited.notice().unwrap().contains("3 named"));
    }

    #[test]
    fn a_malformed_header_gates_nothing() {
        assert_eq!(ReaderAccess::from_headers("", None), None);
        assert_eq!(ReaderAccess::from_headers("view,See Costs", None), None);
        assert_eq!(ReaderAccess::from_headers("view", Some("many")), None);
    }

    #[test]
    fn effects_list_modules_and_change_areas() {
        let e = effects(&ids(&["view", "edit_costs", "see_costs", "edit_baselines"]));
        assert_eq!(e.shows, vec!["Costs and finance"]);
        assert_eq!(e.hides, vec!["Resources", "Proficiency"]);
        assert_eq!(e.changes, vec!["costs and finance", "baselines"]);
    }
}
