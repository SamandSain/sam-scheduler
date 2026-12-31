use crate::lang::{told, tr, trs};
use crate::{app::App, theme::CRITICAL};
use eframe::egui;
use sam_commands::{
    Session, lan::GroupLevelingReview, leveling_group::{self, OptionsRequest},
    project_group::ExpectedProject,
};
use sam_domain::leveling::{
    ActivityPriority, GroupLevelingMember, GroupLevelingProposal, GroupLevelingRequest, LevelingReport,
    SavedLevelingOptions,
};
use std::{collections::BTreeMap, path::Path};

#[derive(Debug)]
enum Preview {
    Local(Box<GroupLevelingProposal>),
    Shared(Box<GroupLevelingReview>),
}

impl Preview {
    fn request(&self) -> &GroupLevelingRequest {
        match self {
            Self::Local(value) => &value.request,
            Self::Shared(value) => &value.request,
        }
    }

    fn reports(&self) -> &BTreeMap<String, LevelingReport> {
        match self {
            Self::Local(value) => &value.reports,
            Self::Shared(value) => &value.reports,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Draft {
    source: String,
    priorities: BTreeMap<(String, String), String>,
    mappings: BTreeMap<(String, String), String>,
    preview: Option<Preview>,
    backup: String,
    source_edited: bool,
    close_after_save: bool,
    /// Level's minimum float in working hours, as typed. Until it is edited it follows the chosen
    /// source's saved settings and a save leaves the source's value as it is.
    min_float: String,
    min_float_edited: bool,
}

/// The saved minimum float as the field shows it, in whole hours with "h" ("0h" when none is reserved;
/// fmtsweep).
pub(crate) fn min_float_text(options: Option<&SavedLevelingOptions>) -> String {
    crate::leveling::min_float_shown(options.and_then(|o| o.minimum_preserved_float_hours).unwrap_or(0))
}

/// Parses the minimum float field as the Level dialog does: blank, or a duration in whole working hours.
pub(crate) fn parse_min_float(text: &str) -> Result<u32, String> {
    crate::leveling::parse_min_float(text)
}

fn sessions(app: &App) -> Vec<&Session> {
    let mut members: Vec<_> = app.session.iter().chain(app.open_projects.other.values()).collect();
    members.sort_by(|a, b| project(a).cmp(project(b)));
    members
}

fn project(s: &Session) -> &str {
    &s.document().input.project.id
}

fn settings<'a>(members: &[&'a Session]) -> Option<&'a SavedLevelingOptions> {
    let options = members.first()?.state().leveling_options.as_ref()?;
    let group = options.open_group.as_ref()?;
    if group.member_ids.iter().map(String::as_str).eq(members.iter().map(|s| project(s)))
        && members.iter().all(|s| s.state().leveling_options.as_ref() == Some(options))
    {
        Some(options)
    } else {
        None
    }
}

fn accepted<'a>(members: &[&'a Session]) -> Option<&'a GroupLevelingProposal> {
    let proposal = members.first()?.state().accepted_leveling.as_ref()?.proposal.open_group.as_deref()?;
    if proposal.inputs.len() == members.len() && members.iter().all(|s| {
        s.state().accepted_leveling.as_ref().and_then(|a| a.proposal.open_group.as_deref()).is_some_and(|group| {
            group.guard_source_sha256 == proposal.guard_source_sha256
                && group.request == proposal.request
                && group.inputs.iter().map(|input| (&input.project_id, &input.state_sha256))
.eq(proposal.inputs.iter().map(|input| (&input.project_id, &input.state_sha256)))
        })
    }) {
        Some(proposal)
    } else {
        None
    }
}

impl Draft {
    pub(crate) fn new(app: &App) -> Self {
        let members = sessions(app);
        let source = settings(&members).and_then(|options| options.open_group.as_ref())
.map(|group| group.options_from.clone())
.unwrap_or_else(|| app.selected_project.clone());
        let folder = app.workspace_path.parent().unwrap_or(Path::new("."));
        let revision = app.session.as_ref().map_or(0, Session::revision);
        let mut draft = Self {
            source,
            priorities: BTreeMap::new(),
            mappings: BTreeMap::new(),
            preview: None,
            backup: folder.join(format!("before-group-level-r{revision}.db")).display().to_string(),
            source_edited: false,
            close_after_save: false,
            min_float: min_float_text(settings(&members)),
            min_float_edited: false,
        };
        if let Some(group) = accepted(&members) {
            for member in &group.request.projects {
                for priority in &member.priorities {
                    draft.priorities.insert((member.project_id.clone(), priority.activity_id.clone()), priority.priority.to_string());
                }
                for (local, shared) in &member.shared_resource_ids {
                    draft.mappings.insert((member.project_id.clone(), local.clone()), shared.clone());
                }
            }
        }
        draft
    }

    pub(crate) fn receive_preview(&mut self, review: GroupLevelingReview) {
        self.preview = Some(Preview::Shared(Box::new(review)));
    }

    pub(crate) fn discard_preview(&mut self) {
        self.preview = None;
    }

    pub(crate) fn finish_settings_save(&mut self, saved: bool) -> bool {
        let close = std::mem::take(&mut self.close_after_save);
        if saved {
            self.source_edited = false;
            self.min_float_edited = false;
        }
        saved && close
    }

    fn request(&self, members: &[&Session]) -> Result<GroupLevelingRequest, String> {
        let projects = members.iter().map(|s| {
            let project_id = project(s).to_owned();
            let priorities = s.document().input.activities.iter().map(|activity| {
                let key = (project_id.clone(), activity.id.clone());
                let priority = self.priorities.get(&key).map_or(Ok(0), |value| value.parse::<i32>())
.map_err(|_| format!("Priority for {project_id} / {} must be a signed whole number.", activity.id))?;
                Ok(ActivityPriority { activity_id: activity.id.clone(), priority })
            }).collect::<Result<Vec<_>, String>>()?;
            let shared_resource_ids = sam_commands::resource_copy::view_directory(s.document()).iter().filter_map(|resource| {
                self.mappings.get(&(project_id.clone(), resource.id.clone()))
.map(|value| value.trim()).filter(|value| !value.is_empty())
.map(|value| (resource.id.clone(), value.to_owned()))
            }).collect();
            Ok(GroupLevelingMember { project_id, revision: s.revision(), priorities, shared_resource_ids })
        }).collect::<Result<Vec<_>, String>>()?;
        Ok(GroupLevelingRequest { projects })
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        let members = sessions(app);
        if members.len() < 2 {
            return (true, None);
        }
        if self.preview.as_ref().is_some_and(|value| {
            !value.request().projects.iter().map(|m| (m.project_id.as_str(), m.revision))
.eq(members.iter().map(|s| (project(s), s.revision())))
        }) {
            self.preview = None;
        }
        let busy = app.lan.busy();
        let shared = app.lan.group_active();
        let dirty = app.dirty();
        let writable = !busy && !dirty && (!shared || app.lan.group_editable());
        let saved = settings(&members).and_then(|options| options.open_group.as_ref());
        let source_saved = saved.is_some_and(|group| group.options_from == self.source);
        let mut changed = false;
        let mut action = None;
        crate::theme::heading(ui, "Level Resources");
        if busy {
            ui.label(tr("Waiting for the shared workspace…"));
        } else if dirty {
            ui.label(tr("Commit or discard the open project changes before leveling."));
        } else if shared && !writable {
            ui.label(tr("Refresh the group to check Editor access. Saved results can be viewed here."));
        }
        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 160.).max(180.))
.show(ui, |ui| {
                ui.add_enabled_ui(writable, |ui| {
                    crate::layout::button_strip(ui, |ui| {
                        let label = ui.label(tr("Use scheduling options from"));
                        let before = self.source.clone();
                        egui::ComboBox::from_id_salt("level-settings-source").selected_text(&self.source).show_ui(ui, |ui| {
                            for s in &members {
                                ui.selectable_value(&mut self.source, project(s).to_owned(), project(s));
                            }
                        }).response.labelled_by(label.id);
                        self.source_edited |= before != self.source;
                        changed |= before != self.source;
                        if crate::dialogs::side_button(ui, !source_saved || changed, crate::kit::cmd("Save Settings").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                            action = Some(Action::Save { close: false });
                        }
                    });
                    let source_options = members.iter().find(|s| project(s) == self.source)
.and_then(|session| session.state().leveling_options.as_ref());
                    if !self.min_float_edited {
                        self.min_float = min_float_text(source_options);
                    }
                    if let Some(options) = source_options {
                        let mut line = if options.within_total_float {
                            format!("Within total float · {}% max overallocation", options.overallocation_percent)
                        } else {
                            "Unrestricted leveling".into()
                        };
                        if let Some(hours) = options.minimum_preserved_float_hours.filter(|h| *h > 0) {
                            line.push_str(&format!(" · {} minimum float", crate::rate_display::whole_hours(hours)));
                        }
                        ui.small(told(line));
                    }
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label(tr("Preserve minimum float when leveling"));
                        let edit = ui.add(egui::TextEdit::singleline(&mut self.min_float).desired_width(64.))
.labelled_by(label.id)
.on_hover_text(tr("Total Float every delayed activity keeps. Needs Level settings that are within total float."));
                        if edit.changed() {
                            self.min_float_edited = true;
                            self.source_edited = true;
                            changed = true;
                        }
                    });
                    egui::CollapsingHeader::new(tr("Shared resource IDs")).show(ui, |ui| {
                        for s in &members {
                            for resource in &sam_commands::resource_copy::view_directory(s.document()) {
                                crate::kit::row(ui, |ui| {
                                    let label = ui.label(trs(format!("{} / {} shared ID", project(s), resource.id)));
                                    let value = self.mappings.entry((project(s).to_owned(), resource.id.clone())).or_default();
                                    changed |= ui.add(egui::TextEdit::singleline(value).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)))
.labelled_by(label.id).changed();
                                });
                            }
                        }
                    });
                    egui::CollapsingHeader::new(tr("Activity priorities")).show(ui, |ui| {
                        if ui.add(crate::kit::cmd("Fill from project priorities")).clicked() {
                            for s in &members {
                                let priority = sam_domain::project_record::effective(s.document()).leveling_priority.to_string();
                                for activity in &s.document().input.activities {
                                    self.priorities.insert((project(s).to_owned(), activity.id.clone()), priority.clone());
                                }
                            }
                            changed = true;
                        }
                        for s in &members {
                            for activity in &s.document().input.activities {
                                crate::kit::row(ui, |ui| {
                                    let label = ui.label(trs(format!("{} / {} priority", project(s), activity.id)));
                                    let value = self.priorities.entry((project(s).to_owned(), activity.id.clone()))
.or_insert_with(|| "0".into());
                                    changed |= ui.add(egui::TextEdit::singleline(value).desired_width(64.))
.labelled_by(label.id).changed();
                                });
                            }
                        }
                    });
                });
                if changed {
                    self.preview = None;
                }
                if let Some(preview) = &self.preview {
                    crate::theme::heading(ui, "Level preview");
                    show_reports(ui, preview.reports());
                    if !shared {
                        let label = ui.label(tr("New group backup path"));
                        crate::file_picker::path_box(ui, &mut self.backup, crate::file_picker::Kind::Save, "New group backup path", 420.).labelled_by(label.id);
                    }
                } else if let Some(group) = accepted(&members) {
                    crate::theme::heading(ui, "Accepted group scenario");
                    show_reports(ui, &group.reports);
                }
            });
        let ready = source_saved && !changed;
        let close = crate::layout::button_strip(ui, |ui| {
            if crate::dialogs::side_button(ui, !busy && !dirty, crate::kit::cmd("Refresh group").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                action = Some(Action::Refresh);
            }
            if crate::dialogs::side_button(ui, writable && ready, crate::kit::cmd("Preview Level").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                action = Some(Action::Preview);
            }
            if crate::dialogs::side_button(ui, writable && self.preview.is_some(), crate::kit::cmd("Accept and Commit").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                action = Some(Action::Accept);
            }
            crate::dialogs::side_button(ui, !busy, crate::kit::cmd("Close").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked()
        }).inner;
        if close && writable && self.source_edited && !ready {
            action = Some(Action::Save { close: true });
        }
        if let Some(action) = action {
            let close_after_local_save = !shared && matches!(action, Action::Save { close: true });
            let result = self.run(app, ui.ctx(), action);
            return (close_after_local_save && result.is_ok(), Some(result));
        }
        (close, None)
    }

    fn run(&mut self, app: &mut App, ctx: &egui::Context, action: Action) -> Result<String, String> {
        let shared = app.lan.group_active();
        let ids = app.open_group_ids();
        match action {
            Action::Refresh => {
                self.preview = None;
                if shared {
                    app.start_group_refresh(ctx)?;
                    return Ok("Refreshing the shared Level group…".into());
                }
                app.reload_project_group(&ids)?;
                let _ = app.refresh_projects();
                Ok("Level group refreshed.".into())
            }
            Action::Save { close } => {
                let request = OptionsRequest {
                    projects: sessions(app).iter().map(|s| ExpectedProject { id: project(s).into(), revision: s.revision() }).collect(),
                    options_from: self.source.clone(),
                    minimum_preserved_float_hours: if self.min_float_edited { Some(parse_min_float(&self.min_float)?) } else { None },
                };
                self.preview = None;
                if shared {
                    app.start_group_level_options(ctx, request)?;
                    self.close_after_save = close;
                    return Ok("Saving shared Level settings…".into());
                }
                leveling_group::save_options(app.store.as_mut().ok_or("No workspace")?, request)?;
                app.reload_project_group(&ids).map_err(|e| format!("Level settings were saved. Refresh could not reopen the group. {e}"))?;
                let _ = app.refresh_projects();
                self.source_edited = false;
                self.min_float_edited = false;
                Ok("Level settings saved.".into())
            }
            Action::Preview => {
                let request = self.request(&sessions(app))?;
                self.preview = None;
                if shared {
                    app.start_group_level_preview(ctx, request)?;
                    return Ok("Preparing the shared Level preview…".into());
                }
                let proposal = leveling_group::prepare_leveling(app.store.as_ref().ok_or("No workspace")?, request)?;
                self.preview = Some(Preview::Local(Box::new(proposal)));
                Ok("Group Level preview ready.".into())
            }
            Action::Accept => match self.preview.take().ok_or("Preview the group before acceptance.")? {
                Preview::Shared(review) => {
                    app.start_group_level_accept(ctx, review.confirmation()?)?;
                    Ok("Accepting the shared Level group…".into())
                }
                Preview::Local(proposal) => {
                    leveling_group::accept_leveling(app.store.as_mut().ok_or("No workspace")?, *proposal, Path::new(&self.backup))?;
                    app.reload_project_group(&ids).map_err(|e| format!("Group Level was accepted. Refresh could not reopen the group. {e}"))?;
                    let _ = app.refresh_projects();
                    Ok("Group Level accepted.".into())
                }
            },
        }
    }
}

enum Action { Refresh, Save { close: bool }, Preview, Accept }

fn show_reports(ui: &mut egui::Ui, reports: &BTreeMap<String, LevelingReport>) {
    for (project, report) in reports {
        ui.label(trs(format!("{project} · Data Date {}", crate::gantt::display_date_time(&report.data_date, false))));
        for row in &report.material_assignments_not_leveled {
            ui.label(trs(format!("{} / {} · Material quantity excluded from leveling", row.activity_id, row.resource_id)));
        }
    }
    crate::layout::table_grid("group-level-results").striped(true).show(ui, |ui| {
        for heading in ["Project / activity", "CPM start / finish", "Level start / finish", "Late start / finish", "Float hours", "Result"] {
            crate::theme::strong(ui, told(heading));
        }
        ui.end_row();
        for (project, report) in reports {
            for row in &report.activities {
                ui.label(format!("{project}\n{}", row.activity_id))
.on_hover_text(trs(format!("Priority {} · Placement {}", row.priority, row.placement_order)));
                // Dates in the user's Dates format (fmtsweep).
                let d = crate::rate_display::date_time;
                ui.label(format!("{}\n{}", d(&row.baseline_start), d(&row.baseline_finish)));
                ui.label(format!("{}\n{}", d(&row.proposed_start), d(&row.proposed_finish)));
                ui.label(format!("{}\n{}", row.late_start.as_deref().map_or_else(|| "—".into(), d), row.late_finish.as_deref().map_or_else(|| "—".into(), d)));
                // Total float in the user's Duration Format (fmtsweep).
                let hours = |value: Option<i64>| value.map_or_else(|| "—".into(), |h| crate::rate_display::duration_minutes(h * 60));
                ui.label(trs(format!("CPM {}\nLevel {}", hours(row.total_float_hours), hours(row.leveled_total_float_hours))));
                if report.unable_to_level.contains(&row.activity_id) {
                    ui.colored_label(CRITICAL, tr("Unable to level"));
                } else if report.overallocated_within_float.contains(&row.activity_id) {
                    ui.label(tr("Overallocated within float"));
                } else if row.delay_elapsed_hours != 0 {
                    let label = ui.label(trs(format!("{} elapsed h delay", row.delay_elapsed_hours)));
                    if let Some(delay) = &row.delay {
                        label.on_hover_text(trs(format!("Predecessor {} elapsed h · Resource {} elapsed h",
                            delay.predecessor_elapsed_hours, delay.resource_elapsed_hours)));
                    }
                } else {
                    ui.label("—");
                }
                ui.end_row();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{min_float_text, parse_min_float};
    use sam_domain::leveling::SavedLevelingOptions;

    fn options(hours: Option<u32>) -> SavedLevelingOptions {
        SavedLevelingOptions {
            within_total_float: true,
            overallocation_percent: "0".into(),
            open_group: None,
            minimum_preserved_float_hours: hours,
            preserve_scheduled_dates: None,
        }
    }

    #[test]
    fn the_minimum_float_field_reads_blank_as_none_and_refuses_anything_but_whole_hours() {
        assert_eq!(parse_min_float(""), Ok(0));
        // A bare number is in the user's Duration Format (Day by default, fmtsweep).
        assert_eq!(parse_min_float(" 16 "), Ok(128));
        assert!(parse_min_float("-1").is_err() && parse_min_float("1.5h").is_err() && parse_min_float("x").is_err());
    }

    #[test]
    fn the_field_shows_the_saved_value_or_zero() {
        assert_eq!(min_float_text(None), "0h");
        assert_eq!(min_float_text(Some(&options(None))), "0h");
        assert_eq!(min_float_text(Some(&options(Some(24)))), "24h");
    }
}
