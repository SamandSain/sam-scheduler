//! Edit > E-Mail Settings (INTERFACE-034, workflow MAIN-19): the signed-in SAM account's protocol, sender address,
//! SMTP host, port, security and credentials on SAM's shared server, with SAM's local mail capture. Standalone SAM
//! dialog never contacts a mail server. The password is entered here but never read back: the server returns only
//! whether one is stored.
use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_domain::mail_settings::{Captured, Change, Mail, PasswordChange, Protocol, Security, Settings, TestMessage};
use sam_lan_client::Client;
use serde_json::Value;
use std::sync::mpsc::{Receiver, TryRecvError};

enum Operation { Read, Save(Change), Test(TestMessage) }

/// What the dialog shows after any request: the saved record, the capture list and a one-line result.
struct Snapshot { mail: Mail, captured: Vec<Captured>, note: String }

fn unread(error: serde_json::Error) -> String { format!("The server's E-Mail answer was not understood: {error}") }
fn field(value: &Value, key: &str) -> Value { value.get(key).cloned().unwrap_or(Value::Null) }

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn run_request(client: &Client, operation: Operation) -> Result<Snapshot, String> {
    let note = match operation {
        Operation::Read => "E-Mail settings loaded.".to_string(),
        Operation::Save(change) => {
            let saved: Value = client.account_post("/api/v1/me/mail", &change).await.map_err(|e| e.to_string())?;
            let lines: Vec<String> = serde_json::from_value(field(&saved, "lines")).map_err(unread)?;
            let revision = serde_json::from_value::<Mail>(field(&saved, "mail")).map_err(unread)?.revision;
            format!("E-Mail settings saved. {}", lines.join(" "))
        }
        Operation::Test(request) => {
            client.account_post::<Value>("/api/v1/me/mail/test", &request).await.map_err(|e| e.to_string())?;
            "A test message was recorded in the local mail capture. Nothing was sent.".to_string()
        }
    };
    let mail: Mail = client.account_get("/api/v1/me/mail").await.map_err(|e| e.to_string())?;
    let list: Value = client.account_get("/api/v1/me/mail/test").await.map_err(|e| e.to_string())?;
    Ok(Snapshot { mail, captured: serde_json::from_value(field(&list, "messages")).map_err(unread)?, note })
}

fn start(ctx: &egui::Context, origin: String, operation: Operation) -> Result<Receiver<Result<Snapshot, String>>, String> {
    crate::jobs::spawn("sam-mail-settings", ctx, crate::jobs::job!(move {
        match Client::from_env(&origin) {
            Ok(client) => crate::jobs::wait!(run_request(&client, operation)),
            Err(error) => Err(error),
        }
    })).map_err(|error| format!("Could not start the E-Mail request: {error}"))
}

#[derive(Debug)]
pub(crate) struct MailSettings {
    /// The SAM server when a shared project is open; None means standalone, where e-mail is unavailable.
    origin: Option<String>,
    started: bool,
    saved: Option<Mail>,
    draft: Option<Settings>,
    captured: Vec<Captured>,
    /// A password typed for this save; empty means leave the stored one alone.
    new_password: String,
    clear_password: bool,
    recipient: String,
    waiting: Option<Receiver<Result<Snapshot, String>>>,
}

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Snapshot") }
}

impl MailSettings {
    pub(crate) fn new(origin: Option<String>) -> Self {
        Self { origin, started: false, saved: None, draft: None, captured: Vec::new(), new_password: String::new(),
            clear_password: false, recipient: String::new(), waiting: None }
    }

    fn adopt(&mut self, snapshot: Snapshot) -> String {
        self.draft = Some(snapshot.mail.settings.clone());
        self.saved = Some(snapshot.mail);
        self.captured = snapshot.captured;
        self.new_password.clear();
        self.clear_password = false;
        snapshot.note
    }

    fn password_change(typed: &str, clear: bool) -> PasswordChange {
        if clear { PasswordChange::Clear }
        else if typed.is_empty() { PasswordChange::Keep }
        else { PasswordChange::Set { value: typed.to_string() } }
    }

    pub(crate) fn show(&mut self, _app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "E-Mail Settings");
        let Some(origin) = self.origin.clone() else {
            ui.label(tr("E-mail settings belong to a SAM account on the shared server. Open a shared project first; standalone SAM does not send e-mail."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    outcome = Some(reply.map(|snapshot| self.adopt(snapshot)));
                }
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Contacting the SAM server…"));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return (false, None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    outcome = Some(Err("The E-Mail request stopped. Open E-Mail Settings again.".into()));
                }
            }
        }
        let mut operation = None;
        if !self.started {
            self.started = true;
            operation = Some(Operation::Read);
        }
        let mut close = false;
        if self.draft.is_none() && operation.is_none() {
            ui.label(tr("The E-Mail settings could not be read. Close this window and open it again."));
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        } else if let Some(settings) = self.draft.as_mut() {
            ui.label(tr("Saved for your SAM account on the server. Messages are only recorded in the list below; none is sent."));
            crate::layout::form_grid("mail-settings").num_columns(2).show(ui, |ui| {
                let caption = ui.label(tr("Protocol"));
                egui::ComboBox::from_id_salt("mail-protocol").selected_text(told(settings.protocol.word())).show_ui(ui, |ui| {
                    for p in Protocol::ALL { ui.selectable_value(&mut settings.protocol, p, told(p.word())); }
                }).response.labelled_by(caption.id);
                ui.end_row();
                let caption = ui.label(tr("Sender address"));
                ui.text_edit_singleline(&mut settings.sender).labelled_by(caption.id);
                ui.end_row();
                let caption = ui.label(tr("SMTP host"));
                ui.text_edit_singleline(&mut settings.smtp_host).labelled_by(caption.id);
                ui.end_row();
                let caption = ui.label(tr("Port"));
                ui.add(egui::DragValue::new(&mut settings.port).range(0..=70000)).labelled_by(caption.id);
                ui.end_row();
                let caption = ui.label(tr("Security"));
                egui::ComboBox::from_id_salt("mail-security").selected_text(told(settings.security.word())).show_ui(ui, |ui| {
                    for s in Security::ALL { ui.selectable_value(&mut settings.security, s, told(s.word())); }
                }).response.labelled_by(caption.id);
                ui.end_row();
                let caption = ui.label(tr("User name"));
                ui.text_edit_singleline(&mut settings.username).labelled_by(caption.id);
                ui.end_row();
                let caption = ui.label(if self.saved.as_ref().is_some_and(|m| m.password_set) { tr("New password (a password is stored)") } else { tr("Password") });
                ui.add(egui::TextEdit::singleline(&mut self.new_password).password(true)).labelled_by(caption.id);
                ui.end_row();
            });
            let stored = self.saved.as_ref().is_some_and(|m| m.password_set);
            if stored { ui.checkbox(&mut self.clear_password, tr("Remove the stored password")); }
            let hint = settings.security.customary_port();
            ui.small(trs(format!("{} usually uses port {hint}.", settings.security.word())));
            crate::kit::rule(ui);
            let changed = self.saved.as_ref().is_some_and(|s| s.settings != *settings) || !self.new_password.is_empty() || self.clear_password;
            let revision = self.saved.as_ref().map_or(0, |m| m.revision);
            let proposed = settings.clone();
            let password = Self::password_change(&self.new_password, self.clear_password);
            crate::kit::row(ui, |ui| {
                if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Save"), |ui: &mut eframe::egui::Ui| ui.add_enabled(changed, crate::kit::cmd("Save"))).clicked() {
                    operation = Some(Operation::Save(Change { expected_revision: revision, settings: proposed, password }));
                }
                if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Discard Changes"), |ui: &mut eframe::egui::Ui| ui.add_enabled(changed, crate::kit::cmd("Discard Changes"))).clicked() {
                    self.draft = self.saved.as_ref().map(|m| m.settings.clone());
                    self.new_password.clear();
                    self.clear_password = false;
                }
                close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
            });
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Local mail capture"));
            let ready = self.saved.as_ref().is_some_and(|m| m.settings.protocol == Protocol::Smtp) && !changed;
            crate::kit::row(ui, |ui| {
                ui.label(tr("Recipient"));
                ui.text_edit_singleline(&mut self.recipient);
                if ui.add_enabled(ready, crate::kit::cmd("Record Test Message")).clicked() {
                    operation = Some(Operation::Test(TestMessage { to: self.recipient.clone() }));
                }
            });
            if !ready { ui.small(tr("Save SMTP settings first; a test message is recorded from the saved settings.")); }
            if self.captured.is_empty() {
                ui.label(tr("No captured messages."));
            }
            for message in &self.captured {
                ui.label(trs(format!("#{} {} to {}: {} (via {}:{}, {})", message.id, message.from, message.to, message.subject,
                    message.host, message.port, message.security.word())));
            }
        }
        if let Some(operation) = operation {
            match start(ctx, origin, operation) {
                Ok(receiver) => self.waiting = Some(receiver),
                Err(error) => outcome = Some(Err(error)),
            }
        }
        (close, outcome)
    }
}
