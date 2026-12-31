use std::collections::{BTreeMap, BTreeSet};

use eframe::egui;
use sam_commands::lan::ProjectCatalog;

use crate::kit;

#[derive(Debug, Default)]
pub(crate) struct Picker {
    rows: Option<Vec<Row>>,
    selected: BTreeSet<String>,
    /// The last Check Lock answer (ADMINISTRATION-004).
    pub(crate) lock_note: Option<String>,
    /// The server's portfolios this account sees (ID, name, members), read on demand.
    pub(crate) portfolios: Option<Vec<(String, String, Vec<String>)>>,
    /// The chosen portfolio: only its members are listed.
    pub(crate) portfolio: Option<String>,
    /// Only the projects somebody shared with this person.
    pub(crate) shared_with_me: bool,
    /// The EPS rows folded shut (their index in the list).
    folded: BTreeSet<usize>,
    /// The list was asked for once when the window opened (it loads itself).
    pub(crate) asked: bool,
}

#[derive(Debug)]
pub(crate) struct Row {
    depth: usize,
    label: String,
    project: Option<String>,
    /// The EPS namespace the project is placed in (none while unplaced).
    namespace: Option<String>,
    /// The Open Shared Project columns (empty on an EPS row): the name, the status, the data date and this account's access.
    name: String,
    status: String,
    data_date: String,
    access: &'static str,
    /// Who shared the project with this person; None for their own and the team's.
    shared_by: Option<String>,
}

impl Row {
    fn group(depth: usize, label: String) -> Self {
        Row { depth, label, project: None, namespace: None, name: String::new(), status: String::new(), data_date: String::new(), access: "", shared_by: None }
    }
}

type NodeKey<'a> = (&'a str, &'a str);

pub(crate) fn flatten(catalog: ProjectCatalog) -> Result<Vec<Row>, String> {
    let mut children = BTreeMap::<Option<NodeKey<'_>>, Vec<&_>>::new();
    let mut projects = BTreeMap::<_, Vec<_>>::new();
    let mut seen = BTreeSet::new();
    for node in &catalog.eps_nodes {
        if !seen.insert((node.id.source_namespace.as_str(), node.id.source_id.as_str())) {
            return Err("The server returned a duplicate EPS node.".into());
        }
        let parent = node.parent_source_id.as_deref()
.map(|id| (node.id.source_namespace.as_str(), id));
        children.entry(parent).or_default().push(node);
    }
    // Siblings in the namespace's saved order (EPS-3): placed nodes by position, then the rest by ID.
    for list in children.values_mut() {
        list.sort_by(|a, b| {
            a.position.unwrap_or(i32::MAX).cmp(&b.position.unwrap_or(i32::MAX)).then_with(|| a.id.source_id.cmp(&b.id.source_id))
        });
    }
    for project in &catalog.projects {
        projects.entry(project.eps.as_ref().map(|id| {
            (id.source_namespace.as_str(), id.source_id.as_str())
        })).or_default().push(project);
    }
    let mut rows = Vec::new();
    let mut stack: Vec<_> = children.remove(&None).unwrap_or_default()
.into_iter().rev().map(|node| (0usize, node)).collect();
    while let Some((depth, node)) = stack.pop() {
        let id = (node.id.source_namespace.as_str(), node.id.source_id.as_str());
        let label = if depth == 0 {
            format!("{} ({})", node.name, node.id.source_namespace)
        } else {
            node.name.clone()
        };
        rows.push(Row::group(depth, label));
        if let Some(members) = projects.remove(&Some(id)) {
            rows.extend(members.into_iter().map(|project| project_row(project, depth + 1)));
        }
        if let Some(nested) = children.remove(&Some(id)) {
            stack.extend(nested.into_iter().rev().map(|child| (depth + 1, child)));
        }
    }
    if let Some(unplaced) = projects.remove(&None) {
        // Somebody outside the team is not told where the team keeps a project, so what is shared with them stands by itself.
        let (shared, unplaced): (Vec<_>, Vec<_>) = unplaced.into_iter().partition(|project| project.shared_by.is_some());
        for (caption, members) in [("Shared with me", shared), ("Unplaced projects", unplaced)] {
            if members.is_empty() { continue; }
            rows.push(Row::group(0, caption.into()));
            rows.extend(members.into_iter().map(|project| project_row(project, 1)));
        }
    }
    if !children.is_empty() || !projects.is_empty() {
        return Err("The server returned an incomplete EPS hierarchy.".into());
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::lan::{CatalogNode, CatalogNodeId, CatalogProject};

    #[test]
    fn matches_projects_to_namespace_paths_and_rejects_missing_parents() {
        fn node_id(namespace: &str, id: &str) -> CatalogNodeId {
            CatalogNodeId { source_namespace: namespace.into(), source_id: id.into() }
        }
        let mut catalog = ProjectCatalog { projects: vec![], eps_nodes: vec![] };
        for namespace in ["north", "south"] {
            catalog.eps_nodes.extend([
                CatalogNode { id: node_id(namespace, "root"), name: "Portfolio".into(), parent_source_id: None, position: None },
                CatalogNode { id: node_id(namespace, "leaf"), name: "Program".into(), parent_source_id: Some("root".into()), position: None },
            ]);
            catalog.projects.push(CatalogProject {
                id: namespace.into(), name: "Project".into(), revision: 1, editor_grant: false,
                eps: Some(node_id(namespace, "leaf")),
                dates: None, creation: None, status: None, manager: None, shared_by: None, saved: None, here: Vec::new(), created_utc: false, file: None, untouched: false,
            });
        }
        catalog.projects.push(CatalogProject {
            id: "unplaced".into(), name: "Unplaced".into(), revision: 1, editor_grant: false,
            eps: None, dates: None, creation: None, status: None, manager: None, shared_by: None, saved: None, here: Vec::new(), created_utc: false, file: None, untouched: false,
        });
        catalog.projects.push(CatalogProject {
            id: "theirs".into(), name: "Theirs".into(), revision: 1, editor_grant: false,
            eps: None, dates: None, creation: None, status: None, manager: None, shared_by: Some("Dana".into()), saved: None, here: Vec::new(), created_utc: false, file: None, untouched: false,
        });
        assert!(flatten(ProjectCatalog {
            projects: vec![],
            eps_nodes: vec![CatalogNode {
                id: node_id("south", "leaf"), name: "Program".into(),
                parent_source_id: Some("missing".into()), position: None,
            }],
        }).is_err());
        let rows = flatten(catalog).unwrap();
        let shape: Vec<_> = rows.iter().map(|row| (row.depth, row.label.as_str())).collect();
        assert_eq!(shape, [(0, "Portfolio (north)"), (1, "Program"), (2, "north · Project"),
            (0, "Portfolio (south)"), (1, "Program"), (2, "south · Project"),
            (0, "Shared with me"), (1, "theirs · Theirs"), (0, "Unplaced projects"), (1, "unplaced · Unplaced")]);
        let mut picker = Picker::default();
        picker.load(rows);
        assert_eq!((picker.any_shared(), picker.project_count()), (true, 4));
        picker.shared_with_me = true;
        assert_eq!(picker.project_count(), 1);
    }
}

fn project_row(project: &sam_commands::lan::CatalogProject, depth: usize) -> Row {
    let status = project.status.as_deref().unwrap_or_default();
    // "active" / "Active" / "what_if" read as the Projects window shows them.
    let status = status.replace('_', " ");
    let status = status.chars().next().map(|c| c.to_uppercase().chain(status.chars().skip(1)).collect()).unwrap_or_default();
    Row {
        depth,
        label: format!("{} · {}", project.id, project.name),
        project: Some(project.id.clone()),
        namespace: project.eps.as_ref().map(|node| node.source_namespace.clone()),
        name: project.name.clone(),
        status,
        // The user's date format (SAM's dd-Mon-yy before a workspace's preferences are read), not the stored text.
        data_date: project.dates.as_ref()
.and_then(|d| chrono::NaiveDate::parse_from_str(d.data_date.get(..10).unwrap_or(""), "%Y-%m-%d").ok())
.map(crate::rate_display::day_text)
.unwrap_or_default(),
        access: if project.editor_grant { "Editor" } else { "Viewer" },
        shared_by: project.shared_by.clone(),
    }
}

impl Picker {
    pub(crate) fn load(&mut self, rows: Vec<Row>) {
        self.rows = Some(rows);
        self.selected.clear();
        self.folded.clear();
    }

    /// Whether the list was read from the server (empty or not).
    pub(crate) fn loaded(&self) -> bool { self.rows.is_some() }

    /// The list's columns, each as wide as its widest cell (window rule 8).
    pub(crate) fn columns<'a>(&self, ui: &egui::Ui) -> Vec<kit::Col<'a>> {
        let rows = self.rows.as_deref().unwrap_or_default();
        let id = |r: &Row| match &r.project { Some(p) => format!("{}{p}", "    ".repeat(r.depth.min(12))), None => format!("{}{}", "    ".repeat(r.depth.min(12)), r.label) };
        vec![
            kit::Col::fit(ui, "Project ID", rows.iter().map(id).chain(std::iter::once("TERMINAL-2.1 Project".to_owned()))),
            kit::Col::fit(ui, "Project Name", rows.iter().map(|r| r.name.clone()).chain(std::iter::once("A project name of some length".to_owned()))),
            kit::Col::fit(ui, "Status", rows.iter().map(|r| r.status.clone())),
            kit::Col::fit(ui, "Data Date", rows.iter().map(|r| r.data_date.clone()).chain(std::iter::once("00-Mmm-00".to_owned()))),
            kit::Col::fit(ui, "Your Access", ["Editor", "Viewer"]),
        ].into_iter().chain(self.any_shared().then(|| kit::Col::fit(ui, "Shared By", rows.iter().filter_map(|r| r.shared_by.clone())))).collect()
    }

    /// Whether anybody has shared a project with this person, so the list has something to say about it.
    pub(crate) fn any_shared(&self) -> bool { self.rows.iter().flatten().any(|row| row.shared_by.is_some()) }

    /// The projects the chosen display leaves in the list; None for all of them.
    fn shown(&self) -> Option<BTreeSet<String>> {
        if self.shared_with_me { return Some(self.rows.iter().flatten().filter(|row| row.shared_by.is_some()).filter_map(|row| row.project.clone()).collect()); }
        self.portfolio.as_ref().and_then(|p| self.portfolios.as_ref()?.iter().find(|x| &x.0 == p).map(|x| x.2.iter().cloned().collect()))
    }

    /// The projects as the server's EPS tree in the kit's list rows: an EPS row folds its branch; a click selects (several
    /// when `together`); a double-click returns the project to open. `changed` when the selection changed.
    pub(crate) fn rows_ui(&mut self, ui: &mut egui::Ui, cols: &[kit::Col], together: bool) -> (bool, Option<String>) {
        let members = self.shown();
        let Some(rows) = &self.rows else { return (false, None) };
        let (mut changed, mut open) = (false, None);
        // Depth of the folded EPS row whose branch is being skipped.
        let mut skipping: Option<usize> = None;
        for (index, row) in rows.iter().enumerate() {
            if let Some(depth) = skipping {
                if row.depth > depth { continue; }
                skipping = None;
            }
            let indent = "    ".repeat(row.depth.min(12));
            match &row.project {
                None => {
                    let closed = self.folded.contains(&index);
                    if kit::list_group_row(ui, cols, &format!("{indent}{}", row.label), closed).clicked() {
                        if closed { self.folded.remove(&index); } else { self.folded.insert(index); }
                    }
                    if self.folded.contains(&index) { skipping = Some(row.depth); }
                }
                Some(id) => {
                    if members.as_ref().is_some_and(|m| !m.contains(id)) { continue; }
                    let selected = self.selected.contains(id);
                    let shown_id = format!("{indent}{id}");
                    let response = kit::list_row(ui, cols, selected, Some(crate::icons::IconId::Projects), &[shown_id.as_str(), &row.name, &row.status, &row.data_date, row.access, row.shared_by.as_deref().unwrap_or_default()][..cols.len()]);
                    if response.double_clicked() {
                        open = Some(id.clone());
                    } else if response.clicked() {
                        if !together { self.selected.clear(); }
                        if selected && together { self.selected.remove(id); } else { self.selected.insert(id.clone()); }
                        changed = true;
                    }
                }
            }
        }
        (changed, open)
    }

    /// How many projects the list holds (after the portfolio filter).
    pub(crate) fn project_count(&self) -> usize {
        let members = self.shown();
        self.rows.iter().flatten().filter_map(|r| r.project.as_ref()).filter(|id| members.as_ref().is_none_or(|m| m.contains(id.as_str()))).count()
    }

    /// The one selected project and the EPS namespace it is placed in, for a re-selection.
    pub(crate) fn single_selection(&self) -> Option<(String, Option<String>)> {
        let mut ids = self.selected.iter();
        let (id, None) = (ids.next()?, ids.next()) else { return None };
        let namespace = self.rows.as_ref()?.iter().find(|row| row.project.as_ref() == Some(id))?.namespace.clone();
        Some((id.clone(), namespace))
    }

    pub(crate) fn clear_selection(&mut self) { self.selected.clear(); }

    pub(crate) fn has_selection(&self) -> bool { !self.selected.is_empty() }

    pub(crate) fn selected_ids(&self) -> Vec<String> {
        self.selected.iter().cloned().collect()
    }
}
