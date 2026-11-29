//! Size for Notebook Items), Sight Lines (horizontal major and minor lines, vertical major and minor lines every n
//! periods from a date-range start, the periods running Year to Hour as the standard lists do), Progress Line (width, colour,
//! the baseline, and how its points are placed) and Data Date (line style, width, colour). OK writes into the layout
//! draft's Gantt settings; the chart draws them (gantt.rs through [`vertical_lines_with`], [`progress_point`],
//! [`stroke_line`], [`limit_label`] and [`paint_legend`]).
//!
//! (100) and Height (50) (the standard help, "General tab - Bar Chart Options dialog box"); a bar whose label is a notebook
//! topic draws the note in a box of that size. Show Legend draws the legend of the shown bars. The Shift and Hour
//! periods draw lines at the time scale's Shift Calendar's periods and on the hour. The progress line measures against
//! The standard two baselines, the Project Baseline (the Project slot) and the Primary Baseline (the Primary slot).
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use eframe::egui::{self, Painter, Pos2, Shape, Stroke};
use sam_domain::layouts::{
    BarChartOptions, GanttSettings, LineStyle, ProgressBaseline, ProgressPoints, SightInterval, TimescaleAnchors, VerticalLines,
    MAX_LABEL_LIMIT, MAX_LINE_WIDTH, MAX_NOTEBOOK_SIZE, MAX_SIGHT_EVERY, MIN_LINE_WIDTH, MIN_NOTEBOOK_SIZE,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    CollapsedBars,
    SightLines,
    ProgressLine,
    DataDate,
}
impl Tab {
    /// The Activities window's Bar Chart Options in the 25.12 release's order (row 99 addendum, Layout > Bar Chart Options...:
    /// r8 look).
    pub const ALL: [Tab; 5] = [Tab::General, Tab::CollapsedBars, Tab::DataDate, Tab::SightLines, Tab::ProgressLine];
    pub const PROJECTS: [Tab; 2] = [Tab::General, Tab::SightLines];
    pub fn label(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::CollapsedBars => "Collapsed Bars",
            Tab::SightLines => "Sight Lines",
            Tab::ProgressLine => "Progress Line",
            Tab::DataDate => "Data Date",
        }
    }
}

/// The open dialog: the options being edited, General's Show Relationships, and the tab shown.
#[derive(Clone, Debug)]
pub struct Draft {
    pub options: BarChartOptions,
    pub relationships: bool,
    pub tab: Tab,
    /// The Projects window's options: The standard two tabs there and no Show Relationships.
    pub projects: bool,
}
impl Draft {
    pub fn new(gantt: &GanttSettings) -> Self {
        Self { options: gantt.options.clone(), relationships: gantt.relationship_lines.unwrap_or(true), tab: Tab::General, projects: false }
    }
    /// The Projects window's Bar Chart Options over its chart's options.
    pub fn projects(options: &BarChartOptions) -> Self {
        Self { options: options.clone(), relationships: false, tab: Tab::General, projects: true }
    }
    /// OK: the options into the Gantt settings. Show Relationships is saved only when it differs from what the
    /// layout showed (an unset choice keeps following the View menu).
    pub fn apply(&self, gantt: &mut GanttSettings) {
        gantt.options = self.options.clone();
        if gantt.relationship_lines.unwrap_or(true) != self.relationships {
            gantt.relationship_lines = Some(self.relationships);
        }
    }
}

fn style_combo(ui: &mut egui::Ui, salt: &str, name: &str, style: &mut LineStyle) {
    egui::ComboBox::from_id_salt(("bar-chart-options-style", salt))
.selected_text(style.label())
.width(110.)
.show_ui(ui, |ui| {
            for s in LineStyle::ALL {
                ui.selectable_value(style, s, s.label());
            }
        })
.response
.accessible_name(name);
}

fn every(ui: &mut egui::Ui, name: &str, value: &mut u16) {
    ui.add(egui::DragValue::new(value).range(1..=MAX_SIGHT_EVERY)).accessible_name(name);
}

/// The standard indented "Style" line under a sight-line switch: the caption and the line-style list, greyed with the switch off
///.
fn style_row(ui: &mut egui::Ui, on: bool, salt: &str, name: &str, style: &mut LineStyle) {
    ui.horizontal(|ui| {
        ui.add_space(crate::layout::SP_XL);
        ui.label("Style");
        ui.add_enabled_ui(on, |ui| style_combo(ui, salt, name, style));
    });
}

/// One vertical line's two grid rows in the standard arrangement: the switch, every n and the period
/// (the standard list for the line); then the Style line and the start (the standard date-range box), captioned "Start" on the first.
/// Quarter list).
fn vertical_row(ui: &mut egui::Ui, salt: &str, caption: &str, lines: &mut Option<VerticalLines>, default: VerticalLines, periods: &[SightInterval], start_caption: bool) {
    let mut on = lines.is_some();
    if ui.checkbox(&mut on, caption).changed() {
        *lines = on.then(|| lines.clone().unwrap_or(default.clone()));
    }
    let mut shown = lines.clone().unwrap_or(default);
    ui.add_enabled_ui(on, |ui| every(ui, &format!("Vertical {caption} (number of periods)"), &mut shown.every));
    ui.add_enabled_ui(on, |ui| {
        egui::ComboBox::from_id_salt(("bar-chart-options-interval", salt))
.selected_text(shown.interval.label())
.width(90.)
.show_ui(ui, |ui| {
                for &i in periods {
                    ui.selectable_value(&mut shown.interval, i, i.label());
                }
            })
.response
.accessible_name(format!("Vertical {caption} (period)"));
    });
    ui.end_row();
    style_row(ui, on, salt, &format!("Vertical {caption} (line style)"), &mut shown.style);
    if start_caption {
        ui.label("Start");
    } else {
        ui.label("");
    }
    ui.add(crate::date_picker::DateEdit::new(&mut shown.from, crate::date_picker::Kind::Date).name(format!("Vertical {caption} (start)")).relative_dates());
    ui.end_row();
    if on {
        *lines = Some(shown);
    }
}

/// The dialog's body. Some(true) on OK, Some(false) on Cancel.
pub fn body(ui: &mut egui::Ui, draft: &mut Draft) -> Option<bool> {
    crate::theme::heading(ui, "Bar Chart Options");
    let tabs: &[Tab] = if draft.projects { &Tab::PROJECTS } else { &Tab::ALL };
    ui.horizontal(|ui| {
        for &tab in tabs {
            if crate::theme::tab(ui, draft.tab == tab, tab.label()).clicked() {
                draft.tab = tab;
            }
        }
    });
    let o = &mut draft.options;
    crate::kit::tab_body(ui, |ui| match draft.tab {
        Tab::General => {
            if !draft.projects {
                ui.checkbox(&mut draft.relationships, "Show Relationships");
            }
            ui.checkbox(&mut o.show_legend, "Show Legend");
            ui.horizontal(|ui| {
                let kept = egui::Id::new("bar-chart-options-label-limit");
                let remembered: Option<u16> = ui.data(|d| d.get_temp(kept));
                let mut on = o.label_limit.is_some();
                if ui.checkbox(&mut on, "Limit text label characters to").changed() {
                    o.label_limit = on.then_some(o.label_limit.or(remembered).unwrap_or(10));
                }
                let mut n = o.label_limit.or(remembered).unwrap_or(10);
                if ui.add(egui::DragValue::new(&mut n).range(1..=MAX_LABEL_LIMIT)).accessible_name("Label characters").changed() {
                    if on {
                        o.label_limit = Some(n);
                    } else {
                        ui.data_mut(|d| d.insert_temp(kept, n));
                    }
                }
            });
            // The standard two spin boxes under General (100 and 50): the notebook items' default size.
            crate::layout::section(ui, "Default Size for Notebook Items", |ui| {
                crate::layout::form_grid("bar-chart-options-notebook").num_columns(2).show(ui, |ui| {
                    let caption = ui.label("Width");
                    ui.add(egui::DragValue::new(&mut o.notebook_width).range(MIN_NOTEBOOK_SIZE..=MAX_NOTEBOOK_SIZE)).labelled_by(caption.id);
                    ui.end_row();
                    let caption = ui.label("Height");
                    ui.add(egui::DragValue::new(&mut o.notebook_height).range(MIN_NOTEBOOK_SIZE..=MAX_NOTEBOOK_SIZE)).labelled_by(caption.id);
                    ui.end_row();
                });
            });
        }
        Tab::CollapsedBars => {
            // The 25.12 release's Collapsed Bars tab (probe picture pic-options-collapsed-bars-tab.png): Collapsed Bar Formatting,
            // Collapse to grouping bands (the default) with Show relationships for collapsed bars under it, and Collapse
            // to individual bars to minimize space with Allow overlapping of bar labels under it, greyed until chosen.
            use sam_domain::layouts::CollapseTo;
            crate::layout::section(ui, "Collapsed Bar Formatting", |ui| {
                let bands = o.collapse_to == CollapseTo::GroupingBands;
                if ui.radio(bands, "Collapse to grouping bands").clicked() {
                    o.collapse_to = CollapseTo::GroupingBands;
                }
                ui.horizontal(|ui| {
                    ui.add_space(crate::layout::SP_LG);
                    ui.add_enabled(bands, egui::Checkbox::new(&mut o.collapsed_relationships, "Show relationships for collapsed bars"));
                });
                if ui.radio(!bands, "Collapse to individual bars to minimize space").clicked() {
                    o.collapse_to = CollapseTo::IndividualBars;
                }
                ui.horizontal(|ui| {
                    ui.add_space(crate::layout::SP_LG);
                    ui.add_enabled(!bands, egui::Checkbox::new(&mut o.collapsed_overlap_labels, "Allow overlapping of bar labels"));
                });
            });
        }
        Tab::SightLines => {
            // The 25.12 release's Sight Lines: "Horizontal Lines" and
            // "Vertical Lines", each switch on its own line with its every-n box and its period (or "Rows") to the right,
            // and under it an indented Style list; the vertical lines' Start box stands right of their Style, under the
            // period, captioned "Start" on the first. One grid per group, so the boxes line up as the standard do.
            // Both groups as wide as the tab, as the standard behaviour draws them (SAM's dump picture: each shrank to its own rows).
            let wide = ui.available_width();
            crate::layout::section(ui, "Horizontal Lines", |ui| {
                ui.set_width(wide - 14.);
                crate::layout::form_grid("bar-chart-options-horizontal").num_columns(3).show(ui, |ui| {
                    let mut on = o.major_rows.is_some();
                    if ui.checkbox(&mut on, "Show Major Lines").changed() {
                        o.major_rows = on.then_some(o.major_rows.unwrap_or_default());
                    }
                    ui.end_row();
                    let mut style = o.major_rows.unwrap_or_default();
                    style_row(ui, on, "major-rows", "Horizontal Show Major Lines (line style)", &mut style);
                    ui.end_row();
                    if on {
                        o.major_rows = Some(style);
                    }
                    let mut on = o.minor_rows.is_some();
                    if ui.checkbox(&mut on, "Show Minor Lines every").changed() {
                        o.minor_rows = on.then_some(o.minor_rows.unwrap_or((5, LineStyle::Dot)));
                    }
                    let (mut n, mut style) = o.minor_rows.unwrap_or((5, LineStyle::Dot));
                    ui.add_enabled_ui(on, |ui| every(ui, "Horizontal Show Minor Lines every (rows)", &mut n));
                    ui.add_enabled(on, egui::Label::new("Rows"));
                    ui.end_row();
                    style_row(ui, on, "minor-rows", "Horizontal Show Minor Lines (line style)", &mut style);
                    ui.end_row();
                    if on {
                        o.minor_rows = Some((n, style));
                    }
                });
            });
            crate::layout::section(ui, "Vertical Lines", |ui| {
                ui.set_width(wide - 14.);
                let major = VerticalLines { every: 1, interval: SightInterval::Quarter, style: LineStyle::Solid, from: "PS".into() };
                let minor = VerticalLines { every: 1, interval: SightInterval::Month, style: LineStyle::Dot, from: "PS".into() };
                crate::layout::form_grid("bar-chart-options-vertical").num_columns(3).show(ui, |ui| {
                    vertical_row(ui, "major-columns", "Show Major Lines every", &mut o.major_columns, major, &SightInterval::ALL, true);
                    vertical_row(ui, "minor-columns", "Show Minor Lines every", &mut o.minor_columns, minor, &SightInterval::MINOR, false);
                });
            });
        }
        Tab::ProgressLine => {
            crate::layout::form_grid("bar-chart-options-progress").num_columns(2).show(ui, |ui| {
                let caption = ui.label("Line Width");
                ui.add(egui::DragValue::new(&mut o.progress_width).range(MIN_LINE_WIDTH..=MAX_LINE_WIDTH)).labelled_by(caption.id);
                ui.end_row();
                ui.label("Color");
                crate::compat_pickers::color_button_hex(ui, "progress-line-color", "Progress line color", &mut o.progress_color);
                ui.end_row();
                // The standard two baselines: the project's own and the user's primary baseline.
                let caption = ui.label("Baseline to use for calculating progress line");
                egui::ComboBox::from_id_salt("bar-chart-options-baseline").selected_text(o.progress_baseline.label()).show_ui(ui, |ui| {
                    for b in ProgressBaseline::ALL {
                        ui.selectable_value(&mut o.progress_baseline, b, b.label());
                    }
                }).response.labelled_by(caption.id);
                ui.end_row();
            });
            let baseline = matches!(o.progress_points, ProgressPoints::BaselineStart | ProgressPoints::BaselineFinish);
            if ui.radio(baseline, "Based on difference between current and baseline activity's").clicked() && !baseline {
                o.progress_points = ProgressPoints::BaselineFinish;
            }
            ui.add_enabled_ui(baseline, |ui| {
                ui.indent("progress-baseline", |ui| {
                    let mut p = if baseline { o.progress_points } else { ProgressPoints::BaselineFinish };
                    egui::ComboBox::from_id_salt("bar-chart-options-baseline-date")
.selected_text(if p == ProgressPoints::BaselineStart { "Start Date" } else { "Finish Date" })
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut p, ProgressPoints::BaselineStart, "Start Date");
                            ui.selectable_value(&mut p, ProgressPoints::BaselineFinish, "Finish Date");
                        })
.response
.accessible_name("Baseline activity date");
                    if baseline {
                        o.progress_points = p;
                    }
                });
            });
            if ui.radio(!baseline, "By connecting progress points based on activity's").clicked() && baseline {
                o.progress_points = ProgressPoints::PercentComplete;
            }
            ui.add_enabled_ui(!baseline, |ui| {
                ui.indent("progress-points", |ui| {
                    let mut p = if baseline { ProgressPoints::PercentComplete } else { o.progress_points };
                    egui::ComboBox::from_id_salt("bar-chart-options-points")
.selected_text(if p == ProgressPoints::RemainingDuration { "Remaining Duration" } else { "Percent Complete" })
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut p, ProgressPoints::PercentComplete, "Percent Complete");
                            ui.selectable_value(&mut p, ProgressPoints::RemainingDuration, "Remaining Duration");
                        })
.response
.accessible_name("Progress point basis");
                    if !baseline {
                        o.progress_points = p;
                    }
                });
            });
        }
        Tab::DataDate => {
            crate::layout::form_grid("bar-chart-options-data-date").num_columns(2).show(ui, |ui| {
                ui.label("Line Style");
                style_combo(ui, "data-date", "Data date line style", &mut o.data_date_style);
                ui.end_row();
                let caption = ui.label("Line Width");
                ui.add(egui::DragValue::new(&mut o.data_date_width).range(MIN_LINE_WIDTH..=MAX_LINE_WIDTH)).labelled_by(caption.id);
                ui.end_row();
                ui.label("Color");
                crate::compat_pickers::color_button_hex(ui, "data-date-color", "Data date line color", &mut o.data_date_color);
                ui.end_row();
            });
        }
    });
    if let Err(e) = draft.options.validate() {
        ui.colored_label(crate::theme::CRITICAL, e);
    }
    let valid = draft.options.validate().is_ok();
    let (ok, cancel) = crate::dialogs::footer_enabled(ui, "OK", valid);
    if ok {
        Some(true)
    } else if cancel {
        Some(false)
    } else {
        None
    }
}

/// Opens Bar Chart Options over `gantt` (the Gantt chart's right-click Bar Chart Options..., r18); the Bars window's
/// Options... draws it and writes OK into the layout as when it is opened from there.
pub(crate) fn open(ctx: &egui::Context, gantt: &GanttSettings) {
    ctx.data_mut(|d| d.insert_temp(dialog_id(), Draft::new(gantt)));
}

fn dialog_id() -> egui::Id {
    egui::Id::unique("compat-bar-chart-options")
}

/// their text's width and Help stood under a separator).
fn column_modal(ui: &mut egui::Ui, draft: &mut Draft) -> Option<bool> {
    const WIDTH: f32 = 520.;
    ui.set_min_width(WIDTH);
    ui.set_max_width(WIDTH + 16. + crate::dialogs::COLUMN_BUTTON.x);
    crate::dialogs::column_start(ui, ui.max_rect().left() + WIDTH + 16.);
    let answer = ui.scope(|ui| {
        ui.set_max_width(WIDTH);
        body(ui, draft)
    }).inner;
    // The standard Bar Chart Options carries a Help button, under OK and Cancel.
    crate::dialog_help::frame_column_button(ui, "dlg-layouts");
    crate::dialog_help::topic_text(ui, "dlg-layouts");
    answer
}

/// The Bars section's "Options..." button (the standard Bars dialog opens Bar Chart Options from it). While the dialog is open
/// it is drawn as a modal over the layout dialog; OK writes into `gantt`. Returns true when OK changed it.
pub fn options_button(ui: &mut egui::Ui, gantt: &mut GanttSettings) -> bool {
    let ctx = ui.ctx().clone();
    if ui.add(crate::kit::cmd("Options...").min_size(crate::compat_dictionary::COLUMN_BUTTON)).clicked() {
        ctx.data_mut(|d| d.insert_temp(dialog_id(), Draft::new(gantt)));
    }
    let Some(mut draft) = ctx.data(|d| d.get_temp::<Draft>(dialog_id())) else { return false };
    let shown = crate::theme::Modal::new(dialog_id().with("modal")).show(&ctx, |ui| column_modal(ui, &mut draft));
    let result = shown.inner.or(shown.should_close().then_some(false));
    match result {
        Some(ok) => {
            ctx.data_mut(|d| d.remove::<Draft>(dialog_id()));
            if ok {
                let before = gantt.clone();
                draft.apply(gantt);
                return *gantt != before;
            }
            false
        }
        None => {
            ctx.data_mut(|d| d.insert_temp(dialog_id(), draft));
            false
        }
    }
}

/// The Projects window's Bars "Options..." button: the same Bar Chart Options window with the standard two tabs
/// for that window, over the Projects chart's options. Returns true when OK changed them.
pub fn projects_options_button(ui: &mut egui::Ui, options: &mut BarChartOptions) -> bool {
    let ctx = ui.ctx().clone();
    if ui.add(crate::kit::cmd("Options...").min_size(crate::compat_dictionary::COLUMN_BUTTON)).clicked() {
        ctx.data_mut(|d| d.insert_temp(dialog_id(), Draft::projects(options)));
    }
    let Some(mut draft) = ctx.data(|d| d.get_temp::<Draft>(dialog_id())) else { return false };
    let shown = crate::theme::Modal::new(dialog_id().with("modal")).show(&ctx, |ui| column_modal(ui, &mut draft));
    let result = shown.inner.or(shown.should_close().then_some(false));
    match result {
        Some(ok) => {
            ctx.data_mut(|d| d.remove::<Draft>(dialog_id()));
            if ok && draft.options != *options {
                *options = draft.options;
                return true;
            }
            false
        }
        None => {
            ctx.data_mut(|d| d.insert_temp(dialog_id(), draft));
            false
        }
    }
}

// ------------------------------------------------------------------ drawing

/// A line in one of the standard styles.
pub fn stroke_line(painter: &Painter, points: &[Pos2], style: LineStyle, stroke: Stroke) {
    if points.len() < 2 {
        return;
    }
    let w = stroke.width.max(1.);
    match style {
        LineStyle::Solid => {
            painter.add(Shape::line(points.to_vec(), stroke));
        }
        LineStyle::Dash => painter.extend(Shape::dashed_line(points, stroke, 6. * w, 4. * w)),
        LineStyle::Dot => painter.extend(Shape::dotted_line(points, stroke.color, 3. * w, w / 2. + 0.3)),
        LineStyle::DashDot => painter.extend(Shape::dashed_line_with_offset(points, stroke, &[6. * w, w], &[3. * w, 3. * w], 0.)),
        LineStyle::DashDotDot => {
            painter.extend(Shape::dashed_line_with_offset(points, stroke, &[6. * w, w, w], &[3. * w, 3. * w, 3. * w], 0.))
        }
    }
}

/// A bar label cut to the layout's Limit text label characters.
pub fn limit_label(text: &str, options: &BarChartOptions) -> String {
    match options.label_limit {
        Some(n) if text.chars().count() > usize::from(n) => text.chars().take(usize::from(n)).collect(),
        _ => text.to_owned(),
    }
}

fn step(d: NaiveDate, interval: SightInterval, n: u16) -> Option<NaiveDate> {
    let n = u32::from(n.max(1));
    match interval {
        SightInterval::Day | SightInterval::Shift | SightInterval::Hour => d.checked_add_signed(Duration::days(i64::from(n))),
        SightInterval::Week => d.checked_add_signed(Duration::days(7 * i64::from(n))),
        SightInterval::Month | SightInterval::Quarter | SightInterval::Year => {
            let months = match interval {
                SightInterval::Month => n,
                SightInterval::Quarter => 3 * n,
                _ => 12 * n,
            };
            let total = d.year() as i64 * 12 + i64::from(d.month0()) + i64::from(months);
            NaiveDate::from_ymd_opt((total / 12) as i32, (total % 12) as u32 + 1, d.day().min(28))
        }
    }
}

/// The moment after `at` that is `n` hours or `n` shift periods on. Shift periods start at `shift_starts` (hours of the
/// day, ascending; none means one period a day, at midnight).
fn step_within_day(at: NaiveDateTime, interval: SightInterval, n: u16, shift_starts: &[u8]) -> Option<NaiveDateTime> {
    let n = u32::from(n.max(1));
    match interval {
        SightInterval::Hour => at.checked_add_signed(Duration::hours(i64::from(n))),
        _ => {
            let starts: &[u8] = if shift_starts.is_empty() { &[0] } else { shift_starts };
            let mut moment = at;
            for _ in 0..n {
                let hour = moment.hour() as u8;
                moment = match starts.iter().find(|h| **h > hour) {
                    Some(h) => moment.date().and_hms_opt(u32::from(*h), 0, 0)?,
                    None => moment.date().succ_opt()?.and_hms_opt(u32::from(starts[0]), 0, 0)?,
                };
            }
            Some(moment)
        }
    }
}

/// Most vertical sight lines one chart draws (a denser setting draws none rather than a solid block).
pub const MAX_VERTICAL_LINES: usize = 2_000;

/// [`vertical_lines_with`] for a project with no shifts (a Shift period is the day).
#[cfg(test)]
pub fn vertical_lines(options: &BarChartOptions, first: NaiveDateTime, days: f32, anchors: &TimescaleAnchors) -> Vec<(i64, bool, LineStyle)> {
    vertical_lines_with(options, first, days, anchors, &[])
}

/// The vertical sight lines inside the chart (`first` and `days` long): minutes from `first`, major or not, and style.
/// A major line takes the place of a minor line at the same moment. Hour lines fall on the hour from the start day's
/// midnight; Shift lines on the shift periods' starts (`shift_starts`, hours of the day).
pub fn vertical_lines_with(options: &BarChartOptions, first: NaiveDateTime, days: f32, anchors: &TimescaleAnchors, shift_starts: &[u8]) -> Vec<(i64, bool, LineStyle)> {
    let end = first + Duration::minutes((days * 1440.) as i64);
    let mut out: Vec<(i64, bool, LineStyle)> = Vec::new();
    for (lines, major) in [(&options.minor_columns, false), (&options.major_columns, true)] {
        let Some(v) = lines else { continue };
        let start = sam_domain::layouts::timescale_day(v.from.trim(), false, anchors).unwrap_or(first.date());
        let mut found = Vec::new();
        if matches!(v.interval, SightInterval::Hour | SightInterval::Shift) {
            // Sub-day periods: from the start day's first period start, n periods at a time.
            let starts: &[u8] = if shift_starts.is_empty() { &[0] } else { shift_starts };
            let open = if v.interval == SightInterval::Hour { 0 } else { u32::from(starts[0]) };
            let mut at = start.and_hms_opt(open, 0, 0);
            // A start far before the chart: jump towards the chart's first day in whole cycles of the cadence rather than
            // walk every hour (n hours; for shifts, the days after which n periods fall on the same start again).
            if let Some(a) = at
                && a < first
            {
                let n = i64::from(v.every.max(1));
                at = if v.interval == SightInterval::Hour {
                    a.checked_add_signed(Duration::hours((first - a).num_hours() / n * n))
                } else {
                    let per_day = starts.len() as i64;
                    let gcd = |mut x: i64, mut y: i64| {
                        while y != 0 {
                            (x, y) = (y, x % y);
                        }
                        x
                    };
                    let cycle = n / gcd(n, per_day).max(1);
                    let skip = (first.date() - a.date()).num_days().max(0) / cycle * cycle;
                    a.checked_add_signed(Duration::days(skip))
                };
            }
            while let Some(moment) = at {
                if moment >= end {
                    break;
                }
                if moment >= first {
                    found.push((moment - first).num_minutes());
                    if found.len() > MAX_VERTICAL_LINES {
                        found.clear();
                        break;
                    }
                }
                at = step_within_day(moment, v.interval, v.every, shift_starts);
            }
        } else {
            let mut at = Some(start);
            while let Some(day) = at {
                let Some(moment) = day.and_hms_opt(0, 0, 0) else { break };
                if moment >= end {
                    break;
                }
                if moment >= first {
                    found.push((moment - first).num_minutes());
                    if found.len() > MAX_VERTICAL_LINES {
                        found.clear();
                        break;
                    }
                }
                at = step(day, v.interval, v.every);
            }
        }
        for m in found {
            out.retain(|(x, _, _)| !(major && *x == m));
            out.push((m, major, v.style));
        }
    }
    out.sort_by_key(|(m, major, _)| (*m, *major));
    out
}

/// The legend's entries: every bar the layout draws, in its Bars list order.
pub fn legend_entries(gantt: &GanttSettings) -> Vec<(sam_domain::layouts::BarKind, sam_domain::layouts::ResolvedBar)> {
    gantt.bar_list().into_iter().filter(|k| gantt.drawn(*k)).map(|k| (k, gantt.resolved(k))).collect()
}

/// One bar's picture in its style, across `rect` (the legend and the Bars list draw it).
pub fn paint_bar_sample(painter: &Painter, rect: egui::Rect, r: &sam_domain::layouts::ResolvedBar) {
    let color = crate::gantt_bars::parse_color(&r.color);
    let c = rect.center();
    let (left, right) = (rect.left() + 6., rect.right() - 6.);
    if let Some((a, b)) = crate::bar_style::middle_extent(r.middle_shape, -5., 5.) {
        crate::bar_style::fill(painter, egui::Rect::from_min_max(Pos2::new(left, c.y + a), Pos2::new(right, c.y + b)), 0., r.pattern, color);
    }
    for (end, x) in [(&r.start, left), (&r.end, right)] {
        if let Some(e) = end.as_ref().filter(|e| e.shape != 0) {
            let ec = e.color.as_deref().map_or(color, crate::gantt_bars::parse_color);
            crate::bar_style::end_shape(painter, Pos2::new(x, c.y), 5., 6., e.shape, ec, e.pattern);
        }
    }
}

/// The standard legend: a box at the bottom left of `area` listing each drawn bar's picture and name in rows that wrap, so no
/// two entries overlap. Returns the box, or None when nothing is drawn or the area is too small.
pub fn paint_legend(painter: &Painter, area: egui::Rect, entries: &[(sam_domain::layouts::BarKind, sam_domain::layouts::ResolvedBar)]) -> Option<egui::Rect> {
    const SAMPLE: f32 = 30.;
    const ROW: f32 = 18.;
    const PAD: f32 = 6.;
    if entries.is_empty() || area.width() < 120. || area.height() < ROW + 2. * PAD {
        return None;
    }
    let font = crate::theme::font(crate::theme::CHART);
    let galleys: Vec<_> = entries.iter().map(|(_, r)| painter.layout_no_wrap(r.name.clone(), font.clone(), crate::theme::INK)).collect();
    let room = area.width() - 2. * PAD;
    // Rows of (entry index, x offset).
    let mut rows: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
    let mut x = 0.;
    let mut widest: f32 = 0.;
    for (i, g) in galleys.iter().enumerate() {
        let w = SAMPLE + 4. + g.size().x.min(room - SAMPLE - 4.) + 14.;
        if x > 0. && x + w > room {
            rows.push(Vec::new());
            x = 0.;
        }
        rows.last_mut().expect("a row").push((i, x));
        x += w;
        widest = widest.max(x);
    }
    let height = (rows.len() as f32 * ROW + 2. * PAD).min(area.height());
    let frame = egui::Rect::from_min_size(Pos2::new(area.left() + 4., area.bottom() - height - 4.), egui::vec2(widest.min(room) + 2. * PAD, height));
    let clip = painter.with_clip_rect(painter.clip_rect().intersect(frame));
    clip.rect_filled(frame, 3., crate::theme::CANVAS);
    clip.rect_stroke(frame, 3., Stroke::new(1., crate::theme::BORDER), egui::StrokeKind::Inside);
    for (n, row) in rows.iter().enumerate() {
        let y = frame.top() + PAD + n as f32 * ROW + ROW / 2.;
        for &(i, x) in row {
            let left = frame.left() + PAD + x;
            paint_bar_sample(&clip, egui::Rect::from_center_size(Pos2::new(left + SAMPLE / 2., y), egui::vec2(SAMPLE, 14.)), &entries[i].1);
            let text_left = left + SAMPLE + 4.;
            let text_clip = clip.with_clip_rect(clip.clip_rect().intersect(egui::Rect::from_min_max(Pos2::new(text_left, y - ROW / 2.), Pos2::new(frame.right() - PAD, y + ROW / 2.))));
            text_clip.galley(Pos2::new(text_left, y - galleys[i].size().y / 2.), galleys[i].clone(), crate::theme::INK);
        }
    }
    Some(frame)
}

/// What the progress line knows of one activity row.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProgressInput {
    pub start: Option<NaiveDateTime>,
    pub finish: Option<NaiveDateTime>,
    pub remaining_start: Option<NaiveDateTime>,
    pub baseline: Option<(NaiveDateTime, NaiveDateTime)>,
    /// % Complete as a fraction (0 to 1).
    pub percent: Option<f64>,
    pub finished: bool,
}

/// Where the progress line turns for an activity, or None when it passes the activity at the data date: an activity
/// that has started or should have (its start on or before the data date) and is not finished. By the baseline, the
/// point is the data date moved by how far the current start (or finish) lies before the baseline's; by the activity,
/// it is the point along its bar its % Complete reaches, or where its remaining duration begins.
pub fn progress_point(points: ProgressPoints, a: &ProgressInput, data_date: NaiveDateTime) -> Option<NaiveDateTime> {
    let start = a.start?;
    if a.finished || start > data_date {
        return None;
    }
    match points {
        ProgressPoints::BaselineStart => a.baseline.map(|(b, _)| data_date + (b - start)),
        ProgressPoints::BaselineFinish => {
            let finish = a.finish?;
            a.baseline.map(|(_, b)| data_date + (b - finish))
        }
        ProgressPoints::PercentComplete => {
            let finish = a.finish?;
            let pct = a.percent?.clamp(0., 1.);
            Some(start + Duration::minutes(((finish - start).num_minutes() as f64 * pct).round() as i64))
        }
        ProgressPoints::RemainingDuration => a.remaining_start.or(Some(data_date)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }
    fn anchors() -> TimescaleAnchors {
        TimescaleAnchors {
            project_start: NaiveDate::from_ymd_opt(2026, 11, 2),
            project_finish: NaiveDate::from_ymd_opt(2027, 3, 31),
            data_date: NaiveDate::from_ymd_opt(2026, 12, 1),
            today: NaiveDate::from_ymd_opt(2026, 11, 21).unwrap(),
            week_start: chrono::Weekday::Sun,
        }
    }

    #[test]
    fn vertical_lines_step_from_their_start_and_a_major_line_replaces_a_minor_one() {
        let mut o = BarChartOptions::default(); // minor every 1 month from PS, dotted
        let first = at("2026-11-01 00:00");
        let lines = vertical_lines(&o, first, 120., &anchors());
        let days: Vec<i64> = lines.iter().map(|(m, _, _)| m / 1440).collect();
        // From PS, every month:, 2 Dec, 2 Jan, 2 Feb (1 Mar is past 120 days).
        assert_eq!(days, [1, 31, 62, 93]);
        assert!(lines.iter().all(|(_, major, style)| !major && *style == LineStyle::Dot), "{lines:?}");
        o.major_columns = Some(VerticalLines { every: 1, interval: SightInterval::Quarter, style: LineStyle::Dash, from: "2026-11-02".into() });
        let lines = vertical_lines(&o, first, 120., &anchors());
        assert_eq!(lines.len(), 4, "2 Nov and 2 Feb are major, not drawn twice");
        assert_eq!(lines.iter().filter(|l| l.1).map(|l| l.0 / 1440).collect::<Vec<_>>(), [1, 93]);
        o.minor_columns = Some(VerticalLines { every: 1, interval: SightInterval::Day, style: LineStyle::Dot, from: "PS".into() });
        assert!(vertical_lines(&o, first, 36_000., &anchors()).iter().all(|l| l.1), "too dense minor lines are not drawn");
    }

    #[test]
    fn hour_shift_and_year_lines_follow_reference_periods() {
        let first = at("2026-11-02 00:00");
        let mut o = BarChartOptions::default();
        o.minor_columns = Some(VerticalLines { every: 6, interval: SightInterval::Hour, style: LineStyle::Dot, from: "PS".into() });
        // Every six hours over two days (PS): 00, 06, 12, 18 each day.
        let hours: Vec<i64> = vertical_lines(&o, first, 2., &anchors()).iter().map(|l| l.0 / 60).collect();
        assert_eq!(hours, [0, 6, 12, 18, 24, 30, 36, 42]);
        // Shifts starting at 06:00 and 14:00 and 22:00: every shift period.
        o.minor_columns = Some(VerticalLines { every: 1, interval: SightInterval::Shift, style: LineStyle::Solid, from: "PS".into() });
        let shifts: Vec<i64> = vertical_lines_with(&o, first, 2., &anchors(), &[6, 14, 22]).iter().map(|l| l.0 / 60).collect();
        assert_eq!(shifts, [6, 14, 22, 30, 38, 46]);
        // Every second shift keeps its cadence across midnight.
        o.minor_columns.as_mut().unwrap().every = 2;
        let every_other: Vec<i64> = vertical_lines_with(&o, first, 2., &anchors(), &[6, 14, 22]).iter().map(|l| l.0 / 60).collect();
        assert_eq!(every_other, [6, 22, 38]);
        // With no shifts a shift is the day.
        let days: Vec<i64> = vertical_lines(&o, first, 6., &anchors()).iter().map(|l| l.0 / 1440).collect();
        assert_eq!(days, [0, 2, 4]);
        // A started-long-ago hour cadence stays on its phase.
        o.minor_columns = Some(VerticalLines { every: 5, interval: SightInterval::Hour, style: LineStyle::Solid, from: "2026-10-01".into() });
        let lines = vertical_lines(&o, first, 1., &anchors());
        let back = (first - at("2026-10-01 00:00")).num_hours();
        assert!(lines.iter().all(|l| (back + l.0 / 60) % 5 == 0), "{lines:?}");
        // Year major lines.
        o.minor_columns = None;
        o.major_columns = Some(VerticalLines { every: 1, interval: SightInterval::Year, style: LineStyle::Solid, from: "2027-01-01".into() });
        let years: Vec<i64> = vertical_lines(&o, first, 700., &anchors()).iter().map(|l| l.0 / 1440).collect();
        assert_eq!(years, [(at("2027-01-01 00:00") - first).num_days(), (at("2028-01-01 00:00") - first).num_days()]);
    }

    #[test]
    fn the_legend_lists_the_drawn_bars_in_list_order() {
        let mut g = GanttSettings::default();
        let names: Vec<String> = legend_entries(&g).into_iter().map(|(_, r)| r.name).collect();
        assert_eq!(names, ["Actual Work", "Remaining Work", "Critical Remaining Work", "Remaining Level of Effort", "Milestone", "Summary"]);
        g.bars.entry(sam_domain::layouts::BarKind::Baseline).or_default().show = Some(true);
        g.bars.entry(sam_domain::layouts::BarKind::Planned).or_default().name = Some("Remaining Work".into());
        g.order = vec![sam_domain::layouts::BarKind::Planned, sam_domain::layouts::BarKind::Baseline];
        let names: Vec<String> = legend_entries(&g).into_iter().map(|(_, r)| r.name).collect();
        // The standard name for the baseline bar, as the Bars list shows it.
        assert_eq!(names, ["Remaining Work", "Primary Baseline"]);
    }

    #[test]
    fn progress_points_follow_reference_four_choices() {
        let dd = at("2026-12-01 08:00");
        let a = ProgressInput {
            start: Some(at("2026-11-20 08:00")),
            finish: Some(at("2026-12-10 17:00")),
            remaining_start: Some(at("2026-12-01 08:00")),
            baseline: Some((at("2026-11-18 08:00"), at("2026-12-08 17:00"))),
            percent: Some(0.5),
            finished: false,
        };
        // Started two days after its baseline start: the line bends two days left of the data date.
        assert_eq!(progress_point(ProgressPoints::BaselineStart, &a, dd), Some(at("2026-11-29 08:00")));
        assert_eq!(progress_point(ProgressPoints::BaselineFinish, &a, dd), Some(at("2026-11-29 08:00")));
        let half = at("2026-11-20 08:00") + (at("2026-12-10 17:00") - at("2026-11-20 08:00")) / 2;
        assert_eq!(progress_point(ProgressPoints::PercentComplete, &a, dd), Some(half));
        assert_eq!(progress_point(ProgressPoints::RemainingDuration, &a, dd), Some(dd));
        // Not started yet, finished, or with no baseline: the line passes at the data date.
        let later = ProgressInput { start: Some(at("2026-12-05 08:00")), ..a };
        assert_eq!(progress_point(ProgressPoints::BaselineFinish, &later, dd), None);
        assert_eq!(progress_point(ProgressPoints::BaselineFinish, &ProgressInput { finished: true, ..a }, dd), None);
        assert_eq!(progress_point(ProgressPoints::BaselineStart, &ProgressInput { baseline: None, ..a }, dd), None);
    }

    #[test]
    fn labels_are_cut_to_the_limit_and_the_draft_writes_back_only_a_changed_relationship_choice() {
        let mut o = BarChartOptions::default();
        assert_eq!(limit_label("Excavation and footings", &o), "Excavation and footings");
        o.label_limit = Some(10);
        assert_eq!(limit_label("Excavation and footings", &o), "Excavation");
        let mut gantt = GanttSettings::default();
        let mut draft = Draft::new(&gantt);
        assert!(draft.relationships);
        draft.apply(&mut gantt);
        assert_eq!(gantt.relationship_lines, None, "unchanged: still follows the View menu");
        draft.relationships = false;
        draft.options.label_limit = Some(12);
        draft.apply(&mut gantt);
        assert_eq!((gantt.relationship_lines, gantt.options.label_limit), (Some(false), Some(12)));
    }
}
