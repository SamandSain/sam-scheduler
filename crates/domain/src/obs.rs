//! The Organizational Breakdown Structure (STRUCTURE-004): the enterprise tree of responsible
//! seed-20261120/seed/obs.xml) gives each element an ID, a name, a description, a parent and a sibling
//! order. Projects, EPS nodes, WBS elements, issues and thresholds name a Responsible Manager from it
//! (PROJWBS.obs_id, PROJISSU.obs_id, THRSPARM.obs_id). The EPS responsible managers are kept here,
//! keyed by EPS node, so both stores hold them without a change to their EPS tables; the others are
//! kept in each project's record (`project_record::ProjectRecord::responsible_managers`).
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportPolicy {
    #[default]
    KeepExisting,
    DoNotImport,
    UpdateExisting,
}

impl ImportPolicy {
    pub const ALL: [Self; 3] = [Self::KeepExisting, Self::DoNotImport, Self::UpdateExisting];

    pub fn label(self) -> &'static str {
        match self {
            Self::KeepExisting => "Keep Existing",
            Self::DoNotImport => "Do Not Import",
            Self::UpdateExisting => "Update Existing",
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Order among siblings (SEQ_NUM); equal values sort by ID.
    #[serde(default)]
    pub seq: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Directory {
    pub revision: i64,
    pub nodes: BTreeMap<String, Node>,
    /// EPS node key (standalone: the node ID; shared: `namespace/source ID`) -> OBS element ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub eps_managers: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    /// Elements to add or replace, by ID.
    #[serde(default)]
    pub upsert: BTreeMap<String, Node>,
    #[serde(default)]
    pub remove: Vec<String>,
    /// EPS node key -> OBS element ID; `null` clears the node's manager.
    #[serde(default)]
    pub eps_managers: BTreeMap<String, Option<String>>,
}

pub const MAX_NODES: usize = 20_000;

impl Directory {
    /// Project import may add paths or update their display metadata without moving access boundaries.
    pub fn apply_project_import(&self, change: &Change) -> Result<Self, String> {
        if !change.remove.is_empty() || !change.eps_managers.is_empty()
            || change.upsert.iter().any(|(id, next)| self.nodes.get(id).is_some_and(|old|
                old.parent != next.parent || old.name.to_lowercase() != next.name.to_lowercase()))
        {
            return Err("Project import cannot remove, rename, move or change the EPS links of an OBS element.".into());
        }
        self.apply(change, &BTreeSet::new())
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 {
            return Err("OBS revision is negative".into());
        }
        if self.nodes.len() > MAX_NODES {
            return Err(format!("At most {MAX_NODES} OBS elements"));
        }
        for (id, n) in &self.nodes {
            if id.trim().is_empty() || id.len() > 40 || id.chars().any(char::is_control) {
                return Err("An OBS element ID is 1 to 40 characters without control characters".into());
            }
            if n.name.trim().is_empty() || n.name.len() > 100 || n.name.chars().any(char::is_control) {
                return Err(format!("OBS element {id}: the name is 1 to 100 characters"));
            }
            if n.description.len() > 4000 {
                return Err(format!("OBS element {id}: the description is at most 4000 characters"));
            }
            if let Some(p) = &n.parent {
                if !self.nodes.contains_key(p) {
                    return Err(format!("OBS element {id}: parent {p} does not exist"));
                }
            }
            // No loops: following parents never returns to the start.
            let mut seen = BTreeSet::from([id.as_str()]);
            let mut at = n.parent.as_deref();
            while let Some(p) = at {
                if !seen.insert(p) {
                    return Err(format!("OBS element {id} is its own ancestor"));
                }
                at = self.nodes.get(p).and_then(|x| x.parent.as_deref());
            }
        }
        // Sibling names are unique, as the standard behaviour requires of OBS names.
        let mut names = BTreeSet::new();
        for n in self.nodes.values() {
            if !names.insert((n.parent.clone(), n.name.to_lowercase())) {
                return Err(format!("Two OBS elements under the same parent are named {}", n.name));
            }
        }
        for (eps, obs) in &self.eps_managers {
            if !self.nodes.contains_key(obs) {
                return Err(format!("EPS node {eps}: responsible manager {obs} is not an OBS element"));
            }
        }
        Ok(())
    }

    /// Apply a change. An element with children cannot be removed (remove or move them first), and
    /// `in_use` lists the elements projects still name as a responsible manager, which cannot be removed.
    pub fn apply(&self, change: &Change, in_use: &BTreeSet<String>) -> Result<Directory, String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "The OBS changed since it was read (revision {} now, {} expected). Read it again.",
                self.revision, change.expected_revision
));
        }
        if change.upsert.is_empty() && change.remove.is_empty() && change.eps_managers.is_empty() {
            return Err("Enter an OBS change".into());
        }
        let mut next = self.clone();
        for id in &change.remove {
            if !next.nodes.contains_key(id) {
                return Err(format!("OBS element {id} does not exist"));
            }
            if in_use.contains(id) {
                return Err(format!("OBS element {id} is a responsible manager in a project; choose another manager there first"));
            }
            if next.eps_managers.values().any(|v| v == id) {
                return Err(format!("OBS element {id} is an EPS responsible manager; choose another manager there first"));
            }
            next.nodes.remove(id);
        }
        for (id, n) in &change.upsert {
            next.nodes.insert(id.clone(), n.clone());
        }
        for id in &change.remove {
            if let Some((child, _)) = next.nodes.iter().find(|(_, n)| n.parent.as_deref() == Some(id.as_str())) {
                return Err(format!("OBS element {id} still has the child {child}; remove or move it first"));
            }
        }
        for (eps, obs) in &change.eps_managers {
            match obs {
                Some(o) => {
                    next.eps_managers.insert(eps.clone(), o.clone());
                }
                None => {
                    next.eps_managers.remove(eps);
                }
            }
        }
        next.revision = self.revision + 1;
        next.validate()?;
        Ok(next)
    }

    /// Elements in tree order with their depth (roots first, siblings by sequence then ID).
    pub fn tree(&self) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        let children = |parent: Option<&str>| {
            let mut c: Vec<(&String, &Node)> = self.nodes.iter().filter(|(_, n)| n.parent.as_deref() == parent).collect();
            c.sort_by(|a, b| a.1.seq.cmp(&b.1.seq).then_with(|| a.0.cmp(b.0)));
            c.into_iter().map(|(id, _)| id.clone()).collect::<Vec<_>>()
        };
        let mut stack: Vec<(usize, String)> = children(None).into_iter().rev().map(|id| (0, id)).collect();
        while let Some((depth, id)) = stack.pop() {
            for c in children(Some(&id)).into_iter().rev() {
                stack.push((depth + 1, c));
            }
            out.push((depth, id));
        }
        out
    }

    /// "Parent.Child" path of names for display.
    pub fn path(&self, id: &str) -> String {
        let mut names = Vec::new();
        let mut at = Some(id);
        let mut guard = 0;
        while let Some(i) = at {
            let Some(n) = self.nodes.get(i) else { break };
            names.push(n.name.clone());
            at = n.parent.as_deref();
            guard += 1;
            if guard > 1000 {
                break;
            }
        }
        names.reverse();
        names.join(".")
    }
}

/// The OBS elements a project names as a responsible manager.
pub fn used_by(doc: &crate::workspace::ProjectDocument) -> BTreeSet<String> {
    doc.project_record.iter().flat_map(|r| r.responsible_managers.values().cloned()).collect()
}
