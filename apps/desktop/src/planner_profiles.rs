use crate::lang::{told, tr, trs, word};
use crate::{app::{Action, App}, planner_table, theme::CRITICAL};
use eframe::egui;
use sam_commands::lan::PreviewCommit;
use sam_domain::{
    layouts::{FilterOperator, MAX_FILTERS, MAX_GROUP_LEVELS},
    planner_profiles::{Change, Column, Layout, Listing, MAX_SORT_KEYS, Preview, ProjectFilter, PROJECT_FILTER_FIELDS, Request, Scope, Selection, SortKey, View},
};
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::{collections::BTreeMap, path::PathBuf, sync::mpsc};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Target { Local(PathBuf), Shared(String) }

#[derive(Debug)]
enum Reply { Read(Listing, Option<Vec<planner_table::Row>>), Review(Request, Preview), Saved(Listing) }

#[derive(Debug, Default)]
pub(crate) struct Profiles {
    target: Option<Target>,
    pub listing: Option<Listing>,
    pub shared_projects: Option<Vec<planner_table::Row>>,
    active: BTreeMap<View, Option<Selection>>,
    pub error: Option<String>,
    work: Option<mpsc::Receiver<Result<Reply, String>>>,
    review: Option<(Request, Preview)>,
}

impl Profiles {
    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Result<Reply, String> + Send + 'static) {
        match crate::jobs::spawn("sam-planner-profiles", ctx, work) {
            Ok(receiver) => {
                self.work = Some(receiver);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("Could not start the request: {error}")),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, ctx: &egui::Context, work: impl std::future::Future<Output = Result<Reply, String>> + 'static) {
        match crate::jobs::spawn("sam-planner-profiles", ctx, work) {
            Ok(receiver) => {
                self.work = Some(receiver);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("Could not start the request: {error}")),
        }
    }

    pub fn busy(&self) -> bool { self.work.is_some() }

    fn refresh(&mut self, ctx: &egui::Context) {
        self.shared_projects = None;
        if let Some(target) = self.target.clone() {
            self.start(ctx, crate::jobs::job!(move { match target {
                Target::Local(path) => Ok(Reply::Read(Workspace::open_read_only(&path)?.planner_profiles()?, None)),
                Target::Shared(origin) => {
                    let client = Client::from_env(&origin)?;
                    let listing = crate::jobs::wait!(client.planner_profiles()).map_err(|e| e.to_string())?;
                    let projects = crate::jobs::wait!(client.project_catalog()).map(planner_table::catalog_rows).map_err(|e| e.to_string())?;
                    Ok(Reply::Read(listing, Some(projects)))
                }
            } }));
        }
    }

    pub(crate) fn refresh_if_idle(&mut self, ctx: &egui::Context) {
        if !self.busy() && self.review.is_none() { self.refresh(ctx); }
    }

    fn poll(&mut self, target: Target, ctx: &egui::Context) {
        if self.target.as_ref() != Some(&target) {
            *self = Self { target: Some(target), ..Default::default() };
            self.refresh(ctx);
        }
        if let Some(receiver) = &self.work {
            let reply = match receiver.try_recv() {
                Ok(reply) => reply,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err("The layout or specification request did not return.".into()),
            };
            self.work = None;
            match reply {
                Ok(Reply::Read(listing, projects)) => {
                    self.listing = Some(listing);
                    self.shared_projects = projects;
                }
                Ok(Reply::Saved(listing)) => self.listing = Some(listing),
                Ok(Reply::Review(request, preview)) => self.review = Some((request, preview)),
                Err(error) => self.error = Some(error),
            }
        }
    }

    fn chosen<'a>(&'a self, listing: &'a Listing, view: View) -> Option<&'a Selection> {
        match self.active.get(&view) {
            Some(selection) => selection.as_ref(),
            None => listing.personal.defaults.get(&view),
        }.filter(|selection| listing.layout(view, selection).is_some())
    }

    pub fn shown(&self, view: View) -> Option<(&Selection, &Layout)> {
        let listing = self.listing.as_ref()?;
        let selection = self.chosen(listing, view)?;
        Some((selection, listing.layout(view, selection)?))
    }

    pub fn preview(&mut self, ctx: &egui::Context, scope: Scope, change: Change) {
        let Some(listing) = &self.listing else { return; };
        let request = Request { scope, expected_revision: listing.book(scope).revision, change };
        self.review = None;
        if let Some(target) = self.target.clone() {
            self.start(ctx, crate::jobs::job!(move {
                let checked = match target {
                    Target::Local(path) => Workspace::open_read_only(&path)?.preview_planner_profiles(&request)?,
                    Target::Shared(origin) => crate::jobs::wait!(Client::from_env(&origin)?.preview_planner_profiles(&request)).map_err(|e| e.to_string())?,
                };
                Ok(Reply::Review(request, checked))
            }));
        }
    }

    pub fn review_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        if self.busy() {
            ui.spinner();
            return true;
        }
        if let Some(message) = &self.error {
            ui.colored_label(CRITICAL, told(message));
        }
        if self.review.is_none() { return false; }
        let mut commit = false;
        let mut cancel = false;
        if let Some((_, preview)) = &self.review {
            crate::theme::strong(ui, trs(format!("Review · {}", preview.scope.label())));
            for line in &preview.lines { ui.label(told(line)); }
            crate::kit::row(ui, |ui| {
                commit = ui.add(crate::kit::cmd("Commit")).clicked();
                cancel = ui.add(crate::kit::cmd("Cancel Preview")).clicked();
            });
        }
        if commit && let Some((request, preview)) = self.review.take() {
            if let Some(target) = self.target.clone() {
                self.start(ctx, crate::jobs::job!(move {
                    let approval = PreviewCommit { request, preview_sha256: preview.preview_sha256 };
                    let saved = match target {
                        Target::Local(path) => {
                            let mut workspace = Workspace::open(&path)?;
                            workspace.commit_planner_profiles(&approval.request, &approval.preview_sha256)?;
                            workspace.planner_profiles()?
                        }
                        Target::Shared(origin) => {
                            let client = Client::from_env(&origin)?;
                            crate::jobs::wait!(client.commit_planner_profiles(&approval)).map_err(|e| e.to_string())?;
                            crate::jobs::wait!(client.planner_profiles()).map_err(|e| e.to_string())?
                        }
                    };
                    Ok(Reply::Saved(saved))
                }));
            }
        }
        if cancel { self.review = None; }
        true
    }

    pub fn discard_review(&mut self) { self.review = None; }
}

impl App {
    pub(crate) fn poll_planner_profiles(&mut self, ctx: &egui::Context) {
        let origin = self.lan.target().0;
        let target = if origin.is_empty() { Target::Local(self.workspace_path.clone()) } else { Target::Shared(origin) };
        self.planner_profiles.poll(target, ctx);
    }

    pub(crate) fn planner_view(&self) -> Option<View> {
        match self.view {
            crate::app::View::Projects => Some(View::Projects),
            crate::app::View::Wbs => Some(View::Wbs),
            _ => None,
        }
    }

    pub(crate) fn show_planner_table(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        let Some(view) = self.planner_view() else { return false; };
        // The Projects window with no saved layout is the standard default Projects layout through this same table, the layout
        // its print uses too.
        let default_layout;
        let layout = match self.planner_profiles.shown(view) {
            Some((_, layout)) => layout,
            None if view == View::Projects => {
                default_layout = sam_domain::planner_profiles::Layout::window_default(view);
                &default_layout
            }
            None => return false,
        };
        let (rows, _) = planner_table::rows(self, view);
        let shown_layout;
        let layout = if view == View::Projects { shown_layout = self.projects_layout_shown(layout); &shown_layout } else { layout };
        let rows = planner_table::arrange(rows, layout);
        let selected = if view == View::Projects { &self.selected_project } else { &self.selected_wbs };
        let table = if view == View::Projects { crate::cell_edit::Table::Projects } else { crate::cell_edit::Table::Wbs };
        // off): the Projects chart as the table's last column, its rows lining up with the table's.
        let projects_chart = (view == View::Projects).then(|| self.projects_chart());
        let chart = projects_chart.as_ref()
.and_then(|chart| planner_table::ChartColumn::of(&self.projects, chart, chart_width_for(ui, view)));
        ctx.data_mut(|d| d.insert_temp(planner_table::details_visible_id(), self.details_visible));
        // The Projects window's own Table, Font and Row: its Group Rows and Show Icons.
        if view == View::Projects {
            let look = crate::table_style::saved(ctx, &self.workspace_path, crate::table_style::PROJECTS).unwrap_or_else(crate::table_style::projects_default);
            ctx.data_mut(|d| d.insert_temp(crate::table_style::planner_projects_look_id(), look));
        }
        // Ctrl / Shift click and Select All: the rows selected beside the current one (the standard behaviour selects several projects).
        if view == View::Projects {
            let rows_selected = if self.selected_projects.contains(&self.selected_project) { self.selected_projects.clone() } else { Default::default() };
            ctx.data_mut(|d| d.insert_temp(planner_table::selected_rows_id(), rows_selected));
        }
        let chosen = planner_table::show_with_chart(ui, &rows, layout, selected, view, Some((self.cells.get_mut(table), table)), chart.as_ref());
        // The row's own action first, then its cells (a double-click on a project opens it, as before).
        if let Some((id, open)) = chosen {
            if view == View::Projects {
                let modifiers = ctx.input(|i| i.modifiers);
                let order: Vec<&str> = self.projects.items.iter().filter(|r| !r.group).map(|r| r.id.as_str()).collect();
                let mut set = if self.selected_projects.contains(&self.selected_project) { self.selected_projects.clone() } else { std::iter::once(self.selected_project.clone()).collect() };
                if open {
                    set = std::iter::once(id.clone()).collect();
                } else if modifiers.shift {
                    if let (Some(a), Some(b)) = (order.iter().position(|v| *v == self.project_anchor), order.iter().position(|v| *v == id)) {
                        if !modifiers.command { set.clear(); }
                        set.extend(order[a.min(b)..=a.max(b)].iter().map(|v| (*v).to_owned()));
                    } else {
                        set = std::iter::once(id.clone()).collect();
                        self.project_anchor.clone_from(&id);
                    }
                } else if modifiers.command {
                    if !set.remove(&id) { set.insert(id.clone()); }
                    self.project_anchor.clone_from(&id);
                } else {
                    set = std::iter::once(id.clone()).collect();
                    self.project_anchor.clone_from(&id);
                }
                self.selected_project = if set.contains(&id) { id.clone() } else { set.iter().next().cloned().unwrap_or_default() };
                self.selected_projects = set;
                if open {
                    let (origin, _) = self.lan.target();
                    let action = if origin.is_empty() { Action::Open(id) } else { Action::OpenShared { origin, id } };
                    self.request(action, ctx);
                }
            } else {
                self.selected_wbs = id;
            }
        }
        // A right-click menu's command, after the secondary click selected its row.
        if let Some(cmd) = ctx.data_mut(|d| { let c = d.get_temp::<crate::menus::Cmd>(planner_table::context_cmd_id()); d.remove::<crate::menus::Cmd>(planner_table::context_cmd_id()); c }) {
            self.run(cmd, ctx);
        }
        self.run_cells(ctx, table);
        true
    }
}

#[derive(Debug)]
pub(crate) struct Panel {
    view: View,
    layout: Layout,
    selection: Option<Selection>,
    scope: Scope,
    name: String,
    path: String,
    assignments: bool,
    /// The Resource Assignments window's detail tab (assignment_window.rs).
    detail: crate::assignment_window::Tab,
    filter_name: String,
    /// What the last layout read could not show.
    notes: Vec<String>,
    /// The built-in layout chosen in "Layouts".
    builtin: Option<String>,
}

/// Every column the view offers, and in the Projects window one per project code type of the listed projects.
fn choices(view: View, codes: &[Column]) -> Vec<Column> {
    view.columns().iter().copied().chain(codes.iter().copied().filter(|_| view == View::Projects)).collect()
}

fn field(ui: &mut egui::Ui, view: View, codes: &[Column], label: &str, value: &mut Option<Column>) {
    egui::ComboBox::from_label(told(label)).selected_text(value.map_or("None", Column::label)).show_ui(ui, |ui| {
        ui.selectable_value(value, None, tr("None"));
        for column in choices(view, codes).into_iter().filter(|&column| column != Column::ProjectCount) {
            ui.selectable_value(value, Some(column), told(column.label()));
        }
    });
}

pub(crate) fn scope_picker(ui: &mut egui::Ui, scope: &mut Scope) {
    egui::ComboBox::from_label(tr("Available To")).selected_text(told(scope.label())).show_ui(ui, |ui| {
        for candidate in [Scope::CurrentUser, Scope::Everyone] { ui.selectable_value(scope, candidate, told(candidate.label())); }
    });
}

impl Panel {
    /// The layouts only, for the Resource Assignments window's "Layout:" button: the window shows the table itself
    /// (screenblk3, docked_views.rs).
    pub(crate) fn without_table(mut self) -> Self {
        self.assignments = false;
        self
    }
    pub(crate) fn new(profiles: &Profiles, view: View) -> Self {
        let (selection, layout) = profiles.shown(view).map_or_else(
            || (None, Layout::standard(view)),
            |(selection, layout)| (Some(selection.clone()), layout.clone()),
);
        let name = selection.as_ref().map_or_else(String::new, |s| s.name.clone());
        let scope = selection.as_ref().map_or(Scope::CurrentUser, |s| s.scope);
        Self {
            view, layout, selection, scope, name, path: String::new(), assignments: view == View::Assignments, detail: Default::default(),
            filter_name: String::new(), notes: Vec::new(), builtin: None,
        }
    }

    /// The Projects window's chart as View > Bars or Time Scale applied it: a layout saved from here keeps
    /// it. Other windows have no chart of their own here.
    pub(crate) fn with_chart(mut self, chart: Option<sam_domain::projects_chart::ProjectsChart>) -> Self {
        if self.view == View::Projects && let Some(chart) = chart {
            self.layout.chart = (!chart.is_default()).then_some(chart);
        }
        self
    }

    fn edit_project_filters(&mut self, ui: &mut egui::Ui) {
        let active = &mut self.layout.active_project_filter;
        let filters = &mut self.layout.project_filters;
        egui::ComboBox::from_label(tr("Projects Filter"))
.selected_text(active.as_deref().unwrap_or("None"))
.show_ui(ui, |ui| {
                ui.selectable_value(active, None, tr("None"));
                for name in filters.keys() { ui.selectable_value(active, Some(name.clone()), word(name)); }
            });
        crate::dialogs::text_field(ui, "New Filter Name", &mut self.filter_name);
        let name = self.filter_name.trim();
        let can_add = !name.is_empty() && !filters.contains_key(name) && filters.len() < MAX_FILTERS;
        if ui.add_enabled(can_add, crate::kit::cmd("Add Filter")).clicked() {
            filters.insert(name.to_owned(), ProjectFilter {
                field: Column::AddedBy, operator: FilterOperator::Equals, value: String::new(), high_value: String::new(),
            });
            *active = Some(name.to_owned());
            self.filter_name.clear();
        }
        let Some(name) = active.clone() else { return; };
        let Some(filter) = filters.get_mut(&name) else { return; };
        let previous_field = filter.field;
        egui::ComboBox::from_label(tr("Filter Field")).selected_text(told(filter.field.label())).show_ui(ui, |ui| {
            for column in PROJECT_FILTER_FIELDS { ui.selectable_value(&mut filter.field, column, told(column.label())); }
        });
        let offered = ProjectFilter::operators(filter.field);
        if filter.field != previous_field {
            filter.value.clear();
            filter.high_value.clear();
        }
        if !offered.contains(&filter.operator) { filter.operator = FilterOperator::Equals; }
        egui::ComboBox::from_label(tr("Filter Operator")).selected_text(told(filter.operator.label())).show_ui(ui, |ui| {
            for op in offered { ui.selectable_value(&mut filter.operator, op, told(op.label())); }
        });
        if filter.operator.takes_value() {
            if filter.field == Column::DateAdded {
                crate::kit::row(ui, |ui| { crate::dialogs::date_field(ui, "Date (YYYY-MM-DD)", &mut filter.value, crate::date_picker::Kind::Date); });
            } else {
                crate::dialogs::text_field(ui, "Value", &mut filter.value);
            }
        } else { filter.value.clear(); }
        if filter.operator.takes_high_value() {
            if filter.field == Column::DateAdded {
                crate::kit::row(ui, |ui| { crate::dialogs::date_field(ui, "Through (YYYY-MM-DD)", &mut filter.high_value, crate::date_picker::Kind::Date); });
            } else {
                crate::dialogs::text_field(ui, "Through (YYYY-MM-DD)", &mut filter.high_value);
            }
        } else { filter.high_value.clear(); }
        if ui.add(crate::kit::cmd("Remove Filter")).clicked() {
            filters.remove(&name);
            *active = None;
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        let view = self.view;
        let codes: Vec<Column> = app.planner_code_types.iter().map(|name| Column::Code(sam_domain::planner_profiles::CodeName::new(name))).collect();
        crate::theme::heading(ui, if self.assignments { view.label().to_owned() } else { format!("{} Layouts", view.label()) });
        let profiles = &mut app.planner_profiles;
        if profiles.review_controls(ui, ctx) { return false; }
        if ui.add(crate::kit::cmd("Reload Layouts")).clicked() { profiles.refresh(ctx); }
        if self.assignments {
            // The standard Resource Assignments window bar: "Layout: <name>" opens a saved layout, "Display" the totals.
            let shown = self.selection.as_ref().map_or("Standard".to_owned(), |s| s.name.clone());
            crate::kit::row(ui, |ui| {
                ui.menu_button(trs(format!("Layout: {shown}")), |ui| {
                    if ui.selectable_label(self.selection.is_none(), tr("Standard")).clicked() {
                        self.selection = None;
                        self.layout = Layout::standard(view);
                        profiles.active.insert(view, None);
                        ui.close();
                    }
                    if let Some(listing) = &profiles.listing {
                        for scope in [Scope::CurrentUser, Scope::Everyone] {
                            for name in listing.book(scope).layouts.get(&view).into_iter().flat_map(|book| book.keys()) {
                                let selection = Selection { scope, name: name.clone() };
                                if ui.selectable_label(self.selection.as_ref() == Some(&selection), format!("{name} · {}", scope.label())).clicked() {
                                    if let Some(layout) = listing.layout(view, &selection) { self.layout = layout.clone(); }
                                    profiles.active.insert(view, Some(selection.clone()));
                                    self.scope = scope;
                                    self.name.clone_from(name);
                                    self.selection = Some(selection);
                                    ui.close();
                                }
                            }
                        }
                    }
                });
                ui.menu_button(tr("Display"), |ui| {
                    ui.checkbox(&mut self.layout.group_totals, tr("Group Totals"));
                    ui.checkbox(&mut self.layout.grand_totals, tr("Grand Total"));
                });
            });
        }
        if let Some(listing) = &profiles.listing {
            egui::ComboBox::from_label(tr("Open Layout"))
.selected_text(self.selection.as_ref().map_or("Standard".into(), |s| format!("{} · {}", s.name, s.scope.label())))
.show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.selection, None, tr("Standard"));
                    for scope in [Scope::CurrentUser, Scope::Everyone] {
                        for name in listing.book(scope).layouts.get(&view).into_iter().flat_map(|book| book.keys()) {
                            let selection = Selection { scope, name: name.clone() };
                            if ui.selectable_value(&mut self.selection, Some(selection), format!("{name} · {}", scope.label())).clicked() {
                                self.scope = scope;
                                self.name.clone_from(name);
                                if let Some(layout) = self.selection.as_ref().and_then(|s| listing.layout(view, s)) { self.layout = layout.clone(); }
                            }
                        }
                    }
                });
            if ui.add(crate::kit::cmd("Open Selected Layout")).clicked() {
                profiles.active.insert(view, self.selection.clone());
                app.projects_group_by = None;
                app.projects_columns = None;
                app.projects_columns_set = None;
                if self.selection.is_none() { self.layout = Layout::standard(view); }
                if !self.assignments { return true; }
            }
        }
        if self.assignments {
            // In-cell editing (cell_edit.rs): Planned, Remaining and Actual Units edit in the table, as in the standard
            // Resource Assignments window. The window's keys go to its table while it is open.
            let table = crate::cell_edit::Table::Assignments;
            app.cell_keys(ctx, table);
            let (rows, unavailable) = planner_table::rows(app, view);
            if unavailable > 0 { ui.label(trs(format!("{unavailable} assignment record(s) from the source file cannot be shown."))); }
            let rows = planner_table::arrange(rows, &self.layout);
            // The standard Display pane beside the table: Remaining Units per period.
            let grid = planner_table::usage_grid(ui, app, &rows);
            let usage = grid.as_deref().map(|grid| planner_table::UsageColumn::of(grid, (ui.available_width() * 0.5).max(240.)));
            ui.allocate_ui(egui::vec2(ui.available_width(), 150.), |ui| {
                ui.set_max_height(150.);
                planner_table::show_with_usage(ui, &rows, &self.layout, "", view, Some((app.cells.get_mut(table), table)), usage.as_ref());
            });
            app.run_cells(ctx, table);
            crate::assignment_window::details(app, ui, &mut self.detail);
        }
        let mut change = None;
        let mut target = self.scope;
        let assignments_window = self.assignments;
        let mut editor = |ui: &mut egui::Ui| {
            ui.collapsing(tr("Columns"), |ui| {
                let mut movement = None;
                for (index, column) in self.layout.columns.iter().enumerate() {
                    crate::kit::row(ui, |ui| {
                        ui.label(told(column.label()));
                        if index > 0 && ui.small_button(tr("Up")).clicked() { movement = Some((index, Some(index - 1))); }
                        if self.layout.columns.len() > 1 && ui.small_button(tr("Remove")).clicked() { movement = Some((index, None)); }
                    });
                }
                if let Some((index, other)) = movement {
                    if let Some(other) = other { self.layout.columns.swap(index, other); } else { self.layout.columns.remove(index); }
                }
                for column in choices(view, &codes) {
                    if !self.layout.columns.contains(&column) && ui.button(trs(format!("Add {}", column.label()))).clicked() {
                        self.layout.columns.push(column);
                    }
                }
            });
            ui.collapsing(tr("Group and Sort"), |ui| {
                let layout = &mut self.layout;
                field(ui, view, &codes, "Group By", &mut layout.group);
                // Group levels in every window.
                if layout.group.is_none() { layout.group_then.clear(); }
                let mut remove = None;
                for (index, column) in layout.group_then.iter_mut().enumerate() {
                    let mut next = Some(*column);
                    field(ui, view, &codes, &format!("Then By {}", index + 1), &mut next);
                    if let Some(selected) = next { *column = selected; } else { remove = Some(index); }
                }
                if let Some(index) = remove { layout.group_then.remove(index); }
                if layout.group.is_some() && layout.group_then.len() + 1 < MAX_GROUP_LEVELS
                    && ui.add(crate::kit::cmd("Add Group Level")).clicked()
                    && let Some(column) = choices(view, &codes).into_iter()
.find(|&column| column != Column::ProjectCount && !layout.groups().any(|used| used == column))
                {
                    layout.group_then.push(column);
                }
                field(ui, view, &codes, "Sort By", &mut layout.sort);
                ui.checkbox(&mut layout.descending, tr("Descending"));
                if layout.sort.is_none() { layout.sort_then.clear(); }
                let mut remove = None;
                for (index, key) in layout.sort_then.iter_mut().enumerate() {
                    crate::kit::row(ui, |ui| {
                        let mut next = Some(key.column);
                        field(ui, view, &codes, &format!("Then Sort By {}", index + 1), &mut next);
                        if let Some(selected) = next { key.column = selected; } else { remove = Some(index); }
                        ui.checkbox(&mut key.descending, tr("Descending"));
                    });
                }
                if let Some(index) = remove { layout.sort_then.remove(index); }
                if layout.sort.is_some() && layout.sort_then.len() + 1 < MAX_SORT_KEYS
                    && ui.add(crate::kit::cmd("Add Sort Key")).clicked()
                    && let Some(column) = choices(view, &codes).into_iter()
.find(|&column| column != Column::ProjectCount && !layout.sort_keys().any(|used| used.column == column))
                {
                    layout.sort_then.push(SortKey { column, descending: false });
                }
                ui.checkbox(&mut self.layout.group_totals, tr("Show Group Totals"));
                ui.checkbox(&mut self.layout.grand_totals, tr("Show Grand Total"));
            });
            ui.collapsing(tr("Filter"), |ui| {
                field(ui, view, &codes, "Filter Column", &mut self.layout.filter_column);
                crate::dialogs::text_field(ui, "Contains", &mut self.layout.filter);
                if view == View::Projects { self.edit_project_filters(ui); }
            });
            ui.collapsing(tr("Page Setup"), |ui| crate::planner_print::page_setup(ui, &mut self.layout.page));
            scope_picker(ui, &mut self.scope);
            target = self.scope;
            crate::dialogs::text_field(ui, "Layout Name", &mut self.name);
            let name = self.name.trim().to_owned();
            crate::layout::button_strip(ui, |ui| {
                if crate::layout::strip_button(ui, "Preview Save As").clicked() {
                    change = Some(Change::SaveLayout { view, name: name.clone(), layout: self.layout.clone(), replace: false });
                }
                if let Some(selection) = &self.selection {
                    if crate::layout::strip_button(ui, "Preview Save Changes").clicked() {
                        target = selection.scope;
                        change = Some(Change::SaveLayout { view, name: selection.name.clone(), layout: self.layout.clone(), replace: true });
                    }
                    if crate::layout::strip_button(ui, "Preview Rename").clicked() {
                        target = selection.scope;
                        change = Some(Change::RenameLayout { view, from: selection.name.clone(), name: name.clone() });
                    }
                    if crate::layout::strip_button(ui, "Preview Delete").clicked() {
                        target = selection.scope;
                        change = Some(Change::DeleteLayout { view, name: selection.name.clone() });
                    }
                    if crate::layout::strip_button(ui, "Preview Copy to Scope").clicked() {
                        change = Some(Change::CopyLayout { view, from: selection.clone(), name: name.clone() });
                    }
                }
                if crate::layout::strip_button(ui, "Preview Set Startup Layout").clicked() {
                    target = Scope::CurrentUser;
                    change = Some(Change::SetDefault { view, selection: self.selection.clone() });
                }
                if crate::layout::strip_button(ui, "Preview Reset Startup Layout").clicked() {
                    target = Scope::CurrentUser;
                    change = Some(Change::SetDefault { view, selection: None });
                }
            });
            ui.collapsing(tr("Layouts"), |ui| {
                let offered: Vec<_> = sam_domain::compat_table_layout::builtin().into_iter().filter(|(v, ..)| *v == view).collect();
                egui::ComboBox::from_label(tr("Built-In Layout"))
.selected_text(self.builtin.clone().unwrap_or_else(|| "Choose".into()))
.show_ui(ui, |ui| {
                        for (_, name, ..) in &offered { ui.selectable_value(&mut self.builtin, Some(name.clone()), word(name)); }
                    });
                if ui.add_enabled(self.builtin.is_some(), crate::kit::cmd("Use Built-In Layout")).clicked()
                    && let Some((_, name, layout, notes)) = offered.iter().find(|(_, n, ..)| Some(n) == self.builtin.as_ref())
                {
                    self.layout = layout.clone();
                    self.name.clone_from(name);
                    self.selection = None;
                    self.notes.clone_from(notes);
                }
                ui.label(tr("The layout opens in this editor; Preview Save As keeps it in the chosen scope."));
            });
            if !self.notes.is_empty() {
                ui.collapsing(trs(format!("Not shown from the source layout ({})", self.notes.len())), |ui| {
                    for note in &self.notes { ui.label(told(note)); }
                });
            }
            crate::dialogs::text_field(ui, "Layout File (.json or .plf)", &mut self.path);
            ui.horizontal_wrapped(|ui| {
                if ui.add(crate::kit::cmd("Preview Import Source Layout")).clicked() {
                    let read = crate::planner_print::read_file(&self.path).and_then(|bytes| {
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        sam_domain::compat_table_layout::read(&text)
                    });
                    match read {
                        Ok((read_view, compat_name, layout, notes)) if read_view == view => {
                            let name = if self.name.trim().is_empty() { compat_name } else { self.name.trim().to_owned() };
                            self.notes = notes;
                            self.layout = layout.clone();
                            change = Some(Change::SaveLayout { view, name, layout, replace: false });
                        }
                        Ok((read_view, ..)) => app.planner_profiles.error = Some(format!(
                            "This source layout is for the {} window; open it there.", read_view.label())),
                        Err(e) => app.planner_profiles.error = Some(e),
                    }
                }
                if ui.add(crate::kit::cmd("Export Source Layout")).clicked() {
                    let name = if self.name.trim().is_empty() { view.label().to_owned() } else { self.name.trim().to_owned() };
                    let text = sam_domain::compat_table_layout::write(&name, view, &self.layout);
                    let result = crate::files::write_new(std::path::Path::new(&self.path), text.as_bytes()).map_err(|e| e.to_string());
                    app.report(result.map(|_| "Source layout file written (columns, groups and sorts the file format has fields for).".into()));
                }
            });
            if ui.add(crate::kit::cmd("Preview Import Layout")).clicked() {
                let imported = crate::planner_print::read_file(&self.path)
.and_then(|bytes| sam_domain::strict_json::parse::<Layout>(&bytes));
                match imported {
                    Ok(layout) => change = Some(Change::SaveLayout { view, name, layout, replace: false }),
                    Err(e) => app.planner_profiles.error = Some(e),
                }
            }
            if ui.add(crate::kit::cmd("Export Layout")).clicked() {
                let result = serde_json::to_vec_pretty(&self.layout).map_err(|e| e.to_string())
.and_then(|bytes| crate::files::write_new(std::path::Path::new(&self.path), &bytes));
                app.report(result.map(|_| "Layout file written.".into()));
            }
        };
        if assignments_window {
            ui.collapsing(tr("Layout Options"), |ui| { egui::ScrollArea::vertical().max_height(300.).show(ui, &mut editor); });
        } else {
            egui::ScrollArea::vertical().max_height(420.).show(ui, &mut editor);
        }
        if let Some(change) = change { app.planner_profiles.preview(ctx, target, change); }
        self.assignments && crate::planner_print::print_controls(app, ui, view, &self.layout.page, &self.layout)
            || crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked()
    }
}

/// The Projects chart's width: what the window has left beside the table's columns (the columns' width of the frame
/// before, a vertical bar's room kept), never under 240 points, so the rows' bands and the timescale reach the window's edge.
fn chart_width_for(ui: &egui::Ui, view: View) -> f32 {
    let columns = ui.ctx().data(|d| d.get_temp::<f32>(planner_table::columns_width_id(view)));
    match columns {
        Some(columns) => (ui.available_width() - columns - 22.).max(240.),
        None => (ui.available_width() * 0.45).max(240.),
    }
}
