//! Screen features the standard behaviour has that SAM lacked: View > Launch for the selected work product or document.
//! The standard behaviour (Menu bar help, View > Launch): "Enables you to open the selected work product or document's private or public
//! file and its associated application. This command is enabled when the selected document has a defined private or
//! public file location." Admin Preferences > Options > Document Security lists the file types that first show a
//! security warning.
use crate::lang::{told, tr, word};
use crate::app::App;
use crate::gantt::Rows;
use eframe::egui;
use sam_domain::activity_details::{self, Record};
use sam_domain::usage_grid::Timescale;
use std::collections::BTreeMap;

/// What View > Launch would open for the selected document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LaunchTarget {
    pub document: String,
    /// The private file when the project is not shared and one is set, else the public one, else the saved location.
    pub path: String,
}

/// The file View > Launch opens for `document_id`: private (local projects only), then public, then the saved location.
pub(crate) fn launch_path(records: &[Record], document_id: &str, shared: bool) -> Option<String> {
    records.iter().find_map(|r| match r {
        Record::Document { id, location, public_location, private_location, .. } if id == document_id => {
            let private = private_location.as_deref().filter(|p| !shared && !p.trim().is_empty());
            let public = public_location.as_deref().filter(|p| !p.trim().is_empty());
            let saved = Some(location.as_str()).filter(|p| !p.trim().is_empty());
            private.or(public).or(saved).map(|p| p.trim().to_owned())
        }
        _ => None,
    })
}

/// Whether the file's type is on Document Security's list (".exe,.bat" style, compared ignoring case).
pub(crate) fn needs_warning(path: &str, extensions: &str) -> bool {
    let lower = path.trim().to_lowercase();
    extensions.split(',').map(|e| e.trim().to_lowercase()).filter(|e| e.len() > 1).any(|e| lower.ends_with(&e))
}

/// Files "opened" while testing, so a walkthrough never starts a real program.
#[cfg(test)]
pub(crate) static LAUNCHED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[cfg(not(test))]
pub(crate) fn start(path: &str) -> Result<(), String> {
    sam_storage::platform::open_with_system(std::path::Path::new(path))
}
#[cfg(test)]
pub(crate) fn start(path: &str) -> Result<(), String> {
    LAUNCHED.lock().unwrap().push(path.to_owned());
    Ok(())
}

pub(crate) use crate::menus::{BottomPane, TopPane};

/// Project > Additional Activities View: a second Activities view beside the first with a layout of its own.
#[derive(Debug, Default)]
pub(crate) struct Additional {
    /// The saved layout the view shows; None is the built-in classic layout.
    pub layout: Option<String>,
    cache: Option<(Rows, Result<sam_commands::ActivityReport, String>)>,
}

/// The Activity Usage Spreadsheet's choices (right-click > Spreadsheet Fields, timescale) and its data.
#[derive(Debug)]
pub(crate) struct ActivityUsage {
    pub timescale: Timescale,
    pub cumulative: bool,
    pub planned: bool,
    pub remaining: bool,
    data: Option<Result<Totals, String>>,
}
impl Default for ActivityUsage {
    fn default() -> Self { Self { timescale: Timescale::Week, cumulative: false, planned: false, remaining: true, data: None } }
}

/// Hours per activity per bucket, summed over the activity's resource assignments (exact fractions as text).
#[derive(Debug)]
struct Totals {
    buckets: Vec<String>,
    rows: BTreeMap<String, ActivityRow>,
}
#[derive(Debug, Default)]
struct ActivityRow {
    planned: Vec<String>,
    remaining: Vec<String>,
    total_planned: String,
    total_remaining: String,
}

/// Featviews' App state.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub launch_warning: Option<String>,
    pub top: Option<TopPane>,
    pub bottom: Option<BottomPane>,
    pub activity_usage: ActivityUsage,
    resource_usage: Option<Box<crate::usage_grid::State>>,
    profile: Option<Box<crate::usage_profile::State>>,
    pub additional: Option<Additional>,
    /// The selection the bottom usage profile was last built for (the pane follows the selection).
    pub profile_for: Option<String>,
}
impl State {
    /// The project changed: what was computed from it is rebuilt on the next frame.
    pub(crate) fn invalidate(&mut self) {
        self.activity_usage.data = None;
        self.resource_usage = None;
        self.profile = None;
        if let Some(a) = &mut self.additional { a.cache = None; }
    }
}

/// a + b of exact nonnegative values written "n" or "n/d".
pub(crate) fn add_exact(a: &str, b: &str) -> String {
    fn parts(t: &str) -> (u128, u128) {
        match t.split_once('/') {
            Some((n, d)) => (n.parse().unwrap_or(0), d.parse().unwrap_or(1).max(1)),
            None => (t.parse().unwrap_or(0), 1),
        }
    }
    fn gcd(a: u128, b: u128) -> u128 { if b == 0 { a } else { gcd(b, a % b) } }
    let ((n1, d1), (n2, d2)) = (parts(a), parts(b));
    let (n, d) = (n1 * d2 + n2 * d1, d1 * d2);
    let g = gcd(n, d).max(1);
    let (n, d) = (n / g, d / g);
    if d == 1 { n.to_string() } else { format!("{n}/{d}") }
}

/// The Activity Usage Spreadsheet's left pane: column titles and each activity's cell texts in the open layout's columns.
fn left_pane(report: Option<&sam_commands::ActivityReport>, items: &[&crate::gantt::Row], rows: &crate::gantt::Rows) -> (Vec<String>, Vec<Vec<String>>) {
    use sam_commands::ReportCellBasis as B;
    use sam_domain::layouts::ActivityColumn as C;
    let Some(report) = report.filter(|r| !r.layout.columns.is_empty()) else {
        return (vec!["Activity ID".into(), "Activity Name".into()],
            items.iter().map(|i| vec![i.id.clone(), i.name.clone()]).collect());
    };
    let heads = report.layout.columns.iter().map(|c| report.layout.table.titles.get(c).cloned().unwrap_or_else(|| c.label().to_string()))
.chain(report.custom_column_labels.iter().cloned()).collect();
    let by_id: std::collections::BTreeMap<&str, &sam_commands::ActivityReportRow> =
        report.rows.iter().map(|r| (r.activity_id.as_str(), r)).collect();
    let cells = items.iter().map(|item| {
        let Some(row) = by_id.get(item.id.as_str()) else { return vec![item.id.clone(), item.name.clone()] };
        // The activity's calendar sizes a day when Admin Preferences say "use assigned calendar", as in the Activities
        // table (review F11-1).
        let span = rows.calendar_spans.get(item.id.as_str()).copied();
        row.cells.iter().zip(&report.layout.columns).map(|(cell, col)| match col {
            C::Start | C::Finish | C::EarlyStart | C::EarlyFinish | C::LateStart | C::LateFinish | C::ActualStart | C::ActualFinish
            | C::ExpectedFinish | C::PrimaryConstraintDate | C::SecondaryConstraintDate => cell.value.as_ref()
.map(|v| crate::gantt::display_date(v, cell.basis == B::Actual)).unwrap_or_default(),
            // The user's Duration Format.
            C::RemainingDurationHours | C::FreeFloatHours | C::OriginalDurationHours => cell.value.as_ref().map(|v| crate::rate_display::hours_text(v, span)).unwrap_or_default(),
            C::ActivityType | C::DurationType | C::LevelingPriority => cell.value.as_ref().map(|v| crate::gantt::catalog_value_label(v)).unwrap_or_default(),
            C::Status | C::PrimaryConstraint | C::SecondaryConstraint => cell.value.as_ref().map(|v| crate::theme::display_value(v)).unwrap_or_default(),
            C::TotalFloatHours => item.total_float.text_with(span),
            // Labor units in the user's Units Format (fmtsweep).
            C::EstimateTimeToComplete | C::EtcLaborUnits => cell.value.as_deref().map(crate::rate_display::units).unwrap_or_default(),
            C::BudgetedTotalCost => cell.value.as_deref().map(crate::rate_display::money_cell).unwrap_or_default(),
            _ => cell.value.clone().unwrap_or_default(),
        }).chain(row.custom_cells.iter().enumerate().map(|(i, c)| {
            crate::gantt::custom_text(c.value.as_deref(), report.layout.custom_columns.get(i), &rows.cost_fields)
        })).collect()
    }).collect();
    (heads, cells)
}

/// The activities' rows of a usage grid: each activity's assignments summed over its resources.
fn totals(grid: &sam_domain::usage_grid::UsageGrid) -> Totals {
    let n = grid.buckets.len();
    let mut rows: BTreeMap<String, ActivityRow> = BTreeMap::new();
    for row in &grid.rows {
        let Some(activity) = &row.activity_id else { continue };
        let slot = rows.entry(activity.clone()).or_insert_with(|| ActivityRow {
            planned: vec!["0".into(); n], remaining: vec!["0".into(); n], total_planned: "0".into(), total_remaining: "0".into(),
        });
        for i in 0..n {
            if let Some(v) = row.planned_units_hours.get(i) { slot.planned[i] = add_exact(&slot.planned[i], v); }
            if let Some(v) = row.remaining_units_hours.get(i) { slot.remaining[i] = add_exact(&slot.remaining[i], v); }
        }
        slot.total_planned = add_exact(&slot.total_planned, &row.total_planned_units_hours);
        slot.total_remaining = add_exact(&slot.total_remaining, &row.total_remaining_units_hours);
    }
    Totals { buckets: grid.buckets.iter().map(|b| b.label.clone()).collect(), rows }
}

impl App {
    /// The selected document: the one chosen in the open Work Products and Documents window.
    fn selected_document(&self) -> Option<String> {
        match self.dialog.as_ref()? {
            crate::dialogs::Dialog::WorkProducts(w) if !w.document.is_empty() => Some(w.document.clone()),
            _ => None,
        }
    }

    /// What View > Launch opens now, or None (the command is then disabled, as in the standard behaviour).
    pub(crate) fn launch_target(&self) -> Option<LaunchTarget> {
        self.launch_target_for(&self.selected_document()?)
    }

    /// What Launch opens for one document.
    pub(crate) fn launch_target_for(&self, document: &str) -> Option<LaunchTarget> {
        let session = self.session.as_ref()?;
        let records = activity_details::editable(session.document()).ok()?;
        let path = launch_path(&records, document, self.lan.active())?;
        Some(LaunchTarget { document: document.to_owned(), path })
    }

    /// View > Launch: opens the selected document's file with its associated application.
    pub(crate) fn launch_document(&mut self) {
        match self.selected_document() {
            Some(document) => self.launch_document_by_id(&document),
            None => self.report(Err("Select a document that has a private or public file location to launch.".into())),
        }
    }

    /// The selected document's private (local projects only) or public file location, when it has one.
    pub(crate) fn part_path(&self, public: bool) -> Option<String> {
        let document = self.selected_document()?;
        let session = self.session.as_ref()?;
        let records = activity_details::editable(session.document()).ok()?;
        records.iter().find_map(|r| match r {
            Record::Document { id, public_location, private_location, .. } if *id == document => {
                let chosen = if public { public_location.as_deref() } else if self.lan.active() { None } else { private_location.as_deref() };
                chosen.filter(|p| !p.trim().is_empty()).map(|p| p.trim().to_owned())
            }
            _ => None,
        })
    }

    /// View > Launch > Private Location or Public Location: that file of the selected document.
    pub(crate) fn launch_part(&mut self, public: bool) {
        match self.part_path(public) {
            Some(path) => self.launch_checked(path),
            None => self.report(Err(format!("The selected document has no {} file location to launch.", if public { "public" } else { "private" }))),
        }
    }

    /// Launch for one document. A file of a type on Document Security's list asks first.
    pub(crate) fn launch_document_by_id(&mut self, document: &str) {
        let Some(target) = self.launch_target_for(document) else {
            return self.report(Err("Select a document that has a private or public file location to launch.".into()));
        };
        self.launch_checked(target.path);
    }

    fn launch_checked(&mut self, path: String) {
        let target = LaunchTarget { document: String::new(), path };
        let extensions = self.store.as_ref().and_then(|s| s.admin_preferences().ok()).map(|p| p.settings.options.security_warning_extensions).unwrap_or_default();
        if needs_warning(&target.path, &extensions) {
            self.featviews.launch_warning = Some(target.path);
            return;
        }
        self.finish_launch(&target.path);
    }

    fn finish_launch(&mut self, path: &str) {
        let result = if std::path::Path::new(path).exists() || path.contains("://") {
            start(path).map(|()| format!("Opened {path}"))
        } else {
            Err(format!("The file {path} was not found."))
        };
        self.report(result);
    }

    /// The Document Security warning a launch of a listed file type waits on (drawn once a frame).
    pub(crate) fn show_launch_warning(&mut self, ctx: &egui::Context) {
        let Some(path) = self.featviews.launch_warning.clone() else { return };
        let (mut go, mut cancel) = (false, false);
        let shown = crate::theme::Modal::new(egui::Id::new("featviews-launch-warning")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 420.);
            crate::theme::heading(ui, "Security Warning");
            ui.label(tr("This type of file can run programs on your computer."));
            ui.label(&path);
            ui.label(tr("Do you want to open it?"));
            crate::kit::row(ui, |ui| {
                go = ui.add(crate::kit::cmd("Yes")).clicked();
                cancel = ui.add(crate::kit::cmd("No")).clicked();
            });
        });
        if go {
            self.featviews.launch_warning = None;
            self.finish_launch(&path);
        } else if cancel || crate::kit::dismissed(&shown) {
            self.featviews.launch_warning = None;
        }
    }
}

impl App {
    /// View > Show on Top > Activity Usage Spreadsheet or Resource Usage Spreadsheet. The standard behaviour offers the first in the
    /// Activities window and the second in the Resource Assignments window (SAM's Resources window stands for it).
    pub(crate) fn show_top_pane_choice(&mut self, pane: TopPane) {
        let wanted = match pane { TopPane::ActivityUsage => crate::app::View::Activities, TopPane::ResourceUsage => crate::app::View::Resources };
        if self.view != wanted {
            return self.report(Ok(match pane {
                TopPane::ActivityUsage => "The Activity Usage Spreadsheet is shown in the Activities window.".into(),
                TopPane::ResourceUsage => "The Resource Usage Spreadsheet is shown on top in the Resources window.".into(),
            }));
        }
        self.featviews.top = Some(pane);
        self.featviews.resource_usage = None;
    }

    /// View > Show on Bottom > one of the usage choices, Activity Table or Gantt Chart.
    pub(crate) fn show_bottom_pane_choice(&mut self, pane: BottomPane) {
        if self.session.is_none() {
            return self.report(Err("Open a project first.".into()));
        }
        self.featviews.bottom = Some(pane);
        self.featviews.profile = None;
        self.featviews.resource_usage = None;
        self.details_visible = true;
        self.bottom_trace = false;
    }

    /// Whether the planner chose something else than the details for the bottom of the window.
    pub(crate) fn bottom_pane_chosen(&self) -> bool { self.featviews.bottom.is_some() }

    /// Whether the top layout is showing one of the usage spreadsheets in the current window.
    pub(crate) fn top_pane_active(&self) -> bool {
        matches!((self.featviews.top, self.view),
            (Some(TopPane::ActivityUsage), crate::app::View::Activities) | (Some(TopPane::ResourceUsage), crate::app::View::Resources))
            && self.session.is_some()
    }

    /// The window's top layout when it is a usage spreadsheet; true when it drew.
    pub(crate) fn show_top_pane(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.top_pane_active() { return false; }
        match self.featviews.top {
            Some(TopPane::ActivityUsage) => self.activity_usage_ui(ui),
            _ => self.resource_usage_ui(ui),
        }
        true
    }

    /// The bottom layout when View > Show on Bottom chose something other than Details or Trace Logic.
    pub(crate) fn show_bottom_pane(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(pane) = self.featviews.bottom else { return false };
        if self.session.is_none() { return false; }
        match pane {
            BottomPane::ActivityUsage => self.activity_usage_ui(ui),
            BottomPane::ResourceUsage => self.resource_usage_ui(ui),
            BottomPane::ActivityProfile | BottomPane::ResourceProfile => self.profile_ui(ui, pane == BottomPane::ActivityProfile),
            BottomPane::ActivityTable | BottomPane::Gantt => self.second_table_ui(ui, pane == BottomPane::Gantt),
        }
        true
    }

    /// Resource Usage Spreadsheet in a pane: the existing usage spreadsheet, drawn in place.
    fn resource_usage_ui(&mut self, ui: &mut egui::Ui) {
        let mut state = match self.featviews.resource_usage.take() {
            Some(state) => state,
            None => match self.embedded_usage_state() {
                Ok(state) => Box::new(state),
                Err(e) => { ui.colored_label(crate::theme::CRITICAL, told(e)); return; }
            },
        };
        self.show_usage_grid(ui, &mut state);
        self.featviews.resource_usage = Some(state);
    }

    /// Activity or Resource Usage Profile in the bottom layout: the selected activity, or the selected resource.
    fn profile_ui(&mut self, ui: &mut egui::Ui, activity: bool) {
        use sam_domain::usage_profile::Subject;
        let subject = if activity {
            if self.selected.is_empty() {
                ui.label(tr("Select an activity to see its usage profile."));
                return;
            }
            Subject::Activity { activity_id: self.selected.clone() }
        } else {
            let directory = self.session.as_ref().map(|s| sam_commands::resource_copy::view_directory(s.document())).unwrap_or_default();
            let chosen = directory.iter().find(|r| r.id == self.selected_resource)
.or_else(|| directory.iter().find(|r| r.resource_type != sam_domain::workspace::ResourceType::Material));
            match chosen {
                Some(r) => Subject::Resource { resource_id: r.id.clone() },
                None => { ui.label(tr("The project has no resources.")); return; }
            }
        };
        // The pane follows the selection; a subject chosen in the pane's own list stays until the selection moves.
        let right_kind = self.featviews.profile.as_ref().is_some_and(|p| activity == matches!(p.request.subject, Subject::Activity { .. }));
        let selection_moved = self.featviews.profile_for.as_deref() != Some(self.selected.as_str());
        if !right_kind || (activity && selection_moved) {
            match self.embedded_profile_state(subject) {
                Ok(state) => self.featviews.profile = Some(Box::new(state)),
                Err(e) => { ui.colored_label(crate::theme::CRITICAL, told(e)); return; }
            }
            self.featviews.profile_for = Some(self.selected.clone());
        }
        if let Some(mut state) = self.featviews.profile.take() {
            self.show_usage_profile(ui, &mut state);
            self.featviews.profile = Some(state);
        }
    }

    /// Activity Usage Spreadsheet: the Activity Table's rows on the left, each activity's units per time bucket on the right.
    fn activity_usage_ui(&mut self, ui: &mut egui::Ui) {
        use crate::grid_role::GridRole as _;
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            let u = &mut self.featviews.activity_usage;
            let before = (u.timescale, u.cumulative);
            egui::ComboBox::from_label(tr("Timescale")).selected_text(word(u.timescale.name())).show_ui(ui, |ui| {
                for t in Timescale::ALL { ui.selectable_value(&mut u.timescale, t, t.name()); }
            });
            ui.menu_button(tr("Spreadsheet Fields"), |ui| {
                ui.checkbox(&mut u.remaining, tr("Remaining Units"));
                ui.checkbox(&mut u.planned, tr("Planned Units"));
                ui.checkbox(&mut u.cumulative, tr("Cumulative"));
            });
            if before != (u.timescale, u.cumulative) { u.data = None; }
        });
        if self.featviews.activity_usage.data.is_none() {
            let u = &self.featviews.activity_usage;
            let mut request = sam_domain::usage_grid::Request::new(u.timescale);
            request.cumulative = u.cumulative;
            let built = self.session.as_ref().ok_or_else(|| "Open a project first.".to_string())
.and_then(|s| sam_commands::usage_grid::report(s.document(), &request)).map(|g| totals(&g));
            self.featviews.activity_usage.data = Some(built);
        }
        let u = &self.featviews.activity_usage;
        let Some(data) = &u.data else { return };
        let data = match data {
            Ok(d) => d,
            Err(e) => { ui.colored_label(crate::theme::CRITICAL, told(e)); return; }
        };
        let lines: Vec<(&str, bool)> = [(u.remaining, false), (u.planned, true)].into_iter().filter(|l| l.0)
.map(|(_, planned)| (if planned { "Planned Units" } else { "Remaining Units" }, planned)).collect();
        if lines.is_empty() {
            ui.label(tr("Choose a field under Spreadsheet Fields."));
            return;
        }
        let items: Vec<&crate::gantt::Row> = self.activity_rows.items.iter().filter(|r| !r.group).collect();
        // Left pane: the Activity Table's layout columns (the open layout's own titles); ID and Name when no layout reports.
        let report = self.layout_report.as_ref().and_then(|r| r.as_ref().ok());
        let (left_heads, left_cells) = left_pane(report, &items, &self.activity_rows);
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("activity-usage-spreadsheet").striped(true).show(ui, |ui| {
                for h in &left_heads { crate::theme::strong(ui, h); }
                crate::theme::strong(ui, tr("Data"));
                for b in &data.buckets { crate::theme::strong(ui, b); }
                crate::theme::strong(ui, tr("Total"));
                ui.end_row();
                for (item, cells) in items.iter().zip(&left_cells) {
                    for (n, (caption, planned)) in lines.iter().enumerate() {
                        for (c, text) in cells.iter().enumerate() {
                            if n > 0 { ui.label(""); }
                            else if c == 0 {
                                if crate::file_grid::cell(ui, self.selected == item.id, text).clicked() { chosen = Some(item.id.clone()); }
                            } else { ui.label(told(text)); }
                        }
                        ui.label(told(*caption));
                        let row = data.rows.get(&item.id);
                        for i in 0..data.buckets.len() {
                            let value = row.map(|r| if *planned { &r.planned[i] } else { &r.remaining[i] });
                            // The user's Units Format (fmtsweep); exact hours in the hover.
                            match value {
                                Some(v) => { ui.label(crate::rate_display::units(v)).on_hover_text(format!("{} h", crate::rate_display::exact(v))); }
                                None => { ui.label(crate::rate_display::units("0")); }
                            }
                        }
                        let total = row.map(|r| if *planned { &r.total_planned } else { &r.total_remaining });
                        match total {
                            Some(v) => { ui.label(crate::rate_display::units(v)).on_hover_text(format!("{} h", crate::rate_display::exact(v))); }
                            None => { ui.label(crate::rate_display::units("0")); }
                        }
                        ui.end_row();
                    }
                }
            }).as_grid(ui, "Activity Usage Spreadsheet"));
        });
        if let Some(id) = chosen {
            self.select_activity_row(id);
        }
    }

    /// A click on an activity row of a pane: selects it as the Activity Table does.
    fn select_activity_row(&mut self, id: String) {
        if self.select_activity(id.clone()) {
            self.selected_activities = std::iter::once(id.clone()).collect();
            self.selection_anchor = id;
        }
    }

    /// Show on Bottom > Activity Table or Gantt Chart: the Activities layout's rows again, read-only.
    fn second_table_ui(&mut self, ui: &mut egui::Ui, with_chart: bool) {
        let rows = std::mem::take(&mut self.activity_rows);
        let report = self.layout_report.take();
        let picked = crate::gantt::show_layout(
            ui, &rows, &self.selected, Some(&self.selected_activities), None, false, "",
            report.as_ref().and_then(|r| r.as_ref().ok()), true, false, self.zoom, self.relationship_lines,
            with_chart, self.line_numbers, None, false, self.details_visible, &self.collapsed_activity_groups, None, None,
);
        self.activity_rows = rows;
        self.layout_report = report;
        if let Some(p) = picked {
            if !p.blank && !p.group { self.select_activity_row(p.id); }
        }
    }
}

/// Whether the main screen is a phone's held upright.
fn narrow(ui: &egui::Ui) -> bool { crate::kit::small(ui.ctx()) && ui.ctx().content_rect().width() < 600. }

impl App {
    /// Project > Additional Activities View: opens (or closes) a second Activities view beside the first. Its layout is
    /// its own: pick any saved layout in the view's header; the first view keeps its layout.
    pub(crate) fn toggle_additional_activities(&mut self) {
        if self.session.is_none() {
            return self.report(Err("Open a project first.".into()));
        }
        if self.view != crate::app::View::Activities {
            self.view = crate::app::View::Activities;
        }
        self.featviews.additional = match self.featviews.additional.take() {
            Some(_) => None,
            None => Some(Additional::default()),
        };
    }

    /// The additional view's layout: the saved layout it names, else the built-in classic one.
    fn additional_layout(&self) -> sam_domain::layouts::ActivityLayout {
        let name = self.featviews.additional.as_ref().and_then(|a| a.layout.clone());
        name.and_then(|n| self.session.as_ref().and_then(|s| s.state().activity_layouts.saved.get(&n).map(|l| l.migrated())))
.unwrap_or_default()
    }

    /// The side panel of the additional Activities view; drawn before the central panel.
    pub(crate) fn show_additional_activities(&mut self, ui: &mut egui::Ui) {
        if self.featviews.additional.is_none() || self.view != crate::app::View::Activities || self.session.is_none() {
            return;
        }
        // A phone held upright has no room beside the first: there it stands under it, each with half of the screen.
        if narrow(ui) {
            let room = ui.available_height();
            egui::Panel::bottom("additional-activities-below").default_size(room * 0.5).min_size(140.).max_size((room - 140.).max(140.)).resizable(true)
.show(ui, |ui| self.additional_activities_ui(ui));
            return;
        }
        egui::Panel::right("additional-activities-view")
.default_size((ui.available_width() * 0.45).max(300.))
.min_size(220.)
.resizable(true)
.show(ui, |ui| self.additional_activities_ui(ui));
    }

    fn additional_activities_ui(&mut self, ui: &mut egui::Ui) {
        let names: Vec<String> = self.session.as_ref().map(|s| s.state().activity_layouts.saved.keys().cloned().collect()).unwrap_or_default();
        let mut close = false;
        let mut changed = false;
        let title = |ui: &mut egui::Ui| ui.colored_label(crate::theme::BLUE, egui::RichText::new(tr("Additional Activities View")).family(crate::theme::semibold_family()));
        let narrow = narrow(ui);
        if narrow {
            ui.horizontal(|ui| {
                title(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| close = ui.add(crate::kit::cmd("Close")).clicked());
            });
        }
        crate::kit::row(ui, |ui| {
            if !narrow { title(ui); }
            let current = self.featviews.additional.as_ref().and_then(|a| a.layout.clone());
            let mut layout = current.clone();
            egui::ComboBox::from_label(tr("Layout"))
.selected_text(layout.clone().unwrap_or_else(|| "Classic".into()))
.show_ui(ui, |ui| {
                    ui.selectable_value(&mut layout, None, tr("Classic"));
                    for n in &names { ui.selectable_value(&mut layout, Some(n.clone()), n); }
                });
            if layout != current {
                if let Some(a) = &mut self.featviews.additional { a.layout = layout; a.cache = None; }
                changed = true;
            }
            if !narrow { close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(); }
        });
        if close {
            self.featviews.additional = None;
            return;
        }
        let _ = changed;
        crate::kit::rule(ui);
        // Build the view's rows once per project change or layout choice.
        if self.featviews.additional.as_ref().is_some_and(|a| a.cache.is_none()) {
            let layout = self.additional_layout();
            let built = self.session.as_ref().map(|session| {
                let report = session.activity_report_for_view(Some(&layout), &self.quick_find).map_err(|e| e.to_string());
                let rows = match &report {
                    Ok(r) => {
                        let mut rows = crate::gantt::layout_rows(&self.rows, r);
                        crate::gantt_bars::fill_baselines(&mut rows, &r.layout.gantt, session);
                        let gantt = r.layout.gantt.clone();
                        crate::layouts::fill_chart_sources(&mut rows, &gantt, session);
                        rows
                    }
                    Err(_) => Rows::default(),
                };
                (rows, report)
            });
            if let Some(a) = &mut self.featviews.additional { a.cache = built; }
        }
        let Some(a) = self.featviews.additional.as_mut() else { return };
        let Some((rows, report)) = a.cache.take() else { return };
        let mut picked = None;
        match &report {
            Err(e) => { ui.colored_label(crate::theme::CRITICAL, told(e)); }
            Ok(r) if r.rows.is_empty() => { ui.label(told(crate::layouts::empty_message(r))); }
            Ok(r) => {
                picked = crate::gantt::show_layout(
                    ui, &rows, &self.selected, Some(&self.selected_activities), None, false, "",
                    Some(r), true, false, self.zoom, self.relationship_lines,
                    true, self.line_numbers, None, false, self.details_visible, &self.collapsed_activity_groups, None, None,
);
            }
        }
        if let Some(a) = self.featviews.additional.as_mut() { a.cache = Some((rows, report)); }
        if let Some(p) = picked {
            if !p.blank && !p.group { self.select_activity_row(p.id); }
        }
    }
}
