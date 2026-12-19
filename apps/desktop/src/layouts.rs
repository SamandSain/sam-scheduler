//! Activities presentation drafts are local to the view until an explicit named save.
use crate::grid_role::CellWidth;
use crate::theme::HintResponse;
use crate::{app::App, dialogs::Dialog, gantt, theme::*};
use eframe::egui;
use sam_domain::layouts::{ActivityColumn as C, ActivityGrouping as G, ActivityLayout, ActivitySort, ColumnAlign, ColumnKind, FilterCombine, FilterOperator, FilterRule, GroupBy, GroupLevel, GroupTotal, NamedFilter, MAX_COLUMN_WIDTH, MAX_FILTER_DEPTH, MAX_TITLE_BYTES, MAX_FILTERS, MAX_GROUP_LEVELS, MAX_RULES, MIN_COLUMN_WIDTH};

pub const SCHEDULE_VIEW_CHECKS: [sam_commands::ScheduleViewCheck; 18] = {
    use sam_commands::ScheduleViewCheck::*;
    [RelationshipType, Logic, NegativeLags, PositiveLags, LongLags, HardConstraints,
     SoftConstraints, LargeFloat, NegativeFloat, LargeDurations, InvalidBefore,
     InvalidAfter, NoResourcesOrCost, LateActivities, MissingBaseline, OutOfSequence, DanglingStart, DanglingFinish]
};

#[derive(Default)]
pub struct ScheduleView {
    pub project: String,
    pub active: Option<sam_commands::ScheduleViewCheck>,
    /// The Activities thresholds the flyout edits; they start at the standard defaults whatever the saved
    /// report parameters are and are never written back to them.
    pub settings: sam_domain::check_schedule::Settings,
    /// The thresholds the active filter was applied with: an edit of `settings` reaches the filter
    /// only when the check is turned off and on again (the 22.12 release, receipts 28 to 35).
    pub applied: sam_domain::check_schedule::Settings,
    pub thresholds_open: bool,
    /// Activities the active check found, and all activities of the project (the window header says "n of m").
    pub found: usize,
    pub total: usize,
}

/// Plain words for a Check Schedule refusal: no field names, and what to do about it.
pub(crate) fn plain_check_error(error: &str) -> String {
    if error.contains("Driving endpoints") || error.contains("has no calculated") || error.contains("schedule the project first") || error.contains("Schedule the project") {
        "This check needs calculated dates and float. Schedule the project first (Tools > Schedule), then choose the check again.".into()
    } else {
        error.to_owned()
    }
}

/// Drops group rows that no longer have an activity under them.
pub(crate) fn drop_empty_groups(rows: &mut Vec<crate::gantt::Row>) {
    let keep: Vec<bool> = (0..rows.len()).map(|i| {
        if !rows[i].group { return true; }
        let depth = rows[i].depth;
        rows[i + 1..].iter().take_while(|r| r.depth > depth).any(|r| !r.group)
    }).collect();
    let mut it = keep.into_iter();
    rows.retain(|_| it.next().unwrap_or(true));
}

/// The name of a View > Check Schedule check, as its menu item reads.
pub(crate) fn schedule_check_name(check: sam_commands::ScheduleViewCheck) -> &'static str {
    use sam_commands::ScheduleViewCheck::*;
    match check {
        RelationshipType => "Relationship Type", Logic => "Logic", NegativeLags => "Negative Lags", PositiveLags => "Positive Lags",
        LongLags => "Long Lags", HardConstraints => "Hard Constraints", SoftConstraints => "Soft Constraints", LargeFloat => "Large Float",
        NegativeFloat => "Negative Float", LargeDurations => "Large Durations", InvalidBefore => "Invalid Progress Date Before Data Date",
        InvalidAfter => "Invalid Progress Date After Data Date", NoResourcesOrCost => "No Resources And No Cost",
        LateActivities => "Late Activities", MissingBaseline => "Activities Missing in Assigned Baseline",
        OutOfSequence => "Out of Sequence Activities", DanglingStart => "Dangling Start", DanglingFinish => "Dangling Finish",
    }
}

#[derive(Debug)]
pub struct Draft {
    pub name: String,
    pub layout: ActivityLayout,
    /// Layouts kept on the server (shared projects only; empty otherwise).
    pub shared: crate::lan::layouts::Panel,
    /// A SAM PLF layout file path for Import and Export on a standalone project (LAYOUTS-3).
    pub file_path: String,
    /// The built-in Activities layout chosen to add (INTERFACE-013).
    pub compat_builtin: String,
    /// Import replaces saved layouts of the same name.
    pub file_replace: bool,
    pub local_review: Option<(sam_commands::LayoutChange, sam_commands::LayoutReview)>,
}
/// The rows a layout's report shows, built the way the Activities view builds them and File > Print draws them: the layout's
/// rows and bands, Hide if empty, Show Summaries Only, the Gantt baselines, the % Complete progress points and the chart's
/// sources. One function for the screen (`App::refresh_layout`) and for printing a named layout (the Submission Pack), so
/// the two cannot differ. What only the screen holds (Check Schedule filter, collapsed bands, Find, the critical path
/// view) is applied by `refresh_layout` after this.
pub(crate) fn rows_for_report(source: &gantt::Rows, report: &sam_commands::ActivityReport, session: &sam_commands::Session) -> gantt::Rows {
    let mut rows = gantt::layout_rows(source, report);
    // Group and Sort > Group By Options > Hide if empty (r17): bands with no activity under them are left out.
    if report.layout.group_display.hide_empty && report.layout.is_grouped() {
        drop_empty_groups(&mut rows.items);
    }
    // Group and Sort > Show Summaries Only (r17): the bands alone, no activity rows.
    if report.layout.group_display.summaries_only && report.layout.is_grouped() && !report.layout.group_display.hide_group_totals {
        rows.items.retain(|row| row.group);
    }
    crate::gantt_bars::fill_baselines(&mut rows, &report.layout.gantt, session);
    // The progress line's % Complete points: each activity's % Complete by its type.
    let options = &report.layout.gantt.options;
    if options.progress_line && options.progress_points == sam_domain::layouts::ProgressPoints::PercentComplete {
        rows.percent = session.document().input.activities.iter()
.filter_map(|a| {
                let pct = sam_domain::percent_complete::activity_percent(a).ok().flatten()?.parse::<f64>().ok()?;
                Some((a.id.clone(), pct / 100.))
            })
.collect();
    }
    let gantt = report.layout.gantt.clone();
    fill_chart_sources(&mut rows, &gantt, session);
    rows
}

/// What the chart reads from the project for the layout's settings: the progress line's baseline
/// (Project or Primary), the notes of a bar's notebook topic, the Shift Calendar's periods and the Financial Period
/// Calendar's periods. Each is read only when the layout uses it.
pub fn fill_chart_sources(rows: &mut gantt::Rows, gantt: &sam_domain::layouts::GanttSettings, session: &sam_commands::Session) {
    use sam_domain::layouts::{BarKind, LowerTier, ProgressBaseline, SightInterval};
    let doc = session.document();
    let o = &gantt.options;
    if o.progress_line {
        rows.progress_baselines = if o.progress_baseline == ProgressBaseline::Project && !rows.baselines.is_empty() {
            rows.baselines.clone()
        } else {
            crate::gantt_bars::baseline_dates_for(session, o.progress_baseline.slot()).unwrap_or_default()
        };
    }
    let topics: std::collections::BTreeSet<String> = BarKind::ALL.into_iter().filter_map(|k| gantt.resolved(k).notebook).collect();
    if !topics.is_empty() {
        rows.notes = doc
.activity_notes
.iter()
.filter_map(|v| sam_domain::activity_notebook::read_record(v).ok())
.filter(|n| topics.contains(&n.topic))
.map(|n| ((n.activity_id, n.topic), n.text))
.collect();
    }
    let scale = &gantt.timescale;
    let lower = scale.tiers.map(|t| t.lower());
    let shift_lines = [&o.major_columns, &o.minor_columns].into_iter().flatten().any(|v| v.interval == SightInterval::Shift);
    if lower == Some(LowerTier::Shift) || shift_lines {
        let shifts = sam_domain::shifts::catalog(doc);
        let chosen = scale.shift_calendar.as_ref().and_then(|id| shifts.iter().find(|s| &s.id == id)).or(shifts.first());
        rows.tick_sources.shift_starts = chosen.map(|s| s.period_starts.clone()).unwrap_or_default();
    }
    if lower == Some(LowerTier::FinancialPeriod) {
        use sam_domain::finance::Record;
        let records = sam_domain::finance::read(doc).unwrap_or_default();
        let calendars: Vec<&str> = records.iter().filter_map(|r| if let Record::Calendar { id, .. } = r { Some(id.as_str()) } else { None }).collect();
        let calendar = scale.financial_calendar.as_deref().filter(|id| calendars.contains(id)).or(calendars.first().copied());
        let mut periods: Vec<(chrono::NaiveDate, chrono::NaiveDate, String)> = records
.iter()
.filter_map(|r| match r {
                Record::Period { calendar_id, name, start, end, .. } if Some(calendar_id.as_str()) == calendar => {
                    Some((sam_domain::finance::date(start).ok()?, sam_domain::finance::date(end).ok()?, name.clone()))
                }
                _ => None,
            })
.collect();
        periods.sort();
        rows.tick_sources.periods = periods;
    }
    if scale.ordinal {
        let calendar = scale.ordinal_calendar.as_deref().and_then(|id| doc.input.calendars().find(|c| c.id == id)).unwrap_or(&doc.input.calendar);
        rows.tick_sources.work_weekdays = calendar.working_weekdays.clone();
        // The 25.12 release's Ordinal Start (PS by default: the project's start) and Ordinal Date Interval (Month by default).
        let day = |text: &str| chrono::NaiveDate::parse_from_str(text.get(..10).unwrap_or(""), "%Y-%m-%d").ok();
        let anchors = sam_domain::layouts::TimescaleAnchors {
            project_start: day(&doc.input.project.planned_start),
            project_finish: rows.items.iter().filter_map(|r| day(&r.finish)).max(),
            data_date: day(&doc.input.project.data_date),
            today: crate::date_picker::local_today(),
            week_start: crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week()),
        };
        rows.tick_sources.ordinal_origin = scale.ordinal_start_with(&anchors);
        rows.tick_sources.ordinal_unit = scale.ordinal_interval().interval();
    }
    if lower == Some(LowerTier::Shift) || lower == Some(LowerTier::Hour) {
        rows.tick_sources.twelve_hour = crate::rate_display::date_format().is_some_and(|d| !d.clock_24_hour);
    }
}

/// What the Activities window says when its layout applies the standard Longest Path filter or shows the Longest Path column
/// and the last Schedule did not calculate the longest path.
pub(crate) const LONGEST_PATH_NOT_CALCULATED: &str = "The last Schedule did not calculate the longest path, so the Longest Path filter and column show nothing. Choose Longest Path under Define critical activities as in Tools > Schedule > Options..., then Schedule.";

/// Whether the project's shown Schedule holds the longest path (each activity on it or off it).
pub(crate) fn longest_path_calculated(state: &sam_domain::workspace::ProjectState) -> bool {
    state.displayed_calculation().is_some_and(|c| {
        c.activities.iter().any(|a| matches!(a.values.get("sam_longest_path_v1").map(String::as_str), Some("Y" | "N")))
    })
}

pub fn empty_message(report: &sam_commands::ActivityReport) -> String {
    // r17: a project with activities that a filter hides all of says so, by the filter's
    // name, never "No activities in this project"; Longest Path says it is known only once the project is scheduled.
    let named: Vec<String> = report.layout.selection.keys.iter().map(|k| filter_caption(&report.layout, k)).collect();
    let filtered = !report.layout.filter.is_empty() || !named.is_empty() || report.layout.active_filter.is_some();
    let find = !report.quick_find.is_empty();
    if report.total_activity_count == 0 {
        return "No activities in this project.".into();
    }
    let what = if named.is_empty() { "the layout filter".to_owned() } else { format!("the filter {}", named.join(", ")) };
    let mut said = match (filtered, find) {
        (true, true) => format!("No activities match {what} and Find."),
        (true, false) => format!("No activities match {what}."),
        (false, true) => "No activities match Find.".to_owned(),
        (false, false) => "No activities to show.".to_owned(),
    };
    let longest = report.layout.selection.keys.iter().any(|k| k == sam_domain::layouts::LONGEST_PATH_FILTER_KEY);
    if longest && report.calculation.is_none() {
        said.push_str(" Longest Path is known once the project is scheduled: press F9 (Tools > Schedule).");
    }
    said
}

/// A filter's name as the reference shows it: a Default filter's own name ("Longest Path"), else the layout's filter name.
pub(crate) fn filter_caption(layout: &ActivityLayout, key: &str) -> String {
    sam_domain::layouts::default_filter(key).map_or_else(|| key.trim_start_matches('\u{001f}').to_owned(), |(name, _)| name.to_owned())
}
impl App {
    pub fn visible_layout(&self) -> ActivityLayout {
        self.layout_preview.clone().unwrap_or_else(|| {
            self.session
.as_ref()
.map(|s| {
                    // A project with no layout of its own shows the workspace's global layout.
                    let own = &s.state().activity_layouts;
                    if own.is_empty() { self.global_layout.clone().unwrap_or_default() } else { own.current() }
                })
.unwrap_or_default()
        })
    }
    pub fn refresh_layout(&mut self) {
        if !self.global_layout_loaded {
            self.reload_global_layout();
        }
        if let (Some(mode), Some(session)) = (self.lan.baseline_match_mode(), &mut self.session) {
            session.set_baseline_match_mode(mode);
        }
        let project = self.session.as_ref().map(|s| s.document().input.project.id.as_str()).unwrap_or_default();
        if self.collapsed_activity_project != project {
            self.collapsed_activity_project = project.to_owned();
            self.collapsed_activity_groups.clear();
        }
        self.featviews.invalidate();
        let probe = crate::probe::span("layout: activity report (commands)");
        self.layout_report = self
.session
.as_ref()
.map(|s| s.activity_report_for_view(self.layout_preview.as_ref(), &self.quick_find));
        drop(probe);
        let probe = crate::probe::span("layout: rows from report, baselines, sources, filters");
        self.activity_rows = match (&self.layout_report, &self.session) {
            (Some(Ok(report)), Some(session)) => rows_for_report(&self.rows, report, session),
            (Some(Ok(report)), None) => gantt::layout_rows(&self.rows, report),
            _ => gantt::Rows::default(),
        };
        drop(probe);
        // Tools > Disable Auto-Reorganization (Shift+F12): an edit leaves the rows where they were.
        if self.reorganization.disabled {
            let layout = serde_json::to_string(&self.visible_layout()).unwrap_or_default();
            self.reorganization.apply(&project, &layout, &mut self.activity_rows.items);
        }
        if let (Some(session), Some(check)) = (&self.session, self.schedule_view.active) {
            if self.schedule_view.project != session.document().input.project.id {
                self.schedule_view.active = None;
            } else if let Ok(ids) = sam_commands::check_schedule_view_activities(session.state(), &self.schedule_view.applied, check) {
                self.schedule_view.total = self.activity_rows.items.iter().filter(|row| !row.group).count();
                self.activity_rows.items.retain(|row| row.group || ids.contains(&row.id));
                drop_empty_groups(&mut self.activity_rows.items);
                self.schedule_view.found = self.activity_rows.items.iter().filter(|row| !row.group).count();
            } else {
                self.schedule_view.active = None;
            }
        }
        let probe = crate::probe::span("layout: critical path recompute");
        self.recompute_critical_path();
        drop(probe);
        if let Some(view) = &self.critical_path {
            crate::activity_critical_path::filter_rows(&mut self.activity_rows.items, view);
        }
        if self.visible_layout().is_grouped() && !self.collapsed_activity_groups.is_empty() && self.critical_path.is_none() {
            // The rows each collapsed band hides are kept with it for the standard Show bar when collapsed.
            let mut hidden: Option<(usize, String)> = None;
            let mut collapsed: std::collections::BTreeMap<String, Vec<crate::gantt::Row>> = std::collections::BTreeMap::new();
            self.activity_rows.items.retain(|row| {
                if hidden.as_ref().is_some_and(|(depth, _)| row.depth <= *depth) { hidden = None; }
                if let Some((_, band)) = &hidden {
                    collapsed.entry(band.clone()).or_default().push(row.clone());
                    return false;
                }
                if row.group && self.collapsed_activity_groups.contains(&row.id) { hidden = Some((row.depth, row.id.clone())); }
                true
            });
            self.activity_rows.collapsed = collapsed;
        }
    }
    fn ensure_schedule_view_project(&mut self) -> Result<(), String> {
        let project = self.session.as_ref().ok_or("Open a project first")?.document().input.project.id.clone();
        if self.schedule_view.project != project {
            self.schedule_view = ScheduleView { project, ..Default::default() };
        }
        Ok(())
    }
    pub fn toggle_schedule_thresholds(&mut self) -> Result<(), String> {
        self.ensure_schedule_view_project()?;
        self.schedule_view.thresholds_open = !self.schedule_view.thresholds_open;
        Ok(())
    }
    pub fn toggle_schedule_view(&mut self, check: sam_commands::ScheduleViewCheck) -> Result<(), String> {
        self.ensure_schedule_view_project()?;
        let session = self.session.as_ref().ok_or("Open a project first")?;
        if self.schedule_view.active == Some(check) {
            self.schedule_view.active = None;
        } else {
            sam_commands::check_schedule_view_activities(session.state(), &self.schedule_view.settings, check).map_err(|e| plain_check_error(&e.to_string()))?;
            self.schedule_view.applied = self.schedule_view.settings.clone();
            self.schedule_view.active = Some(check);
        }
        self.refresh_layout();
        if let Some(active) = self.schedule_view.active {
            let (found, total) = (self.schedule_view.found, self.schedule_view.total);
            self.message = if found == 0 {
                format!("Check Schedule, {}: no activities match this check.", schedule_check_name(active))
            } else {
                format!("Check Schedule, {}: showing the {found} of {total} activities it found.", schedule_check_name(active))
            };
        } else {
            self.message = "Check Schedule: showing all activities again.".into();
        }
        self.failure = false;
        Ok(())
    }
    pub fn show_schedule_thresholds(&mut self, ctx: &egui::Context) {
        if !self.schedule_view.thresholds_open { return; }
        let mut open = true;
        let centre = ctx.content_rect().center();
        let mut close_it = false;
        let shown = egui::Window::new("Check Schedule Thresholds").default_pos(egui::pos2(centre.x - 150., centre.y - 80.)).open(&mut open).show(ctx, |ui| crate::theme::window_body(ui, |ui| {
            ui.label("A check flags an activity or relationship above the limit set here. Limits are in hours; the same working day that the Duration column uses applies.");
            crate::layout::form_grid("check-schedule-thresholds").num_columns(2).show(ui, |ui| {
                let label = ui.label("Long Lags"); ui.add(egui::TextEdit::singleline(&mut self.schedule_view.settings.long_lag).desired_width(crate::layout::W_SHORT)).labelled_by(label.id); ui.end_row();
                let label = ui.label("Large Float"); ui.add(egui::TextEdit::singleline(&mut self.schedule_view.settings.large_float).desired_width(crate::layout::W_SHORT)).labelled_by(label.id); ui.end_row();
                let label = ui.label("Large Durations"); ui.add(egui::TextEdit::singleline(&mut self.schedule_view.settings.large_duration).desired_width(crate::layout::W_SHORT)).labelled_by(label.id); ui.end_row();
            });
            if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() { close_it = true; }
        }));
        // Escape closes it, as the standard dialogs close.
        if shown.is_some_and(|s| crate::compat_behaviour::escape_closes(ctx, s.response.layer_id)) {
            open = false;
        }
        self.schedule_view.thresholds_open = open && !close_it;
    }
    pub fn layout_dialog(&mut self) {
        if let Some(s) = &self.session {
            self.open_dialog(Dialog::Layouts {
                draft: Box::new(Draft {
                    name: s
.state()
.activity_layouts
.active
.clone()
.unwrap_or_default(),
                    layout: self.visible_layout(),
                    shared: Default::default(),
                    file_path: String::new(),
                    compat_builtin: String::new(),
                    file_replace: false,
                    local_review: None,
                }),
            });
        }
    }
    pub fn choose_layout(&mut self, name: Option<&str>) -> Result<(), String> {
        self.session
.as_mut()
.ok_or("No open project")?
.select_activity_layout(name)?;
        self.layout_preview = None;
        self.refresh_layout();
        Ok(())
    }
    /// The bar of a shared project: layouts live on the server, so the project's own saved
    /// selection is not offered; a layout opened from the server shows as a preview.
    fn shared_layout_bar(&mut self, ui: &mut egui::Ui) -> Option<crate::menus::Cmd> {
        ui.label("Layout:");
        ui.label(if self.layout_preview.is_some() { "Opened from the server, not saved in the project" } else { "Built-in: Classic schedule" });
        if ui.add(crate::kit::cmd("Layouts…")).clicked() {
            self.layout_dialog();
        }
        if self.layout_preview.is_some() && ui.add(crate::kit::cmd("Discard preview")).clicked() {
            self.layout_preview = None;
            self.refresh_layout();
        }
        None
    }
    /// The Activities window's layout bar, the reference's: "Layout: <name>"
    /// with its caret, which opens the layout menu (Layout > Open..., Save, Save As...; Columns..., Filters..., Group and
    /// Sort..., Show on Top and Bottom, Hint Help, Expand and Collapse), and beside it "Filter: <the filters applied>", which
    /// opens the Filters window. A layout is chosen in Open Layout, as in the reference.
    pub fn layout_bar(&mut self, ui: &mut egui::Ui) -> Option<crate::menus::Cmd> {
        if self.lan.active() {
            return self.shared_layout_bar(ui);
        }
        let Some(s) = &self.session else {
            return None;
        };
        let name = s.state().activity_layouts.active.clone().unwrap_or_else(|| "Classic Schedule Layout".into());
        let layout = self.visible_layout();
        let filters: Vec<String> = layout.selection.keys.iter().map(|k| filter_caption(&layout, k)).collect();
        let filter = if filters.is_empty() { "All Activities".to_owned() } else { filters.join(", ") };
        let mut context = None;
        let groups = layout.grouping == G::Wbs || !layout.group_by.is_empty();
        let bar = crate::kit::menu_bar(ui, &format!("Layout: {name}"), 300.);
        egui::Popup::menu(&bar).show(|ui| crate::gantt::context_entries(ui, crate::menus::VIEW_OPTIONS_CONTEXT, &mut context, groups));
        egui::Popup::context_menu(&bar).id(bar.id.with("right-click-menu")).show(|ui| crate::gantt::context_entries(ui, crate::menus::VIEW_OPTIONS_CONTEXT, &mut context, groups));
        if crate::kit::menu_bar(ui, &format!("Filter: {filter}"), 260.).clicked() {
            context = Some(crate::menus::Cmd::Filters);
        }
        if let Some(Ok(report)) = &self.layout_report
            && (!report.layout.filter.is_empty() || !report.quick_find.is_empty())
        {
            let mut summary = Vec::new();
            if !report.layout.filter.is_empty() {
                summary.push(format!("Filter: {}", report.layout.filter));
            }
            if !report.quick_find.is_empty() {
                summary.push(format!("Find: {}", report.quick_find));
            }
            summary.push(format!(
                "{} of {} activities",
                report.matched_activity_count, report.total_activity_count
));
            if let Some(n) = report.highlighted_activity_count {
                summary.push(format!("{n} highlighted"));
            }
            ui.small(summary.join(" · "));
        }
        if !self.quick_find.is_empty() && ui.add(crate::kit::cmd("Clear Find")).clicked() {
            self.quick_find.clear();
            self.refresh_layout();
        }
        if self.layout_preview.is_some() {
            // One line, never broken (it wrapped to "Preview — not" / "saved" in the layout bar's row).
            ui.add(egui::Label::new(egui::RichText::new("Preview — not saved").color(COPPER_TEXT)).wrap_mode(egui::TextWrapMode::Extend));
            if ui.add(crate::kit::cmd("Discard preview")).clicked() {
                self.layout_preview = None;
                self.refresh_layout();
            }
        }
        context
    }
    pub fn layouts_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        let shared_project = self.lan.active();
        if shared_project && draft.shared.page {
            return match draft.shared.show(&self.lan, ui, &mut draft.name, &mut draft.layout) {
                crate::lan::layouts::Exit::Stay => (false, None),
                crate::lan::layouts::Exit::Back => {
                    draft.shared.page = false;
                    (false, None)
                }
                crate::lan::layouts::Exit::Close => (true, None),
            };
        }
        crate::theme::heading(ui, "Activity layouts");
        let Some(s) = &self.session else {
            return (true, None);
        };
        if let Some((change, preview)) = &draft.local_review {
            crate::theme::heading(ui, "Review layout change");
            for line in &preview.changes { ui.label(line); }
            let (apply, cancel) = ui.horizontal(|ui| (
                ui.add(crate::kit::cmd("Stage reviewed layout")).clicked(),
                ui.add(crate::kit::cmd("Back")).clicked(),
)).inner;
            if apply {
                let result = self.session.as_mut().ok_or_else(|| "No open project".to_owned())
.and_then(|s| s.apply_layout_change(change, Some(&preview.preview_sha256)).map_err(|error| error.to_string()))
.map(|_| {
                        self.layout_preview = None;
                        self.refresh_layout();
                        "Layout changed. Commit Changes saves it.".into()
                    });
                return (result.is_ok(), Some(result));
            }
            if cancel { draft.local_review = None; }
            return (false, None);
        }
        let names: Vec<_> = s.state().activity_layouts.saved.keys().cloned().collect();
        let exists = names.contains(&draft.name);
        // The body scrolls between the heading and the buttons, so the buttons stay in the window at 960x640 however
        // and layout controls, were drawn below a 640-point window). The buttons' height is last frame's.
        let footer_id = egui::Id::unique("layouts-dialog-footer-height");
        let footer = ui.ctx().data(|d| d.get_temp::<f32>(footer_id)).unwrap_or(120.);
        // Room is kept for the dialog frame and the shared Help button below the buttons (dialog_help::footer).
        let header = ui.cursor().top() - ui.min_rect().top();
        let room = ui.ctx().content_rect().height() - header - footer - 2. * ui.spacing().interact_size.y
            - ui.spacing().window_margin.sum().y - ui.spacing().item_spacing.y * 4.;
        egui::ScrollArea::vertical().id_salt("layouts-dialog-body").max_height(room.max(160.)).show(ui, |ui| {
        let mut load = None;
        let label = ui.label("Saved layout");
        egui::ComboBox::from_id_salt("load-layout")
.selected_text("Choose…")
.show_ui(ui, |ui| {
                for name in names {
                    if ui.selectable_label(false, &name).clicked() {
                        load = Some(name);
                    }
                }
            })
.response
.labelled_by(label.id);
        if let Some(name) = load {
            draft.layout = s.state().activity_layouts.saved[&name].migrated();
            draft.name = name;
        }
        let mut move_column = None;
        let mut remove_column = None;
        let mut set_width: Option<(C, u16)> = None;
        let mut set_title: Option<(C, String)> = None;
        let mut set_align: Option<(C, ColumnAlign)> = None;
        ui.label("Columns (title and alignment are this layout's own)");
        egui::ScrollArea::vertical()
.max_height(190.)
.show(ui, |ui| {
                crate::layout::form_grid("layout-columns").min_col_width(32.)
.show(ui, |ui| {
                        for (index, column) in draft.layout.columns.iter().enumerate() {
                            ui.allocate_ui_with_layout(
                                egui::vec2(180., ui.spacing().interact_size.y),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(column.label());
                                },
);
                            if ui
.add_enabled(index > 0, crate::kit::cmd("Up"))
.with_hint(format!("Move {} up", column.label()))
.clicked()
                            {
                                move_column = Some((index, index - 1));
                            }
                            if ui
.add_enabled(
                                    index + 1 < draft.layout.columns.len(),
                                    crate::kit::cmd("Down"),
)
.with_hint(format!("Move {} down", column.label()))
.clicked()
                            {
                                move_column = Some((index, index + 1));
                            }
                            if ui
.add_enabled(*column != C::Id, crate::kit::cmd("Remove"))
.with_disabled_hint("Activity ID is required in every layout")
.with_hint(format!("Remove {}", column.label()))
.clicked()
                            {
                                remove_column = Some(index);
                            }
                            let mut width = draft.layout.width_of(*column);
                            if ui
.add(egui::DragValue::new(&mut width).range(MIN_COLUMN_WIDTH..=MAX_COLUMN_WIDTH).suffix(" wide"))
.with_hint(format!("Width of {}", column.label()))
.changed()
                            {
                                set_width = Some((*column, width));
                            }
                            // Edit Column (UI-04): the heading shown for this column, and its alignment.
                            let mut title = draft.layout.table.titles.get(column).cloned().unwrap_or_default();
                            if ui
.add(egui::TextEdit::singleline(&mut title).cell_width(110.).hint_text(column.label()))
.with_hint(format!("Title shown for {} (blank keeps the usual heading)", column.label()))
.changed()
                            {
                                set_title = Some((*column, title));
                            }
                            let align = draft.layout.table.align_of(*column);
                            egui::ComboBox::from_id_salt(("layout-column-align", index))
.selected_text(align.label())
.width(90.)
.show_ui(ui, |ui| {
                                    for a in ColumnAlign::ALL {
                                        if ui.selectable_label(a == align, a.label()).clicked() {
                                            set_align = Some((*column, a));
                                        }
                                    }
                                })
.response
.with_hint(format!("Alignment of {}", column.label())).accessible_name("Column alignment");
                            ui.end_row();
                        }
                    });
            });
        if let Some((a, b)) = move_column {
            draft.layout.columns.swap(a, b);
        }
        if let Some(i) = remove_column {
            let removed = draft.layout.columns.remove(i);
            draft.layout.forget_column(removed);
            draft.layout.sort_then.retain(|k| k.custom.is_some() || k.field != removed);
            if draft.layout.sort.as_ref().is_some_and(|k| k.custom.is_none() && k.field == removed) {
                draft.layout.sort = None;
                draft.layout.sort_then.clear();
            }
            draft.layout.frozen_columns = draft.layout.frozen_columns.min(draft.layout.columns.len().saturating_sub(1) as u8);
        }
        if let Some((column, width)) = set_width {
            if width == column.default_width() {
                draft.layout.widths.remove(&column);
            } else {
                draft.layout.widths.insert(column, width);
            }
        }
        if let Some((column, title)) = set_title {
            // Kept as typed so editing is not fought; validation reports outer spaces at save.
            if title.is_empty() || title == column.label() {
                draft.layout.table.titles.remove(&column);
            } else {
                draft.layout.table.titles.insert(column, title);
            }
        }
        if let Some((column, align)) = set_align {
            // Only a choice other than the column's alignment is kept.
            if align == column.compat_align() {
                draft.layout.table.align.remove(&column);
            } else {
                draft.layout.table.align.insert(column, align);
            }
        }
        table_font_and_row(ui, &mut draft.layout);
        ui.horizontal(|ui| {
            let label = ui.label("Frozen columns");
            let mut frozen = draft.layout.frozen_columns;
            let max = draft.layout.columns.len().saturating_sub(1) as u8;
            ui.add(egui::DragValue::new(&mut frozen).range(0..=max))
.labelled_by(label.id)
.with_hint("Leading columns that stay in view while the table scrolls sideways");
            draft.layout.frozen_columns = frozen.min(max);
        });
        let label = ui.label("Add column");
        egui::ComboBox::from_id_salt("add-layout-column")
.selected_text("Choose…")
.show_ui(ui, |ui| {
                for c in C::ALL {
                    if !draft.layout.columns.contains(&c)
                        && ui.selectable_label(false, c.label()).clicked()
                    {
                        draft.layout.columns.push(c);
                    }
                }
            })
.response
.labelled_by(label.id);
        if draft.layout.group_by.is_empty() {
            ui.horizontal(|ui| {
                ui.label("Group");
                ui.selectable_value(&mut draft.layout.grouping, G::Wbs, "WBS");
                ui.selectable_value(&mut draft.layout.grouping, G::None, "Flat list");
            });
        }
        let codes: Vec<(String, String)> = s
.document()
.activity_code_directory
.iter()
.filter(|v| sam_domain::activity_codes::ActivityCode::recognized(v))
.filter_map(|v| sam_domain::activity_codes::ActivityCode::read(v).ok())
.map(|c| (c.id, c.name))
.collect();
        let choices = crate::column_picker::FieldChoices::from_document(s.document());
        crate::column_picker::custom_columns_editor(ui, &mut draft.layout.custom_columns, &choices);
        // A sort key on a custom column goes when the column goes (LAYOUTS-3).
        let shown = draft.layout.custom_columns.clone();
        draft.layout.sort_then.retain(|k| k.custom.as_ref().is_none_or(|c| shown.contains(c)));
        if draft.layout.sort.as_ref().is_some_and(|k| k.custom.as_ref().is_some_and(|c| !shown.contains(c))) {
            draft.layout.sort = None;
            draft.layout.sort_then.clear();
        }
        choices.clone().stash(ui);
        // The Gantt section's choices from the project: notebook topics, shifts, financial calendars.
        // Read again only when the project's notes, shifts or finance records change (not every frame).
        let doc = s.document();
        let signature = (doc.input.project.id.clone(), doc.activity_notes.len(), doc.resource_details.len(), doc.finance.len());
        let cached = ui.data(|d| d.get_temp::<(String, usize, usize, usize)>(chart_choices_id().with("signature")));
        if cached.as_ref() != Some(&signature) {
            let chart = chart_choices(self, doc);
            ui.data_mut(|d| {
                d.insert_temp(chart_choices_id(), chart);
                d.insert_temp(chart_choices_id().with("signature"), signature);
            });
        }
        filters_and_groups_editor(ui, draft, &codes);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Sort by");
            let current = draft.layout.sort.as_ref().map(|s| (s.field, s.custom.clone()));
            let mut key = current.clone();
            let custom = draft.layout.custom_columns.clone();
            egui::ComboBox::from_id_salt("layout-sort-field")
.selected_text(key.as_ref().map_or_else(|| "Activity ID (default)".to_string(), |k| sort_key_label(k, &choices)))
.show_ui(ui, |ui| {
                    ui.selectable_value(&mut key, None, "Activity ID (default)");
                    for col in C::ALL {
                        ui.selectable_value(&mut key, Some((col, None)), col.label());
                    }
                    for f in &custom {
                        ui.selectable_value(&mut key, Some((C::Id, Some(f.clone()))), choices.shown(f));
                    }
                }).response.labelled_by(label.id);
            if key != current {
                draft.layout.sort = key.map(|(field, custom)| ActivitySort { field, descending: false, custom });
            }
            if let Some(sort) = &mut draft.layout.sort {
                ui.radio_value(&mut sort.descending, false, "Ascending");
                ui.radio_value(&mut sort.descending, true, "Descending");
            }
        });
        let mut remove_sort = None;
        egui::ScrollArea::vertical().id_salt("additional-sort-keys").max_height(70.).show(ui, |ui| {
        let custom = draft.layout.custom_columns.clone();
        for (index, sort) in draft.layout.sort_then.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(format!("Then by {}", index + 1));
                let mut key = (sort.field, sort.custom.clone());
                egui::ComboBox::from_id_salt(("layout-sort-then", index))
.selected_text(sort_key_label(&key, &choices))
.show_ui(ui, |ui| {
                        for col in C::ALL {
                            ui.selectable_value(&mut key, (col, None), col.label());
                        }
                        for f in &custom {
                            ui.selectable_value(&mut key, (C::Id, Some(f.clone())), choices.shown(f));
                        }
                    }).response.labelled_by(label.id);
                (sort.field, sort.custom) = key;
                ui.radio_value(&mut sort.descending, false, "Ascending");
                ui.radio_value(&mut sort.descending, true, "Descending");
                if ui.button(format!("Remove sort {}", index + 1)).clicked() { remove_sort = Some(index); }
            });
        }
        });
        if let Some(index) = remove_sort { draft.layout.sort_then.remove(index); }
        if draft.layout.sort.is_some() && ui.add(crate::kit::cmd("Add sort key")).clicked() {
            draft.layout.sort_then.push(ActivitySort { field: C::Id, descending: false, custom: None });
        }
        if draft.layout.sort.is_none() { draft.layout.sort_then.clear(); }
        crate::dialogs::text_field(ui, "Layout filter", &mut draft.layout.filter);
        crate::dialogs::text_field(ui, "Layout name", &mut draft.name);
        let editing = if s.state().activity_layouts.saved.contains_key(&draft.name) { format!("Editing saved: {}", draft.name) } else { "New layout".to_string() };
        ui.small(editing);
        });
        crate::kit::rule(ui);
        let footer_top = ui.cursor().top();
        let mut result = None;
        let mut close = false;
        // The dialog's commands are the shared button column, one width, the longest label fitting (r13-uiwalk2); the file tools
        // stay in the wrapped row.
        let need = ["Shared layouts…", "Preview", "Save new", "Replace saved", "Delete saved", "Classic layout", "Cancel"]
.iter()
.map(|t| crate::dialogs::column_text_width(ui, t))
.fold(0., f32::max);
        // The layout file tools stay a wrapped row of their own, under the dialog's commands.
        crate::layout::button_strip(ui, |ui| {
            if !shared_project {
                // Layout files (LAYOUTS-3): the SAM PLF format the server's layout scopes also use.
                ui.label("Layout file");
                crate::file_picker::path_box(ui, &mut draft.file_path, crate::file_picker::Kind::Save, "Layout file (.plf)", 220.);
                if crate::layout::strip_button(ui, "Export layouts").with_hint("Write this project's saved layouts to a new file (an existing file is never overwritten)").clicked() {
                    let path = draft.file_path.trim().to_owned();
                    result = Some((|| {
                        if path.is_empty() {
                            return Err("Enter the path of the new layout file.".to_string());
                        }
                        let bytes = self.session.as_ref().ok_or("No open project")?.export_layouts_plf()?;
                        use std::io::Write;
                        let mut file = std::fs::OpenOptions::new()
.write(true)
.create_new(true)
.open(&path)
.map_err(|e| format!("Could not create {path} (an existing file is not overwritten): {e}"))?;
                        file.write_all(&bytes).map_err(|e| format!("Could not write {path}: {e}"))?;
                        Ok(format!("Saved layouts written to {path}."))
                    })());
                }
                ui.checkbox(&mut draft.file_replace, "Replace existing");
                // The standard layout files and built-in layouts (INTERFACE-013).
                if crate::layout::strip_button(ui, "Import source layout").with_hint("Read a source layout file (the own layout text) as a saved layout of this project").clicked() {
                    let path = draft.file_path.trim().to_owned();
                    let replace = draft.file_replace;
                    result = Some((|| {
                        if std::path::Path::new(&path).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("vlf")) {
                            return Err("Native Visualizer VLF has no verified SAM reader.".into());
                        }
                        let bytes = std::fs::read(&path).map_err(|e| format!("Could not read {path}: {e}"))?;
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        let (name, notes) = self.session.as_mut().ok_or("No open project")?.import_layout_compat(&text, None, replace).map_err(|e| e.to_string())?;
                        self.refresh_layout();
                        let mut said = format!("Source layout read as \"{name}\". Undo removes it; Commit keeps it.");
                        for n in notes.iter().take(6) { said.push_str(&format!(" {n}")); }
                        Ok(said)
                    })());
                }
                if crate::layout::strip_button(ui, "Export source layout").with_hint("Write the layout shown now as a source layout file (an existing file is never overwritten)").clicked() {
                    let path = draft.file_path.trim().to_owned();
                    result = Some((|| {
                        if path.is_empty() {
                            return Err("Enter the path of the new layout file.".to_string());
                        }
                        let text = self.session.as_ref().ok_or("No open project")?.export_layout_compat()?;
                        use std::io::Write;
                        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)
.map_err(|e| format!("Could not create {path} (an existing file is not overwritten): {e}"))?;
                        file.write_all(text.as_bytes()).map_err(|e| format!("Could not write {path}: {e}"))?;
                        Ok(format!("Source layout written to {path}."))
                    })());
                }
                egui::ComboBox::from_id_salt("compat-builtin-layout")
.selected_text(if draft.compat_builtin.is_empty() { "Built-In Layouts".to_string() } else { draft.compat_builtin.clone() })
.show_ui(ui, |ui| {
                        for (name, _, _) in sam_domain::compat_layout::builtin() {
                            ui.selectable_value(&mut draft.compat_builtin, name.clone(), name);
                        }
                    })
.response
.accessible_name("Built-In Layout");
                if ui.add_enabled(!draft.compat_builtin.is_empty(), crate::kit::cmd("Add Built-In Layout").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).with_disabled_hint("Choose a built-in layout from the list first").with_hint("Add the chosen built-in layout to this project's saved layouts and show it").clicked() {
                    let name = draft.compat_builtin.clone();
                    let replace = draft.file_replace;
                    result = Some((|| {
                        let notes = self.session.as_mut().ok_or("No open project")?.add_compat_builtin_layout(&name, replace).map_err(|e| e.to_string())?;
                        self.refresh_layout();
                        let mut said = format!("Built-in layout \"{name}\" added and shown. Undo removes it; Commit keeps it.");
                        for n in notes.iter().take(6) { said.push_str(&format!(" {n}")); }
                        Ok(said)
                    })());
                    close = result.as_ref().is_some_and(Result::is_ok);
                }
                if crate::layout::strip_button(ui, "Import layouts").with_hint("Read a SAM PLF layout file into this project's saved layouts as one change").clicked() {
                    let path = draft.file_path.trim().to_owned();
                    let replace = draft.file_replace;
                    result = (|| {
                        let meta = std::fs::metadata(&path).map_err(|e| format!("Could not read {path}: {e}"))?;
                        if meta.len() > sam_domain::plf::MAX_PLF_BYTES as u64 {
                            return Err(format!("A layout file is at most {} MiB.", sam_domain::plf::MAX_PLF_BYTES >> 20));
                        }
                        let bytes = std::fs::read(&path).map_err(|e| format!("Could not read {path}: {e}"))?;
                        sam_domain::plf::PlfFile::from_bytes(&bytes)
                    })().map_or_else(
                        |error| Some(Err(error)),
                        |file| self.stage_local_layout_change(draft, sam_commands::LayoutChange::Import { file, replace }),
);
                }
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(footer_id, ui.cursor().top() - footer_top));
        // The commands come last: a column button is placed outside the layout and moves the cursor, so anything drawn after
        // them would land on top of the body.
        {
            if shared_project && layout_command(ui, need, "Shared layouts…", true, false).with_hint("Layouts kept on the server: yours and the ones shared with the project").clicked() {
                draft.shared.page = true;
            }
            if layout_command(ui, need, "Preview", true, true).clicked() {
                result = Some(draft.layout.validate().map(|()| {
                    self.layout_preview = Some(draft.layout.clone());
                    self.refresh_layout();
                    "Layout previewed; save it under a name to keep it.".into()
                }));
                close = result.as_ref().is_some_and(Result::is_ok);
            }
            let create = layout_command(ui, need, "Save new", !exists && !shared_project && !draft.name.is_empty(), false)
.with_disabled_hint(if shared_project { "In a shared project, save layouts to the server with the Shared layouts section" } else { "Give the layout a name first" })
.clicked();
            let replace = layout_command(ui, need, "Replace saved", exists && !shared_project, false)
.with_disabled_hint(if shared_project { "In a shared project, save layouts to the server with the Shared layouts section" } else { "Type the name of an existing saved layout first" })
.clicked();
            if create || replace {
                let change = sam_commands::LayoutChange::Save {
                    name: draft.name.clone(), layout: Box::new(draft.layout.clone()), replace,
                };
                result = self.stage_local_layout_change(draft, change);
                close = result.as_ref().is_some_and(Result::is_ok);
            }
            if layout_command(ui, need, "Delete saved", exists && !shared_project, false)
.with_disabled_hint(if shared_project { "In a shared project, delete layouts from the server with the Shared layouts section" } else { "Type the name of an existing saved layout first" })
.clicked()
            {
                let change = sam_commands::LayoutChange::Delete { name: draft.name.clone() };
                result = self.stage_local_layout_change(draft, change);
                close = result.as_ref().is_some_and(Result::is_ok);
            }
            if layout_command(ui, need, "Classic layout", true, false).clicked() {
                result = Some(
                    self.choose_layout(None)
.map(|()| "Classic layout selected. Commit to keep it.".into()),
);
                close = result.as_ref().is_some_and(Result::is_ok);
            }
            if layout_command(ui, need, "Cancel", true, false).clicked() {
                close = true;
            }
        }
        (close, result)
    }
    fn stage_local_layout_change(&mut self, draft: &mut Draft, change: sam_commands::LayoutChange) -> Option<Result<String, String>> {
        let Some(session) = self.session.as_mut() else { return Some(Err("No open project".into())) };
        if session.layout_change_needs_review(&change) {
            match session.preview_layout_change(&change) {
                Ok(preview) => { draft.local_review = Some((change, preview)); None }
                Err(error) => Some(Err(error.to_string())),
            }
        } else {
            Some(session.apply_layout_change(&change, None).map_err(|error| error.to_string()).map(|_| {
                self.layout_preview = None;
                self.refresh_layout();
                "Layout changed. Commit Changes saves it.".into()
            }))
        }
    }

    pub fn activity_report_body(
        &mut self,
        ui: &mut egui::Ui,
        path: &mut String,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Activity Report");
        let Some(s) = &self.session else {
            return (true, None);
        };
        match &self.layout_report {
            Some(Ok(r)) => {
                ui.label(format!(
                    "{} of {} activities{}{}",
                    r.matched_activity_count,
                    r.total_activity_count,
                    "",
                    if r.working_copy {
                        " (includes unsaved changes)"
                    } else {
                        ""
                    }
));
                ui.label(if r.layout_preview {
                    "Layout being previewed"
                } else {
                    "Selected layout"
                });
                if !r.quick_find.is_empty() {
                    ui.label(format!(
                        "Temporary Find: {} (with the layout filter)",
                        r.quick_find
));
                }
            }
            Some(Err(e)) => {
                ui.colored_label(CRITICAL, e);
            }
            None => {}
        }
        ui.add_space(crate::layout::SP_XS);
        crate::dialogs::text_field(ui, "Report path", path);
        // The two extension buttons side by side under the path box.
        crate::layout::button_strip(ui, |ui| {
            if crate::layout::strip_button(ui, "Use CSV extension").clicked() {
                *path = std::path::Path::new(path.as_str()).with_extension("csv").display().to_string();
            }
            if crate::layout::strip_button(ui, "Use JSON extension").clicked() {
                *path = std::path::Path::new(path.as_str()).with_extension("json").display().to_string();
            }
        });
        ui.small("Use a new .json or .csv file name; an existing file is never overwritten.");
        let (save, cancel) = crate::dialogs::footer(ui, "Export JSON");
        // Export CSV stands in the same button column, under Export JSON and Cancel.
        let csv = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Export CSV"), crate::kit::cmd("Export CSV")).clicked();
        let expected = if csv { "csv" } else { "json" };
        let extension_matches = std::path::Path::new(path)
.extension()
.and_then(|v| v.to_str())
.is_some_and(|v| v.eq_ignore_ascii_case(expected));
        let outcome = if (csv || save) && self.issue_draft_changed() {
            Some(Err("Save or discard the issue you are editing before exporting.".into()))
        } else if (csv || save) && !extension_matches {
            Some(Err(format!(
                "Choose a .{expected} report path for this format."
)))
        } else if csv {
            Some(s.export_activity_layout_csv_for_view(
                std::path::Path::new(path),
                self.layout_preview.as_ref(),
                &self.quick_find,
).map(|()| format!("Activity table exported to {path}.")))
        } else {
            save.then(|| {
                s.export_activity_report_for_view(
                    std::path::Path::new(path),
                    self.layout_preview.as_ref(),
                    &self.quick_find,
)
.map(|()| format!("Activity report exported: {path}"))
            })
        };
        (cancel, outcome)
    }
    pub fn default_activity_report_path(&self) -> String {
        let s = self.session.as_ref();
        let id = s
.map(|s| s.document().input.project.id.as_str())
.unwrap_or("activities");
        let safe: String = id
.chars()
.map(|c| {
                if c.is_ascii_alphanumeric() || "-_".contains(c) {
                    c
                } else {
                    '_'
                }
            })
.take(80)
.collect();
        let base = format!(
            "{safe}-r{}{}",
            s.map_or(0, |s| s.revision()),
            if self.layout_preview.is_some() || !self.quick_find.is_empty() {
                "-preview"
            } else {
                ""
            }
);
        let mut index = 0;
        loop {
            let suffix = if index == 0 {
                String::new()
            } else {
                format!("-{index}")
            };
            let path = self
.workspace_path
.with_file_name(format!("{base}{suffix}.json"));
            if !path.exists() {
                return path.display().to_string();
            }
            index += 1;
        }
    }
}

/// Named filters and group levels of the layout dialog. Edits the draft only.
/// One command of the Layouts dialog, in the shared button column (`need` is the widest label's width, so every button has one width).
fn layout_command(ui: &mut egui::Ui, need: f32, text: &str, enabled: bool, main: bool) -> egui::Response {
    crate::dialogs::column_button_for(ui, need, |ui: &mut egui::Ui| {
        if main {
            ui.add_enabled(enabled, crate::theme::main_button(text, enabled))
        } else {
            ui.add_enabled(enabled, crate::kit::cmd(text))
        }
    })
}

fn filters_and_groups_editor(ui: &mut egui::Ui, draft: &mut Draft, codes: &[(String, String)]) {
    // The dialog has no scroll of its own: keep these two sections to a bounded height.
    egui::ScrollArea::vertical().id_salt("layout-filters-groups").max_height((ui.ctx().content_rect().height() - 540.).max(190.)).auto_shrink([false, true]).show(ui, |ui| {
        // The standard behaviour keeps filters in its own Filters window.
        if ui.add(crate::kit::cmd("Filters...")).clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(open_filters_id(), true));
        }
        group_levels_editor(ui, draft, codes);
        gantt_editor(ui, draft);
        network_editor(ui, draft);
        visualizer_editor(ui, draft);
        page_setup_editor(ui, draft);
    });
}

/// Page Setup kept with the layout. File > Print
/// starts from it. Edits the draft only; the layout's own Save routes keep it.
fn page_setup_editor(ui: &mut egui::Ui, draft: &mut Draft) {
    use sam_domain::page_setup::{PageSetup, Part};
    egui::CollapsingHeader::new("Page Setup").id_salt("layout-page-setup").default_open(false).show(ui, |ui| {
        let mut keep = draft.layout.page.is_some();
        if ui.checkbox(&mut keep, "Keep a page setup with this layout").changed() {
            draft.layout.page = keep.then(PageSetup::default);
            keep_version_5(&mut draft.layout);
        }
        if let Some(page) = &mut draft.layout.page {
            crate::planner_print::page_setup(ui, page);
            ui.horizontal(|ui| {
                ui.radio_value(&mut page.part, Part::TableAndChart, "Table and chart");
                ui.radio_value(&mut page.part, Part::TableOnly, "Table only");
                ui.radio_value(&mut page.part, Part::ChartOnly, "Chart only");
            });
            if let Err(e) = page.validate() {
                ui.colored_label(crate::theme::CRITICAL, e);
            }
        } else {
            ui.small("Without one, File > Print starts from SAM's default page setup.");
        }
    });
}

/// Set by View > Activity Network > Activity Network Options so the layout dialog opens with that section expanded.
/// Set by the Layouts window's Filters... button: the dialog frame opens the standard Filters window in its place.
pub(crate) fn open_filters_id() -> egui::Id {
    egui::Id::unique("sam-layouts-open-filters")
}
pub(crate) fn network_options_open_id() -> egui::Id {
    egui::Id::NULL.with("layout-network-options-open")
}

/// Set by View > Bars, View > Time Scale and View > Attachments > Curtain (U2) so the layout dialog opens with its
/// Gantt chart section (bars, timescale, progress spotlight and curtain) expanded.
pub(crate) fn gantt_options_open_id() -> egui::Id {
    egui::Id::NULL.with("layout-gantt-options-open")
}

/// One edit of the Activity Network box fields. An edit starts from the fields the boxes show now (the default four
/// when the layout names none), so the first change never drops a shown field. Returns false when nothing changed.
pub(crate) enum NetworkEdit {
    Move { index: usize, up: bool },
    Remove(usize),
    Add(sam_domain::layouts::NetworkField),
}
pub(crate) fn edit_network_fields(settings: &mut sam_domain::layouts::NetworkSettings, edit: NetworkEdit) -> bool {
    let mut fields = settings.shown_fields();
    let changed = match edit {
        NetworkEdit::Move { index, up } => {
            let other = if up { index.checked_sub(1) } else { Some(index + 1) };
            match other.filter(|&j| j < fields.len() && index < fields.len()) {
                Some(j) => { fields.swap(index, j); true }
                None => false,
            }
        }
        // A box keeps at least one field.
        NetworkEdit::Remove(index) if index < fields.len() && fields.len() > 1 => { fields.remove(index); true }
        NetworkEdit::Remove(_) => false,
        NetworkEdit::Add(field) if !fields.contains(&field) && fields.len() < sam_domain::layouts::MAX_NETWORK_FIELDS => { fields.push(field); true }
        NetworkEdit::Add(_) => false,
    };
    if changed {
        // The default four in their default order are stored as "none named", so the layout stays at its version.
        settings.fields = if fields == sam_domain::layouts::DEFAULT_NETWORK_FIELDS { Vec::new() } else { fields };
    }
    changed
}

/// Activity Network Options (UI-02): the box fields, box spacing and link labels the Activity Network view draws,
/// saved with the layout. Edits the draft only; Preview and Save keep their reviewed route.
/// From the standard help, to be confirmed by the interface inventory.
fn network_editor(ui: &mut egui::Ui, draft: &mut Draft) {
    let open = ui.data_mut(|d| d.remove_temp::<bool>(network_options_open_id())).unwrap_or(false);
    egui::CollapsingHeader::new("Activity Network Options").id_salt("layout-network").default_open(false).open(open.then_some(true)).show(ui, |ui| {
        network_options_body(ui, &mut draft.layout);
    });
}

/// The Activity Network options of a layout: what each activity box shows and how far apart the boxes sit (the reference's
/// Activity Network Options; its own window since r17, layout_windows.rs).
pub(crate) fn network_options_body(ui: &mut egui::Ui, layout: &mut ActivityLayout) {
    use sam_domain::layouts::{NetworkField, NetworkSpacing, MAX_NETWORK_FIELDS};
        let n = &mut layout.network;
        ui.small("What each activity box shows, top to bottom, and how far apart the boxes sit.");
        let shown = n.shown_fields();
        let mut edit = None;
        for (index, field) in shown.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{}. {}", index + 1, field.label()));
                if ui.add_enabled(index > 0, crate::kit::cmd("Up")).with_hint(format!("Move {} up", field.label())).clicked() {
                    edit = Some(NetworkEdit::Move { index, up: true });
                }
                if ui.add_enabled(index + 1 < shown.len(), crate::kit::cmd("Down")).with_hint(format!("Move {} down", field.label())).clicked() {
                    edit = Some(NetworkEdit::Move { index, up: false });
                }
                if ui.add_enabled(shown.len() > 1, crate::kit::cmd("Remove")).with_disabled_hint("A box shows at least one field").with_hint(format!("Remove {}", field.label())).clicked() {
                    edit = Some(NetworkEdit::Remove(index));
                }
            });
        }
        if shown.len() < MAX_NETWORK_FIELDS {
            let label = ui.label("Add box field");
            egui::ComboBox::from_id_salt("network-add-field")
.selected_text("Choose a field")
.show_ui(ui, |ui| {
                    for f in NetworkField::ALL.into_iter().filter(|f| !shown.contains(f)) {
                        if ui.selectable_label(false, f.label()).clicked() {
                            edit = Some(NetworkEdit::Add(f));
                        }
                    }
                })
.response
.labelled_by(label.id);
        }
        if let Some(edit) = edit {
            edit_network_fields(n, edit);
        }
        ui.horizontal(|ui| {
            ui.label("Box spacing");
            for s in NetworkSpacing::ALL {
                ui.radio_value(&mut n.spacing, s, s.label());
            }
        });
        ui.checkbox(&mut n.link_labels, "Show relationship type and lag on each line");
        if ui.add_enabled(!n.is_default(), crate::kit::cmd("Restore network defaults")).clicked() {
            *n = Default::default();
        }
}
/// The IDs a group level of this kind can name: activity codes from `codes`, the rest from the
/// project's custom fields.
fn level_ids(by: GroupBy, codes: &[(String, String)], choices: &crate::column_picker::FieldChoices) -> Vec<(String, String)> {
    if by == GroupBy::Code { codes.to_vec() } else { choices.level_ids(by) }
}
fn group_levels_editor(ui: &mut egui::Ui, draft: &mut Draft, codes: &[(String, String)]) {
    let choices = crate::column_picker::FieldChoices::stashed(ui);
    egui::CollapsingHeader::new("Group levels").id_salt("layout-group-levels").default_open(false).show(ui, |ui| {
        let mut remove = None;
        for (i, level) in draft.layout.group_by.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(format!("Level {}", i + 1));
                egui::ComboBox::from_id_salt(("group-level-by", i))
.selected_text(level.by.label())
.show_ui(ui, |ui| {
                        for by in GroupBy::WITH_FIELDS {
                            ui.selectable_value(&mut level.by, by, by.label());
                        }
                    })
.response
.labelled_by(label.id);
                if level.by.takes_id() {
                    let chosen = level.code.clone().unwrap_or_default();
                    let ids = level_ids(level.by, codes, &choices);
                    let shown = ids.iter().find(|c| c.0 == chosen).map_or("Choose…".to_owned(), |c| c.1.clone());
                    let code_label = ui.label(if level.by == GroupBy::Code { "Code" } else { "Field or code type" });
                    egui::ComboBox::from_id_salt(("group-level-code", i)).selected_text(shown).show_ui(ui, |ui| {
                        for (id, name) in &ids {
                            if ui.selectable_label(chosen == *id, name).clicked() {
                                level.code = Some(id.clone());
                            }
                        }
                    }).response.labelled_by(code_label.id);
                } else {
                    level.code = None;
                }
                if ui.button(format!("Remove level {}", i + 1)).clicked() {
                    remove = Some(i);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut level.descending, format!("Level {} highest first", i + 1));
                ui.checkbox(&mut level.no_totals, format!("Level {} without column totals", i + 1));
                let mut title = level.title.clone().unwrap_or_default();
                crate::dialogs::text_field(ui, &format!("Level {} title (blank for {})", i + 1, level.by.label()), &mut title);
                title.truncate(MAX_TITLE_BYTES);
                level.title = Some(title.trim().to_owned()).filter(|t| !t.is_empty());
                let mut band = level.band_color.clone().unwrap_or_default();
                crate::dialogs::text_field(ui, &format!("Level {} band colour (#RRGGBB)", i + 1), &mut band);
                level.band_color = Some(band.trim().to_owned()).filter(|t| !t.is_empty());
            });
        }
        if let Some(i) = remove {
            draft.layout.group_by.remove(i);
        }
        let label = ui.label("Add group level");
        let mut add = None;
        egui::ComboBox::from_id_salt("add-group-level")
.selected_text("Choose…")
.show_ui(ui, |ui| {
                for by in GroupBy::WITH_FIELDS {
                    if (!by.takes_id() || !level_ids(by, codes, &choices).is_empty()) && draft.layout.group_by.len() < MAX_GROUP_LEVELS && ui.selectable_label(false, by.label()).clicked() {
                        add = Some(by);
                    }
                }
            })
.response
.labelled_by(label.id);
        if let Some(by) = add {
            let code = by.takes_id().then(|| level_ids(by, codes, &choices).first().map(|c| c.0.clone())).flatten();
            draft.layout.group_by.push(GroupLevel::new(by, code));
            draft.layout.grouping = G::None;
        }
        if !draft.layout.group_by.is_empty() {
            ui.small("Group levels replace the single WBS group; remove them to use it again.");
        }
        ui.small("Each group row shows its activity count and totals: durations add up, float shows the lowest value, Start the earliest and Finish the latest, unless a summary rule below says otherwise. Activities with no value are grouped as No value, last.");
        let shown: Vec<C> = draft.layout.columns.clone();
        egui::CollapsingHeader::new("Summary rules").id_salt("layout-summary-rules").default_open(false).show(ui, |ui| {
            for column in shown {
                let offered = GroupTotal::offered_for(column.kind());
                let current = draft.layout.summary_rules.get(&column).copied();
                let default = column.group_total();
                let label = ui.label(column.label());
                egui::ComboBox::from_id_salt(("summary-rule", column.label()))
.selected_text(current.or(default).map_or("none", |t| t.label()))
.show_ui(ui, |ui| {
                        if ui.selectable_label(current.is_none(), format!("Default ({})", default.map_or("none", |t| t.label()))).clicked() {
                            draft.layout.summary_rules.remove(&column);
                        }
                        for rule in offered {
                            if ui.selectable_label(current == Some(rule), rule.label()).clicked() {
                                draft.layout.summary_rules.insert(column, rule);
                            }
                        }
                    })
.response
.labelled_by(label.id);
            }
            draft.layout.summary_rules.retain(|c, _| draft.layout.columns.contains(c));
        });
    });
}

/// The Gantt chart settings of the layout dialog: bars, relationship lines and timescale.
/// The Visualizer section of the layout dialog (INTERFACE-022). Edits the draft only.
fn visualizer_editor(ui: &mut egui::Ui, draft: &mut Draft) {
    use sam_domain::layouts::{BarLabel, VisualizerLaneBy, VisualizerRowSize, VisualizerSort, MAX_VISUALIZER_LANE_LEVEL};
    egui::CollapsingHeader::new("Visualizer").id_salt("layout-visualizer").default_open(false).show(ui, |ui| {
        ui.small("Group headings of this layout become swimlanes; the Gantt bar colors and timescale above draw the chart.");
        let v = &mut draft.layout.visualizer;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut v.gantt_view, false, "Timescaled Logic Diagram");
            ui.selectable_value(&mut v.gantt_view, true, "Gantt");
        });
        let lane_text = |l: Option<u8>| match l {
            None => "Innermost heading".to_owned(),
            Some(0) => "One lane".to_owned(),
            Some(n) => format!("Heading level {n}"),
        };
        let label = ui.label("Swimlane");
        egui::ComboBox::from_id_salt("viz-lane")
.selected_text(lane_text(v.lane_level))
.show_ui(ui, |ui| {
                ui.selectable_value(&mut v.lane_level, None, lane_text(None));
                for n in 0..=MAX_VISUALIZER_LANE_LEVEL {
                    ui.selectable_value(&mut v.lane_level, Some(n), lane_text(Some(n)));
                }
            })
.response
.labelled_by(label.id);
        let label = ui.label("Lanes by");
        egui::ComboBox::from_id_salt("viz-lane-by")
.selected_text(v.lane_by.label())
.show_ui(ui, |ui| {
                for b in VisualizerLaneBy::ALL {
                    ui.selectable_value(&mut v.lane_by, b, b.label());
                }
            })
.response
.labelled_by(label.id);
        let label = ui.label("Order bars in a lane by");
        egui::ComboBox::from_id_salt("viz-sort")
.selected_text(v.sort.label())
.show_ui(ui, |ui| {
                for s in VisualizerSort::ALL {
                    ui.selectable_value(&mut v.sort, s, s.label());
                }
            })
.response
.labelled_by(label.id);
        let label = ui.label("Bar label");
        let names = BarLabel::ALL;
        let mut chosen = v.label();
        egui::ComboBox::from_id_salt("viz-label")
.selected_text(names.iter().find(|(b, _)| *b == chosen).map_or("", |(_, t)| *t))
.show_ui(ui, |ui| {
                for (b, t) in names {
                    ui.selectable_value(&mut chosen, b, t);
                }
            })
.response
.labelled_by(label.id);
        v.labels = (chosen != BarLabel::Name).then_some(chosen);
        let label = ui.label("Row height");
        egui::ComboBox::from_id_salt("viz-size")
.selected_text(v.row_size.label())
.show_ui(ui, |ui| {
                for s in VisualizerRowSize::ALL {
                    ui.selectable_value(&mut v.row_size, s, s.label());
                }
            })
.response
.labelled_by(label.id);
        ui.checkbox(&mut v.critical_only, "Critical activities only");
        ui.checkbox(&mut v.hide_milestones, "Hide milestones");
        let mut links = !v.hide_links;
        if ui.checkbox(&mut links, "Draw relationship lines").changed() {
            v.hide_links = !links;
        }
        let mut summary = !v.hide_lane_summary;
        if ui.checkbox(&mut summary, "Draw each lane's summary span").changed() {
            v.hide_lane_summary = !summary;
        }
        use sam_domain::layouts::{CurtainFill, VisualizerCurtain, MAX_VISUALIZER_CURTAINS};
        ui.collapsing("Curtains", |ui| {
            let mut remove = None;
            for (index, curtain) in v.curtains.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut curtain.visible, "Display curtain");
                        if ui.add(crate::kit::cmd("Remove")).clicked() {
                            remove = Some(index);
                        }
                    });
                    ui.horizontal(|ui| { crate::dialogs::date_field(ui, "Start date", &mut curtain.dates.from, crate::date_picker::Kind::Date); });
                    let mut finish = curtain.dates.to.take().unwrap_or_default();
                    ui.horizontal(|ui| { crate::dialogs::date_field(ui, "Finish date (blank uses data date)", &mut finish, crate::date_picker::Kind::Date); });
                    curtain.dates.to = (!finish.is_empty()).then_some(finish);
                    crate::dialogs::text_field(ui, "Color (#RRGGBB)", &mut curtain.color);
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut curtain.fill, CurtainFill::Solid, "Solid");
                        ui.selectable_value(&mut curtain.fill, CurtainFill::Stripes, "Stripes");
                    });
                });
                crate::kit::rule(ui);
            }
            if let Some(index) = remove {
                v.curtains.remove(index);
            }
            ui.add_enabled_ui(v.curtains.len() < MAX_VISUALIZER_CURTAINS, |ui| {
                if ui.add(crate::kit::cmd("Add curtain")).clicked() {
                    v.curtains.push(VisualizerCurtain::default());
                }
                if let Some(dates) = &draft.layout.gantt.curtain
                    && ui.add(crate::kit::cmd("Copy Activities Gantt curtain")).clicked()
                {
                    v.curtains.push(VisualizerCurtain { dates: dates.clone(), ..VisualizerCurtain::default() });
                }
            });
        });
        // Templates live in files of their own, apart from any layout.
        crate::kit::rule(ui);
        let key = ui.id().with("viz-template");
        let (mut path, mut name, mut note, mut incoming): (_, _, _, Option<sam_domain::layouts::VisualizerTemplate>) =
            ui.data_mut(|d| d.get_temp::<(String, String, String, Option<sam_domain::layouts::VisualizerTemplate>)>(key)).unwrap_or_default();
        ui.small("Visualizer template: these settings in a .json file of their own, to load into another layout.");
        crate::dialogs::text_field(ui, "Template name", &mut name);
        crate::dialogs::text_field(ui, "Template file", &mut path);
        ui.horizontal(|ui| {
            if ui.add(crate::kit::cmd("Save template")).clicked() {
                note = crate::visualizer_template::save(&path, &name, v).unwrap_or_else(|e| e);
            }
            if ui.add(crate::kit::cmd("Preview template")).clicked() {
                incoming = None;
                note = match crate::visualizer_template::load(&path) {
                    Ok(template) => {
                        incoming = Some(template);
                        String::new()
                    }
                    Err(e) => e,
                };
            }
        });
        if !note.is_empty() {
            ui.small(&note);
        }
        if let Some(template) = &incoming {
            let mode = if template.settings.gantt_view { "Gantt" } else { "Timescaled Logic Diagram" };
            ui.label(format!("{} · {mode} · {} curtain(s)", template.name, template.settings.curtains.len()));
            for curtain in &template.settings.curtains {
                let finish = curtain.dates.to.as_deref().map_or_else(|| "Data date".into(), crate::rate_display::date);
                let visibility = if curtain.visible { "shown" } else { "hidden" };
                ui.small(format!("{} to {finish} · {} · {} · {visibility}", crate::rate_display::date(&curtain.dates.from), curtain.color, match curtain.fill { sam_domain::layouts::CurtainFill::Solid => "solid", sam_domain::layouts::CurtainFill::Stripes => "stripes" }));
            }
            if ui.add(crate::kit::cmd("Use template")).clicked() {
                *v = incoming.take().expect("template preview").settings;
            }
        }
        ui.data_mut(|d| d.insert_temp(key, (path, name, note, incoming)));
    });
}
pub(crate) fn gantt_editor(ui: &mut egui::Ui, draft: &mut Draft) {
    use sam_domain::layouts::{TimescaleFormat, TimescaleInterval};
    let open = ui.data_mut(|d| d.remove_temp::<bool>(gantt_options_open_id())).unwrap_or(false);
    egui::CollapsingHeader::new("Gantt chart").id_salt("layout-gantt").default_open(false).open(open.then_some(true)).show(ui, |ui| {
        bars_editor(ui, &mut draft.layout, false, None);
        let lines = draft.layout.gantt.relationship_lines;
        let label = ui.label("Relationship lines");
        egui::ComboBox::from_id_salt("gantt-lines")
.selected_text(match lines { None => "Follow View menu", Some(true) => "Shown", Some(false) => "Hidden" })
.show_ui(ui, |ui| {
                ui.selectable_value(&mut draft.layout.gantt.relationship_lines, None, "Follow View menu");
                ui.selectable_value(&mut draft.layout.gantt.relationship_lines, Some(true), "Shown");
                ui.selectable_value(&mut draft.layout.gantt.relationship_lines, Some(false), "Hidden");
            })
.response
.labelled_by(label.id);
        let mut distinguish = draft.layout.gantt.driving_lines != Some(false);
        if ui.checkbox(&mut distinguish, "Draw non-driving lines thin and dashed (when the schedule knows which links drive)").changed() {
            draft.layout.gantt.driving_lines = if distinguish { None } else { Some(false) };
        }
        // The standard Bars dialog opens Bar Chart Options from its Options... button: it sits with the Bars list's
        // buttons.
        let scale = &mut draft.layout.gantt.timescale;
        // The standard Time Scale Date Interval: its pairs set both tiers; SAM's own interval stays the choice when
        // none is picked. The 25.12 release's whole list: Day/Shift and Day/Hour divide the day, the Financial Period
        // pairs show the Financial Period Calendar's periods.
        let label = ui.label("Date Interval");
        egui::ComboBox::from_id_salt("gantt-date-interval")
.selected_text(scale.tiers.map_or("Automatic", sam_domain::layouts::TimescaleTiers::label))
.show_ui(ui, |ui| {
                ui.selectable_value(&mut scale.tiers, None, "Automatic");
                for t in sam_domain::layouts::TimescaleTiers::COMPAT_LIST {
                    ui.selectable_value(&mut scale.tiers, Some(t), t.label());
                }
            })
.response
.labelled_by(label.id);
        timescale_calendars_and_font(ui, &mut draft.layout.gantt.timescale);
        if draft.layout.gantt.timescale.uses_version_5() {
            keep_version_5(&mut draft.layout);
        }
        let scale = &mut draft.layout.gantt.timescale;
        let pair = scale.tiers.is_some();
        // A Date Interval pair decides the tiers and their labels, so these two are off while one is chosen.
        ui.add_enabled_ui(!pair, |ui| {
            let label = ui.label("Timescale interval");
            egui::ComboBox::from_id_salt("gantt-interval")
.selected_text(scale.interval.label())
.show_ui(ui, |ui| {
                    for i in TimescaleInterval::ALL {
                        ui.selectable_value(&mut scale.interval, i, i.label());
                    }
                })
.response
.labelled_by(label.id);
            let label = ui.label("Timescale date format");
            egui::ComboBox::from_id_salt("gantt-format")
.selected_text(scale.date_format.label())
.show_ui(ui, |ui| {
                    for f in TimescaleFormat::ALL {
                        ui.selectable_value(&mut scale.date_format, f, f.label());
                    }
                })
.response
.labelled_by(label.id);
        });
        for (name, value) in [("Timescale Start", &mut scale.start), ("Timescale Finish", &mut scale.finish)] {
            let mut text = value.clone().unwrap_or_default();
            // The standard date-range box: the button offers PS, PF, DD, CD, CW, CM and Custom Date...
            ui.horizontal(|ui| {
                let caption = ui.label(name);
                ui.add(crate::date_picker::DateEdit::new(&mut text, crate::date_picker::Kind::Date).name(name).relative_dates()).labelled_by(caption.id);
            });
            *value = Some(text).filter(|t| !t.trim().is_empty()).map(|t| t.trim().to_owned());
        }
        for (name, band) in [("Progress spotlight", &mut draft.layout.gantt.spotlight), ("Curtain", &mut draft.layout.gantt.curtain)] {
            let mut on = band.is_some();
            ui.checkbox(&mut on, name);
            if !on {
                *band = None;
                continue;
            }
            let b = band.get_or_insert_with(Default::default);
            ui.horizontal(|ui| { crate::dialogs::date_field(ui, &format!("{name} from (YYYY-MM-DD)"), &mut b.from, crate::date_picker::Kind::Date); });
            let mut to = b.to.clone().unwrap_or_default();
            ui.horizontal(|ui| { crate::dialogs::date_field(ui, &format!("{name} to (YYYY-MM-DD, empty is the Data Date)"), &mut to, crate::date_picker::Kind::Date); });
            b.to = Some(to).filter(|t| !t.trim().is_empty()).map(|t| t.trim().to_owned());
        }
        let mut zoom = draft.layout.gantt.zoom_percent.map(|p| p.to_string()).unwrap_or_default();
        crate::dialogs::text_field(ui, "Saved zoom percent (25 to 1600; 100 is natural)", &mut zoom);
        draft.layout.gantt.zoom_percent = zoom.trim().parse::<u16>().ok();
        gantt_attachments_editor(ui, &mut draft.layout);
        if ui.add(crate::kit::cmd("Reset Gantt settings")).clicked() {
            draft.layout.gantt = sam_domain::layouts::GanttSettings::default();
        }
        if draft.layout.uses_version_4() {
            draft.layout.version = draft.layout.version.max(sam_domain::layouts::GANTT_VERSION);
        }
        ui.small("The baseline bar uses the project's baseline. Settings are saved with the layout and change no project data.");
    });
}

/// What the Gantt section offers from the project and the workspace: notebook topics for bar labels, the
/// Resource Shifts for the time scale's Shift Calendar and the financial period calendars for its Financial Period
/// Calendar, as (ID, name).
#[derive(Clone, Debug, Default)]
pub(crate) struct ChartChoices {
    pub topics: Vec<String>,
    pub shifts: Vec<(String, String)>,
    pub calendars: Vec<(String, String)>,
}
pub(crate) fn chart_choices_id() -> egui::Id {
    egui::Id::new("layout-chart-choices")
}

enum BarAction {
    Add,
    Delete,
    Move(usize, usize),
    Retime(sam_domain::layouts::BarKind, sam_domain::layouts::BarKind),
    Default,
}

/// One bar's edited settings into the layout: the earlier seven written whole once anything changes (as before, so a
/// changed bar stays version 4 content), the standard name, Bar Style and notebook label only where they changed.
fn write_bar(g: &mut sam_domain::layouts::GanttSettings, kind: sam_domain::layouts::BarKind, before: &sam_domain::layouts::ResolvedBar, set: &sam_domain::layouts::ResolvedBar) {
    let e = g.bars.entry(kind).or_default();
    e.show = Some(set.show);
    e.color = Some(set.color.clone());
    e.row = Some(set.row);
    e.label = Some(set.label);
    e.label_side = Some(set.label_side);
    e.shape = Some(set.shape);
    e.filter = Some(set.filter);
    if set.name != before.name {
        let name = set.name.trim();
        e.name = (!name.is_empty() && name != kind.label()).then(|| name.to_owned());
    }
    if set.middle_shape != before.middle_shape {
        e.middle_shape = Some(set.middle_shape);
    }
    if set.pattern != before.pattern {
        e.pattern = Some(set.pattern);
    }
    if set.start != before.start {
        e.start = Some(set.start.clone().unwrap_or_default());
    }
    if set.end != before.end {
        e.end = Some(set.end.clone().unwrap_or_default());
    }
    if set.notebook != before.notebook {
        e.notebook = set.notebook.clone();
    }
    if set.extra_labels != before.extra_labels {
        e.extra_labels = set.extra_labels.clone();
    }
    // The standard Bar Settings tab: kept only once changed, so a layout keeps following the kind's default.
    if set.group_band != before.group_band {
        e.group_band = Some(set.group_band);
    }
    if set.when_collapsed != before.when_collapsed {
        e.when_collapsed = Some(set.when_collapsed);
    }
    if set.neck_calendar != before.neck_calendar {
        e.neck_calendar = Some(set.neck_calendar);
    }
    if set.neck_activity != before.neck_activity {
        e.neck_activity = Some(set.neck_activity);
    }
}

/// The standard Bars dialog inside the Gantt section: the layout's bars in their list order with Display, Name,
/// Timescale, User Start Date, User Finish Date, Filter and Preview (the standard seven columns, C06 c06-bars-projopen;
/// Style (Shape, Color and Pattern of its start, bar and finish; its row and name), Bar Settings (Grouping Band) and
/// Bar Labels below, the standard three tabs.
/// `commands` (the View > Bars window: OK, Cancel, Apply) heads the button column, which then ends with Help, in the standard
pub(crate) fn bars_editor(ui: &mut egui::Ui, layout: &mut ActivityLayout, offer_copy: bool, mut commands: Option<&mut dyn FnMut(&mut egui::Ui)>) -> bool {
    use crate::grid_role::GridRole;
    let mut copy_from = false;
    use sam_domain::layouts::{BarEnd, BarKind, BarLabel, BarRow, LabelSide, DEFAULT_BAR_ORDER, COMPAT_BAR_SHAPES, COMPAT_END_SHAPES, COMPAT_PATTERNS};
    let choices = ui.data(|d| d.get_temp::<ChartChoices>(chart_choices_id())).unwrap_or_default();
    let picked_id = egui::Id::new("layout-gantt-bar-picked");
    let tab_id = egui::Id::new("layout-gantt-bar-tab");
    let list = layout.gantt.bar_list();
    let mut picked: BarKind = ui.data(|d| d.get_temp::<BarKind>(picked_id)).filter(|k| list.contains(k)).or(list.first().copied()).unwrap_or(BarKind::Planned);
    let mut action = None;
    let mut options_changed = false;
    // The Bars window's frame already shows its title.
    if commands.is_none() {
        crate::theme::heading(ui, "Bars");
    }
    // The reference's Bars window: the bars grid in a frame of eight rows at the left, the command
    // column at the right (OK, Cancel | Apply | Add, Delete | Copy From... | Shift up, Shift down | Options... | Default | Help);
    // the cells are narrow enough that the window and its column fit a small screen.
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = crate::kit::COLUMN_GAP;
        // The reference's arrangement: the bars grid and under it the Bar Style, Bar Settings and Bar Labels tabs at the left, the
        // command column beside them both, so no band of empty space opens under the grid.
        ui.vertical(|ui| {
        // The grid keeps to the room the window leaves left of the command column and scrolls sideways past it (the
        // reference cuts its narrow cells), so the column always stands in the window.
        // The dialog body is the screen less the frame's margins and the frame's own column room (dialogs::dialog_room, about 170
        // points); the grid leaves this window's column and its gap inside that.
        // 11): the bars as the reference's table, flat cells at the kit's row height with the table's lines, each column as wide
        // as its heading or its widest value; the table scrolls sideways inside the room the window leaves the command column.
        let timescales: Vec<&str> = DEFAULT_BAR_ORDER.iter().map(|k| k.label()).collect();
        let names: Vec<String> = list.iter().map(|k| layout.gantt.resolved(*k).name).collect();
        let filters: Vec<&str> = sam_domain::layouts::BarFilter::ALL.iter().map(|f| f.label()).collect();
        let drop = ui.spacing().icon_width + ui.spacing().item_spacing.x;
        let widen = |mut c: crate::kit::Col<'static>, by: f32| {
            c.width += by;
            c
        };
        let cols = [
            crate::kit::Col::fit(ui, "Display", [""; 0]),
            crate::kit::Col::fit(ui, "Name", names.iter().map(String::as_str)),
            widen(crate::kit::Col::fit(ui, "Timescale", timescales.iter().copied()), drop),
            crate::kit::Col::fit(ui, "User Start Date", [""; 0]),
            crate::kit::Col::fit(ui, "User Finish Date", [""; 0]),
            widen(crate::kit::Col::fit(ui, "Filter", filters.iter().copied()), drop),
            crate::kit::Col::fit(ui, "Preview", ["Remaining Level of Effort"]),
        ];
        let bar_w = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin + ui.spacing().scroll.bar_outer_margin;
        // The room the window gives the dialog's body, not the body's text measure (dialogs::TEXT_MEASURE): the grid is as wide
        // as its columns while the window has room for them (r18 walk: at the text measure it showed three columns).
        let here = crate::dialogs::dialog_room(ui).x.min(ui.ctx().content_rect().width()) - crate::kit::COLUMN_W - crate::kit::COLUMN_GAP - 2. * crate::layout::SP_SM;
        let table_w = crate::kit::cols_width(&cols) + bar_w;
        let room = if here.is_finite() && here > 0. { table_w.min(here) } else { table_w };
        egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).fill(crate::theme::CANVAS).show(ui, |ui| {
            ui.set_width(room);
            ui.spacing_mut().item_spacing = egui::vec2(0., 0.);
            let original = crate::theme::solid_bars(ui);
            egui::ScrollArea::both()
.id_salt("layout-gantt-bars")
.max_height(crate::kit::ROW_H * 9.)
.max_width(room)
.auto_shrink([false, true])
.show(ui, |ui| {
                    ui.set_style(original);
                    ui.spacing_mut().item_spacing = egui::vec2(0., 0.);
                    crate::kit::heading_band(ui, &cols);
                    for &kind in &list {
                        let g = &mut layout.gantt;
                        let before = g.resolved(kind);
                        let mut set = before.clone();
                        // The standard Timescale column: the dates the bar spans. A kind the list does not have may take its place; a bar
                        // added with Add names the timescale whose dates it spans, one of SAM's twelve (it keeps its own slot).
                        let source = g.bars.get(&kind).and_then(|s| s.timescale).unwrap_or(BarKind::Planned);
                        let mut chosen_source = source;
                        let mut timescale = kind;
                        let mut name_picked = false;
                        let row = crate::kit::table_row(ui, &cols, picked == kind, |ui, c| match c {
                            0 => {
                                crate::kit::cell_check(ui, &mut set.show, &format!("{} bar", kind.label()));
                            }
                            1 => {
                                // The standard Name column is edited in the list itself; clicking it chooses the bar to style.
                                let r = ui
.add(egui::TextEdit::singleline(&mut set.name).frame(egui::Frame::NONE).desired_width(ui.available_width()))
.accessible_name(format!("Name of the {} bar", kind.label()));
                                name_picked |= r.clicked() || r.gained_focus();
                            }
                            2 => {
                                egui::ComboBox::from_id_salt(("gantt-bar-timescale", kind as u8))
.width(ui.available_width())
.selected_text(if kind.is_extra() { source.label() } else { kind.label() })
.show_ui(ui, |ui| {
                                        if kind.is_extra() {
                                            for other in DEFAULT_BAR_ORDER {
                                                ui.selectable_value(&mut chosen_source, other, other.label());
                                            }
                                        } else {
                                            ui.selectable_value(&mut timescale, kind, kind.label());
                                            for other in DEFAULT_BAR_ORDER.into_iter().filter(|k| !list.contains(k)) {
                                                ui.selectable_value(&mut timescale, other, other.label());
                                            }
                                        }
                                    })
.response
.accessible_name(format!("Timescale of the {} bar", kind.label()));
                            }
                            3 | 4 => {
                                // The standard User Start Date and User Finish Date: a bar on a custom timescale names its own date
                                // fields; every timescale SAM draws has its dates, so the cells stay blank as expected.
                                ui.weak("").on_hover_text("This bar uses the dates of its timescale");
                            }
                            5 => {
                                egui::ComboBox::from_id_salt(("gantt-filter", kind as u8))
.width(ui.available_width())
.selected_text(set.filter.label())
.show_ui(ui, |ui| {
                                        for v in sam_domain::layouts::BarFilter::ALL {
                                            ui.selectable_value(&mut set.filter, v, v.label());
                                        }
                                    })
.response
.with_hint(format!("Which activities get the {} bar", kind.label()))
.accessible_name("Gantt filter");
                            }
                            _ => {
                                // The standard Preview column: the bar in its style (the legend's picture), across the cell.
                                let (preview, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.), egui::Sense::hover());
                                crate::bar_chart_options::paint_bar_sample(ui.painter(), preview, &set);
                            }
                        });
                        if row.clicked() || name_picked {
                            picked = kind;
                        }
                        if timescale != kind {
                            action = Some(BarAction::Retime(kind, timescale));
                        }
                        if chosen_source != source {
                            g.bars.entry(kind).or_default().timescale = Some(chosen_source);
                        }
                        if set != before {
                            write_bar(g, kind, &before, &set);
                        }
                    }
                });
        });
        ui.add_space(crate::layout::SP_SM);
        let g = &mut layout.gantt;
        // The tabs' rows keep to the same room as the grid and scroll sideways past it, so the column stays in the window.
        egui::ScrollArea::horizontal().id_salt("bars-tab-body").max_width(room + 2. * crate::layout::SP_SM).show(ui, |ui| {
    // The page as wide as the grid over it (window rule 13; it stopped at its own content).
    ui.set_min_width(room);
    // The picked bar's Bar Style, Bar Settings and Bar Labels (the standard three tabs under the list, C06).
    let mut tab: usize = ui.data(|d| d.get_temp::<u8>(tab_id)).unwrap_or(0) as usize;
    let kind = picked;
    let before = g.resolved(kind);
    let mut set = before.clone();
    let color = crate::gantt_bars::parse_color(&set.color);
    // Window rule 12: Bar Style, Bar Settings and Bar Labels as one framed page under their tabs (they sat loose under the tab
    // buttons).
    crate::kit::tab_page(ui, &["Bar Style", "Bar Settings", "Bar Labels"], &mut tab, |ui, tab| {
        if tab == 0 {
            crate::layout::form_grid("layout-gantt-bar-style").num_columns(4).show(ui, |ui| {
                ui.label("");
                crate::theme::strong(ui, "Start");
                crate::theme::strong(ui, "Bar");
                crate::theme::strong(ui, "Finish");
                ui.end_row();
                ui.label("Shape");
                let mut start = set.start.clone().unwrap_or_default();
                crate::bar_style::code_combo(ui, ("gantt-start-shape", kind as u8), &format!("Start shape of the {} bar", kind.label()), &COMPAT_END_SHAPES, &mut start.shape, crate::bar_style::Sample::End, crate::bar_style::end_shape_words, color);
                crate::bar_style::code_combo(ui, ("gantt-bar-shape", kind as u8), &format!("Shape of the {} bar", kind.label()), &COMPAT_BAR_SHAPES, &mut set.middle_shape, crate::bar_style::Sample::Bar, crate::bar_style::bar_shape_words, color);
                let mut end = set.end.clone().unwrap_or_default();
                crate::bar_style::code_combo(ui, ("gantt-end-shape", kind as u8), &format!("Finish shape of the {} bar", kind.label()), &COMPAT_END_SHAPES, &mut end.shape, crate::bar_style::Sample::End, crate::bar_style::end_shape_words, color);
                ui.end_row();
                ui.label("Color");
                let mut start_color = start.color.clone().unwrap_or_else(|| set.color.clone());
                if crate::compat_pickers::color_button_hex(ui, ("gantt-start-color", kind as u8), &format!("Start color of the {} bar", kind.label()), &mut start_color).changed() {
                    start.color = Some(start_color);
                }
                // The standard Bars > Bar Style colour button: the Windows Color dialog.
                crate::compat_pickers::color_button_hex(ui, ("gantt-bar-color", kind as u8), &format!("{} bar color", kind.label()), &mut set.color);
                let mut end_color = end.color.clone().unwrap_or_else(|| set.color.clone());
                if crate::compat_pickers::color_button_hex(ui, ("gantt-end-color", kind as u8), &format!("Finish color of the {} bar", kind.label()), &mut end_color).changed() {
                    end.color = Some(end_color);
                }
                ui.end_row();
                ui.label("Pattern");
                crate::bar_style::code_combo(ui, ("gantt-start-pattern", kind as u8), &format!("Start pattern of the {} bar", kind.label()), &COMPAT_PATTERNS, &mut start.pattern, crate::bar_style::Sample::Pattern, crate::bar_style::pattern_words, color);
                crate::bar_style::code_combo(ui, ("gantt-bar-pattern", kind as u8), &format!("Pattern of the {} bar", kind.label()), &COMPAT_PATTERNS, &mut set.pattern, crate::bar_style::Sample::Pattern, crate::bar_style::pattern_words, color);
                crate::bar_style::code_combo(ui, ("gantt-end-pattern", kind as u8), &format!("Finish pattern of the {} bar", kind.label()), &COMPAT_PATTERNS, &mut end.pattern, crate::bar_style::Sample::Pattern, crate::bar_style::pattern_words, color);
                ui.end_row();
                let none = BarEnd::default();
                set.start = if start == none && before.start.is_none() { None } else { Some(start) };
                set.end = if end == none && before.end.is_none() { None } else { Some(end) };
                // The standard Row spinner (1 is the first row): SAM draws a bar on its top, middle or bottom row.
                let caption = ui.label("Row");
                let mut row = match set.row { BarRow::Top => 1u8, BarRow::Middle => 2, BarRow::Bottom => 3 };
                ui.add(egui::DragValue::new(&mut row).range(1..=3)).labelled_by(caption.id).with_hint(format!("Row of the {} bar (1 is the top row)", kind.label()));
                set.row = match row { 1 => BarRow::Top, 2 => BarRow::Middle, _ => BarRow::Bottom };
                ui.end_row();
            })
.as_grid(ui, "Bar Style");
        } else if tab == 1 {
            // The standard Bar Settings.
            crate::layout::section(ui, "Grouping Band Settings", |ui| {
                ui.checkbox(&mut set.when_collapsed, "Show bar when collapsed")
.with_hint(format!("Keep the {} bar on a grouping band while the band is collapsed", set.name));
                ui.checkbox(&mut set.group_band, "Show bar for grouping bands")
.with_hint(format!("Draw the {} bar on each grouping band too, across the activities under it", set.name));
            });
            // The standard Bar Necking Settings (Activities window; probe picture pic-bars-bar-settings-tab.png): both off by default.
            crate::layout::section(ui, "Bar Necking Settings", |ui| {
                ui.checkbox(&mut set.neck_calendar, "Calendar nonwork time")
.with_hint(format!("Draw the {} bar thin across the activity calendar's nonwork days", set.name));
                ui.checkbox(&mut set.neck_activity, "Activity nonwork intervals")
.with_hint(format!("Draw the {} bar thin across the activity's suspended time", set.name));
            });
        } else {
            bar_labels_grid(ui, kind, &mut set, &choices.topics);
        }
    });
    ui.data_mut(|d| d.insert_temp(tab_id, tab as u8));
    if set != before {
        write_bar(g, kind, &before, &set);
    }
        });
        });
        ui.vertical(|ui| {
            // The one command column width (kit::COLUMN_W), groups a gap apart.
            ui.set_width(crate::kit::COLUMN_W);
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
                if let Some(commands) = commands.as_mut() {
                    commands(ui);
                }
                ui.add_space(crate::layout::SP_SM);
                let unlisted = DEFAULT_BAR_ORDER.iter().chain(BarKind::EXTRA.iter()).any(|k| !list.contains(k));
                if ui.add_enabled(unlisted, crate::kit::cmd("Add")).with_disabled_hint("The list holds every bar SAM can add").clicked() {
                    action = Some(BarAction::Add);
                }
                if ui.add_enabled(list.len() > 1, crate::kit::cmd("Delete")).with_hint("Delete the chosen bar from this layout").clicked() {
                    action = Some(BarAction::Delete);
                }
                ui.add_space(crate::layout::SP_SM);
                if offer_copy && ui.add(crate::kit::cmd("Copy From...")).with_hint("Copy the bars of another layout into this list").clicked() {
                    copy_from = true;
                }
                ui.add_space(crate::layout::SP_SM);
                let at = list.iter().position(|k| *k == picked).unwrap_or(0);
                if ui.add_enabled(list.len() > 1, crate::kit::cmd("Shift up")).with_hint("Draw the chosen bar earlier (under the bars after it)").clicked() && at > 0 {
                    action = Some(BarAction::Move(at, at - 1));
                }
                if ui.add_enabled(list.len() > 1, crate::kit::cmd("Shift down")).with_hint("Draw the chosen bar later (over the bars before it)").clicked() && at + 1 < list.len() {
                    action = Some(BarAction::Move(at, at + 1));
                }
                ui.add_space(crate::layout::SP_SM);
                options_changed = crate::bar_chart_options::options_button(ui, &mut layout.gantt);
                ui.add_space(crate::layout::SP_SM);
                if ui.add(crate::kit::cmd("Default")).with_hint("Back to SAM's default bars").clicked() {
                    action = Some(BarAction::Default);
                }
                if commands.is_some() {
                    ui.add_space(crate::layout::SP_SM);
                    crate::dialog_help::column_button(ui, "dlg-layouts", egui::Vec2::ZERO);
                }
            });
        });
    });
    let g = &mut layout.gantt;
    if let Some(action) = action {
        let mut order = list.clone();
        match action {
            BarAction::Add => {
                if let Some(new) = DEFAULT_BAR_ORDER.into_iter().chain(BarKind::EXTRA).find(|k| !list.contains(k)) {
                    let at = order.iter().position(|k| *k == picked).map_or(order.len(), |i| i + 1);
                    order.insert(at, new);
                    picked = new;
                }
            }
            BarAction::Delete => {
                if let Some(at) = order.iter().position(|k| *k == picked) {
                    order.remove(at);
                    g.bars.remove(&picked);
                    picked = order.get(at).or(order.last()).copied().unwrap_or(BarKind::Planned);
                }
            }
            BarAction::Move(a, b) => order.swap(a, b),
            BarAction::Retime(old, new) => {
                if let Some(at) = order.iter().position(|k| *k == old) {
                    order[at] = new;
                }
                if let Some(s) = g.bars.remove(&old) {
                    g.bars.insert(new, s);
                }
                picked = new;
            }
            BarAction::Default => {
                g.bars.clear();
                order = DEFAULT_BAR_ORDER.to_vec();
                picked = DEFAULT_BAR_ORDER[0];
            }
        }
        // The list back in SAM's own order keeps no list of its own.
        g.order = if order == DEFAULT_BAR_ORDER.to_vec() { Vec::new() } else { order };
    }
    ui.data_mut(|d| d.insert_temp(picked_id, picked));
    if options_changed || layout.uses_version_5() {
        keep_version_5(layout);
    }
    copy_from
}

/// The standard Bar Labels grid: one row per label of the chosen bar, each with a Position and a Label field (a
/// notebook topic is offered for the first), with Add and Delete. The first row is the bar's own label; the rest are
/// kept as its further labels, so the grid round-trips through the layout.
fn bar_labels_grid(ui: &mut egui::Ui, kind: sam_domain::layouts::BarKind, set: &mut sam_domain::layouts::ResolvedBar, topics: &[String]) {
    use crate::grid_role::GridRole;
    use sam_domain::layouts::{BarLabel, BarLabelEntry, LabelSide, MAX_EXTRA_LABELS};
    #[derive(Clone, PartialEq)]
    struct Entry {
        side: LabelSide,
        field: BarLabel,
        topic: Option<String>,
    }
    let mut entries: Vec<Entry> = Vec::new();
    if set.label != BarLabel::None || set.notebook.is_some() {
        entries.push(Entry { side: set.label_side, field: set.label, topic: set.notebook.clone() });
    }
    entries.extend(set.extra_labels.iter().map(|e| Entry { side: e.position, field: e.field, topic: None }));
    let picked_id = egui::Id::new(("layout-gantt-bar-label-picked", kind as u8));
    let mut picked: usize = ui.data(|d| d.get_temp(picked_id)).unwrap_or(0);
    picked = picked.min(entries.len().saturating_sub(1));
    let mut remove = None;
    let mut add = false;
    crate::layout::table_grid(("layout-gantt-bar-labels", kind as u8)).num_columns(3).striped(true).show(ui, |ui| {
        crate::theme::strong(ui, "#");
        crate::theme::strong(ui, "Position");
        crate::theme::strong(ui, "Label");
        ui.end_row();
        for (i, e) in entries.iter_mut().enumerate() {
            if crate::file_grid::cell(ui, picked == i, (i + 1).to_string()).with_hint("Choose the label").clicked() {
                picked = i;
            }
            egui::ComboBox::from_id_salt(("gantt-label-side", kind as u8, i))
.selected_text(e.side.label())
.show_ui(ui, |ui| {
                    for (v, t) in LabelSide::ALL {
                        ui.selectable_value(&mut e.side, v, t);
                    }
                })
.response
.accessible_name(format!("Position of label {} of the {} bar", i + 1, kind.label()));
            let shown = match &e.topic {
                Some(topic) => format!("Notebook: {topic}"),
                None => e.field.label().to_owned(),
            };
            egui::ComboBox::from_id_salt(("gantt-label-field", kind as u8, i))
.selected_text(shown)
.show_ui(ui, |ui| {
                    for (v, t) in BarLabel::ALL.into_iter().filter(|(v, _)| *v != BarLabel::None) {
                        if ui.selectable_label(e.topic.is_none() && e.field == v, t).clicked() {
                            e.field = v;
                            e.topic = None;
                        }
                    }
                    if i == 0 {
                        for topic in topics {
                            if ui.selectable_label(e.topic.as_ref() == Some(topic), format!("Notebook: {topic}")).clicked() {
                                e.topic = Some(topic.clone());
                                e.field = BarLabel::None;
                            }
                        }
                    }
                })
.response
.accessible_name(format!("Label {} of the {} bar", i + 1, kind.label()));
            ui.end_row();
        }
    })
.as_grid(ui, "Bar Labels");
    ui.horizontal(|ui| {
        if ui.add_enabled(entries.len() <= MAX_EXTRA_LABELS, crate::kit::cmd("Add")).with_hint("Add a label to the bar").clicked() {
            add = true;
        }
        if ui.add_enabled(!entries.is_empty(), crate::kit::cmd("Delete")).with_hint("Delete the chosen label").clicked() {
            remove = Some(picked);
        }
    });
    if add {
        let side = LabelSide::ALL.iter().map(|(v, _)| *v).find(|v| !entries.iter().any(|e| e.side == *v)).unwrap_or(LabelSide::Right);
        entries.push(Entry { side, field: BarLabel::Name, topic: None });
        picked = entries.len() - 1;
    }
    if let Some(i) = remove {
        entries.remove(i);
        picked = i.saturating_sub(1);
    }
    ui.data_mut(|d| d.insert_temp(picked_id, picked));
    match entries.split_first() {
        Some((first, rest)) => {
            set.label = first.field;
            set.label_side = first.side;
            set.notebook = first.topic.clone();
            set.extra_labels = rest.iter().map(|e| BarLabelEntry { position: e.side, field: e.field }).collect();
        }
        None => {
            set.label = BarLabel::None;
            set.notebook = None;
            set.extra_labels.clear();
        }
    }
}

/// The Time Scale's Shift Calendar and Financial Period Calendar (each offered while its pair is chosen, as asks for
/// it), and its Font & Color (the standard AaBbYyZz button with the Windows Font dialog, a background colour, and Default Font,
pub(crate) fn timescale_calendars_and_font(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale) {
    timescale_calendars(ui, scale);
    timescale_font(ui, scale);
}

/// view-time-scale): each is the standard edit box with a "..." button (TCDBEditButton) showing the chosen calendar's name; the
/// button lists the choices. Each is offered while its pair is chosen.
pub(crate) fn timescale_calendars(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale) {
    calendar_rows(ui, scale, false, true);
}

/// The same two boxes as rows of a two-column grid (label, box), enabled only while `enabled` (the standard Time Scale window
pub(crate) fn timescale_calendar_cells(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale, enabled: bool) {
    calendar_rows(ui, scale, true, enabled);
}

fn calendar_rows(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale, grid: bool, enabled: bool) {
    use sam_domain::layouts::LowerTier;
    let choices = ui.data(|d| d.get_temp::<ChartChoices>(chart_choices_id())).unwrap_or_default();
    let lower = scale.tiers.map(|t| t.lower());
    // only where the interval draws from the calendar.
    for (caption, value, options, uses, hint) in [
        ("Financial Period Calendar", &mut scale.financial_calendar, &choices.calendars, lower == Some(LowerTier::FinancialPeriod), "The project has no financial period calendar; the upper tier alone is drawn."),
        ("Shift Calendar", &mut scale.shift_calendar, &choices.shifts, lower == Some(LowerTier::Shift), "The project has no resource shifts; Day/Shift draws one period a day."),
    ] {
        let on = enabled;
        let mut row = |ui: &mut egui::Ui, label: egui::Response| {
            let shown = value.as_ref().and_then(|id| options.iter().find(|(i, _)| i == id)).map_or_else(|| "None".to_owned(), |(_, n)| n.clone());
            ui.add_enabled_ui(on, |ui| {
                crate::compat_fields::shown_field(ui, &shown, caption, 150.).labelled_by(label.id);
                ui.menu_button("...", |ui| {
                    if ui.selectable_label(value.is_none(), "The first").clicked() {
                        *value = None;
                        ui.close();
                    }
                    for (id, name) in options.iter() {
                        if ui.selectable_label(value.as_deref() == Some(id.as_str()), name).clicked() {
                            *value = Some(id.clone());
                            ui.close();
                        }
                    }
                })
.response
.on_hover_text(format!("Select {caption}"));
            });
            if on && uses && options.is_empty() {
                ui.small(hint);
            }
        };
        if grid {
            let label = ui.label(caption);
            ui.horizontal(|ui| row(ui, label));
            ui.end_row();
        } else {
            // Window rules 9 and 10: the caption indented under its choice in the window's caption column, the box in the field
            // column.
            ui.horizontal(|ui| {
                let label = crate::kit::align_cell(ui, 0, |ui| {
                    ui.add_space(crate::layout::SP_LG);
                    ui.label(caption)
                });
                crate::kit::align_cell(ui, 1, |ui| row(ui, label));
            });
        }
    }
}

/// The Time Scale's calendar boxes on the window's columns (window rules 9 and 10).
pub(crate) fn timescale_calendar_rows(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale, enabled: bool) {
    calendar_rows(ui, scale, false, enabled);
}

/// The Time Scale's font buttons alone (AaBbYyZz, the colour, Default Font).
pub(crate) fn timescale_font_buttons(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale) {
    font_buttons(ui, scale);
}

/// The standard Font & Color of the Time Scale (AaBbYyZz and Default Font).
pub(crate) fn timescale_font(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale) {
    ui.horizontal(|ui| {
        ui.label("Font & Color");
        font_buttons(ui, scale);
    });
}

/// The same as a row of a two-column grid: the caption, then the buttons.
pub(crate) fn timescale_font_cells(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale) {
    ui.label("Font & Color");
    ui.horizontal(|ui| font_buttons(ui, scale));
    ui.end_row();
}

fn font_buttons(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale) {
    use sam_domain::layouts::{TextFont, MAX_TABLE_FONT, MIN_TABLE_FONT};
    let current = scale.font.clone();
    let mut choice = current.as_ref().map_or_else(
        || crate::compat_pickers::FontChoice { size: 12, color: [0x22, 0x37, 0x46], ..Default::default() },
        |f| crate::compat_pickers::FontChoice {
            family: f.face.clone(),
            size: f.size,
            bold: f.bold,
            italic: f.italic,
            underline: f.underline,
            strikeout: f.strikeout,
            color: crate::compat_pickers::parse_hex(&f.color).unwrap_or([0, 0, 0]),
        },
);
    let support = crate::compat_pickers::FontSupport { sizes: (MIN_TABLE_FONT, MAX_TABLE_FONT), bold: true, italic: true, effects: true, color: true, faces: true };
    let mut back = current.as_ref().and_then(|f| f.back.clone()).unwrap_or_else(|| "#FFFFFF".into());
    let font_changed = crate::compat_pickers::font_button(ui, "timescale-font", "Time scale font", &mut choice, support).changed();
    let back_changed = crate::compat_pickers::color_button_hex(ui, "timescale-back", "Time scale background color", &mut back).changed();
    if font_changed || back_changed {
        scale.font = Some(TextFont {
            face: choice.family.clone(),
            size: choice.size,
            bold: choice.bold,
            italic: choice.italic,
            underline: choice.underline,
            strikeout: choice.strikeout,
            color: crate::compat_pickers::hex(choice.color),
            back: if back_changed { Some(back) } else { current.as_ref().and_then(|f| f.back.clone()) },
        });
    }
    // The standard behaviour keeps Default Font pressable whatever the font; with the default font it
    // changes nothing.
    if ui.add(crate::kit::cmd("Default Font")).with_hint("Back to the standard time scale text").clicked() {
        scale.font = None;
    }
}

/// The chart's choices from the project and workspace, for the Gantt section.
pub(crate) fn chart_choices(app: &App, doc: &sam_domain::workspace::ProjectDocument) -> ChartChoices {
    let mut topics: Vec<String> = Vec::new();
    if !app.lan.active()
        && let Some(store) = app.store.as_ref()
        && let Ok(saved) = sam_commands::admin_categories::read(store)
    {
        topics = crate::notebook_ui::activity_topics(&saved.dictionary);
    }
    for note in doc.activity_notes.iter().filter_map(|v| sam_domain::activity_notebook::read_record(v).ok()) {
        if !topics.contains(&note.topic) {
            topics.push(note.topic);
        }
    }
    let shifts = sam_domain::shifts::catalog(doc).into_iter().map(|s| (s.id, s.name)).collect();
    let calendars = sam_domain::finance::read(doc)
.unwrap_or_default()
.into_iter()
.filter_map(|r| if let sam_domain::finance::Record::Calendar { id, name, .. } = r { Some((id, name)) } else { None })
.collect();
    ChartChoices { topics, shifts, calendars }
}

/// Keep a draft that uses version 5 settings at version 5, so every save route reads it back.
pub(crate) fn keep_version_5(layout: &mut ActivityLayout) {
    if layout.uses_version_5() {
        layout.version = sam_domain::layouts::LAYOUT_VERSION;
    }
}

/// Table Font and Row: row height, the Font (face, style, size and colour)
/// and Color (the rows' background) of the Activities table, and Default. Draft only.
pub(crate) fn table_font_and_row(ui: &mut egui::Ui, layout: &mut ActivityLayout) {
    table_font_and_row_with(ui, layout, true);
}

/// The same, with Default beside the Color button only when `default_here`: the View > Table Font and Row window keeps
pub(crate) fn table_font_and_row_with(ui: &mut egui::Ui, layout: &mut ActivityLayout, default_here: bool) {
    use sam_domain::layouts::{DEFAULT_ROW_HEIGHT, MAX_ROW_HEIGHT, MAX_ROW_LINES, MAX_TABLE_FONT, MIN_ROW_HEIGHT, MIN_TABLE_FONT};
    // The reference's arrangement: a "Font and Color" section (Font, the AaBbYyZz
    // button; Color, the rows' background), a "Row Height" section (Keep Current Row Heights, and under it Optimize height by row
    // content with Do not exceed n lines per row, and Select height for all rows), then Show Icons in a frame of its own.
    const WIDTH: f32 = 330.;
    crate::kit::band_section(ui, "Font and Color", WIDTH, |ui| {
        crate::layout::form_grid("table-font-color").show(ui, |ui| {
            // The Font button (AaBbYyZz) opens the Font dialog: face, style, size and colour, each
            // stored with the layout and drawn by the table.
            ui.label("Font");
            let ink = [crate::theme::INK.r(), crate::theme::INK.g(), crate::theme::INK.b()];
            let t = &layout.table;
            let mut font = crate::compat_pickers::FontChoice {
                family: t.font_face.clone().unwrap_or_else(|| crate::compat_pickers::SAM_FACE.to_owned()),
                size: t.font_size.unwrap_or(13),
                bold: t.font_bold,
                italic: t.font_italic,
                color: t.font_color.as_deref().and_then(crate::compat_pickers::parse_hex).unwrap_or(ink),
..Default::default()
            };
            let support = crate::compat_pickers::FontSupport { sizes: (MIN_TABLE_FONT, MAX_TABLE_FONT), bold: true, italic: true, effects: false, color: true, faces: true };
            if crate::compat_pickers::font_button(ui, "table-font", "Table font", &mut font, support).changed() {
                layout.table.font_size = Some(font.size);
                layout.table.font_face = (!crate::font_faces::is_sam_face(Some(&font.family))).then(|| font.family.clone());
                layout.table.font_bold = font.bold;
                layout.table.font_italic = font.italic;
                layout.table.font_color = (font.color != ink).then(|| crate::compat_pickers::hex(font.color));
            }
            ui.end_row();
            // The Color button: the rows' background.
            ui.label("Color");
            let mut back = layout.table.back_color.clone().unwrap_or_else(|| "#FFFFFF".into());
            if crate::compat_pickers::color_button_hex(ui, "table-row-color", "Table row color", &mut back).changed() {
                layout.table.back_color = Some(back);
            }
            ui.end_row();
        });
        // Default beside the controls only where the window has no command column for it (the dictionary windows' dialog).
        if default_here && ui.add(crate::kit::cmd("Default")).clicked() {
            layout.table = Default::default();
        }
    });
    ui.add_space(crate::layout::SP_SM);
    crate::kit::band_section(ui, "Row Height", WIDTH, |ui| {
        // Keep Current Row Heights is on until a height is chosen; off, the rows either grow to their content (Optimize height
        // by row content, with Do not exceed n lines) or all take one height (Select height for all rows).
        let mut keep = !layout.table.optimize_rows && layout.table.row_height.is_none();
        if ui.checkbox(&mut keep, "Keep Current Row Heights").with_hint("On: every row keeps the height it has").changed() {
            if keep {
                layout.table.optimize_rows = false;
                layout.table.max_lines = None;
                layout.table.row_height = None;
            } else {
                layout.table.row_height = Some(DEFAULT_ROW_HEIGHT);
            }
        }
        ui.horizontal(|ui| {
            ui.add_space(crate::layout::SP_XL);
            ui.vertical(|ui| {
                ui.add_enabled_ui(!keep, |ui| {
                    let optimize = layout.table.optimize_rows;
                    if ui.radio(optimize, "Optimize height by row content").clicked() {
                        layout.table.optimize_rows = true;
                        layout.table.row_height = None;
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(crate::layout::SP_XL);
                        let mut limit = layout.table.max_lines.is_some();
                        if ui.add_enabled(layout.table.optimize_rows, egui::Checkbox::new(&mut limit, "Do not exceed")).changed() {
                            layout.table.max_lines = limit.then_some(2);
                        }
                        if let Some(n) = &mut layout.table.max_lines {
                            let value = f64::from(*n);
                            let box_ = ui.add(egui::DragValue::new(n).range(1..=MAX_ROW_LINES)).with_hint("Most lines a row may grow to");
                            crate::kit::name_number(&box_, "Lines per row", value);
                        } else {
                            let mut shown = 2u8;
                            let box_ = ui.add_enabled(false, egui::DragValue::new(&mut shown));
                            crate::kit::name_number(&box_, "Lines per row", f64::from(shown));
                        }
                        ui.label("lines per row");
                    });
                    if ui.radio(!layout.table.optimize_rows, "Select height for all rows").clicked() {
                        layout.table.optimize_rows = false;
                        layout.table.max_lines = None;
                        layout.table.row_height.get_or_insert(DEFAULT_ROW_HEIGHT);
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(crate::layout::SP_XL);
                        if let Some(h) = &mut layout.table.row_height {
                            let value = f64::from(*h);
                            let box_ = ui.add(egui::DragValue::new(h).range(MIN_ROW_HEIGHT..=MAX_ROW_HEIGHT).suffix(" pt")).with_hint("Row height in points");
                            crate::kit::name_number(&box_, "Row height", value);
                        } else {
                            let mut shown = DEFAULT_ROW_HEIGHT;
                            let box_ = ui.add_enabled(false, egui::DragValue::new(&mut shown).suffix(" pt"));
                            crate::kit::name_number(&box_, "Row height", f64::from(shown));
                        }
                    });
                });
            });
        });
    });
    ui.add_space(crate::layout::SP_SM);
    crate::layout::group_frame(ui).show(ui, |ui| {
        ui.set_width(WIDTH - 2. - 2. * crate::layout::SP_SM);
        ui.checkbox(&mut layout.table.show_icons, "Show Icons").with_hint("Show the icons of the table's cells");
    });
    keep_version_5(layout);
}

/// Gantt text and curtain attachments (UI-04, SAM's own controls; from help, to be
pub(crate) fn gantt_attachments_editor(ui: &mut egui::Ui, layout: &mut ActivityLayout) {
    use sam_domain::layouts::{CurtainFill, TextAttachment, VisualizerCurtain, MAX_GANTT_ATTACHMENTS};
    let g = &mut layout.gantt;
    crate::kit::rule(ui);
    ui.label("Text attachments: a note at a date, on an activity's row (blank activity: the first row).");
    let mut remove_text = None;
    for (i, t) in g.texts.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut t.visible, "").with_hint(format!("Show text attachment {}", i + 1));
            ui.add(egui::TextEdit::singleline(&mut t.text).desired_width(crate::layout::W_MEDIUM)).with_hint(format!("Text of attachment {}", i + 1));
            ui.add(crate::date_picker::DateEdit::new(&mut t.date, crate::date_picker::Kind::Date).name(format!("Date of text attachment {}", i + 1))).with_hint(format!("Date of text attachment {}", i + 1));
            let mut activity = t.activity.clone().unwrap_or_default();
            if ui.add(egui::TextEdit::singleline(&mut activity).desired_width(crate::layout::W_SHORT).hint_text("Activity ID")).with_hint(format!("Activity row of text attachment {}", i + 1)).changed() {
                t.activity = Some(activity.trim().to_owned()).filter(|a| !a.is_empty());
            }
            let mut color = t.color.clone().unwrap_or_else(|| "#223746".into());
            if crate::compat_pickers::color_button_hex(ui, ("text-attachment-color", i), &format!("Color of text attachment {}", i + 1), &mut color).changed() {
                t.color = Some(color);
            }
            if ui.small_button("Remove").with_hint(format!("Remove text attachment {}", i + 1)).clicked() {
                remove_text = Some(i);
            }
        });
    }
    if let Some(i) = remove_text {
        g.texts.remove(i);
    }
    if ui.add_enabled(g.texts.len() < MAX_GANTT_ATTACHMENTS, crate::kit::cmd("Add text attachment")).clicked() {
        g.texts.push(TextAttachment { text: "Note".into(), date: g.timescale.start.clone().unwrap_or_default(), ..Default::default() });
    }
    ui.label("Curtain attachments: coloured bands of days drawn behind the bars (blank end: the Data Date).");
    let mut remove_curtain = None;
    for (i, c) in g.curtains.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut c.visible, "").with_hint(format!("Show curtain attachment {}", i + 1));
            ui.add(crate::date_picker::DateEdit::new(&mut c.dates.from, crate::date_picker::Kind::Date).name(format!("First day of curtain attachment {}", i + 1))).with_hint(format!("First day of curtain attachment {}", i + 1));
            let mut to = c.dates.to.clone().unwrap_or_default();
            if ui.add(crate::date_picker::DateEdit::new(&mut to, crate::date_picker::Kind::Date).name(format!("Last day of curtain attachment {}", i + 1)).hint("Data Date")).with_hint(format!("Last day of curtain attachment {}", i + 1)).changed() {
                c.dates.to = Some(to.trim().to_owned()).filter(|t| !t.is_empty());
            }
            crate::compat_pickers::color_button_hex(ui, ("curtain-attachment-color", i), &format!("Color of curtain attachment {}", i + 1), &mut c.color);
            ui.selectable_value(&mut c.fill, CurtainFill::Solid, "Solid");
            ui.selectable_value(&mut c.fill, CurtainFill::Stripes, "Stripes");
            if ui.small_button("Remove").with_hint(format!("Remove curtain attachment {}", i + 1)).clicked() {
                remove_curtain = Some(i);
            }
        });
    }
    if let Some(i) = remove_curtain {
        g.curtains.remove(i);
    }
    if ui.add_enabled(g.curtains.len() < MAX_GANTT_ATTACHMENTS, crate::kit::cmd("Add curtain attachment")).clicked() {
        g.curtains.push(VisualizerCurtain::default());
    }
    keep_version_5(layout);
}

/// A sort key's words: the catalog column, or the custom column it sorts by (LAYOUTS-3).
fn sort_key_label(key: &(C, Option<sam_domain::layout_fields::CustomField>), choices: &crate::column_picker::FieldChoices) -> String {
    match &key.1 {
        Some(field) => choices.shown(field),
        None => key.0.label().to_string(),
    }
}

#[cfg(test)]
mod network_options_tests {
    use super::{edit_network_fields, NetworkEdit};
    use sam_domain::layouts::{ActivityLayout, NetworkField as F, NetworkSettings, LAYOUT_VERSION, MAX_NETWORK_FIELDS};

    #[test]
    fn the_first_edit_starts_from_the_four_default_fields() {
        let mut n = NetworkSettings::default();
        assert!(edit_network_fields(&mut n, NetworkEdit::Add(F::Duration)));
        assert_eq!(n.fields, [F::Id, F::Name, F::Start, F::Finish, F::Duration]);
        let mut n = NetworkSettings::default();
        assert!(edit_network_fields(&mut n, NetworkEdit::Move { index: 3, up: true }));
        assert_eq!(n.fields, [F::Id, F::Name, F::Finish, F::Start]);
        assert!(n.validate().is_ok());
    }

    #[test]
    fn returning_to_the_default_order_stores_no_fields() {
        let mut n = NetworkSettings::default();
        edit_network_fields(&mut n, NetworkEdit::Move { index: 0, up: false });
        assert!(!n.is_default());
        edit_network_fields(&mut n, NetworkEdit::Move { index: 1, up: true });
        assert!(n.is_default(), "the default four in order are stored as none named");
    }

    #[test]
    fn refused_edits_change_nothing() {
        let mut n = NetworkSettings { fields: vec![F::Id], ..Default::default() };
        assert!(!edit_network_fields(&mut n, NetworkEdit::Remove(0)), "a box keeps one field");
        assert!(!edit_network_fields(&mut n, NetworkEdit::Add(F::Id)), "a field is listed once");
        assert!(!edit_network_fields(&mut n, NetworkEdit::Move { index: 0, up: true }));
        assert!(!edit_network_fields(&mut n, NetworkEdit::Move { index: 0, up: false }));
        assert!(!edit_network_fields(&mut n, NetworkEdit::Remove(5)));
        assert_eq!(n.fields, [F::Id]);
        let mut full = NetworkSettings { fields: F::ALL.to_vec(), ..Default::default() };
        assert_eq!(full.fields.len(), MAX_NETWORK_FIELDS);
        assert!(!edit_network_fields(&mut full, NetworkEdit::Add(F::Id)));
        assert!(edit_network_fields(&mut full, NetworkEdit::Remove(5)));
        assert_eq!(full.fields.len(), MAX_NETWORK_FIELDS - 1);
    }

    #[test]
    fn a_layout_with_network_options_saves_as_version_five_and_reads_back() {
        let mut layout = ActivityLayout::default();
        edit_network_fields(&mut layout.network, NetworkEdit::Add(F::TotalFloat));
        layout.network.link_labels = true;
        let saved = layout.migrated();
        assert_eq!(saved.version, LAYOUT_VERSION);
        let text = serde_json::to_string(&saved).unwrap();
        let back: ActivityLayout = serde_json::from_str(&text).unwrap();
        assert_eq!(back.network, layout.network);
    }
}
