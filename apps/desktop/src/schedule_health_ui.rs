//! HS-CPLI, HS-NOBASE, HS-DELIBERATE and HS-EXPORT). The 14 standard schedule checks on the open project as it is now:
//! the summary, the fix-first order, the table, review items a reviewer will ask about, the chosen check's meaning, how
//! to fix it and its items, and the items the planner marked deliberate with a reason.
//!
//! The window draws a [`View`]: display text built once from the engine's report (`sam_commands::schedule_health`), so
//! what it shows is exactly what the exports and the command line carry. It writes nothing into the project; Mark
//! Deliberate writes only the marks file beside the workspace.
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::dialogs::Dialog;
use crate::kit::{self, Btn, Col};
use crate::layout::{SP_SM, SP_XS};
use crate::theme;
use eframe::egui;
use std::path::PathBuf;

/// How a cell's text is coloured: the frame's `bad` (late, broken) and `good` (on time, moved as it should).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Tone {
    #[default]
    Plain,
    Bad,
    Good,
    Quiet,
}

impl Tone {
    fn colour(self) -> egui::Color32 {
        match self {
            Tone::Plain => theme::INK,
            Tone::Bad => theme::LATE_TEXT,
            Tone::Good => theme::GAIN_TEXT,
            Tone::Quiet => theme::SECONDARY,
        }
    }
}

/// A check's state chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Pass,
    Fail,
    /// Not counted, with the chip's words ("Needs a baseline", "No finish target").
    NotCounted(String),
}

/// One row of the 14 (the frame's table).
#[derive(Clone, Debug, Default)]
pub(crate) struct CheckLine {
    pub number: u8,
    pub name: String,
    pub what: String,
    pub counted: String,
    pub result: String,
    pub target: String,
    pub state: Option<State>,
}

/// A figure box (the index's path length, float and index).
#[derive(Clone, Debug, Default)]
pub(crate) struct Figure {
    pub label: String,
    pub value: String,
    pub note: String,
    pub tone: Tone,
}

/// One item of a check: an activity or a relationship, with the subject key a mark is kept under.
#[derive(Clone, Debug, Default)]
pub(crate) struct Item {
    pub cells: Vec<(String, Tone)>,
    /// The activity Go To selects.
    pub go_to: Option<String>,
    /// What Mark Deliberate names ("A0005 Contract award · Start On 03-Jan-27").
    pub label: String,
    /// The mark's subject: an activity ID, or "PRED>SUCC:TYPE" for a relationship.
    pub subject: String,
    /// The reason when the planner marked it deliberate.
    pub deliberate: Option<String>,
}

/// The chosen check's detail: what it means, how to fix it, and its items or figures.
#[derive(Clone, Debug, Default)]
pub(crate) struct Detail {
    pub heading: String,
    pub meaning: String,
    pub fix_heading: String,
    pub fix: String,
    pub heads: Vec<String>,
    /// Column widths as shares of the list's width (the frame's grid columns).
    pub shares: Vec<f32>,
    pub items: Vec<Item>,
    pub caption: String,
    pub figures: Vec<Figure>,
    pub figures_note: String,
}

/// A review item (not counted in the 14).
#[derive(Clone, Debug, Default)]
pub(crate) struct ReviewLine {
    pub text: String,
    pub count: String,
}

/// Everything the window shows, as display text.
#[derive(Clone, Debug, Default)]
pub(crate) struct View {
    pub project_id: String,
    pub title: String,
    pub line: String,
    pub pass: usize,
    pub fail: usize,
    pub not_counted: usize,
    pub not_counted_words: String,
    pub summary: String,
    pub fix_first: String,
    pub checks: Vec<CheckLine>,
    pub details: Vec<Detail>,
    pub review: Vec<ReviewLine>,
    pub deliberate: Vec<String>,
}

/// Tools > Schedule Health....
pub(crate) fn open(app: &mut App) {
    let mut window = ScheduleHealth { selected: 0, item: None, view: None, error: None, next: None };
    window.run(app);
    app.open_dialog(Dialog::ScheduleHealth(Box::new(window)));
}

#[derive(Debug)]
pub(crate) struct ScheduleHealth {
    selected: usize,
    item: Option<usize>,
    view: Option<View>,
    error: Option<String>,
    pub(crate) next: Option<Dialog>,
}

const TABLE: [Col<'static>; 7] = [
    Col::new("No.", 40.),
    Col::new("Check", 190.),
    Col::new("What is counted", 330.),
    Col::new("Counted", 104.),
    Col::new("Result", 72.),
    Col::new("Target", 104.),
    Col::new("", 132.),
];
/// On a phone: which check, its result, and whether it passes. What is counted and the target stand under the table for the chosen check.
const ON_A_PHONE: [usize; 4] = [0, 1, 4, 6];

/// The columns that are drawn, by their places in `TABLE`, and how wide.
fn columns(ui: &egui::Ui) -> (Vec<usize>, Vec<Col<'static>>) {
    if !kit::in_bar(ui) { return ((0..TABLE.len()).collect(), TABLE.to_vec()); }
    let mut cols: Vec<Col> = ON_A_PHONE.iter().map(|n| TABLE[*n]).collect();
    (cols[0].width, cols[3].width) = (34., 104.);
    cols[1].width = (kit::within(ui, f32::INFINITY) - 4. - cols[0].width - cols[2].width - cols[3].width).max(100.);
    (ON_A_PHONE.to_vec(), cols)
}

impl ScheduleHealth {
    /// A window with nothing run yet (the Submission Pack opens one and runs it).
    pub(crate) fn closed() -> Self {
        Self { selected: 0, item: None, view: None, error: None, next: None }
    }

    /// Runs the checks on the open project now (Run Again too). The first failing check is chosen, as the frame shows.
    pub(crate) fn run(&mut self, app: &mut App) {
        self.item = None;
        match crate::schedule_health_view::build(app) {
            Ok(view) => {
                let keep = self.view.as_ref().and_then(|v| v.checks.get(self.selected)).map(|c| c.number);
                self.selected = keep
.and_then(|n| view.checks.iter().position(|c| c.number == n))
.or_else(|| view.checks.iter().position(|c| c.state == Some(State::Fail)))
.unwrap_or(0);
                self.view = Some(view);
                self.error = None;
            }
            Err(e) => {
                self.view = None;
                self.error = Some(e);
            }
        }
    }

    /// Tests read the view the window shows.
    #[cfg(test)]
    pub(crate) fn view(&self) -> Option<&View> {
        self.view.as_ref()
    }

    /// Tests choose an item of the chosen check, as a click on its row does.
    #[cfg(test)]
    pub(crate) fn choose_item(&mut self, index: usize) {
        self.item = Some(index);
    }

    /// Tests choose a check by its number, as a click on its row does.
    #[cfg(test)]
    pub(crate) fn choose(&mut self, number: u8) {
        if let Some(i) = self.view.as_ref().and_then(|v| v.checks.iter().position(|c| c.number == number)) {
            self.selected = i;
            self.item = None;
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = None;
        let title = self.view.as_ref().map_or_else(|| "Schedule Health".to_owned(), |v| format!("Schedule Health: {}", v.title));
        theme::heading(ui, title);
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                let wide = kit::drawn_width(ui, &columns(ui).1) + 2.;
                crate::kit::set_width(ui, wide);
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                match &self.view {
                    None => {
                        let text = self.error.clone().unwrap_or_else(|| "Open a project to check its schedule.".to_owned());
                        ui.colored_label(theme::CRITICAL, told(text));
                    }
                    Some(view) => {
                        let view = view.clone();
                        self.body(ui, &view);
                    }
                }
            });
            let view = self.view.clone();
            let detail = view.as_ref().and_then(|v| v.details.get(self.selected));
            let item = detail.and_then(|d| self.item.and_then(|i| d.items.get(i)));
            let check = view.as_ref().and_then(|v| v.checks.get(self.selected)).map(|c| c.number).unwrap_or(0);
            let ctx = ui.ctx().clone();
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Run Again").default()) {
                    self.run(app);
                }
                let go = item.and_then(|i| i.go_to.clone());
                if col.button(Btn::new("&Go To").enabled(go.is_some()).why("Choose an activity in the list first.")) {
                    if let Some(id) = go {
                        if app.select_activity(id.clone()) {
                            app.run(crate::menus::Cmd::Go(crate::menus::Pane::Activities, false), &ctx);
                            outcome = Some(Ok(format!("Activity {id} selected.")));
                        }
                    }
                }
                let markable = item.is_some_and(|i| !i.subject.is_empty());
                if col.button(Btn::new("&Mark Deliberate...").enabled(markable).why("Choose an item of a check in the list first.")) {
                    if let (Some(item), Some(view)) = (item, view.as_ref()) {
                        let name = view.checks.get(self.selected).map(|c| format!("{} {}", c.number, c.name)).unwrap_or_default();
                        self.next = Some(Dialog::HealthMark(Box::new(HealthMark::new(app, &view.project_id, check, &name, item))));
                    }
                }
                if col.button(Btn::new("&Export...").enabled(view.is_some()).why("Run the checks first.")) {
                    if let Some(view) = view.as_ref() {
                        self.next = Some(Dialog::HealthExport(Box::new(HealthExport::new(app, view))));
                    }
                }
                col.gap();
                if col.button(Btn::new("Check Schedule &Parameters...").enabled(app.session.is_some()).why("Open a project first.")) {
                    // Opened after this window closes; the checks read the saved parameters, so Run Again afterwards. The window
                    // closes here: left open it was put back over the Check Schedule window the call opened, and the button did
                    // nothing (r31 course walk, s-checks).
                    app.open_check_schedule();
                    close = true;
                }
                col.gap();
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                crate::dialog_help::column_help(col, "dlg-schedule-health");
            });
        });
        (close, outcome)
    }

    fn body(&mut self, ui: &mut egui::Ui, view: &View) {
        ui.label(egui::RichText::new(told(&view.line)).color(theme::SECONDARY));
        // The summary: pass, fail, not counted, then "N of M checks pass".
        crate::kit::row(ui, |ui| {
            ui.spacing_mut().item_spacing.x = SP_SM;
            theme::chip(ui, &crate::lang::trs(format!("{} pass", view.pass)), theme::Chip::Green);
            if view.fail > 0 {
                theme::chip(ui, &crate::lang::trs(format!("{} fail", view.fail)), theme::Chip::Red);
            }
            if view.not_counted > 0 {
                theme::chip(ui, &format!("{} {}", view.not_counted, crate::lang::word(&view.not_counted_words)), theme::Chip::Slate);
            }
            theme::strong(ui, told(&view.summary).into_owned());
        });
        if !view.fix_first.is_empty() {
            ui.label(egui::RichText::new(told(&view.fix_first)).color(theme::SECONDARY));
        }
        self.table(ui, view);
        review(ui, view);
        if let Some(detail) = view.details.get(self.selected) {
            self.detail(ui, detail);
        }
    }

    fn table(&mut self, ui: &mut egui::Ui, view: &View) {
        egui::Frame::new().stroke(egui::Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let (places, cols) = columns(ui);
            kit::heading_band(ui, &cols);
            for (i, check) in view.checks.iter().enumerate() {
                let selected = i == self.selected;
                let response = kit::table_row(ui, &cols, selected, |ui, col| match places[col] {
                    0 => {
                        ui.label(check.number.to_string());
                    }
                    1 => {
                        ui.label(told(&check.name));
                    }
                    2 => {
                        ui.label(egui::RichText::new(told(&check.what)).color(theme::SECONDARY));
                    }
                    3 => {
                        ui.label(told(&check.counted));
                    }
                    4 => {
                        ui.label(told(&check.result));
                    }
                    5 => {
                        ui.label(egui::RichText::new(told(&check.target)).color(theme::SECONDARY));
                    }
                    _ => match &check.state {
                        Some(State::Pass) => {
                            theme::chip(ui, "Pass", theme::Chip::Green);
                        }
                        Some(State::Fail) => {
                            theme::chip(ui, "Fail", theme::Chip::Red);
                        }
                        Some(State::NotCounted(words)) => {
                            theme::chip(ui, words, theme::Chip::Slate);
                        }
                        None => {}
                    },
                });
                let name = format!("{} {}: {} {}", check.number, check.name, check.result, state_words(&check.state));
                let response = response.on_hover_text(told(&check.what));
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name.clone()));
                if response.clicked() {
                    self.selected = i;
                    self.item = None;
                }
                if selected {
                    // The frame's selected row: a blue rule down its left edge.
                    let r = response.rect;
                    ui.painter().line_segment([r.left_top() + egui::vec2(1.5, 0.), r.left_bottom() + egui::vec2(1.5, 0.)], egui::Stroke::new(3., theme::BLUE));
                }
            }
        });
    }

    fn detail(&mut self, ui: &mut egui::Ui, detail: &Detail) {
        kit::rule(ui);
        let width = ui.available_width();
        // On a phone the check's list stands under what it means, not beside it.
        let stacked = kit::upright(ui);
        let left = if stacked { width } else { (width - SP_SM * 2.) * 0.46 };
        let mut parts = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.x = SP_SM * 2.;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, left);
                theme::strong(ui, told(&detail.heading));
                ui.label(theme::paragraph(told(&detail.meaning)));
                if !detail.fix.is_empty() {
                    ui.add_space(SP_XS);
                    theme::strong(ui, told(&detail.fix_heading));
                    ui.label(theme::paragraph(told(&detail.fix)));
                }
            });
            ui.vertical(|ui| {
                let right = ui.available_width();
                if !detail.figures.is_empty() {
                    crate::kit::beside(ui, |ui| {
                        for f in &detail.figures {
                            figure(ui, f);
                        }
                    });
                    if !detail.figures_note.is_empty() {
                        ui.label(egui::RichText::new(told(&detail.figures_note)).color(theme::SECONDARY));
                    }
                }
                if !detail.heads.is_empty() {
                    let total: f32 = detail.shares.iter().sum::<f32>().max(1.);
                    let inner = right - 2.;
                    let widths: Vec<f32> = detail.shares.iter().map(|s| (s / total * inner).floor()).collect();
                    let cols: Vec<Col> = detail.heads.iter().zip(&widths).map(|(h, w)| Col::new(h.as_str(), *w)).collect();
                    let rows = detail.items.len().clamp(4, 8) as f32;
                    egui::Frame::new().stroke(egui::Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        kit::list_headings(ui, &cols);
                        egui::ScrollArea::vertical().id_salt(("health-items", self.selected)).max_height(rows * kit::ROW_H).min_scrolled_height(rows * kit::ROW_H).show(ui, |ui| {
                            for (i, item) in detail.items.iter().enumerate() {
                                let tinted: Vec<(&str, egui::Color32)> = item.cells.iter().map(|(t, tone)| (t.as_str(), tone.colour())).collect();
                                let response = kit::list_row_tinted(ui, &cols, self.item == Some(i), None, &tinted);
                                let response = match &item.deliberate {
                                    Some(reason) => response.on_hover_text(trs(format!("Marked deliberate: {reason}"))),
                                    None => response,
                                };
                                if response.clicked() {
                                    self.item = Some(i);
                                }
                            }
                        });
                    });
                }
                if !detail.caption.is_empty() {
                    ui.label(egui::RichText::new(told(&detail.caption)).color(theme::SECONDARY));
                }
            });
        };
        if stacked { ui.vertical(&mut parts); } else { ui.horizontal_top(&mut parts); }
    }
}

fn state_words(state: &Option<State>) -> String {
    match state {
        Some(State::Pass) => "Pass".to_owned(),
        Some(State::Fail) => "Fail".to_owned(),
        Some(State::NotCounted(w)) => w.clone(),
        None => String::new(),
    }
}

/// The review box: items not counted in the 14 that a reviewer will ask about, and the marked-deliberate line.
fn review(ui: &mut egui::Ui, view: &View) {
    if view.review.is_empty() && view.deliberate.is_empty() {
        return;
    }
    egui::Frame::new()
.fill(theme::AMBER_PANEL)
.stroke(egui::Stroke::new(1., theme::AMBER_EDGE))
.corner_radius(3)
.inner_margin(egui::Margin::symmetric(10, 6))
.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.;
            theme::strong(ui, tr("Review items, not counted in the 14 (a reviewer will ask about them)"));
            let width = ui.available_width();
            for line in &view.review {
                crate::kit::row(ui, |ui| {
                    ui.set_min_height(22.);
                    let text_w = (width - 220.).max(200.);
                    let left = egui::Layout::left_to_right(egui::Align::Center);
                    ui.allocate_ui_with_layout(egui::vec2(text_w, 20.), left, |ui| {
                        crate::kit::set_width(ui, text_w);
                        ui.add(egui::Label::new(told(&line.text)).truncate());
                    });
                    ui.allocate_ui_with_layout(egui::vec2(120., 20.), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        crate::kit::set_width(ui, 120.);
                        ui.label(told(&line.count));
                    });
                    ui.add_space(SP_SM);
                    theme::chip(ui, "Review", theme::Chip::Amber);
                });
            }
            for line in &view.deliberate {
                ui.label(egui::RichText::new(told(line)).color(theme::SECONDARY));
            }
        });
}

/// One figure box: its label, the value large, a note under it.
fn figure(ui: &mut egui::Ui, f: &Figure) {
    egui::Frame::new()
.stroke(egui::Stroke::new(1., theme::GRID_LINE))
.corner_radius(3)
.inner_margin(egui::Margin::symmetric(10, 6))
.show(ui, |ui| {
            // A frame takes the layout of the row it sits in: stacked explicitly, as the frame's figure boxes are.
            ui.vertical(|ui| {
                crate::kit::set_min_width(ui, 120.);
                ui.spacing_mut().item_spacing.y = 2.;
                ui.label(egui::RichText::new(told(&f.label)).color(theme::SECONDARY));
                ui.label(egui::RichText::new(told(&f.value)).font(theme::semibold(18.)).color(f.tone.colour()));
                if !f.note.is_empty() {
                    ui.label(egui::RichText::new(told(&f.note)).color(theme::SECONDARY).size(12.));
                }
            });
        });
}

// ------------------------------------------------------------------------------------------------ Mark as Deliberate

/// Mark as Deliberate (HS-DELIBERATE): why a failing item is right on purpose. It stays counted; every output shows the
/// reason. Remove Mark takes it back.
#[derive(Debug)]
pub(crate) struct HealthMark {
    project: String,
    check: u8,
    check_name: String,
    label: String,
    subject: String,
    reason: String,
    marked: bool,
    error: Option<String>,
    pub(crate) next: Option<Dialog>,
}

impl HealthMark {
    fn new(_app: &App, project: &str, check: u8, check_name: &str, item: &Item) -> Self {
        Self {
            project: project.to_owned(),
            check,
            check_name: check_name.to_owned(),
            label: item.label.clone(),
            subject: item.subject.clone(),
            reason: item.deliberate.clone().unwrap_or_default(),
            marked: item.deliberate.is_some(),
            error: None,
            next: None,
        }
    }

    /// Tests type the reason.
    #[cfg(test)]
    pub(crate) fn set_reason(&mut self, reason: &str) {
        self.reason = reason.to_owned();
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = None;
        theme::heading(ui, "Mark as Deliberate");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 440.);
                ui.label(egui::RichText::new(trs(format!("{} · counted in {}", self.label, self.check_name))).color(theme::SECONDARY));
                let caption = ui.label(tr("Why it is deliberate"));
                ui.add(egui::TextEdit::multiline(&mut self.reason).desired_rows(5).desired_width(f32::INFINITY)).labelled_by(caption.id);
                ui.label(
                    egui::RichText::new(tr("It is still counted. Schedule Health, its export and the Submission Pack list it as deliberate with your reason, so the reviewer sees why. Remove Mark takes it back."))
.color(theme::SECONDARY),
);
                if let Some(e) = &self.error {
                    ui.colored_label(theme::CRITICAL, told(e));
                }
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("OK").default().enabled(!self.reason.trim().is_empty()).why("Say why it is deliberate.")) {
                    match crate::schedule_health_view::mark(app, &self.project, self.check, &self.subject, self.reason.trim()) {
                        Ok(()) => {
                            outcome = Some(Ok(format!("{} marked deliberate.", self.label)));
                            self.next = Some(reopen(app));
                            close = true;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                if col.button(Btn::new("Cancel")) {
                    self.next = Some(reopen(app));
                    close = true;
                }
                col.gap();
                if col.button(Btn::new("Remove Mark").enabled(self.marked).why("This item is not marked.")) {
                    match crate::schedule_health_view::unmark(app, &self.project, self.check, &self.subject) {
                        Ok(()) => {
                            outcome = Some(Ok(format!("{} is no longer marked deliberate.", self.label)));
                            self.next = Some(reopen(app));
                            close = true;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                crate::dialog_help::column_help(col, "dlg-schedule-health");
            });
        });
        (close, outcome)
    }
}

/// Schedule Health again after one of its small windows, with the marks re-read.
fn reopen(app: &mut App) -> Dialog {
    let mut window = ScheduleHealth { selected: 0, item: None, view: None, error: None, next: None };
    window.run(app);
    Dialog::ScheduleHealth(Box::new(window))
}

// ------------------------------------------------------------------------------------------------ Export

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Html,
    Xlsx,
    Pdf,
    Json,
}

impl Format {
    pub(crate) fn suffix(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Xlsx => "xlsx",
            Format::Pdf => "pdf",
            Format::Json => "json",
        }
    }
}

/// Export Schedule Health (HS-EXPORT): HTML, Excel, PDF or JSON, with the three contents switches.
#[derive(Debug)]
pub(crate) struct HealthExport {
    pub(crate) format: Format,
    pub(crate) items: bool,
    pub(crate) fixes: bool,
    pub(crate) review: bool,
    pub(crate) path: String,
    error: Option<String>,
    pub(crate) next: Option<Dialog>,
}

impl HealthExport {
    fn new(app: &App, view: &View) -> Self {
        let folder = app.workspace_path.parent().map(PathBuf::from).unwrap_or_default();
        let path = folder.join(format!("{} Schedule Health.html", crate::schedule_health_view::file_safe(&view.project_id))).display().to_string();
        Self { format: Format::Html, items: true, fixes: true, review: true, path, error: None, next: None }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = None;
        theme::heading(ui, "Export Schedule Health");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 520.);
                kit::option_group(ui, "Format", |ui| {
                    let before = self.format;
                    ui.radio_value(&mut self.format, Format::Html, tr("HTML page, to read, print or send"));
                    ui.radio_value(&mut self.format, Format::Xlsx, tr("Excel workbook: the summary, then one sheet per failed check"));
                    ui.radio_value(&mut self.format, Format::Pdf, tr("PDF, as the Submission Pack puts it"));
                    ui.radio_value(&mut self.format, Format::Json, tr("JSON, the same data the command line and MCP return"));
                    if before != self.format {
                        self.path = PathBuf::from(&self.path).with_extension(self.format.suffix()).display().to_string();
                    }
                });
                ui.add_space(SP_SM);
                kit::option_group(ui, "Contents", |ui| {
                    ui.checkbox(&mut self.items, tr("The activities behind each failed check"));
                    ui.checkbox(&mut self.fixes, tr("How to fix each failed check"));
                    ui.checkbox(&mut self.review, tr("Review items and items marked deliberate, with your reasons"));
                    ui.label(
                        egui::RichText::new(tr("Always included: the 14 results, the project, its data date, the thresholds and targets, and the SAM version."))
.color(theme::SECONDARY)
.size(12.),
);
                });
                ui.add_space(SP_SM);
                crate::kit::row(ui, |ui| {
                    let caption = ui.label(tr("File"));
                    let w = crate::layout::Width::Long.points(ui);
                    crate::file_picker::path_box(ui, &mut self.path, crate::file_picker::Kind::Save, "Export Schedule Health", w).labelled_by(caption.id);
                });
                if let Some(e) = &self.error {
                    ui.colored_label(theme::CRITICAL, told(e));
                }
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Save").default().enabled(!self.path.trim().is_empty()).why("Name the file to write.")) {
                    let path = PathBuf::from(self.path.trim());
                    match crate::schedule_health_view::export(app, self, &path) {
                        Ok(()) => {
                            outcome = Some(Ok(format!("Wrote {}.", path.display())));
                            self.next = Some(reopen(app));
                            close = true;
                        }
                        Err(e) => self.error = Some(format!("Could not write {}: {e}", path.display())),
                    }
                }
                if col.button(Btn::new("Cancel")) {
                    self.next = Some(reopen(app));
                    close = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-schedule-health");
            });
        });
        (close, outcome)
    }
}
