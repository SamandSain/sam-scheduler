use std::collections::{BTreeMap, BTreeSet};

use eframe::egui;
use sam_commands::lan::ProjectCatalog;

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
}

#[derive(Debug)]
pub(crate) struct Row {
    depth: usize,
    label: String,
    project: Option<String>,
    /// The EPS namespace the project is placed in (none while unplaced).
    namespace: Option<String>,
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
        rows.push(Row { depth, label, project: None, namespace: None });
        if let Some(members) = projects.remove(&Some(id)) {
            rows.extend(members.into_iter().map(|project| project_row(project, depth + 1)));
        }
        if let Some(nested) = children.remove(&Some(id)) {
            stack.extend(nested.into_iter().rev().map(|child| (depth + 1, child)));
        }
    }
    if let Some(unplaced) = projects.remove(&None) {
        rows.push(Row { depth: 0, label: "Unplaced projects".into(), project: None, namespace: None });
        rows.extend(unplaced.into_iter().map(|project| project_row(project, 1)));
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
                dates: None, creation: None, status: None, manager: None,
            });
        }
        catalog.projects.push(CatalogProject {
            id: "unplaced".into(), name: "Unplaced".into(), revision: 1, editor_grant: false,
            eps: None, dates: None, creation: None, status: None, manager: None,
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
            (0, "Unplaced projects"), (1, "unplaced · Unplaced")]);
    }
}

fn project_row(project: &sam_commands::lan::CatalogProject, depth: usize) -> Row {
    Row {
        depth,
        label: format!("{} · {}", project.id, project.name),
        project: Some(project.id.clone()),
        namespace: project.eps.as_ref().map(|node| node.source_namespace.clone()),
    }
}

impl Picker {
    pub(crate) fn load(&mut self, rows: Vec<Row>) {
        self.rows = Some(rows);
        self.selected.clear();
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, together: bool) -> bool {
        let Some(rows) = &self.rows else { return false };
        if rows.is_empty() {
            ui.label("No shared projects are available to this account.");
            return false;
        }
        let mut changed = false;
        let members: Option<std::collections::BTreeSet<String>> = self.portfolio.as_ref().and_then(|p| {
            self.portfolios.as_ref()?.iter().find(|x| &x.0 == p).map(|x| x.2.iter().cloned().collect())
        });
        egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
            for row in rows {
                if let (Some(m), Some(id)) = (&members, &row.project) {
                    if !m.contains(id) {
                        continue;
                    }
                }
                ui.horizontal(|ui| {
                    if let Some(id) = &row.project {
                        let selected = self.selected.contains(id);
                        if crate::file_grid::row(ui, selected, format!("{}{}", "    ".repeat(row.depth.min(12)), row.label)).clicked() {
                            if !together { self.selected.clear(); }
                            if selected { self.selected.remove(id); }
                            else { self.selected.insert(id.clone()); }
                            changed = true;
                        }
                    } else {
                        ui.add_space(row.depth.min(12) as f32 * 16.);
                        crate::theme::strong(ui, &row.label);
                    }
                });
            }
        });
        changed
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
