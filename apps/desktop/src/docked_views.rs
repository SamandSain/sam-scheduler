//! featviews-resource-assignments-window, the 25.12 release): Resource Assignments, Risks, Project Issues and Project Thresholds
//! open as tabs of the main window (the frame's tab strip: Projects, Risks, Project Issues, Project Thresholds,
//! Resources,...), each in the same place as the standard: its bar ("Layout:" and "Display" for Resource Assignments,
//! "Display: All Risks / Issues / Thresholds" for the others) over its table at the top, the details at the bottom.
//! They are views (`View::Assignments` and the others), so the standard per-window enable rules follow the view: The standard behaviour greys the
//! activity layout items (Table, Gantt Chart, Bars, Line Numbers, Progress Line and Spotlight, Relationship Lines,
//! Update Progress) and the Edit toolbar's Cut, Copy and Paste in all four, keeps Time Scale and Zoom only in Resource
//! Assignments and Details everywhere but Project Thresholds. Delete is live in Risks, Project Issues and Project
//! Thresholds once a row is chosen.
//!
//! click, Edit > Add adding a row and Edit > Delete deleting the chosen one, and the standard details tabs at the bottom with
//! every field edited in place (risk_ui.rs, issues_ui.rs, thresholds_ui.rs).
use crate::lang::{told, tr, trs};
use crate::app::{App, View};
use crate::grid_role::GridRole;
use crate::menus::Cmd;
use eframe::egui;

/// The standard details tabs of each view, in the standard order.
pub(crate) const RISK_TABS: [&str; 8] = ["General", "Impact", "Activities", "Description", "Cause", "Effect", "Notes", "User Defined Fields"];
pub(crate) const ISSUE_TABS: [&str; 4] = ["General", "Details", "Notes", "User Defined Fields"];
pub(crate) const THRESHOLD_TABS: [&str; 2] = ["General", "Details"];

/// The chosen row and details tab of Risks, Project Issues and Project Thresholds, and a Delete waiting for its answer.
#[derive(Default)]
pub(crate) struct Docked {
    pub risk: Option<String>,
    pub issue: Option<String>,
    /// An issue Edit > Add sent for review: its row is not in the table until the review is accepted, so the choice is kept until it is.
    pub issue_pending: Option<String>,
    pub threshold: Option<String>,
    pub risk_tab: usize,
    pub issue_tab: usize,
    pub threshold_tab: usize,
    /// Edit > Delete asked to delete this view's chosen row; the standard question is showing.
    pub deleting: Option<View>,
    /// The row chosen in Project Thresholds' Details tab Threshold Issues grid (an issue ID; gapsF2b).
    pub threshold_issue: Option<String>,
    /// The Threshold Issues grid's Delete asked to delete this issue; the question is showing.
    pub deleting_threshold_issue: Option<String>,
}

impl View {
    /// One of the docked views of this module.
    pub(crate) fn docked(self) -> bool {
        matches!(self, View::Assignments | View::Risks | View::Issues | View::Thresholds | View::Tracking | View::Reports | View::WindowAnalysis)
    }

    /// The view's caption in the window (and its frame tab).
    pub(crate) fn caption(self) -> &'static str {
        match self {
            View::Resources => "Resources",
            View::Projects => "Projects",
            View::Activities => "Activities",
            View::Wbs => "Work Breakdown Structure",
            View::Assignments => "Resource Assignments",
            View::Risks => "Risks",
            View::Issues => "Project Issues",
            View::Thresholds => "Project Thresholds",
            View::Tracking => "Tracking",
            View::Reports => "Reports",
            View::WindowAnalysis => "Window Analysis",
        }
    }

    /// Risks, Project Issues or Project Thresholds: the views whose rows Edit > Add and Delete act on.
    pub(crate) fn record_view(self) -> bool {
        matches!(self, View::Risks | View::Issues | View::Thresholds)
    }
}

/// The standard "Display:..." caption over the docked view's table.
fn display_caption(view: View) -> &'static str {
    match view {
        View::Risks => "Display: All Risks",
        View::Issues => "Display: All Issues",
        View::Thresholds => "Display: All Thresholds",
        _ => "Display",
    }
}

/// A view's table as expected: the column headings, then one row per record; a click on any cell chooses the row.
/// The grid is reported as one control named after the window.
pub(crate) fn record_table(ui: &mut egui::Ui, name: &str, heads: &[&str], rows: &[(String, Vec<String>)], chosen: &mut Option<String>) {
    egui::ScrollArea::both().id_salt((name, "docked-table")).auto_shrink([false, false]).show(ui, |ui| {
        crate::layout::table_grid((name, "docked-grid")).striped(true).num_columns(heads.len()).min_col_width(96.).show(ui, |ui| {
            for head in heads {
                crate::theme::strong(ui, *head);
            }
            ui.end_row();
            for (key, cells) in rows {
                let on = chosen.as_deref() == Some(key.as_str());
                let fill = crate::file_grid::RowFill::begin(ui);
                for (column, cell) in cells.iter().enumerate() {
                    let response = fill.cell(ui, on, cell.as_str());
                    // A blank cell has no text to read: it is named by its column and row, so every cell has a name.
                    let response = if cell.trim().is_empty() { response.accessible_name(trs(format!("{} of {key} (blank)", heads.get(column).copied().unwrap_or("Cell")))) } else { response };
                    if response.clicked() {
                        *chosen = Some(key.clone());
                    }
                }
                ui.end_row();
            }
        }).as_grid(ui, name);
        if rows.is_empty() {
            ui.add_space(crate::layout::SP_SM);
            ui.label(tr("Nothing is listed yet. Use Edit > Add to create the first one."));
        }
    });
}

/// The standard tab strip over a details pane.
pub(crate) fn tab_strip(ui: &mut egui::Ui, tabs: &[&str], current: &mut usize) {
    // r19: the details pane's own strip (theme::tab_strip): too narrow a pane scrolls the tabs by its arrows.
    crate::theme::tab_strip(ui, &format!("docked-tabs-{}", tabs.first().copied().unwrap_or_default()), |ui| {
        for (index, caption) in tabs.iter().enumerate() {
            if crate::theme::tab(ui, *current == index, caption).clicked() {
                *current = index;
            }
        }
    });
    crate::kit::rule(ui);
}

/// A caption above its field, as lays out these tabs.
pub(crate) fn above<R>(ui: &mut egui::Ui, caption: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.vertical(|ui| {
        // SAM's dump: Project Issues' Date Identified 9 px wide and 255 tall, the WBS Anticipated Dates).
        ui.add(egui::Label::new(told(caption)).wrap_mode(egui::TextWrapMode::Extend));
        add(ui)
    })
.inner
}

/// The standard field with a "..." button (TCDBEditButton): the value in a greyed box and the list to pick from behind "...".
/// Returns the key picked, if any. The "..." button is named after the standard Select window ("Select WBS", as
/// `compat_fields::lookup_button` names its windows).
pub(crate) fn pick(ui: &mut egui::Ui, shown: &str, name: &str, width: f32, enabled: bool, choices: impl FnOnce() -> Vec<(String, String)>) -> Option<String> {
    let mut picked = None;
    crate::kit::row(ui, |ui| {
        crate::compat_fields::shown_field(ui, shown, name, width);
        ui.add_enabled_ui(enabled, |ui| {
            ui.menu_button("...", |ui| {
                egui::ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                    for (key, label) in choices() {
                        if ui.button(told(label)).clicked() {
                            picked = Some(key);
                            ui.close();
                        }
                    }
                });
            })
.response
.on_hover_text(trs(format!("Select {name}")))
.accessible_name(trs(format!("Select {name}")));
        });
    });
    picked
}

/// A memo of a details tab (Description, Cause, Effect), committed as `compat_fields::commit_field` commits a field: the
/// typed text stays while `stored` is unchanged and is returned once the box is left.
pub(crate) fn commit_memo(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, stored: &str, name: &str, enabled: bool) -> Option<String> {
    let key = ui.make_persistent_id(("docked-commit-memo", salt));
    let mut text = ui.data(|d| d.get_temp::<(String, String)>(key)).filter(|(_, s)| s == stored).map_or_else(|| stored.to_owned(), |(t, _)| t);
    let response = ui
.add_enabled(enabled, egui::TextEdit::multiline(&mut text).desired_width(f32::INFINITY).desired_rows(6))
.accessible_name(told(name));
    let done = response.lost_focus();
    ui.data_mut(|d| {
        if done || text == stored {
            d.remove::<(String, String)>(key);
        } else {
            d.insert_temp(key, (text.clone(), stored.to_owned()));
        }
    });
    (done && text != stored).then_some(text)
}

/// The lowest number n for which `prefix` n is no ID in `taken` (ignoring case): R1, I1, T1 for a first new row.
pub(crate) fn next_id<'a>(prefix: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: std::collections::BTreeSet<String> = taken.map(str::to_ascii_lowercase).collect();
    (1..).map(|n| format!("{prefix}{n}")).find(|id| !taken.contains(&id.to_ascii_lowercase())).unwrap_or_else(|| prefix.to_owned())
}

/// A stored date as the user's Dates preference shows it (empty stays empty).
pub(crate) fn date_shown(stored: &str) -> String {
    crate::date_picker::shown(stored, crate::date_picker::Kind::Date, crate::rate_display::date_format().as_ref())
}

impl App {
    /// The OBS elements a Responsible Manager "..." lists (indented by depth), with "" first to clear it.
    pub(crate) fn obs_choices(&self) -> Vec<(String, String)> {
        let mut out = vec![(String::new(), String::new())];
        if let Ok(obs) = crate::obs_ui::load(self) {
            for (depth, node) in obs.tree() {
                let name = obs.nodes.get(&node).map(|n| n.name.clone()).unwrap_or_default();
                out.push((node, format!("{}{name}", "  ".repeat(depth))));
            }
        }
        out
    }

    /// The Responsible Manager the project record names for `subject` (`issue:<ID>`, `threshold:<ID>`), as its name.
    pub(crate) fn manager_shown(&self, doc: &sam_domain::workspace::ProjectDocument, subject: &str) -> String {
        let record = sam_domain::project_record::effective(doc);
        let Some(id) = record.responsible_managers.get(subject) else { return String::new() };
        let obs = crate::obs_ui::known(self);
        crate::planner_table::manager_label(id, obs.as_ref())
    }

    /// Opens (or focuses) a docked view: its frame tab joins the focused tab group, as the standard behaviour opens a window as a tab.
    pub(crate) fn open_docked(&mut self, view: View) {
        match view {
            View::Risks => self.risk_ui.open = true,
            View::Issues => self.issues_open = true,
            View::Thresholds => self.thresholds_open = true,
            _ => {}
        }
        self.view = view;
        if let Some(tab) = crate::frame_tabs::tab_of(view) {
            self.frame.focus(&tab);
        }
    }

    /// A docked view's tab closed: its window state is put away.
    pub(crate) fn close_docked(&mut self, view: View) {
        match view {
            View::Risks => self.risk_ui.open = false,
            View::Issues => self.issues_open = false,
            View::Thresholds => self.thresholds_open = false,
            _ => {}
        }
    }

    /// The windows' open marks (set by their commands and by other windows' buttons) open and close their tabs.
    pub(crate) fn sync_docked(&mut self) {
        for (open, view) in [(self.risk_ui.open, View::Risks), (self.issues_open, View::Issues), (self.thresholds_open, View::Thresholds)] {
            let Some(tab) = crate::frame_tabs::tab_of(view) else { continue };
            let shown = self.frame.contains(&tab);
            if open && !shown {
                self.open_docked(view);
            } else if !open && shown {
                self.frame.close(&tab);
                if self.view == view {
                    self.view = View::Activities;
                }
            }
        }
    }

    /// The chosen row of a record view, if any.
    fn docked_chosen(&self) -> Option<&String> {
        match self.view {
            View::Risks => self.docked.risk.as_ref(),
            View::Issues => self.docked.issue.as_ref(),
            View::Thresholds => self.docked.threshold.as_ref(),
            _ => None,
        }
    }

    /// for Delete in the record views).
    pub(crate) fn docked_greys(&self, cmd: Cmd) -> bool {
        if !self.view.docked() {
            return false;
        }
        let bars = matches!(cmd, Cmd::BarsDialog) && self.view != View::Tracking;
        let always = bars || matches!(
            cmd,
            Cmd::ShowTable | Cmd::ShowGantt | Cmd::GanttOptions | Cmd::LineNumbers | Cmd::ProgressLine
                | Cmd::ProgressSpotlight | Cmd::RelationshipLines | Cmd::UpdateProgress | Cmd::NetworkView | Cmd::ShowTraceLogic
                | Cmd::UsageSpreadsheet | Cmd::UsageProfile(_) | Cmd::CutActivities | Cmd::CopyActivities
                | Cmd::PasteActivities | Cmd::FillDown | Cmd::ZoomFit
);
        let delete = matches!(cmd, Cmd::Delete) && (!self.view.record_view() || self.docked_chosen().is_none());
        let timescale = matches!(cmd, Cmd::TimeScaleDialog | Cmd::ZoomIn | Cmd::ZoomOut) && !matches!(self.view, View::Assignments | View::Tracking);
        let details = matches!(cmd, Cmd::ToggleDetails | Cmd::ShowDetails | Cmd::HideDetails) && matches!(self.view, View::Thresholds | View::Tracking | View::Reports);
        always || delete || timescale || details
    }

    /// Edit > Add in a record view: the view's new row (risk_ui.rs, issues_ui.rs, thresholds_ui.rs). True when the view
    /// is one of them.
    pub(crate) fn docked_add(&mut self) -> bool {
        match self.view {
            View::Risks => self.add_risk(),
            View::Issues => self.add_issue(),
            View::Thresholds => self.add_threshold(),
            _ => return false,
        }
        true
    }

    /// Edit > Delete in a record view: The standard question for the chosen row. True when the view is one of them.
    pub(crate) fn docked_delete(&mut self) -> bool {
        if !self.view.record_view() {
            return false;
        }
        if self.docked_chosen().is_some() {
            self.docked.deleting = Some(self.view);
        }
        true
    }

    /// Draws the docked view in the main window's work area (the table part; the details are `docked_details`).
    pub(crate) fn docked_body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        match self.view {
            View::Assignments => self.assignments_view(ui, ctx),
            View::Tracking => self.tracking_view(ui, ctx),
            View::Reports => self.reports_view(ui, ctx),
            View::WindowAnalysis => self.window_analysis_view(ui, ctx),
            View::Risks | View::Issues | View::Thresholds => {
                // The standard bar over the table: Print Preview writes the table's page, as the dictionary windows do.
                let act = crate::compat_dictionary::display_menu(ui, "docked-display", display_caption(self.view), &crate::compat_dictionary::list_items(None));
                let print = act == Some(crate::compat_dictionary::DisplayAct::Print);
                match self.view {
                    View::Risks => self.show_risks(ui, print),
                    View::Issues => self.show_issues(ui, print),
                    _ => self.show_thresholds(ui, print),
                }
                self.docked_delete_question(ctx);
            }
            _ => {}
        }
    }

    /// The details part of a docked view: Resource Assignments' General and User Defined Fields tabs, and the record
    /// views' tabs.
    pub(crate) fn docked_details(&mut self, ui: &mut egui::Ui) {
        match self.view {
            View::Assignments => {
                let key = egui::Id::new("docked-assignment-tab");
                let mut tab = ui.ctx().data(|d| d.get_temp::<crate::assignment_window::Tab>(key)).unwrap_or_default();
                crate::assignment_window::details(self, ui, &mut tab);
                ui.ctx().data_mut(|d| d.insert_temp(key, tab));
            }
            View::Risks => self.risk_details(ui),
            View::Issues => self.issue_details(ui),
            View::Thresholds => self.threshold_details(ui),
            View::WindowAnalysis => self.window_analysis_details(ui),
            _ => {}
        }
    }

    /// The standard question before Edit > Delete removes the chosen row; Yes sends the view's removal command.
    fn docked_delete_question(&mut self, ctx: &egui::Context) {
        let Some(view) = self.docked.deleting else { return };
        if view != self.view {
            self.docked.deleting = None;
            return;
        }
        let text = match view {
            View::Risks => "Delete the selected risk?",
            View::Issues => "Delete the selected issue?",
            _ => "Delete the selected threshold? The issues it generated are deleted with it.",
        };
        use crate::compat_dictionary::Answer;
        match crate::compat_dictionary::message_box(ctx, "docked-delete", "Confirmation", text, &[Answer::Yes, Answer::No]) {
            Some(Answer::Yes) => {
                self.docked.deleting = None;
                match view {
                    View::Risks => self.delete_risk(),
                    View::Issues => self.delete_issue(),
                    _ => self.delete_threshold(),
                }
            }
            Some(_) => self.docked.deleting = None,
            None => {}
        }
    }

    /// Resource Assignments in the main window (the standard TfrmTaskRsrc): "Layout: <name>" and "Display" over the
    /// assignment table, units edited in its cells; the chosen row is the assignment the details show.
    fn assignments_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use sam_domain::planner_profiles::{Layout, View as Planner};
        let shown = self.planner_profiles.shown(Planner::Assignments).map(|(s, l)| (s.name.clone(), l.clone()));
        let (name, mut layout) = shown.unwrap_or_else(|| ("Activity Resource Assignments".to_owned(), Layout::standard(Planner::Assignments)));
        let mut open_layouts = false;
        crate::kit::row(ui, |ui| {
            open_layouts = ui.button(trs(format!("Layout: {name}"))).clicked();
            ui.menu_button(tr("Display"), |ui| {
                ui.checkbox(&mut layout.group_totals, tr("Group Totals"));
                ui.checkbox(&mut layout.grand_totals, tr("Grand Total"));
            });
        });
        if open_layouts {
            let panel = crate::planner_profiles::Panel::new(&self.planner_profiles, Planner::Assignments).without_table();
            self.open_dialog(crate::dialogs::Dialog::PlannerLayouts(Box::new(panel)));
        }
        // The main window reads this table's keys (main_cell_table is the Assignments table in this view).
        let table = crate::cell_edit::Table::Assignments;
        let (rows, unavailable) = crate::planner_table::rows(self, Planner::Assignments);
        if unavailable > 0 {
            ui.label(trs(format!("{unavailable} assignment record(s) from the source file cannot be shown.")));
        }
        let rows = crate::planner_table::arrange(rows, &layout);
        // The standard Display pane beside the table: Remaining Units per period, read only.
        let grid = crate::planner_table::usage_grid(ui, self, &rows);
        let usage = grid.as_deref().map(|grid| crate::planner_table::UsageColumn::of(grid, (ui.available_width() * 0.5).max(240.)));
        crate::planner_table::show_with_usage(ui, &rows, &layout, "", Planner::Assignments, Some((self.cells.get_mut(table), table)), usage.as_ref());
        self.run_cells(ctx, table);
        // The current cell's row is the assignment the details show.
        let current = self.cells.get(table).row.clone();
        if let Some((activity, resource)) = current.split_once('\u{1f}') {
            self.selected_assignment = format!("{activity}\n{resource}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_row_takes_the_lowest_free_number() {
        assert_eq!(next_id("R", ["r1", "R3"].into_iter()), "R2");
        assert_eq!(next_id("T", std::iter::empty()), "T1");
    }
}
