//! View > Activity Critical Path and its toolbar: release 25 filters the Activities view to the activities on
//! the critical paths of the selected activity (sam_commands::critical_paths). Backward, Resource, Forward and
//! Backward-and-forward paths; Show More / Fewer Paths change the number of paths (1 to 30), Select Paths to Show sets
//! it; Enable Group and Sort keeps the layout's grouping and sorting (otherwise the rows run path by path, most critical
//! path first). Pressing the applied direction again shows every activity again.
use crate::lang::{tr, trs};
use crate::app::App;
use eframe::egui;
use std::collections::BTreeMap;
use sam_commands::critical_paths::{self, Direction, MAX_PATHS, Member};

/// The applied view.
#[derive(Clone, Debug)]
pub(crate) struct CriticalPathView {
    pub project: String,
    pub activity: String,
    pub direction: Direction,
    pub count: u32,
    pub group_sort: bool,
    pub members: Vec<Member>,
    pub available: u32,
}

/// The direction of the toolbar's n-th button: 0 Backward, 1 Resource, 2 Forward, 3 Backward and forward.
pub(crate) fn direction_of(n: u8) -> Direction {
    match n {
        0 => Direction::Backward,
        1 => Direction::Resource,
        2 => Direction::Forward,
        _ => Direction::Both,
    }
}

/// Keeps the rows of the view's members, in path order unless group and sort stays on.
pub(crate) fn filter_rows(rows: &mut Vec<crate::gantt::Row>, view: &CriticalPathView) {
    let path_of = |id: &str| view.members.iter().find(|m| m.id == id).map(|m| m.path);
    rows.retain(|r| !r.group && path_of(&r.id).is_some());
    if !view.group_sort {
        rows.sort_by_key(|r| path_of(&r.id).unwrap_or(u32::MAX));
    }
}

fn numbers_id() -> egui::Id {
    egui::Id::new("compat-critical-path-numbers")
}

/// The Critical Path Number column's cell: the number of the path the applied view puts `activity` on, else blank.
pub(crate) fn number_text(ctx: &egui::Context, activity: &str) -> String {
    ctx.data(|d| d.get_temp::<std::sync::Arc<BTreeMap<String, u32>>>(numbers_id()))
.and_then(|m| m.get(activity).map(u32::to_string))
.unwrap_or_default()
}

impl App {
    /// Publishes the applied view's path numbers for the table's Critical Path Number column (once a frame).
    pub(crate) fn publish_critical_path_numbers(&self, ctx: &egui::Context) {
        match &self.critical_path {
            Some(v) => {
                let map: BTreeMap<String, u32> = v.members.iter().map(|m| (m.id.clone(), m.path)).collect();
                ctx.data_mut(|d| d.insert_temp(numbers_id(), std::sync::Arc::new(map)));
            }
            None => ctx.data_mut(|d| d.remove::<std::sync::Arc<BTreeMap<String, u32>>>(numbers_id())),
        }
    }

    /// The paths of the applied view, recomputed from the saved result.
    pub(crate) fn recompute_critical_path(&mut self) {
        let Some(v) = &self.critical_path else { return };
        let Some(session) = &self.session else { self.critical_path = None; return };
        if session.document().input.project.id != v.project {
            self.critical_path = None;
            return;
        }
        match critical_paths::paths(session.state(), &v.activity, v.direction, v.count) {
            Ok(p) => {
                let view = self.critical_path.as_mut().unwrap();
                view.members = p.members;
                view.available = p.available;
            }
            Err(_) => self.critical_path = None,
        }
    }

    /// One of the four "Show... Critical Paths" buttons. The applied direction again turns the filter off.
    pub(crate) fn show_critical_paths(&mut self, n: u8) {
        let direction = direction_of(n);
        if self.critical_path.as_ref().is_some_and(|v| v.direction == direction && v.activity == self.selected) {
            self.critical_path = None;
            self.refresh_layout();
            return;
        }
        let Some(session) = &self.session else { return };
        if self.selected.is_empty() {
            self.report(Ok("Select an activity to show its critical paths.".into()));
            return;
        }
        let count = self.critical_path.as_ref().map_or(1, |v| v.count);
        match critical_paths::paths(session.state(), &self.selected, direction, count) {
            Ok(p) => {
                let group_sort = self.critical_path.as_ref().is_some_and(|v| v.group_sort);
                let stale = p.results != "current";
                self.critical_path = Some(CriticalPathView {
                    project: session.document().input.project.id.clone(), activity: self.selected.clone(), direction,
                    count, group_sort, members: p.members, available: p.available,
                });
                if stale {
                    self.report(Ok("The project changed after the last Schedule, so the paths are the last saved ones. Press F9 to reschedule.".into()));
                }
            }
            Err(e) => self.report(Err(e.to_string())),
        }
        self.refresh_layout();
    }

    /// The applied view read again from the project as it is now, after any change to it (edit_rules.rs rule 4): an
    /// edit, Undo or a new Schedule shows the current paths at once. A view of another project, or of an activity that
    /// is gone, closes (the standard behaviour shows every activity again).
    pub(crate) fn refresh_critical_path(&mut self) {
        let (Some(v), Some(session)) = (&self.critical_path, &self.session) else { return };
        if v.project != session.document().input.project.id {
            self.critical_path = None;
            return;
        }
        match critical_paths::paths(session.state(), &v.activity, v.direction, v.count) {
            Ok(p) => {
                if let Some(v) = &mut self.critical_path {
                    v.members = p.members;
                    v.available = p.available;
                }
            }
            Err(_) => self.critical_path = None,
        }
    }

    /// Show More Paths (delta 1) and Show Fewer Paths (-1).
    pub(crate) fn more_critical_paths(&mut self, delta: i32) {
        let Some(v) = &mut self.critical_path else {
            self.report(Ok("Show an activity critical path first.".into()));
            return;
        };
        v.count = (v.count as i32 + delta).clamp(1, MAX_PATHS as i32) as u32;
        self.refresh_layout();
    }

    /// Select Paths to Show: the number of paths, 1 to 30.
    pub(crate) fn select_critical_paths(&mut self) {
        match &self.critical_path {
            Some(v) => self.critical_select = Some(v.count),
            None => self.report(Ok("Show an activity critical path first.".into())),
        }
    }

    pub(crate) fn toggle_critical_group_sort(&mut self) {
        if let Some(v) = &mut self.critical_path {
            v.group_sort = !v.group_sort;
            self.refresh_layout();
        } else {
            self.report(Ok("Show an activity critical path first.".into()));
        }
    }

    /// Draws Select Paths to Show while it is open (called once a frame).
    pub(crate) fn show_critical_select(&mut self, ctx: &egui::Context) {
        let Some(mut n) = self.critical_select else { return };
        let (mut ok, mut cancel) = (false, false);
        let modal = crate::theme::Modal::new(egui::Id::new("compat-critical-paths-select")).show(ctx, |ui| {
            crate::theme::heading(ui, "Select Paths to Show");
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Number of paths to show"));
                ui.add(egui::DragValue::new(&mut n).range(1..=MAX_PATHS)).labelled_by(caption.id);
            });
            if let Some(v) = &self.critical_path {
                ui.weak(trs(format!("{} critical path(s) found for {}.", v.available, v.activity)));
            }
            (ok, cancel) = crate::dialogs::button_row(ui, "OK", true);
        });
        cancel |= crate::kit::dismissed(&modal);
        if ok {
            if let Some(v) = &mut self.critical_path { v.count = n.clamp(1, MAX_PATHS); }
            self.critical_select = None;
            self.refresh_layout();
        } else if cancel {
            self.critical_select = None;
        } else {
            self.critical_select = Some(n);
        }
    }
}
