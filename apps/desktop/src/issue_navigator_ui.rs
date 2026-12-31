//! UI-06 issue and threshold windows, from the standard help, to be confirmed by the interface inventory:
//! Tools > Issue Navigator (open issues with jumps to their activity, WBS element, resource, Tracking layout,
//! details, history and Notify), Issue History (dated notes, added only), Tools > Monitor Thresholds (every
//! threshold with its own window or one new window). Labels are SAM's own. Every change goes through the existing reviewed issue and
//! threshold commands: staged until Commit standalone, sent for review on a shared project.
use crate::lang::{told, tr, trs};
use crate::{app::{App, View}, issue_draft::IssueDraft, threshold_draft::monitor_window};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    project_issues::{self, IssueStatus, ProjectIssue},
    thresholds::{self as th, Parameter, Record},
};

/// State of the UI-06 windows that are not dialogs of their own.
#[derive(Debug, Default)]
pub(crate) struct ControlWindows {
    pub navigator_open: bool,
    /// Issue Navigator also lists closed issues.
    pub navigator_closed: bool,
    /// The issue whose history is open, exactly as it was read.
    pub history: Option<ProjectIssue>,
    pub history_note: String,
    pub history_by: String,
    pub monitor_open: bool,
    /// Monitor Thresholds: check with one new window instead of each threshold's own.
    pub monitor_new_window: bool,
    pub monitor_from: String,
    pub monitor_to: String,
    /// UI-07 Assign Work Products & Documents: the title search of the Activities Documents tab.
    pub document_search: String,
}

impl ControlWindows {
    /// A project change or close drops windows that read the old project (any typed note is discarded with it,
    /// as the modal draft guard has already been satisfied by then).
    pub(crate) fn close_project(&mut self) {
        *self = Self::default();
    }
}

/// Now as `YYYY-MM-DD HH:MM` in UTC, the time an added note records.
pub(crate) fn utc_minute() -> String {
    let secs = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    chrono::DateTime::from_timestamp(secs as i64, 0).map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

/// The person adding a note, from the signed-in Windows or POSIX user; the author can change it.
fn default_author() -> String {
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default()
}

/// What the Navigator can open for one issue.
struct Jumps {
    activity: Option<String>,
    wbs: Option<String>,
    resource: Option<String>,
    layout: Option<String>,
}

fn status_words(status: IssueStatus) -> &'static str {
    match status { IssueStatus::Open => "Open", IssueStatus::OnHold => "On Hold", IssueStatus::Closed => "Closed" }
}

impl App {
    pub(crate) fn show_issue_navigator(&mut self, ctx: &egui::Context) {
        if !self.control_windows.navigator_open { return; }
        let Some(session) = &self.session else { self.control_windows.navigator_open = false; return; };
        let doc = session.document();
        let rows = project_issues::edit_document(doc);
        let layouts = session.tracking_layout_names();
        // A generated issue opens its threshold's Tracking layout when the issue names none of its own.
        let mut threshold_layout = std::collections::HashMap::<String, String>::new();
        if let Ok(records) = th::edit_document(doc) {
            for record in &records {
                let Record::Generated(g) = record else { continue };
                if let Some(layout) = records.iter().find_map(|r| match r { Record::Threshold(t) if t.id == g.threshold_id => t.tracking_layout.clone(), _ => None }) {
                    threshold_layout.insert(g.issue_id.clone(), layout);
                }
            }
        }
        let shared_target = self.lan.discussion_target().is_some();
        let editing = self.issue_draft.is_some() || self.issue_removal.is_some();
        let mut open_tracking = None;
        let mut go: Option<(View, String)> = None;
        let mut details = None;
        let mut history = None;
        let mut notify = None;
        let mut close = false;
        let shown = egui::Window::new(tr("Issue Navigator")).default_width(680.).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| crate::theme::window_body(ui, |ui| {
            ui.small(tr("Issues of the open project. Each button opens where the issue points; nothing here changes the project."));
            ui.checkbox(&mut self.control_windows.navigator_closed, tr("Also list closed issues"));
            match &rows {
                Err(error) => { ui.colored_label(crate::theme::CRITICAL, told(error)); }
                Ok(rows) => {
                    let listed: Vec<&ProjectIssue> = rows.iter().filter(|r| self.control_windows.navigator_closed || r.status != IssueStatus::Closed).collect();
                    egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                        crate::layout::table_grid("issue-navigator").striped(true).num_columns(2).show(ui, |ui| {
                            for row in &listed {
                                let t = &row.tracking;
                                let jumps = Jumps {
                                    activity: row.activity_ids.first().cloned(),
                                    wbs: t.wbs_id.clone(),
                                    resource: t.resource_id.clone().or_else(|| row.owner_resource_id.clone()),
                                    layout: t.tracking_layout.clone().or_else(|| threshold_layout.get(&row.id).cloned()).filter(|l| layouts.contains(l)),
                                };
                                let mut words = vec![format!("{} | {} | {}", row.id, row.title, status_words(row.status))];
                                if let Some(p) = t.threshold_parameter.as_deref().and_then(|p| Parameter::parse(p).ok()) { words.push(p.label().to_owned()); }
                                if !row.activity_ids.is_empty() { words.push(format!("Activities {}", row.activity_ids.join(", "))); }
                                if let Some(w) = &t.wbs_id { words.push(format!("WBS {w}")); }
                                if let Some(r) = &jumps.resource { words.push(format!("Resource {r}")); }
                                ui.label(words.join(" | "));
                                crate::kit::row(ui, |ui| {
                                    ui.push_id(&row.id, |ui| {
                                        if ui.add_enabled(jumps.layout.is_some(), crate::kit::cmd("Tracking")).on_disabled_hover_text(tr("No saved Tracking layout is named for this issue.")).clicked() { open_tracking = jumps.layout.clone(); }
                                        if ui.add_enabled(jumps.activity.is_some(), crate::kit::cmd("Activities")).clicked() { go = jumps.activity.clone().map(|a| (View::Activities, a)); }
                                        if ui.add_enabled(jumps.wbs.is_some(), crate::kit::cmd("WBS")).clicked() { go = jumps.wbs.clone().map(|w| (View::Wbs, w)); }
                                        if ui.add_enabled(jumps.resource.is_some(), crate::kit::cmd("Resources")).clicked() { go = jumps.resource.clone().map(|r| (View::Resources, r)); }
                                        if ui.add_enabled(!editing, crate::kit::cmd("Issue Details")).clicked() { details = Some((*row).clone()); }
                                        if ui.add(crate::kit::cmd("History")).clicked() { history = Some((*row).clone()); }
                                        if crate::menus::later_ui() && ui.add_enabled(shared_target, crate::kit::cmd("Notify")).on_disabled_hover_text(tr("Notify needs a shared project.")).clicked() { notify = Some((*row).clone()); }
                                    });
                                });
                                ui.end_row();
                            }
                        });
                        if listed.is_empty() { ui.label(tr("No issues to list.")); }
                    });
                }
            }
            close = ui.add(crate::kit::cmd("Close Issue Navigator")).clicked();
        }));
        // Escape closes it, as the standard dialogs close.
        if shown.is_some_and(|s| crate::compat_behaviour::escape_closes(ctx, s.response.layer_id)) { close = true; }
        if close { self.control_windows.navigator_open = false; }
        if let Some(name) = open_tracking {
            let mut draft = Box::<crate::tracking_ui::Draft>::default();
            if let Some(session) = &self.session { draft.load(session, &name); }
            self.open_dialog(crate::dialogs::Dialog::Tracking { draft });
        }
        if let Some((view, id)) = go {
            self.view = view;
            match view {
                View::Activities => { self.select_activity(id); }
                View::Wbs => self.selected_wbs = id,
                View::Resources => self.selected_resource = id,
                View::Projects | View::Assignments | View::Risks | View::Issues | View::Thresholds | View::Tracking | View::Reports | View::WindowAnalysis => {}
            }
        }
        // Issue Details opens Project Issues with the issue chosen and its General tab shown.
        if let Some(row) = details {
            self.docked.issue = Some(row.id);
            self.docked.issue_tab = 0;
            self.open_docked(View::Issues);
        }
        if let Some(row) = history { self.open_issue_history(row); }
        if let Some(row) = notify {
            let drafted = self.session.as_ref().map(|s| sam_commands::issue_notify_draft(s.document(), &row.id));
            match (self.lan.discussion_target(), drafted) {
                (Some((client, project, _)), Some(Ok((subject, body)))) => {
                    self.issue_notify = Some(crate::issue_notify_ui::IssueNotify::new(client, project, row.id.clone(), row.title.clone(), subject, body));
                }
                (_, Some(Err(error))) => self.report(Err(error.to_string())),
                _ => {}
            }
        }
    }

    pub(crate) fn open_issue_history(&mut self, row: ProjectIssue) {
        let w = &mut self.control_windows;
        if w.history.as_ref().is_some_and(|open| open.id == row.id) && !w.history_note.trim().is_empty() { return; }
        w.history = Some(row);
        w.history_note.clear();
        if w.history_by.is_empty() { w.history_by = default_author(); }
    }

    pub(crate) fn show_issue_history(&mut self, ctx: &egui::Context) {
        let Some(row) = self.control_windows.history.clone() else { return };
        if self.session.is_none() { self.control_windows.history = None; return; }
        let shared = self.lan.active();
        let can_add = !shared || self.lan.can_edit();
        let mut add = false;
        let mut close = false;
        let shown = egui::Window::new(trs(format!("Issue History: {}", row.id))).default_width(520.).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| crate::theme::window_body(ui, |ui| {
            ui.label(format!("{} | {}", row.id, row.title));
            crate::theme::strong(ui, tr("History notes"));
            egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                if row.tracking.history.is_empty() { ui.label(tr("No notes yet.")); }
                for note in &row.tracking.history {
                    ui.label(format!("{} | {}", crate::rate_display::moment(&note.at), note.by));
                    ui.label(told(&note.text));
                    crate::kit::rule(ui);
                }
            });
            crate::theme::strong(ui, tr("Add a note"));
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("Added by"));
                ui.add(egui::TextEdit::singleline(&mut self.control_windows.history_by).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(label.id);
            });
            let label = ui.label(tr("Note"));
            ui.add(egui::TextEdit::multiline(&mut self.control_windows.history_note).desired_rows(3).desired_width(f32::INFINITY)).labelled_by(label.id);
            ui.small(tr("Notes are kept in order. A note cannot be edited or removed once saved."));
            crate::kit::row(ui, |ui| {
                add = ui.add_enabled(can_add && !self.control_windows.history_note.trim().is_empty(), crate::kit::cmd("Add Note")).clicked();
                close = ui.add(crate::kit::cmd("Close History")).clicked();
            });
        }));
        // Escape closes it, as the standard dialogs close.
        if shown.is_some_and(|s| crate::compat_behaviour::escape_closes(ctx, s.response.layer_id)) { close = true; }
        if add {
            let note = self.control_windows.history_note.clone();
            let by = self.control_windows.history_by.trim().to_owned();
            let result = IssueDraft::note_command(&row, self.session.as_ref().unwrap().document(), &utc_minute(), &by, &note)
.and_then(|command| self.apply(command));
            if result.is_ok() {
                self.control_windows.history_note.clear();
                // Show the stored issue again so the new note appears (and a later note appends to it).
                let id = row.id.clone();
                self.control_windows.history = self.session.as_ref()
.and_then(|s| project_issues::edit_document(s.document()).ok())
.and_then(|rows| rows.into_iter().find(|r| r.id == id));
            }
            self.report(result.map(|()| (if shared { "Issue note sent for review." } else { "Issue note changed. Commit to save." }).into()));
        }
        if close {
            if self.control_windows.history_note.trim().is_empty() { self.control_windows.history = None; }
            else { self.report(Err("Add the typed note or clear it before closing Issue History.".into())); }
        }
    }

    pub(crate) fn show_monitor_thresholds(&mut self, ctx: &egui::Context) {
        if !self.control_windows.monitor_open { return; }
        // The 25.12 release opens Monitor Thresholds with no project open, with Monitor greyed (screens2, C07).
        let no_project = self.session.is_none();
        let any = self.session.as_ref().is_some_and(|session| th::edit_document(session.document()).is_ok_and(|r| r.iter().any(|r| matches!(r, Record::Threshold(_)))));
        let shared = self.lan.active();
        // SAM keeps each check and threshold removal so its newest one can be undone after Commit (Project Thresholds had
        let undoable = self.session.as_ref().is_some_and(|session| th::edit_document(session.document()).is_ok_and(|r| r.iter().any(|r| matches!(r, Record::Check(_) | Record::Removal(_)))));
        let mut monitor = false;
        let mut undo = false;
        let mut close = false;
        // Centred from the first frame, with the title drawn as the dialog heading (the window's own title bar is pale grey).
        let shown = egui::Window::new(tr("Monitor Thresholds")).title_bar(false).default_width(460.).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| crate::theme::window_body(ui, |ui| {
            crate::theme::heading(ui, "Monitor Thresholds");
            let w = &mut self.control_windows;
            ui.radio_value(&mut w.monitor_new_window, false, tr("Each threshold's own monitoring window"));
            ui.radio_value(&mut w.monitor_new_window, true, tr("One new window for this check"));
            ui.add_enabled_ui(w.monitor_new_window, |ui| {
                crate::kit::row(ui, |ui| {
                    let label = ui.label(tr("From"));
                    ui.add(crate::date_picker::DateEdit::new(&mut w.monitor_from, crate::date_picker::Kind::DateTime).name("From").hint("Date, or a data-date offset such as DD-2w")).labelled_by(label.id);
                    let label = ui.label(tr("To"));
                    ui.add(crate::date_picker::DateEdit::new(&mut w.monitor_to, crate::date_picker::Kind::DateTime).name("To").hint("Date, or a data-date offset such as DD-2w")).labelled_by(label.id);
                });
            });
            ui.small(tr("The check shows the issues it would raise in Review Changes first; nothing is saved until you confirm."));
            if no_project { ui.label(tr("No project is open.")); } else if !any { ui.label(tr("The project has no thresholds. Add them under Project > Thresholds.")); }
            if let Some(notice) = &self.threshold_notice { ui.colored_label(crate::theme::CRITICAL, told(notice)); }
            crate::kit::row(ui, |ui| {
                monitor = ui.add_enabled(any && self.review_staged.is_none(), crate::kit::cmd("Monitor")).clicked();
                undo = ui.add_enabled(undoable && self.review_staged.is_none(), crate::kit::cmd("Undo Latest Check or Removal")).clicked();
                close = ui.add(crate::kit::cmd("Close Monitor Thresholds")).clicked();
            });
        }));
        // Escape closes it, as the standard dialogs close.
        if shown.is_some_and(|s| crate::compat_behaviour::escape_closes(ctx, s.response.layer_id)) { close = true; }
        if monitor {
            let w = &self.control_windows;
            let window = if w.monitor_new_window { monitor_window(&w.monitor_from, &w.monitor_to) } else { Ok(None) };
            let result = window.and_then(|window| {
                if self.control_windows.monitor_new_window && window.is_none() {
                    return Err("Enter a From or To date for the new window, or choose each threshold's own window.".into());
                }
                self.apply(Command::CheckThresholds { window })
            });
            self.threshold_notice = result.as_ref().err().cloned();
            if result.is_ok() { self.control_windows.monitor_open = false; }
            self.report(result.map(|()| (if shared { "Threshold check sent for review." } else { "Threshold check ready to review." }).into()));
        }
        if undo {
            let result = self.apply(Command::UndoThresholds);
            self.threshold_notice = result.as_ref().err().cloned();
            self.report(result.map(|()| (if shared { "Threshold undo sent for review." } else { "Threshold undo ready to review." }).into()));
        }
        if close { self.control_windows.monitor_open = false; }
    }
}
