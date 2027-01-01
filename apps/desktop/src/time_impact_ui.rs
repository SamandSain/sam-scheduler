//! TIA-RESULT). The wizard takes the event, the fragment (the new activities and how they tie in) and the update it goes
//! into; the engine (`sam_commands::time_impact`) inserts the fragment into a copy of that update, never the update
//! itself, and the result window shows the finish without and with the event, the delay, the float the fragment used,
//! the milestones that moved and the driving path through the event.
use crate::lang::{told, tr, trs, word};
use crate::app::App;
use crate::dialogs::Dialog;
use crate::kit::{self, Btn, Col};
use crate::layout::{SP_SM, SP_XS};
use crate::theme;
use eframe::egui;
use sam_commands::time_impact::report::{Fragment, FragmentActivity, FragmentTie, PathKind, Report, Request};
use sam_commands::window_analysis::report::Source;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// Tools > Time Impact Analysis....
pub(crate) fn open(app: &mut App) {
    let wizard = TiaWizard::new(app);
    app.open_dialog(Dialog::TimeImpact(Box::new(wizard)));
}

/// Where the fragment goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Into {
    /// The open project as saved.
    Open,
    /// An XER or XML file (read only).
    File,
    /// A baseline of the open project.
    Baseline,
}

/// One editable row of the new activities.
#[derive(Clone, Debug, Default)]
struct ActRow {
    id: String,
    name: String,
    days: String,
    calendar: String,
}

/// One editable tie.
#[derive(Clone, Debug)]
struct TieRow {
    predecessor: String,
    successor: String,
    tie_type: String,
    lag: String,
}

impl Default for TieRow {
    fn default() -> Self {
        Self { predecessor: String::new(), successor: String::new(), tie_type: "FS".into(), lag: "0".into() }
    }
}

/// Which list Add... adds to: the one last clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Activities,
    Ties,
}

enum Msg {
    Done(Result<Report, String>),
}

/// New Time Impact Analysis (TIA-SETUP): 1 the event, 2 the fragment, 3 calculate.
pub(crate) struct TiaWizard {
    step: usize,
    event: String,
    notice: String,
    into: Into,
    file: String,
    baseline: String,
    baselines: Vec<(String, String)>,
    project: Option<(String, String, i64)>,
    milestones: String,
    acts: Vec<ActRow>,
    ties: Vec<TieRow>,
    focus: Focus,
    calendars: Vec<String>,
    error: Option<String>,
    running: Option<mpsc::Receiver<Msg>>,
    saved: Vec<(String, PathBuf)>,
    pub(crate) next: Option<Dialog>,
}

impl std::fmt::Debug for TiaWizard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TiaWizard").field("step", &self.step).field("event", &self.event).finish()
    }
}

impl TiaWizard {
    pub(crate) fn new(app: &App) -> Self {
        let project = app.session.as_ref().map(|s| {
            let p = &s.document().input.project;
            (p.id.clone(), p.data_date.clone(), s.revision())
        });
        let calendars = app.session.as_ref().map(|s| s.document().input.calendars().map(|c| c.id.clone()).collect()).unwrap_or_default();
        let baselines = app
.session
.as_ref()
.map(|s| s.state().baselines.iter().map(|(id, b)| (id.clone(), b.display_id.clone().unwrap_or_default())).collect())
.unwrap_or_default();
        let saved = engine::saved(app);
        Self {
            step: 0,
            event: String::new(),
            notice: String::new(),
            into: if project.is_some() { Into::Open } else { Into::File },
            file: String::new(),
            baseline: String::new(),
            baselines,
            project,
            milestones: String::new(),
            acts: vec![ActRow::default()],
            ties: vec![TieRow::default()],
            focus: Focus::Activities,
            calendars,
            error: None,
            running: None,
            saved,
            next: None,
        }
    }

    /// Tests fill the event and the fragment as a planner types them: activities (ID, name, days) and ties
    /// (predecessor, successor).
    #[cfg(test)]
    pub(crate) fn fill(&mut self, event: &str, notice: &str, acts: &[(&str, &str, &str)], ties: &[(&str, &str)]) {
        self.event = event.to_owned();
        self.notice = notice.to_owned();
        self.acts = acts.iter().map(|(id, name, days)| ActRow { id: (*id).into(), name: (*name).into(), days: (*days).into(), calendar: String::new() }).collect();
        self.ties = ties.iter().map(|(p, s)| TieRow { predecessor: (*p).into(), successor: (*s).into(), ..TieRow::default() }).collect();
    }

    /// The page the wizard shows (0 the event, 1 the fragment, 2 calculate).
    #[cfg(test)]
    pub(crate) fn step(&self) -> usize {
        self.step
    }

    /// The update as the engine reads it.
    fn source(&self) -> Result<Source, String> {
        match self.into {
            Into::Open => {
                let (id, _, _) = self.project.as_ref().ok_or("Open a project, or choose an MPP, XER or XML file.")?;
                Ok(Source::Revision { project_id: id.clone(), revision: None })
            }
            Into::File => {
                let path = self.file.trim();
                if path.is_empty() {
                    return Err("Choose the MPP, XER or XML file of the update.".into());
                }
                Ok(Source::File { path: path.to_owned() })
            }
            Into::Baseline => {
                let (id, _, _) = self.project.as_ref().ok_or("Open the project whose baseline to use.")?;
                if self.baseline.is_empty() {
                    return Err("Choose the baseline.".into());
                }
                Ok(Source::Baseline { project_id: id.clone(), baseline_id: self.baseline.clone() })
            }
        }
    }

    /// The request from the three pages; a plain-words refusal for what is missing or unreadable.
    fn request(&self) -> Result<Request, String> {
        if self.event.trim().is_empty() {
            return Err("Name the event.".into());
        }
        let notice = parse_day(&self.notice).ok_or("Give the date notice was given, as 12-May-27 or 2027-05-12.")?;
        let mut activities = Vec::new();
        for (n, row) in self.acts.iter().enumerate().filter(|(_, r)| !(r.id.trim().is_empty() && r.name.trim().is_empty())) {
            let days: f64 = row.days.trim().trim_end_matches('d').trim().parse().map_err(|_| format!("New activity {}: the duration must be a number of working days.", n + 1))?;
            if row.id.trim().is_empty() {
                return Err(format!("New activity {} needs an ID.", n + 1));
            }
            activities.push(FragmentActivity {
                id: row.id.trim().to_owned(),
                name: row.name.trim().to_owned(),
                duration_days: days,
                calendar: (!row.calendar.trim().is_empty()).then(|| row.calendar.trim().to_owned()),
            });
        }
        if activities.is_empty() {
            return Err("Add at least one new activity: the work the event brings.".into());
        }
        let mut ties = Vec::new();
        for (n, row) in self.ties.iter().enumerate().filter(|(_, r)| !(r.predecessor.trim().is_empty() && r.successor.trim().is_empty())) {
            let lag: f64 = row.lag.trim().trim_end_matches('d').trim().parse().map_err(|_| format!("Tie {}: the lag must be a number of working days.", n + 1))?;
            ties.push(FragmentTie {
                predecessor: id_of(&row.predecessor),
                successor: id_of(&row.successor),
                tie_type: row.tie_type.clone(),
                lag_days: lag,
            });
        }
        let milestones = self.milestones.split([',', ' ', ';']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
        Ok(Request {
            name: None,
            update: self.source()?,
            event: self.event.trim().to_owned(),
            notice_date: notice.format("%Y-%m-%d").to_string(),
            fragment: Fragment { activities, ties },
            milestones,
            calendar: None,
            import_context: None,
        })
    }

    fn into_words(&self) -> String {
        match self.into {
            Into::Open => match &self.project {
                Some((id, dd, _)) => format!("{id}, data date {}: the project as saved", crate::rate_display::date(dd)),
                None => String::new(),
            },
            Into::File => Path::new(self.file.trim()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            Into::Baseline => format!("baseline {}", self.baseline),
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(Msg::Done(Ok(report))) => {
                    self.running = None;
                    self.next = Some(Dialog::TimeImpactResult(Box::new(TiaResult::new(report, None))));
                    return (true, None);
                }
                Ok(Msg::Done(Err(e))) => {
                    self.running = None;
                    self.error = Some(e);
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.running = None;
                    self.error = Some("The calculation stopped without a result.".into());
                }
            }
        }
        theme::heading(ui, "New Time Impact Analysis");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, kit::beside_commands(ui, 820.));
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                steps(ui, self.step);
                crate::dialogs::wizard_pages(ui, "time-impact", 3, self.step, |ui, page| {
                    match page {
                        0 => self.page_event(app, ui),
                        1 => self.page_fragment(ui),
                        _ => self.page_calculate(ui),
                    }
                    if let Some(e) = &self.error {
                        ui.colored_label(theme::CRITICAL, told(e));
                    }
                });
                if self.running.is_some() {
                    crate::kit::row(ui, |ui| {
                        ui.spinner();
                        ui.label(tr("Calculating the update with and without the event..."));
                    });
                }
            });
            let busy = self.running.is_some();
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Back").enabled(self.step > 0 && !busy).why("This is the first page.")) {
                    self.step -= 1;
                    self.error = None;
                }
                if col.button(Btn::new("&Next").default().enabled(self.step < 2 && !busy).why("This is the last page: choose Finish.")) {
                    self.error = self.check_page().err();
                    if self.error.is_none() {
                        self.step += 1;
                    }
                }
                if col.button(Btn::new("&Finish").enabled(self.step >= 1 && !busy).why("Describe the event and add the fragment first.")) {
                    match self.request() {
                        Ok(request) => {
                            self.error = None;
                            let workspace = app.workspace_path.clone();
                            match crate::jobs::spawn("sam-time-impact", ctx, crate::jobs::job!(move {
                                Msg::Done(engine::run(&request, &workspace))
                            })) {
                                Ok(rx) => self.running = Some(rx),
                                Err(error) => self.error = Some(format!("Could not start the request: {error}")),
                            }
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                col.gap();
                if col.button(Btn::new("&Add...").enabled(self.step == 1 && !busy).why("New activities and ties are added on the fragment page.")) {
                    match self.focus {
                        Focus::Activities => self.acts.push(ActRow::default()),
                        Focus::Ties => self.ties.push(TieRow::default()),
                    }
                }
                col.gap();
                if col.button(Btn::new("Cancel")) {
                    close = true;
                }
                crate::dialog_help::column_help(col, "dlg-time-impact");
            });
        });
        (close, None)
    }

    /// What Next checks before leaving a page.
    fn check_page(&self) -> Result<(), String> {
        match self.step {
            0 => {
                if self.event.trim().is_empty() {
                    return Err("Name the event.".into());
                }
                parse_day(&self.notice).ok_or("Give the date notice was given, as 12-May-27 or 2027-05-12.")?;
                self.source().map(|_| ())
            }
            _ => self.request().map(|_| ()),
        }
    }

    fn page_event(&mut self, app: &mut App, ui: &mut egui::Ui) {
        crate::layout::form_grid("tia-event").show(ui, |ui| {
            let caption = kit::label_cell(ui, "Event");
            ui.add(egui::TextEdit::singleline(&mut self.event).hint_text(tr("Revised pump specification (RFI 118)")).desired_width(crate::kit::within(ui, 520.))).labelled_by(caption.id);
            ui.end_row();
            let caption = kit::label_cell(ui, "Notice given");
            ui.add(egui::TextEdit::singleline(&mut self.notice).hint_text(tr("12-May-27")).desired_width(crate::kit::within(ui, 160.))).labelled_by(caption.id);
            ui.end_row();
            let caption = kit::label_cell(ui, "Milestones");
            ui.add(egui::TextEdit::singleline(&mut self.milestones).hint_text(tr("All milestones; or IDs, such as M300, M400")).desired_width(crate::kit::within(ui, 520.))).labelled_by(caption.id);
            ui.end_row();
        });
        kit::option_group(ui, "Inserted into: the last update before the event", |ui| {
            let open_words = match &self.project {
                Some((id, dd, _)) => format!("{id} as saved, data date {}", crate::rate_display::date(dd)),
                None => "The open project (none is open)".to_owned(),
            };
            ui.add_enabled_ui(self.project.is_some(), |ui| {
                ui.radio_value(&mut self.into, Into::Open, told(open_words));
            });
            ui.radio_value(&mut self.into, Into::File, tr("An MPP, XER or XML file of the update (read only)"));
            if self.into == Into::File {
                crate::kit::row(ui, |ui| {
                    ui.add_space(22.);
                    let w = crate::layout::Width::Long.points(ui);
                    crate::file_picker::path_box(ui, &mut self.file, crate::file_picker::Kind::Open, "Update file", w);
                });
            }
            ui.add_enabled_ui(self.project.is_some() && !self.baselines.is_empty(), |ui| {
                ui.radio_value(&mut self.into, Into::Baseline, tr("A baseline of the open project"));
            });
            if self.into == Into::Baseline {
                crate::kit::row(ui, |ui| {
                    ui.add_space(22.);
                    let shown = self.baselines.iter().find(|(id, _)| *id == self.baseline).map(|(id, n)| format!("{id} {n}")).unwrap_or_else(|| "Choose...".into());
                    egui::ComboBox::from_id_salt("tia-baseline").selected_text(word(shown)).width(crate::kit::within(ui, 320.)).show_ui(ui, |ui| {
                        for (id, name) in &self.baselines {
                            ui.selectable_value(&mut self.baseline, id.clone(), format!("{id} {name}"));
                        }
                    })
.response
.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Baseline")));
                });
            }
            ui.label(egui::RichText::new(tr("The fragment goes into a copy; the update itself is never changed. Its own schedule options are used.")).color(theme::SECONDARY));
        });
        if !self.saved.is_empty() {
            ui.add_space(SP_SM);
            theme::strong(ui, tr("Saved analyses"));
            let mut open = None;
            for (name, path) in &self.saved {
                if ui.link(name).clicked() {
                    open = Some((name.clone(), path.clone()));
                }
            }
            if let Some((name, path)) = open {
                match engine::load(&name, &path, app) {
                    Ok(report) => self.next = Some(Dialog::TimeImpactResult(Box::new(TiaResult::new(report, Some(path))))),
                    Err(e) => self.error = Some(e),
                }
            }
        }
    }

    fn page_fragment(&mut self, ui: &mut egui::Ui) {
        crate::layout::form_grid("tia-fragment-head").show(ui, |ui| {
            kit::label_cell(ui, "Event");
            ui.label(self.event.trim());
            ui.end_row();
            kit::label_cell(ui, "Notice given");
            ui.label(parse_day(&self.notice).map(crate::rate_display::day_text).unwrap_or_default());
            ui.end_row();
            kit::label_cell(ui, "Inserted into");
            ui.label(told(self.into_words()));
            ui.end_row();
        });
        let width = ui.available_width() - 24.;
        let act_cols = [Col::new("ID", 90.), Col::new("Name", width - 90. - 100. - 170.), Col::new("Duration", 100.), Col::new("Calendar", 170.)];
        let calendars = self.calendars.clone();
        let mut remove_act = None;
        let clicked = kit::option_group(ui, "New activities", |ui| {
            let mut clicked = false;
            frame_list(ui, kit::heading_band, &act_cols, 4, |ui| {
                for (i, row) in self.acts.iter_mut().enumerate() {
                    let r = kit::table_row(ui, &act_cols, false, |ui, c| match c {
                        0 => {
                            clicked |= ui.add(egui::TextEdit::singleline(&mut row.id).hint_text("F-01").frame(egui::Frame::NONE)).accessible_name(&trs(format!("ID of new activity {}", i + 1))).gained_focus();
                        }
                        1 => {
                            clicked |= ui.add(egui::TextEdit::singleline(&mut row.name).hint_text(tr("Redesign pump bases")).frame(egui::Frame::NONE)).accessible_name(&trs(format!("Name of new activity {}", i + 1))).gained_focus();
                        }
                        2 => {
                            clicked |= ui.add(egui::TextEdit::singleline(&mut row.days).hint_text("15").frame(egui::Frame::NONE)).accessible_name(&trs(format!("Duration of new activity {}", i + 1))).gained_focus();
                        }
                        _ => {
                            let shown = if row.calendar.is_empty() { "Project default".to_owned() } else { sam_domain::calendars::display_name(&row.calendar).to_owned() };
                            egui::ComboBox::from_id_salt(("tia-cal", i)).selected_text(word(shown)).width(crate::kit::within(ui, 150.)).show_ui(ui, |ui| {
                                ui.selectable_value(&mut row.calendar, String::new(), tr("Project default"));
                                for c in &calendars {
                                    ui.selectable_value(&mut row.calendar, c.clone(), word(sam_domain::calendars::display_name(c)));
                                }
                            })
.response
.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, trs(format!("Calendar of new activity {}", i + 1))));
                        }
                    });
                    r.context_menu(|ui| {
                        if ui.button(tr("Remove row")).clicked() {
                            remove_act = Some(i);
                            ui.close();
                        }
                    });
                }
            });
            clicked
        });
        if clicked {
            self.focus = Focus::Activities;
        }
        if let Some(i) = remove_act {
            self.acts.remove(i);
        }
        let tie_cols = [Col::new("Predecessor", (width - 160.) / 2.), Col::new("Successor", (width - 160.) / 2.), Col::new("Type", 80.), Col::new("Lag", 80.)];
        let mut remove_tie = None;
        let clicked = kit::option_group(ui, "How they tie in", |ui| {
            let mut clicked = false;
            frame_list(ui, kit::heading_band, &tie_cols, 4, |ui| {
                for (i, row) in self.ties.iter_mut().enumerate() {
                    let r = kit::table_row(ui, &tie_cols, false, |ui, c| match c {
                        0 => {
                            clicked |= ui.add(egui::TextEdit::singleline(&mut row.predecessor).hint_text("A0820").frame(egui::Frame::NONE)).accessible_name(&trs(format!("Predecessor of tie {}", i + 1))).gained_focus();
                        }
                        1 => {
                            clicked |= ui.add(egui::TextEdit::singleline(&mut row.successor).hint_text("F-01").frame(egui::Frame::NONE)).accessible_name(&trs(format!("Successor of tie {}", i + 1))).gained_focus();
                        }
                        2 => {
                            egui::ComboBox::from_id_salt(("tia-type", i)).selected_text(word(row.tie_type.clone())).width(60.).show_ui(ui, |ui| {
                                for t in ["FS", "SS", "FF", "SF"] {
                                    ui.selectable_value(&mut row.tie_type, t.to_owned(), told(t));
                                }
                            })
.response
.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, trs(format!("Type of tie {}", i + 1))));
                        }
                        _ => {
                            clicked |= ui.add(egui::TextEdit::singleline(&mut row.lag).frame(egui::Frame::NONE)).accessible_name(&trs(format!("Lag of tie {}", i + 1))).gained_focus();
                        }
                    });
                    r.context_menu(|ui| {
                        if ui.button(tr("Remove row")).clicked() {
                            remove_tie = Some(i);
                            ui.close();
                        }
                    });
                }
            });
            clicked
        });
        if clicked {
            self.focus = Focus::Ties;
        }
        if let Some(i) = remove_tie {
            self.ties.remove(i);
        }
        ui.label(
            egui::RichText::new(trs(format!(
                "The fragment goes into a copy of {}; the update itself is never changed. Its own schedule options are used. Add... adds a row to the list you last typed in; right-click a row to remove it.",
                self.into_words().split(',').next().unwrap_or_default()
)))
.color(theme::SECONDARY),
);
    }

    fn page_calculate(&mut self, ui: &mut egui::Ui) {
        let acts = self.acts.iter().filter(|r| !r.id.trim().is_empty()).count();
        let ties = self.ties.iter().filter(|r| !r.predecessor.trim().is_empty()).count();
        crate::layout::form_grid("tia-calc").show(ui, |ui| {
            kit::label_cell(ui, "Event");
            ui.label(self.event.trim());
            ui.end_row();
            kit::label_cell(ui, "Fragment");
            ui.label(format!("{}, {}", crate::window_analysis_ui::count(acts, "new activity", "new activities"), crate::window_analysis_ui::count(ties, "tie", "ties")));
            ui.end_row();
            kit::label_cell(ui, "Inserted into");
            ui.label(told(self.into_words()));
            ui.end_row();
            kit::label_cell(ui, "Milestones");
            ui.label(told(if self.milestones.trim().is_empty() { "Every milestone".to_owned() } else { self.milestones.trim().to_owned() }));
            ui.end_row();
        });
        ui.label(
            egui::RichText::new(tr("Finish calculates a copy of the update twice, without and with the fragment, at the update's data date with its own schedule options, and measures the difference in working days on the project's default calendar."))
.color(theme::SECONDARY),
);
    }
}

/// The wizard's three steps, the current one highlighted (the frame's step pills).
fn steps(ui: &mut egui::Ui, now: usize) {
    crate::kit::row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        for (i, text) in ["1 · The event", "2 · The fragment", "3 · Calculate"].iter().enumerate() {
            theme::chip(ui, text, if i == now { theme::Chip::Blue } else { theme::Chip::Slate });
        }
    });
}

/// A framed list of `rows` rows' height with the columns' heading band.
fn frame_list(ui: &mut egui::Ui, headings: fn(&mut egui::Ui, &[Col]), cols: &[Col], rows: usize, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().stroke(egui::Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        headings(ui, cols);
        egui::ScrollArea::vertical().id_salt(cols.first().map(|c| c.title)).max_height(rows as f32 * kit::ROW_H).min_scrolled_height(rows as f32 * kit::ROW_H).show(ui, |ui| {
            crate::kit::set_width(ui, kit::cols_width(cols));
            add(ui);
        });
    });
}

/// "A0820 Pump data approved" or "A0820" -> "A0820".
fn id_of(text: &str) -> String {
    text.split_whitespace().next().unwrap_or_default().to_owned()
}

/// A day typed as 12-May-27, 12-May-2027 or 2027-05-12.
fn parse_day(text: &str) -> Option<chrono::NaiveDate> {
    crate::date_picker::typed_day(text)
}

// ------------------------------------------------------------------------------------------------ the result

/// Time Impact Analysis result (TIA-RESULT).
pub(crate) struct TiaResult {
    report: Report,
    saved_at: Option<PathBuf>,
    note: String,
    noting: bool,
    status: Option<Result<String, String>>,
    pub(crate) next: Option<Dialog>,
}

impl std::fmt::Debug for TiaResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TiaResult").field("event", &self.report.event).finish()
    }
}

impl TiaResult {
    pub(crate) fn new(report: Report, saved_at: Option<PathBuf>) -> Self {
        Self { report, saved_at, note: String::new(), noting: false, status: None, next: None }
    }

    #[cfg(test)]
    pub(crate) fn report(&self) -> &Report {
        &self.report
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let r = self.report.clone();
        theme::heading(ui, format!("Time Impact Analysis: {}", r.event));
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, kit::beside_commands(ui, 880.));
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                ui.label(
                    egui::RichText::new(trs(format!(
                        "{} · inserted into {} (data date {}) · calculated by SAM now on a copy",
                        r.event,
                        r.update.label,
                        crate::rate_display::date(&r.update.data_date)
)))
.color(theme::SECONDARY),
);
                for refusal in &r.refusals {
                    ui.colored_label(theme::CRITICAL, told(refusal));
                }
                crate::kit::beside(ui, |ui| {
                    let day = |d: &Option<String>| d.as_deref().map(crate::rate_display::date).unwrap_or_else(|| "none".into());
                    fig(ui, "Forecast finish without the event", &day(&r.finish_without), "", theme::INK);
                    let late = r.delay.is_some_and(|d| d.minutes > 0);
                    fig(ui, "With the event", &day(&r.finish_with), "", if late { theme::LATE_TEXT } else { theme::INK });
                    let delay = r.delay.as_ref().map(|d| format!("{} working days", crate::window_analysis_ui::signed(d).trim_end_matches('d'))).unwrap_or_default();
                    fig(ui, "Delay to the finish", &delay, "", if late { theme::LATE_TEXT } else { theme::INK });
                    let used = r.float_used.map(|s| days(s.days)).unwrap_or_default();
                    fig(ui, "Float the fragment used", &used, &format!("of {} added", days(r.added.days)), theme::INK);
                });
                kit::option_group(ui, "Milestones", |ui| {
                    let w = ui.available_width() - 4.;
                    let cols = [Col::new("Milestone", w - 330.), Col::new("Without", 120.), Col::new("With", 120.), Col::new("Moved", 90.)];
                    frame_list(ui, kit::list_headings, &cols, r.milestones.len().clamp(3, 6), |ui| {
                        for m in &r.milestones {
                            let moved = m.moved.as_ref().map(crate::window_analysis_ui::signed).unwrap_or_default();
                            let tone = match m.moved.map(|a| a.minutes.signum()) {
                                Some(1) => theme::LATE_TEXT,
                                Some(-1) => theme::GAIN_TEXT,
                                _ => theme::INK,
                            };
                            let name = format!("{} {}", m.activity_id, m.name);
                            let without = m.without.as_deref().map(crate::rate_display::date).unwrap_or_default();
                            let with = m.with.as_deref().map(crate::rate_display::date).unwrap_or_default();
                            kit::list_row_tinted(ui, &cols, false, None, &[(&name, theme::INK), (&without, theme::INK), (&with, theme::INK), (&moved, tone)]);
                        }
                    });
                });
                kit::option_group(ui, "The driving path through the event", |ui| {
                    if r.path.is_empty() {
                        ui.label(egui::RichText::new(tr("No driving path through the event was found.")).color(theme::SECONDARY));
                    } else {
                        let mut job = egui::text::LayoutJob::default();
                        for (i, step) in r.path.iter().enumerate() {
                            if i > 0 {
                                job.append(" \u{2192} ", 0., egui::TextFormat { font_id: theme::font(theme::BODY), color: theme::INK, ..Default::default() });
                            }
                            let font = if step.fragment { theme::semibold(theme::BODY) } else { theme::font(theme::BODY) };
                            job.append(&format!("{} {}", step.activity_id, step.name), 0., egui::TextFormat { font_id: font, color: theme::INK, ..Default::default() });
                        }
                        job.wrap.max_width = ui.available_width();
                        ui.label(job);
                        if r.path_kind == PathKind::DrivingChain {
                            ui.label(egui::RichText::new(tr("The longest path does not pass through the event: this is the chain that drives from the fragment to the finish.")).color(theme::SECONDARY));
                        }
                    }
                });
                for note in &r.notes {
                    ui.label(egui::RichText::new(told(note)).color(theme::SECONDARY));
                }
                ui.label(
                    egui::RichText::new(tr("Kept with the analysis: the update's fingerprint, the fragment, the settings and your notes. Export gives HTML, Excel, PDF or JSON, and the Submission Pack can carry it."))
.color(theme::SECONDARY),
);
                if self.noting {
                    ui.add_space(SP_XS);
                    let caption = ui.label(tr("Note"));
                    ui.add(egui::TextEdit::multiline(&mut self.note).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(caption.id);
                }
                for n in &r.analyst_notes {
                    ui.label(egui::RichText::new(trs(format!("Note: {}", n.text))).color(theme::REVISION_TEXT));
                }
                if let Some(status) = &self.status {
                    match status {
                        Ok(t) => ui.colored_label(theme::GAIN_TEXT, told(t)),
                        Err(t) => ui.colored_label(theme::CRITICAL, told(t)),
                    };
                }
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Export...")) {
                    self.next = Some(Dialog::TimeImpactResult(Box::new(TiaResult::new(self.report.clone(), self.saved_at.clone()))));
                    self.status = Some(engine::export_dialog(app, &self.report));
                }
                if col.button(Btn::new("&Save Analysis").default()) {
                    if self.noting && !self.note.trim().is_empty() {
                        self.report.analyst_notes.push(sam_commands::time_impact::report::AnalystNote { text: self.note.trim().to_owned() });
                        self.note.clear();
                        self.noting = false;
                    }
                    match engine::save(app, &self.report) {
                        Ok((path, words)) => {
                            self.status = Some(Ok(words));
                            self.saved_at = Some(path);
                        }
                        Err(e) => self.status = Some(Err(e)),
                    }
                }
                if col.button(Btn::new("&Note...")) {
                    self.noting = true;
                }
                col.gap();
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                crate::dialog_help::column_help(col, "dlg-time-impact");
            });
        });
        // Export opens its file dialog in place; the window stays.
        if self.next.is_some() && !close {
            self.next = None;
        }
        (close, None)
    }
}

/// "9 days", "2.5 days".
fn days(d: f64) -> String {
    let t = if (d - d.round()).abs() < 0.005 { format!("{:.0}", d.round()) } else { format!("{d:.2}") };
    format!("{t} {}", if t == "1" { "day" } else { "days" })
}

/// A figure box: its label, the value large, a note under it.
fn fig(ui: &mut egui::Ui, label: &str, value: &str, note: &str, colour: egui::Color32) {
    egui::Frame::new().stroke(egui::Stroke::new(1., theme::GRID_LINE)).corner_radius(3).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        // A frame takes the layout of the row it sits in: stacked explicitly, as the frame's figure boxes are.
        ui.vertical(|ui| {
            crate::kit::set_min_width(ui, 150.);
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(egui::RichText::new(told(label)).color(theme::SECONDARY));
            ui.label(egui::RichText::new(value).font(theme::semibold(18.)).color(colour));
            if !note.is_empty() {
                ui.label(egui::RichText::new(told(note)).color(theme::SECONDARY).size(12.));
            }
        });
    });
}

/// The engine's calls (sam_commands::time_impact), in one place.
mod engine {
    use super::*;

    pub(super) fn run(request: &Request, workspace: &Path) -> Result<Report, String> {
        sam_commands::time_impact::run(request, Some(workspace))
    }

    thread_local! {
        /// The revision each shared analysis was opened or last saved at, by name, so a save over someone else's change is
        /// refused in the server's words instead of overwriting it.
        static REVISIONS: std::cell::RefCell<std::collections::HashMap<String, i64>> = Default::default();
    }

    /// The saved analyses: the workspace's own, or the team's on a shared project (their path is empty; open by name).
    pub(super) fn saved(app: &App) -> Vec<(String, PathBuf)> {
        // web: blocking server call on the UI thread
        match app.record_store() {
            Ok(store) => sam_commands::time_impact::saved::list_in(&store).unwrap_or_default().into_iter().map(|l| (l.name, PathBuf::new())).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub(super) fn load(name: &str, _path: &Path, app: &App) -> Result<Report, String> {
        // web: blocking server call on the UI thread
        let (saved, revision) = sam_commands::time_impact::saved::load_in(&app.record_store()?, name, Some(app.workspace_path.as_path()))?;
        if let Some(r) = revision {
            REVISIONS.with(|m| m.borrow_mut().insert(name.to_owned(), r));
        }
        Ok(saved.report)
    }

    /// Saves the analysis; returns an empty path (it is kept by name) and the status line.
    pub(super) fn save(app: &App, report: &Report) -> Result<(PathBuf, String), String> {
        // web: blocking server call on the UI thread
        let store = app.record_store()?;
        let opened = REVISIONS.with(|m| m.borrow().get(&report.name).copied());
        if opened.is_none() && sam_commands::time_impact::saved::exists_in(&store, &report.name)? {
            return Err(format!("A saved analysis named \"{}\" already exists, so nothing was saved. Open that one to change it, or give this analysis another name.", report.name));
        }
        let name = sam_commands::time_impact::saved::save_in(&store, report, opened)?;
        if let Ok((_, Some(revision))) = sam_commands::time_impact::saved::open_in(&store, &name, Some(app.workspace_path.as_path())) {
            REVISIONS.with(|m| m.borrow_mut().insert(name.clone(), revision));
        }
        let words = if app.lan.active() {
            format!("Saved as \"{name}\" on the shared project, for the whole team.")
        } else {
            if crate::app::in_tryout() { format!("Saved as \"{name}\". It is kept in this browser while you work.") } else { format!("Saved as \"{name}\" in this workspace. A backup of the workspace carries it.") }
        };
        Ok((PathBuf::new(), words))
    }

    /// Export...: the file chooser, then HTML, Excel, PDF or JSON by the chosen file's extension.
    pub(super) fn export_dialog(app: &App, report: &Report) -> Result<String, String> {
        let folder = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let suggested = folder.join(format!("{} Time Impact Analysis.html", report.name));
        let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Save, "Export Time Impact Analysis (.html, .xlsx, .pdf or .json)", &suggested.display().to_string()).map(PathBuf::from) else {
            return Err("Nothing exported.".into());
        };
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let written = match ext.as_str() {
            "xlsx" => sam_commands::time_impact::export::to_xlsx(report).and_then(|bytes| crate::files::write_new(&path, &bytes)),
            "json" => sam_commands::time_impact::export::to_json(report).and_then(|bytes| crate::files::write_new(&path, &bytes)),
            "pdf" => {
                let pages = sam_commands::printed_pages::time_impact_pages(report);
                let marks = sam_commands::report_page::lay_out(&pages, sam_commands::report_page::Paper::default());
                crate::files::write_new(&path, &sam_commands::report_page::pdf(&marks, &format!("Time Impact Analysis: {}", report.event)))
            }
            _ => crate::files::write_new(&path, sam_commands::time_impact::export::to_html(report).as_bytes()),
        };
        written.map(|_| format!("Wrote {}.", path.display())).map_err(|e| format!("Could not write {}: {e}", path.display()))
    }
}
