//! have and SAM lacked. Each runs an existing SAM path: links go through `App::apply` (the reviewed Preview →
//! Commit route), the view choices only change what the window shows, and the rest open existing dialogs.
use crate::lang::{told, tr, trs, word};
use crate::app::{App, View};
use crate::dialogs::Dialog;
use crate::gantt::Row;
use crate::menus::{self, Bar, Cmd, Pane, TOOLBAR_NAMES};
use crate::theme::CRITICAL;
use eframe::egui;
use sam_commands::{Command, editing_batches::NewRelationship};
use sam_domain::layouts::DateBand;
use sam_domain::project_record::ProjectStatus;
use std::collections::BTreeSet;

/// File > Recent Projects keeps this many (lists four).
pub(crate) const RECENT_LIMIT: usize = 4;

/// Puts `id` first in the recent list, without duplicates, keeping at most [`RECENT_LIMIT`].
pub(crate) fn remember_recent(list: &mut Vec<String>, id: &str) {
    list.retain(|x| x != id);
    list.insert(0, id.to_owned());
    list.truncate(RECENT_LIMIT);
}

/// Edit > Link Activities (the standard help: the selected activities are linked finish-to-start in the order they are
/// listed): one link from each activity to the next, no lag.
pub(crate) fn links_in_order(ids: &[String]) -> Vec<NewRelationship> {
    ids.windows(2)
.map(|pair| NewRelationship {
            predecessor: pair[0].clone(),
            successor: pair[1].clone(),
            relationship_type: "FS".into(),
            lag_hours: 0,
        })
.collect()
}

/// View > Filter By > Status: whether a project with `status` passes filter `n` (3 Active, 4 Inactive, 5 Planned,
/// 6 What-if, 7 Non What-if).
pub(crate) fn status_passes(n: u8, status: ProjectStatus) -> bool {
    match n {
        3 => status == ProjectStatus::Active,
        4 => status == ProjectStatus::Inactive,
        5 => status == ProjectStatus::Planned,
        6 => status == ProjectStatus::WhatIf,
        7 => status != ProjectStatus::WhatIf,
        _ => true,
    }
}

/// View > Group and Sort by > List: the projects under the list's first row, without EPS bands.
pub(crate) fn flatten_projects(rows: &mut Vec<Row>) {
    let Some(root) = rows.first().map(|r| (r.id.clone(), r.depth)) else { return };
    rows.retain(|r| !r.group || r.id == root.0);
    for r in rows.iter_mut().skip(1) {
        r.depth = root.1 + 1;
    }
}

/// View > Progress Spotlight: a band from the Data Date over the next week. The standard help spotlights the next update
/// period; SAM uses one week (its default timescale), unverified against the expected result.
pub(crate) fn spotlight_band(data_date: &str) -> Result<DateBand, String> {
    let day = data_date.get(..10).unwrap_or(data_date);
    let from = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| format!("The Data Date {data_date} is not a date."))?;
    let to = from + chrono::Days::new(7);
    Ok(DateBand { from: from.format("%Y-%m-%d").to_string(), to: Some(to.format("%Y-%m-%d").to_string()) })
}

/// Shows or hides every curtain attachment; returns how many changed.
pub(crate) fn set_curtains_shown(gantt: &mut sam_domain::layouts::GanttSettings, shown: bool) -> usize {
    let mut changed = 0;
    for curtain in &mut gantt.curtains {
        if curtain.visible != shown {
            curtain.visible = shown;
            changed += 1;
        }
    }
    changed
}

/// The key a hidden details tab is kept under.
pub(crate) fn detail_key(pane: Pane, caption: &str) -> String {
    format!("{pane:?}/{caption}")
}

/// The details tabs a new user does not see until Customize Activity Details shows them: The 25.12 release opens the Activities
/// details with its twelve tabs (General to Summary, the project-open capture), so SAM's User Defined Fields
/// and Discussion tabs wait in Customize Activity Details' list.
pub(crate) fn compat_hidden_detail_tabs() -> BTreeSet<String> {
    ["User Defined Fields", "Discussion"].iter().map(|caption| detail_key(Pane::Activities, caption)).collect()
}

/// Discussion is where the people of a shared project write to each other, so there it stands in the open until this person hides it.
/// In a project of one's own it has nothing to show and waits in the list as above. Hidden there and hidden here are two choices.
fn tab_key(pane: Pane, caption: &str, shared: bool) -> String {
    let key = detail_key(pane, caption);
    if shared && caption == "Discussion" { key + "/shared" } else { key }
}

/// Replaces `pane`'s entries in `hidden` with the tabs `shown` leaves out (in menus.rs order); refuses to hide all.
pub(crate) fn set_shown_tabs(hidden: &mut BTreeSet<String>, pane: Pane, shown: &[bool], shared: bool) -> Result<(), String> {
    let tabs = menus::detail_tabs(pane);
    if shown.len() != tabs.len() || !shown.iter().any(|s| *s) {
        return Err("Keep at least one tab shown.".into());
    }
    for (tab, on) in tabs.iter().zip(shown) {
        let key = tab_key(pane, tab.caption, shared);
        if *on {
            hidden.remove(&key);
        } else {
            hidden.insert(key);
        }
    }
    Ok(())
}

fn pane_of(view: View) -> Pane {
    match view {
        View::Projects => Pane::Projects,
        View::Wbs => Pane::Wbs,
        View::Activities => Pane::Activities,
        View::Resources => Pane::Resources,
        // The docked windows have no Customize Details of their own; the Activities set stands in.
        View::Assignments | View::Risks | View::Issues | View::Thresholds | View::Tracking | View::Reports | View::WindowAnalysis => Pane::Activities,
    }
}

fn window_name(pane: Pane) -> &'static str {
    match pane {
        Pane::Projects => "Project",
        Pane::Wbs => "WBS",
        Pane::Activities => "Activity",
        Pane::Resources => "Resource",
    }
}

impl App {
    /// Runs the U2 commands; false for any other command.
    pub(crate) fn run_menu_command(&mut self, cmd: Cmd, ctx: &egui::Context) -> bool {
        match cmd {
            Cmd::LinkActivities => self.link_selected_activities(),
            Cmd::IndentActivities => self.move_selected_activities(true),
            Cmd::OutdentActivities => self.move_selected_activities(false),
            Cmd::SelectAll => self.select_all_activities(),
            Cmd::Eps => self.open_enterprise_project_structure(),
            Cmd::ResourceCurves => {
                if self.session.is_some() {
                    self.open_curve_dictionary();
                } else {
                    self.open_global_dictionary(crate::global_dictionary_window::Kind::Curves);
                }
            }
            Cmd::GanttOptions => {
                if self.session.is_some() {
                    // Its own window (r17), not the combined layouts window.
                    self.open_layout_part(crate::layout_windows::Part::Attachments);
                } else {
                    // No project: the workspace's global layout.
                    self.open_global_layout(ctx);
                }
            }
            Cmd::BarsDialog => self.open_view_dialog(crate::view_dialogs::Which::Bars),
            Cmd::TimeScaleDialog => self.open_view_dialog(crate::view_dialogs::Which::TimeScale),
            Cmd::TableFontRow => self.open_view_dialog(crate::view_dialogs::Which::TableFont),
            Cmd::ProgressSpotlight => self.toggle_progress_spotlight(),
            Cmd::CurtainsShown(shown) => self.show_all_curtains(shown),
            Cmd::ProjectsFilter(n) => {
                self.projects_filter = n;
                let result = self.refresh_projects();
                match result {
                    Err(e) => self.report(Err(e)),
                    Ok(()) if self.projects_filter == 0 => self.report(Ok("Showing all projects.".into())),
                    Ok(()) => {
                        let shown = self.projects.items.iter().filter(|r| !r.group).count();
                        self.report(Ok(format!("Filter on: showing {shown} of {} projects.", self.projects_total.max(shown))));
                    }
                }
            }
            Cmd::ProjectsGroupBy(n) => {
                // Group the Projects table by that field (a view choice; the saved layout is not changed).
                self.projects_group_by = self.projects_group_column(n);
                self.report(Ok(match self.projects_group_by {
                    Some(_) => "The Projects window is now grouped by that field.".to_owned(),
                    None => "No project has that field to group by, so the list is not grouped.".to_owned(),
                }));
            }
            Cmd::ProjectsColumns(n) => {
                self.projects_columns = Some(self.projects_column_set(n));
                self.projects_columns_set = Some(n);
                self.report(Ok(format!("The Projects window now shows the {} columns.", ["Size", "Responsible Manager", "Dates"].get(n as usize).copied().unwrap_or("chosen"))));
            }
            Cmd::ProjectsGroup(eps) => {
                self.projects_group_by = None;
                self.projects_flat = !eps;
                let result = self.refresh_projects();
                match result {
                    Err(e) => self.report(Err(e)),
                    Ok(()) => self.report(Ok(if eps { "Projects are grouped under their EPS." } else { "Projects are listed as a plain list." }.into())),
                }
            }
            Cmd::UsageSpreadsheet | Cmd::UsageProfile(_) => self.open_bottom_usage(cmd),
            Cmd::CustomizeDetails => {
                let pane = pane_of(self.view);
                let shown = menus::detail_tabs(pane)
.iter()
.map(|t| self.detail_tab_shown(pane, t.caption))
.collect();
                self.open_dialog(Dialog::CustomizeDetails { pane, shown });
            }
            Cmd::RecentProject(i) => {
                if let Some(id) = self.recent_projects.get(i as usize).cloned() {
                    if self.projects.items.iter().any(|r| !r.group && r.id == id) {
                        self.run(Cmd::Go(Pane::Projects, false), ctx);
                        self.selected_project = id;
                        self.run(Cmd::OpenSelectedProject, ctx);
                    } else {
                        // A project deleted since the list was read: refused and taken off the list.
                        self.recent_projects.retain(|x| *x != id);
                        crate::recent_projects::save(&self.workspace_path, &self.recent_projects);
                        self.report(Err(format!("Project {id} is no longer in this workspace, so it is taken off File > Recent Projects.")));
                    }
                }
            }
            Cmd::ResourceShifts => self.open_shift_catalog(),
            Cmd::StepTemplates => {
                if self.session.is_some() && self.lan.active() {
                    // A shared project's server keeps its templates with the project: the same window over them.
                    self.open_dialog(crate::dialogs::Dialog::StepTemplates { state: Box::default() });
                } else {
                    self.open_global_dictionary(crate::global_dictionary_window::Kind::Templates);
                }
            }
            Cmd::AutoReorganize => {
                self.reorganization.toggle();
                self.refresh_layout();
            }
            Cmd::ProgressLine => self.toggle_progress_line(),
            Cmd::ExportToExcel => self.export_table_to_excel(),
            Cmd::StoredImages => self.open_stored_images(),
            Cmd::PrintSetup => self.open_print_setup(),
            // The planner windows (Projects, WBS, Assignments) keep their own print window with its page setup; their
            // Print Preview is the shared Print Preview window, as the standard.
            Cmd::PrintPreview if self.planner_view().is_some() => {
                if let Some(view) = self.planner_view() {
                    let layout = self.planner_profiles.shown(view).map_or_else(
                        || sam_domain::planner_profiles::Layout::window_default(view), |(_, layout)| layout.clone(),
);
                    self.open_planner_preview(view, layout);
                }
            }
            Cmd::PageSetup if self.planner_view().is_some() => self.run(Cmd::Print, ctx),
            Cmd::PageSetup if self.visualizer_view && self.view == crate::app::View::Activities => self.run(Cmd::Print, ctx),
            Cmd::PageSetup => self.open_page_setup(),
            Cmd::PrintPreview if self.visualizer_view && self.view == crate::app::View::Activities => self.run(Cmd::Print, ctx),
            Cmd::PrintPreview => self.open_print_preview(None),
            Cmd::ProjectExpenses => self.open_expenses_window(),
            Cmd::ResourcesByRole => self.open_resources_by_role(),
            Cmd::CriticalPaths(n) => self.show_critical_paths(n),
            Cmd::MorePaths => self.more_critical_paths(1),
            Cmd::FewerPaths => self.more_critical_paths(-1),
            Cmd::SelectPaths => self.select_critical_paths(),
            Cmd::CriticalGroupSort => self.toggle_critical_group_sort(),
            Cmd::ExternalApplications => self.open_external_applications(),
            _ => return false,
        }
        true
    }

    fn link_selected_activities(&mut self) {
        let ids = self.ordered_activity_selection();
        if ids.len() < 2 {
            self.report(Err("Select two or more activities to link.".into()));
            return;
        }
        if let Err(error) = self.apply(Command::AddRelationships { links: links_in_order(&ids) }) {
            self.report(Err(error));
        }
    }

    /// Alt+Shift+Minus folds the summary the selection is under (the one above it when that is folded already), Alt+Shift+Plus opens
    /// it again, as in Microsoft Project. Only in a table grouped by the WBS.
    pub(crate) fn fold_summary(&mut self, open: bool) {
        let layout = self.visible_layout();
        if layout.grouping != sam_domain::layouts::ActivityGrouping::Wbs || !layout.group_by.is_empty() { return; }
        let Some(session) = &self.session else { return };
        let input = &session.document().input;
        let mut band = input.activities.iter().find(|a| a.id == self.selected).map_or_else(|| self.selected_wbs.clone(), |a| a.wbs.clone());
        if open {
            if !self.collapsed_activity_groups.remove(&band) { return; }
        } else {
            while self.collapsed_activity_groups.contains(&band) {
                let Some(above) = input.wbs.iter().find(|w| w.id == band).and_then(|w| w.parent.clone()) else { return };
                band = above;
            }
            if band.is_empty() || !self.select_activity(String::new()) { return; }
            self.selected_activities.clear();
            self.selection_anchor.clear();
            self.collapsed_activity_groups.insert(band.clone());
            self.selected_wbs = band;
        }
        self.refresh_layout();
    }

    /// Indent or Outdent, as one step to undo. The activity above is the one on the table's line above the first selected.
    fn move_selected_activities(&mut self, inward: bool) {
        let ids = self.ordered_activity_selection();
        let rows = &self.cells.get(crate::cell_edit::Table::Activities).rows;
        let above = ids.first().and_then(|first| rows.iter().position(|row| row == first)).and_then(|at| rows.get(at.checked_sub(1)?)).cloned();
        let commands = self.session.as_ref().ok_or_else(|| "Open a project first.".to_owned()).and_then(|s| {
            if inward { sam_commands::outline::indent(s.document(), above.as_deref(), &ids) } else { sam_commands::outline::outdent(s.document(), &ids) }
        });
        if let Err(error) = commands.and_then(|commands| self.apply_all(commands)) { self.report(Err(error)); }
    }

    fn select_all_activities(&mut self) {
        if self.view == View::Projects {
            // The standard Select All in the Projects window selects every project row listed.
            let ids: Vec<String> = self.projects.items.iter().filter(|r| !r.group).map(|r| r.id.clone()).collect();
            let Some(first) = ids.first().cloned() else { return };
            if !ids.contains(&self.selected_project) {
                self.selected_project = first.clone();
            }
            self.project_anchor = first;
            self.selected_projects = ids.into_iter().collect();
            return;
        }
        if self.view != View::Activities {
            self.report(Err("Select All selects the rows of the Activities window.".into()));
            return;
        }
        let ids: Vec<String> = self.activity_rows.items.iter().filter(|r| !r.group).map(|r| r.id.clone()).collect();
        let Some(first) = ids.first().cloned() else { return };
        if !ids.contains(&self.selected) {
            self.selected = first.clone();
        }
        self.selection_anchor = first;
        self.selected_activities = ids.into_iter().collect();
    }

    /// Enterprise > Resource Shifts: SAM keeps the shift catalog with the project's resources, so this opens the
    /// Resource Shifts dialog, which starts on its "Define a shift" part (the catalog), for the selected resource or
    /// else the first one.
    fn open_shift_catalog(&mut self) {
        let Some(s) = &self.session else {
            self.open_global_dictionary(crate::global_dictionary_window::Kind::Shifts);
            return;
        };
        let directory = &s.document().resource_directory;
        let id = if directory.iter().any(|r| r.id == self.selected_resource) {
            Some(self.selected_resource.clone())
        } else {
            directory.first().map(|r| r.id.clone())
        };
        // With no resource to carry a shift (or none that may change), the shifts open as the workspace's own list: the
        // window always opens (r14 dictui; it used to report a red line and show nothing).
        let usable = id.as_ref().is_some_and(|id| crate::resource_shifts_ui::Draft::new(s.document(), id).is_ok());
        match id {
            Some(id) if usable => self.open_resource_shifts(&id),
            // A company project's shifts are defined on one of its resources: the workspace's own list is not the company's.
            _ if self.lan.active() => {
                let why = match (&id, s_error(&self.session, id.as_deref())) {
                    (None, _) => "This project has no resources yet. A shift is defined on one of a project's resources, so add a resource first (Enterprise > Resources), then open Resource Shifts again.".to_owned(),
                    (_, Some(error)) => format!("Resource Shifts cannot open for this project: {error}"),
                    _ => "Resource Shifts cannot open for this project.".to_owned(),
                };
                self.info_box = Some(("Resource Shifts".into(), why));
            }
            _ => self.open_global_dictionary(crate::global_dictionary_window::Kind::Shifts),
        }
    }

    fn open_enterprise_project_structure(&mut self) {
        if self.lan.active() {
            self.open_dialog(Dialog::SharedEps(crate::eps_ui::Shared::opened(crate::sign_in_ui::fixed_origin(self.lan.target().0))));
        } else if self.store.is_none() {
            // No local workspace (always so in the browser): the EPS is the server's.
            match crate::sign_in_ui::signed_in_origin() {
                Some(origin) => self.open_dialog(Dialog::SharedEps(crate::eps_ui::Shared::opened(origin))),
                None => self.report(Err("Sign in to a SAM server first (File > Open Project...).".into())),
            }
        } else {
            self.open_eps(None);
        }
    }

    fn toggle_progress_spotlight(&mut self) {
        let Some(s) = &self.session else {
            self.report(Err("Open a project to spotlight its next update period.".into()));
            return;
        };
        let data_date = s.document().input.project.data_date.clone();
        let mut layout = self.visible_layout();
        layout.gantt.spotlight = match layout.gantt.spotlight {
            Some(_) => None,
            None => match spotlight_band(&data_date) {
                Ok(band) => Some(band),
                Err(e) => {
                    self.report(Err(e));
                    return;
                }
            },
        };
        // A preview of the layout: nothing is saved until the layout is saved through its own review.
        self.layout_preview = Some(layout);
        self.refresh_layout();
    }

    /// View > Progress Line and the Tools toolbar's Progress Line switch: shows or hides the progress line
    /// Bar Chart Options' Progress Line tab sets up, as a layout preview (saved with the layout through its review).
    fn toggle_progress_line(&mut self) {
        if self.session.is_none() {
            self.report(Err("Open a project: the progress line belongs to its Activities layout.".into()));
            return;
        }
        let mut layout = self.visible_layout();
        layout.gantt.options.progress_line = !layout.gantt.options.progress_line;
        if layout.uses_version_5() {
            layout.version = sam_domain::layouts::LAYOUT_VERSION;
        }
        self.layout_preview = Some(layout);
        self.refresh_layout();
    }

    /// The Activities table as it is shown (the layout's columns, its group bands and rows in their order) for Export to
    /// Excel: the column titles and one row of cell texts per table row. A band's text sits in its first column.
    pub(crate) fn table_for_excel(&self) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
        let report = match &self.layout_report {
            Some(Ok(report)) => report,
            Some(Err(e)) => return Err(e.clone()),
            None => return Err("Open a project to export its Activities table.".into()),
        };
        let headers: Vec<String> = report
.layout
.columns
.iter()
.map(|c| report.layout.table.titles.get(c).cloned().unwrap_or_else(|| c.label().to_owned()))
.chain(report.custom_column_labels.iter().cloned())
.collect();
        let by_id: std::collections::BTreeMap<&str, &sam_commands::ActivityReportRow> =
            report.rows.iter().map(|r| (r.activity_id.as_str(), r)).collect();
        let mut rows = Vec::new();
        for item in &self.activity_rows.items {
            if item.group {
                rows.push(vec![item.name.clone()]);
                continue;
            }
            let Some(row) = by_id.get(item.id.as_str()) else { continue };
            // The table as shown (fmtsweep): dates in the Dates format, durations and floats in the Duration Format
            // (the activity's calendar sizing a day when Admin Preferences say so), labor units in the Units Format.
            let span = self.activity_rows.calendar_spans.get(item.id.as_str()).copied();
            let cells = row.cells.iter().zip(&report.layout.columns).map(|(cell, column)| {
                let value = cell.value.clone().unwrap_or_default();
                if value.is_empty() {
                    return value;
                }
                match column.kind() {
                    sam_domain::layouts::ColumnKind::Date => {
                        crate::gantt::display_date(&value, cell.basis == sam_commands::ReportCellBasis::Actual)
                    }
                    sam_domain::layouts::ColumnKind::Hours => crate::rate_display::hours_text(&value, span),
                    sam_domain::layouts::ColumnKind::ExactHours => crate::rate_display::units(&value),
                    _ => value,
                }
            });
            rows.push(cells.chain(row.custom_cells.iter().enumerate().map(|(i, c)| {
                crate::gantt::custom_text(c.value.as_deref(), report.layout.custom_columns.get(i), &self.activity_rows.cost_fields)
            })).collect());
        }
        Ok((headers, rows))
    }

    /// Export to Excel: the Windows Save dialog, then the table as shown to a new.xlsx file. SAM never
    /// replaces an existing file.
    fn export_table_to_excel(&mut self) {
        let (headers, rows) = match self.table_for_excel() {
            Ok(table) => table,
            Err(e) => {
                self.report(Err(e));
                return;
            }
        };
        let name = self.session.as_ref().map_or_else(|| "Activities.xlsx".to_owned(), |s| format!("{}.xlsx", s.document().input.project.id));
        let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Save, "Export to Excel", &name) else { return };
        let path = if path.to_lowercase().ends_with(".xlsx") { path } else { format!("{path}.xlsx") };
        let result = sam_exchange::xlsx_table::workbook("Activities", &headers, &rows)
.and_then(|bytes| crate::files::write_new(std::path::Path::new(&path), &bytes).map_err(|e| e.to_string()))
.map(|()| format!("Exported {} rows to {path}", rows.len()));
        self.report(result);
    }

    /// View > Attachments > Curtain > Show All or Hide All (U2 part 2): every curtain attachment of the visible layout,
    /// as a layout preview (nothing is saved until the layout is saved through its own review, as for the spotlight).
    fn show_all_curtains(&mut self, shown: bool) {
        if self.session.is_none() {
            self.report(Err("Open a project: curtains belong to its Activities layout.".into()));
            return;
        }
        let mut layout = self.visible_layout();
        if layout.gantt.curtains.is_empty() {
            self.report(Err("This layout has no curtain attachments; add one with Add Curtain.".into()));
            return;
        }
        let count = layout.gantt.curtains.len();
        set_curtains_shown(&mut layout.gantt, shown);
        self.layout_preview = Some(layout);
        self.refresh_layout();
        self.report(Ok(match (shown, count) {
            (true, 1) => "Showing 1 curtain in the Gantt chart.".to_owned(),
            (true, _) => format!("Showing {count} curtains in the Gantt chart."),
            (false, 1) => "Hiding 1 curtain in the Gantt chart.".to_owned(),
            (false, _) => format!("Hiding {count} curtains in the Gantt chart."),
        }));
    }

    fn open_bottom_usage(&mut self, cmd: Cmd) {
        use crate::featviews::BottomPane as B;
        return self.show_bottom_pane_choice(match cmd {
            Cmd::UsageProfile(true) => B::ActivityProfile,
            Cmd::UsageProfile(false) => B::ResourceProfile,
            _ => B::ResourceUsage,
        });
        #[allow(unreachable_code)]
        let Some(s) = &self.session else {
            self.report(Err("Open a project to see its usage.".into()));
            return;
        };
        match cmd {
            Cmd::UsageProfile(true) => {
                let id = self.selected.clone();
                if id.is_empty() {
                    self.report(Err("Select an activity for its usage profile.".into()));
                } else {
                    self.open_activity_usage_profile(&id);
                }
            }
            Cmd::UsageProfile(false) => {
                let directory = sam_commands::resource_copy::view_directory(s.document());
                let id = if directory.iter().any(|r| r.id == self.selected_resource) {
                    Some(self.selected_resource.clone())
                } else {
                    directory.first().map(|r| r.id.clone())
                };
                match id {
                    Some(id) => self.open_usage_profile(&id),
                    None => self.report(Err("The project has no resources.".into())),
                }
            }
            _ => self.open_usage_grid(),
        }
    }

    /// The Projects window's View > Filter By and Group and Sort by choices, applied to the listed projects.
    pub(crate) fn apply_projects_view_choices(&mut self) -> Result<(), String> {
        self.projects_total = self.projects.items.iter().filter(|r| !r.group).count();
        if self.projects_filter != 0 {
            match self.projects_filter_members()? {
                Some(keep) => self.projects.items.retain(|r| r.group || keep.contains(&r.id)),
                // No local workspace (a shared session): the list is not filtered and the choice goes back to All.
                None => self.projects_filter = 0,
            }
        }
        if self.projects_flat {
            flatten_projects(&mut self.projects.items);
        }
        Ok(())
    }

    /// The projects the chosen filter keeps, or None when it needs a local workspace and there is none.
    fn projects_filter_members(&self) -> Result<Option<BTreeSet<String>>, String> {
        if self.projects_filter == 1 {
            return Ok(Some(self.open_group_ids().into_iter().collect()));
        }
        let Some(store) = self.store.as_ref() else { return Ok(None) };
        if self.projects_filter == 2 {
            return Ok(Some(self
.projects
.items
.iter()
.filter(|r| !r.group)
.filter(|r| {
                    store.project_lock(&r.id).ok().flatten().is_some_and(|l| l.kind == sam_storage::locks::LockKind::CheckedOut)
                })
.map(|r| r.id.clone())
.collect()));
        }
        Ok(Some(
            store
.portfolio_facts()?
.into_iter()
.filter(|f| status_passes(self.projects_filter, f.status))
.map(|f| f.id)
.collect(),
))
    }

    /// Customize Details: one switch per details tab of the window; OK keeps the choice for this session.
    pub(crate) fn customize_details_body(&mut self, ui: &mut egui::Ui, pane: Pane, shown: &mut [bool]) -> bool {
        crate::theme::heading(ui, format!("Customize {} Details", window_name(pane)));
        ui.label(tr("The details tabs this window shows. Kept until the window closes."));
        for (tab, on) in menus::detail_tabs(pane).iter().zip(shown.iter_mut()) {
            ui.checkbox(on, word(tab.caption));
        }
        let any = shown.iter().any(|s| *s);
        if !any {
            ui.colored_label(CRITICAL, tr("Keep at least one tab shown."));
        }
        let (ok, cancel) = crate::dialogs::footer_enabled(ui, "OK", any);
        if ok {
            let shared = self.lan.active();
            if let Err(e) = set_shown_tabs(&mut self.hidden_detail_tabs, pane, shown, shared) {
                self.report(Err(e));
                return false;
            }
            let tabs = menus::detail_tabs(pane);
            if tabs.get(self.detail).is_some_and(|t| !self.detail_tab_shown(pane, t.caption)) {
                self.detail = tabs.iter().position(|t| self.detail_tab_shown(pane, t.caption)).unwrap_or(0);
            }
        }
        ok || cancel
    }

    /// Whether Customize Details leaves this tab shown.
    pub(crate) fn detail_tab_shown(&self, pane: Pane, caption: &str) -> bool {
        !self.hidden_detail_tabs.contains(&tab_key(pane, caption, self.lan.active()))
    }

    /// Toolbar buttons as items of a menu; the one that was pressed.
    fn tool_items<'t>(&self, ui: &mut egui::Ui, tools: impl Iterator<Item = &'t menus::Tool>) -> Option<Cmd> {
        let mut run = None;
        for t in tools.filter(|t| crate::menus::shown(t.cmd)) {
            let enabled = self.command_available(t.cmd) && self.enabled(t.when);
            let reason = if enabled { String::new() } else { self.disabled_why(t.cmd, t.when) };
            if ui.add_enabled(enabled, crate::kit::cmd(t.caption())).on_disabled_hover_text(told(reason)).clicked() {
                run = Some(t.cmd);
            }
        }
        run
    }
    /// The bars that found no place in the one row of a low browser window: one chevron, their buttons in its menu, a rule between bars.
    pub(crate) fn folded_toolbars(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, bars: &[&Bar]) {
        if bars.is_empty() { return; }
        ui.add_space(crate::layout::SP_XS);
        crate::kit::rule(ui);
        ui.add_space(crate::layout::SP_XS);
        let menu = ui.menu_button(crate::theme::chevrons_atom(crate::theme::SECONDARY), |ui| {
            let mut run = None;
            for (i, bar) in bars.iter().enumerate() {
                if i > 0 { crate::kit::rule(ui); }
                // A button that opens a menu of its own keeps it, one level down.
                for t in bar.tools.iter().filter(|t| crate::menus::shown(t.cmd)) {
                    match t.menu {
                        Some(entries) => { ui.add_enabled_ui(self.command_available(t.cmd) && self.enabled(t.when), |ui| ui.menu_button(tr(t.caption()), |ui| self.menu_entries(ui, ctx, entries))); }
                        None => run = self.tool_items(ui, std::iter::once(t)).or(run),
                    }
                }
            }
            if let Some(cmd) = run {
                ui.close();
                self.run(cmd, ctx);
            }
        });
        menu.response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, told(menus::MORE_BUTTONS)));
    }
    /// The standard More Buttons chevron at the end of a bar: the bar's buttons the standard behaviour keeps hidden, then hide this bar or reset.
    pub(crate) fn more_buttons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, bar: &Bar) {
        // The chevron shows only when the group really hides buttons (r14 mainwin); Hide Toolbar and Reset All Toolbars
        // stay in View > Toolbars and the menu bar's own chevron.
        if bar.tools.iter().all(|t| t.shown) {
            return;
        }
        // The chevron is drawn (theme::chevrons_atom), never a text glyph.
        let menu = ui.menu_button(crate::theme::chevrons_atom(crate::theme::SECONDARY), |ui| {
            let mut run = self.tool_items(ui, bar.tools.iter().filter(|t| !t.shown));
            if bar.tools.iter().any(|t| !t.shown) {
                crate::kit::rule(ui);
            }
            if let Some(i) = TOOLBAR_NAMES.iter().position(|n| *n == bar.name)
                && ui.button(trs(format!("Hide the {} Toolbar", bar.name))).clicked()
            {
                run = Some(Cmd::ToggleToolbar(i as u8));
            }
            if ui.add(crate::kit::cmd("Reset All Toolbars")).clicked() {
                run = Some(Cmd::ResetToolbars);
            }
            if let Some(cmd) = run {
                ui.close();
                self.run(cmd, ctx);
            }
        });
        menu.response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, told(menus::MORE_BUTTONS)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_projects_keep_four_most_recent_first() {
        let mut list = Vec::new();
        for id in ["A", "B", "C", "D", "B", "E"] {
            remember_recent(&mut list, id);
        }
        assert_eq!(list, ["E", "B", "D", "C"]);
    }

    #[test]
    fn link_activities_chains_the_selection_finish_to_start() {
        let ids: Vec<String> = ["A1", "A2", "A3"].iter().map(|s| s.to_string()).collect();
        let links = links_in_order(&ids);
        assert_eq!(links.len(), 2);
        assert_eq!((links[0].predecessor.as_str(), links[0].successor.as_str()), ("A1", "A2"));
        assert_eq!((links[1].predecessor.as_str(), links[1].successor.as_str()), ("A2", "A3"));
        assert!(links.iter().all(|l| l.relationship_type == "FS" && l.lag_hours == 0));
        assert!(links_in_order(&ids[..1]).is_empty());
    }

    #[test]
    fn status_filters_follow_compat_names() {
        assert!(status_passes(3, ProjectStatus::Active) && !status_passes(3, ProjectStatus::Planned));
        assert!(status_passes(4, ProjectStatus::Inactive));
        assert!(status_passes(5, ProjectStatus::Planned));
        assert!(status_passes(6, ProjectStatus::WhatIf) && !status_passes(6, ProjectStatus::Active));
        assert!(status_passes(7, ProjectStatus::Active) && !status_passes(7, ProjectStatus::WhatIf));
    }

    #[test]
    fn show_all_and_hide_all_change_every_curtain_and_nothing_else() {
        let mut gantt = sam_domain::layouts::GanttSettings::default();
        gantt.curtains = vec![
            sam_domain::layouts::VisualizerCurtain { visible: true, ..Default::default() },
            sam_domain::layouts::VisualizerCurtain { visible: false, ..Default::default() },
        ];
        let before = gantt.clone();
        assert_eq!(set_curtains_shown(&mut gantt, false), 1);
        assert!(gantt.curtains.iter().all(|c| !c.visible));
        assert_eq!(set_curtains_shown(&mut gantt, true), 2);
        assert!(gantt.curtains.iter().all(|c| c.visible));
        assert_eq!(gantt.curtains.iter().map(|c| (&c.dates, &c.color)).collect::<Vec<_>>(),
            before.curtains.iter().map(|c| (&c.dates, &c.color)).collect::<Vec<_>>(), "dates and colours stay");
    }

    #[test]
    fn spotlight_runs_a_week_from_the_data_date() {
        let band = spotlight_band("2099-03-02 08:00").unwrap();
        assert_eq!(band.from, "2099-03-02");
        assert_eq!(band.to.as_deref(), Some("2099-03-09"));
        assert!(spotlight_band("not a date").is_err());
    }

    #[test]
    fn customize_details_never_hides_every_tab() {
        let mut hidden = BTreeSet::new();
        let n = menus::detail_tabs(Pane::Projects).len();
        let mut shown = vec![true; n];
        shown[1] = false;
        set_shown_tabs(&mut hidden, Pane::Projects, &shown, false).unwrap();
        assert_eq!(hidden.len(), 1);
        assert!(hidden.contains(&detail_key(Pane::Projects, menus::detail_tabs(Pane::Projects)[1].caption)));
        assert!(set_shown_tabs(&mut hidden, Pane::Projects, &vec![false; n], false).is_err());
        assert_eq!(hidden.len(), 1, "a refused choice changes nothing");
        set_shown_tabs(&mut hidden, Pane::Projects, &vec![true; n], false).unwrap();
        assert!(hidden.is_empty());
    }

    #[test]
    fn a_shared_project_shows_its_discussion_until_somebody_hides_it() {
        let mut hidden = compat_hidden_detail_tabs();
        assert!(hidden.contains(&tab_key(Pane::Activities, "Discussion", false)));
        assert!(!hidden.contains(&tab_key(Pane::Activities, "Discussion", true)));
        assert!(hidden.contains(&tab_key(Pane::Activities, "User Defined Fields", true)));
        let shown: Vec<bool> = menus::detail_tabs(Pane::Activities).iter().map(|tab| tab.caption != "Discussion").collect();
        set_shown_tabs(&mut hidden, Pane::Activities, &shown, true).unwrap();
        assert!(hidden.contains(&tab_key(Pane::Activities, "Discussion", true)));
    }

    #[test]
    fn list_grouping_drops_eps_bands_under_the_first_row() {
        let row = |id: &str, group: bool, depth: usize| Row {
            estimates: Default::default(),
            id: id.into(),
            name: id.into(),
            duration: String::new(),
            start: String::new(),
            finish: String::new(),
            group,
            depth,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: crate::gantt::FloatValue::Hidden,
        };
        let mut rows = vec![row("SAM", true, 0), row("EPS1", true, 1), row("P1", false, 2), row("P2", false, 1)];
        flatten_projects(&mut rows);
        assert_eq!(rows.iter().map(|r| (r.id.as_str(), r.depth)).collect::<Vec<_>>(), [("SAM", 0), ("P1", 1), ("P2", 1)]);
    }
}

/// Why Resource Shifts will not open for `resource` of the open project, in the dialog's own words.
fn s_error(session: &Option<sam_commands::Session>, resource: Option<&str>) -> Option<String> {
    let (s, id) = (session.as_ref()?, resource?);
    crate::resource_shifts_ui::Draft::new(s.document(), id).err()
}
