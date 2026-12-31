//! Trace Driving Path (`sam_commands::driving_path`): from any activity, back to what drives it and forward to what it drives, with near-
//! driving work within a chosen number of working days. It reads the last Schedule and changes nothing.
use crate::lang::{told, tr, trs, word};
use crate::app::{App, View};
use crate::kit::{self, Btn, Col};
use crate::layout::SP_SM;
use crate::theme;
use eframe::egui;
use sam_commands::driving_path::{Request, Step, Trace, trace};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Back,
    Forward,
    Both,
}

#[derive(Debug)]
pub(crate) struct DrivingPath {
    activity: String,
    find: String,
    way: Way,
    near: bool,
    near_days: String,
    on_gantt: bool,
    result: Option<Result<Trace, String>>,
    /// The picked activity of the lists: forward, and its place.
    picked: Option<(bool, usize)>,
    /// The file to write, while Export is open.
    export: Option<String>,
    message: Option<Result<String, String>>,
}

/// The lists' width; less in a window with less room.
const WIDTH: f32 = 720.;
/// Steps further out than this are not indented further: a long path stays readable.
const DEEPEST: u32 = 8;

impl DrivingPath {
    pub(crate) fn new(app: &App) -> Self {
        let mut page = Self {
            activity: app.selected.clone(),
            find: String::new(),
            way: Way::Both,
            near: true,
            near_days: "5".into(),
            on_gantt: true,
            result: None,
            picked: None,
            export: None,
            message: None,
        };
        if !page.activity.is_empty() {
            page.run(app);
        }
        page
    }

    fn run(&mut self, app: &App) {
        self.picked = None;
        self.message = None;
        let Some(session) = &app.session else { return };
        let per_day = i64::from(session.document().input.calendar.hours_per_day.minutes()).max(1);
        let near_minutes = if self.near {
            match self.near_days.trim().parse::<f64>() {
                Ok(days) if (0. ..=1000.).contains(&days) => (days * per_day as f64).round() as i64,
                _ => {
                    self.result = Some(Err("Enter the working days as a number from 0 to 1000.".into()));
                    return;
                }
            }
        } else {
            0
        };
        self.result = Some(trace(session.state(), &Request {
            activity_id: self.activity.clone(),
            back: self.way != Way::Forward,
            forward: self.way != Way::Back,
            near_minutes,
        }));
    }

    /// The driving activities of the trace, selected in the Activities window so the Gantt shows the path.
    fn select_path(&self, app: &mut App) {
        if let Some(Ok(t)) = self.result.as_ref().filter(|_| self.on_gantt) {
            app.selected_activities = t.back.iter().chain(&t.forward).filter(|s| s.driving()).map(|s| s.id.clone()).chain([t.activity_id.clone()]).collect();
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        let project = app.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default();
        theme::heading(ui, format!("Trace Driving Path: {project}"));
        let (mut close, mut outcome) = (false, None);
        let room = crate::dialogs::dialog_room(ui);
        let width = crate::kit::beside_commands(ui, WIDTH);
        // What the choices, the captions and the words leave the two lists, in rows.
        let most = (((room.y - 300.) / 2. / kit::ROW_H) as usize).clamp(3, 8) - 1;
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, width);
                self.choices(app, ui);
                match &self.result {
                    None => {
                        ui.add_space(SP_SM);
                        ui.label(tr("Choose an activity, then Trace."));
                    }
                    Some(Err(e)) => {
                        ui.add_space(SP_SM);
                        ui.colored_label(theme::CRITICAL, told(e));
                    }
                    Some(Ok(t)) => {
                        for (forward, asked, caption, steps, none) in [
                            (false, self.way != Way::Forward, format!("What drives {} {}", t.activity_id, t.activity_name), &t.back, "No unfinished work before it is this close to driving it."),
                            (true, self.way != Way::Back, format!("What {} {} drives", t.activity_id, t.activity_name), &t.forward, "It moves no other activity within these days."),
                        ] {
                            if asked {
                                ui.add_space(SP_SM);
                                theme::strong(ui, told(caption));
                                let at = self.picked.filter(|(way, _)| *way == forward).map(|(_, i)| i);
                                if let Some(i) = list(ui, forward, steps, at, none, (width, most)) {
                                    self.picked = Some((forward, i));
                                }
                            }
                        }
                        ui.add_space(SP_SM);
                        ui.add(egui::Label::new(trs(format!("In short: {}", sam_commands::driving_path::in_short_said(t)))).wrap());
                    }
                }
                if let Some(path) = &mut self.export {
                    ui.add_space(SP_SM);
                    crate::kit::row(ui, |ui| {
                        let caption = ui.label(tr("File (.pdf, .html or .xlsx)"));
                        let w = crate::layout::Width::Long.points(ui);
                        crate::file_picker::path_box(ui, path, crate::file_picker::Kind::Save, "Export Driving Path", w).labelled_by(caption.id);
                    });
                }
                match &self.message {
                    Some(Ok(text)) => { ui.label(told(text)); }
                    Some(Err(text)) => { ui.colored_label(theme::CRITICAL, told(text)); }
                    None => {}
                }
            });
            let traced = matches!(self.result, Some(Ok(_)));
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Trace").default().enabled(!self.activity.is_empty()).why("Choose an activity first.")) {
                    self.run(app);
                }
                if col.button(Btn::new("&Go To").enabled(traced).why("Trace a path first.").hint("Show the picked activity, or the traced one, in the Activities window")) {
                    let id = self.picked_id().unwrap_or_else(|| self.activity.clone());
                    app.view = View::Activities;
                    app.select_activity(id);
                    self.select_path(app);
                    close = true;
                }
                if self.export.is_none() {
                    if col.button(Btn::new("&Export...").enabled(traced).why("Trace a path first.")) {
                        let folder = app.workspace_path.parent().map(PathBuf::from).unwrap_or_default();
                        self.export = Some(folder.join(format!("{} Driving Path.pdf", crate::schedule_health_view::file_safe(&self.activity))).display().to_string());
                        self.message = None;
                    }
                } else if col.button(Btn::new("&Save File")) {
                    self.message = Some(self.write(app));
                    if matches!(self.message, Some(Ok(_))) {
                        self.export = None;
                    }
                }
                col.gap();
                if col.button(Btn::new("Close")) {
                    self.select_path(app);
                    if let Some(Ok(t)) = self.result.as_ref().filter(|_| self.on_gantt) {
                        outcome = Some(Ok(format!("The driving path of {} is selected in the Activities window.", t.activity_id)));
                    }
                    close = true;
                }
                crate::dialog_help::column_help(col, "dlg-driving-path");
            });
        });
        (close, outcome)
    }

    fn choices(&mut self, app: &App, ui: &mut egui::Ui) {
        let names = |id: &str| app.session.as_ref().and_then(|s| s.document().activity_names.get(id).cloned()).unwrap_or_default();
        crate::kit::row(ui, |ui| {
            let caption = ui.label(tr("Activity"));
            let shown = if self.activity.is_empty() { "Choose an activity".to_owned() } else { format!("{} {}", self.activity, names(&self.activity)) };
            let mut chosen = None;
            egui::ComboBox::from_id_salt("driving-activity").selected_text(word(shown)).width(crate::kit::within(ui, 360.)).height(320.).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
                let find = ui.add(egui::TextEdit::singleline(&mut self.find).hint_text(tr("Find an ID or a name")).desired_width(crate::kit::within(ui, 340.)));
                find.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Find an activity")));
                let wanted = self.find.trim().to_lowercase();
                let activities = app.session.iter().flat_map(|s| &s.document().input.activities);
                let mut left = 0;
                for a in activities.filter(|a| a.status != "completed" && a.activity_type != "wbs_summary" && a.activity_type != "level_of_effort") {
                    let name = names(&a.id);
                    if !wanted.is_empty() && !a.id.to_lowercase().contains(&wanted) && !name.to_lowercase().contains(&wanted) {
                        continue;
                    }
                    left += 1;
                    if left <= 100 && ui.selectable_label(a.id == self.activity, format!("{} {name}", a.id)).clicked() {
                        chosen = Some(a.id.clone());
                        ui.close();
                    }
                }
                if left == 0 {
                    ui.label(tr("No unfinished activity matches."));
                } else if left > 100 {
                    ui.small(trs(format!("{} more. Type part of the ID or name.", left - 100)));
                }
            }).response.labelled_by(caption.id);
            if let Some(id) = chosen {
                self.activity = id;
                self.run(app);
            }
        });
        ui.add_space(SP_SM);
        let before = (self.way, self.near);
        kit::option_group(ui, "Trace", |ui| {
            crate::kit::row(ui, |ui| {
                ui.radio_value(&mut self.way, Way::Back, tr("Back: what drives it"));
                ui.radio_value(&mut self.way, Way::Forward, tr("Forward: what it drives"));
                ui.radio_value(&mut self.way, Way::Both, tr("Both"));
            });
            crate::kit::row(ui, |ui| {
                ui.checkbox(&mut self.near, tr("Also show near-driving work within"));
                let days = ui.add_enabled(self.near, egui::TextEdit::singleline(&mut self.near_days).desired_width(40.));
                days.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Working days")));
                ui.label(tr("working days"));
            });
            ui.checkbox(&mut self.on_gantt, tr("Show the path on the Gantt")).on_hover_text(tr("Selects the driving activities in the Activities window when you close this window"));
        });
        if before != (self.way, self.near) && self.result.is_some() {
            self.run(app);
        }
    }

    fn picked_id(&self) -> Option<String> {
        let Some(Ok(t)) = &self.result else { return None };
        let (forward, i) = self.picked?;
        (if forward { &t.forward } else { &t.back }).get(i).map(|s| s.id.clone())
    }

    fn write(&self, app: &App) -> Result<String, String> {
        let (Some(Ok(t)), Some(path), Some(session)) = (&self.result, &self.export, &app.session) else { return Err("Trace a path first.".into()) };
        let path = PathBuf::from(path.trim());
        let doc = session.document();
        let pages = [sam_commands::driving_path::page(t, &doc.name, &doc.input.project.data_date, &sam_commands::schedule_reports::printed_today(), &time, &crate::rate_display::date)];
        let bytes = match path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase().as_str() {
            "pdf" => {
                let paper = sam_commands::schedule_reports::Options::new(sam_commands::schedule_reports::ReportKind::BaselineVariance).paper;
                sam_commands::report_page::pdf(&sam_commands::report_page::lay_out(&pages, paper), "Driving Path")
            }
            "html" => sam_commands::report_page::html_document(&pages).into_bytes(),
            "xlsx" => sam_commands::report_page::xlsx(&pages)?,
            _ => return Err("End the file name in .pdf, .html or .xlsx.".into()),
        };
        crate::files::write_new(&path, &bytes)?;
        Ok(format!("Wrote {}.", path.display()))
    }
}

/// Working minutes in the reader's own unit.
fn time(minutes: i64) -> String {
    crate::rate_display::time_with_unit(minutes)
}

/// One way of the trace: each activity under the one it ties to, a grey line where the path starts. Returns the clicked step.
fn list(ui: &mut egui::Ui, forward: bool, steps: &[Step], picked: Option<usize>, none: &str, (width, most): (f32, usize)) -> Option<usize> {
    // What each line is: a step, or the note under it.
    let mut lines: Vec<(usize, bool)> = vec![];
    for (i, s) in steps.iter().enumerate() {
        lines.push((i, false));
        if !forward && s.note.is_some() {
            lines.push((i, true));
        }
    }
    let cells = |&(i, note): &(usize, bool)| -> [String; 4] {
        let s = &steps[i];
        let level = s.level.min(DEEPEST) as usize - usize::from(!note);
        let indent = "    ".repeat(level);
        if note {
            return [format!("{indent}{}", s.note.as_deref().map(dated).unwrap_or_default()), String::new(), String::new(), String::new()];
        }
        let lag = if s.lag_hours.minutes() == 0 { String::new() } else { format!(" {}{}", if s.lag_hours.minutes() > 0 { "+" } else { "" }, time(i64::from(s.lag_hours.minutes()))) };
        let float = match (&s.note, s.driving()) {
            (Some(note), _) if forward => format!("{}, {note}", time(s.relative_float_minutes)),
            (_, true) => format!("{}, driving", time(0)),
            (_, false) => format!("{}, near", time(s.relative_float_minutes)),
        };
        [
            format!("{indent}{} {}", s.id, s.name),
            sam_commands::driving_path::tie(s, &lag, forward),
            crate::rate_display::date(&s.finish),
            float,
        ]
    };
    let shown: Vec<[String; 4]> = lines.iter().take(200).map(&cells).collect();
    let mut cols: Vec<Col> = ["Activity", "Tie", "Finish", "Relative float"].iter().enumerate()
.map(|(c, head)| Col::fit(ui, head, shown.iter().map(|r| if c == 0 { "" } else { r[c].as_str() }))).collect();
    kit::fit_columns(ui, &mut cols, width - 2., 0);
    let mut clicked = None;
    let height = kit::ROW_H * (lines.len().clamp(2, most) + 1) as f32 + 2.;
    kit::list_panel(ui, ("driving", forward), &cols, height, None, steps.is_empty().then_some(none), |ui| {
        kit::rows_in_view(ui, lines.len(), |ui, at| {
            let (i, note) = lines[at];
            let row = cells(&lines[at]);
            let ink = if note { theme::SECONDARY } else { theme::INK };
            let float = if steps[i].driving() { theme::LATE_TEXT } else { theme::INK };
            let tinted = [(row[0].as_str(), ink), (row[1].as_str(), ink), (row[2].as_str(), ink), (row[3].as_str(), float)];
            if kit::list_row_tinted(ui, &cols, picked == Some(i) && !note, None, &tinted).clicked() {
                clicked = Some(i);
            }
        });
    });
    clicked
}

/// A note with its date as the reader's dates are written.
fn dated(note: &str) -> String {
    let Some(at) = note.find("since ") else { return note.to_owned() };
    let from = at + "since ".len();
    match note.get(from..from + 16) {
        Some(date) if date.as_bytes()[4] == b'-' => format!("{}{}{}", &note[..from], crate::rate_display::date(date), &note[from + 16..]),
        _ => note.to_owned(),
    }
}

impl App {
    pub(crate) fn open_driving_path(&mut self) {
        let page = DrivingPath::new(self);
        self.open_dialog(crate::dialogs::Dialog::DrivingPath(Box::new(page)));
    }
}
