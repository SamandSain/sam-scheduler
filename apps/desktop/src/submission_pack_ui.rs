//! Tools > Submission Pack....
//! One step builds the month's package from the open update: the schedule file, the Schedule Health report, the changes
//! since the last submission, the Activities layout printed to PDF, the chosen reports, a narrative draft with the facts
//! filled in and a saved Window Analysis; every file's size and SHA-256 go into a contents list, and the pack is
//! recorded as the submission the next one compares against. A failing health check warns and never blocks.
//!
//! The engine (`sam_commands::submission_pack`) builds every file but the layout PDF, which only the desktop's print
//! pipeline draws: this window prints it and hands the bytes to the build.
use crate::lang::{told, tr, word};
use crate::app::App;
use crate::dialogs::Dialog;
use crate::kit::{self, Btn, Col};
use crate::layout::{SP_SM, SP_XS};
use crate::theme;
use eframe::egui;
use sam_commands::submission_pack::{BuildRequest, Built, Setup};

/// Tools > Submission Pack....
pub(crate) fn open(app: &mut App) {
    match SubmissionPack::new(app) {
        Ok(window) => app.open_dialog(Dialog::SubmissionPack(Box::new(window))),
        Err(e) => app.report(Err(e)),
    }
}

/// Submission Pack (SP-SETUP).
pub(crate) struct SubmissionPack {
    setup: Setup,
    request: BuildRequest,
    /// The compared-with choice: a recorded submission's name, or None for the first submission.
    contents: Option<Vec<String>>,
    error: Option<String>,
    pub(crate) next: Option<Dialog>,
    /// The revision of the pack settings as opened (a shared project's records refuse a save over someone else's change).
    settings_revision: Option<i64>,
    /// r30: the project's saved layouts (in its order) and the ones ticked for printing. None ticked prints the layout the
    /// Activities view shows, as before.
    project_layouts: Vec<String>,
    chosen: std::collections::BTreeSet<String>,
}

impl std::fmt::Debug for SubmissionPack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubmissionPack").field("project", &self.setup.project_id).finish()
    }
}

impl SubmissionPack {
    pub(crate) fn new(app: &App) -> Result<Self, String> {
        let session = app.session.as_ref().ok_or("Open the update to pack first.")?;
        // The recorded submissions and pack settings are the team's on a shared project (the server's records).
        let store = app.record_store()?;
        #[cfg(not(target_arch = "wasm32"))]
        let setup = sam_commands::submission_pack::setup_with(session, &app.workspace_path, &store)?;
        // The browser has no local workspace: the same setup from the project and the team's records.
        #[cfg(target_arch = "wasm32")]
        let setup = sam_commands::submission_pack::setup_in_memory(session, &store)?;
        let settings_revision = sam_commands::submission_pack::settings::load_with_revision_in(&store, &setup.project_id).map(|(_, r)| r).unwrap_or(None);
        let request = setup.default_request.clone();
        // The layouts remembered for this project that still exist; the layout on screen when nothing is remembered. A
        // remembered name the project no longer has is dropped here (the build's notes say so).
        let saved = &session.state().activity_layouts;
        let project_layouts: Vec<String> = saved.saved.keys().cloned().collect();
        let (kept, _) = sam_commands::submission_pack::layouts_chosen(session, &request.settings);
        let chosen: std::collections::BTreeSet<String> = if kept.is_empty() {
            saved.active.iter().filter(|n| saved.saved.contains_key(*n)).cloned().collect()
        } else {
            kept.into_iter().collect()
        };
        Ok(Self { setup, request, contents: None, error: None, next: None, settings_revision, project_layouts, chosen })
    }

    /// The ticked layouts, in the project's order.
    fn chosen_names(&self) -> Vec<String> {
        self.project_layouts.iter().filter(|n| self.chosen.contains(*n)).cloned().collect()
    }

    /// The settings as they stand now, with the ticked layouts.
    fn settings_now(&self) -> sam_commands::submission_pack::settings::PackSettings {
        let mut settings = self.request.settings.clone();
        settings.layout_names = self.chosen_names();
        settings
    }

    /// Tests choose the folder, and whether the layout goes in (a test may have no Activities layout drawn yet).
    #[cfg(test)]
    pub(crate) fn set_folder(&mut self, folder: &str, layouts: bool) {
        self.request.folder = folder.to_owned();
        self.request.settings.layouts = layouts;
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut closing: Option<String> = None;
        theme::heading(ui, format!("Submission Pack: {}", self.setup.title));
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, kit::beside_commands(ui, 760.));
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                self.form(ui);
                self.what_goes_in(ui, app);
                // The browser has no folder: the pack always leaves as one.zip download.
                #[cfg(not(target_arch = "wasm32"))]
                {
                    crate::kit::row(ui, |ui| {
                        let caption = kit::label_cell(ui, "Save to");
                        let w = crate::layout::Width::Long.points(ui);
                        crate::file_picker::path_box(ui, &mut self.request.folder, crate::file_picker::Kind::Folder, "Folder for the pack", w).labelled_by(caption.id);
                    });
                    ui.checkbox(&mut self.request.settings.zip, tr("Also as one .zip, ready to send"));
                }
                #[cfg(target_arch = "wasm32")]
                ui.label(egui::RichText::new(tr("The pack downloads as one .zip, ready to send.")).color(theme::SECONDARY));
                if let Some(warning) = &self.setup.health_warning {
                    egui::Frame::new()
.fill(theme::AMBER_PANEL)
.stroke(egui::Stroke::new(1., theme::AMBER_EDGE))
.corner_radius(3)
.inner_margin(egui::Margin::symmetric(10, 6))
.show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let mut job = egui::text::LayoutJob::default();
                            job.append(&warning.headline, 0., egui::TextFormat { font_id: theme::semibold(theme::BODY), color: theme::INK, ..Default::default() });
                            job.append(&format!(" {}", warning.text), 0., egui::TextFormat { font_id: theme::font(theme::BODY), color: theme::INK, ..Default::default() });
                            job.wrap.max_width = ui.available_width();
                            ui.label(job);
                        });
                }
                if let Some(files) = &self.contents {
                    theme::strong(ui, tr("The pack will hold"));
                    for f in files {
                        ui.label(egui::RichText::new(format!("\u{2022} {f}")).color(theme::SECONDARY));
                    }
                }
                if let Some(e) = &self.error {
                    ui.colored_label(theme::CRITICAL, told(e));
                }
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Build Pack").default().enabled(!self.request.folder.trim().is_empty()).why("Choose the folder to save the pack to.")) {
                    match self.build(app) {
                        Ok(built) => {
                            self.next = Some(Dialog::PackBuilt(Box::new(PackBuilt { built, next: None })));
                            close = true;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                if col.button(Btn::new("&Preview Contents")) {
                    match app.session.as_ref().ok_or("Open the update first.".to_owned()).and_then(|s| app.record_store().and_then(|store| sam_commands::submission_pack::plan_with(s, &store, &self.with_layouts(app, false)?))) {
                        Ok(files) => {
                            self.contents = Some(files);
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                col.gap();
                if col.button(Btn::new("Schedule &Health...")) {
                    let mut health = crate::schedule_health_ui::ScheduleHealth::closed();
                    health.run(app);
                    self.next = Some(Dialog::ScheduleHealth(Box::new(health)));
                    close = true;
                }
                col.gap();
                if col.button(Btn::new("Close")) {
                    let settings = self.settings_now();
                    closing = self.save_settings(app, &settings).err();
                    close = true;
                }
                crate::dialog_help::column_help(col, "dlg-submission-pack");
            });
        });
        (close, closing.map(Err))
    }

    /// Keeps the pack settings for next time (the team's on a shared project). A save over someone else's change is refused
    /// in the server's own words.
    fn save_settings(&mut self, app: &App, settings: &sam_commands::submission_pack::settings::PackSettings) -> Result<(), String> {
        let store = app.record_store()?;
        sam_commands::submission_pack::settings::save_in(&store, &self.setup.project_id, settings, self.settings_revision)?;
        if let Ok((_, revision)) = sam_commands::submission_pack::settings::load_with_revision_in(&store, &self.setup.project_id) {
            self.settings_revision = revision;
        }
        Ok(())
    }

    fn form(&mut self, ui: &mut egui::Ui) {
        crate::layout::form_grid("sp-form").show(ui, |ui| {
            let caption = kit::label_cell(ui, "Pack");
            let first = ui.add(egui::TextEdit::singleline(&mut self.request.name).desired_width(crate::kit::within(ui, 420.))).labelled_by(caption.id);
            crate::kit::first_field(ui, &first);
            ui.end_row();
            kit::label_cell(ui, "The update");
            kit::held_text(ui, &told(&self.setup.update_line));
            ui.end_row();
            let caption = kit::label_cell(ui, "Compared with");
            let shown = match &self.request.compared_with {
                Some(name) => self.setup.submissions.iter().find(|s| &s.name == name).map(|s| s.line.clone()).unwrap_or_else(|| name.clone()),
                None => "Nothing: this is the first submission".to_owned(),
            };
            egui::ComboBox::from_id_salt("sp-compared").selected_text(word(shown)).truncate().width(crate::kit::within(ui, 420.)).show_ui(ui, |ui| {
                for s in &self.setup.submissions {
                    ui.selectable_value(&mut self.request.compared_with, Some(s.name.clone()), &s.line);
                }
                ui.selectable_value(&mut self.request.compared_with, None, tr("Nothing: this is the first submission"));
            })
.response
.labelled_by(caption.id);
            ui.end_row();
        });
    }

    fn what_goes_in(&mut self, ui: &mut egui::Ui, app: &App) {
        let s = &mut self.request.settings;
        let notes = &self.setup.notes;
        let (project_layouts, chosen) = (&self.project_layouts, &mut self.chosen);
        let layout = app.layout_report.as_ref().and_then(|r| r.as_ref().ok()).and_then(|r| r.layout_name.clone()).unwrap_or_else(|| "the Activities layout".to_owned());
        kit::option_group(ui, "What goes in", |ui| {
            crate::kit::row(ui, |ui| {
                ui.checkbox(&mut s.xer, tr("Schedule file (XER), in the version the owner asked for"));
                egui::ComboBox::from_id_salt("sp-xer").selected_text(word(s.xer_version.clone())).width(90.).show_ui(ui, |ui| {
                    for v in &self.setup.xer_versions {
                        ui.selectable_value(&mut s.xer_version, v.clone(), v);
                    }
                })
.response
.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("XER version")));
            });
            option(ui, &mut s.health, "Schedule Health report (PDF)", &notes.health);
            let changes = match &self.request.compared_with {
                Some(name) => format!("Changes since {name} (PDF and Excel)"),
                None => "Changes since the last submission (PDF and Excel)".to_owned(),
            };
            ui.add_enabled_ui(self.request.compared_with.is_some(), |ui| option(ui, &mut s.changes, &changes, &notes.changes));
            if project_layouts.is_empty() {
                option(ui, &mut s.layouts, "Layout printed to PDF", &format!("{layout} (whole project), as File > Print Preview shows it"));
            } else {
                option(ui, &mut s.layouts, "Layouts printed to PDF", "each ticked layout (whole project), with its own page setup; none ticked prints the layout on screen");
                ui.add_enabled_ui(s.layouts, |ui| {
                    ui.indent("sp-layouts", |ui| {
                        for name in project_layouts {
                            let mut on = chosen.contains(name);
                            if ui.checkbox(&mut on, word(name)).changed() {
                                if on { chosen.insert(name.clone()); } else { chosen.remove(name); }
                            }
                        }
                    });
                });
            }
            option(ui, &mut s.reports, "Reports", &notes.reports);
            option(ui, &mut s.narrative, "Narrative draft (Word)", &notes.narrative);
            ui.add_enabled_ui(!self.setup.window_analyses.is_empty(), |ui| option(ui, &mut s.window_analysis, "Window Analysis of the updates", &notes.window_analysis));
        });
    }

    /// The request with the desktop's layout PDFs added when they are asked for (and `print` is set): one per ticked layout,
    /// "<project ID> - <layout name>.pdf", or the layout on screen when none is ticked. A layout that cannot be printed, or
    /// two that would be saved as one file, are refused in plain words, naming them.
    fn with_layouts(&self, app: &App, print: bool) -> Result<BuildRequest, String> {
        let mut request = self.request.clone();
        request.layout_files.clear();
        let names = self.chosen_names();
        request.settings.layout_names = names.clone();
        if !self.request.settings.layouts {
            return Ok(request);
        }
        if names.is_empty() {
            let name = app.layout_report.as_ref().and_then(|r| r.as_ref().ok()).and_then(|r| r.layout_name.clone()).unwrap_or_else(|| "Activities".to_owned());
            let file = sam_commands::submission_pack::layout_file_name(&self.setup.project_id, &name);
            let bytes = if print { layout_pdf(app, &name).map_err(|e| format!("The layout on screen could not be printed ({e}). Open the Activities view once, then Build Pack again."))? } else { Vec::new() };
            request.layout_files.push((file, bytes));
            return Ok(request);
        }
        let mut seen: Vec<(String, String)> = vec![];
        for name in &names {
            let file = sam_commands::submission_pack::layout_file_name(&self.setup.project_id, name);
            if let Some((other, _)) = seen.iter().find(|(_, f)| f.eq_ignore_ascii_case(&file)) {
                return Err(format!("The layouts \"{other}\" and \"{name}\" would both be saved as {file}. Untick one of them, or rename one in Layouts."));
            }
            seen.push((name.clone(), file.clone()));
            let bytes = if print { app.named_layout_pdf(name)? } else { Vec::new() };
            request.layout_files.push((file, bytes));
        }
        Ok(request)
    }

    fn build(&mut self, app: &mut App) -> Result<Built, String> {
        let request = self.with_layouts(app, true)?;
        let session = app.session.as_ref().ok_or("Open the update first.")?;
        let store = app.record_store()?;
        #[cfg(not(target_arch = "wasm32"))]
        let built = sam_commands::submission_pack::build_with(session, &app.workspace_path, &store, &request)?;
        // The browser has no folder to write: the pack is made in memory, recorded, and downloads as one.zip.
        #[cfg(target_arch = "wasm32")]
        let built = {
            let pack = sam_commands::submission_pack::build_in_memory(session, &store, &request, Some(&crate::rate_display::base_currency()))?;
            crate::files::write_new(&pack.zip.0, &pack.zip.1)?;
            pack.built
        };
        if let Err(e) = self.save_settings(app, &request.settings) {
            self.error = Some(e);
        }
        Ok(built)
    }
}

/// A checkbox with its note after it, quiet.
fn option(ui: &mut egui::Ui, on: &mut bool, label: &str, note: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(on, told(label));
        if !note.is_empty() {
            ui.label(egui::RichText::new(told(note)).color(theme::SECONDARY).size(12.));
        }
    });
}

/// The Activities view's current layout as File > Print draws it, as PDF bytes.
fn layout_pdf(app: &App, name: &str) -> Result<Vec<u8>, String> {
    let (printed, time) = crate::print::printed_now();
    let Some(Ok(report)) = &app.layout_report else { return Err("The Activities layout is not ready.".into()) };
    let job = app.print_job(report, &printed, &time);
    let laid = crate::print::lay_out(&job, &app.layout_page_setup())?;
    Ok(crate::print::pdf_of(&laid, &format!("{} - {name}", report.project_name)))
}

// ------------------------------------------------------------------------------------------------ the built pack

/// Submission Pack built (SP-DONE).
pub(crate) struct PackBuilt {
    built: Built,
    pub(crate) next: Option<Dialog>,
}

impl std::fmt::Debug for PackBuilt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PackBuilt").field("folder", &self.built.folder).finish()
    }
}

impl PackBuilt {
    pub(crate) fn show(&mut self, _app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut outcome = None;
        let b = &self.built;
        theme::heading(ui, "Submission Pack built");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, kit::beside_commands(ui, 600.));
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                ui.label(egui::RichText::new(told(&b.summary)).color(theme::SECONDARY));
                let cols = [Col::new("File", 380.), Col::new("Size", 80.), Col::new("SHA-256", 120.)];
                egui::Frame::new().stroke(egui::Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    kit::list_headings(ui, &cols);
                    egui::ScrollArea::vertical().id_salt("sp-done").max_height(10. * kit::ROW_H).show(ui, |ui| {
                        for f in &b.files {
                            let short = short_hash(&f.sha256);
                            kit::list_row(ui, &cols, false, None, &[&f.name, &f.size_text, &short]).on_hover_text(&f.sha256);
                        }
                    });
                });
                ui.label(told(&b.recorded));
                for note in &b.notes {
                    ui.label(egui::RichText::new(told(note)).color(theme::SECONDARY));
                }
            });
            kit::command_column(ui, |col| {
                // The browser's pack is a download, not a folder to open.
                #[cfg(not(target_arch = "wasm32"))]
                if col.button(Btn::new("&Open Folder").default()) {
                    outcome = Some(crate::featviews::start(&b.folder).map(|()| format!("Opened {}", b.folder)));
                }
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-submission-pack");
            });
        });
        let _ = SP_SM;
        (close, outcome)
    }
}

/// "4b1e…9a07".
fn short_hash(hex: &str) -> String {
    if hex.len() <= 8 {
        return hex.to_owned();
    }
    format!("{}\u{2026}{}", &hex[..4], &hex[hex.len() - 4..])
}
