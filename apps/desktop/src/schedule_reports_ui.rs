//! SR-LOOKAHEAD and SR-VARIANCE). Six reports from the project's current calculation, printed through the one report
//! page writer (`sam_commands::report_page`): Print Preview draws the writer's marks, PDF, HTML and Excel write its
//! files, so what is previewed is what is printed. Nothing is written into the project.
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::dialogs::Dialog;
use crate::kit::{self, Btn};
use crate::layout::SP_SM;
use crate::theme;
use eframe::egui;
use sam_commands::own::{Given, Makes, Own, Piece};
use sam_commands::report_page::{Paper, PaperSize};
use sam_commands::schedule_reports::{Options, Output, Period, ReportKind};
use std::path::Path;

/// The six reports as the window lists them: name, what it shows, the job it serves.
const REPORTS: [(ReportKind, &str, &str, &str); 6] = [
    (ReportKind::LookAhead, "Look-Ahead", "Work starting or running in the next weeks, by WBS, with bars", "Progress update"),
    (ReportKind::ProgressThisPeriod, "Progress This Period", "What started, finished and moved since the last update", "Progress update"),
    (ReportKind::CriticalActivities, "Critical Activities", "The longest path, and activities with little float", "Submission"),
    (ReportKind::Milestones, "Milestones", "Every milestone: baseline, forecast, variance, status", "Submission"),
    (ReportKind::BaselineVariance, "Baseline Variance", "Start and finish against the baseline, largest slip first", "Submission"),
    (ReportKind::OpenEndsAndConstraints, "Open Ends and Constraints", "Missing logic and every constraint, with reasons marked deliberate", "Baseline, submission"),
];

/// Tools > Schedule Reports....
pub(crate) fn open(app: &mut App) {
    let window = ScheduleReports::new(app);
    app.open_dialog(Dialog::ScheduleReports(Box::new(window)));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    Three,
    Six,
    Since,
    FromTo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Out {
    Preview,
    Pdf,
    Html,
    Excel,
}

/// Schedule Reports (SR-PICK).
#[derive(Debug)]
pub(crate) struct ScheduleReports {
    /// The row of the list: SAM's six, then what a company added to its own version (crates/own).
    chosen: usize,
    pub(crate) own: &'static Own,
    when: When,
    from: String,
    to: String,
    group_by_wbs: bool,
    bars: bool,
    only_unfinished: bool,
    baseline_bars: bool,
    out: Out,
    paper: Paper,
    project_line: String,
    baseline: Option<String>,
    data_date: String,
    status: Option<Result<String, String>>,
    pub(crate) next: Option<Dialog>,
}

impl ScheduleReports {
    pub(crate) fn new(app: &App) -> Self {
        let (project_line, data_date) = app
.session
.as_ref()
.map(|s| {
                let p = &s.document().input.project;
                (format!("{} · data date {}", p.id, crate::rate_display::date(&p.data_date)), p.data_date.clone())
            })
.unwrap_or_default();
        Self {
            chosen: 0,
            own: &sam_own::OWN,
            when: When::Three,
            from: String::new(),
            to: String::new(),
            group_by_wbs: true,
            bars: true,
            only_unfinished: true,
            baseline_bars: false,
            out: Out::Preview,
            paper: Paper::default(),
            project_line,
            baseline: engine::project_baseline(app),
            data_date,
            status: None,
            next: None,
        }
    }

    /// The company's own piece that is chosen.
    fn piece(&self) -> Option<&'static Piece> {
        self.own.pieces.get(self.chosen.checked_sub(REPORTS.len())?)
    }

    /// The report of SAM's own that is chosen.
    fn kind(&self) -> Option<ReportKind> {
        REPORTS.get(self.chosen).map(|report| report.0)
    }

    fn name(&self) -> &'static str {
        self.piece().map_or_else(|| REPORTS.get(self.chosen).map_or("", |report| report.1), |piece| piece.name)
    }

    fn options(&self) -> Options {
        let mut o = Options::new(self.kind().unwrap_or(ReportKind::Milestones));
        o.period = match self.when {
            When::Three => Some(Period::Next3Weeks),
            When::Six => Some(Period::Next6Weeks),
            When::Since => Some(Period::SinceLastSubmission),
            When::FromTo => Some(Period::FromTo { from: iso(&self.from), to: iso(&self.to) }),
        };
        o.group_by_wbs = self.group_by_wbs;
        o.bars = self.bars;
        o.only_unfinished = self.only_unfinished;
        o.baseline_bars = self.baseline_bars && self.baseline.is_some();
        o.output = match self.out {
            Out::Preview | Out::Pdf => Output::Pdf,
            Out::Html => Output::Html,
            Out::Excel => Output::Excel,
        };
        o.paper = self.paper;
        o
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        theme::heading(ui, "Schedule Reports");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, kit::beside_commands(ui, 820.));
                ui.label(egui::RichText::new(trs(format!("{} · reports read the project as it is now; nothing is changed", self.project_line))).color(theme::SECONDARY));
                ui.add_space(SP_SM);
                crate::kit::beside(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 14.;
                    self.list(ui);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = SP_SM;
                        self.options_ui(ui);
                    });
                });
                if let Some(status) = &self.status {
                    match status {
                        Ok(t) => ui.colored_label(theme::GAIN_TEXT, told(t)),
                        Err(t) => ui.colored_label(theme::CRITICAL, told(t)),
                    };
                }
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Run").default()) {
                    self.status = Some(self.run(app));
                }
                if col.button(Btn::new("Add to Submission &Pack").enabled(self.piece().is_none()).why("The Submission Pack holds SAM's own reports.")) {
                    let name = self.name();
                    self.status = Some(engine::add_to_pack(app, &self.options()).map(|_| format!("{name} goes into this project's next Submission Pack.")));
                }
                col.gap();
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                crate::dialog_help::column_help(col, "dlg-schedule-reports");
            });
        });
        (close, None)
    }

    /// The list: name in semibold, what it shows, the job in small capitals; under SAM's six a company's own, with its name there.
    fn list(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new().stroke(egui::Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| ui.vertical(|ui| {
            crate::kit::set_width(ui, 300.);
            ui.spacing_mut().item_spacing.y = 0.;
            let own = self.own.pieces.iter().map(|piece| (piece.name, piece.about, self.own.company));
            for (i, (name, what, job)) in REPORTS.iter().map(|(_, name, what, job)| (*name, *what, *job)).chain(own).enumerate() {
                let selected = i == self.chosen;
                let response = egui::Frame::new()
.fill(if selected { theme::BLUE_SELECT } else { theme::CANVAS })
.inner_margin(egui::Margin::symmetric(10, 6))
.show(ui, |ui| {
                        ui.vertical(|ui| {
                            crate::kit::set_width(ui, 280.);
                            ui.spacing_mut().item_spacing.y = 1.;
                            theme::strong(ui, name);
                            ui.add(egui::Label::new(egui::RichText::new(told(what)).color(theme::SECONDARY).size(12.)).wrap());
                            ui.label(egui::RichText::new(crate::lang::tr(job).to_uppercase()).color(theme::SECONDARY).size(11.));
                        });
                    })
.response
.interact(egui::Sense::click());
                let r = response.rect;
                ui.painter().line_segment([r.left_bottom(), r.right_bottom()], egui::Stroke::new(1., theme::GRID_LINE));
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
                if response.clicked() {
                    self.chosen = i;
                    if self.kind() == Some(ReportKind::ProgressThisPeriod) && matches!(self.when, When::Three | When::Six) {
                        self.when = When::Since;
                    }
                    if self.kind() != Some(ReportKind::ProgressThisPeriod) && self.when == When::Since {
                        self.when = When::Three;
                    }
                }
            }
        }));
    }

    fn options_ui(&mut self, ui: &mut egui::Ui) {
        // A company's own piece has no period and nothing to show or hide; one that writes its own file has no pages either.
        if let Some(piece) = self.piece() {
            match &piece.makes {
                Makes::Report(_) => self.output_ui(ui),
                Makes::File { extension, .. } => { ui.label(trs(format!("Run asks where to save the .{extension} file."))); }
            }
            return;
        }
        let kind = self.kind();
        let period_matters = matches!(kind, Some(ReportKind::LookAhead | ReportKind::ProgressThisPeriod));
        ui.add_enabled_ui(period_matters, |ui| {
            kit::option_group(ui, "Period", |ui| {
                if kind == Some(ReportKind::ProgressThisPeriod) {
                    ui.radio_value(&mut self.when, When::Since, tr("Since the last submission"));
                } else {
                    crate::kit::row(ui, |ui| {
                        ui.radio_value(&mut self.when, When::Three, tr("The next 3 weeks from the data date"));
                        ui.label(egui::RichText::new(trs(format!("from {}", crate::rate_display::date(&self.data_date)))).color(theme::SECONDARY));
                    });
                    ui.radio_value(&mut self.when, When::Six, tr("The next 6 weeks"));
                }
                crate::kit::row(ui, |ui| {
                    ui.radio_value(&mut self.when, When::FromTo, tr("From"));
                    ui.add_enabled(self.when == When::FromTo, egui::TextEdit::singleline(&mut self.from).hint_text(tr("03-May-27")).desired_width(90.)).accessible_name(tr("From"));
                    ui.label(tr("to"));
                    ui.add_enabled(self.when == When::FromTo, egui::TextEdit::singleline(&mut self.to).hint_text(tr("21-May-27")).desired_width(90.)).accessible_name(tr("To"));
                });
            });
        });
        kit::option_group(ui, "Show", |ui| {
            ui.checkbox(&mut self.group_by_wbs, tr("Group by WBS"));
            ui.add_enabled_ui(kind == Some(ReportKind::LookAhead), |ui| ui.checkbox(&mut self.bars, tr("Bars on a daily timescale")));
            ui.checkbox(&mut self.only_unfinished, tr("Only unfinished work"));
            crate::kit::row(ui, |ui| {
                ui.add_enabled_ui(self.baseline.is_some() && kind == Some(ReportKind::LookAhead), |ui| ui.checkbox(&mut self.baseline_bars, tr("Baseline bars")));
                let note = match &self.baseline {
                    Some(b) => format!("(Project Baseline: {b})"),
                    None => "(the project has no baseline)".to_owned(),
                };
                ui.label(egui::RichText::new(told(note)).color(theme::SECONDARY));
            });
        });
        self.output_ui(ui);
    }

    fn output_ui(&mut self, ui: &mut egui::Ui) {
        kit::option_group(ui, "Output", |ui| {
            ui.radio_value(&mut self.out, Out::Preview, tr("Print Preview"));
            ui.radio_value(&mut self.out, Out::Pdf, tr("PDF"));
            ui.radio_value(&mut self.out, Out::Html, tr("HTML page"));
            ui.radio_value(&mut self.out, Out::Excel, tr("Excel workbook"));
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Paper"));
                egui::ComboBox::from_id_salt("sr-paper").selected_text(told(self.paper.words())).width(crate::kit::within(ui, 220.)).show_ui(ui, |ui| {
                    for size in [PaperSize::A3, PaperSize::A4, PaperSize::Letter, PaperSize::Tabloid] {
                        for landscape in [true, false] {
                            let p = Paper { size, landscape };
                            ui.selectable_value(&mut self.paper, p, told(p.words()));
                        }
                    }
                })
.response
.labelled_by(caption.id);
            });
        });
    }

    /// Run: Print Preview opens the pages; PDF, HTML and Excel ask where to save.
    fn run(&mut self, app: &mut App) -> Result<String, String> {
        let options = self.options();
        let name = self.name();
        if let Some(Piece { makes: Makes::File { extension, .. }, .. }) = self.piece() {
            let bytes = engine::own(app, self.piece(), |piece, given| piece.bytes(given, options.output, self.paper))?;
            return save(app, name, extension, || Ok(bytes));
        }
        let pages = match self.piece() {
            Some(Piece { makes: Makes::Report(make), .. }) => engine::own(app, self.piece(), |_, given| make(given))?,
            _ => engine::pages(app, &options)?,
        };
        if self.out == Out::Preview {
            let laid = sam_commands::report_page::lay_out(&pages, self.paper);
            self.next = Some(Dialog::ReportPreview(Box::new(ReportPreview::new(name, laid, pages, self.paper))));
            // The picker comes back when the preview closes.
            return Ok(String::new());
        }
        save(app, name, options.output.extension(), || match self.out {
            Out::Html => Ok(sam_commands::report_page::html_document(&pages).into_bytes()),
            Out::Excel => sam_commands::report_page::xlsx(&pages),
            _ => Ok(sam_commands::report_page::pdf(&sam_commands::report_page::lay_out(&pages, self.paper), name)),
        })
    }
}

/// Asks where, then writes the file.
fn save(app: &App, name: &str, ext: &str, bytes: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<String, String> {
    let folder = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
    let project = app.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default();
    let suggested = folder.join(format!("{project} {name}.{ext}"));
    let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Save, &format!("Save {name}"), &suggested.display().to_string()).map(std::path::PathBuf::from) else {
        return Err("Nothing saved.".into());
    };
    crate::files::write_io(&path, &bytes()?).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(format!("Wrote {}.", path.display()))
}

/// "12-May-27" or "2027-05-12" -> "2027-05-12"; empty stays None (the report's own default).
fn iso(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    crate::date_picker::typed_day(t).map(|d| d.format("%Y-%m-%d").to_string()).or_else(|| Some(t.to_owned()))
}

// ------------------------------------------------------------------------------------------------ Print Preview

/// The printed pages of a report on screen (SR-LOOKAHEAD, SR-VARIANCE as printed): the writer's own marks, page by page.
pub(crate) struct ReportPreview {
    /// Actual size (a point of the page is 4/3 of a screen point, the text readable; the page scrolls) or the whole width.
    actual: bool,
    name: String,
    laid: Vec<sam_commands::report_page::PageMarks>,
    pages: Vec<sam_commands::report_page::Page>,
    paper: Paper,
    page: usize,
    status: Option<Result<String, String>>,
    pub(crate) next: Option<Dialog>,
}

impl std::fmt::Debug for ReportPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReportPreview").field("name", &self.name).field("pages", &self.laid.len()).finish()
    }
}

impl ReportPreview {
    pub(crate) fn new(name: &str, laid: Vec<sam_commands::report_page::PageMarks>, pages: Vec<sam_commands::report_page::Page>, paper: Paper) -> Self {
        // r28 walk K1: it opens on the whole width of the page; at actual size an A3 landscape page ran past the preview
        // and the look-ahead's bar column was cut off. Actual Size is one click away.
        Self { actual: false, name: name.to_owned(), laid, pages, paper, page: 0, status: None, next: None }
    }

    #[cfg(test)]
    pub(crate) fn page_count(&self) -> usize {
        self.laid.len()
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        theme::heading(ui, format!("Print Preview: {}", self.name));
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                let width = kit::beside_commands(ui, 1040.);
                crate::kit::set_width(ui, width);
                if let Some(page) = self.laid.get(self.page) {
                    // Actual size reads like the printed page; Fit Width shows the whole width of it at once.
                    let zoom = if self.actual { 4. / 3. } else { fit(page.width, page.height, width, ui.spacing().scroll.allocated_width()) };
                    let view_h = (page.height * width / page.width).min(PREVIEW_H);
                    egui::ScrollArea::both().id_salt(("report-preview", self.page, self.actual)).max_width(width).max_height(view_h).show(ui, |ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2((page.width * zoom).floor(), (page.height * zoom).floor()), egui::Sense::hover());
                        paint(ui.painter(), rect, page, zoom);
                    });
                    ui.label(egui::RichText::new(trs(format!("Page {} of {} · {}", self.page + 1, self.laid.len(), self.paper.words()))).color(theme::SECONDARY));
                } else {
                    ui.label(tr("The report has no pages."));
                }
                if let Some(status) = &self.status {
                    match status {
                        Ok(t) => ui.colored_label(theme::GAIN_TEXT, told(t)),
                        Err(t) => ui.colored_label(theme::CRITICAL, told(t)),
                    };
                }
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Previous Page").enabled(self.page > 0).why("This is the first page.")) {
                    self.page -= 1;
                }
                if col.button(Btn::new("&Next Page").enabled(self.page + 1 < self.laid.len()).why("This is the last page.")) {
                    self.page += 1;
                }
                let zoom = if self.actual { "&Fit Width" } else { "&Actual Size" };
                if col.button(Btn::new(zoom)) {
                    self.actual = !self.actual;
                }
                col.gap();
                if col.button(Btn::new("Save as &PDF...").default()) {
                    let folder = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
                    let suggested = folder.join(format!("{}.pdf", self.name));
                    if let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Save, &format!("Save {}", self.name), &suggested.display().to_string()).map(std::path::PathBuf::from) {
                        let bytes = sam_commands::report_page::pdf(&self.laid, &self.name);
                        self.status = Some(crate::files::write_io(&path, &bytes).map(|_| format!("Wrote {}.", path.display())).map_err(|e| format!("Could not write {}: {e}", path.display())));
                    }
                }
                col.gap();
                if col.button(Btn::new("Close")) {
                    self.next = Some(Dialog::ScheduleReports(Box::new(ScheduleReports::new(app))));
                    close = true;
                }
                crate::dialog_help::column_help(col, "dlg-schedule-reports");
            });
        });
        let _ = &self.pages;
        (close, None)
    }
}

/// The most height the preview gives a page.
const PREVIEW_H: f32 = 720.;

/// The scale at which a page shows its whole width. One that is nearly as high as the preview is shown whole, a little smaller: for the last
/// few points of an A3 page there was a bar at the right, which took so much of the width that a second one came at the bottom. A higher page
/// scrolls down, and leaves the room for that bar.
fn fit(page_w: f32, page_h: f32, width: f32, bar: f32) -> f32 {
    let whole = (width / page_w).min(PREVIEW_H / page_h);
    if whole * page_w >= width * 0.85 { whole } else { (width - bar) / page_w }
}

/// Draws one page's marks (points) into `rect` at `zoom` screen points per page point, on white with a thin edge.
pub(crate) fn paint(painter: &egui::Painter, rect: egui::Rect, page: &sam_commands::report_page::PageMarks, zoom: f32) {
    use sam_commands::report_page::{Mark, TextAlign};
    painter.rect_filled(rect, 0., egui::Color32::WHITE);
    // Inside: outside the page only the right one of its four edges was in sight.
    painter.rect_stroke(rect, 0., egui::Stroke::new(1., theme::BORDER), egui::StrokeKind::Inside);
    let at = |x: f32, y: f32| rect.min + egui::vec2(x * zoom, y * zoom);
    let rgb = |c: [u8; 3]| egui::Color32::from_rgb(c[0], c[1], c[2]);
    let mut clip: Vec<egui::Rect> = Vec::new();
    for mark in &page.marks {
        let p = match clip.last() {
            Some(c) => painter.with_clip_rect(c.intersect(rect)),
            None => painter.with_clip_rect(rect),
        };
        match mark {
            Mark::Rect { x, y, w, h, fill } => {
                p.rect_filled(egui::Rect::from_min_size(at(*x, *y), egui::vec2(w * zoom, h * zoom)), 0., rgb(*fill));
            }
            Mark::Line { x1, y1, x2, y2, color, width } => {
                p.line_segment([at(*x1, *y1), at(*x2, *y2)], egui::Stroke::new((width * zoom).max(0.5), rgb(*color)));
            }
            Mark::Text { x, y, size, bold, color, align, text } => {
                let px = (size * zoom).max(4.);
                let font = if *bold { theme::semibold(px) } else { egui::FontId::proportional(px) };
                // The writer's y is the text's baseline.
                let anchor = match align {
                    TextAlign::Left => egui::Align2::LEFT_BOTTOM,
                    TextAlign::Center => egui::Align2::CENTER_BOTTOM,
                    TextAlign::Right => egui::Align2::RIGHT_BOTTOM,
                };
                p.text(at(*x, *y) + egui::vec2(0., px * 0.22), anchor, text, font, rgb(*color));
            }
            Mark::Clip { x, y, w, h } => clip.push(egui::Rect::from_min_size(at(*x, *y), egui::vec2(w * zoom, h * zoom))),
            Mark::EndClip => {
                clip.pop();
            }
        }
    }
}

/// The engine's calls (sam_commands::schedule_reports and the pack's settings), in one place.
mod engine {
    use super::*;

    /// The project baseline's name and date, as the Show box names it ("UP00, 03-Jan-27").
    pub(super) fn project_baseline(app: &App) -> Option<String> {
        let s = app.session.as_ref()?;
        let doc = s.document();
        let state = s.state();
        let id = state.baseline_assignments.get(&sam_domain::baselines::BaselineSlot::Project)?;
        // Its name and data date as the reports print them ("UP00, 03-Jan-27"), read the way the reports read it.
        let content = state.baselines.get(id)?.read(id, &doc.input.project.id).ok()?;
        Some(format!("{}, {}", content.name, crate::rate_display::date(&content.document.input.project.data_date)))
    }

    /// The report's pages through the writer.
    pub(super) fn pages(app: &App, options: &Options) -> Result<Vec<sam_commands::report_page::Page>, String> {
        let session = app.session.as_ref().ok_or("Open a project first.")?;
        let report = sam_commands::schedule_reports::run_with(session, options, Some(app.workspace_path.as_path()), Some(&app.record_store()?))?;
        Ok(sam_commands::schedule_reports::pages(&report, options))
    }

    /// What a company's own piece makes of the open project. It reads and cannot change it.
    pub(super) fn own<T>(app: &App, piece: Option<&Piece>, make: impl FnOnce(&Piece, &Given) -> Result<T, String>) -> Result<T, String> {
        let session = app.session.as_ref().ok_or("Open a project first.")?;
        let records = app.record_store()?;
        make(piece.ok_or("Choose a report first.")?, &Given::new(session.state(), Some(app.workspace_path.as_path()), Some(&records)))
    }

    /// Add to Submission Pack: the report and its options go into the project's pack settings.
    pub(super) fn add_to_pack(app: &App, options: &Options) -> Result<(), String> {
        let project = app.session.as_ref().ok_or("Open a project first.")?.document().input.project.id.clone();
        sam_commands::submission_pack::settings::add_report_in(&app.record_store()?, &project, options)
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn a_page_in_the_preview_has_no_bar_it_does_not_need() {
        for (w, h) in [(1190.55, 841.89), (1224., 792.), (841.89, 595.28), (792., 612.)] {
            let zoom = fit(w, h, 1040., 10.);
            assert!(w * zoom <= 1040. && h * zoom <= 720. && w * zoom >= 900., "a landscape page is there whole: {w} by {h}, {zoom}");
        }
        for (w, h) in [(841.89, 1190.55), (612., 792.)] {
            let zoom = fit(w, h, 1040., 10.);
            assert!((w * zoom - 1030.).abs() < 0.1, "a portrait page scrolls down, beside its bar: {w} by {h}, {zoom}");
        }
    }
}
