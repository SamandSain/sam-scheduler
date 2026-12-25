//! Main window frame (INTERFACE-027): the window tabs of the open projects and the global views, tab groups
//! (View > Tab Groups: New Horizontal Tab Group, New Vertical Tab Group, Merge), tiling, close with focus
//! restore, and the Status Bar's saved visibility. The model holds no egui state so it can be tested without a
//! window; app.rs draws it and keeps it in step with the open projects each frame.
//!
//! Horizontal means the groups are stacked top to bottom (a horizontal divider); Vertical means they sit side by
//! side (a vertical divider). The tab strips are tiled; the work area below shows the focused tab.

use crate::lang::trs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GlobalTab {
    Projects,
    Resources,
    /// The standard docked windows (screenblk3, docked_views.rs).
    Assignments,
    Risks,
    Issues,
    Thresholds,
    /// The standard Tracking and Reports windows.
    Tracking,
    Reports,
    /// Window Analysis (0.3).
    WindowAnalysis,
}

/// The frame tab of a view that has one of its own (Projects, Resources and the docked views); a project's Activities
/// and WBS share the project's tab.
pub(crate) fn tab_of(view: crate::app::View) -> Option<TabId> {
    use crate::app::View;
    Some(TabId::Global(match view {
        View::Projects => GlobalTab::Projects,
        View::Resources => GlobalTab::Resources,
        View::Assignments => GlobalTab::Assignments,
        View::Risks => GlobalTab::Risks,
        View::Issues => GlobalTab::Issues,
        View::Thresholds => GlobalTab::Thresholds,
        View::Tracking => GlobalTab::Tracking,
        View::Reports => GlobalTab::Reports,
        View::WindowAnalysis => GlobalTab::WindowAnalysis,
        View::Activities | View::Wbs => return None,
    }))
}

/// The view a global tab shows.
fn view_of_tab(tab: GlobalTab) -> crate::app::View {
    use crate::app::View;
    match tab {
        GlobalTab::Projects => View::Projects,
        GlobalTab::Resources => View::Resources,
        GlobalTab::Assignments => View::Assignments,
        GlobalTab::Risks => View::Risks,
        GlobalTab::Issues => View::Issues,
        GlobalTab::Thresholds => View::Thresholds,
        GlobalTab::Tracking => View::Tracking,
        GlobalTab::Reports => View::Reports,
        GlobalTab::WindowAnalysis => View::WindowAnalysis,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TabId {
    Project(String),
    Global(GlobalTab),
}

impl TabId {
    pub(crate) fn caption(&self) -> String {
        match self {
            TabId::Project(id) => id.clone(),
            TabId::Global(tab) => view_of_tab(*tab).caption().into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Orientation {
    /// Groups stacked top to bottom.
    #[default]
    Horizontal,
    /// Groups side by side.
    Vertical,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    pub tabs: Vec<TabId>,
    pub active: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FrameTabs {
    groups: Vec<Group>,
    orientation: Orientation,
    focused: usize,
    /// Most recently focused last; used to restore focus when a tab closes.
    history: Vec<TabId>,
}

impl Default for FrameTabs {
    fn default() -> Self {
        Self {
            groups: vec![Group { tabs: vec![TabId::Global(GlobalTab::Projects)], active: 0 }],
            orientation: Orientation::default(),
            focused: 0,
            history: vec![TabId::Global(GlobalTab::Projects)],
        }
    }
}

impl FrameTabs {
    pub(crate) fn groups(&self) -> &[Group] { &self.groups }
    pub(crate) fn orientation(&self) -> Orientation { self.orientation }
    pub(crate) fn focused_group(&self) -> usize { self.focused }
    pub(crate) fn group_count(&self) -> usize { self.groups.len() }
    /// New Horizontal / Vertical Tab Group can act: the focused group holds a second tab to move (new_group's own test;
    pub(crate) fn can_split(&self) -> bool { self.groups.get(self.focused).is_some_and(|g| g.tabs.len() >= 2) }

    pub(crate) fn focused_tab(&self) -> Option<&TabId> {
        let group = self.groups.get(self.focused)?;
        group.tabs.get(group.active)
    }

    fn locate(&self, tab: &TabId) -> Option<(usize, usize)> {
        self.groups.iter().enumerate().find_map(|(g, group)| group.tabs.iter().position(|t| t == tab).map(|t| (g, t)))
    }

    pub(crate) fn contains(&self, tab: &TabId) -> bool { self.locate(tab).is_some() }

    /// Every tab in strip order, group by group.
    pub(crate) fn all_tabs(&self) -> Vec<TabId> {
        self.groups.iter().flat_map(|g| g.tabs.iter().cloned()).collect()
    }

    /// Focuses a tab, opening it in the focused group when it is not open yet.
    pub(crate) fn focus(&mut self, tab: &TabId) {
        let (g, t) = match self.locate(tab) {
            Some(found) => found,
            None => {
                let group = &mut self.groups[self.focused];
                group.tabs.push(tab.clone());
                (self.focused, group.tabs.len() - 1)
            }
        };
        self.groups[g].active = t;
        self.focused = g;
        self.history.retain(|h| h != tab);
        self.history.push(tab.clone());
    }

    /// Closes a tab and returns the tab that now has focus. The Projects tab stays open. Focus returns to the most
    /// recently used tab of the same group, then of any group.
    pub(crate) fn close(&mut self, tab: &TabId) -> Option<TabId> {
        if *tab == TabId::Global(GlobalTab::Projects) { return None; }
        let (g, t) = self.locate(tab)?;
        let was_focused = self.focused_tab() == Some(tab);
        let group = &mut self.groups[g];
        group.tabs.remove(t);
        group.active = group.active.min(group.tabs.len().saturating_sub(1));
        self.history.retain(|h| h != tab);
        if self.groups[g].tabs.is_empty() {
            self.groups.remove(g);
            if self.focused > g || self.focused >= self.groups.len() { self.focused = self.focused.saturating_sub(1); }
        }
        if !was_focused { return self.focused_tab().cloned(); }
        let in_group = |h: &&TabId| self.groups.get(g.min(self.groups.len() - 1)).is_some_and(|gr| gr.tabs.contains(h));
        let next = self.history.iter().rev().find(in_group).or_else(|| self.history.last()).cloned()
.or_else(|| self.groups.first().and_then(|gr| gr.tabs.first().cloned()))?;
        self.focus(&next);
        Some(next)
    }

    /// New Horizontal / Vertical Tab Group: the focused group's active tab moves to a new group beside or below it.
    /// Needs a second tab in the group so no group is left empty.
    pub(crate) fn new_group(&mut self, orientation: Orientation) -> bool {
        let group = &mut self.groups[self.focused];
        if group.tabs.len() < 2 { return false; }
        let moved = group.tabs.remove(group.active);
        group.active = group.active.min(group.tabs.len() - 1);
        self.orientation = orientation;
        self.groups.insert(self.focused + 1, Group { tabs: vec![moved.clone()], active: 0 });
        self.focused += 1;
        self.history.retain(|h| *h != moved);
        self.history.push(moved);
        true
    }

    /// Merge: every group's tabs join the first group, keeping the focused tab focused.
    pub(crate) fn merge(&mut self) -> bool {
        if self.groups.len() < 2 { return false; }
        let focus = self.focused_tab().cloned();
        let mut tabs = Vec::new();
        for group in self.groups.drain(..) { tabs.extend(group.tabs); }
        let active = focus.and_then(|f| tabs.iter().position(|t| *t == f)).unwrap_or(0);
        self.groups = vec![Group { tabs, active }];
        self.focused = 0;
        true
    }

    /// Tiles the existing groups horizontally or vertically (a no-op with one group).
    pub(crate) fn tile(&mut self, orientation: Orientation) -> bool {
        if self.groups.len() < 2 { return false; }
        self.orientation = orientation;
        true
    }

    /// Keeps the tabs in step with what is open: one tab per open project (new ones join the focused group,
    /// closed ones leave), and the focus follows `focus` when it names a tab.
    pub(crate) fn sync(&mut self, open: &[String], focus: Option<&TabId>) {
        let stale: Vec<TabId> = self.all_tabs().into_iter()
.filter(|t| matches!(t, TabId::Project(id) if !open.contains(id))).collect();
        for tab in &stale { self.close(tab); }
        for id in open {
            let tab = TabId::Project(id.clone());
            if !self.contains(&tab) {
                let group = &mut self.groups[self.focused];
                group.tabs.push(tab);
            }
        }
        if let Some(tab) = focus {
            if self.focused_tab() != Some(tab) { self.focus(tab); }
        }
    }
}

impl crate::app::App {
    /// Keeps the frame's tabs in step with the open projects and draws the tab groups when there is more than one
    /// project or group. Groups are tiled top to bottom (Horizontal) or side by side (Vertical).
    pub(crate) fn frame_strip(&mut self, ui: &mut eframe::egui::Ui, ctx: &eframe::egui::Context) {
        use crate::{app::{Action, View}, menus::{Cmd, Pane}};
        use eframe::egui::self;
        let ids = self.open_group_ids();
        let active = self.session.as_ref().map(|s| s.document().input.project.id.clone());
        let focus = tab_of(self.view).or_else(|| active.clone().map(TabId::Project));
        self.frame.sync(&ids, focus.as_ref());
        // The standard behaviour shows the window tabs once a docked window (Resource Assignments, Risks, Project Issues, Project
        // Thresholds) is open beside the others.
        let docked_open = self.frame.all_tabs().iter().any(|t| matches!(t, TabId::Global(g) if view_of_tab(*g).docked()));
        if ids.len() < 2 && self.frame.group_count() < 2 && !docked_open { return; }
        let groups = self.frame.groups().to_vec();
        let focused = self.frame.focused_group();
        let mut clicked: Option<TabId> = None;
        let mut closed: Option<TabId> = None;
        let mut strip = |ui: &mut egui::Ui, gi: usize, group: &Group| {
            ui.horizontal_wrapped(|ui| {
                for (ti, tab) in group.tabs.iter().enumerate() {
                    // Every group's tabs use the window's own tab look, so a second group's project tab reads as a tab,
                    // not a chip floating beside the first (r14 mainwin).
                    let selected = ti == group.active && (gi == focused || ti == group.active);
                    if crate::theme::tab(ui, selected, &tab.caption()).clicked() { clicked = Some(tab.clone()); }
                    let closable = matches!(tab, TabId::Global(g) if *g != GlobalTab::Projects);
                    if closable && crate::theme::close_button(ui).on_hover_text(trs(format!("Close {}", tab.caption()))).clicked() { closed = Some(tab.clone()); }
                }
            });
        };
        if self.frame.orientation() == Orientation::Vertical {
            ui.columns(groups.len(), |columns| {
                for (gi, column) in columns.iter_mut().enumerate() { strip(column, gi, &groups[gi]); }
            });
        } else {
            for (gi, group) in groups.iter().enumerate() {
                if gi > 0 { crate::kit::rule(ui); }
                strip(ui, gi, group);
            }
        }
        if let Some(TabId::Global(tab)) = &closed {
            self.close_docked(view_of_tab(*tab));
        }
        let next = if let Some(tab) = closed { self.frame.close(&tab) } else {
            clicked.inspect(|tab| self.frame.focus(tab))
        };
        match next {
            Some(TabId::Global(GlobalTab::Projects)) => self.run(Cmd::Go(Pane::Projects, false), ctx),
            Some(TabId::Global(GlobalTab::Resources)) => self.run(Cmd::Go(Pane::Resources, true), ctx),
            Some(TabId::Global(tab)) => self.open_docked(view_of_tab(tab)),
            Some(TabId::Project(id)) if active.as_deref() == Some(id.as_str()) => {
                if matches!(self.view, View::Projects | View::Resources) || self.view.docked() { self.run(Cmd::Go(Pane::Activities, false), ctx); }
            }
            Some(TabId::Project(id)) => self.request(Action::Open(id), ctx),
            None => {}
        }
    }
}

const STATE_FILE: &str = "frame.json";

/// The saved Status Bar visibility of a workspace folder; shown when nothing was saved.
pub(crate) fn load_status_visible(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(STATE_FILE)).ok()
.and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
.and_then(|v| v.get("status_bar_visible").and_then(serde_json::Value::as_bool))
.unwrap_or(true)
}

/// Saves the Status Bar visibility beside the workspace. A workspace that is not a folder keeps nothing.
pub(crate) fn save_status_visible(dir: &Path, visible: bool) -> Result<(), String> {
    if !dir.is_dir() { return Ok(()); }
    let text = serde_json::json!({ "status_bar_visible": visible }).to_string();
    std::fs::write(dir.join(STATE_FILE), text).map_err(|e| format!("Could not save the Status Bar setting: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(id: &str) -> TabId { TabId::Project(id.into()) }
    fn open(ids: &[&str]) -> Vec<String> { ids.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn open_projects_get_tabs_and_focus_follows() {
        let mut f = FrameTabs::default();
        f.sync(&open(&["A", "B"]), Some(&project("B")));
        assert_eq!(f.all_tabs(), vec![TabId::Global(GlobalTab::Projects), project("A"), project("B")]);
        assert_eq!(f.focused_tab(), Some(&project("B")));
    }

    #[test]
    fn closing_restores_focus_to_the_previous_tab_and_keeps_projects_tab() {
        let mut f = FrameTabs::default();
        f.sync(&open(&["A", "B"]), Some(&project("A")));
        f.focus(&project("B"));
        assert_eq!(f.close(&project("B")), Some(project("A")));
        assert_eq!(f.close(&TabId::Global(GlobalTab::Projects)), None);
        assert!(f.contains(&TabId::Global(GlobalTab::Projects)));
        f.sync(&open(&[]), None);
        assert_eq!(f.all_tabs(), vec![TabId::Global(GlobalTab::Projects)]);
        assert_eq!(f.focused_tab(), Some(&TabId::Global(GlobalTab::Projects)));
    }

    #[test]
    fn new_group_tiles_merge_rejoins() {
        let mut f = FrameTabs::default();
        f.sync(&open(&["A"]), Some(&project("A")));
        assert!(f.new_group(Orientation::Vertical));
        assert_eq!((f.group_count(), f.orientation(), f.focused_group()), (2, Orientation::Vertical, 1));
        assert_eq!(f.focused_tab(), Some(&project("A")));
        assert!(!f.new_group(Orientation::Horizontal), "a one-tab group cannot split");
        assert!(f.tile(Orientation::Horizontal));
        assert_eq!(f.orientation(), Orientation::Horizontal);
        assert!(f.merge());
        assert_eq!(f.group_count(), 1);
        assert_eq!(f.focused_tab(), Some(&project("A")));
        assert!(!f.merge());
    }

    #[test]
    fn closing_the_last_tab_of_a_group_removes_the_group_and_refocuses() {
        let mut f = FrameTabs::default();
        f.sync(&open(&["A"]), Some(&project("A")));
        f.new_group(Orientation::Horizontal);
        assert_eq!(f.close(&project("A")), Some(TabId::Global(GlobalTab::Projects)));
        assert_eq!(f.group_count(), 1);
    }

    #[test]
    fn status_bar_visibility_is_saved_and_defaults_shown() {
        let dir = std::env::temp_dir().join(format!("sam-frame-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(load_status_visible(&dir));
        save_status_visible(&dir, false).unwrap();
        assert!(!load_status_visible(&dir));
        save_status_visible(&dir, true).unwrap();
        assert!(load_status_visible(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }
}
