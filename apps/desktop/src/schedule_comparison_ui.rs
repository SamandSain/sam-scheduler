//! Tools > Schedule Comparison... (INTERFACE-023): The standard Schedule Comparison layout options in one
//! window. Project tab: Projects or Project Baselines, an Original and a Revised schedule. General
//! tab: Group report by activity, Send Report To (HTML, CSV or ASCII text with File delimiter and
//! Text qualifier) and Output File. Advanced tab: the Project Information and Activity Information
//! data types. Run writes the report file and shows the counts. Read-only. In a shared project the
//! choices are the open project and its baselines (other shared projects: `lan schedule-comparison`).
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::app::App;
use eframe::egui;
use sam_commands::schedule_comparison::{
    ACTIVITY_FIELDS, Delimiter, Output, PROJECT_FIELDS, Qualifier, Request, SideRef,
};
use sam_commands::Session;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Project,
    General,
    Advanced,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Html,
    Csv,
    Ascii,
}

#[derive(Debug)]
pub(crate) struct ScheduleComparison {
    tab: Tab,
    baselines: bool,
    original: (String, String),
    revised: (String, String),
    group_by_activity: bool,
    kind: Kind,
    delimiter: Delimiter,
    qualifier: Qualifier,
    path: String,
    project_fields: BTreeSet<&'static str>,
    activity_fields: BTreeSet<&'static str>,
    result: Option<Result<String, String>>,
    /// The last drawn comparison's chart rows.
    bars: Vec<sam_commands::schedule_comparison::Bar>,
}

impl ScheduleComparison {
    pub(crate) fn new(app: &App) -> Self {
        let open = app.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default();
        // The revised side starts on a different project when the workspace has one, so the first view compares two schedules.
        let revised_start = Self::projects(app).into_iter().map(|(id, _)| id).find(|id| *id != open).unwrap_or_else(|| open.clone());
        let folder = app.workspace_path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        Self {
            tab: Tab::Project,
            baselines: false,
            original: (open.clone(), String::new()),
            revised: (revised_start, String::new()),
            group_by_activity: true,
            kind: Kind::Html,
            delimiter: Delimiter::Tab,
            qualifier: Qualifier::DoubleQuote,
            path: if folder.is_empty() { "schedule-comparison.html".into() } else { format!("{folder}\\schedule-comparison.html") },
            project_fields: PROJECT_FIELDS.iter().copied().collect(),
            activity_fields: ACTIVITY_FIELDS.iter().copied().collect(),
            result: None,
            bars: Vec::new(),
        }
    }

    /// Projects the user may pick: every workspace project standalone, the open project when shared.
    fn projects(app: &App) -> Vec<(String, String)> {
        // The browser try-out holds its projects in memory: the open ones, and their baselines.
        if app.lan.active() || crate::app::in_tryout() {
            return app.session.iter().chain(app.open_projects.other.values()).map(|s| (s.document().input.project.id.clone(), s.document().name.clone())).collect();
        }
        app.store.as_ref().and_then(|s| s.list().ok()).unwrap_or_default().into_iter().map(|p| (p.id, p.name)).collect()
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
            return Err("In a shared project, compare the open project and its baselines; use lan schedule-comparison for other shared projects.".into());
        }
        let store = app.store.as_ref().ok_or("No workspace is open")?;
        let s = Session::open(store, id).map_err(|e| e.to_string())?;
        Ok(f(&s))
    }

    fn pick(ui: &mut egui::Ui, app: &App, label: &str, baselines: bool, choice: &mut (String, String)) {
        crate::theme::strong(ui, label);
        let projects = Self::projects(app);
        egui::ComboBox::from_id_salt((label, "project"))
.width(320.)
.selected_text(match projects.iter().find(|(id, _)| *id == choice.0) {
                _ if choice.0.is_empty() => "Choose a project".to_string(),
                Some((id, name)) if !name.is_empty() => format!("{id}  {name}"),
                _ => choice.0.clone(),
            })
.show_ui(ui, |ui| {
                for (id, name) in &projects {
                    if ui.selectable_label(choice.0 == *id, format!("{id}  {name}")).clicked() {
                        choice.0 = id.clone();
                        choice.1.clear();
                    }
                }
            }).response.accessible_name(format!("{label}"));
        if baselines && !choice.0.is_empty() {
            match Self::with_session(app, &choice.0, |s| s.list_baselines()) {
                Ok(list) => {
                    if list.is_empty() {
                        ui.label("This project has no baselines.");
                    }
                    egui::ComboBox::from_id_salt((label, "baseline"))
.width(320.)
.selected_text(
                            list.iter().find(|b| b.id == choice.1).map(|b| b.name.clone()).unwrap_or_else(|| "Choose a baseline".into()),
)
.show_ui(ui, |ui| {
                            for b in &list {
                                if ui.selectable_label(choice.1 == b.id, &b.name).clicked() {
                                    choice.1 = b.id.clone();
                                }
                            }
                        }).response.accessible_name(format!("{label} baseline"));
                }
                Err(e) => {
                    ui.colored_label(crate::theme::CRITICAL, e);
                }
            }
        }
    }

    fn side(&self, which: &(String, String)) -> SideRef {
        if self.baselines && !which.1.is_empty() {
            SideRef::Baseline { project_id: which.0.clone(), baseline_id: which.1.clone() }
        } else {
            SideRef::Project { project_id: which.0.clone() }
        }
    }

    fn run(&mut self, app: &App) -> Result<String, String> {
        if self.original.0.is_empty() || self.revised.0.is_empty() {
            return Err("Choose an original and a revised schedule on the Project tab".into());
        }
        if self.path.trim().is_empty() {
            return Err("Enter the output file on the General tab".into());
        }
        let request = Request {
            original: self.side(&self.original),
            revised: self.side(&self.revised),
            group_by_activity: self.group_by_activity,
            project_fields: PROJECT_FIELDS.iter().filter(|f| self.project_fields.contains(*f)).map(|f| f.to_string()).collect(),
            activity_fields: ACTIVITY_FIELDS.iter().filter(|f| self.activity_fields.contains(*f)).map(|f| f.to_string()).collect(),
            output: match self.kind {
                Kind::Html => Output::Html,
                Kind::Csv => Output::Csv,
                Kind::Ascii => Output::Ascii { delimiter: self.delimiter, qualifier: self.qualifier },
            },
        };
        let (report, bytes) = Self::with_session(app, &self.original.0, |o| {
            Self::with_session(app, &self.revised.0, |r| sam_commands::schedule_comparison::run(o, r, &request).map_err(|e| e.to_string()))
        })???;
        let path = std::path::PathBuf::from(self.path.trim());
        crate::files::write_io(&path, &bytes).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        self.bars = report.bars.clone();
        let s = &report.summary;
        let mut text = format!(
            "Written {}: {} added, {} deleted, {} changed, {} unchanged activities; {} project data type(s) changed.",
            path.display(),
            s.added,
            s.deleted,
            s.changed,
            s.unchanged,
            report.project_changes.len()
);
        for n in &report.not_compared {
            text.push_str(&format!("\nNot compared: {n}"));
        }
        Ok(text)
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Schedule Comparison");
        ui.horizontal(|ui| {
            if crate::theme::tab(ui, self.tab == Tab::Project, "Project").clicked() { self.tab = Tab::Project; }
            if crate::theme::tab(ui, self.tab == Tab::General, "General").clicked() { self.tab = Tab::General; }
            if crate::theme::tab(ui, self.tab == Tab::Advanced, "Advanced").clicked() { self.tab = Tab::Advanced; }
        });
        crate::kit::tab_body(ui, |ui| match self.tab {
            Tab::Project => {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.baselines, false, "Projects");
                    ui.radio_value(&mut self.baselines, true, "Project Baselines");
                });
                ui.label(if self.baselines {
                    "Each side is a project or one of its baselines; leave the baseline empty to use the project itself."
                } else {
                    "Compare two projects."
                });
                let baselines = self.baselines;
                Self::pick(ui, app, "Original project", baselines, &mut self.original);
                ui.add_space(crate::layout::SP_SM);
                Self::pick(ui, app, "Revised project", baselines, &mut self.revised);
            }
            Tab::General => {
                crate::theme::strong(ui, "Grouping");
                ui.checkbox(&mut self.group_by_activity, "Group report by activity").on_hover_text("When cleared, the report is grouped by data type");
                ui.add_space(crate::layout::SP_SM);
                crate::theme::strong(ui, "Send Report To");
                let before = self.kind;
                ui.radio_value(&mut self.kind, Kind::Html, "HTML file");
                ui.radio_value(&mut self.kind, Kind::Csv, "CSV file");
                ui.radio_value(&mut self.kind, Kind::Ascii, "ASCII text file");
                if self.kind == Kind::Ascii {
                    ui.horizontal(|ui| {
                        ui.label("File delimiter");
                        egui::ComboBox::from_id_salt("sc-delim").selected_text(self.delimiter.label()).show_ui(ui, |ui| {
                            for d in [Delimiter::Tab, Delimiter::Comma, Delimiter::Semicolon, Delimiter::Space, Delimiter::Pipe] {
                                ui.selectable_value(&mut self.delimiter, d, d.label());
                            }
                        }).response.accessible_name("File delimiter");
                        ui.label("Text qualifier");
                        egui::ComboBox::from_id_salt("sc-qual").selected_text(self.qualifier.label()).show_ui(ui, |ui| {
                            for q in [Qualifier::DoubleQuote, Qualifier::SingleQuote, Qualifier::None] {
                                ui.selectable_value(&mut self.qualifier, q, q.label());
                            }
                        }).response.accessible_name("Text qualifier");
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
                ui.add_space(crate::layout::SP_SM);
                crate::theme::strong(ui, "Output File");
                crate::file_picker::path_box(ui, &mut self.path, crate::file_picker::Kind::Save, "Output File", 300.);
            }
            Tab::Advanced => {
                ui.columns(2, |cols| {
                    cols[0].strong("Project Information");
                    for f in PROJECT_FIELDS {
                        let mut on = self.project_fields.contains(f);
                        if cols[0].checkbox(&mut on, *f).changed() {
                            if on { self.project_fields.insert(f); } else { self.project_fields.remove(f); }
                        }
                    }
                    cols[1].strong("Activity Information");
                    egui::ScrollArea::vertical().max_height(320.).show(&mut cols[1], |ui| {
                        for f in ACTIVITY_FIELDS {
                            let mut on = self.activity_fields.contains(f);
                            if ui.checkbox(&mut on, *f).changed() {
                                if on { self.activity_fields.insert(f); } else { self.activity_fields.remove(f); }
                            }
                        }
                    });
                });
            }
        });
        crate::kit::rule(ui);
        if let Some(r) = &self.result {
            match r {
                Ok(t) => {
                    ui.label(t);
                }
                Err(e) => {
                    ui.colored_label(crate::theme::CRITICAL, e);
                }
            }
        }
        if !self.bars.is_empty() {
            crate::theme::strong(ui, "Comparison chart (grey original, blue revised)");
            draw_chart(ui, &self.bars);
        }
        let mut close = false;
        ui.horizontal(|ui| {
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Save & Draw"), crate::kit::cmd("Save & Draw")).on_hover_text("Write the comparison report to the output file").clicked() {
                self.result = Some(self.run(app));
            }
            if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
                close = true;
            }
        });
        (close, None)
    }
}

/// The comparison drawn as bars: per listed activity, its original (grey) and revised (blue) span on one axis.
fn draw_chart(ui: &mut egui::Ui, bars: &[sam_commands::schedule_comparison::Bar]) {
    let at = |t: &str| chrono::NaiveDateTime::parse_from_str(t.get(..16).unwrap_or(t), "%Y-%m-%d %H:%M").ok().map(|d| d.and_utc().timestamp());
    let spans: Vec<(i64, i64)> = bars.iter().flat_map(|b| [b.original.as_ref(), b.revised.as_ref()]).flatten().filter_map(|(s, f)| Some((at(s)?, at(f)?))).collect();
    let (Some(lo), Some(hi)) = (spans.iter().map(|s| s.0).min(), spans.iter().map(|s| s.1).max()) else {
        ui.label("No listed activity has dates on both sides to draw.");
        return;
    };
    egui::ScrollArea::vertical().id_salt("sc-chart").max_height(220.).show(ui, |ui| {
        let rows = bars.len().min(300);
        let (area, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(420.), rows as f32 * 24. + 4.), egui::Sense::hover());
        let painter = ui.painter_at(area);
        let label = 170.;
        let width = (area.width() - label - 8.).max(100.);
        let x = |t: i64| area.left() + label + (t - lo) as f32 / ((hi - lo).max(1) as f32) * width;
        for (i, b) in bars.iter().take(rows).enumerate() {
            let y = area.top() + i as f32 * 24.;
            painter.text(egui::pos2(area.left(), y + 4.), egui::Align2::LEFT_TOP, format!("{} {}", b.activity_id, b.activity_name.chars().take(18).collect::<String>()), crate::theme::font(crate::theme::CHART), ui.visuals().text_color());
            for (k, (span, colour)) in [(b.original.as_ref(), crate::theme::NOT_STARTED), (b.revised.as_ref(), crate::theme::BLUE)].into_iter().enumerate() {
                if let Some((s, f)) = span.and_then(|(s, f)| Some((at(s)?, at(f)?))) {
                    let r = egui::Rect::from_min_max(egui::pos2(x(s), y + 2. + k as f32 * 10.), egui::pos2(x(f).max(x(s) + 2.), y + 10. + k as f32 * 10.));
                    painter.rect_filled(r, 1., colour);
                }
            }
        }
    });
}
