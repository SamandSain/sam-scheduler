//! Tools > Schedule Comparison...: the revised and the
//! original schedule, each a project, a submission recorded by the Submission Pack or a baseline, with a quick choice for the usual pairs,
//! and what to compare in six groups (Fields... lists every data type). Compare opens the results: how far the project finish moved, the
//! dated chart, the milestones and every change. Save Report... writes them as HTML, CSV or ASCII text. Read-only. In a shared project the
//! choices are the open project, its submissions and its baselines (other shared projects: `lan schedule-comparison`).
use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::app::App;
use crate::kit::{self, Btn, Col};
use eframe::egui;
use sam_commands::schedule_comparison::{
    ACTIVITY_FIELDS, Delimiter, GROUPS, Output, PROJECT_FIELDS, Qualifier, Request, SideRef,
};
use sam_commands::Session;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Setup,
    Fields,
    Results,
}
/// What the results list under the project finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Chart,
    Milestones,
    Changes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Html,
    Csv,
    Ascii,
}

/// One schedule to choose, as the lists show it.
#[derive(Clone, Debug)]
struct Choice {
    side: SideRef,
    name: String,
    data_date: String,
    kind: &'static str,
}

#[derive(Debug)]
pub(crate) struct ScheduleComparison {
    page: Page,
    choices: Vec<Choice>,
    original: Option<SideRef>,
    revised: Option<SideRef>,
    group_by_activity: bool,
    kind: Kind,
    delimiter: Delimiter,
    qualifier: Qualifier,
    path: String,
    /// Save Report... was pressed: its choices show under the results.
    saving: bool,
    project_fields: BTreeSet<&'static str>,
    activity_fields: BTreeSet<&'static str>,
    message: Option<Result<String, String>>,
    /// The last comparison, and the file it was written to.
    report: Option<Drawn>,
    view: View,
}

/// A comparison that was run: its report, the report's change rows as the file lists them, and the file when it was saved.
#[derive(Debug)]
struct Drawn {
    report: sam_commands::schedule_comparison::Report,
    heads: Vec<&'static str>,
    rows: Vec<[String; 6]>,
    path: Option<std::path::PathBuf>,
}

impl ScheduleComparison {
    pub(crate) fn new(app: &App) -> Self {
        let folder = app.workspace_path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let mut page = Self {
            page: Page::Setup,
            choices: Self::choices(app),
            original: None,
            revised: None,
            group_by_activity: true,
            kind: Kind::Html,
            delimiter: Delimiter::Tab,
            qualifier: Qualifier::DoubleQuote,
            path: if folder.is_empty() { "schedule-comparison.html".into() } else { format!("{folder}\\schedule-comparison.html") },
            saving: false,
            project_fields: PROJECT_FIELDS.iter().copied().collect(),
            activity_fields: ACTIVITY_FIELDS.iter().copied().collect(),
            message: None,
            report: None,
            view: View::Chart,
        };
        // As drawn: everything but resources and costs, which few comparisons are about.
        if let Some((_, project, activity)) = GROUPS.last() {
            page.project_fields.retain(|f| !project.contains(f));
            page.activity_fields.retain(|f| !activity.contains(f));
        }
        // The first quick choice, else the open project against the next schedule there is.
        if let Some((_, revised, original)) = page.quick().into_iter().next() {
            (page.revised, page.original) = (Some(revised), Some(original));
        } else {
            page.revised = page.choices.first().map(|c| c.side.clone());
            page.original = page.choices.get(1).map(|c| c.side.clone());
        }
        page
    }

    /// The open project, its submissions (newest first) and its baselines, then the workspace's other projects.
    fn choices(app: &App) -> Vec<Choice> {
        let mut out = vec![];
        let Some(session) = &app.session else { return out };
        let doc = session.document();
        let id = doc.input.project.id.clone();
        out.push(Choice { side: SideRef::Project { project_id: id.clone() }, name: format!("{id}, this update (open)"), data_date: doc.input.project.data_date.clone(), kind: "Project" });
        if let Ok(records) = app.record_store() {
            for r in sam_commands::submission_pack::record::list_in(&records, &id).unwrap_or_default() {
                out.push(Choice { side: SideRef::Submission { project_id: id.clone(), name: r.name.clone() }, name: r.name, data_date: r.data_date, kind: "Recorded submission" });
            }
        }
        for b in session.list_baselines() {
            out.push(Choice { side: SideRef::Baseline { project_id: id.clone(), baseline_id: b.id }, name: b.name, data_date: b.data_date.unwrap_or_default(), kind: "Baseline" });
        }
        // The browser try-out holds its projects in memory: the open ones. A shared project compares with itself only.
        let others: Vec<(String, String)> = if app.lan.active() {
            vec![]
        } else if crate::app::in_tryout() {
            app.open_projects.other.values().map(|s| (s.document().input.project.id.clone(), s.document().name.clone())).collect()
        } else {
            app.store.as_ref().and_then(|s| s.list().ok()).unwrap_or_default().into_iter().map(|p| (p.id, p.name)).collect()
        };
        for (other, name) in others.into_iter().filter(|(other, _)| *other != id) {
            let name = if name.is_empty() { other.clone() } else { format!("{other} {name}") };
            out.push(Choice { side: SideRef::Project { project_id: other }, name, data_date: String::new(), kind: "Project" });
        }
        out
    }

    /// The usual pairs this project has: (caption, revised, original).
    fn quick(&self) -> Vec<(String, SideRef, SideRef)> {
        let mut out = vec![];
        let Some(open) = self.choices.first() else { return out };
        let submissions: Vec<&Choice> = self.choices.iter().filter(|c| c.kind == "Recorded submission").collect();
        if let Some(last) = submissions.first() {
            out.push((format!("This update against the last submission ({})", last.name), open.side.clone(), last.side.clone()));
        }
        if let [last, before, ..] = submissions.as_slice() {
            out.push((format!("The last submission ({}) against the one before ({})", last.name, before.name), last.side.clone(), before.side.clone()));
        }
        for b in self.choices.iter().filter(|c| c.kind == "Baseline").take(3) {
            out.push((format!("This update against the baseline {}", b.name), open.side.clone(), b.side.clone()));
        }
        out
    }

    /// Run `f` on a project's session: the open one, or read from the workspace.
    fn with_session<T>(app: &App, id: &str, f: impl FnOnce(&Session) -> T) -> Result<T, String> {
        if let Some(s) = app.session.as_ref().filter(|s| s.document().input.project.id == id) {
            return Ok(f(s));
        }
        if crate::app::in_tryout() {
            return app.open_projects.other.get(id).map(f).ok_or_else(|| "Open that project first, or compare the open project with its baselines.".to_owned());
        }
        if app.lan.active() {
            return Err("In a shared project, compare the open project, its submissions and its baselines; use lan schedule-comparison for other shared projects.".into());
        }
        let store = app.store.as_ref().ok_or("No workspace is open")?;
        let s = Session::open(store, id).map_err(|e| e.to_string())?;
        Ok(f(&s))
    }

    fn request(&self) -> Result<Request, String> {
        let (Some(original), Some(revised)) = (&self.original, &self.revised) else { return Err("Choose a revised and an original schedule.".into()) };
        Ok(Request {
            original: original.clone(),
            revised: revised.clone(),
            group_by_activity: self.group_by_activity,
            project_fields: PROJECT_FIELDS.iter().filter(|f| self.project_fields.contains(*f)).map(|f| f.to_string()).collect(),
            activity_fields: ACTIVITY_FIELDS.iter().filter(|f| self.activity_fields.contains(*f)).map(|f| f.to_string()).collect(),
            output: match self.kind {
                Kind::Html => Output::Html,
                Kind::Csv => Output::Csv,
                Kind::Ascii => Output::Ascii { delimiter: self.delimiter, qualifier: self.qualifier },
            },
        })
    }

    fn run(&mut self, app: &App) -> Result<String, String> {
        let request = self.request()?;
        let records = app.record_store().ok();
        let report = Self::with_session(app, request.original.project_id(), |o| {
            Self::with_session(app, request.revised.project_id(), |r| sam_commands::schedule_comparison::report(o, r, &request, records.as_ref()).map_err(|e| e.to_string()))
        })???;
        let s = &report.summary;
        let mut text = format!(
            "{} added, {} deleted, {} changed, {} unchanged activities; {} project data type(s) changed.",
            s.added, s.deleted, s.changed, s.unchanged, report.project_changes.len()
);
        for n in &report.not_compared {
            text.push_str(&format!("\nNot compared: {n}"));
        }
        let (heads, rows) = sam_commands::schedule_comparison::table(&report);
        // The dates as the user's preference writes them, as everywhere else on screen.
        let rows = rows.into_iter().map(|r| r.map(|c| crate::rate_display::date(&c))).collect();
        self.report = Some(Drawn { report, heads, rows, path: None });
        self.page = Page::Results;
        self.saving = false;
        Ok(text)
    }

    /// Writes the comparison on screen, in the chosen form.
    fn save(&mut self) -> Result<String, String> {
        if self.path.trim().is_empty() {
            return Err("Name the file to write.".into());
        }
        let mut request = self.request()?;
        let drawn = self.report.as_mut().ok_or("Compare two schedules first.")?;
        // The report is grouped as chosen now; what it compares is what is on screen.
        drawn.report.group_by_activity = self.group_by_activity;
        request.group_by_activity = self.group_by_activity;
        let bytes = sam_commands::schedule_comparison::render(&drawn.report, &request.output)?;
        let path = std::path::PathBuf::from(self.path.trim());
        crate::files::write_io(&path, &bytes).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        let text = format!("Wrote {}.", path.display());
        drawn.path = Some(path);
        self.saving = false;
        Ok(text)
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, match self.page {
            Page::Setup => "Schedule Comparison",
            Page::Fields => "Schedule Comparison: Fields",
            Page::Results => "Schedule Comparison: Results",
        });
        let mut close = false;
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, size(ui).x + 2.);
                match self.page {
                    Page::Setup => self.setup(ui),
                    Page::Fields => self.fields(ui),
                    Page::Results => {
                        if let Some(drawn) = &self.report {
                            results(ui, drawn, &mut self.view);
                        }
                        if self.saving {
                            ui.add_space(crate::layout::SP_SM);
                            self.output(ui);
                        }
                    }
                }
                if let Some(r) = &self.message {
                    ui.add_space(crate::layout::SP_SM);
                    match r {
                        Ok(t) => { ui.label(told(t)); }
                        Err(e) => { ui.colored_label(crate::theme::CRITICAL, told(e)); }
                    }
                }
            });
            kit::command_column(ui, |col| {
                match self.page {
                    Page::Setup => {
                        if col.button(Btn::new("&Compare").default().enabled(self.original.is_some() && self.revised.is_some()).why("Choose a revised and an original schedule.")) {
                            self.message = Some(self.run(app));
                        }
                        if self.report.is_some() && col.button(Btn::new("&Results").hint("The last comparison")) {
                            self.page = Page::Results;
                        }
                        if col.button(Btn::new("&Fields...").hint("Choose every data type one by one")) {
                            self.page = Page::Fields;
                            self.message = None;
                        }
                    }
                    Page::Fields => {
                        if col.button(Btn::new("&Back").default()) {
                            self.page = Page::Setup;
                        }
                    }
                    Page::Results => {
                        if self.saving {
                            if col.button(Btn::new("&Save").default()) {
                                self.message = Some(self.save());
                            }
                        } else if col.button(Btn::new("&Save Report...").default().hint("Write the comparison as HTML, CSV or text")) {
                            self.saving = true;
                            self.message = None;
                        }
                        // The HTML report opens in the browser, which prints it.
                        if let Some(path) = self.report.as_ref().and_then(|d| d.path.as_ref()).filter(|p| p.extension().is_some_and(|e| e == "html"))
                            && !crate::app::in_tryout()
                            && col.button(Btn::new("&Open Report").hint("Open the report in the browser, to read or print"))
                        {
                            let shown = path.display().to_string().replace('\\', "/");
                            col.ui().ctx().open_url(egui::OpenUrl::new_tab(format!("file:///{shown}")));
                        }
                        if col.button(Btn::new("&Back").hint("Choose other schedules")) {
                            self.page = Page::Setup;
                            self.message = None;
                        }
                    }
                }
                col.gap();
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                crate::dialog_help::column_help(col, "dlg-schedule-comparison");
            });
        });
        (close, None)
    }

    fn setup(&mut self, ui: &mut egui::Ui) {
        ui.label(tr("Compare two versions of a schedule: what was added, deleted and changed, and how the finish moved."));
        let quick = self.quick();
        if !quick.is_empty() {
            ui.add_space(crate::layout::SP_XS);
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Quick choice"));
                let at = quick.iter().position(|(_, r, o)| self.revised.as_ref() == Some(r) && self.original.as_ref() == Some(o));
                egui::ComboBox::from_id_salt("sc-quick").width(crate::kit::within(ui, 440.)).selected_text(at.map_or("Chosen below", |i| quick[i].0.as_str())).show_ui(ui, |ui| {
                    for (i, (name, revised, original)) in quick.iter().enumerate() {
                        if ui.selectable_label(at == Some(i), word(name)).clicked() {
                            (self.revised, self.original) = (Some(revised.clone()), Some(original.clone()));
                        }
                    }
                }).response.labelled_by(caption.id);
            });
        }
        for (salt, caption, chosen) in [("sc-revised", "Revised (the newer one)", &mut self.revised), ("sc-original", "Original (compared against)", &mut self.original)] {
            ui.add_space(crate::layout::SP_SM);
            crate::theme::strong(ui, told(caption));
            if let Some(side) = sides(ui, salt, &self.choices, chosen.as_ref()) {
                *chosen = Some(side);
            }
        }
        if self.choices.len() < 2 {
            ui.label(tr("This is the only schedule here. Record a submission (Tools > Submission Pack), capture a baseline, or import the other schedule to compare with it."));
        }
        ui.add_space(crate::layout::SP_SM);
        kit::option_group(ui, "What to compare", |ui| {
            for (name, project, activity) in GROUPS {
                let held = project.iter().filter(|f| self.project_fields.contains(*f)).count() + activity.iter().filter(|f| self.activity_fields.contains(*f)).count();
                let all = project.len() + activity.len();
                let mut on = held == all;
                let shown = if held > 0 && held < all { format!("{name} ({held} of {all})") } else { (*name).to_owned() };
                if ui.checkbox(&mut on, word(shown)).changed() {
                    for f in *project {
                        if on { self.project_fields.insert(f); } else { self.project_fields.remove(f); }
                    }
                    for f in *activity {
                        if on { self.activity_fields.insert(f); } else { self.activity_fields.remove(f); }
                    }
                }
            }
            ui.label(egui::RichText::new(tr("Activities match by Activity ID. Unchanged activities are counted, not listed.")).color(crate::theme::SECONDARY));
        });
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        ui.columns(2, |cols| {
            crate::theme::strong(&mut cols[0], tr("Project Information"));
            for f in PROJECT_FIELDS {
                let mut on = self.project_fields.contains(f);
                if cols[0].checkbox(&mut on, word(*f)).changed() {
                    if on { self.project_fields.insert(f); } else { self.project_fields.remove(f); }
                }
            }
            crate::theme::strong(&mut cols[1], tr("Activity Information"));
            egui::ScrollArea::vertical().max_height(320.).show(&mut cols[1], |ui| {
                for f in ACTIVITY_FIELDS {
                    let mut on = self.activity_fields.contains(f);
                    if ui.checkbox(&mut on, word(*f)).changed() {
                        if on { self.activity_fields.insert(f); } else { self.activity_fields.remove(f); }
                    }
                }
            });
        });
    }

    /// Save Report...: the form, the grouping and the file.
    fn output(&mut self, ui: &mut egui::Ui) {
        kit::option_group(ui, "Save Report", |ui| {
            let before = self.kind;
            crate::kit::row(ui, |ui| {
                ui.radio_value(&mut self.kind, Kind::Html, tr("HTML page, to read, print or send"));
                ui.radio_value(&mut self.kind, Kind::Csv, tr("CSV file"));
                ui.radio_value(&mut self.kind, Kind::Ascii, tr("ASCII text file"));
            });
            if self.kind == Kind::Ascii {
                crate::kit::row(ui, |ui| {
                    ui.label(tr("File delimiter"));
                    egui::ComboBox::from_id_salt("sc-delim").selected_text(told(self.delimiter.label())).show_ui(ui, |ui| {
                        for d in [Delimiter::Tab, Delimiter::Comma, Delimiter::Semicolon, Delimiter::Space, Delimiter::Pipe] {
                            ui.selectable_value(&mut self.delimiter, d, told(d.label()));
                        }
                    }).response.accessible_name(tr("File delimiter"));
                    ui.label(tr("Text qualifier"));
                    egui::ComboBox::from_id_salt("sc-qual").selected_text(told(self.qualifier.label())).show_ui(ui, |ui| {
                        for q in [Qualifier::DoubleQuote, Qualifier::SingleQuote, Qualifier::None] {
                            ui.selectable_value(&mut self.qualifier, q, told(q.label()));
                        }
                    }).response.accessible_name(tr("Text qualifier"));
                });
            }
            if self.kind != before {
                let ext = match self.kind {
                    Kind::Html => "html",
                    Kind::Csv => "csv",
                    Kind::Ascii => "txt",
                };
                if let Some(dot) = self.path.rfind('.') {
                    self.path.truncate(dot + 1);
                    self.path.push_str(ext);
                }
            }
            ui.checkbox(&mut self.group_by_activity, tr("Group report by activity")).on_hover_text(tr("When cleared, the report is grouped by data type"));
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Output File"));
                crate::file_picker::path_box(ui, &mut self.path, crate::file_picker::Kind::Save, "Output File", 300.).labelled_by(caption.id);
            });
        });
    }
}

/// The schedules to choose from, the chosen one marked. Returns the one clicked.
fn sides(ui: &mut egui::Ui, salt: &str, choices: &[Choice], chosen: Option<&SideRef>) -> Option<SideRef> {
    let size = size(ui);
    let rows: Vec<[String; 4]> = choices.iter().map(|c| [
        if chosen == Some(&c.side) { "\u{25CF}" } else { "\u{25CB}" }.to_owned(),
        c.name.clone(),
        crate::rate_display::date(&c.data_date),
        c.kind.to_owned(),
    ]).collect();
    let mut cols: Vec<Col> = ["", "Schedule", "Data date", "Kind"].iter().enumerate().map(|(i, h)| Col::fit(ui, h, rows.iter().take(200).map(|r| if i == 1 { "" } else { r[i].as_str() }))).collect();
    kit::fit_columns(ui, &mut cols, size.x, 1);
    let mut clicked = None;
    kit::list_panel(ui, salt, &cols, kit::ROW_H * (rows.len().clamp(2, 5) + 1) as f32 + 2., None, None, |ui| {
        kit::rows_in_view(ui, rows.len(), |ui, i| {
            let cells: Vec<&str> = rows[i].iter().map(String::as_str).collect();
            if kit::list_row(ui, &cols, chosen == Some(&choices[i].side), None, &cells).clicked() {
                clicked = Some(choices[i].side.clone());
            }
        });
    });
    clicked
}

/// The lists and the chart are this wide and tall on every page, so the window keeps its size; narrower in a window with less room.
fn size(ui: &egui::Ui) -> egui::Vec2 {
    egui::vec2(crate::kit::beside_commands(ui, 660.), 300.)
}

/// How far the project finish moved, then the chart, the milestones or every change.
fn results(ui: &mut egui::Ui, drawn: &Drawn, view: &mut View) {
    let size = size(ui);
    let report = &drawn.report;
    let date = crate::rate_display::date;
    // Every view as wide as the chart: at the window's text width the lists hid their last columns (Original, Revised, Movement).
    crate::kit::set_width(ui, size.x + 2.);
    let f = &report.finish;
    if f.original.is_empty() || f.revised.is_empty() {
        crate::theme::strong(ui, tr("Project finish: schedule both projects to compare their finish dates."));
    } else {
        crate::theme::strong(ui, trs(format!("Project finish: {} to {}. {}.", date(&f.original), date(&f.revised), f.words())));
    }
    ui.add_space(crate::layout::SP_XS);
    let moved = report.milestones.iter().filter(|m| m.moved()).count();
    crate::kit::row(ui, |ui| {
        for (this, caption) in [
            (View::Chart, "Chart".to_owned()),
            (View::Milestones, format!("Milestones ({moved} moved)")),
            (View::Changes, format!("Every change ({})", drawn.rows.len())),
        ] {
            if crate::theme::tab(ui, *view == this, &caption).clicked() {
                *view = this;
            }
        }
    });
    match view {
        View::Chart => {
            crate::theme::strong(ui, tr("Comparison chart (grey original, blue revised)"));
            draw_chart(ui, &report.bars);
        }
        View::Milestones => {
            let rows: Vec<[String; 5]> = report.milestones.iter().map(|m| [m.activity_id.clone(), m.activity_name.clone(), date(&m.original), date(&m.revised), m.words()]).collect();
            list(ui, "sc-milestones", &["Activity ID", "Milestone", "Original", "Revised", "Movement"], &rows, "Neither schedule has a milestone.", |i, c| match report.milestones[i].moved_days {
                Some(days) if c == 4 && days > 0 => crate::theme::LATE_TEXT,
                _ if c == 4 && !report.milestones[i].moved() => crate::theme::SECONDARY,
                _ => crate::theme::INK,
            });
        }
        View::Changes => list(ui, "sc-changes", &drawn.heads, &drawn.rows, "The two schedules are the same in every data type compared.", |_, _| crate::theme::INK),
    }
}

/// A list of the results: columns as wide as their contents up to a limit, the spare width given to the widest text, and only the
/// rows in view drawn (a comparison can list tens of thousands of changes).
fn list<const N: usize>(ui: &mut egui::Ui, salt: &str, heads: &[&str], rows: &[[String; N]], empty: &str, colour: impl Fn(usize, usize) -> egui::Color32) {
    let size = size(ui);
    use crate::kit::Col;
    const WIDEST: f32 = 200.;
    let mut cols: Vec<Col> = heads.iter().enumerate().map(|(i, h)| {
        let col = Col::fit(ui, h, rows.iter().take(200).map(|r| r[i].chars().take(60).collect::<String>()));
        Col { width: col.width.min(WIDEST), ..col }
    }).collect();
    kit::fit_columns(ui, &mut cols, size.x, if heads[1] == "Milestone" { 1 } else { 2 });
    egui::ScrollArea::horizontal().id_salt((salt, "across")).max_width(size.x + 2.).show(ui, |ui| {
        crate::kit::list_panel(ui, salt, &cols, size.y, None, rows.is_empty().then_some(empty), |ui| {
            crate::kit::rows_in_view(ui, rows.len(), |ui, i| {
                let cells: Vec<(&str, egui::Color32)> = rows[i].iter().enumerate().map(|(c, text)| (text.as_str(), colour(i, c))).collect();
                let _ = crate::kit::list_row_tinted(ui, &cols, false, None, &cells);
            });
        });
    });
}

/// The comparison drawn as bars: per listed activity, its original (grey) and revised (blue) span on one axis, the dates along the
/// top with a line down the chart, and both spans in dates on hover.
fn draw_chart(ui: &mut egui::Ui, bars: &[sam_commands::schedule_comparison::Bar]) {
    let size = size(ui);
    let at = |t: &str| chrono::NaiveDateTime::parse_from_str(t.get(..16).unwrap_or(t), "%Y-%m-%d %H:%M").ok().map(|d| d.and_utc().timestamp());
    let spans: Vec<(i64, i64)> = bars.iter().flat_map(|b| [b.original.as_ref(), b.revised.as_ref()]).flatten().filter_map(|(s, f)| Some((at(s)?, at(f)?))).collect();
    let (Some(lo), Some(hi)) = (spans.iter().map(|s| s.0).min(), spans.iter().map(|s| s.1).max()) else {
        ui.allocate_ui(size, |ui| {
            crate::kit::set_min_size(ui, egui::vec2(size.x, size.y - crate::kit::ROW_H));
            ui.label(tr("No listed activity has dates to draw."));
        });
        return;
    };
    const ROW: f32 = 24.;
    const LABEL: f32 = 200.;
    let font = crate::theme::font(crate::theme::CHART);
    let day = |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|d| d.date_naive()).unwrap_or_default();
    let start_of = |d: chrono::NaiveDate| d.and_time(chrono::NaiveTime::MIN).and_utc().timestamp();
    egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).fill(crate::theme::CANVAS).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        let bar = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin + ui.spacing().scroll.bar_outer_margin;
        // The dates: as many as their own width leaves room for.
        let (head, _) = ui.allocate_exact_size(egui::vec2(size.x, crate::kit::ROW_H), egui::Sense::hover());
        let width = size.x - LABEL - bar - 30.;
        let x = |t: i64| head.left() + LABEL + (t - lo) as f32 / ((hi - lo).max(1) as f32) * width;
        let mark_width = ui.painter().layout_no_wrap("30 Sep 2026".into(), font.clone(), crate::theme::INK).size().x + crate::layout::SP_MD;
        let marks = sam_commands::schedule_comparison::axis_marks(day(lo), day(hi), (width / mark_width) as usize);
        ui.painter().rect_filled(head, 0., crate::theme::HEAD);
        for (date, name) in &marks {
            ui.painter().text(egui::pos2(x(start_of(*date).max(lo)), head.center().y), egui::Align2::CENTER_CENTER, name, font.clone(), crate::theme::INK);
        }
        egui::ScrollArea::vertical().id_salt("sc-chart").max_height(size.y - 2. * crate::kit::ROW_H).min_scrolled_height(size.y - 2. * crate::kit::ROW_H).auto_shrink([false, false]).show(ui, |ui| {
            let (area, response) = ui.allocate_exact_size(egui::vec2(size.x - bar, bars.len() as f32 * ROW + 4.), egui::Sense::hover());
            let painter = ui.painter_at(area.expand2(egui::vec2(bar, 0.)));
            let seen = ui.clip_rect();
            for (date, _) in &marks {
                painter.line_segment([egui::pos2(x(start_of(*date).max(lo)), seen.top()), egui::pos2(x(start_of(*date).max(lo)), seen.bottom())], egui::Stroke::new(1., crate::theme::GRID_LINE));
            }
            let first = ((seen.top() - area.top()) / ROW).floor().max(0.) as usize;
            for (i, b) in bars.iter().enumerate().skip(first).take((seen.height() / ROW).ceil() as usize + 1) {
                let y = area.top() + i as f32 * ROW;
                let cell = egui::Rect::from_min_size(egui::pos2(area.left(), y), egui::vec2(LABEL - crate::layout::SP_SM, ROW));
                crate::kit::paint_cell_text(&painter, cell, area.left() + crate::layout::SP_SM, cell.center().y, &format!("{} {}", b.activity_id, b.activity_name), font.clone(), crate::theme::INK);
                for (k, (span, colour)) in [(b.original.as_ref(), crate::theme::NOT_STARTED), (b.revised.as_ref(), crate::theme::BLUE)].into_iter().enumerate() {
                    if let Some((s, f)) = span.and_then(|(s, f)| Some((at(s)?, at(f)?))) {
                        let r = egui::Rect::from_min_max(egui::pos2(x(s), y + 2. + k as f32 * 10.), egui::pos2(x(f).max(x(s) + 2.), y + 10. + k as f32 * 10.));
                        painter.rect_filled(r, 1., colour);
                    }
                }
            }
            if let Some(b) = response.hover_pos().and_then(|p| bars.get(((p.y - area.top()) / ROW).max(0.) as usize)) {
                let words = |span: &Option<(String, String)>| span.as_ref().map_or("not in this schedule, or no dates".to_owned(), |(s, f)| format!("{} to {}", crate::rate_display::date(s), crate::rate_display::date(f)));
                response.on_hover_text(trs(format!("{} {}\nOriginal: {}\nRevised: {}", b.activity_id, b.activity_name, words(&b.original), words(&b.revised))));
            }
        });
    });
}
