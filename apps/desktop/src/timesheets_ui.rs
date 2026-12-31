//! Tools > Approvals > Timesheets: approve or reject submitted timesheets as
//! resource manager or project manager, read their hours, notes and history, add notes, and assign,
//! activate, deactivate or remove approval delegates, in this workspace or on SAM's shared server.
//! Every change is a reviewed Preview, then a Commit of exactly that Preview. Original SAM layout
//! after the standard Approvals help; the standard controls and defaults are unverified.

use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_commands::{
    lan::PreviewCommit,
    timesheet_approval::{self, Action, Preview, Request},
};
use sam_domain::timesheets::{ApprovingAs, Book, DelegateScope, Status, Timesheet};
use sam_lan_client::Client;
use std::{
    collections::BTreeSet,
    fmt,
    sync::mpsc::{Receiver, TryRecvError},
};

fn utc_now() -> String {
    let seconds = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    chrono::DateTime::from_timestamp(seconds, 0).map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

fn request_key() -> String {
    let nanos = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("desktop-{}-{nanos}", std::process::id())
}

enum Operation {
    Read,
    Preview(Request),
    Commit(PreviewCommit<Request>),
}

enum Reply {
    Read(Result<Book, String>),
    Preview(Request, Result<Preview, String>),
    Commit(Result<Preview, String>),
}

pub(crate) struct Timesheets {
    origin: Option<String>,
    actor: String,
    book: Option<Book>,
    role: ApprovingAs,
    action_required: bool,
    statuses: BTreeSet<Status>,
    from: String,
    to: String,
    selected: Option<String>,
    note: String,
    reason: String,
    delegate: String,
    delegate_project: String,
    review: Option<(Request, Preview)>,
    waiting: Option<Receiver<Reply>>,
    message: Option<String>,
    error: Option<String>,
}

impl fmt::Debug for Timesheets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Timesheets").finish_non_exhaustive()
    }
}

const STATUSES: [Status; 7] = [Status::Submitted, Status::Resubmitted, Status::ResourceManagerApproved, Status::ProjectManagerApproved, Status::Approved, Status::Rejected, Status::Active];

impl Timesheets {
    pub(crate) fn new(origin: Option<String>) -> Self {
        Self {
            origin,
            actor: String::new(),
            book: None,
            role: ApprovingAs::ResourceManager,
            action_required: true,
            statuses: STATUSES.iter().copied().filter(|status| status.awaiting()).collect(),
            from: String::new(),
            to: String::new(),
            selected: None,
            note: String::new(),
            reason: String::new(),
            delegate: String::new(),
            delegate_project: String::new(),
            review: None,
            waiting: None,
            message: None,
            error: None,
        }
    }

    /// Who decides: the signed-in account on the server; the typed name in a workspace.
    fn who(&self) -> Option<String> {
        if self.origin.is_some() {
            return Some(String::new());
        }
        let actor = self.actor.trim();
        (!actor.is_empty()).then(|| actor.to_owned())
    }

    fn run(&mut self, app: &mut App, ctx: &egui::Context, operation: Operation) {
        self.error = None;
        self.message = None;
        if let Some(origin) = self.origin.clone() {
            let started = crate::jobs::spawn("sam-timesheets", ctx, crate::jobs::job!(move {
                match Client::from_env(&origin) {
                    Err(error) => match operation {
                        Operation::Read => Reply::Read(Err(error)),
                        Operation::Preview(request) => Reply::Preview(request, Err(error)),
                        Operation::Commit(_) => Reply::Commit(Err(error)),
                    },
                    Ok(client) => match operation {
                        Operation::Read => Reply::Read(crate::jobs::wait!(client.timesheet_approvals()).map_err(|e| e.to_string())),
                        Operation::Preview(request) => {
                            let result = crate::jobs::wait!(client.preview_timesheet_approval(&request)).map_err(|e| e.to_string());
                            Reply::Preview(request, result)
                        }
                        Operation::Commit(approval) => Reply::Commit(crate::jobs::wait!(client.commit_timesheet_approval(&approval)).map_err(|e| e.to_string())),
                    },
                }
            }));
            match started {
                Ok(receive) => self.waiting = Some(receive),
                Err(error) => self.error = Some(error.to_string()),
            }
            return;
        }
        let Some(actor) = self.who() else {
            self.error = Some("Enter who approves.".into());
            return;
        };
        let Some(store) = app.store.as_mut() else {
            self.error = Some("No workspace is open.".into());
            return;
        };
        let reply = match operation {
            Operation::Read => Reply::Read(timesheet_approval::read(store, &actor)),
            Operation::Preview(request) => {
                let result = timesheet_approval::preview(store, &actor, &request);
                Reply::Preview(request, result)
            }
            Operation::Commit(approval) => Reply::Commit(timesheet_approval::commit(store, &actor, &approval)),
        };
        self.receive(reply, app, ctx);
    }

    fn receive(&mut self, reply: Reply, app: &mut App, ctx: &egui::Context) {
        match reply {
            Reply::Read(Ok(book)) => {
                self.message = Some(format!("{} timesheet(s), revision {}.", book.timesheets.len(), book.revision));
                self.book = Some(book);
                self.review = None;
            }
            Reply::Preview(request, Ok(preview)) => self.review = Some((request, preview)),
            Reply::Commit(Ok(preview)) => {
                self.review = None;
                self.message = Some(format!("Saved at revision {}.", preview.revision));
                self.run(app, ctx, Operation::Read);
            }
            Reply::Read(Err(error)) | Reply::Preview(_, Err(error)) | Reply::Commit(Err(error)) => self.error = Some(error),
        }
    }

    fn propose(&mut self, app: &mut App, ctx: &egui::Context, action: Action) {
        let Some(book) = &self.book else { return };
        let request = Request { expected_revision: book.revision, idempotency_key: request_key(), stamp: utc_now(), action };
        self.run(app, ctx, Operation::Preview(request));
    }

    fn shown<'a>(&self, book: &'a Book) -> Vec<&'a Timesheet> {
        let actor = self.who().unwrap_or_default();
        book.timesheets
.iter()
.filter(|sheet| self.statuses.contains(&sheet.status))
.filter(|sheet| {
                let submitted = sheet.submitted_at.as_deref().map(crate::rate_display::moment_day).unwrap_or_default();
                (self.from.trim().is_empty() || submitted.as_str() >= self.from.trim()) && (self.to.trim().is_empty() || submitted.as_str() <= self.to.trim())
            })
.filter(|sheet| {
                !self.action_required
                    || (sheet.status.awaiting()
                        && !sheet.approvals.contains_key(&self.role)
                        && (self.origin.is_some() || timesheet_approval::acting_for(book, sheet, self.role, &actor).is_some()))
            })
.collect()
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        if let Some(waiting) = &self.waiting {
            match waiting.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    self.receive(reply, app, ctx);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.error = Some("The server request ended without an answer.".into());
                }
            }
        }
        crate::theme::heading(ui, "Timesheets");
        ui.small(match &self.origin {
            Some(origin) => trs(format!("Shared server {origin}: you approve as your signed-in account.")),
            None => crate::lang::tr("Timesheets kept in this workspace.").into(),
        });
        let busy = self.waiting.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.origin.is_none() {
                    let label = ui.label(tr("Approving user"));
                    let _ = ui.add(egui::TextEdit::singleline(&mut self.actor).hint_text(tr("Your name")).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(label.id);
                }
                ui.label(tr("Approving As"));
                ui.radio_value(&mut self.role, ApprovingAs::ResourceManager, tr("Resource Manager"));
                ui.radio_value(&mut self.role, ApprovingAs::ProjectManager, tr("Project Manager"));
                if ui.add(crate::kit::cmd("Refresh")).clicked() {
                    self.run(app, ctx, Operation::Read);
                }
            });
            crate::kit::row(ui, |ui| {
                ui.checkbox(&mut self.action_required, tr("Action Required"));
                for status in STATUSES {
                    let mut on = self.statuses.contains(&status);
                    if ui.checkbox(&mut on, told(status.label())).changed() {
                        if on {
                            self.statuses.insert(status);
                        } else {
                            self.statuses.remove(&status);
                        }
                    }
                }
            });
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("Submitted from"));
                ui.add(crate::date_picker::DateEdit::new(&mut self.from, crate::date_picker::Kind::Date).name("Submitted from")).labelled_by(label.id);
                let label = ui.label(tr("to"));
                ui.add(crate::date_picker::DateEdit::new(&mut self.to, crate::date_picker::Kind::Date).name("Submitted to")).labelled_by(label.id);
            });
            self.list(ui);
            self.details(app, ui, ctx);
            self.delegates(app, ui, ctx);
            if let Some((request, preview)) = &self.review {
                crate::kit::rule(ui);
                crate::theme::strong(ui, tr("Preview"));
                for line in &preview.lines {
                    ui.label(told(line));
                }
                let approval = PreviewCommit { request: request.clone(), preview_sha256: preview.preview_sha256.clone() };
                if ui.add(crate::kit::cmd("Commit")).on_hover_text(tr("Saves exactly this Preview, or nothing")).clicked() {
                    self.run(app, ctx, Operation::Commit(approval));
                }
            }
        });
        if busy {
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

    fn list(&mut self, ui: &mut egui::Ui) {
        let Some(book) = &self.book else {
            ui.label(tr("No timesheets are shown yet. Enter who approves, then press Refresh."));
            return;
        };
        let shown: Vec<(String, String)> = self
.shown(book)
.iter()
.map(|sheet| {
                // The user's Dates format and Units Format (fmtsweep).
                let hours = crate::rate_display::units(&sam_domain::work_time::format_minutes(sheet.total_minutes()));
                (
                    sheet.id.clone(),
                    format!(
                        "{} · {} to {} · {} · submitted {} · {hours}",
                        sheet.resource,
                        crate::rate_display::date(&sheet.period_start),
                        crate::rate_display::date(&sheet.period_end),
                        sheet.status.label(),
                        sheet.submitted_at.as_deref().map_or_else(|| "-".into(), crate::rate_display::date)
),
)
            })
.collect();
        egui::ScrollArea::vertical().id_salt("timesheet-list").max_height(200.).show(ui, |ui| {
            if shown.is_empty() {
                ui.label(tr("No timesheets match."));
            }
            for (id, text) in shown {
                let selected = self.selected.as_deref() == Some(id.as_str());
                if crate::file_grid::row(ui, selected, text).clicked() {
                    self.selected = Some(id);
                    self.review = None;
                }
            }
        });
    }

    fn details(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(sheet) = self.selected.as_ref().and_then(|id| self.book.as_ref()?.timesheets.iter().find(|s| &s.id == id)).cloned() else { return };
        crate::kit::rule(ui);
        crate::theme::strong(ui, trs(format!("{} · {} to {}", sheet.resource, crate::rate_display::date(&sheet.period_start), crate::rate_display::date(&sheet.period_end))));
        crate::layout::table_grid("timesheet-lines").striped(true).show(ui, |ui| {
            for heading in ["Date", "Project", "Activity", "Overhead", "Regular", "Overtime"] {
                crate::theme::strong(ui, told(heading));
            }
            ui.end_row();
            for line in &sheet.lines {
                ui.label(crate::rate_display::date(&line.date));
                ui.label(line.project.as_deref().unwrap_or(""));
                ui.label(line.activity.as_deref().unwrap_or(""));
                ui.label(line.overhead.as_deref().unwrap_or(""));
                ui.label(format!("{:.2}", line.regular_minutes as f64 / 60.0));
                ui.label(format!("{:.2}", line.overtime_minutes as f64 / 60.0));
                ui.end_row();
            }
        });
        ui.collapsing(trs(format!("Notes ({})", sheet.notes.len())), |ui| {
            for note in &sheet.notes {
                ui.label(format!("{} {}: {}", crate::rate_display::moment(&note.at), note.by, note.text));
            }
        });
        ui.collapsing(trs(format!("History ({})", sheet.history.len())), |ui| {
            for event in &sheet.history {
                ui.label(format!(
                    "{} {} {}: {} -> {}{}{}",
                    crate::rate_display::moment(&event.at),
                    event.by,
                    event.action,
                    event.from.label(),
                    event.to.label(),
                    event.acting_for.as_deref().map(|m| format!(" (for {m})")).unwrap_or_default(),
                    event.reason.as_deref().map(|r| format!(" - {r}")).unwrap_or_default()
));
            }
        });
        let mut action = None;
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(sheet.status.awaiting(), crate::kit::cmd("Approve")).clicked() {
                action = Some(Action::Approve { timesheet: sheet.id.clone(), as_role: self.role });
            }
            ui.add(egui::TextEdit::singleline(&mut self.reason).hint_text(tr("rejection reason (optional)")));
            if ui.add_enabled(sheet.status.awaiting(), crate::kit::cmd("Reject")).clicked() {
                let reason = Some(self.reason.trim().to_owned()).filter(|r| !r.is_empty());
                action = Some(Action::Reject { timesheet: sheet.id.clone(), as_role: self.role, reason });
            }
        });
        crate::kit::row(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.note).hint_text(tr("note")));
            if ui.add_enabled(!self.note.trim().is_empty(), crate::kit::cmd("Add Note")).clicked() {
                action = Some(Action::AddNote { timesheet: sheet.id.clone(), text: self.note.trim().to_owned() });
            }
        });
        if let Some(action) = action {
            self.propose(app, ctx, action);
        }
    }

    fn delegates(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(book) = self.book.clone() else { return };
        let actor = self.who().unwrap_or_default();
        let mut action = None;
        ui.collapsing(tr("Delegate"), |ui| {
            ui.label(tr("Delegates you assigned (assign first, activate when you are away):"));
            for delegate in book.delegates.iter().filter(|d| self.origin.is_some() || d.approver == actor) {
                crate::kit::row(ui, |ui| {
                    let scope = match &delegate.scope {
                        DelegateScope::ProjectManager { project } => format!("Project Manager Delegate for {project}"),
                        DelegateScope::ResourceManager => "Resource Manager Delegate".into(),
                    };
                    ui.label(format!("{scope}: {} ({})", delegate.delegate, if delegate.active { "active" } else { "not active" }));
                    if !delegate.active && ui.add(crate::kit::cmd("Activate")).clicked() {
                        action = Some(Action::ActivateDelegate { id: delegate.id.clone() });
                    }
                    if delegate.active && ui.add(crate::kit::cmd("Deactivate")).clicked() {
                        action = Some(Action::DeactivateDelegate { id: delegate.id.clone() });
                    }
                    if ui.add(crate::kit::cmd("Remove")).clicked() {
                        action = Some(Action::RemoveDelegate { id: delegate.id.clone() });
                    }
                });
            }
            crate::kit::row(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.delegate).hint_text(tr("delegate login")));
                ui.add(egui::TextEdit::singleline(&mut self.delegate_project).hint_text(tr("project (blank: resource manager)")));
                if ui.add_enabled(!self.delegate.trim().is_empty(), crate::kit::cmd("Assign")).clicked() {
                    let scope = match self.delegate_project.trim() {
                        "" => DelegateScope::ResourceManager,
                        project => DelegateScope::ProjectManager { project: project.to_owned() },
                    };
                    action = Some(Action::AssignDelegate { scope, delegate: self.delegate.trim().to_owned() });
                }
            });
        });
        if let Some(action) = action {
            self.propose(app, ctx, action);
        }
    }
}
