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
use crate::lang::{told, tr, trs};
use eframe::egui;
use sam_domain::layouts::{
    BarChartOptions, GanttSettings, LineStyle, ProgressBaseline, ProgressPoints, SightInterval, VerticalLines,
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
.selected_text(told(style.label()))
.width(crate::kit::within(ui, 110.))
.show_ui(ui, |ui| {
            for s in LineStyle::ALL {
                ui.selectable_value(style, s, told(s.label()));
            }
        })
.response
.accessible_name(told(name));
}

fn every(ui: &mut egui::Ui, name: &str, value: &mut u16) {
    ui.add(egui::DragValue::new(value).range(1..=MAX_SIGHT_EVERY)).accessible_name(told(name));
}

/// The standard indented "Style" line under a sight-line switch: the caption and the line-style list, greyed with the switch off
///.
fn style_row(ui: &mut egui::Ui, on: bool, salt: &str, name: &str, style: &mut LineStyle) {
    crate::kit::row(ui, |ui| {
        ui.add_space(crate::layout::SP_XL);
        ui.label(tr("Style"));
        ui.add_enabled_ui(on, |ui| style_combo(ui, salt, name, style));
    });
}

/// One vertical line's two grid rows in the standard arrangement: the switch, every n and the period
/// (the standard list for the line); then the Style line and the start (the standard date-range box), captioned "Start" on the first.
/// Quarter list).
fn vertical_row(ui: &mut egui::Ui, salt: &str, caption: &str, lines: &mut Option<VerticalLines>, default: VerticalLines, periods: &[SightInterval], start_caption: bool) {
    let mut on = lines.is_some();
    if ui.checkbox(&mut on, told(caption)).changed() {
        *lines = on.then(|| lines.clone().unwrap_or(default.clone()));
    }
    let mut shown = lines.clone().unwrap_or(default);
    ui.add_enabled_ui(on, |ui| every(ui, &format!("Vertical {caption} (number of periods)"), &mut shown.every));
    ui.add_enabled_ui(on, |ui| {
        egui::ComboBox::from_id_salt(("bar-chart-options-interval", salt))
.selected_text(told(shown.interval.label()))
.width(90.)
.show_ui(ui, |ui| {
                for &i in periods {
                    ui.selectable_value(&mut shown.interval, i, told(i.label()));
                }
            })
.response
.accessible_name(trs(format!("Vertical {caption} (period)")));
    });
    ui.end_row();
    style_row(ui, on, salt, &format!("Vertical {caption} (line style)"), &mut shown.style);
    if start_caption {
        ui.label(tr("Start"));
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
    crate::kit::row(ui, |ui| {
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
                ui.checkbox(&mut draft.relationships, tr("Show Relationships"));
            }
            ui.checkbox(&mut o.show_legend, tr("Show Legend"));
            crate::kit::row(ui, |ui| {
                let kept = egui::Id::new("bar-chart-options-label-limit");
                let remembered: Option<u16> = ui.data(|d| d.get_temp(kept));
                let mut on = o.label_limit.is_some();
                if ui.checkbox(&mut on, tr("Limit text label characters to")).changed() {
                    o.label_limit = on.then_some(o.label_limit.or(remembered).unwrap_or(10));
                }
                let mut n = o.label_limit.or(remembered).unwrap_or(10);
                if ui.add(egui::DragValue::new(&mut n).range(1..=MAX_LABEL_LIMIT)).accessible_name(tr("Label characters")).changed() {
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
                    let caption = ui.label(tr("Width"));
                    ui.add(egui::DragValue::new(&mut o.notebook_width).range(MIN_NOTEBOOK_SIZE..=MAX_NOTEBOOK_SIZE)).labelled_by(caption.id);
                    ui.end_row();
                    let caption = ui.label(tr("Height"));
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
                if ui.radio(bands, tr("Collapse to grouping bands")).clicked() {
                    o.collapse_to = CollapseTo::GroupingBands;
                }
                crate::kit::row(ui, |ui| {
                    ui.add_space(crate::layout::SP_LG);
                    ui.add_enabled(bands, egui::Checkbox::new(&mut o.collapsed_relationships, tr("Show relationships for collapsed bars")));
                });
                if ui.radio(!bands, tr("Collapse to individual bars to minimize space")).clicked() {
                    o.collapse_to = CollapseTo::IndividualBars;
                }
                crate::kit::row(ui, |ui| {
                    ui.add_space(crate::layout::SP_LG);
                    ui.add_enabled(!bands, egui::Checkbox::new(&mut o.collapsed_overlap_labels, tr("Allow overlapping of bar labels")));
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
                crate::kit::set_width(ui, wide - 14.);
                crate::layout::form_grid("bar-chart-options-horizontal").num_columns(3).show(ui, |ui| {
                    let mut on = o.major_rows.is_some();
                    if ui.checkbox(&mut on, tr("Show Major Lines")).changed() {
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
                    if ui.checkbox(&mut on, tr("Show Minor Lines every")).changed() {
                        o.minor_rows = on.then_some(o.minor_rows.unwrap_or((5, LineStyle::Dot)));
                    }
                    let (mut n, mut style) = o.minor_rows.unwrap_or((5, LineStyle::Dot));
                    ui.add_enabled_ui(on, |ui| every(ui, "Horizontal Show Minor Lines every (rows)", &mut n));
                    ui.add_enabled(on, egui::Label::new(tr("Rows")));
                    ui.end_row();
                    style_row(ui, on, "minor-rows", "Horizontal Show Minor Lines (line style)", &mut style);
                    ui.end_row();
                    if on {
                        o.minor_rows = Some((n, style));
                    }
                });
            });
            crate::layout::section(ui, "Vertical Lines", |ui| {
                crate::kit::set_width(ui, wide - 14.);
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
                let caption = ui.label(tr("Line Width"));
                ui.add(egui::DragValue::new(&mut o.progress_width).range(MIN_LINE_WIDTH..=MAX_LINE_WIDTH)).labelled_by(caption.id);
                ui.end_row();
                ui.label(tr("Color"));
                crate::compat_pickers::color_button_hex(ui, "progress-line-color", "Progress line color", &mut o.progress_color);
                ui.end_row();
                // The standard two baselines: the project's own and the user's primary baseline.
                let caption = ui.label(tr("Baseline to use for calculating progress line"));
                egui::ComboBox::from_id_salt("bar-chart-options-baseline").selected_text(told(o.progress_baseline.label())).show_ui(ui, |ui| {
                    for b in ProgressBaseline::ALL {
                        ui.selectable_value(&mut o.progress_baseline, b, told(b.label()));
                    }
                }).response.labelled_by(caption.id);
                ui.end_row();
            });
            let baseline = matches!(o.progress_points, ProgressPoints::BaselineStart | ProgressPoints::BaselineFinish);
            if ui.radio(baseline, tr("Based on difference between current and baseline activity's")).clicked() && !baseline {
                o.progress_points = ProgressPoints::BaselineFinish;
            }
            ui.add_enabled_ui(baseline, |ui| {
                ui.indent("progress-baseline", |ui| {
                    let mut p = if baseline { o.progress_points } else { ProgressPoints::BaselineFinish };
                    egui::ComboBox::from_id_salt("bar-chart-options-baseline-date")
.selected_text(if p == ProgressPoints::BaselineStart { tr("Start Date") } else { tr("Finish Date") })
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut p, ProgressPoints::BaselineStart, tr("Start Date"));
                            ui.selectable_value(&mut p, ProgressPoints::BaselineFinish, tr("Finish Date"));
                        })
.response
.accessible_name(tr("Baseline activity date"));
                    if baseline {
                        o.progress_points = p;
                    }
                });
            });
            if ui.radio(!baseline, tr("By connecting progress points based on activity's")).clicked() && baseline {
                o.progress_points = ProgressPoints::PercentComplete;
            }
            ui.add_enabled_ui(!baseline, |ui| {
                ui.indent("progress-points", |ui| {
                    let mut p = if baseline { ProgressPoints::PercentComplete } else { o.progress_points };
                    egui::ComboBox::from_id_salt("bar-chart-options-points")
.selected_text(if p == ProgressPoints::RemainingDuration { tr("Remaining Duration") } else { tr("Percent Complete") })
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut p, ProgressPoints::PercentComplete, tr("Percent Complete"));
                            ui.selectable_value(&mut p, ProgressPoints::RemainingDuration, tr("Remaining Duration"));
                        })
.response
.accessible_name(tr("Progress point basis"));
                    if !baseline {
                        o.progress_points = p;
                    }
                });
            });
        }
        Tab::DataDate => {
            crate::layout::form_grid("bar-chart-options-data-date").num_columns(2).show(ui, |ui| {
                ui.label(tr("Line Style"));
                style_combo(ui, "data-date", "Data date line style", &mut o.data_date_style);
                ui.end_row();
                let caption = ui.label(tr("Line Width"));
                ui.add(egui::DragValue::new(&mut o.data_date_width).range(MIN_LINE_WIDTH..=MAX_LINE_WIDTH)).labelled_by(caption.id);
                ui.end_row();
                ui.label(tr("Color"));
                crate::compat_pickers::color_button_hex(ui, "data-date-color", "Data date line color", &mut o.data_date_color);
                ui.end_row();
            });
        }
    });
    if let Err(e) = draft.options.validate() {
        ui.colored_label(crate::theme::CRITICAL, told(e));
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
    // On a phone the window is as wide as the screen leaves it, and its parts end there.
    let width = if crate::kit::in_bar(ui) { (crate::dialogs::dialog_room(ui).x - 14.).min(520.) } else { 520. };
    crate::kit::window_edge(ui, width);
    ui.set_min_width(width);
    ui.set_max_width(width + 16. + crate::dialogs::COLUMN_BUTTON.x);
    crate::dialogs::column_start(ui, ui.max_rect().left() + width + 16.);
    let answer = ui.scope(|ui| {
        ui.set_max_width(width);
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
    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Options...").min_size(crate::compat_dictionary::COLUMN_BUTTON)).clicked() {
        ctx.data_mut(|d| d.insert_temp(dialog_id(), Draft::new(gantt)));
    }
    let Some(mut draft) = ctx.data(|d| d.get_temp::<Draft>(dialog_id())) else { return false };
    let shown = crate::theme::Modal::new(dialog_id().with("modal")).show(&ctx, |ui| column_modal(ui, &mut draft));
    let result = shown.inner.or(crate::kit::dismissed(&shown).then_some(false));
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
    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Options...").min_size(crate::compat_dictionary::COLUMN_BUTTON)).clicked() {
        ctx.data_mut(|d| d.insert_temp(dialog_id(), Draft::projects(options)));
    }
    let Some(mut draft) = ctx.data(|d| d.get_temp::<Draft>(dialog_id())) else { return false };
    let shown = crate::theme::Modal::new(dialog_id().with("modal")).show(&ctx, |ui| column_modal(ui, &mut draft));
    let result = shown.inner.or(crate::kit::dismissed(&shown).then_some(false));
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

pub use sam_ui_kit::bar_chart_options::*;

#[cfg(test)]
mod tests {
    use super::*;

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
