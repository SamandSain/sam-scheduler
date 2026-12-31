//!
//! - Select Projects: Available Projects (a search box over the workspace's projects under the EPS root), the select
//!   and unselect arrows, and Selected Projects. Nothing is selected as the window opens; Run Report waits for a
//!   project, as in the standard behaviour.
//! - Options: Scheduling Rule Checks, Links Between Records Checks and Duplicate ID Checks, all ticked.
//! - Report: Save Report To (ProjectCheckReport.Html in the user's Documents folder, with "..."), Group By Options,
//!   Overwrite Existing, Run Priority Checks Only and Report Errors Only, all ticked as expected.
//! - Run Report and Close.
//!
//! Run Report reads the selected projects through SAM's checker (`sam_commands::project_checker`, unchanged: the local
//! workspace, or the shared server's route), writes its HTML report to Save Report To (replacing an existing file only
//! with Overwrite Existing) and opens it with the program Windows uses for it, as the standard behaviour opens its report. The choices are
//! kept for the session.
use crate::lang::{told, tr, word};
use crate::{app::App, dialogs::Dialog, grid_role::GridRole};
use eframe::egui;
use sam_commands::project_checker::{self, Category, Options, Report, Request};
use std::{
    path::Path,
    sync::mpsc::{Receiver, TryRecvError},
};

/// The choices the standard behaviour keeps between runs; SAM keeps them for the session (egui memory).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choices {
    pub options: Options,
    pub overwrite: bool,
    pub output: String,
}

impl Default for Choices {
    /// The 25.12 release's window as it opens: every check category, Group By Options, Overwrite Existing, Run Priority Checks
    /// Only and Report Errors Only ticked, the report in Documents.
    fn default() -> Self {
        Self {
            options: Options { priority_only: true, errors_only: true, group_by_options: true, ..Options::default() },
            overwrite: true,
            output: crate::schedule_window::documents_file("ProjectCheckReport.Html"),
        }
    }
}

const CHOICES_KEY: &str = "sam-project-checker-choices";

#[derive(Debug, Default)]
pub struct Draft {
    /// The Available Projects search text.
    search: String,
    /// The workspace's projects (ID, name), read as the window opens.
    available: Option<Result<Vec<(String, String)>, String>>,
    /// Whether the EPS root of Available Projects is open.
    open: bool,
    /// The highlighted row of Available Projects and of Selected Projects.
    picked: Option<String>,
    picked_selected: Option<String>,
    /// Selected Projects, in the order chosen.
    selected: Vec<String>,
    choices: Option<Choices>,
    pending: Option<Receiver<Result<Report, String>>>,
}

/// The label of a check category's box.
fn category_box(category: Category) -> &'static str {
    match category {
        Category::BusinessRules => "Scheduling Rule Checks",
        Category::ForeignKey => "Links Between Records Checks",
        Category::UniqueKey => "Duplicate ID Checks",
    }
}

/// Available Projects that match the search text (ID or name, ignoring case) and are not selected yet.
pub(crate) fn shown_projects<'a>(all: &'a [(String, String)], search: &str, selected: &[String]) -> Vec<&'a (String, String)> {
    let needle = search.trim().to_lowercase();
    all.iter()
.filter(|(id, name)| !selected.contains(id) && (needle.is_empty() || id.to_lowercase().contains(&needle) || name.to_lowercase().contains(&needle)))
.collect()
}

/// Writes the report where Save Report To says: a new file, or an existing one replaced with Overwrite Existing.
pub(crate) fn write_report(choices: &Choices, report: &Report) -> Result<String, String> {
    let path = choices.output.trim();
    if path.is_empty() {
        return Err("Enter where to save the report.".into());
    }
    let path = Path::new(path);
    let html = project_checker::html(report);
    if choices.overwrite {
        crate::files::write_io(path, html.as_bytes()).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    } else {
        crate::files::write_new(path, html.as_bytes())
.map_err(|e| format!("{e} Tick Overwrite Existing to replace the report."))?;
    }
    Ok(path.display().to_string())
}

/// Opens the written report with the program Windows uses for it (the browser for HTML) as expected.
fn open_report(ctx: &egui::Context, path: &str) {
    if let Ok(absolute) = std::fs::canonicalize(path) {
        let shown = absolute.display().to_string();
        let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown).replace('\\', "/");
        ctx.open_url(egui::OpenUrl::new_tab(format!("file:///{shown}")));
    }
}

/// The sections' width (see `project_checker_body`).
const WIDTH: f32 = 620.;
/// The height of the two project lists: the window, with its Options and Report sections and its buttons, fits 960 by 640.
const LIST_H: f32 = 170.;

impl App {
    pub(crate) fn open_project_checker(&mut self) {
        self.open_dialog(Dialog::ProjectChecker(Box::new(Draft { open: true, ..Draft::default() })));
    }

    /// The projects Available Projects lists: the local workspace's, or the open shared project.
    fn checker_projects(&self) -> Result<Vec<(String, String)>, String> {
        if self.lan.active() {
            // A scoped view carries its own project; a full read is the open session (the checker runs on the server's copy).
            if let Some(project) = self.lan.project_view() {
                return Ok(vec![(project.project_view.id.clone(), project.project_view.name.clone())]);
            }
            let open = self.session.as_ref().ok_or("Open a company project before running Project Checker.")?;
            return Ok(vec![(open.document().input.project.id.clone(), open.document().name.clone())]);
        }
        // The browser try-out checks the projects it holds in memory.
        if crate::app::in_tryout() {
            return Ok(self.session.iter().chain(self.open_projects.other.values()).map(|s| (s.document().input.project.id.clone(), s.document().name.clone())).collect());
        }
        let store = self.store.as_ref().ok_or("Open a workspace before running Project Checker.")?;
        Ok(store.list()?.into_iter().map(|p| (p.id, p.name)).collect())
    }

    fn finish_report(&self, ctx: &egui::Context, choices: &Choices, report: &Report) -> Result<String, String> {
        let path = write_report(choices, report)?;
        open_report(ctx, &path);
        let found: usize = report.checks.iter().map(|c| c.findings.len()).sum();
        if crate::app::in_tryout() {
            return Ok(format!("Project Checker report downloaded as {path} ({found} finding(s))."));
        }
        Ok(format!("Project Checker report saved to {path} ({found} finding(s)) and opened."))
    }

    /// The width of the window's sections: the reference's arrangement within the room a dialog has at 960 by 640 (r17: the
    /// window was 812 points wide and Run Report scrolled out of the window).
    pub(crate) fn project_checker_body(
        &self,
        ui: &mut egui::Ui,
        draft: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        let mut result = None;
        let ctx = ui.ctx().clone();
        let mut choices = draft.choices.take().unwrap_or_else(|| {
            ctx.data(|d| d.get_temp::<Choices>(egui::Id::unique(CHOICES_KEY))).unwrap_or_default()
        });
        if let Some(pending) = &draft.pending {
            match pending.try_recv() {
                Ok(Ok(report)) => {
                    draft.pending = None;
                    result = Some(self.finish_report(&ctx, &choices, &report));
                }
                Ok(Err(error)) => {
                    draft.pending = None;
                    result = Some(Err(error));
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    draft.pending = None;
                    result = Some(Err("The Project Checker request ended without a response.".into()));
                }
            }
        }
        if draft.available.is_none() {
            draft.available = Some(self.checker_projects());
        }
        crate::theme::heading(ui, "Project Checker");
        let busy = draft.pending.is_some();
        let names: Vec<(String, String)> = match &draft.available {
            Some(Ok(list)) => list.clone(),
            _ => vec![],
        };
        let mut run = false;
        let mut close = false;
        ui.add_enabled_ui(!busy, |ui| {
            crate::layout::section(ui, "Select Projects", |ui| {
                crate::kit::set_width(ui, WIDTH);
                crate::kit::beside(ui, |ui| {
                    // Available Projects: the search box over the EPS root and its projects.
                    ui.vertical(|ui| {
                        crate::kit::set_width(ui, (WIDTH - 56.) / 2.);
                        ui.vertical_centered(|ui| { ui.label(tr("Available Projects")); });
                        ui.add(egui::TextEdit::singleline(&mut draft.search).desired_width(crate::kit::within(ui, crate::layout::W_LONG)).hint_text(""))
.accessible_name(tr("Available Projects"));
                        if let Some(Err(error)) = &draft.available {
                            ui.colored_label(crate::theme::CRITICAL, told(error.as_str()));
                        }
                        egui::ScrollArea::both().id_salt("checker-available").max_height(LIST_H - 32.).min_scrolled_height(LIST_H - 32.).show(ui, |ui| {
                            egui::Grid::new("checker-available-grid").num_columns(2).min_col_width(150.).spacing([4., 2.]).show(ui, |ui| {
                                crate::kit::row(ui, |ui| {
                                    if crate::theme::tree_toggle(ui, !draft.open).clicked() {
                                        draft.open = !draft.open;
                                    }
                                    ui.label(tr("EPS"));
                                });
                                ui.label(tr("Enterprise"));
                                ui.end_row();
                                if draft.open {
                                    for (id, name) in shown_projects(&names, &draft.search, &draft.selected) {
                                        let on = draft.picked.as_deref() == Some(id.as_str());
                                        let fill = crate::file_grid::RowFill::begin(ui);
                                        let row = crate::kit::row(ui, |ui| {
                                            ui.add_space(crate::layout::SP_LG);
                                            fill.cell(ui, on, id.as_str())
                                        }).inner;
                                        let name_cell = fill.cell(ui, on, name.as_str());
                                        if row.clicked() || name_cell.clicked() {
                                            draft.picked = Some(id.clone());
                                        }
                                        if row.double_clicked() || name_cell.double_clicked() {
                                            draft.selected.push(id.clone());
                                            draft.picked = None;
                                        }
                                        ui.end_row();
                                    }
                                }
                            }).as_grid(ui, "Available Projects");
                        });
                    });
                    // The select and unselect arrows, drawn; the 25.12 release keeps both live with nothing picked.
                    ui.vertical(|ui| {
                        ui.add_space(150.);
                        if arrow_button(ui, "Select", true, true).clicked()
                            && let Some(id) = draft.picked.take()
                        {
                            draft.selected.push(id);
                        }
                        if arrow_button(ui, "Unselect", false, true).clicked()
                            && let Some(id) = draft.picked_selected.take()
                        {
                            draft.selected.retain(|s| *s != id);
                        }
                    });
                    // Selected Projects.
                    ui.vertical(|ui| {
                        crate::kit::set_width(ui, (WIDTH - 56.) / 2.);
                        ui.vertical_centered(|ui| { ui.label(tr("Selected Projects")); });
                        egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).fill(crate::theme::CANVAS).show(ui, |ui| {
                            crate::kit::set_width(ui, (WIDTH - 56.) / 2. - 6.);
                            ui.set_min_height(LIST_H);
                            egui::ScrollArea::both().id_salt("checker-selected").max_height(LIST_H).show(ui, |ui| {
                                crate::layout::form_grid("checker-selected-grid").num_columns(2).min_col_width(150.).show(ui, |ui| {
                                    let mut unselect = None;
                                    if draft.selected.is_empty() {
                                        ui.weak(tr("No projects chosen yet."));
                                        ui.end_row();
                                    }
                                    for id in &draft.selected {
                                        let name = names.iter().find(|(p, _)| p == id).map_or("", |(_, n)| n.as_str());
                                        let on = draft.picked_selected.as_deref() == Some(id.as_str());
                                        let fill = crate::file_grid::RowFill::begin(ui);
                                        let row = fill.cell(ui, on, id.as_str());
                                        let name_cell = fill.cell(ui, on, name);
                                        if row.clicked() || name_cell.clicked() {
                                            draft.picked_selected = Some(id.clone());
                                        }
                                        if row.double_clicked() || name_cell.double_clicked() {
                                            unselect = Some(id.clone());
                                        }
                                        ui.end_row();
                                    }
                                    if let Some(id) = unselect {
                                        draft.selected.retain(|s| *s != id);
                                        draft.picked_selected = None;
                                    }
                                }).as_grid(ui, "Selected Projects");
                            });
                        });
                    });
                });
            });
            crate::layout::section(ui, "Options", |ui| {
                crate::kit::set_width(ui, WIDTH);
                crate::kit::row(ui, |ui| {
                    for category in Category::ALL {
                        let mut on = choices.options.categories.contains(&category);
                        let size = egui::vec2(258., ui.spacing().interact_size.y);
                        ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            if ui.checkbox(&mut on, word(category_box(category))).changed() {
                                if on {
                                    choices.options.categories.insert(category);
                                } else {
                                    choices.options.categories.remove(&category);
                                }
                            }
                        });
                    }
                });
            });
            crate::layout::section(ui, "Report", |ui| {
                crate::kit::set_width(ui, WIDTH);
                crate::kit::row(ui, |ui| {
                    let caption = ui.label(tr("Save Report To"));
                    ui.spacing_mut().item_spacing.x = 2.;
                    ui.add(egui::TextEdit::singleline(&mut choices.output).desired_width(crate::kit::within(ui, 500.))).labelled_by(caption.id);
                    if crate::compat_fields::lookup_button(ui, "Save Report To", true)
                        && let Some(chosen) = crate::file_picker::pick(crate::file_picker::Kind::Save, "Project Checker report", &choices.output)
                    {
                        choices.output = chosen;
                    }
                });
                crate::kit::row(ui, |ui| {
                    for (label, on) in [
                        ("Group By Options", &mut choices.options.group_by_options),
                        ("Overwrite Existing", &mut choices.overwrite),
                        ("Run Priority Checks Only", &mut choices.options.priority_only),
                        ("Report Errors Only", &mut choices.options.errors_only),
                    ] {
                        let size = egui::vec2(196., ui.spacing().interact_size.y);
                        ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.checkbox(on, told(label));
                        });
                    }
                });
            });
        });
        ui.add_space(crate::layout::SP_SM);
        crate::kit::row(ui, |ui| {
            if !crate::kit::in_bar(ui) { crate::kit::set_width(ui, WIDTH + 12.); }
            // On a phone the two stand in the bar, which takes what stands in a column.
            let layout = if crate::kit::in_bar(ui) { egui::Layout::top_down(egui::Align::Min) } else { egui::Layout::right_to_left(egui::Align::Center) };
            ui.with_layout(layout, |ui| {
                close = crate::dialogs::side_button(ui, !busy, crate::kit::cmd("Close").min_size(egui::vec2(97., 30.))).clicked();
                run = crate::dialogs::side_button(ui, !busy && !draft.selected.is_empty(), crate::theme::main_button("Run Report", !busy && !draft.selected.is_empty()).min_size(egui::vec2(97., 30.)))
.on_disabled_hover_text(if busy { tr("The report is running.") } else { tr("Choose a project on the left, then press the right arrow (or double-click it) to add it to Selected Projects.") })
.clicked();
                if busy {
                    ui.spinner();
                }
            });
        });
        if run {
            let request = Request { projects: draft.selected.clone(), options: choices.options.clone() };
            let started = (|| {
                request.validate()?;
                if self.lan.active() {
                    let client = self.lan.project_checker_client().ok_or("Open a shared project before running Project Checker.")?;
                    // A background job: a thread on the desktop, a browser task in the browser (jobs.rs).
                    let receiver = crate::jobs::spawn("project-checker", &ctx, crate::jobs::job!(move {
                        crate::jobs::wait!(client.project_checker(&request)).map_err(|error| error.to_string())
                    }))
.map_err(|error| error.to_string())?;
                    draft.pending = Some(receiver);
                    Ok(None)
                } else if crate::app::in_tryout() {
                    let states: Vec<(i64, sam_domain::workspace::ProjectState)> = self
.session
.iter()
.chain(self.open_projects.other.values())
.filter(|s| request.projects.contains(&s.document().input.project.id))
.map(|s| (s.revision(), s.state().clone()))
.collect();
                    let report = project_checker::run(&request, &states)?;
                    self.finish_report(&ctx, &choices, &report).map(Some)
                } else {
                    let store = self.store.as_ref().ok_or("Open a workspace before running Project Checker.")?;
                    let report = project_checker::read_workspace(store, &request)?;
                    self.finish_report(&ctx, &choices, &report).map(Some)
                }
            })();
            match started {
                Ok(Some(done)) => result = Some(Ok(done)),
                Ok(None) => {}
                Err(error) => result = Some(Err(error)),
            }
        }
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(CHOICES_KEY), choices.clone()));
        draft.choices = Some(choices);
        (close, result)
    }
}

/// The standard select and unselect arrow buttons: a small blue triangle pointing right or left, drawn (no text glyph).
fn arrow_button(ui: &mut egui::Ui, name: &str, right: bool, enabled: bool) -> egui::Response {
    let response = ui.add_enabled(enabled, egui::Button::new("").min_size(egui::vec2(25., 25.))).accessible_name(told(name));
    let c = response.rect.center();
    let colour = if enabled { crate::theme::BLUE_BRIGHT } else { crate::theme::DISABLED_TEXT };
    let (tip, base) = if right { (c.x + 4., c.x - 3.) } else { (c.x - 4., c.x + 3.) };
    ui.painter().add(egui::Shape::convex_polygon(
        vec![egui::pos2(base, c.y - 5.), egui::pos2(base, c.y + 5.), egui::pos2(tip, c.y)],
        colour,
        egui::Stroke::NONE,
));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_opens_on_reference_choices() {
        let c = Choices::default();
        assert!(c.overwrite && c.options.priority_only && c.options.errors_only && c.options.group_by_options);
        assert_eq!(c.options.categories.len(), 3, "every check category ticked");
        assert!(c.output.ends_with("ProjectCheckReport.Html"), "{}", c.output);
    }

    #[test]
    fn available_projects_match_the_search_and_leave_out_the_selected() {
        let all = vec![("ALPHA".to_string(), "Terminal".to_string()), ("BETA".to_string(), "Runway works".to_string())];
        let ids = |v: Vec<&(String, String)>| v.into_iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(shown_projects(&all, "", &[])), ["ALPHA", "BETA"]);
        assert_eq!(ids(shown_projects(&all, "runway", &[])), ["BETA"], "names match, ignoring case");
        assert_eq!(ids(shown_projects(&all, "", &["ALPHA".into()])), ["BETA"]);
    }

    #[test]
    fn overwrite_existing_decides_whether_a_report_is_replaced() {
        let dir = crate::test_dir::TestDir::new();
        let path = dir.join("check.html");
        let report = Report { revisions: Default::default(), checks: vec![], group_by_options: true, sql_ids: String::new() };
        let mut c = Choices { output: path.display().to_string(), ..Choices::default() };
        write_report(&c, &report).unwrap();
        write_report(&c, &report).expect("Overwrite Existing replaces the report");
        c.overwrite = false;
        assert!(write_report(&c, &report).is_err(), "an existing report is kept without Overwrite Existing");
        // The report is the 25.12 release's own page (outputs3 capture), which names no "Project Checker" title: the page, kept, is the report.
        assert!(std::fs::read_to_string(&path).unwrap().contains("<html"));
    }
}
