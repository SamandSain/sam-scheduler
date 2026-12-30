//! One open project, read-only: its activity table and Gantt chart, drawn by the desktop's own code (`sam-ui-kit`).
//! The project is held in memory as the server saved it; nothing here changes it.
use crate::api::{NamedLayout, Opened};
use eframe::egui::{self, RichText};
use sam_commands::{ActivityReport, Session};
use sam_domain::layouts::ActivityLayout;
use sam_ui_kit::{gantt, kit, report_rows, theme};
use std::collections::BTreeSet;

/// One layout the person can choose.
struct Choice {
    /// What the list shows.
    caption: String,
    /// `None` is the project's current layout, as the project itself saved it.
    layout: Option<ActivityLayout>,
}

/// What the person asked for in this frame.
pub enum Action {
    /// Back to the list of projects.
    Close,
    /// Read the project from the server again.
    Reload,
}

pub struct Viewer {
    pub id: String,
    name: String,
    revision: i64,
    role: String,
    session: Session,
    /// The rows of the whole project, before any layout.
    source_rows: gantt::Rows,
    choices: Vec<Choice>,
    chosen: usize,
    report: Option<ActivityReport>,
    /// The rows the chosen layout shows.
    rows: gantt::Rows,
    /// Why the chosen layout could not be applied, in words.
    problem: Option<String>,
    selected: String,
    selected_set: BTreeSet<String>,
    selected_wbs: String,
    collapsed: BTreeSet<String>,
    zoom: f32,
}

impl Viewer {
    /// Builds the view of a project the server returned. The same checks as the desktop's shared open: the project
    /// must be the one asked for and a saved version.
    pub fn open(id: &str, opened: Opened, server_layouts: Vec<NamedLayout>, role: String) -> Result<Self, String> {
        if opened.revision < 1 || opened.state.document.input.project.id != id {
            return Err("The server returned a different project or version than expected.".into());
        }
        let name = opened.state.document.name.clone();
        let session = Session::from_server(opened.state, opened.revision)?;
        sam_ui_kit::rate_display::open_project(&session.document().input);
        let source_rows = gantt::from_state(session.state());
        let mut choices = vec![Choice { caption: "Project layout".into(), layout: None }];
        for (name, layout) in &session.state().activity_layouts.saved {
            choices.push(Choice { caption: name.clone(), layout: Some(layout.migrated()) });
        }
        for NamedLayout { name, layout } in server_layouts {
            choices.push(Choice { caption: format!("{name} (from the server)"), layout: Some(layout.migrated()) });
        }
        // The project's own active layout, when it names one, is what the first choice already shows.
        let mut viewer = Self {
            id: id.to_owned(),
            name,
            revision: opened.revision,
            role,
            session,
            source_rows,
            choices,
            chosen: 0,
            report: None,
            rows: gantt::Rows::default(),
            problem: None,
            selected: String::new(),
            selected_set: BTreeSet::new(),
            selected_wbs: String::new(),
            collapsed: BTreeSet::new(),
            zoom: 1.,
        };
        viewer.apply_layout();
        Ok(viewer)
    }

    /// Reads the chosen layout against the project and builds the rows it shows.
    fn apply_layout(&mut self) {
        let layout = self.choices[self.chosen].layout.as_ref();
        match self.session.activity_report_for_view(layout, "") {
            Ok(report) => {
                let mut rows = report_rows::rows_for_report(&self.source_rows, &report, &self.session);
                if report.layout.is_grouped() && !self.collapsed.is_empty() {
                    report_rows::collapse_bands(&mut rows, &self.collapsed);
                }
                self.rows = rows;
                self.report = Some(report);
                self.problem = None;
            }
            Err(error) => {
                self.rows = gantt::Rows::default();
                self.report = None;
                self.problem = Some(format!("This layout cannot be shown: {error}"));
            }
        }
    }

    /// The whole view: the bar above and the table with its chart under it.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add(kit::cmd("Projects")).clicked() {
                action = Some(Action::Close);
            }
            ui.label(RichText::new(format!("{} · {}", self.id, self.name)).font(theme::semibold(theme::BODY)).color(theme::BLUE));
            kit::rule(ui);
            ui.label(format!("{} · Saved version {}", self.role, self.revision));
            kit::rule(ui);
            ui.label(format!("Data Date {}", gantt::display_date_time(&self.source_rows.data_date, false)));
            kit::rule(ui);
            let before = self.chosen;
            let label = ui.label("Layout");
            egui::ComboBox::from_id_salt("sam-web-layout")
.selected_text(self.choices[self.chosen].caption.clone())
.show_ui(ui, |ui| {
                    for (index, choice) in self.choices.iter().enumerate() {
                        ui.selectable_value(&mut self.chosen, index, choice.caption.as_str());
                    }
                })
.response
.labelled_by(label.id);
            if self.chosen != before {
                self.apply_layout();
            }
            if ui.add(kit::cmd("Zoom out")).clicked() {
                self.zoom = (self.zoom / 1.25).max(0.25);
            }
            if ui.add(kit::cmd("Zoom in")).clicked() {
                self.zoom = (self.zoom * 1.25).min(6.);
            }
            if ui.add(kit::cmd("Reload")).on_hover_text("Read the project from the server again.").clicked() {
                action = Some(Action::Reload);
            }
        });
        ui.separator();
        if let Some(problem) = &self.problem {
            ui.colored_label(theme::CRITICAL, problem);
            return action;
        }
        let Some(report) = &self.report else { return action };
        if self.rows.items.is_empty() {
            ui.label(sam_ui_kit::report_rows::empty_message(report));
            return action;
        }
        let relationship_lines = report.layout.gantt.relationship_lines.unwrap_or(true);
        let selection = gantt::show_layout(
            ui,
            &self.rows,
            &self.selected,
            Some(&self.selected_set),
            Some(self.selected_wbs.as_str()),
            false,
            "",
            Some(report),
            true,
            false,
            self.zoom,
            relationship_lines,
            true,
            false,
            None,
            false,
            false,
            &self.collapsed,
            None,
            None,
);
        if let Some(selection) = selection {
            if selection.toggle_group {
                if !self.collapsed.remove(&selection.id) {
                    self.collapsed.insert(selection.id);
                }
                self.apply_layout();
            } else if selection.blank || selection.id.starts_with(gantt::GROUP_ROW_PREFIX) {
                // Nothing to select: empty room, or a heading that only folds.
            } else if selection.group {
                self.selected.clear();
                self.selected_set.clear();
                self.selected_wbs = selection.id;
            } else {
                self.selected_wbs.clear();
                self.selected = selection.id.clone();
                self.selected_set = std::iter::once(selection.id).collect();
            }
        }
        action
    }
}
