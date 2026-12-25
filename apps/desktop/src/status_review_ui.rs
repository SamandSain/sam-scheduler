//! Tools > Approvals > Status Updates: review Team Member status updates
//! in an EPPM database, with the Reject Status Updates and Override Status Updates dialogs.
//!
//! As the standard help describes the workflow: choose projects, group the cards by
//! project, resource or review, view Pending, Held or Rejected updates, read each card's changed
//! fields, discussion and reviewers, select cards and Approve, Reject (with an optional comment),
//! Hold, Remove Hold or Override the submitted values. Every decision is a reviewed Preview, then
//! a Commit of exactly that Preview, and needs the confirmation that the company agreed to direct
//! EPPM database writes. Original SAM layout; the standard controls and defaults are unverified.
//! SAM sends no email: The standard "Notify Team Member by Email" is shown disabled.

use crate::lang::{told, tr, trs};
use crate::eppm_ui::{alias_book_path, with_database};
use eframe::egui;
use sam_commands::eppm::{
    alias::{Alias, AliasBook},
    status_review::{self, Decision, Grouping, State, StatusUpdate},
    views::DirectWrites,
    ProviderKind,
};
use sam_commands::compat_database::{Evaluation, Plan};
use sam_domain::admin_preferences::CompatCoreWrites;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::mpsc,
};

fn utc_now() -> String {
    let seconds = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    chrono::DateTime::from_timestamp(seconds, 0).map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

enum Outcome {
    Loaded { updates: Vec<StatusUpdate>, reviewer: i64 },
    Reviewed { committed: bool, plan: Plan, result: Result<Evaluation, String> },
}

enum Job {
    Load { projects: Vec<i64>, reviewer: String },
    Preview(Plan),
    Commit(Plan, String),
}

/// The Reject or Override sub-dialog.
enum Editor {
    Reject { reason: String },
    Override { values: BTreeMap<(i64, i64), BTreeMap<String, String>> },
}

#[derive(Default)]
pub(crate) struct StatusUpdates {
    aliases: Vec<Alias>,
    alias: Option<String>,
    secret: String,
    reviewer: String,
    reviewer_id: Option<i64>,
    projects: String,
    grouping: Option<Grouping>,
    view: Option<State>,
    updates: Vec<StatusUpdate>,
    selected: BTreeSet<(i64, i64)>,
    editor: Option<Editor>,
    agreed: bool,
    /// The workspace's core-write setting: an Approve writes TASK.
    core_writes: CompatCoreWrites,
    reviewed: Option<(Plan, Evaluation)>,
    pending: Option<mpsc::Receiver<Result<Outcome, String>>>,
    message: Option<String>,
    error: Option<String>,
}

impl fmt::Debug for StatusUpdates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StatusUpdates").finish_non_exhaustive()
    }
}

impl StatusUpdates {
    pub(crate) fn new(workspace: &std::path::Path) -> Self {
        let mut dialog = Self { grouping: Some(Grouping::Project), view: Some(State::Pending), ..Self::default() };
        // An Approve writes the activity, a core table: it follows this workspace's Admin Preferences (off by default).
        if workspace.is_file()
            && let Ok(preferences) = sam_storage::Workspace::open_read_only(workspace).and_then(|db| db.admin_preferences())
        {
            dialog.core_writes = preferences.settings.compat_core_writes;
        }
        match alias_book_path().as_deref().map(AliasBook::load) {
            Some(Ok(book)) => dialog.aliases = book.aliases.into_iter().filter(|alias| alias.provider == ProviderKind::Database).collect(),
            Some(Err(error)) => dialog.error = Some(error),
            None => dialog.error = Some("SAM's settings folder could not be found, so no EPPM aliases can be read.".into()),
        }
        if dialog.aliases.is_empty() && dialog.error.is_none() {
            dialog.error = Some("Add an EPPM database alias in Admin > EPPM Connections first.".into());
        }
        dialog
    }

    fn alias(&self) -> Option<Alias> {
        self.alias.as_deref().and_then(|name| self.aliases.iter().find(|alias| alias.name == name)).cloned()
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        self.receive();
        crate::theme::heading(ui, "Status Updates");
        ui.small(status_review::RELEASE_SCOPE);
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            self.connection(ui);
            if !self.updates.is_empty() || self.reviewer_id.is_some() {
                crate::kit::rule(ui);
                self.toolbar(ui);
                self.cards(ui);
                self.actions(ui);
            }
        });
        if self.pending.is_some() {
            ui.spinner();
        }
        if let Some(message) = &self.message {
            ui.label(told(message));
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, told(error));
        }
        crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked()
    }

    fn connection(&mut self, ui: &mut egui::Ui) {
        crate::layout::form_grid("status-updates-connection").num_columns(2).show(ui, |ui| {
            ui.label(tr("EPPM database"));
            egui::ComboBox::from_id_salt("status-updates-alias").selected_text(self.alias.clone().unwrap_or_else(|| "Choose an alias".into())).show_ui(ui, |ui| {
                for alias in &self.aliases {
                    ui.selectable_value(&mut self.alias, Some(alias.name.clone()), &alias.name);
                }
            }).response.accessible_name(tr("EPPM database"));
            ui.end_row();
            ui.label(tr("Password"));
            let _ = ui.add(egui::TextEdit::singleline(&mut self.secret).password(true).hint_text(tr("not saved"))).accessible_name(tr("Password"));
            ui.end_row();
            ui.label(tr("Reviewer (source login)"));
            ui.add(egui::TextEdit::singleline(&mut self.reviewer)).accessible_name(tr("Reviewer (source login)"));
            ui.end_row();
            ui.label(tr("Projects"));
            ui.add(egui::TextEdit::singleline(&mut self.projects).hint_text(tr("project IDs (proj_id), comma separated"))).accessible_name(tr("Projects"));
            ui.end_row();
        });
        let projects: Result<Vec<i64>, _> = self.projects.split(',').map(str::trim).filter(|p| !p.is_empty()).map(str::parse).collect();
        let ready = self.alias.is_some() && !self.reviewer.trim().is_empty() && projects.as_ref().is_ok_and(|p| !p.is_empty());
        if ui.add_enabled(ready, crate::kit::cmd("Load Status Updates")).clicked()
            && let Ok(projects) = projects
        {
            self.start(ui.ctx(), Job::Load { projects, reviewer: self.reviewer.trim().to_owned() });
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(tr("Group By"));
            let label = match self.grouping {
                Some(Grouping::Resource) => "Resource",
                Some(Grouping::Review) => "Review",
                _ => "Project",
            };
            egui::ComboBox::from_id_salt("status-updates-group").selected_text(told(label)).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.grouping, Some(Grouping::Project), tr("Project"));
                ui.selectable_value(&mut self.grouping, Some(Grouping::Resource), tr("Resource"));
                ui.selectable_value(&mut self.grouping, Some(Grouping::Review), tr("Review"));
            }).response.accessible_name(tr("Group by"));
            crate::kit::rule(ui);
            for (state, label) in [(State::Pending, "Pending"), (State::Held, "Held"), (State::Rejected, "Rejected")] {
                if ui.radio_value(&mut self.view, Some(state), told(label)).changed() {
                    self.selected.clear();
                    self.editor = None;
                    self.reviewed = None;
                }
            }
        });
    }

    fn cards(&mut self, ui: &mut egui::Ui) {
        let view = self.view.unwrap_or(State::Pending);
        let grouping = self.grouping.unwrap_or(Grouping::Project);
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, update) in self.updates.iter().enumerate().filter(|(_, update)| update.state == view) {
            groups.entry(status_review::group(update, grouping)).or_default().push(index);
        }
        if groups.is_empty() {
            ui.label(trs(format!("No {} status updates for these projects.", format!("{view:?}").to_lowercase())));
            return;
        }
        egui::ScrollArea::vertical().id_salt("status-update-cards").max_height(360.).show(ui, |ui| {
            for (group, indexes) in groups {
                crate::theme::strong(ui, group);
                for index in indexes {
                    let update = &self.updates[index];
                    let id = (update.transaction_id, update.task_id);
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        let mut checked = self.selected.contains(&id);
                        let title = format!("{} · {}", update.activity_id, update.activity_name);
                        if ui.checkbox(&mut checked, told(title)).changed() {
                            if checked {
                                self.selected.insert(id);
                            } else {
                                self.selected.remove(&id);
                            }
                            self.reviewed = None;
                        }
                        ui.small(trs(format!(
                            "Submitted by {} on {}{}",
                            update.submitted_by.as_deref().unwrap_or("unknown"),
                            update.submitted_date.as_deref().unwrap_or("unknown date"),
                            if update.overridden { " · overridden" } else { "" }
)));
                        crate::layout::table_grid(("status-update-fields", id)).striped(true).show(ui, |ui| {
                            crate::theme::strong(ui, tr("Field"));
                            crate::theme::strong(ui, tr("Current"));
                            crate::theme::strong(ui, tr("Submitted"));
                            crate::theme::strong(ui, tr("Override"));
                            ui.end_row();
                            for change in &update.changes {
                                ui.label(change.field);
                                ui.label(change.current.as_deref().unwrap_or(""));
                                ui.label(change.submitted.as_deref().unwrap_or(""));
                                ui.label(change.overridden.as_deref().unwrap_or(""));
                                ui.end_row();
                            }
                        });
                        ui.collapsing(tr("View More"), |ui| {
                            ui.label(trs(format!("Reviewers: {}", if update.reviewers.is_empty() { "none assigned".into() } else { update.reviewers.join(", ") })));
                            if let (Some(by), Some(date)) = (&update.rejected_by, &update.rejected_date) {
                                ui.label(trs(format!("Rejected by {by} on {}", crate::rate_display::date_time(date))));
                            }
                            if let Some(date) = &update.held_date {
                                ui.label(trs(format!("Held since {}", crate::rate_display::date_time(date))));
                            }
                            if update.assignment_changes > 0 {
                                ui.label(trs(format!("{} assignment change(s) in this update (shown, not applied by SAM)", update.assignment_changes)));
                            }
                            ui.label(tr("Discussion"));
                            for comment in &update.discussion {
                                ui.small(format!(
                                    "{} {}: {}{}",
                                    comment.date.as_deref().unwrap_or(""),
                                    comment.user.as_deref().unwrap_or(""),
                                    comment.text.as_deref().unwrap_or(""),
                                    if comment.rejected { " (rejection)" } else { "" }
));
                            }
                        });
                    });
                }
            }
        });
    }

    fn chosen(&self) -> Vec<&StatusUpdate> {
        self.updates.iter().filter(|update| self.selected.contains(&(update.transaction_id, update.task_id))).collect()
    }

    fn actions(&mut self, ui: &mut egui::Ui) {
        let view = self.view.unwrap_or(State::Pending);
        let any = !self.selected.is_empty();
        ui.checkbox(&mut self.agreed, tr("The company agreed to direct EPPM database writes"))
.on_hover_text(tr("EPPM publishes no status-review service, so a decision writes the database directly"));
        if !self.core_writes.enabled {
            ui.small(tr("Approve also changes the activity in the enterprise database: it needs enterprise writes allowed in Admin Preferences and this database marked as a test database."));
        }
        let mut decision = None;
        ui.horizontal(|ui| {
            if matches!(view, State::Pending | State::Held) {
                if ui.add_enabled(any, crate::kit::cmd("Approve")).clicked() {
                    decision = Some(Decision::Approve);
                }
                if ui.add_enabled(any, crate::kit::cmd("Reject...")).clicked() {
                    self.editor = Some(Editor::Reject { reason: String::new() });
                }
                if ui.add_enabled(any, crate::kit::cmd("Override...")).clicked() {
                    let values = self
.chosen()
.iter()
.map(|update| {
                            let fields = update.changes.iter().map(|change| (change.field.to_owned(), change.effective().unwrap_or_default().to_owned())).collect();
                            ((update.transaction_id, update.task_id), fields)
                        })
.collect();
                    self.editor = Some(Editor::Override { values });
                }
            }
            if view == State::Pending && ui.add_enabled(any, crate::kit::cmd("Hold")).clicked() {
                decision = Some(Decision::Hold);
            }
            if view == State::Held && ui.add_enabled(any, crate::kit::cmd("Remove Hold")).clicked() {
                decision = Some(Decision::RemoveHold);
            }
        });
        match &mut self.editor {
            Some(Editor::Reject { reason }) => {
                let mut close = false;
                crate::layout::section(ui, "Reject Status Updates", |ui| {
                    ui.label(tr("Comment for the team member (kept in the activity's discussion; optional)"));
                    ui.text_edit_multiline(reason);
                    ui.horizontal(|ui| {
                        if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Reject"), crate::kit::cmd("Reject")).clicked() {
                            decision = Some(Decision::Reject { reason: Some(reason.clone()).filter(|r| !r.trim().is_empty()) });
                            close = true;
                        }
                        if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                if close {
                    self.editor = None;
                }
            }
            Some(Editor::Override { values }) => {
                let mut close = false;
                let mut overrides = None;
                crate::layout::section(ui, "Override Status Updates", |ui| {
                    for ((transaction, task), fields) in values.iter_mut() {
                        ui.label(trs(format!("Update {transaction}, activity {task}")));
                        crate::layout::form_grid(("override-fields", *transaction, *task)).show(ui, |ui| {
                            crate::theme::strong(ui, tr("Field"));
                            crate::theme::strong(ui, tr("New"));
                            ui.end_row();
                            for (field, value) in fields.iter_mut() {
                                ui.label(field.as_str());
                                ui.text_edit_singleline(value);
                                ui.end_row();
                            }
                        });
                    }
                    let mut notify = false;
                    ui.add_enabled(false, egui::Checkbox::new(&mut notify, tr("Notify Team Member by Email"))).on_disabled_hover_text(tr("SAM sends no email"));
                    ui.horizontal(|ui| {
                        if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Override"), crate::kit::cmd("Override")).clicked() {
                            overrides = Some(values.clone());
                            close = true;
                        }
                        if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
                if close {
                    self.editor = None;
                }
                if let Some(values) = overrides {
                    self.override_each(ui.ctx(), values);
                }
            }
            None => {}
        }
        if let Some(decision) = decision {
            self.decide(ui.ctx(), &decision, None);
        }
        if let Some((plan, evaluation)) = &self.reviewed {
            let (plan, digest) = (plan.clone(), evaluation.sha256.clone());
            ui.label(trs(format!("Preview: {} row(s) change.", evaluation.rows.len())));
            for row in &evaluation.rows {
                ui.small(format!("{:?} {} {:?}", row.operation, row.table, row.key));
            }
            if ui.add_enabled(self.agreed, crate::kit::cmd("Commit")).on_hover_text(tr("Writes exactly this Preview, or nothing")).clicked() {
                self.start(ui.ctx(), Job::Commit(plan, digest));
            }
        }
    }

    /// Override values differ per card, so each card's override is its own decision; they are
    /// reviewed together in one plan.
    fn override_each(&mut self, ctx: &egui::Context, values: BTreeMap<(i64, i64), BTreeMap<String, String>>) {
        let Some(reviewer) = self.reviewer_id else { return };
        let stamp = utc_now();
        let mut changes = Vec::new();
        for ((transaction, task), fields) in values {
            let Some(update) = self.updates.iter().find(|u| u.transaction_id == transaction && u.task_id == task) else { continue };
            let current: BTreeMap<String, String> = update.changes.iter().map(|c| (c.field.to_owned(), c.effective().unwrap_or_default().to_owned())).collect();
            let changed: BTreeMap<String, Option<String>> = fields
.into_iter()
.filter(|(field, value)| current.get(field) != Some(value))
.map(|(field, value)| (field, Some(value.trim().to_owned()).filter(|v| !v.is_empty())))
.collect();
            if changed.is_empty() {
                continue;
            }
            match status_review::plan(self.reviewer.trim(), reviewer, &stamp, &[update], &Decision::Override { values: changed }) {
                Ok(plan) => changes.extend(plan.changes),
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            }
        }
        if changes.is_empty() {
            self.message = Some("No value changed, so there is nothing to override.".into());
            return;
        }
        let plan = Plan { actor: self.reviewer.trim().to_owned(), stamp, changes };
        self.start(ctx, Job::Preview(plan));
    }

    fn decide(&mut self, ctx: &egui::Context, decision: &Decision, _note: Option<&str>) {
        let Some(reviewer) = self.reviewer_id else { return };
        let chosen = self.chosen();
        match status_review::plan(self.reviewer.trim(), reviewer, &utc_now(), &chosen, decision) {
            Ok(plan) => self.start(ctx, Job::Preview(plan)),
            Err(error) => self.error = Some(error),
        }
    }

    fn start(&mut self, ctx: &egui::Context, job: Job) {
        let Some(alias) = self.alias() else { return };
        self.error = None;
        self.message = None;
        if matches!(job, Job::Preview(_)) {
            self.reviewed = None;
        }
        let secret = self.secret.clone();
        let agreement = if self.agreed { DirectWrites::CompanyAgreed } else { DirectWrites::NotAgreed };
        let core = self.core_writes.clone();
        let task = crate::jobs::spawn("eppm-status-review", ctx, crate::jobs::job!(move {
            with_database(&alias, &secret, |provider| match job {
                Job::Load { projects, reviewer } => {
                    let reviewer = status_review::user_id(provider, &reviewer)?;
                    Ok(Outcome::Loaded { updates: status_review::queue(provider, &projects)?, reviewer })
                }
                Job::Preview(plan) => Ok(Outcome::Reviewed { committed: false, result: status_review::preview(provider, &plan, agreement, &core), plan }),
                Job::Commit(plan, digest) => Ok(Outcome::Reviewed { committed: true, result: status_review::commit(provider, &plan, &digest, agreement, &core), plan }),
            })
        }));
        match task {
            Ok(receive) => self.pending = Some(receive),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn receive(&mut self) {
        let Some(pending) = &self.pending else { return };
        match pending.try_recv() {
            Ok(Ok(Outcome::Loaded { updates, reviewer })) => {
                self.message = Some(format!("{} status update(s) read.", updates.len()));
                self.updates = updates;
                self.reviewer_id = Some(reviewer);
                self.selected.clear();
                self.reviewed = None;
            }
            Ok(Ok(Outcome::Reviewed { committed: false, plan, result })) => match result {
                Ok(evaluation) => self.reviewed = Some((plan, evaluation)),
                Err(error) => self.error = Some(error),
            },
            Ok(Ok(Outcome::Reviewed { committed: true, result, .. })) => {
                self.reviewed = None;
                match result {
                    Ok(evaluation) => {
                        self.message = Some(format!("Committed {} row(s). Load Status Updates again to see the new state.", evaluation.rows.len()));
                        self.selected.clear();
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            Ok(Err(error)) => self.error = Some(error),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => self.error = Some("The EPPM request ended before returning a result".into()),
        }
        self.pending = None;
    }
}
