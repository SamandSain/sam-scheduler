//! Project Issues > Notify (CONTROLS-017, workflow CTL-32): an e-mail about one issue with an editable subject and
//! body, recipients chosen from the project's members or typed in, removal of any recipient, and the issue's
//! notification history. Shared projects only: a standalone workspace has no server, no E-Mail settings and no mail
//! capture, and Notify is unavailable there. Recording a notification only writes SAM's local mail capture and the
//! issue's history on the server; the window never contacts a mail server.
use crate::lang::{tr, trs};
use crate::app::App;
use eframe::egui;
use sam_domain::issue_notify::{Member, Notify, Record};
use crate::jobs::wait;
use sam_lan_client::Client;
use std::sync::mpsc::{Receiver, TryRecvError};

/// What the server told the window after a request.
struct Reply { members: Vec<Member>, history: Vec<Record>, note: String }

enum Operation { Load, Send(Notify) }

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn run(client: &Client, project: &str, issue: &str, operation: Operation) -> Result<Reply, String> {
    let note = match operation {
        Operation::Load => "Recipients and history loaded.".to_string(),
        Operation::Send(request) => {
            let receipt = client.notify_issue(project, &request).await.map_err(|e| e.to_string())?;
            format!("Notification {} recorded in the local mail capture for {} recipient(s). Nothing was sent.", receipt.seq, receipt.captured.len())
        }
    };
    let members = client.notify_members(project).await.map_err(|e| e.to_string())?.members;
    let history = client.notify_history(project, issue).await.map_err(|e| e.to_string())?.history;
    Ok(Reply { members, history, note })
}

pub(crate) struct IssueNotify {
    client: Client,
    project: String,
    issue_id: String,
    title: String,
    subject: String,
    body: String,
    to: Vec<String>,
    manual: String,
    members: Vec<Member>,
    history: Vec<Record>,
    started: bool,
    waiting: Option<Receiver<Result<Reply, String>>>,
}

impl IssueNotify {
    pub(crate) fn new(client: Client, project: String, issue_id: String, title: String, subject: String, body: String) -> Self {
        Self { client, project, issue_id, title, subject, body, to: Vec::new(), manual: String::new(), members: Vec::new(),
            history: Vec::new(), started: false, waiting: None }
    }

    fn start(&mut self, ctx: &egui::Context, operation: Operation) -> Result<(), String> {
        let (client, project, issue) = (self.client.clone(), self.project.clone(), self.issue_id.clone());
        let rx = crate::jobs::spawn("sam-issue-notify", ctx, crate::jobs::job!(move {
            wait!(run(&client, &project, &issue, operation))
        })).map_err(|error| format!("Could not start the Notify request: {error}"))?;
        self.waiting = Some(rx);
        Ok(())
    }

    fn add(&mut self, address: &str) {
        let address = address.trim();
        if !address.is_empty() && !self.to.iter().any(|a| a.eq_ignore_ascii_case(address)) { self.to.push(address.to_owned()); }
    }
}

impl App {
    pub(crate) fn show_issue_notify(&mut self, ctx: &egui::Context) {
        let Some(mut notify) = self.issue_notify.take() else { return };
        let mut keep = true;
        let mut outcome: Option<Result<String, String>> = None;
        let mut operation = None;
        if let Some(receiver) = &notify.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    notify.waiting = None;
                    outcome = Some(reply.map(|r| { notify.members = r.members; notify.history = r.history; r.note }));
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                Err(TryRecvError::Disconnected) => {
                    notify.waiting = None;
                    outcome = Some(Err("The Notify request stopped. Open Notify again.".into()));
                }
            }
        }
        if !notify.started { notify.started = true; operation = Some(Operation::Load); }
        let busy = notify.waiting.is_some();
        let shown = egui::Window::new(trs(format!("Notify: {}", notify.issue_id))).default_width(560.).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| crate::theme::window_body(ui, |ui| {
            ui.small(trs(format!("Issue {} | {}. Notifications are recorded in SAM's local mail capture and the issue's history; none is sent.", notify.issue_id, notify.title)));
            ui.add_enabled_ui(!busy, |ui| {
                crate::theme::strong(ui, tr("To"));
                let mut remove = None;
                for (index, address) in notify.to.iter().enumerate() {
                    crate::kit::row(ui, |ui| { ui.label(address); if ui.add(crate::kit::cmd("Remove")).clicked() { remove = Some(index); } });
                }
                if let Some(index) = remove { notify.to.remove(index); }
                if notify.to.is_empty() { ui.label(tr("No recipients yet.")); }
                let mut picked = None;
                egui::ComboBox::from_label(tr("Add a project member")).selected_text(tr("Choose a member")).show_ui(ui, |ui| {
                    for member in &notify.members {
                        match &member.address {
                            Some(address) => if ui.selectable_label(false, format!("{} | {address}", member.account_id)).clicked() { picked = Some(address.clone()); },
                            None => { ui.add_enabled(false, egui::Button::new(trs(format!("{} | no SMTP address set", member.account_id)))); }
                        }
                    }
                });
                if let Some(address) = picked { notify.add(&address); }
                crate::kit::row(ui, |ui| {
                    let label = ui.label(tr("Other address"));
                    ui.text_edit_singleline(&mut notify.manual).labelled_by(label.id);
                    if ui.add(crate::kit::cmd("Add Address")).clicked() {
                        let typed = std::mem::take(&mut notify.manual);
                        notify.add(&typed);
                    }
                });
                crate::kit::row(ui, |ui| { let label = ui.label(tr("Subject")); ui.text_edit_singleline(&mut notify.subject).labelled_by(label.id); });
                let label = ui.label(tr("Message"));
                ui.text_edit_multiline(&mut notify.body).labelled_by(label.id);
                crate::kit::row(ui, |ui| {
                    if ui.add(crate::kit::cmd("Record Notification")).clicked() {
                        operation = Some(Operation::Send(Notify { issue_id: notify.issue_id.clone(), to: notify.to.clone(),
                            subject: notify.subject.clone(), body: notify.body.clone() }));
                    }
                    if ui.add(crate::kit::cmd("Close Notify")).clicked() { keep = false; }
                });
            });
            if busy { ui.label(tr("Contacting the SAM server…")); }
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Notification history"));
            if notify.history.is_empty() { ui.label(tr("No notifications recorded for this issue.")); }
            for record in &notify.history {
                ui.label(trs(format!("#{} {} by {} from {} to {}: {}", record.seq, crate::rate_display::moment(&record.recorded_at), record.sender, record.from,
                    record.to.join(", "), record.subject)));
            }
        }));
        // Escape closes it, as the standard dialogs close.
        if shown.is_some_and(|s| crate::compat_behaviour::escape_closes(ctx, s.response.layer_id)) { keep = false; }
        if let Some(operation) = operation {
            if let Err(error) = notify.start(ctx, operation) { outcome = Some(Err(error)); }
        }
        if keep { self.issue_notify = Some(notify); }
        if let Some(result) = outcome { self.report(result); }
    }
}
