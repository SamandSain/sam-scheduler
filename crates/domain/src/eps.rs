//! Workspace-level Enterprise Project Structure.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub name: String,
    pub parent_source_id: Option<String>,
}

pub fn validate_hierarchy(nodes: &BTreeMap<String, Node>) -> Result<(), String> {
    let mut checked = BTreeSet::new();
    for root in nodes.keys() {
        let mut path = BTreeSet::new();
        let mut current = Some(root.as_str());
        while let Some(id) = current {
            if checked.contains(id) {
                break;
            }
            if !path.insert(id) {
                return Err(format!("EPS parent cycle includes {id}."));
            }
            current = nodes.get(id)
.ok_or_else(|| format!("EPS parent {id} is missing from this source namespace."))?
.parent_source_id.as_deref();
        }
        checked.extend(path);
    }
    Ok(())
}

pub const ROOT_ID: &str = "Enterprise";
pub const ROOT_NAME: &str = "All Initiatives";
/// The root's key among records keyed by EPS node ID (the OBS's EPS responsible managers): empty, which no EPS node ID
/// can be, so the root's manager stays its own when the root's ID changes.
pub const ROOT_KEY: &str = "";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Root {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Directory {
    pub revision: i64,
    pub nodes: BTreeMap<String, Node>,
    pub placements: BTreeMap<String, String>,
    /// Explicit sibling order: node IDs in display order. Siblings are shown by their place in this
    /// list; a node that is not listed follows the listed ones, sorted by ID (the default order).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    /// The root's own ID and name once renamed; absent in every directory before, which reads as
    /// [`ROOT_ID`] / [`ROOT_NAME`] and is written exactly as before. Changed only by [`Directory::rename_root`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<Root>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    #[serde(default)]
    pub nodes: BTreeMap<String, Node>,
    #[serde(default)]
    pub placements: BTreeMap<String, String>,
    #[serde(default)]
    pub remove_nodes: Vec<String>,
    #[serde(default)]
    pub remove_placements: Vec<String>,
    /// Replaces the explicit sibling order (see `Directory::order`); absent leaves it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

/// Which way `Directory::move_sibling` shifts a node among its siblings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    Up,
    Down,
}

fn check_order(order: &[String], nodes: &BTreeMap<String, Node>) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for id in order {
        if !nodes.contains_key(id) {
            return Err(format!("The EPS order names {id}, which is not an EPS node."));
        }
        if !seen.insert(id) {
            return Err(format!("The EPS order lists {id} twice."));
        }
    }
    Ok(())
}

fn valid_text(text: &str) -> bool {
    !text.is_empty() && text.trim() == text && !text.chars().any(char::is_control)
}

impl Directory {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 || (self.revision == 0 && (!self.nodes.is_empty() || !self.placements.is_empty())) {
            return Err("Invalid EPS directory revision.".into());
        }
        if self.nodes.iter().any(|(id, node)| !valid_text(id) || !valid_text(&node.name)) {
            return Err("EPS nodes require a valid ID and name.".into());
        }
        validate_hierarchy(&self.nodes)?;
        check_order(&self.order, &self.nodes)?;
        if let Some(root) = &self.root {
            if self.revision == 0 || !valid_text(&root.id) || !valid_text(&root.name) {
                return Err("The EPS root requires a valid ID and name.".into());
            }
            if self.nodes.keys().any(|id| id.eq_ignore_ascii_case(&root.id)) {
                return Err(format!("The EPS root's ID {} is also an EPS node's ID.", root.id));
            }
        }
        for (project, node) in &self.placements {
            if !self.nodes.contains_key(node) {
                return Err(format!("Project {project} references missing EPS node {node}."));
            }
        }
        Ok(())
    }

    pub fn apply(&self, change: Change) -> Result<Self, String> {
        if self.revision != change.expected_revision {
            return Err(format!("EPS revision conflict: currently {}.", self.revision));
        }
        let mut next = self.clone();
        for id in change.remove_nodes {
            if change.nodes.contains_key(&id) || next.nodes.remove(&id).is_none() {
                return Err(format!("EPS node {id} cannot be removed: unknown or repeated change."));
            }
        }
        for id in change.remove_placements {
            if change.placements.contains_key(&id) || next.placements.remove(&id).is_none() {
                return Err(format!("Placement for {id} cannot be removed: unknown or repeated change."));
            }
        }
        next.nodes.extend(change.nodes);
        next.placements.extend(change.placements);
        next.order.retain(|id| next.nodes.contains_key(id));
        if let Some(order) = change.order {
            // here, though the Preview refuses it).
            let mut seen = std::collections::BTreeSet::new();
            for id in &order {
                if !next.nodes.contains_key(id) {
                    return Err(format!("{id} in the EPS order is not an EPS node."));
                }
                if !seen.insert(id) {
                    return Err(format!("{id} is listed twice in the EPS order."));
                }
            }
            next.order = order;
        }
        if next.nodes == self.nodes && next.placements == self.placements && next.view() == self.view() {
            next.order = self.order.clone();
        }
        if &next != self {
            next.revision = self.revision.checked_add(1).ok_or("EPS revisions exhausted.")?;
        }
        next.validate()?;
        Ok(next)
    }
}

impl Directory {
    /// The root's EPS ID (the standard "Enterprise" until renamed).
    pub fn root_id(&self) -> &str {
        self.root.as_ref().map_or(ROOT_ID, |r| r.id.as_str())
    }

    /// The root's EPS Name (the standard "All Initiatives" until renamed).
    pub fn root_name(&self) -> &str {
        self.root.as_ref().map_or(ROOT_NAME, |r| r.name.as_str())
    }

    /// The directory with the root renamed to `id` / `name`. The ID
    /// must not be an EPS node's (in any case); nodes, placements and order stay as they are, and the revision moves
    /// on when anything changed. Nothing is saved.
    pub fn rename_root(&self, expected_revision: i64, id: &str, name: &str) -> Result<Directory, String> {
        if self.revision != expected_revision {
            return Err(format!("EPS revision conflict: currently {}.", self.revision));
        }
        let (id, name) = (id.trim(), name.trim());
        if !valid_text(id) || !valid_text(name) {
            return Err("Enter an EPS ID and an EPS Name.".into());
        }
        if self.nodes.keys().any(|node| node.eq_ignore_ascii_case(id)) {
            return Err(format!("EPS ID {id} is already used by another EPS node."));
        }
        let mut next = self.clone();
        next.root = Some(Root { id: id.to_owned(), name: name.to_owned() });
        if next.root_id() == self.root_id() && next.root_name() == self.root_name() {
            return Ok(self.clone());
        }
        next.revision = self.revision.checked_add(1).ok_or("EPS revisions exhausted.")?;
        next.validate()?;
        Ok(next)
    }

    fn position(&self, id: &str) -> usize {
        self.order.iter().position(|listed| listed == id).unwrap_or(usize::MAX)
    }

    /// The children of `parent` (`None` for the top level) in display order: listed nodes by their
    /// place in `order`, then the rest by ID.
    pub fn children(&self, parent: Option<&str>) -> Vec<String> {
        let mut ids: Vec<String> = self.nodes.iter()
.filter(|(_, node)| node.parent_source_id.as_deref() == parent)
.map(|(id, _)| id.clone()).collect();
        ids.sort_by(|a, b| self.position(a).cmp(&self.position(b)).then_with(|| a.cmp(b)));
        ids
    }

    /// Every node in the order the whole directory would list siblings.
    fn effective_order(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.nodes.keys().cloned().collect();
        ids.sort_by(|a, b| self.position(a).cmp(&self.position(b)).then_with(|| a.cmp(b)));
        ids
    }

    /// Each parent's children in display order; two directories with the same view list their
    /// siblings identically whatever their stored `order` looks like.
    fn view(&self) -> BTreeMap<Option<String>, Vec<String>> {
        let mut view: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
        for id in self.effective_order() {
            view.entry(self.nodes[&id].parent_source_id.clone()).or_default().push(id);
        }
        view
    }

    /// The change that moves `id` out one level (the standard Move Left): under its parent's parent, and right after its old
    /// parent among the new siblings, as the standard behaviour places an outdented node. Nothing is saved.
    pub fn move_out(&self, id: &str) -> Result<Change, String> {
        let node = self.nodes.get(id).ok_or_else(|| format!("EPS node {id} does not exist."))?;
        let parent = node.parent_source_id.clone().ok_or_else(|| format!("EPS node {id} is already at the top level."))?;
        let grand = self.nodes.get(&parent).and_then(|p| p.parent_source_id.clone());
        let mut order = self.effective_order();
        order.retain(|o| o != id);
        let at = order.iter().position(|o| *o == parent).ok_or("EPS order is inconsistent.")?;
        order.insert(at + 1, id.to_owned());
        let mut nodes = BTreeMap::new();
        nodes.insert(id.to_owned(), Node { name: node.name.clone(), parent_source_id: grand });
        Ok(Change {
            expected_revision: self.revision, nodes, placements: BTreeMap::new(),
            remove_nodes: Vec::new(), remove_placements: Vec::new(), order: Some(order),
        })
    }

    /// The change that moves `id` one place up or down among its siblings. Nothing is saved.
    pub fn move_sibling(&self, id: &str, shift: Shift) -> Result<Change, String> {
        let node = self.nodes.get(id).ok_or_else(|| format!("EPS node {id} does not exist."))?;
        let siblings = self.children(node.parent_source_id.as_deref());
        let at = siblings.iter().position(|s| s == id).ok_or("EPS node is missing from its siblings.")?;
        let other = match shift {
            Shift::Up if at > 0 => at - 1,
            Shift::Down if at + 1 < siblings.len() => at + 1,
            Shift::Up => return Err(format!("EPS node {id} is already first among its siblings.")),
            Shift::Down => return Err(format!("EPS node {id} is already last among its siblings.")),
        };
        let mut order = self.effective_order();
        let first = order.iter().position(|o| *o == siblings[at]).ok_or("EPS order is inconsistent.")?;
        let second = order.iter().position(|o| *o == siblings[other]).ok_or("EPS order is inconsistent.")?;
        order.swap(first, second);
        Ok(Change {
            expected_revision: self.revision, nodes: BTreeMap::new(), placements: BTreeMap::new(),
            remove_nodes: Vec::new(), remove_placements: Vec::new(), order: Some(order),
        })
    }

    /// The change that copies EPS node `source` and everything under it beneath `parent` (`None`
    /// for the top level), with the IDs of the new nodes for `plan`'s `new_nodes`. Each copy gets
    /// the ID `<ID>-COPY` (then `-COPY-2`, `-COPY-3`... when taken); the copied node is named
    /// `Copy of <name>` and its descendants keep their names. Projects placed under the source are
    /// not copied and stay where they are. Copied beside its source, the copy follows it among the
    /// siblings; elsewhere it comes last. Nothing is saved.
    pub fn copy_subtree(&self, source: &str, parent: Option<&str>) -> Result<(Change, Vec<String>), String> {
        let root = self.nodes.get(source).ok_or_else(|| format!("EPS node {source} does not exist."))?;
        if let Some(parent) = parent {
            if !self.nodes.contains_key(parent) {
                return Err(format!("EPS node {parent} does not exist, so nothing can be copied under it."));
            }
        }
        let mut walk = vec![source.to_string()];
        let mut at = 0;
        while at < walk.len() {
            let kids = self.children(Some(walk[at].as_str()));
            walk.extend(kids);
            at += 1;
        }
        let mut taken: BTreeSet<String> = self.nodes.keys().cloned().collect();
        let mut renamed = BTreeMap::new();
        for id in &walk {
            let mut candidate = format!("{id}-COPY");
            let mut n = 1;
            while taken.contains(&candidate) {
                n += 1;
                candidate = format!("{id}-COPY-{n}");
            }
            taken.insert(candidate.clone());
            renamed.insert(id.clone(), candidate);
        }
        let mut nodes = BTreeMap::new();
        for id in &walk {
            let old = &self.nodes[id];
            let node = if id == source {
                Node { name: format!("Copy of {}", root.name), parent_source_id: parent.map(str::to_string) }
            } else {
                let up = old.parent_source_id.as_deref().and_then(|p| renamed.get(p)).cloned();
                Node { name: old.name.clone(), parent_source_id: up }
            };
            nodes.insert(renamed[id].clone(), node);
        }
        let mut order = self.effective_order();
        let copies: Vec<String> = walk.iter().map(|id| renamed[id].clone()).collect();
        let slot = if root.parent_source_id.as_deref() == parent {
            order.iter().position(|o| o == source).map_or(order.len(), |i| i + 1)
        } else {
            order.len()
        };
        order.splice(slot..slot, copies.iter().cloned());
        let change = Change {
            expected_revision: self.revision, nodes, placements: BTreeMap::new(),
            remove_nodes: Vec::new(), remove_placements: Vec::new(), order: Some(order),
        };
        Ok((change, copies))
    }
}

/// A reviewed shared-EPS result: the directory the change would produce and its plain-words lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub after: Directory,
    pub lines: Vec<String>,
}

fn list(ids: &[String]) -> String {
    let shown: Vec<_> = ids.iter().take(5).map(String::as_str).collect();
    let more = ids.len().saturating_sub(5);
    if more > 0 { format!("{} and {more} more", shown.join(", ")) } else { shown.join(", ") }
}

fn place(directory: &Directory, node: Option<&String>) -> String {
    match node {
        Some(id) => directory.nodes.get(id).map_or_else(|| id.clone(), |n| format!("{id} ({})", n.name)),
        None => "no EPS node".into(),
    }
}

fn root_or(directory: &Directory, parent: &Option<String>) -> String {
    parent.as_ref().map_or_else(|| "the root".into(), |p| place(directory, Some(p)))
}

impl Directory {
    /// The shared EPS review: validate `change` against this directory and describe the result.
    /// `new_nodes` names the node IDs the author means to create; every other node in the change
    /// must already exist, and a new ID must not. `projects` are the SAM project IDs the namespace maps.
    /// Placements here are keyed by SAM project ID. Nothing is written.
    pub fn plan(&self, change: &Change, new_nodes: &[String], projects: &BTreeSet<String>) -> Result<Plan, String> {
        if self.revision != change.expected_revision {
            return Err(format!("EPS revision conflict: currently {}.", self.revision));
        }
        let text = |what: &str, value: &str| -> Result<(), String> {
            if valid_text(value) { Ok(()) } else {
                Err(format!("The {what} \"{value}\" must not be empty, padded with spaces or contain control characters."))
            }
        };
        let mut seen = BTreeSet::new();
        for id in new_nodes {
            if !seen.insert(id) {
                return Err(format!("EPS node {id} is listed as new twice."));
            }
            if self.nodes.contains_key(id) {
                return Err(format!("EPS node {id} already exists. Select it to change it instead of creating it again."));
            }
            if !change.nodes.contains_key(id) {
                return Err(format!("EPS node {id} is listed as new but has no definition."));
            }
        }
        for (id, node) in &change.nodes {
            text("EPS ID", id)?;
            text("EPS name", &node.name)?;
            if let Some(parent) = &node.parent_source_id { text("parent EPS ID", parent)?; }
            if !self.nodes.contains_key(id) && !seen.contains(id) {
                return Err(format!("EPS node {id} does not exist. Mark it as new to create it."));
            }
            if change.remove_nodes.contains(id) {
                return Err(format!("EPS node {id} is both changed and deleted in one change."));
            }
        }
        for id in &change.remove_nodes {
            if !self.nodes.contains_key(id) {
                return Err(format!("EPS node {id} does not exist, so it cannot be deleted."));
            }
            if change.remove_nodes.iter().filter(|other| *other == id).count() > 1 {
                return Err(format!("EPS node {id} is deleted twice in one change."));
            }
        }
        for project in change.placements.keys() {
            text("project ID", project)?;
            if !projects.contains(project) {
                return Err(format!("Project {project} is not mapped in this EPS namespace."));
            }
            if change.remove_placements.contains(project) {
                return Err(format!("Project {project} is both placed and unplaced in one change."));
            }
        }
        for project in &change.remove_placements {
            if !self.placements.contains_key(project) {
                return Err(format!("Project {project} has no EPS placement to remove."));
            }
        }
        let mut after = self.clone();
        for id in &change.remove_nodes { after.nodes.remove(id); }
        for (id, node) in &change.nodes { after.nodes.insert(id.clone(), node.clone()); }
        for project in &change.remove_placements { after.placements.remove(project); }
        for (project, node) in &change.placements { after.placements.insert(project.clone(), node.clone()); }
        after.order.retain(|id| after.nodes.contains_key(id));
        if let Some(order) = &change.order {
            check_order(order, &after.nodes)?;
            after.order = order.clone();
        }
        // Parents must exist and may not form a loop.
        for (id, node) in &change.nodes {
            let Some(parent) = &node.parent_source_id else { continue };
            if parent == id {
                return Err(format!("EPS node {id} cannot be its own parent."));
            }
            if !after.nodes.contains_key(parent) {
                return Err(if change.remove_nodes.contains(parent) {
                    format!("EPS node {id} cannot go under {parent}: {parent} is deleted in this change.")
                } else {
                    format!("EPS node {id} cannot go under {parent}: {parent} does not exist.")
                });
            }
            let mut up = Some(parent.as_str());
            let mut hops = 0;
            while let Some(ancestor) = up {
                if ancestor == id {
                    return Err(format!("EPS node {id} cannot go under {parent}: {parent} sits below {id}, so {id} would become its own ancestor."));
                }
                hops += 1;
                if hops > after.nodes.len() { break; }
                up = after.nodes.get(ancestor).and_then(|n| n.parent_source_id.as_deref());
            }
        }
        for id in &change.remove_nodes {
            let children: Vec<_> = after.nodes.iter()
.filter(|(_, n)| n.parent_source_id.as_deref() == Some(id.as_str())).map(|(c, _)| c.clone()).collect();
            if !children.is_empty() {
                return Err(format!("EPS node {id} cannot be deleted: it still has child nodes {}. Move or delete them in the same change.", list(&children)));
            }
            let held: Vec<_> = after.placements.iter().filter(|(_, n)| *n == id).map(|(p, _)| p.clone()).collect();
            if !held.is_empty() {
                return Err(format!("EPS node {id} cannot be deleted: it still holds projects {}. Move or unplace them in the same change.", list(&held)));
            }
        }
        for (project, node) in &change.placements {
            if !after.nodes.contains_key(node) {
                return Err(format!("Project {project} cannot be placed in EPS node {node}: that node does not exist."));
            }
        }
        if after.nodes == self.nodes && after.placements == self.placements && after.view() == self.view() {
            return Err("This change would leave the EPS directory exactly as it is.".into());
        }
        after.revision = self.revision.checked_add(1).ok_or("EPS revisions exhausted.")?;
        after.validate().map_err(|e| format!("{e} Nothing was saved."))?;
        let mut lines = Vec::new();
        for (id, node) in &change.nodes {
            match self.nodes.get(id) {
                None => lines.push(format!("Create EPS node {id} \"{}\" under {}.", node.name, root_or(&after, &node.parent_source_id))),
                Some(old) => {
                    if old.name != node.name {
                        lines.push(format!("Rename EPS node {id} from \"{}\" to \"{}\".", old.name, node.name));
                    }
                    if old.parent_source_id != node.parent_source_id {
                        lines.push(format!("Move EPS node {id} from {} to {}.",
                            root_or(self, &old.parent_source_id), root_or(&after, &node.parent_source_id)));
                    }
                }
            }
        }
        for id in &change.remove_nodes {
            lines.push(format!("Delete EPS node {id} \"{}\".", self.nodes[id].name));
        }
        let (was, now) = (self.view(), after.view());
        for (parent, siblings) in &now {
            let kept = |list: &[String]| -> Vec<String> {
                list.iter().filter(|id| self.nodes.get(*id).is_some_and(|n| n.parent_source_id == *parent)
                    && after.nodes.get(*id).is_some_and(|n| n.parent_source_id == *parent)).cloned().collect()
            };
            let before = kept(was.get(parent).map_or(&[][..], Vec::as_slice));
            let after_kept = kept(siblings);
            if before != after_kept {
                lines.push(format!("Reorder the nodes under {}: {} becomes {}.",
                    root_or(&after, &parent.clone()), before.join(", "), after_kept.join(", ")));
            }
        }
        for (project, node) in &change.placements {
            let old = self.placements.get(project);
            if old != Some(node) {
                lines.push(format!("Place project {project} in {} (was {}).", place(&after, Some(node)), place(self, old)));
            }
        }
        for project in &change.remove_placements {
            lines.push(format!("Unplace project {project} (was in {}).", place(self, self.placements.get(project))));
        }
        lines.push(format!("EPS directory revision {} becomes {}.", self.revision, after.revision));
        Ok(Plan { after, lines })
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    fn node(name: &str, parent: Option<&str>) -> Node { Node { name: name.into(), parent_source_id: parent.map(Into::into) } }
    fn base() -> (Directory, BTreeSet<String>) {
        let mut d = Directory { revision: 1, ..Default::default() };
        d.nodes.insert("A".into(), node("A", None));
        d.nodes.insert("B".into(), node("B", Some("A")));
        d.nodes.insert("C".into(), node("C", Some("B")));
        d.placements.insert("P1".into(), "C".into());
        (d, ["P1", "P2"].map(String::from).into())
    }
    fn change() -> Change {
        Change { expected_revision: 1, nodes: Default::default(), placements: Default::default(), remove_nodes: vec![], remove_placements: vec![], order: None }
    }

    #[test]
    fn describes_create_rename_move_delete_and_placement() {
        let (d, p) = base();
        let mut c = change();
        c.nodes.insert("D".into(), node("D\u{e9}e", Some("A")));
        c.nodes.insert("B".into(), node("B2", None));
        c.placements.insert("P2".into(), "D".into());
        c.remove_placements.push("P1".into());
        c.remove_nodes.push("C".into());
        let plan = d.plan(&c, &["D".into()], &p).unwrap();
        assert_eq!(plan.after.revision, 2);
        assert!(plan.lines.iter().any(|l| l.starts_with("Create EPS node D")));
        assert!(plan.lines.iter().any(|l| l.contains("Rename EPS node B")));
        assert!(plan.lines.iter().any(|l| l.contains("Move EPS node B from A (A) to the root")));
        assert!(plan.lines.iter().any(|l| l.starts_with("Delete EPS node C")));
        assert!(plan.lines.iter().any(|l| l.starts_with("Unplace project P1")));
        assert_eq!(plan.after.placements["P2"], "D");
        assert!(!plan.after.nodes.contains_key("C"));
    }

    fn refused(c: Change, new: &[&str]) -> String {
        let (d, p) = base();
        d.plan(&c, &new.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &p).unwrap_err()
    }

    #[test]
    fn refuses_each_unsafe_change_in_plain_words() {
        let mut c = change();
        c.nodes.insert("A".into(), node("A", Some("C")));
        assert!(refused(c, &[]).contains("would become its own ancestor"));
        let mut c = change();
        c.nodes.insert("A".into(), node("A", Some("A")));
        assert!(refused(c, &[]).contains("its own parent"));
        let mut c = change();
        c.nodes.insert("B".into(), node("B", None));
        assert!(refused(c, &["B"]).contains("already exists"));
        let mut c = change();
        c.nodes.insert("Z".into(), node("Z", None));
        assert!(refused(c, &[]).contains("Mark it as new"));
        let mut c = change();
        c.remove_nodes.push("B".into());
        assert!(refused(c, &[]).contains("still has child nodes C"));
        let mut c = change();
        c.remove_nodes.push("C".into());
        assert!(refused(c, &[]).contains("still holds projects P1"));
        let mut c = change();
        c.placements.insert("P9".into(), "A".into());
        assert!(refused(c, &[]).contains("not mapped"));
        let mut c = change();
        c.placements.insert("P2".into(), "NOPE".into());
        assert!(refused(c, &[]).contains("does not exist"));
        let mut c = change();
        c.remove_placements.push("P2".into());
        assert!(refused(c, &[]).contains("no EPS placement"));
        let mut c = change();
        c.nodes.insert("N".into(), node(" padded", None));
        assert!(refused(c, &["N"]).contains("must not be empty"));
        assert!(refused(change(), &[]).contains("exactly as it is"));
        let mut c = change();
        c.expected_revision = 0;
        c.placements.insert("P2".into(), "A".into());
        assert!(refused(c, &[]).contains("revision conflict"));
        let mut c = change();
        c.nodes.insert("N".into(), node("N", Some("C")));
        c.remove_nodes.push("C".into());
        c.remove_placements.push("P1".into());
        assert!(refused(c, &["N"]).contains("is deleted in this change"));
    }
}

#[cfg(test)]
mod order_copy_tests {
    use super::*;

    fn node(name: &str, parent: Option<&str>) -> Node { Node { name: name.into(), parent_source_id: parent.map(Into::into) } }
    #[test]
    fn the_root_reads_reference_names_until_renamed_and_keeps_the_tree() {
        let mut d = Directory { revision: 1, ..Default::default() };
        d.nodes.insert("PLANTS".into(), Node { name: "Plants".into(), parent_source_id: None });
        d.placements.insert("P1".into(), "PLANTS".into());
        assert_eq!((d.root_id(), d.root_name()), (ROOT_ID, ROOT_NAME));
        // A directory saved before the root could be renamed reads and writes exactly as before.
        let before = serde_json::to_value(&d).unwrap();
        assert!(before.get("root").is_none());
        let back: Directory = serde_json::from_value(before.clone()).unwrap();
        assert_eq!(back, d);
        let renamed = d.rename_root(1, " ACME ", "All ACME Projects").unwrap();
        assert_eq!((renamed.root_id(), renamed.root_name(), renamed.revision), ("ACME", "All ACME Projects", 2));
        assert_eq!((renamed.nodes.clone(), renamed.placements.clone()), (d.nodes.clone(), d.placements.clone()), "the tree is unchanged");
        let read: Directory = serde_json::from_value(serde_json::to_value(&renamed).unwrap()).unwrap();
        assert_eq!(read, renamed);
        assert!(read.validate().is_ok());
        // Refused: a stale revision, a blank name, an ID an EPS node has.
        assert!(d.rename_root(0, "ACME", "x").is_err());
        assert!(d.rename_root(1, "ACME", " ").is_err());
        assert!(d.rename_root(1, "plants", "x").is_err(), "the root's ID cannot be a node's");
        // The same names again change nothing, not even the revision.
        assert_eq!(renamed.rename_root(2, "ACME", "All ACME Projects").unwrap(), renamed);
        // Changes to the tree keep the root.
        let change = Change { expected_revision: 2, nodes: BTreeMap::from([("ROADS".into(), Node { name: "Roads".into(), parent_source_id: None })]), placements: BTreeMap::new(), remove_nodes: vec![], remove_placements: vec![], order: None };
        assert_eq!(renamed.apply(change).unwrap().root_id(), "ACME");
        // A node may not take the root's ID afterwards.
        let clash = Change { expected_revision: 2, nodes: BTreeMap::from([("acme".into(), Node { name: "Clash".into(), parent_source_id: None })]), placements: BTreeMap::new(), remove_nodes: vec![], remove_placements: vec![], order: None };
        assert!(renamed.apply(clash).is_err());
    }

    fn base() -> Directory {
        let mut d = Directory { revision: 1, ..Default::default() };
        for (id, parent) in [("A", None), ("B", None), ("C", None), ("A1", Some("A")), ("A2", Some("A"))] {
            d.nodes.insert(id.into(), node(id, parent));
        }
        d.placements.insert("P1".into(), "A1".into());
        d
    }
    fn none() -> BTreeSet<String> { ["P1"].map(String::from).into() }

    #[test]
    fn siblings_default_to_id_order_and_explicit_order_wins() {
        let mut d = base();
        assert_eq!(d.children(None), ["A", "B", "C"]);
        d.order = vec!["C".into(), "A".into()];
        assert_eq!(d.children(None), ["C", "A", "B"]);
        assert_eq!(d.children(Some("A")), ["A1", "A2"]);
    }

    #[test]
    fn moving_a_sibling_down_then_up_changes_only_that_level_and_bumps_the_revision() {
        let d = base();
        let change = d.move_sibling("A", Shift::Down).unwrap();
        let plan = d.plan(&change, &[], &none()).unwrap();
        assert_eq!(plan.after.children(None), ["B", "A", "C"]);
        assert_eq!(plan.after.children(Some("A")), ["A1", "A2"]);
        assert_eq!(plan.after.revision, 2);
        assert!(plan.lines.iter().any(|l| l.contains("Reorder the nodes under the root: A, B, C becomes B, A, C")));
        let applied = d.apply(change).unwrap();
        assert_eq!(applied, plan.after);
        let back = applied.apply(applied.move_sibling("A", Shift::Up).unwrap()).unwrap();
        assert_eq!(back.children(None), ["A", "B", "C"]);
        assert_eq!(back.revision, 3);
        assert!(d.move_sibling("A", Shift::Up).unwrap_err().contains("first"));
        assert!(d.move_sibling("C", Shift::Down).unwrap_err().contains("last"));
        assert!(d.move_sibling("Z", Shift::Up).unwrap_err().contains("does not exist"));
    }

    #[test]
    fn an_order_that_changes_nothing_visible_keeps_the_revision_and_is_refused_in_a_plan() {
        let d = base();
        let change = Change { expected_revision: 1, nodes: Default::default(), placements: Default::default(),
            remove_nodes: vec![], remove_placements: vec![], order: Some(vec!["A".into(), "B".into(), "C".into()]) };
        let same = d.apply(change.clone()).unwrap();
        assert_eq!(same, d);
        assert!(d.plan(&change, &[], &none()).unwrap_err().contains("exactly as it is"));
    }

    #[test]
    fn a_bad_order_is_refused() {
        let d = base();
        let mut change = Change { expected_revision: 1, nodes: Default::default(), placements: Default::default(),
            remove_nodes: vec![], remove_placements: vec![], order: Some(vec!["A".into(), "A".into()]) };
        assert!(d.plan(&change, &[], &none()).unwrap_err().contains("twice"));
        change.order = Some(vec!["NOPE".into()]);
        assert!(d.plan(&change, &[], &none()).unwrap_err().contains("not an EPS node"));
        assert!(d.apply(change).is_err());
    }

    #[test]
    fn deleting_a_node_drops_it_from_the_order() {
        let mut d = base();
        d.order = vec!["B".into(), "A".into(), "C".into()];
        let change = Change { expected_revision: 1, nodes: Default::default(), placements: Default::default(),
            remove_nodes: vec!["B".into()], remove_placements: vec![], order: None };
        let after = d.plan(&change, &[], &none()).unwrap().after;
        assert_eq!(after.order, ["A", "C"]);
        assert_eq!(d.apply(change).unwrap(), after);
    }

    #[test]
    fn copying_a_branch_copies_nodes_and_names_but_not_projects_and_follows_the_source() {
        let d = base();
        let (change, new) = d.copy_subtree("A", None).unwrap();
        assert_eq!(new, ["A-COPY", "A1-COPY", "A2-COPY"]);
        let plan = d.plan(&change, &new, &none()).unwrap();
        let after = &plan.after;
        assert_eq!(after.nodes["A-COPY"].name, "Copy of A");
        assert_eq!(after.nodes["A1-COPY"].name, "A1");
        assert_eq!(after.nodes["A1-COPY"].parent_source_id.as_deref(), Some("A-COPY"));
        assert_eq!(after.children(None), ["A", "A-COPY", "B", "C"]);
        assert_eq!(after.placements, d.placements);
        assert!(plan.lines.iter().any(|l| l.starts_with("Create EPS node A-COPY \"Copy of A\" under the root")));
        assert_eq!(d.apply(change).unwrap(), *after);
    }

    #[test]
    fn copying_again_or_under_another_node_picks_free_ids_and_goes_last() {
        let d = base();
        let (first, _) = d.copy_subtree("B", None).unwrap();
        let d = d.apply(first).unwrap();
        let (second, new) = d.copy_subtree("B", Some("C")).unwrap();
        assert_eq!(new, ["B-COPY-2"]);
        let after = d.plan(&second, &new, &none()).unwrap().after;
        assert_eq!(after.nodes["B-COPY-2"].parent_source_id.as_deref(), Some("C"));
        assert!(d.copy_subtree("Z", None).unwrap_err().contains("does not exist"));
        assert!(d.copy_subtree("B", Some("Z")).unwrap_err().contains("does not exist"));
        // A node may be copied beneath its own descendant: the copy is new, so no loop forms.
        let (inside, new) = d.copy_subtree("A", Some("A1")).unwrap();
        assert!(d.plan(&inside, &new, &none()).is_ok());
    }
}
