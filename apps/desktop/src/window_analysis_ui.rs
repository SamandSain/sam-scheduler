//! Tools > Window Analysis:
//! the Window Analysis view (WA-RES: the window table, the summary, the forecast-finish step chart) and its details tabs
//! (WA-TAB-*), and the Analyst Note window (WA-NOTE). Every number comes from `sam_commands::window_analysis`; this file
//! only draws it, from the kit and the theme's tokens.
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::kit::{self, Btn, Col};
use crate::layout::{SP_LG, SP_MD, SP_SM, SP_XS};
use crate::theme;
use eframe::egui::{self, Color32, Stroke};
use sam_commands::window_analysis::report::{
    AnalystNote, Amount, Basis, CheckResult, PathActivity, ProgressResult, Report, RevisionKind, Unit, Window,
};

/// The open analysis in the main window.
#[derive(Default)]
pub(crate) struct WaState {
    pub(crate) report: Option<Report>,
    /// The chosen window (row of the table), which the chart's band and the details show.
    pub(crate) chosen: usize,
    /// The details tab.
    pub(crate) tab: usize,
    /// The name the analysis is saved under in the workspace, once saved.
    pub(crate) saved: Option<String>,
    /// The analyst's notes changed since the file was last written.
    pub(crate) unsaved_notes: bool,
}

/// What a click in the view asks the App to do once the view is drawn.
enum Act {
    Open,
    Note(usize),
    Export,
}

const TABS: [&str; 7] = ["Longest Path", "Progress", "Revisions", "Half-Step", "Checks", "Settings", "Note"];
const MINUS: char = '\u{2212}';

/// "+5d", "−5d", "0d": a movement in the analysis's unit (working or calendar days), two decimals at most.
pub(crate) fn signed(a: &Amount) -> String {
    let d = a.days.abs();
    let mut text = if (d - d.round()).abs() < 0.005 { format!("{:.0}", d.round()) } else { format!("{d:.2}") };
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    match a.minutes.signum() {
        1 => format!("+{text}d"),
        -1 => format!("{MINUS}{text}d"),
        _ => "0d".into(),
    }
}
/// A count with its noun: 1 warning, 2 warnings.
pub(crate) fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
fn signed_opt(a: &Option<Amount>) -> String {
    a.as_ref().map(signed).unwrap_or_default()
}
/// A delay in the late colour, a gain in the gain colour, no change in ink.
fn tone(a: &Option<Amount>) -> Color32 {
    match a.map(|a| a.minutes.signum()) {
        Some(1) => theme::LATE_TEXT,
        Some(-1) => theme::GAIN_TEXT,
        _ => theme::INK,
    }
}
fn day(stored: &Option<String>) -> String {
    stored.as_deref().map(crate::rate_display::date).unwrap_or_default()
}
fn span_days(span: &Option<sam_commands::window_analysis::report::Span>) -> String {
    span.map(|s| {
        let d = s.days;
        if (d - d.round()).abs() < 0.005 { format!("{:.0}d", d.round()) } else { format!("{d:.2}d") }
    })
.unwrap_or_default()
}
fn unit_words(report: &Report) -> String {
    match report.settings.unit {
        Unit::WorkingDays => {
            let calendar = report.settings.calendar.clone().or_else(|| report.windows.first().map(|w| w.calendar.id.clone())).unwrap_or_default();
            if calendar.is_empty() { "working days".into() } else { format!("working days on {calendar}") }
        }
        Unit::CalendarDays => "calendar days".into(),
    }
}
/// "UP03 · 05-Apr-27": an update's label and data date.
fn update_at(label: &str, data_date: &str) -> String {
    format!("{label} \u{b7} {}", crate::rate_display::date(data_date))
}

impl App {
    /// The Window Analysis view's upper part (WA-RES): its heading line, the window table with the summary under it, and the
    /// forecast-finish chart beside them. With no analysis open it says how to make one.
    pub(crate) fn window_analysis_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut state = std::mem::take(&mut self.window_analysis);
        let act = draw_view(&mut state, ui);
        self.window_analysis = state;
        match act {
            Some(Act::Open) => self.run(crate::menus::Cmd::WindowAnalysis, ctx),
            Some(Act::Note(i)) => self.open_window_note(i),
            Some(Act::Export) => self.run(crate::menus::Cmd::WindowAnalysisExport, ctx),
            None => {}
        }
    }

    /// The details pane of the Window Analysis view: the chosen window's tabs (WA-TAB-*).
    pub(crate) fn window_analysis_details(&mut self, ui: &mut egui::Ui) {
        let mut state = std::mem::take(&mut self.window_analysis);
        let act = draw_details(&mut state, ui);
        self.window_analysis = state;
        if let Some(Act::Note(i)) = act {
            self.open_window_note(i);
        }
    }

    fn open_window_note(&mut self, window: usize) {
        let Some(w) = self.window_analysis.report.as_ref().and_then(|r| r.windows.get(window)) else { return };
        let codes = self.window_analysis.report.as_ref().map(used_codes).unwrap_or_default();
        let note = w.note.clone().unwrap_or(AnalystNote { code: String::new(), text: String::new() });
        let draft = WaNote { window, title: format!("Analyst Note: {}", w.id), heading: note_heading(w), code: note.code, text: note.text, codes };
        self.open_dialog(crate::dialogs::Dialog::WindowAnalysisNote(Box::new(draft)));
    }
}

/// The cause codes this analysis already uses, for the Cause code list (the analyst's own words, never SAM's).
fn used_codes(report: &Report) -> Vec<String> {
    let mut codes: Vec<String> = report.windows.iter().filter_map(|w| w.note.as_ref()).map(|n| n.code.clone()).filter(|c| !c.trim().is_empty()).collect();
    codes.sort();
    codes.dedup();
    codes
}

fn note_heading(w: &Window) -> String {
    let mut line = format!(
        "{} \u{b7} {} ({}) to {} ({})",
        w.id, w.from_update, crate::rate_display::date(&w.from_data_date), w.to_update, crate::rate_display::date(&w.to_data_date)
);
    if let Some(m) = &w.movement {
        line.push_str(&format!(" \u{b7} moved {}", signed(m)));
        if let (Some(p), Some(r)) = (&w.progress_effect, &w.revision_effect) {
            line.push_str(&format!(": progress {}, revisions {}", signed(p), signed(r)));
        }
    }
    line
}

fn draw_view(state: &mut WaState, ui: &mut egui::Ui) -> Option<Act> {
    let Some(report) = state.report.as_ref() else {
        let mut act = None;
        ui.add_space(SP_LG);
        egui::Frame::new().stroke(Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).inner_margin(egui::Margin::same(SP_LG as i8)).show(ui, |ui| {
            ui.set_max_width(crate::dialogs::TEXT_MEASURE);
            theme::strong(ui, tr("No window analysis is open"));
            ui.add(egui::Label::new(theme::paragraph(
                tr("A window analysis compares a project's schedule updates one period at a time: how far the forecast finish moved \
                 between each pair of updates, which activities moved it, and how much came from progress and how much from \
                 changes to the schedule. Choose the updates to begin."),
)).wrap());
            ui.add_space(SP_SM);
            if ui.add(kit::cmd("Window Analysis...")).clicked() {
                act = Some(Act::Open);
            }
        });
        return act;
    };
    let mut act = None;
    let chosen = state.chosen.min(report.windows.len().saturating_sub(1));
    // Heading line: the analysis, its span and what its numbers rest on.
    crate::kit::row(ui, |ui| {
        theme::heading(ui, "Window Analysis");
        let (first, last) = (report.updates.first(), report.updates.last());
        let span = match (first, last) {
            (Some(a), Some(b)) => format!("{} to {}", a.label, b.label),
            _ => String::new(),
        };
        // r28 walk L2: the line keeps clear of the commands and chips at the right of the row (it ran under "Half-step split
        // on" at 1440 wide); what does not fit ends in "..." and shows whole on hover.
        let line = format!(
            "{} \u{b7} {span} \u{b7} {}, {} \u{b7} {}",
            report.project_name,
            sam_commands::window_analysis::counted(report.summary.updates, "update", "updates"),
            sam_commands::window_analysis::counted(report.summary.windows, "window", "windows"),
            unit_words(report)
);
        let room = (ui.available_width() - 470.).max(160.);
        ui.allocate_ui(egui::vec2(room, ui.spacing().interact_size.y), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(told(line.as_str())).color(theme::SECONDARY)).truncate()).on_hover_text(told(line.as_str()));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // The view's commands stay in its heading row, in view at any window size.
            if ui.add(kit::cmd("Export...")).clicked() {
                act = Some(Act::Export);
            }
            if ui.add(kit::cmd("Note...")).on_hover_text(tr("The analyst's cause code and note for the chosen window")).clicked() {
                act = Some(Act::Note(chosen));
            }
            match report.settings.basis {
                Basis::SamRecalculation => theme::chip(ui, "Recalculated by SAM", theme::Chip::Slate),
                Basis::FileDates => theme::chip(ui, "The files' own dates", theme::Chip::Copper),
            };
            if report.settings.half_step && report.settings.basis == Basis::SamRecalculation {
                theme::chip(ui, "Half-step split on", theme::Chip::Blue);
            }
        });
    });
    ui.add_space(SP_SM);
    let rows: Vec<[String; 9]> = report.windows.iter().map(|w| {
        let mut driver = w.driving_activity.as_ref().map(|d| format!("{} {}", d.id, d.name)).unwrap_or_default();
        if w.path_moved {
            driver.push_str(" \u{b7} path moved");
        }
        [
            w.id.clone(),
            update_at(&w.from_update, &w.from_data_date),
            update_at(&w.to_update, &w.to_data_date),
            day(&w.finish_at_end),
            signed_opt(&w.movement),
            signed_opt(&w.cumulative),
            signed_opt(&w.progress_effect),
            signed_opt(&w.revision_effect),
            driver,
        ]
    }).collect();
    let total = {
        let s = &report.summary;
        let first = report.updates.first().map(|u| update_at(&u.label, &u.data_date)).unwrap_or_default();
        let last = report.updates.last().map(|u| update_at(&u.label, &u.data_date)).unwrap_or_default();
        [
            "All".to_owned(), first, last, day(&s.last_finish), signed_opt(&s.total_movement), String::new(),
            signed_opt(&s.total_progress_effect), signed_opt(&s.total_revision_effect),
            s.first_finish.as_ref().map(|f| format!("First update's finish {}", crate::rate_display::date(f))).unwrap_or_default(),
        ]
    };
    let heads = ["Window", "From update", "To update", "Finish at end", "Moved", "Total", "Progress", "Revisions", "Driving activity"];
    let cols: Vec<Col> = heads.iter().enumerate().map(|(i, h)| {
        let col = Col::fit(ui, h, rows.iter().map(|r| r[i].as_str()).chain(std::iter::once(total[i].as_str())));
        // The driving activity's name is long: it keeps a reading width and ends with "..." beyond it.
        if i == 8 { Col { width: col.width.min(260.), ..col } } else { col }
    }).collect();
    // Wide: the table with the summary under it and the chart beside them. Narrower (the view at 1280 with its side columns):
    // the table, then the summary and the chart side by side under it. All of it scrolls when the window is short, so the
    // details pane keeps its room (the walk: at 1280 x 820 a stacked chart pushed everything below the window).
    let table_w = kit::panel_width(ui, &cols);
    let beside = ui.available_width() - table_w - SP_SM >= 420.;
    egui::ScrollArea::vertical().id_salt("wa-view").auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = SP_SM;
        if beside {
            crate::kit::beside(ui, |ui| {
                let left = ui.vertical(|ui| {
                    window_table(ui, report, &rows, &total, &cols, chosen, &mut state.chosen, &mut act);
                    summary(ui, report, table_w);
                });
                let room = ui.available_width().max(300.);
                // The chart stacks its own parts top to bottom, whatever row it sits in (in a row its plot landed right of its bar).
                ui.vertical(|ui| chart(ui, report, chosen, egui::vec2(room, left.response.rect.height().max(300.))));
            });
        } else {
            window_table(ui, report, &rows, &total, &cols, chosen, &mut state.chosen, &mut act);
            crate::kit::beside(ui, |ui| {
                let width = (ui.available_width() * 0.42).clamp(320., 480.);
                let left = ui.vertical(|ui| summary(ui, report, width));
                let room = ui.available_width().max(300.);
                // r28 walk L1: the chart takes the height left in view (200 to 260 points, never less than the summary's), so its
                // lowest point is not under the details pane.
                let in_view = (ui.clip_rect().bottom() - left.response.rect.top() - SP_SM).clamp(200., 260.);
                ui.vertical(|ui| chart(ui, report, chosen, egui::vec2(room, left.response.rect.height().max(in_view))));
            });
        }
    });    act
}

/// The window table: one row per window (a delay in the late colour, a gain in the gain colour), then the totals row.
#[allow(clippy::too_many_arguments)]
fn window_table(ui: &mut egui::Ui, report: &Report, rows: &[[String; 9]], total: &[String; 9], cols: &[Col], chosen: usize, pick: &mut usize, act: &mut Option<Act>) {
    let height = kit::ROW_H * (rows.len().min(12) as f32 + 3.) + 2.;
    kit::list_panel(ui, "wa-windows", cols, height, Some("All Windows"), None, |ui| {
        for (i, (row, w)) in rows.iter().zip(&report.windows).enumerate() {
            let cells: Vec<(&str, Color32)> = row.iter().enumerate().map(|(c, text)| {
                let colour = match c {
                    4 => tone(&w.movement),
                    6 => tone(&w.progress_effect),
                    7 => tone(&w.revision_effect),
                    _ => theme::INK,
                };
                (text.as_str(), colour)
            }).collect();
            let response = kit::list_row_tinted(ui, cols, i == chosen, None, &cells);
            if response.clicked() {
                *pick = i;
            }
            if response.double_clicked() {
                *act = Some(Act::Note(i));
            }
        }
        let s = &report.summary;
        let tinted: Vec<(&str, Color32)> = total.iter().enumerate().map(|(c, text)| (text.as_str(), match c {
            4 => tone(&s.total_movement),
            6 => tone(&s.total_progress_effect),
            7 => tone(&s.total_revision_effect),
            _ => theme::INK,
        })).collect();
        let _ = kit::list_row_tinted(ui, cols, false, None, &tinted);
    });
}
/// The Summary box under the window table: the three totals, the split to scale, the path and the checks in words.
fn summary(ui: &mut egui::Ui, report: &Report, width: f32) {
    let s = &report.summary;
    egui::Frame::new().stroke(Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).inner_margin(egui::Margin::same(SP_SM as i8)).show(ui, |ui| {
        crate::kit::set_width(ui, width - 2. * SP_SM - 2.);
        theme::strong(ui, tr("Summary"));
        crate::kit::row(ui, |ui| {
            ui.spacing_mut().item_spacing.x = SP_LG;
            let figure = |ui: &mut egui::Ui, value: String, colour: Color32, caption: String| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(value).font(theme::semibold(theme::TITLE)).color(colour));
                    ui.label(egui::RichText::new(told(caption)).color(theme::SECONDARY));
                });
            };
            let moved = s.total_movement.as_ref().map(|m| format!("forecast finish moved ({} calendar days)", m.calendar_days)).unwrap_or_else(|| "forecast finish moved".into());
            figure(ui, signed_opt(&s.total_movement), tone(&s.total_movement), moved);
            if report.settings.half_step && report.settings.basis == Basis::SamRecalculation {
                figure(ui, signed_opt(&s.total_progress_effect), theme::ACTUAL_TEXT, "from progress".into());
                figure(ui, signed_opt(&s.total_revision_effect), theme::REVISION_TEXT, "from revisions".into());
            }
        });
        // The split to scale: progress then revisions (a gain is drawn by its size; the figures above carry the sign).
        if let (Some(p), Some(r)) = (&s.total_progress_effect, &s.total_revision_effect) {
            let (p, r) = (p.minutes.unsigned_abs() as f32, r.minutes.unsigned_abs() as f32);
            if p + r > 0. {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.), egui::Sense::hover());
                let split = rect.left() + rect.width() * p / (p + r);
                ui.painter().rect_filled(egui::Rect::from_x_y_ranges(rect.left()..=split, rect.y_range()), 2., theme::ACTUAL);
                ui.painter().rect_filled(egui::Rect::from_x_y_ranges(split..=rect.right(), rect.y_range()), 2., theme::REVISION);
            }
        }
        if s.path_moved_in.is_empty() {
            ui.label(tr("The driving path stayed the same in every window."));
        } else {
            ui.label(trs(format!("The driving path moved in {}.", s.path_moved_in.join(", "))));
        }
        if s.warnings + s.differences > 0 {
            ui.label(egui::RichText::new(trs(format!(
                "Checks: {} and {} against the files; every update is kept in (see Checks).",
                count(s.warnings, "warning", "warnings"), count(s.differences, "difference", "differences")
))).color(theme::SECONDARY));
        }
    });
}

/// Days since the common era for a stored "YYYY-MM-DD HH:MM" (minutes as a fraction), for the chart's scales.
fn day_number(stored: &str) -> Option<f64> {
    let t = chrono::NaiveDateTime::parse_from_str(stored, "%Y-%m-%d %H:%M").ok()?;
    use chrono::{Datelike, Timelike};
    Some(f64::from(t.date().num_days_from_ce()) + f64::from(t.time().num_seconds_from_midnight()) / 86_400.)
}

/// The forecast finish by update (WA-RES chart): each update's finish at its data date as a step; at each window's end a
/// bar from the earlier finish to the half-step (progress, blue) and on to the later finish (revisions, violet); gains point
/// down; the chosen window's band in the blue tint; the first update's finish as a dashed line. Drawn to scale.
fn chart(ui: &mut egui::Ui, report: &Report, chosen: usize, size: egui::Vec2) {
    egui::Frame::new().stroke(Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| {
        let _ = kit::display_bar(ui, "Forecast finish by update", size.x - 2.);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(size.x - 2., (size.y - kit::ROW_H - 26.).max(140.)), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let font = theme::font(theme::CHART);
        let finish_of = |u: &sam_commands::window_analysis::report::UpdateRow| match report.settings.basis {
            Basis::SamRecalculation => u.sam_finish.clone(),
            Basis::FileDates => u.file_finish.clone(),
        };
        let points: Vec<(f64, f64)> = report.updates.iter().filter(|u| u.included).filter_map(|u| Some((day_number(&u.data_date)?, day_number(&finish_of(u)?)?))).collect();
        let mut ys: Vec<f64> = points.iter().map(|p| p.1).collect();
        ys.extend(report.windows.iter().filter_map(|w| w.half_step_finish.as_deref().and_then(day_number)));
        if points.len() < 2 || ys.is_empty() {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, tr("Two calculated updates are needed for the chart."), theme::font(theme::BODY), theme::SECONDARY);
            return;
        }
        let (x0, x1) = (points.first().map_or(0., |p| p.0) - 7., points.last().map_or(0., |p| p.0) + 7.);
        let (mut y0, mut y1) = (ys.iter().copied().fold(f64::MAX, f64::min) - 4., ys.iter().copied().fold(f64::MIN, f64::max) + 4.);
        if y1 - y0 < 14. {
            y0 -= 7.;
            y1 += 7.;
        }
        let label_w = painter.layout_no_wrap("00-Mmm-00".into(), font.clone(), theme::SECONDARY).size().x + SP_SM;
        let plot = egui::Rect::from_min_max(egui::pos2(rect.left() + label_w + SP_SM, rect.top() + 20.), egui::pos2(rect.right() - SP_MD, rect.bottom() - 30.));
        let x = |d: f64| plot.left() + ((d - x0) / (x1 - x0)) as f32 * plot.width();
        let y = |d: f64| plot.bottom() - ((d - y0) / (y1 - y0)) as f32 * plot.height();
        // The chosen window's band.
        if let Some(w) = report.windows.get(chosen)
            && let (Some(a), Some(b)) = (day_number(&w.from_data_date), day_number(&w.to_data_date))
        {
            painter.rect_filled(egui::Rect::from_x_y_ranges(x(a)..=x(b), plot.y_range()), 0., theme::BLUE_TINT);
        }
        // Finish-date grid: days, weeks, months or years, as many as the height leaves room for (a line every 4 weeks at most
        // ran the dates into each other on a project whose finish moved by a year or more).
        let calendar_day = |d: f64| chrono::NaiveDate::from_num_days_from_ce_opt(d as i32).unwrap_or_default();
        let marks = |from: f64, to: f64, most: f32| sam_commands::schedule_comparison::axis_marks(calendar_day(from.ceil()), calendar_day(to), most as usize);
        let of_day = |d: chrono::NaiveDate| f64::from(chrono::Datelike::num_days_from_ce(&d));
        for (date, _) in marks(y0, y1, plot.height() / 24.) {
            let at = y(of_day(date));
            painter.line_segment([egui::pos2(plot.left(), at), egui::pos2(plot.right(), at)], Stroke::new(1., theme::GRID_LINE));
            painter.text(egui::pos2(plot.left() - SP_XS, at), egui::Align2::RIGHT_CENTER, crate::rate_display::day_text(date), font.clone(), theme::SECONDARY);
        }
        painter.line_segment([plot.left_bottom(), plot.right_bottom()], Stroke::new(1., theme::BORDER));
        painter.line_segment([plot.left_top(), plot.left_bottom()], Stroke::new(1., theme::BORDER));
        // Ticks along the data dates, as many as their names leave room for. A name that would run into the "Data date" caption at the
        // right keeps its tick and leaves out its name (r29: "May" ran over the caption once the chart showed whole).
        {
            let caption_left = plot.right() - painter.layout_no_wrap("Data date".into(), font.clone(), theme::SECONDARY).size().x - SP_SM;
            let widest = painter.layout_no_wrap("30 Sep 2026".into(), font.clone(), theme::SECONDARY).size().x + SP_MD;
            for (date, name) in marks(x0, x1, plot.width() / widest) {
                let at = x(of_day(date));
                painter.line_segment([egui::pos2(at, plot.bottom()), egui::pos2(at, plot.bottom() + 4.)], Stroke::new(1., theme::BORDER));
                let half = painter.layout_no_wrap(name.clone(), font.clone(), theme::SECONDARY).size().x / 2.;
                if at + half < caption_left {
                    painter.text(egui::pos2(at, plot.bottom() + 6.), egui::Align2::CENTER_TOP, name, font.clone(), theme::SECONDARY);
                }
            }
        }
        painter.text(egui::pos2(plot.right(), rect.bottom() - 2.), egui::Align2::RIGHT_BOTTOM, tr("Data date"), font.clone(), theme::SECONDARY);
        painter.text(egui::pos2(rect.left() + SP_XS, rect.top() + 2.), egui::Align2::LEFT_TOP, tr("Forecast finish"), font.clone(), theme::SECONDARY);
        // The first update's finish.
        let base = y(points[0].1);
        let mut dash = plot.left();
        while dash < plot.right() {
            painter.line_segment([egui::pos2(dash, base), egui::pos2((dash + 4.).min(plot.right()), base)], Stroke::new(1., theme::NOT_STARTED));
            dash += 7.;
        }
        // Each window: the earlier finish carried to the window's end, then the split bar.
        for (i, w) in report.windows.iter().enumerate() {
            let (Some(a), Some(b)) = (day_number(&w.from_data_date), day_number(&w.to_data_date)) else { continue };
            painter.text(egui::pos2((x(a) + x(b)) / 2., plot.top() - 4.), egui::Align2::CENTER_BOTTOM, &w.id, if i == chosen { theme::semibold(theme::CHART) } else { font.clone() }, if i == chosen { theme::BLUE } else { theme::SECONDARY });
            let Some(start) = w.finish_at_start.as_deref().and_then(day_number) else { continue };
            let mut dot = x(a);
            while dot < x(b) {
                painter.line_segment([egui::pos2(dot, y(start)), egui::pos2((dot + 2.).min(x(b)), y(start))], Stroke::new(1.5, theme::NOT_STARTED));
                dot += 4.;
            }
            let end = w.finish_at_end.as_deref().and_then(day_number);
            let half = w.half_step_finish.as_deref().and_then(day_number);
            let bar = |from: f64, to: f64, colour: Color32| {
                let (top, bottom) = (y(from).min(y(to)), y(from).max(y(to)));
                painter.rect_filled(egui::Rect::from_x_y_ranges(x(b) - 4.0..=x(b) + 4.0, top..=bottom.max(top + 1.)), 0., colour);
            };
            match (half, end) {
                (Some(h), Some(e)) => {
                    bar(start, h, theme::ACTUAL);
                    bar(h, e, theme::REVISION);
                }
                (None, Some(e)) => bar(start, e, theme::INK),
                _ => {}
            }
        }
        for (dx, dy) in &points {
            painter.circle(egui::pos2(x(*dx), y(*dy)), 4., theme::INK, Stroke::new(1.5, theme::CANVAS));
        }
        let mut last_words = String::new();
        if let (Some(last), Some(total)) = (points.last(), &report.summary.total_movement) {
            let text = format!("{} \u{b7} {}", day(&report.summary.last_finish), signed(total));
            let _ = last;
            last_words = format!("Last finish {text}");
        }
        // The chart in words, for a screen reader and the window walk.
        let words = format!("Forecast finish from {} to {}", day(&report.summary.first_finish), day(&report.summary.last_finish));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, told(words.clone())));
        crate::kit::row(ui, |ui| {
            ui.add_space(SP_SM);
            let key = |ui: &mut egui::Ui, colour: Color32, text: &str| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(10., 10.), egui::Sense::hover());
                ui.painter().rect_filled(r, 0., colour);
                ui.label(egui::RichText::new(told(text)).color(theme::SECONDARY));
            };
            key(ui, theme::ACTUAL, "Progress effect");
            key(ui, theme::REVISION, "Revision effect");
            key(ui, theme::INK, "Update's finish");
            ui.label(egui::RichText::new(tr("Gains point down")).color(theme::SECONDARY));
            if !last_words.is_empty() {
                ui.label(egui::RichText::new(told(&last_words)).font(theme::semibold(theme::BODY)));
            }
        });
    });
}

/// A details table row: each cell a plain label (the kit's tab_table draws the frame, the band and the stripes).
fn cells(ui: &mut egui::Ui, row: &[String]) {
    for c in row {
        ui.label(c);
    }
    ui.end_row();
}

fn on_path_words(p: &PathActivity) -> String {
    let yn = |b: bool| if b { "Yes" } else { "No" };
    if p.added {
        format!("Added \u{b7} {}", yn(p.on_path_at_end))
    } else if p.deleted {
        format!("{} \u{b7} Deleted", yn(p.on_path_at_start))
    } else {
        format!("{} \u{b7} {}", yn(p.on_path_at_start), yn(p.on_path_at_end))
    }
}

fn path_row(p: &PathActivity) -> Vec<String> {
    vec![
        p.id.clone(), p.name.clone(), on_path_words(p), day(&p.finish_at_start), day(&p.finish_at_end), signed_opt(&p.moved),
        span_days(&p.total_float_at_end), p.why.clone(),
    ]
}

fn progress_words(r: &sam_commands::window_analysis::report::ProgressRow) -> String {
    match r.result {
        ProgressResult::OnPlan => "On plan".into(),
        ProgressResult::Behind => match &r.finish_movement {
            Some(m) => format!("Behind: finish {}", signed(m)),
            None => "Behind".into(),
        },
        ProgressResult::Early => "Early".into(),
        ProgressResult::NotStarted => "Not started".into(),
        ProgressResult::Removed => "Not in the later update".into(),
    }
}

fn revision_words(kind: RevisionKind) -> &'static str {
    match kind {
        RevisionKind::ActivityAdded => "Activity added",
        RevisionKind::ActivityDeleted => "Activity deleted",
        RevisionKind::Duration => "Duration",
        RevisionKind::Relationship => "Relationship",
        RevisionKind::Lag => "Lag",
        RevisionKind::Constraint => "Constraint",
        RevisionKind::Calendar => "Calendar",
        RevisionKind::Wbs => "WBS",
        RevisionKind::ActivityType => "Activity type",
        RevisionKind::Settings => "Schedule settings",
        RevisionKind::Other => "Other",
    }
}

fn check_words(result: CheckResult) -> &'static str {
    match result {
        CheckResult::Pass => "OK",
        CheckResult::Warning => "Warning",
        CheckResult::Difference => "Difference",
        CheckResult::NotChecked => "Not checked",
        CheckResult::Error => "Could not calculate",
    }
}

fn draw_details(state: &mut WaState, ui: &mut egui::Ui) -> Option<Act> {
    let Some(report) = state.report.as_ref() else {
        ui.label(egui::RichText::new(tr("The chosen window's driving path, progress, revisions and split show here.")).color(theme::SECONDARY));
        return None;
    };
    let Some(w) = report.windows.get(state.chosen.min(report.windows.len().saturating_sub(1))) else { return None };
    let index = state.chosen.min(report.windows.len().saturating_sub(1));
    let mut act = None;
    let mut tab = state.tab.min(TABS.len() - 1);
    kit::tab_page(ui, &TABS, &mut tab, |ui, shown| {
        crate::kit::row(ui, |ui| {
            theme::strong(ui, note_heading(w));
        });
        match shown {
            0 => {
                ui.label(egui::RichText::new(tr("The driving path at the window's start and end, and the activities near it.")).color(theme::SECONDARY));
                let heads = ["Activity ID", "Activity Name", "On path", "Finish at start", "Finish at end", "Moved", "Total Float", "Why it moved"];
                kit::tab_table(ui, ("wa-path", index), "Longest Path", &heads, kit::ROW_H * 4., |ui| {
                    let mut seen = std::collections::BTreeSet::new();
                    for p in w.driving_path_end.iter().chain(&w.driving_path_start) {
                        if seen.insert(p.id.clone()) {
                            cells(ui, &path_row(p));
                        }
                    }
                    if !w.near_path.is_empty() {
                        theme::strong(ui, trs(format!("Within {} days of the path ({})", report.settings.near_days, w.near_path.len())));
                        for _ in 1..heads.len() {
                            ui.label("");
                        }
                        ui.end_row();
                        for p in &w.near_path {
                            cells(ui, &path_row(p));
                        }
                    }
                });
            }
            1 => {
                let to = crate::rate_display::date(&w.to_data_date);
                ui.label(egui::RichText::new(trs(format!("What {} planned inside this window, against what {} says happened.", w.from_update, w.to_update))).color(theme::SECONDARY));
                let planned_by = format!("Planned by {to}");
                let heads = ["Activity ID", "Activity Name", "Planned start", "Planned finish", planned_by.as_str(), "Actual start", "Actual finish", "% complete", "Result", "On path"];
                kit::tab_table(ui, ("wa-progress", index), "Progress", &heads, kit::ROW_H * 4., |ui| {
                    for r in &w.progress {
                        cells(ui, &[
                            r.id.clone(), r.name.clone(), day(&r.planned_start), day(&r.planned_finish), format!("{}%", r.planned_percent),
                            day(&r.actual_start), day(&r.actual_finish), format!("{}%", r.percent_complete), progress_words(r),
                            if r.on_path { "Yes".into() } else { "No".into() },
                        ]);
                    }
                });
                let s = &w.progress_summary;
                ui.label(trs(format!(
                    "{} activities were planned to move in this window; {} on plan, {} behind ({} on the driving path), {} early, {} not started.",
                    s.planned, s.on_plan, s.behind, s.behind_on_path, s.early, s.not_started
)));
                if let Some(p) = &w.progress_effect {
                    ui.label(egui::RichText::new(trs(format!("Progress effect {}: the half-step finishes {} against {}'s {}.", signed(p), day(&w.half_step_finish), w.from_update, day(&w.finish_at_start)))).color(theme::SECONDARY));
                }
            }
            2 => {
                ui.label(egui::RichText::new(tr("Every change between the two updates that is not progress.")).color(theme::SECONDARY));
                let (a, b) = (format!("In {}", w.from_update), format!("In {}", w.to_update));
                let heads = ["Change", "Activity ID", "Activity Name", a.as_str(), b.as_str(), "On path", "Effect on the finish"];
                kit::tab_table(ui, ("wa-revisions", index), "Revisions", &heads, kit::ROW_H * 4., |ui| {
                    for r in &w.revisions {
                        let name = match &r.related_activity_id {
                            // The change belongs to the successor; the other end is its predecessor.
                            Some(other) => format!("{}, after {other}", r.name),
                            None => r.name.clone(),
                        };
                        let effect = match &r.effect {
                            Some(e) if r.on_path => signed(e),
                            _ => String::new(),
                        };
                        cells(ui, &[
                            revision_words(r.kind).into(), r.activity_id.clone(), name, r.in_start.clone().unwrap_or_default(),
                            r.in_end.clone().unwrap_or_default(), if r.on_path { "Yes".into() } else { "No".into() }, effect,
                        ]);
                    }
                });
                let c = &w.revision_counts;
                ui.label(trs(format!("{} changes between {} and {}; {} on the driving path.", c.total, w.from_update, w.to_update, c.on_path)));
                if let Some(r) = &w.revision_effect {
                    ui.label(egui::RichText::new(trs(format!("Revision effect {}: {} finishes {} against the half-step's {}.", signed(r), w.to_update, day(&w.finish_at_end), day(&w.half_step_finish)))).color(theme::SECONDARY));
                }
            }
            3 => {
                ui.label(egui::RichText::new(tr("The three schedules behind the split, each calculated by SAM.")).color(theme::SECONDARY));
                let heads = ["Schedule", "Data date", "Logic and durations", "Progress", "Finish", "Effect"];
                kit::tab_table(ui, ("wa-half", index), "Half-Step", &heads, kit::ROW_H * 4., |ui| {
                    for (i, s) in w.schedules.iter().enumerate() {
                        let effect = match i {
                            0 => "Start of the window".to_owned(),
                            1 => w.progress_effect.as_ref().map(|p| format!("Progress effect {}", signed(p))).unwrap_or_default(),
                            _ => w.revision_effect.as_ref().map(|r| format!("Revision effect {}", signed(r))).unwrap_or_default(),
                        };
                        cells(ui, &[s.name.clone(), crate::rate_display::date(&s.data_date), s.logic_from.clone(), s.progress_from.clone(), day(&s.finish), effect]);
                    }
                });
                if let Some(half) = w.schedules.get(1) {
                    ui.label(egui::RichText::new(trs(format!(
                        "The half-step takes {}'s progress for {} activities, leaves out {} activities added in {} and keeps {} activities only {} has.",
                        w.to_update, half.progress_applied, half.left_out_added, w.to_update, half.kept_deleted, w.from_update
))).color(theme::SECONDARY));
                }
                if w.split_adds_up == Some(true) {
                    ui.label(egui::RichText::new(tr("The two effects add up to the movement exactly.")).color(theme::SECONDARY));
                }
            }
            4 => {
                let heads = ["Update", "Check", "Result", "What was found"];
                kit::tab_table(ui, ("wa-checks", index), "Checks", &heads, kit::ROW_H * 4., |ui| {
                    for u in report.updates.iter().filter(|u| u.label == w.from_update || u.label == w.to_update) {
                        for c in &u.checks {
                            cells(ui, &[u.label.clone(), c.title.clone(), check_words(c.result).into(), c.what.clone()]);
                        }
                    }
                });
            }
            5 => {
                let s = &report.settings;
                crate::layout::form_grid("wa-settings").show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, k: &str, v: String| {
                        kit::label_cell(ui, k);
                        ui.label(v);
                        ui.end_row();
                    };
                    row(ui, "Numbers", match s.basis { Basis::SamRecalculation => "SAM's recalculation of every update".into(), Basis::FileDates => "Each file's own dates".into() });
                    row(ui, "Counted in", unit_words(report));
                    row(ui, "Half-step split", if s.half_step { "On".into() } else { "Off".into() });
                    row(ui, "Near the path", format!("Within {} days", s.near_days));
                    row(ui, "Windows", if s.windows == "chosen" { "At chosen dates and milestones".into() } else { "Between each pair of updates".into() });
                    row(ui, "Milestones measured", if s.milestones.is_empty() { "Project finish only".into() } else { s.milestones.join(", ") });
                    row(ui, "Calendar of this window", format!("{} ({} hours a day)", w.calendar.id, w.calendar.hours_per_day));
                });
                for n in &report.notes {
                    ui.add(egui::Label::new(egui::RichText::new(n).color(theme::SECONDARY)).wrap());
                }
                for p in &w.problems {
                    ui.add(egui::Label::new(egui::RichText::new(told(p)).color(theme::LATE_TEXT)).wrap());
                }
            }
            _ => {
                match &w.note {
                    Some(n) if !n.text.trim().is_empty() || !n.code.trim().is_empty() => {
                        crate::layout::form_grid("wa-note-shown").show(ui, |ui| {
                            kit::label_cell(ui, "Cause code");
                            ui.label(&n.code);
                            ui.end_row();
                            kit::label_cell(ui, "Note");
                            ui.add(egui::Label::new(theme::paragraph(n.text.clone())).wrap());
                            ui.end_row();
                        });
                    }
                    _ => {
                        ui.label(egui::RichText::new(tr("No note for this window yet. The cause code and the note are the analyst's own; SAM suggests neither.")).color(theme::SECONDARY));
                    }
                }
                if ui.add(kit::cmd("Edit Note...")).clicked() {
                    act = Some(Act::Note(index));
                }
            }
        }
    });
    state.tab = tab;
    act
}

/// WA-NOTE: the analyst's cause code and note for one window. OK keeps them with the analysis (and its file); Cancel
/// leaves them as they were.
#[derive(Debug)]
pub(crate) struct WaNote {
    window: usize,
    title: String,
    heading: String,
    code: String,
    text: String,
    codes: Vec<String>,
}

impl WaNote {
    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = None;
        theme::heading(ui, self.title.clone());
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                ui.set_max_width(crate::dialogs::TEXT_MEASURE);
                ui.label(egui::RichText::new(told(&self.heading)).color(theme::SECONDARY));
                ui.add_space(SP_SM);
                crate::layout::form_grid("wa-note").show(ui, |ui| {
                    // Each field is named by its caption, for a screen reader.
                    let caption = kit::label_cell(ui, "Cause code");
                    crate::kit::row(ui, |ui| {
                        let w = crate::layout::Width::Medium.points(ui);
                        ui.add(egui::TextEdit::singleline(&mut self.code).desired_width(crate::kit::within(ui, w)).hint_text(tr("Your own code"))).labelled_by(caption.id);
                        if !self.codes.is_empty() {
                            egui::ComboBox::from_id_salt("wa-note-codes").selected_text(tr("Used")).show_ui(ui, |ui| {
                                for c in &self.codes {
                                    if ui.selectable_label(self.code == *c, c).clicked() {
                                        self.code = c.clone();
                                    }
                                }
                            }).response.labelled_by(caption.id);
                        }
                    });
                    ui.end_row();
                    let caption = kit::label_cell(ui, "Note");
                    let w = crate::layout::Width::Long.points(ui);
                    ui.add(egui::TextEdit::multiline(&mut self.text).desired_rows(6).desired_width(crate::kit::within(ui, w))).labelled_by(caption.id);
                    ui.end_row();
                });
                ui.add_space(SP_SM);
                ui.label(egui::RichText::new(tr("Your code and note print beside SAM's numbers in the report. SAM does not suggest either.")).color(theme::SECONDARY));
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&OK").default()) {
                    if let Some(report) = app.window_analysis.report.as_mut()
                        && let Some(w) = report.windows.get_mut(self.window)
                    {
                        let note = AnalystNote { code: self.code.trim().to_owned(), text: self.text.trim().to_owned() };
                        w.note = if note.code.is_empty() && note.text.is_empty() { None } else { Some(note) };
                        app.window_analysis.unsaved_notes = true;
                        outcome = Some(crate::window_analysis_ui::save_open_analysis(app).map(|_| format!("The note for {} is kept with the analysis.", w_id(app, self.window))));
                    }
                    close = true;
                }
                if col.button(Btn::new("Cancel")) {
                    close = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-window-analysis");
            });
        });
        (close, outcome)
    }
}

fn w_id(app: &App, window: usize) -> String {
    app.window_analysis.report.as_ref().and_then(|r| r.windows.get(window)).map(|w| w.id.clone()).unwrap_or_default()
}

/// Writes the open analysis's notes to its saved record when it has one; an analysis not yet saved keeps its notes in
/// memory until it is.
pub(crate) fn save_open_analysis(app: &mut App) -> Result<(), String> {
    let Some(name) = app.window_analysis.saved.clone() else { return Ok(()) };
    let Some(report) = app.window_analysis.report.as_ref() else { return Ok(()) };
    let notes: Vec<(String, AnalystNote)> = report.windows.iter().filter_map(|w| w.note.clone().map(|n| (w.id.clone(), n))).collect();
    sam_commands::window_analysis::saved::set_notes_in(&sam_commands::shared_records::RecordStore::local(&app.workspace_path), &name, &notes).map_err(|e| format!("Could not save the note: {e}"))?;
    app.window_analysis.unsaved_notes = false;
    Ok(())
}
