//! Project portfolios (STRUCTURE-002): named groups of projects, as the standard behaviour keeps them in
//! Enterprise > Project Portfolios. The 22.12 release's own tables (PFOLIO, PRPFOLIO, PFOLIOUSER in the
//! owner, a type (the projects chosen by hand, or the projects a filter selects), whether closed
//! (inactive) and what-if projects are included, its member projects and the users it is shared with.
//! A portfolio never owns a project: deleting a portfolio never deletes one, and a member that no
//! longer exists is simply not listed.
use crate::eps;
use crate::project_record::ProjectStatus;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The projects chosen by hand ("Select Projects").
    #[default]
    Manual,
    /// The projects that meet the filter rules.
    Filter,
}

/// A project fact a filter rule reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "field", rename_all = "snake_case", deny_unknown_fields)]
pub enum Field {
    ProjectId,
    ProjectName,
    /// The project's EPS node and its ancestors (operator Within or Equals).
    Eps,
    /// Planned, Active, Inactive or What-If.
    Status,
    /// A project code type by name; the value compared is the assigned value's code.
    ProjectCode { code_type: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    Equals,
    NotEquals,
    Contains,
    StartsWith,
    /// EPS only: the project sits in the node or below it.
    Within,
    IsEmpty,
    IsNotEmpty,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub field: Field,
    pub operator: Operator,
    #[serde(default)]
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Portfolio {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The account (shared) or user name (standalone) that made it.
    pub owner: String,
    pub kind: Kind,
    /// Manual portfolios: the chosen project IDs.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub projects: BTreeSet<String>,
    /// Filter portfolios: the rules, all of which (or any one of which) a project must meet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub match_any: bool,
    /// Include closed (Inactive) projects.
    #[serde(default)]
    pub include_closed: bool,
    /// Include What-If projects.
    #[serde(default)]
    pub include_what_if: bool,
    /// Other accounts that may see and open the portfolio (PFOLIOUSER).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub shared_with: BTreeSet<String>,
}

/// The saved set of portfolios, revisioned so two edits cannot overwrite each other.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Directory {
    pub revision: i64,
    pub portfolios: BTreeMap<String, Portfolio>,
}

/// Add or replace portfolios and remove others, against the revision the editor read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    #[serde(default)]
    pub upsert: Vec<Portfolio>,
    #[serde(default)]
    pub remove: Vec<String>,
}

/// What a filter reads about one project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFacts {
    pub id: String,
    pub name: String,
    pub status: ProjectStatus,
    /// The project's EPS node first, then its ancestors up to the root; empty when unplaced.
    pub eps_path: Vec<String>,
    /// Project code type name -> assigned value code.
    pub codes: BTreeMap<String, String>,
}

pub const MAX_PORTFOLIOS: usize = 2000;

fn status_word(s: ProjectStatus) -> &'static str {
    match s {
        ProjectStatus::Planned => "Planned",
        ProjectStatus::Active => "Active",
        ProjectStatus::Inactive => "Inactive",
        ProjectStatus::WhatIf => "What-If",
    }
}

impl Rule {
    fn values(&self, p: &ProjectFacts) -> Vec<String> {
        match &self.field {
            Field::ProjectId => vec![p.id.clone()],
            Field::ProjectName => vec![p.name.clone()],
            Field::Eps => p.eps_path.clone(),
            Field::Status => vec![status_word(p.status).to_string()],
            Field::ProjectCode { code_type } => p.codes.get(code_type).cloned().into_iter().collect(),
        }
    }
    pub fn matches(&self, p: &ProjectFacts) -> bool {
        let values = self.values(p);
        let want = self.value.to_lowercase();
        let first = values.first().map(|v| v.to_lowercase()).unwrap_or_default();
        match self.operator {
            Operator::IsEmpty => first.is_empty(),
            Operator::IsNotEmpty => !first.is_empty(),
            Operator::Equals => first == want,
            Operator::NotEquals => first != want,
            Operator::Contains => first.contains(&want),
            Operator::StartsWith => first.starts_with(&want),
            Operator::Within => values.iter().any(|v| v.to_lowercase() == want),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.operator == Operator::Within && self.field != Field::Eps {
            return Err("Within applies to the EPS rule only".into());
        }
        if let Field::ProjectCode { code_type } = &self.field {
            if code_type.trim().is_empty() {
                return Err("Name the project code type of a code rule".into());
            }
        }
        if !matches!(self.operator, Operator::IsEmpty | Operator::IsNotEmpty) && self.value.is_empty() {
            return Err("Enter the value a rule compares with".into());
        }
        Ok(())
    }
}

impl Portfolio {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.id.len() > 40 || self.id.chars().any(char::is_control) {
            return Err("A portfolio ID is 1 to 40 characters without control characters".into());
        }
        if self.name.trim().is_empty() || self.name.len() > 100 || self.name.chars().any(char::is_control) {
            return Err(format!("Portfolio {}: the name is 1 to 100 characters", self.id));
        }
        if self.description.len() > 255 {
            return Err(format!("Portfolio {}: the description is at most 255 characters", self.id));
        }
        if self.owner.trim().is_empty() {
            return Err(format!("Portfolio {}: no owner", self.id));
        }
        match self.kind {
            Kind::Manual if !self.rules.is_empty() => return Err(format!("Portfolio {}: a manual portfolio has no filter rules", self.id)),
            Kind::Filter if !self.projects.is_empty() => return Err(format!("Portfolio {}: a filter portfolio chooses no projects by hand", self.id)),
            Kind::Filter if self.rules.is_empty() => return Err(format!("Portfolio {}: add at least one filter rule", self.id)),
            _ => {}
        }
        for r in &self.rules {
            r.validate().map_err(|e| format!("Portfolio {}: {e}", self.id))?;
        }
        Ok(())
    }

    /// The member projects among `facts`, in project ID order. Manual: the chosen projects that
    /// exist. Filter: the projects meeting the rules, without closed and What-If projects unless included.
    pub fn members(&self, facts: &[ProjectFacts]) -> Vec<String> {
        let mut out: Vec<String> = facts
.iter()
.filter(|p| match self.kind {
                Kind::Manual => self.projects.contains(&p.id),
                Kind::Filter => {
                    (self.include_closed || p.status != ProjectStatus::Inactive)
                        && (self.include_what_if || p.status != ProjectStatus::WhatIf)
                        && if self.match_any {
                            self.rules.iter().any(|r| r.matches(p))
                        } else {
                            self.rules.iter().all(|r| r.matches(p))
                        }
                }
            })
.map(|p| p.id.clone())
.collect();
        out.sort();
        out
    }

    /// Whether `who` may see it: its owner, an account it is shared with, or an administrator.
    pub fn visible_to(&self, who: &str, admin: bool) -> bool {
        admin || self.owner == who || self.shared_with.contains(who)
    }
}

impl Directory {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 {
            return Err("Portfolio directory revision is negative".into());
        }
        if self.portfolios.len() > MAX_PORTFOLIOS {
            return Err(format!("At most {MAX_PORTFOLIOS} portfolios"));
        }
        let mut names = BTreeSet::new();
        for (id, p) in &self.portfolios {
            if id != &p.id {
                return Err(format!("Portfolio {id} is stored under another ID"));
            }
            p.validate()?;
            if !names.insert((p.owner.to_lowercase(), p.name.to_lowercase())) {
                return Err(format!("{} already has a portfolio named {}", p.owner, p.name));
            }
        }
        Ok(())
    }

    /// Apply a change made by `actor`. Only a portfolio's owner (or an administrator) changes or
    /// removes it; a new portfolio is owned by the actor. Manual members must be `known` projects.
    pub fn apply(&self, change: &Change, actor: &str, admin: bool, known: &BTreeSet<String>) -> Result<Directory, String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "The portfolios changed since they were read (revision {} now, {} expected). Read them again.",
                self.revision, change.expected_revision
));
        }
        if change.upsert.is_empty() && change.remove.is_empty() {
            return Err("Enter a portfolio to add, change or delete".into());
        }
        let mut next = self.clone();
        let mut touched = BTreeSet::new();
        for id in &change.remove {
            if !touched.insert(id.clone()) {
                return Err(format!("Portfolio {id} is named twice in one change"));
            }
            let p = self.portfolios.get(id).ok_or_else(|| format!("Portfolio {id} does not exist"))?;
            if !admin && p.owner != actor {
                return Err(format!("Only {} (its owner) or an administrator can delete portfolio {id}", p.owner));
            }
            next.portfolios.remove(id);
        }
        for p in &change.upsert {
            if !touched.insert(p.id.clone()) {
                return Err(format!("Portfolio {} is named twice in one change", p.id));
            }
            let mut p = p.clone();
            match self.portfolios.get(&p.id) {
                Some(old) if !admin && old.owner != actor => {
                    return Err(format!("Only {} (its owner) or an administrator can change portfolio {}", old.owner, p.id));
                }
                Some(old) => {
                    if !admin {
                        p.owner = old.owner.clone();
                    }
                }
                None => {
                    if !admin || p.owner.trim().is_empty() {
                        p.owner = actor.to_string();
                    }
                }
            }
            for id in &p.projects {
                if !known.contains(id) {
                    return Err(format!("Portfolio {}: project {id} does not exist or is not visible to you", p.id));
                }
            }
            next.portfolios.insert(p.id.clone(), p);
        }
        next.revision = self.revision + 1;
        next.validate()?;
        Ok(next)
    }

    /// The portfolios `who` may see, with their members among the projects `who` may see.
    pub fn visible(&self, who: &str, admin: bool, facts: &[ProjectFacts]) -> Listing {
        let portfolios: Vec<Portfolio> = self.portfolios.values().filter(|p| p.visible_to(who, admin)).cloned().collect();
        let members = portfolios.iter().map(|p| (p.id.clone(), p.members(facts))).collect();
        Listing { revision: self.revision, portfolios, members }
    }
}

/// What a reader receives: the portfolios they may see and each one's members they may see.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub revision: i64,
    pub portfolios: Vec<Portfolio>,
    pub members: BTreeMap<String, Vec<String>>,
}

/// The EPS path of a placed project: its node, then each ancestor.
pub fn eps_path(directory: &eps::Directory, project: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = directory.placements.get(project).cloned();
    while let Some(node) = at {
        if out.contains(&node) {
            break;
        }
        at = directory.nodes.get(&node).and_then(|n| n.parent_source_id.clone());
        out.push(node);
    }
    out
}

/// Facts of one saved project for filter rules (name, status, project codes); the EPS path is added by the caller.
pub fn facts_of(state: &crate::workspace::ProjectState) -> ProjectFacts {
    let doc = &state.document;
    let mut codes = BTreeMap::new();
    if let Ok(c) = crate::structure_codes::Codes::read(doc) {
        for a in c.assignments.iter().filter(|a| a.subject == crate::structure_codes::Subject::Project) {
            if let Some(t) = c.types.iter().find(|t| t.subject == crate::structure_codes::Subject::Project && t.id == a.code_id) {
                let value = t.values.iter().find(|v| v.id == a.value_id).map(|v| v.name.clone()).unwrap_or_else(|| a.value_id.clone());
                codes.insert(t.name.clone(), value);
            }
        }
    }
    ProjectFacts {
        id: doc.input.project.id.clone(),
        name: doc.name.clone(),
        status: doc.project_record.as_ref().map(|r| r.status).unwrap_or_default(),
        eps_path: Vec::new(),
        codes,
    }
}
