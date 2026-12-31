use crate::lang::{told, tr, trs};
use crate::{app::App, dialogs::Dialog};
use eframe::egui;
use sam_commands::{Session, group_schedule_review as group_review, project_group as commands};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Default)]
pub(crate) struct OpenProjects {
    pub other: BTreeMap<String, Session>,
    pub options_from: String,
    /// The group's default project (Project > Set Default Project). Not saved in any project;
    /// `App::group_default` falls back when it is no longer open.
    pub default_project: String,
}

#[derive(Debug)]
pub(crate) struct ScheduleDraft {
    source: String,
    common: bool,
    date: String,
    options: bool,
    confirmation: Option<Confirmation>,
    defaults_saved: bool,
    /// A group Schedule that levels projects holding resource hours: staged on copies and listed
    /// here (Review Changes) before anything reaches the open projects (LEV-3A-2).
    review: Option<Box<sam_commands::group_schedule_review::GroupSchedulePreview>>,
    options_review: Option<(commands::SavedOptions, commands::OptionsPreview)>,
}

#[derive(Clone, Copy, Debug)]
enum Confirmation {
    LatestFinish,
    ConflictingOptions,
    ResetOptions,
    LeaveResetOptions,
}

impl App {
    pub(crate) fn open_group_ids(&self) -> Vec<String> {
        self.session.iter().map(project_id)
.chain(self.open_projects.other.keys().map(String::as_str))
.map(str::to_owned).collect()
    }

    fn group_member(&self, id: &str) -> Option<&Session> {
        self.session.as_ref().filter(|session| project_id(session) == id)
.or_else(|| self.open_projects.other.get(id))
    }

    fn group_settings(&self, id: &str) -> Option<&sam_domain::schedule::ScheduleSettings> {
        if self.lan.group_active() {
            self.lan.group_settings(id)
        } else {
            self.group_member(id).map(|session| &session.document().settings)
        }
    }

    /// The group's default project: the chosen one while it is open, otherwise the first open project.
    pub(crate) fn group_default(&self) -> Option<String> {
        let ids = self.open_group_ids();
        let open: Vec<&str> = ids.iter().map(String::as_str).collect();
        let previous = Some(self.open_projects.default_project.as_str()).filter(|p| !p.is_empty());
        commands::default_after_change(&open, previous)
    }

    pub(crate) fn open_default_project(&mut self) {
        let Some(current) = self.group_default() else { return };
        self.open_dialog(Dialog::DefaultProject(DefaultDraft { choice: current }));
    }

    pub(crate) fn open_group_schedule(&mut self) {
        let Some(active) = &self.session else { return };
        let source = self.group_default().unwrap_or_else(|| project_id(active).to_owned());
        self.open_dialog(Dialog::GroupSchedule(ScheduleDraft {
            source,
            common: false,
            date: active.document().input.project.data_date.clone(),
            options: false,
            confirmation: None,
            defaults_saved: false,
            review: None,
            options_review: None,
        }));
    }

    pub(crate) fn save_open_projects(&mut self) -> Result<String, String> {
        let store = self.store.as_mut().ok_or("No workspace is open")?;
        let mut members: Vec<_> = self.session.iter_mut().chain(self.open_projects.other.values_mut()).collect();
        let saved = commands::commit(store, &mut members)?;
        // The commit succeeded. A separate project-list error must not imply rollback.
        let _ = self.refresh_projects();
        self.refresh_layout();
        Ok(format!("Changes committed for {} open projects", saved.len()))
    }

    pub(crate) fn review_open_group_xer(&self, path: &Path, approved: Option<&str>)
        -> Result<(Option<(String, Vec<String>)>, Option<String>), String> {
        let store = self.store.as_ref().ok_or("Open a local workspace before exporting")?;
        let projects = self.session.iter().chain(self.open_projects.other.values()).map(|session| {
            if session.dirty() {
                return Err("Commit the open projects before exporting the group".into());
            }
            Ok(commands::ExpectedProject { id: project_id(session).into(), revision: session.revision() })
        }).collect::<Result<Vec<_>, String>>()?;
        let request = commands::ExportRequest { projects };
        if let Some(approved) = approved {
            let report = commands::commit_xer_saved(store, request, path, approved)?;
            Ok((None, Some(format!("Exported {} linked projects to {}.", report.projects, path.display()))))
        } else {
            let preview = commands::preview_xer_saved(store, request, path)?;
            Ok((Some((preview.approval_sha256, preview.report.warnings)), None))
        }
    }

    fn save_group_options(&mut self, ctx: &egui::Context, source: &str, choice: commands::SavedOptions, preview_sha256: String) -> Result<(), String> {
        if self.lan.group_active() {
            // The worker reply reports the result and tells the dialog (`ScheduleDraft::options_saved`).
            return self.start_group_options(ctx, source, choice, preview_sha256);
        }
        let store = self.store.as_mut().ok_or("No workspace is open")?;
        let mut members: Vec<_> = self.session.iter_mut().chain(self.open_projects.other.values_mut()).collect();
        commands::persist_options(store, &mut members, source, choice, &preview_sha256)?;
        self.open_projects.options_from = source.into();
        self.refresh_rows();
        let _ = self.refresh_projects();
        self.report(Ok("Schedule options saved. Activity results are unchanged.".into()));
        Ok(())
    }
}

fn project_id(session: &Session) -> &str {
    &session.document().input.project.id
}

impl ScheduleDraft {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        if let Some(prompt) = self.confirmation {
            let (accept, decline) = match prompt {
                Confirmation::LatestFinish => {
                    crate::theme::heading(ui, "Latest Finish of Open Projects");
                    ui.label(tr("Calculate float using the latest finish across all open projects?"));
                    ("OK", "Cancel")
                }
                Confirmation::ConflictingOptions => {
                    crate::theme::heading(ui, "Conflicting Schedule Options");
                    ui.label(trs(format!("Use the scheduling options from {} for all open projects?", self.source)));
                    ("Yes", "No")
                }
                Confirmation::ResetOptions => {
                    crate::theme::heading(ui, "Default Schedule Options");
                    ui.label(trs(format!("Reset the scheduling options from {} to their defaults?", self.source)));
                    ("Yes", "No")
                }
                Confirmation::LeaveResetOptions => {
                    crate::theme::heading(ui, "Save Schedule Options");
                    ui.label(trs(format!("Save the scheduling options for {}?", self.source)));
                    ("Yes", "No")
                }
            };
            return crate::kit::row(ui, |ui| {
                if ui.button(accept).clicked() {
                    self.confirmation = None;
                    let outcome = match prompt {
                        Confirmation::LatestFinish => self.confirm_options(app),
                        Confirmation::ConflictingOptions => self.run(app),
                        Confirmation::ResetOptions => self.preview_options(app, commands::SavedOptions::Default),
                        Confirmation::LeaveResetOptions => { self.options = false; None }
                    };
                    return (false, outcome);
                }
                if ui.button(decline).clicked() {
                    self.confirmation = None;
                    match prompt {
                        Confirmation::ConflictingOptions => {
                            return (false, self.preview_options(app, commands::SavedOptions::Selected));
                        }
                        Confirmation::LeaveResetOptions => self.options = false,
                        _ => {}
                    }
                }
                (false, None)
            }).inner;
        }

        if self.options_review.is_some() {
            return (false, self.show_options_review(app, ui));
        }
        if self.review.is_some() {
            return self.show_review(app, ui);
        }
        if self.options {
            return self.show_options(app, ui);
        }

        // gapsE1b, schedule_window.rs): Project(s) to schedule, the data-date choice, the log, View Log and Options....
        crate::theme::heading(ui, "Schedule");
        let projects = app.open_group_ids().len();
        let mut own = !self.common;
        crate::schedule_window::data_date_section(ui, projects, &mut own, &mut self.date);
        self.common = !own;
        let ctx = ui.ctx().clone();
        let mut log = crate::schedule_window::log_options(&ctx);
        crate::schedule_window::log_section(ui, &mut log);
        crate::schedule_window::set_log_options(&ctx, log.clone());
        ui.add_space(crate::layout::SP_SM);
        let (mut view, mut options) = (false, false);
        crate::kit::row(ui, |ui| {
            view = ui.add(crate::kit::cmd("View Log")).clicked();
            options = ui.add(crate::kit::cmd("Options…")).clicked();
        });
        if view {
            return (false, Some(crate::schedule_window::view_log(&ctx, &log)));
        }
        if options {
            self.options = true;
            return (false, None);
        }
        if log.on && log.path.trim().is_empty() {
            ui.colored_label(crate::theme::CRITICAL, tr("Enter the log file, or turn Log to file off."));
        }
        let latest_finish = app.group_settings(&self.source)
.is_some_and(|settings| settings.float_end_date == "all_projects");
        crate::kit::rule(ui);
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Schedule"), |ui: &mut eframe::egui::Ui| ui.add_enabled(!(log.on && log.path.trim().is_empty()), crate::kit::cmd("Schedule"))).clicked() {
                if latest_finish {
                    self.confirmation = Some(Confirmation::LatestFinish);
                } else {
                    return (false, self.confirm_options(app));
                }
            }
            (crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked(), None)
        }).inner
    }

    /// A shared options-only save finished: the Default path arms the leave-Options confirmation.
    pub(crate) fn options_saved(&mut self, defaults: bool) {
        self.defaults_saved = defaults;
    }

    fn preview_options(&mut self, app: &mut App, choice: commands::SavedOptions) -> Option<Result<String, String>> {
        let preview = if app.lan.group_active() {
            app.preview_shared_group_options(&self.source, choice)
        } else {
            let members: Vec<_> = app.session.iter_mut().chain(app.open_projects.other.values_mut()).collect();
            app.store.as_ref().ok_or_else(|| "No workspace is open".into())
.and_then(|store| commands::preview_local_options(store, &members, &self.source, choice))
        };
        match preview {
            Ok(preview) => { self.options_review = Some((choice, preview)); None }
            Err(error) => Some(Err(error)),
        }
    }

    fn show_options_review(&mut self, app: &mut App, ui: &mut egui::Ui) -> Option<Result<String, String>> {
        let (_, preview) = self.options_review.as_ref()?;
        crate::theme::heading(ui, "Review Schedule Options");
        if preview.lines.is_empty() {
            ui.label(tr("The open projects already use these options."));
        }
        egui::ScrollArea::vertical().max_height(280.).show(ui, |ui| {
            for line in &preview.lines {
                ui.label(format!("{} · {} · {} → {}", line.project, line.field, line.before, line.after));
            }
        });
        let (commit, cancel) = crate::dialogs::footer(ui, "Commit Options");
        if cancel {
            self.options_review = None;
        }
        if commit {
            let (choice, preview) = self.options_review.take()?;
            match app.save_group_options(ui.ctx(), &self.source, choice, preview.preview_sha256) {
                Ok(()) => self.defaults_saved = choice == commands::SavedOptions::Default && !app.lan.group_active(),
                Err(error) => return Some(Err(error)),
            }
        }
        None
    }

    fn confirm_options(&mut self, app: &mut App) -> Option<Result<String, String>> {
        let conflict = if app.lan.group_active() {
            app.shared_group_options_conflict(&self.source)
        } else {
            let members: Vec<_> = app.session.iter().chain(app.open_projects.other.values()).collect();
            commands::options_conflict(&members, &self.source)
        };
        match conflict {
            Ok(true) => {
                self.confirmation = Some(Confirmation::ConflictingOptions);
                None
            }
            Ok(false) => self.run(app),
            Err(error) => Some(Err(error)),
        }
    }

    fn show_options(&mut self, app: &App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Schedule Options");
        ui.label(tr("Use scheduling options from"));
        egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
            for id in app.open_group_ids() {
                ui.radio_value(&mut self.source, id.clone(), id);
            }
        });
        if let Some(settings) = app.group_settings(&self.source) {
            let float_scope = if settings.float_end_date == "each_project" { "Each project" } else { "Opened projects" };
            ui.label(trs(format!("Calculate float based on finish date of {float_scope}")));
        }
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button(ui, crate::theme::primary_button("OK")).clicked() || crate::dialogs::enter_pressed(ui) {
                if self.defaults_saved {
                    self.defaults_saved = false;
                    self.confirmation = Some(Confirmation::LeaveResetOptions);
                } else {
                    self.options = false;
                }
            }
            if ui.add(crate::kit::cmd("Default")).clicked() {
                self.confirmation = Some(Confirmation::ResetOptions);
            }
        });
        (false, None)
    }

    /// `None` means the Schedule is ready to review in this dialog and nothing has changed yet.
    fn run(&mut self, app: &mut App) -> Option<Result<String, String>> {
        let date = self.common.then_some(self.date.clone());
        if app.lan.group_active() {
            return Some(app.preview_group_schedule(&self.source, date.as_deref()));
        }
        let members: Vec<_> = app.session.iter().chain(app.open_projects.other.values()).collect();
        match group_review::preview(&members, &self.source, date.as_deref()) {
            Ok(preview) => {
                self.review = Some(Box::new(preview));
                None
            }
            Err(error) => Some(Err(error)),
        }
    }

    /// Review the exact group calculation and any accepted leveling changes.
    fn show_review(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        let Some(preview) = self.review.as_ref() else { return (false, None) };
        crate::theme::heading(ui, "Review Changes");
        ui.label(trs(format!(
            "Schedule {} using options from {}. Confirm applies these results to the open projects. F10 commits them together.",
            preview.projects().join(", "),
            preview.source(),
)));
        let n = preview.lines().iter().filter(|l| l.before != l.after).count();
        ui.small(told(if n == 1 { "1 value changes.".to_string() } else { trs(format!("{n} values change.")) }));
        ui.add_space(crate::layout::SP_SM);
        egui::ScrollArea::vertical().id_salt("group-schedule-review").max_height((ui.ctx().content_rect().height() - 300.).max(120.)).show(ui, |ui| {
            crate::layout::table_grid("group-schedule-review-values").striped(true).min_col_width(100.).show(ui, |ui| {
                crate::theme::strong(ui, tr("Project"));
                crate::theme::strong(ui, tr("Item"));
                crate::theme::strong(ui, tr("Before"));
                crate::theme::strong(ui, tr("After"));
                ui.end_row();
                for line in preview.lines().iter().filter(|l| l.before != l.after) {
                    ui.label(&line.project);
                    ui.vertical(|ui| {
                        ui.label(told(&line.subject));
                        ui.small(&line.field);
                    });
                    ui.label(&line.before);
                    ui.label(&line.after);
                    ui.end_row();
                }
            });
        });
        let (confirm, cancel) = crate::dialogs::footer(ui, "Confirm");
        if cancel {
            self.review = None;
            return (false, None);
        }
        if confirm {
            let preview = self.review.take().expect("review shown");
            let mut members: Vec<_> = app.session.iter_mut().chain(app.open_projects.other.values_mut()).collect();
            if let Err(error) = preview.apply(&mut members) {
                return (false, Some(Err(error)));
            }
            // Log to file: one log for the scheduled projects, written as the standard behaviour writes it when it schedules (gapsE1b).
            let log = crate::schedule_window::log_options(ui.ctx());
            let log_error = log.on.then(|| {
                let stamp = sam_commands::schedule_log::stamp_of(crate::date_picker::local_now());
                members.iter().map(|s| sam_commands::schedule_log::session_report(s, &stamp)).collect::<Result<Vec<_>, _>>()
.and_then(|texts| crate::schedule_window::write_log(&log, &texts.join("\n")))
.err()
            }).flatten();
            let n = members.len();
            app.open_projects.options_from = preview.source().into();
            app.refresh_rows();
            let _ = app.refresh_projects();
            let done = format!("Scheduled {n} projects. F10 commits their results together.");
            return (false, Some(match log_error {
                None => Ok(done),
                Some(error) => Err(format!("{done} The log was not written: {error}")),
            }));
        }
        (false, None)
    }
}

/// Project > Set Default Project: pick one open project; ownership under the choice is listed.
#[derive(Debug)]
pub(crate) struct DefaultDraft {
    choice: String,
}

impl DefaultDraft {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Set Default Project");
        ui.label(tr("Open projects"));
        for id in app.open_group_ids() {
            ui.radio_value(&mut self.choice, id.clone(), id);
        }
        if app.open_group_ids().len() < 2 {
            ui.small(tr("Only one project is open, so it is the default. Open more projects to choose between them."));
        }
        let members: Vec<_> = app.open_group_ids().iter().filter_map(|id| app.group_member(id)).collect();
        if let Ok(report) = commands::default_report(&members, &self.choice) {
            crate::kit::rule(ui);
            ui.label(tr("Schedule Options and edits stay with each project. The default project supplies the options the group Schedule starts from."));
            for row in &report.members {
                let options = if row.options_match_default { "options match" } else { "options differ" };
                ui.label(trs(format!("{}: Data Date {}, {options}", row.id, crate::gantt::display_date_time(&row.data_date, false))));
            }
        }
        crate::kit::rule(ui);
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button(ui, crate::theme::primary_button("OK")).clicked() || crate::dialogs::enter_pressed(ui) {
                let ids = app.open_group_ids();
                let open: Vec<&str> = ids.iter().map(String::as_str).collect();
                return match commands::set_default_project(&open, &self.choice) {
                    Ok(id) => {
                        app.open_projects.default_project = id.clone();
                        (true, Some(Ok(format!("Default project is {id}"))))
                    }
                    Err(error) => (false, Some(Err(error))),
                };
            }
            (crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked(), None)
        }).inner
    }
}
