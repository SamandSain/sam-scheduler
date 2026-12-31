//! Usage spreadsheet dialog: resources (and their activity assignments) against calendar buckets.
use crate::lang::{told, tr, trs, word};
use crate::rate_display::exact;
use crate::theme::*;
use crate::{app::App, dialogs::Dialog};
use eframe::egui;
use crate::grid_role::GridRole as _;
use sam_domain::usage_grid::{Request, Timescale, UsageGrid};
use sam_domain::user_preferences::RoleLimitSource;
use sam_commands::usage_grid::role_limits::RoleLimits;
use sam_commands::spreadsheet_range::{self, Line, Measure, Rectangle};

/// Dialog state. Refresh rebuilds the report from the open project.
#[derive(Debug)]
pub struct State {
    pub grid: UsageGrid,
    pub request: Request,
    pub from: String,
    pub to: String,
    pub planned: bool,
    pub remaining: bool,
    pub activities: bool,
    /// The financial calendar whose periods are the columns (the period timescale); None uses `request.timescale`.
    pub financial: Option<String>,
    pub error: Option<String>,
    roles: Option<Result<RoleLimits, String>>,
    role_chart: Option<String>,
    range: RangeState,
    grid_valid: bool,
    /// Drawn inside a layout pane (View > Show on Top or Bottom) rather than a dialog: no heading, no Close button.
    pub embedded: bool,
}
#[derive(Debug, Default)]
struct RangeState {
    corners: Option<((usize, usize), (usize, usize))>,
    choosing_end: bool,
    paste_open: bool,
    paste: String,
    review: Option<RangeReview>,
}

struct RangeReview {
    project: String,
    origin: Option<String>,
    approval: sam_commands::lan::PreviewCommit<sam_commands::resource_network::Request>,
    cells: Vec<spreadsheet_range::CellChange>,
}

impl std::fmt::Debug for RangeReview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RangeReview")
.field("project", &self.project)
.field("revision", &self.approval.request.expected_revision)
.field("cells", &self.cells)
.finish_non_exhaustive()
    }
}

impl RangeState {
    fn click(&mut self, cell: (usize, usize)) {
        if self.choosing_end {
            if let Some((_, end)) = &mut self.corners { *end = cell; }
        } else {
            self.corners = Some((cell, cell));
        }
        self.choosing_end = !self.choosing_end;
        self.review = None;
    }

    fn limits(&self) -> Option<(usize, usize, usize, usize)> {
        let ((ra, ca), (rb, cb)) = self.corners?;
        Some((ra.min(rb), ra.max(rb), ca.min(cb), ca.max(cb)))
    }

    fn selection<'a>(&self, lines: &'a [Line]) -> Option<Rectangle<'a>> {
        let (lo, hi, first, last) = self.limits()?;
        Some(Rectangle { rows: lines.get(lo..=hi)?, first, width: last - first + 1 })
    }

    fn selected(&self, row: usize, col: usize) -> bool {
        self.limits().is_some_and(|(lo, hi, first, last)| (lo..=hi).contains(&row) && (first..=last).contains(&col))
    }
}

impl State {
    pub fn new(grid: UsageGrid) -> Self {
        let request = Request { timescale: grid.timescale, from: grid.from.clone(), to: grid.to.clone(), cumulative: grid.cumulative };
        Self { from: grid.from.clone().unwrap_or_default(), to: grid.to.clone().unwrap_or_default(), grid, request, planned: false, remaining: true, activities: true, financial: None, error: None, roles: None, role_chart: None, range: RangeState::default(), grid_valid: true, embedded: false }
    }
    /// Header text for one data line of a row.
    pub fn measure_labels(&self) -> Vec<&'static str> {
        let mut v = vec![];
        if self.planned { v.push("Planned"); }
        if self.remaining { v.push("Remaining"); }
        v
    }
}
/// The columns to draw: every column, except that a financial-period grid leaves out the periods outside the
/// user's displayed period range (a screen setting; the figures and totals stay whole). Returns the kept column
/// indexes and how many were left out.
pub fn visible_columns(grid: &UsageGrid, financial: bool, range: &sam_domain::user_preferences::FinancialPeriods) -> (Vec<usize>, usize) {
    let all = grid.buckets.len();
    if !financial || range.is_open() {
        return ((0..all).collect(), 0);
    }
    let shown: Vec<usize> = (0..all).filter(|i| {
        let b = &grid.buckets[*i];
        let last = chrono::NaiveDate::parse_from_str(&b.finish, "%Y-%m-%d").ok().and_then(|d| d.pred_opt()).map(|d| d.format("%Y-%m-%d").to_string());
        match last { Some(last) => range.shows(&b.start, &last), None => true }
    }).collect();
    let hidden = all - shown.len();
    (shown, hidden)
}
/// The report for the state's request: the period timescale when a financial calendar is chosen.
fn build(s: &sam_commands::Session, request: &Request, financial: Option<&str>) -> Result<UsageGrid, String> {
    match financial {
        Some(calendar) => sam_commands::usage_grid::by_financial_period(s.document(), Some(calendar), request),
        None => sam_commands::usage_grid::report(s.document(), request),
    }
}
/// Request from the typed window boxes: empty means open-ended.
pub fn request_from(scale: Timescale, from: &str, to: &str, cumulative: bool) -> Request {
    let clean = |s: &str| { let s = s.trim(); (!s.is_empty()).then(|| s.to_string()) };
    Request { timescale: scale, from: clean(from), to: clean(to), cumulative }
}
impl App {
    pub(crate) fn usage_role_limit_source(&self) -> Result<RoleLimitSource, String> {
        use sam_commands::privilege_templates::Module;
        if self.lan.access().is_some_and(|a| !a.sees(Module::Resources) || a.limited_to().is_some()) {
            return Err("Role limits require access to the project's full resource directory.".into());
        }
        if let Some(source) = self.lan.role_limit_source()? {
            return Ok(source);
        }
        self.store.as_ref().map(|store| store.user_preferences().map(|p| p.settings.role_limit_source))
.transpose().map(Option::unwrap_or_default)
    }

    /// A usage spreadsheet state for a layout pane (View > Show on Top or Bottom > Resource Usage Spreadsheet).
    pub(crate) fn embedded_usage_state(&self) -> Result<State, String> {
        let s = self.session.as_ref().ok_or("Open a project to see its usage.")?;
        let grid = sam_commands::usage_grid::report(s.document(), &Request::new(Timescale::Week))?;
        let mut state = State::new(grid);
        state.embedded = true;
        Ok(state)
    }
    pub fn open_usage_grid(&mut self) {
        let Some(s) = &self.session else { return };
        match sam_commands::usage_grid::report(s.document(), &Request::new(Timescale::Week)) {
            Ok(grid) => self.open_dialog(Dialog::UsageGrid { state: Box::new(State::new(grid)) }),
            Err(e) => self.report(Err(e)),
        }
    }
    /// Draws the dialog; returns true when it should close.
    pub fn show_usage_grid(&mut self, ui: &mut egui::Ui, state: &mut State) -> bool {
        if !state.embedded { crate::theme::heading(ui, "Usage Spreadsheet"); }
        ui.small(tr("Exact hours for each period. Range Paste changes how assignments are spread over the coming periods.")).with_hint(sam_domain::usage_grid::SCOPE);
        ui.label(trs(format!("Project {} / Data Date {}", state.grid.project_id, crate::gantt::display_date_time(&state.grid.data_date, false))));
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            let before = state.request.timescale;
            egui::ComboBox::from_label(tr("Timescale")).selected_text(word(state.request.timescale.name())).show_ui(ui, |ui| {
                for t in Timescale::ALL { ui.selectable_value(&mut state.request.timescale, t, t.name()); }
            });
            refresh |= before != state.request.timescale;
            let calendars: Vec<String> = self.session.as_ref().and_then(|s| sam_domain::finance::read(s.document()).ok()).unwrap_or_default().into_iter()
.filter_map(|r| if let sam_domain::finance::Record::Calendar { id, .. } = r { Some(id) } else { None }).collect();
            if !calendars.is_empty() {
                let before = state.financial.clone();
                egui::ComboBox::from_label(tr("Financial period")).selected_text(state.financial.as_deref().map_or("none".to_string(), |c| format!("calendar {c}"))).show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.financial, None, tr("none"));
                    for c in &calendars { ui.selectable_value(&mut state.financial, Some(c.clone()), trs(format!("calendar {c}"))); }
                });
                refresh |= before != state.financial;
            }
            let before = state.request.cumulative;
            ui.checkbox(&mut state.request.cumulative, tr("Cumulative"));
            refresh |= before != state.request.cumulative;
            let changed = ui.checkbox(&mut state.planned, tr("Planned")).changed()
                | ui.checkbox(&mut state.remaining, tr("Remaining")).changed()
                | ui.checkbox(&mut state.activities, tr("Activities")).changed();
            if changed { state.range = RangeState::default(); }
        });
        crate::kit::row(ui, |ui| {
            let l = ui.label(tr("From (YYYY-MM-DD)"));
            ui.add(crate::date_picker::DateEdit::new(&mut state.from, crate::date_picker::Kind::Date).name("From (YYYY-MM-DD)")).labelled_by(l.id);
            let l = ui.label(tr("To"));
            ui.add(crate::date_picker::DateEdit::new(&mut state.to, crate::date_picker::Kind::Date).name("To")).labelled_by(l.id);
            refresh |= ui.add(crate::kit::cmd("Refresh")).clicked();
        });
        if refresh {
            state.range = RangeState::default();
            let request = request_from(state.request.timescale, &state.from, &state.to, state.request.cumulative);
            match self.session.as_ref().map(|s| build(s, &request, state.financial.as_deref())) {
                Some(Ok(grid)) => { state.grid = grid; state.request = request; state.error = None; state.roles = None; state.grid_valid = true; }
                Some(Err(e)) => { state.error = Some(e); state.grid_valid = false; }
                None => {}
            }
        }
        if let Some(e) = &state.error { ui.colored_label(CRITICAL, told(e)); }
        let current = state.grid_valid && self.session.as_ref().and_then(|s| serde_json::to_vec(s.document()).ok())
.is_some_and(|b| sam_domain::sha256(&b) == state.grid.document_sha256);
        if !current {
            ui.colored_label(CRITICAL, tr("Inputs changed. Press Refresh; previous values are hidden."));
        }
        let lines = state.measure_labels();
        if current && state.grid.rows.is_empty() {
            ui.label(tr("No labor or nonlabor hours to show: the project has no resource assignments in this window."));
        } else if current && lines.is_empty() {
            ui.label(tr("Choose Planned and/or Remaining."));
        } else if current {
            let (columns, hidden) = visible_columns(&state.grid, state.financial.is_some(), &crate::rate_display::financial_periods());
            if hidden > 0 {
                ui.small(trs(format!("{hidden} financial period(s) are outside your displayed range ({}) and are not shown; Total still counts them. Edit > User Preferences > Financial Periods.", crate::rate_display::financial_periods().words())));
            }
            ui.small(tr("Units in your Units Format (Edit > User Preferences > Time Units); each cell's exact hours are in its hover. Cumulative rows keep their window totals in the Total column."));
            let financial = state.financial.is_some();
            let displayed: Vec<Line> = state.grid.rows.iter().enumerate()
.filter(|(_, row)| state.activities || row.activity_id.is_none())
.flat_map(|(row, _)| {
                    [state.planned.then_some(Measure::Planned), state.remaining.then_some(Measure::Remaining)]
.into_iter().flatten().map(move |measure| Line { row, measure })
                }).collect();
            if !financial {
                ui.label(tr("Click the first and last cells of the range. Click the same cell twice to select it alone."));
                let selection = state.range.selection(&displayed);
                crate::kit::row(ui, |ui| {
                    if ui.add_enabled(selection.is_some(), crate::kit::cmd("Range Copy")).clicked() {
                        if let Some(rectangle) = selection.clone() {
                            match spreadsheet_range::copy(&state.grid, rectangle, false) {
                                Ok(text) => { ui.ctx().copy_text(text); state.error = None; }
                                Err(error) => state.error = Some(error),
                            }
                        }
                    }
                    let editable = !state.request.cumulative && selection.as_ref().is_some_and(|rectangle| {
                        rectangle.rows.iter().all(|line| state.grid.rows[line.row].activity_id.is_some())
                    });
                    if ui.add_enabled(editable, crate::kit::cmd("Range Paste")).clicked() {
                        state.range.paste_open = true;
                    }
                });
            }
            egui::ScrollArea::both().max_height(if state.embedded { f32::INFINITY } else { 320. }).show(ui, |ui| {
                crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("usage-grid").striped(true).show(ui, |ui| {
                    crate::theme::strong(ui, tr("Resource / Activity"));
                    crate::theme::strong(ui, tr("Data"));
                    for i in &columns { crate::theme::strong(ui, &state.grid.buckets[*i].label); }
                    crate::theme::strong(ui, tr("Total"));
                    ui.end_row();
                    for (display_row, line) in displayed.iter().enumerate() {
                        let row = &state.grid.rows[line.row];
                        let (values, total) = match line.measure {
                            Measure::Planned => (&row.planned_units_hours, &row.total_planned_units_hours),
                            Measure::Remaining => (&row.remaining_units_hours, &row.total_remaining_units_hours),
                        };
                        if display_row == 0 || displayed[display_row - 1].row != line.row {
                            match &row.activity_id {
                                None => { crate::theme::strong(ui, self.usage_grid_resource_name(&row.resource_id)); }
                                Some(a) => { ui.label(format!("    {a}")); }
                            }
                        } else {
                            ui.label("");
                        }
                        ui.label(told(line.measure.label()));
                        // Units in the user's Units Format (fmtsweep); the exact hours stay in the hover.
                        for &column in &columns {
                            let text = crate::rate_display::units(&values[column]);
                            if financial {
                                ui.label(told(text)).on_hover_text(format!("{} h", exact(&values[column])));
                            } else if ui.selectable_label(state.range.selected(display_row, column), told(text)).on_hover_text(format!("{} h", exact(&values[column]))).clicked() {
                                state.range.click((display_row, column));
                            }
                        }
                        ui.label(crate::rate_display::units(total)).on_hover_text(format!("{} h", exact(total)));
                        ui.end_row();
                    }
                }).as_grid(ui, "Resource Usage Spreadsheet"));
            });
            if !financial && state.range.paste_open {
                self.usage_paste_panel(ui, state, &displayed);
            }
        }
        if current && state.financial.is_none() && state.error.is_none() {
            ui.collapsing(tr("Role limits"), |ui| {
                if let Some(session) = &self.session {
                    let limits = state.roles.get_or_insert_with(|| self.usage_role_limit_source().and_then(|source|
                        sam_commands::usage_grid::role_limits::from_buckets(session.document(), &state.grid.buckets, &state.request, source)
));
                    show_role_limits(ui, limits, &mut state.role_chart);
                }
            });
        }
        !state.embedded && crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked()
    }
    fn usage_paste_panel(&mut self, ui: &mut egui::Ui, state: &mut State, displayed: &[Line]) {
        crate::kit::rule(ui);
        ui.label(tr("Paste Excel values here. Blanks keep the current value. Each assignment must keep its planned and remaining totals."));
        if ui.add(egui::TextEdit::multiline(&mut state.range.paste).desired_rows(3).desired_width(crate::kit::within(ui, 410.))).changed() {
            state.range.review = None;
        }
        if let Some(review) = &state.range.review {
            ui.label(trs(format!("Review Range Paste for {} · revision {}", review.project, review.approval.request.expected_revision)));
            egui::ScrollArea::vertical().max_height(135.).show(ui, |ui| {
                for cell in &review.cells {
                    ui.label(trs(format!("{} / {} · {} · {}: {} to {}", cell.activity, cell.resource, cell.measure, cell.bucket, crate::rate_display::units(&cell.before.to_string()), crate::rate_display::units(&cell.after.to_string()))));
                }
            });
            let committing = crate::dialogs::browser_call::working(ui.ctx(), "usage-commit");
            if ui.add(crate::kit::cmd("Commit Range Paste")).clicked() || committing {
                match self.commit_usage_range(review, ui.ctx()) {
                    Err(error) if crate::dialogs::browser_call::is_busy(&error) => crate::dialogs::browser_call::show_working(ui),
                    Ok(message) => {
                        self.report(Ok(message));
                        state.range = RangeState::default();
                        state.error = None;
                    }
                    Err(error) => state.error = Some(error),
                }
            }
        } else if let Some(selection) = state.range.selection(displayed) {
            let previewing = crate::dialogs::browser_call::working(ui.ctx(), "usage-preview");
            if ui.add(crate::kit::cmd("Preview Range Paste")).clicked() || previewing {
                match self.preview_usage_range(state, selection) {
                    Err(error) if crate::dialogs::browser_call::is_busy(&error) => crate::dialogs::browser_call::show_working(ui),
                    Ok(review) => { state.range.review = Some(review); state.error = None; }
                    Err(error) => state.error = Some(error),
                }
            }
        }
        if ui.add(crate::kit::cmd("Cancel Range Paste")).clicked() {
            state.range.paste_open = false;
            state.range.paste.clear();
            state.range.review = None;
        }
    }

    fn preview_usage_range(&self, state: &State, selection: Rectangle<'_>) -> Result<RangeReview, String> {
        let session = self.session.as_ref().ok_or("Open the destination project.")?;
        if self.lan.dirty() || self.lan.group_active() || self.lan.busy() {
            return Err("Use a single project with no pending shared edits or requests.".into());
        }
        let plan = spreadsheet_range::paste(session, &state.request, &state.grid, selection, state.financial.is_some(), &state.range.paste)?;
        // The browser try-out holds the project in memory with edits not saved anywhere: the range is staged on a copy of
        // it as it is now.
        let clean;
        let base = if crate::app::in_tryout() {
            clean = sam_commands::Session::from_persisted_state(session.state().clone(), session.revision())?;
            &clean
        } else {
            session
        };
        let (_, local) = spreadsheet_range::stage_local(base, &plan.request)?;
        let project = session.document().input.project.id.clone();
        let origin = if self.lan.active() {
            let (origin, id) = self.lan.target();
            if id != project { return Err("The shared destination changed.".into()); }
            #[cfg(not(target_arch = "wasm32"))]
            let remote = ui_blocking!([sam_commands::resource_network::Preview] sam_lan_client::Client::from_env(&origin)?.preview_distribution(&id, &plan.request)
.map_err(|e| e.to_string()))?;
            // The browser asks as a job; the window runs this again each frame until the server answers.
            #[cfg(target_arch = "wasm32")]
            let remote = {
                let (client, id, request) = (sam_lan_client::Client::from_env(&origin)?, id.clone(), plan.request.clone());
                crate::dialogs::browser_call::call("usage-preview", || async move {
                    client.preview_distribution(&id, &request).await.map_err(|e| e.to_string())
                })?
            };
            if local.preview_sha256 != remote.preview_sha256 {
                return Err("Local and server distribution previews differ. Nothing was saved.".into());
            }
            Some(origin)
        } else { None };
        Ok(RangeReview {
            project, origin, cells: plan.cells,
            approval: sam_commands::lan::PreviewCommit { request: plan.request, preview_sha256: local.preview_sha256 },
        })
    }

    fn commit_usage_range(&mut self, review: &RangeReview, ctx: &egui::Context) -> Result<String, String> {
        let session = self.session.as_ref().ok_or("Open the destination project.")?;
        if (session.dirty() && !crate::app::in_tryout()) || session.revision() != review.approval.request.expected_revision
            || session.document().input.project.id != review.project || self.lan.dirty() || self.lan.group_active() || self.lan.busy()
        {
            return Err("The project changed. Refresh and preview the range again.".into());
        }
        if let Some(origin) = &review.origin {
            let (current_origin, id) = self.lan.target();
            if &current_origin != origin || id != review.project { return Err("The shared destination changed.".into()); }
            #[cfg(not(target_arch = "wasm32"))]
            ui_blocking!(sam_lan_client::Client::from_env(origin)?.commit_distribution(&id, &review.approval).map_err(|e| e.to_string()))?;
            // The browser sends it as a job; the window runs this again each frame until the server has answered.
            #[cfg(target_arch = "wasm32")]
            {
                let (client, id, approval) = (sam_lan_client::Client::from_env(origin)?, id.clone(), review.approval.clone());
                crate::dialogs::browser_call::call("usage-commit", || async move {
                    client.commit_distribution(&id, &approval).await.map(|_| ()).map_err(|e| e.to_string())
                })?;
            }
            if let Err(error) = self.start_shared_refresh(ctx) {
                return Ok(format!("Range committed. Refresh the project to see it ({error})."));
            }
        } else if crate::app::in_tryout() {
            let base = {
                let current = self.session.as_ref().ok_or("Open the destination project.")?;
                sam_commands::Session::from_persisted_state(current.state().clone(), current.revision())?
            };
            let (staged, result) = spreadsheet_range::stage_local(&base, &review.approval.request)?;
            if result.preview_sha256 != review.approval.preview_sha256 {
                return Err("The distribution result changed since Preview. Nothing was changed.".into());
            }
            self.session = Some(staged);
            self.refresh_rows();
        } else {
            let store = self.store.as_mut().ok_or("Open a workspace.")?;
            spreadsheet_range::commit_local(store, &review.project, &review.approval)?;
            self.request(crate::app::Action::Refresh, ctx);
        }
        Ok(format!("Committed {} range cells.", review.cells.len()))
    }

    fn usage_grid_resource_name(&self, id: &str) -> String {
        self.session.as_ref().and_then(|s| sam_commands::resource_copy::view_directory(s.document()).into_iter().find(|r| r.id == id)).map(|r| format!("{} - {}", r.id, r.name)).unwrap_or_else(|| id.into())
    }
}

pub(crate) fn show_role_limits(ui: &mut egui::Ui, limits: &Result<RoleLimits, String>, chart: &mut Option<String>) {
    let limits = match limits {
        Ok(limits) => limits,
        Err(reason) => { ui.colored_label(CRITICAL, told(reason)); return; }
    };
    if limits.lines.is_empty() {
        ui.label(tr("No roles are defined."));
        return;
    }
    if limits.buckets.is_empty() {
        ui.label(tr("Enter From and To dates to see role capacity in a window without usage."));
        return;
    }
    ui.label(trs(format!("{} · limit hours", limits.source.label())));
    egui::ComboBox::from_label(tr("Display")).selected_text(chart.as_deref().unwrap_or("Spreadsheet")).show_ui(ui, |ui| {
        ui.selectable_value(chart, None, tr("Spreadsheet"));
        for line in &limits.lines {
            ui.selectable_value(chart, Some(line.role_id.clone()), trs(format!("{} histogram", line.name)));
        }
    });
    if let Some(line) = chart.as_ref().and_then(|id| limits.lines.iter().find(|line| &line.role_id == id)) {
        role_histogram(ui, limits, line);
        return;
    }
    egui::ScrollArea::both().id_salt("role-limits").max_height(180.).show(ui, |ui| {
        crate::layout::table_grid("role-limits").striped(true).show(ui, |ui| {
            crate::theme::strong(ui, tr("Role"));
            for bucket in &limits.buckets { crate::theme::strong(ui, &bucket.label); }
            ui.end_row();
            for line in &limits.lines {
                ui.label(&line.name);
                for value in &line.limit_hours { ui.label(value.as_deref().map(crate::rate_display::units).unwrap_or_else(|| "—".into())); }
                ui.end_row();
            }
        }).as_grid(ui, "Role Limits");
    });
}

fn role_histogram(ui: &mut egui::Ui, limits: &RoleLimits, line: &sam_commands::usage_grid::role_limits::Line) {
    let numbers: Vec<_> = line.limit_hours.iter().map(|value| value.as_deref().map(crate::usage_profile::plot_value)).collect();
    let scale = numbers.iter().flatten().copied().fold(1.0_f32, f32::max);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(280.), 145.), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2., PANEL);
    let width = rect.width() / numbers.len() as f32;
    for (i, v) in numbers.into_iter().enumerate() {
        let Some(v) = v else { continue };
        let x = rect.left() + i as f32 * width;
        let bar = egui::Rect::from_min_max(egui::pos2(x + 0.1 * width, rect.bottom() - v / scale * rect.height()), egui::pos2(x + 0.9 * width, rect.bottom()));
        painter.rect_filled(bar, 0., COPPER);
    }
    if let Some(pos) = response.hover_pos() {
        let index = (((pos.x - rect.left()) / width) as usize).min(limits.buckets.len() - 1);
        let bucket = &limits.buckets[index];
        let value = line.limit_hours[index].as_deref().map_or_else(|| "Unavailable".into(), crate::rate_display::units);
        response.on_hover_text(format!("{} · {value}", bucket.label));
    }
}
