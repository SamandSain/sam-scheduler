//!
//! - Projects: Cut, Copy, Paste and Delete of a project, and Delete Project Summaries. Copy then Paste copies the
//!   project through SAM's Copy or Delete Project window (the standard paste asks its copy options there too); Cut then Paste
//!   moves it in the EPS through Project Placement, onto the EPS band chosen; Delete deletes it through the same
//!   reviewed window. Delete Project Summaries opens Summarize Project at its delete question.
//! - Projects and WBS: Expand All, Collapse All and Collapse To fold the EPS and WBS trees as folds them.
use crate::app::{App, View};
use crate::dialogs::Dialog;
use crate::gantt::Row;
use std::collections::BTreeSet;

/// The key a folded row of the Projects or WBS tree is kept under (the two trees share one set).
pub(crate) fn tree_key(view: View, id: &str) -> String {
    format!("{}:{id}", if view == View::Wbs { "W" } else { "P" })
}

/// The rows a folded tree shows: a folded band's rows below it (deeper, until the next band at its depth or above)
/// are left out.
pub(crate) fn visible(rows: &[Row], collapsed: &BTreeSet<String>, view: View) -> Vec<Row> {
    let mut out = Vec::with_capacity(rows.len());
    let mut hidden_below: Option<usize> = None;
    for row in rows {
        if let Some(depth) = hidden_below {
            if row.depth > depth {
                continue;
            }
            hidden_below = None;
        }
        if row.group && collapsed.contains(&tree_key(view, &row.id)) {
            hidden_below = Some(row.depth);
        }
        out.push(row.clone());
    }
    out
}

impl App {
    /// The band rows of the Projects or WBS tree (EPS bands, WBS elements).
    fn tree_bands(&self) -> Vec<Row> {
        let rows = if self.view == View::Projects { &self.projects } else { &self.rows };
        rows.items.iter().filter(|r| r.group).cloned().collect()
    }

    /// Expand All (`fold` false), Collapse All (true) in the Projects or WBS window.
    pub(crate) fn fold_tree(&mut self, fold: bool) {
        let view = self.view;
        self.collapsed_tree.retain(|k| !k.starts_with(&tree_key(view, "")));
        if fold {
            for band in self.tree_bands() {
                self.collapsed_tree.insert(tree_key(view, &band.id));
            }
        }
    }

    /// Collapse To: the bands at `level` and below are folded (level 1 is the top band).
    pub(crate) fn fold_tree_to(&mut self, level: usize) {
        let view = self.view;
        self.collapsed_tree.retain(|k| !k.starts_with(&tree_key(view, "")));
        for band in self.tree_bands().into_iter().filter(|b| b.depth + 1 >= level) {
            self.collapsed_tree.insert(tree_key(view, &band.id));
        }
    }

    /// The deepest band level of the Projects or WBS tree (Collapse To's list).
    pub(crate) fn tree_levels(&self) -> usize {
        self.tree_bands().iter().map(|r| r.depth + 1).max().unwrap_or(1)
    }

    /// The project row selected in the Projects window, if one is.
    fn selected_project_row(&self) -> Option<String> {
        (self.view == View::Projects)
.then(|| self.projects.items.iter().find(|r| !r.group && r.id == self.selected_project).map(|r| r.id.clone()))
.flatten()
    }

    pub(crate) fn can_cut_copy_project(&self) -> bool {
        !self.lan.active() && self.selected_project_row().is_some()
    }

    /// The standard behaviour opens the Projects window with a row focused, so its Edit > Cut, Copy and Delete (menu and Edit toolbar) act
    /// at once with no project open. With nothing chosen yet, the
    /// first project row in the window's order is chosen; a chosen project or EPS band stays.
    pub(crate) fn focus_first_project_row(&mut self) {
        if !self.selected_project.is_empty() || self.lan.active() {
            return;
        }
        if let Some(first) = self.projects.items.iter().find(|r| !r.group) {
            self.selected_project = first.id.clone();
        }
    }

    /// Expand All has something to open: a folded band of the Projects or WBS tree (the standard behaviour greys it while the tree is
    pub(crate) fn tree_folded(&self) -> bool {
        let prefix = tree_key(self.view, "");
        self.collapsed_tree.iter().any(|k| k.starts_with(&prefix))
    }

    /// Projects window Cut (`cut`) or Copy of the selected project.
    pub(crate) fn clip_project(&mut self, cut: bool) {
        match self.selected_project_row() {
            Some(id) => {
                self.message = format!("Project {id} {}. Paste {}.", if cut { "cut" } else { "copied" }, if cut { "moves it under the EPS band you choose" } else { "copies it" });
                self.failure = false;
                self.project_clip = Some((id, cut));
            }
            None => self.report(Err("Select a project row first.".into())),
        }
    }

    /// Projects window Paste: the copy through Copy or Delete Project, the move through Project Placement.
    pub(crate) fn paste_project(&mut self) {
        let Some((id, cut)) = self.project_clip.clone() else {
            self.report(Err("Cut or copy a project first.".into()));
            return;
        };
        if cut {
            // The EPS band selected now is where the project goes (a project row's own band when a project is chosen).
            let target = self.projects.items.iter().find(|r| r.group && r.id == self.selected_project).map(|r| r.id.clone());
            self.open_eps_placement(id, target);
            self.project_clip = None;
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let window = crate::project_copy_ui::CopyDelete::for_project(self, &id);
                self.open_dialog(Dialog::ProjectCopyDelete(window));
            }
            #[cfg(target_arch = "wasm32")]
            self.report(Err("This is not available in the browser.".into()));
        }
    }

    /// Projects window Delete: the selected project through the reviewed Copy or Delete Project window.
    pub(crate) fn delete_project(&mut self) {
        match self.selected_project_row() {
            #[cfg(not(target_arch = "wasm32"))]
            Some(id) => {
                let window = crate::project_copy_ui::CopyDelete::for_project(self, &id);
                self.open_dialog(Dialog::ProjectCopyDelete(window));
            }
            #[cfg(target_arch = "wasm32")]
            Some(_) => self.report(Err("This is not available in the browser.".into())),
            None => self.report(Err("Select a project row first.".into())),
        }
    }

    /// Delete Project Summaries...: Summarize Project at its delete question.
    pub(crate) fn delete_project_summaries(&mut self) {
        let calendars = self.session.as_ref().map(crate::summaries_ui::calendars_of).unwrap_or_default();
        let mut draft = crate::summaries_ui::Draft::new(calendars);
        draft.delete_only = true;
        self.open_dialog(Dialog::Summarize { draft: Box::new(draft) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, depth: usize, group: bool) -> Row {
        Row {
            estimates: Default::default(), id: id.into(), name: String::new(), duration: String::new(), start: String::new(),
            finish: String::new(), group, depth, critical: false, milestone: false, actual_start: false, actual_finish: false,
            remaining_start: String::new(), total_float: crate::gantt::FloatValue::Hidden,
        }
    }

    #[test]
    fn a_folded_band_hides_what_is_under_it_until_the_next_band_of_its_level() {
        let rows = [row("SAM", 0, true), row("E1", 1, true), row("P1", 2, false), row("E2", 1, true), row("P2", 2, false)];
        let folded: BTreeSet<String> = [tree_key(View::Projects, "E1")].into();
        let shown: Vec<String> = visible(&rows, &folded, View::Projects).into_iter().map(|r| r.id).collect();
        assert_eq!(shown, ["SAM", "E1", "E2", "P2"]);
        // A WBS fold does not fold the Projects tree.
        let wbs: BTreeSet<String> = [tree_key(View::Wbs, "E1")].into();
        assert_eq!(visible(&rows, &wbs, View::Projects).len(), 5);
    }
}
