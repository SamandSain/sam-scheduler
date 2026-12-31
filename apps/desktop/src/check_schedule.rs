use crate::lang::{tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::Dialog};
use eframe::egui;
use sam_domain::check_schedule::{DANGLING_NAMES, NAMES, Settings};
use std::path::{Path, PathBuf};

/// The target of one check: what is still good, with its sign before it where the table has no column for that.
fn target_box(ui: &mut egui::Ui, sign: &str, value: &mut String, name: &str, unit: &str) {
    ui.horizontal(|ui| {
        if !sign.is_empty() { ui.label(sign); }
        ui.add(egui::TextEdit::singleline(value).cell_width(52.).horizontal_align(egui::Align::RIGHT))
.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::TextInput, true, trs(format!("{name} target"))));
        ui.label(unit);
    });
}

const LABELS: [&str; 14] = [
    "Logic - Activities missing predecessors or successors.",
    "Negative lags - Relationships with a lag duration of less than 0",
    "Positive Lags - Relationships with a positive lag duration",
    "Long Lags - Relationships with a lag duration greater than",
    "Relationship Types - The majority of the relationships should be Finish to Start",
    "Hard Constraints - Constraints that prevent activities from being moved",
    "Soft Constraints - Constraints that do not prevent activities from being moved",
    "Large Float - Activities with total float greater than",
    "Negative Float - Activities with a total float less than 0",
    "Large Durations - Activities that have a remaining duration greater than",
    "Activities with Invalid progress dates",
    "Resources / Cost - Activities that do not have an expense or resource assigned",
    "Late Activities - Activities scheduled to finish later than the project baseline",
    "BEI - Baseline Execution Index",
];

#[derive(Debug)]
pub struct Draft {
    pub project: String,
    pub version: Option<String>,
    pub revision: i64,
    pub approval: Option<String>,
    pub tab: usize,
    pub settings: Settings,
    pub help_open: bool,
}

impl App {
    pub fn open_check_schedule(&mut self) {
        if let Some(s) = &self.session {
            let project = s.document().input.project.id.clone();
            let fallback = s.state().check_schedule.clone().unwrap_or_default();
            // A shared project's parameters are not kept: the report reads the downloaded
            // revision and writes only its own file, so the form starts from the project's defaults.
            // The browser try-out holds the project in memory with no workspace: it starts from the project's own settings.
            let loaded = if self.lan.active() || crate::app::in_tryout() {
                Ok(None)
            } else {
                self.store
.as_ref()
.ok_or("No workspace is open".to_string())
.and_then(|store| store.check_schedule_settings(&project))
            };
            match loaded {
                Ok(saved) => {
                    let (mut settings, version) =
                        saved.map(|(s, v)| (s, Some(v))).unwrap_or((fallback, None));
                    if let Err(e) = settings.normalize_bei() {
                        self.report(Err(e));
                        return;
                    }
                    self.open_dialog(Dialog::CheckSchedule {
                        draft: Box::new(Draft {
                            project,
                            version,
                            revision: s.revision(),
                            approval: None,
                            tab: 0,
                            settings,
                            help_open: false,
                        }),
                    });
                }
                Err(e) => self.report(Err(e)),
            }
        }
    }
    pub fn check_schedule_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut Draft,
) -> (bool, Option<Dialog>, Option<Result<String, String>>) {
        let settings = &mut draft.settings;
        crate::theme::heading(ui, "Check Schedule");
        // r18: the reference's window (r16-atlas captures\check-schedule\r17-read.png): "Use Check Schedule Parameters from"
        // with the project, one scrolling list of every check (no tabs) with its threshold and target, Save Report To with
        // Overwrite Existing under it, and Cancel, Save, Check Schedule, Default and Help in the command column.
        let project = self
.session
.as_ref()
.map(|s| format!("{} - {}", s.document().input.project.id, s.document().name))
.unwrap_or_default();
        // No Save in a shared project, nor in the browser try-out (there is no workspace to keep the settings with).
        let shared = self.lan.active() || crate::app::in_tryout();
        let mut action = 0;
        if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
            action = 4;
        }
        if !shared {
            // r19: no empty shortcut text, which named the button "Save " (trailing space) in the accessibility tree.
            let (caption, act) = if draft.approval.is_some() { ("Commit", 6) } else { ("Save", 1) };
            if crate::dialogs::column_button(ui, crate::kit::cmd(caption))
.on_hover_text(tr("Keep these checks and targets with the project"))
.clicked()
            {
                action = act;
            }
        }
        if crate::dialogs::column_button(ui, crate::theme::main_button("Check Schedule", true)).clicked() {
            action = 2;
        }
        if crate::dialogs::column_button(ui, crate::kit::cmd("Default")).clicked() {
            action = 3;
        }
        if crate::dialogs::column_button(ui, crate::kit::cmd("Help")).clicked() {
            action = 5;
        }
        crate::kit::row(ui, |ui| {
            ui.label(egui::RichText::new(tr("Use Check Schedule Parameters from")).family(crate::theme::semibold_family()));
            ui.add_space(crate::layout::SP_MD);
            crate::compat_fields::shown_field(ui, &project, "Use Check Schedule Parameters from", 300.);
        });
        egui::ScrollArea::vertical()
.id_salt("check-schedule-options")
.max_height(380.)
.show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 20.;
                // On a phone held upright a check and its target stand in one line, and how long is long under them (31 Dec 2026: the
                // targets were out of sight).
                let upright = crate::kit::upright(ui);
                crate::layout::table_grid("check-schedule-grid").num_columns(if upright { 2 } else { 4 }).striped(true).min_row_height(26.)
.show(ui, |ui| {
                        if !upright {
                            ui.label("");
                            ui.label("");
                        }
                        ui.label("");
                        crate::theme::strong(ui, tr("Target"));
                        ui.end_row();
                        for i in 0..LABELS.len() {
                            // On a phone the check's name; what it looks for is under the finger.
                            let whole = word(LABELS[i]);
                            let (name, looks_for) = whole.split_once(" - ").unwrap_or((&*whole, ""));
                            let short = if crate::kit::in_bar(ui) { name.to_owned() } else { whole.to_string() };
                            // A long name goes on in the next line there, so that the target beside it stays whole.
                            if upright { ui.vertical(|ui| { ui.set_max_width(190.); ui.checkbox(&mut settings.enabled[i], short) }).inner } else { ui.checkbox(&mut settings.enabled[i], short) }.on_hover_text(&*whole);
                            let sign = match i { 4 | 13 => ">", _ => "<" };
                            if upright { target_box(ui, sign, &mut settings.targets[i], NAMES[i], if i == 13 { "" } else { "%" }); ui.end_row(); }
                            let threshold = match i {
                                3 => Some(&mut settings.long_lag),
                                7 => Some(&mut settings.large_float),
                                9 => Some(&mut settings.large_duration),
                                _ => None,
                            };
                            if upright && threshold.is_some() {
                                ui.scope(|ui| { ui.set_max_width(165.); ui.add(egui::Label::new(egui::RichText::new(looks_for).color(crate::theme::SECONDARY)).wrap()); });
                            }
                            match threshold {
                                Some(threshold) => {
                                    ui.add(egui::TextEdit::singleline(threshold).cell_width(80.).horizontal_align(egui::Align::RIGHT))
.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::TextInput, true, trs(format!("{} threshold", NAMES[i]))));
                                    if upright { ui.end_row(); }
                                }
                                None if upright => {}
                                None => {
                                    ui.label("");
                                }
                            }
                            if upright { continue; }
                            ui.label(sign);
                            target_box(ui, "", &mut settings.targets[i], NAMES[i], if i == 13 { "" } else { "%" });
                            ui.end_row();
                        }
                        for (index, name) in DANGLING_NAMES.into_iter().enumerate() {
                            if upright { ui.vertical(|ui| { ui.set_max_width(190.); ui.checkbox(&mut settings.dangling.enabled[index], word(name)) }); } else { ui.checkbox(&mut settings.dangling.enabled[index], word(name)); }
                            if !upright {
                                ui.label("");
                                ui.label("<");
                            }
                            target_box(ui, if upright { "<" } else { "" }, &mut settings.dangling.targets[index], name, "%");
                            ui.end_row();
                        }
                    });
            });
        ui.add_space(crate::layout::SP_SM);
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("Save Report To"));
            crate::file_picker::path_box(ui, &mut settings.report_path, crate::file_picker::Kind::Save, "Save Report To", 420.).labelled_by(label.id);
        });
        ui.checkbox(&mut settings.overwrite, tr("Overwrite Existing"));
        if draft.approval.is_some() {
            ui.label(trs(format!("Review the settings for {}. Commit keeps them with the project if it has not changed since Save.", draft.project)));
        }
        if action == 5 {
            draft.help_open = !draft.help_open;
        }
        if draft.help_open {
            ui.label(tr("Select checks and set their targets and thresholds. Check Schedule runs the report. Enter a filename to create a report file. Preview and commit the settings to save them for this project."));
        }
        if action == 3 {
            let path = std::mem::take(&mut settings.report_path);
            let overwrite = settings.overwrite;
            *settings = Settings::default();
            settings.report_path = path;
            settings.overwrite = overwrite;
            return (false, None, None);
        }
        if action == 4 {
            return (true, None, None);
        }
        if action == 0 || action == 5 {
            return (false, None, None);
        }
        let result = (|| {
            let s = self.session.as_ref().ok_or("No project is open")?;
            if s.document().input.project.id != draft.project {
                return Err("Project changed; reopen Check Schedule".into());
            }
            let shared = self.lan.active();
            sam_commands::validate_check_schedule(settings, &s.document().input.calendar)?;
            if action == 1 || action == 6 {
                if shared || s.revision() == 0 || s.revision() != draft.revision {
                    return Err("Reopen Check Schedule on the current saved local revision.".into());
                }
                let store = self.store.as_mut().ok_or("No workspace is open")?;
                let version = draft.version.as_deref();
                if action == 1 {
                    draft.approval = Some(store.preview_check_schedule_settings(
                        &draft.project, draft.revision, version, settings,
)?);
                } else {
                    let approval = draft.approval.take().ok_or("Preview settings before committing.")?;
                    draft.version = Some(store.commit_check_schedule_settings(
                        &draft.project, draft.revision, version, settings, &approval,
)?);
                }
                return Ok(None);
            }
            let session = self.session.as_ref().ok_or("No project is open")?;
            let rows = sam_commands::check_schedule_report(session.state(), settings)?;
            let basis = if session.state().calculation.is_some() {
                "Scheduler calculation"
            } else {
                "Dates from the imported file"
            };
            let mut text = format!(
                "Check Schedule\nProject: {}\nData date: {}\nDate basis: {}\n\n",
                session.document().name,
                session.document().input.project.data_date,
                basis
);
            // The same notes the command line, server and agent give (for example: no baseline assigned).
            for note in sam_commands::check_schedule_notes(session.state()) {
                text.push_str(&format!("Note: {note}\n\n"));
            }
            for row in &rows {
                if let Some(reason) = &row.unavailable {
                    text.push_str(&format!("{}: N/A. {reason}\n", row.name));
                    continue;
                }
                let percentage = row
.percentage
.map(|p| {
                        if row.name == "BEI" {
                            format!("{:.2}", p / 100.0)
                        } else {
                            format!("{p:.2}%")
                        }
                    })
.unwrap_or_else(|| "N/A".into());
                let target = if row.target.is_empty() {
                    String::new()
                } else {
                    format!(
                        "{} {}{}",
                        row.direction,
                        row.target,
                        if row.name == "BEI" { "" } else { "%" }
)
                };
                text.push_str(&format!(
                    "{}: {} / {} ({})    Target: {}    {}\n",
                    row.name,
                    row.count,
                    row.total,
                    percentage,
                    target,
                    match row.passes {
                        Some(true) => "PASS",
                        Some(false) => "FAIL",
                        None => "N/A",
                    }
));
            }
            // Each finding by activity, as the standard detail tables list them. View > Check Schedule
            // lists the same activities in the Activities view.
            for row in rows.iter().filter(|r| !r.failing_activities.is_empty()) {
                text.push_str(&format!("\n{} findings:\n", row.name));
                for id in &row.failing_activities {
                    let name = session.document().activity_names.get(id).map(String::as_str).unwrap_or("");
                    text.push_str(&format!("  {id}  {name}\n"));
                }
            }
            let path = if settings.report_path.trim().is_empty() {
                String::new()
            } else {
                // A file the browser downloads under an.html name is an HTML page, so it opens as one.
                let page = settings.report_path.trim().to_ascii_lowercase();
                let bytes = if crate::app::in_tryout() && (page.ends_with(".html") || page.ends_with(".htm")) {
                    crate::schedule_window::report_html(&text).into_bytes()
                } else {
                    text.clone().into_bytes()
                };
                write_report(Path::new(settings.report_path.trim()), settings.overwrite, &bytes)?.display().to_string()
            };
            Ok(Some(Dialog::CheckScheduleReport { path, text }))
        })();
        match result {
            Ok(Some(report)) => (true, Some(report), None),
            Ok(None) if action == 1 => (false, None, None),
            Ok(None) => (true, None, Some(Ok("Check Schedule settings saved".into()))),
            Err(e) => (false, None, Some(Err(e))),
        }
    }
}

fn write_report(path: &Path, overwrite: bool, bytes: &[u8]) -> Result<PathBuf, String> {
    // r19: the window shows Overwrite Existing again (r18 pass 11, the reference's window), so the box does what it says: ticked replaces
    // the file at the path; cleared writes the report beside it as a new file (the Run 7 N36 behaviour).
    if overwrite && path.is_file() {
        crate::files::write_io(path, bytes).map_err(|e| format!("Cannot write report: {e}"))?;
        return Ok(path.to_path_buf());
    }
    let target = if !path.exists() {
        path.to_path_buf()
    } else {
        let stamp = sam_domain::clock::system_time_now()
.duration_since(std::time::UNIX_EPOCH)
.map_err(|e| format!("Cannot determine report timestamp: {e}"))?
.as_secs();
        let stem = path
.file_stem()
.and_then(|s| s.to_str())
.ok_or("Invalid report filename")?;
        let extension = path
.extension()
.and_then(|s| s.to_str())
.map(|s| format!(".{s}"))
.unwrap_or_default();
        let mut i = 0;
        loop {
            let suffix = if i == 0 {
                String::new()
            } else {
                format!("-{i}")
            };
            let candidate = path.with_file_name(format!("{stem}-{stamp}{suffix}{extension}"));
            if !candidate.exists() {
                break candidate;
            }
            i += 1;
        }
    };
    crate::files::write_new(&target, bytes)?;
    Ok(target)
}
