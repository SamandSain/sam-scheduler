//! Shared-server sign-in and the signed-in user's password review.
use crate::lang::{told, tr};
use eframe::egui;
use sam_lan_client::Client;
use serde_json::{Value, json};
use std::{fmt, sync::mpsc::{self, Receiver, TryRecvError}};

pub(crate) fn password_field(ui: &mut egui::Ui, label: &str, password: &mut String) {
    let label = ui.label(told(label));
    ui.add(egui::TextEdit::singleline(password).password(true)).labelled_by(label.id);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action { SignIn, SignOut, ChangePassword }

enum Reply {
    SignIn(String),
    SignedOut,
    Preview(Value),
    Changed,
}

pub(crate) struct Draft {
    pub(crate) origin: String,
    username: String,
    action: Action,
    current: String,
    password: String,
    confirmation: String,
    review: Option<Value>,
    waiting: Option<Receiver<Result<Reply, String>>>,
}

impl fmt::Debug for Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedCredentials").field("origin", &self.origin).field("username", &self.username)
.field("action", &self.action).finish_non_exhaustive()
    }
}

impl Draft {
    pub(crate) fn new(origin: String) -> Self {
        Self { origin, username: String::new(), action: Action::SignIn, current: String::new(), password: String::new(),
            confirmation: String::new(), review: None, waiting: None }
    }

    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce(String) -> Result<Reply, String> + Send + 'static) -> Result<(), String> {
        let origin = self.origin.trim().to_owned();
        let (tx, rx) = mpsc::channel();
        let context = ctx.clone();
        std::thread::Builder::new().name("sam-credentials".into()).spawn(move || {
            let _ = tx.send(work(origin));
            context.request_repaint();
        }).map_err(|_| "Could not start the SAM sign-in request.")?;
        self.waiting = Some(rx);
        Ok(())
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "SAM Sign-In");
        if let Some(receiver) = &self.waiting {
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => { ui.label(tr("Contacting the SAM server…")); return (false, None); }
                Err(TryRecvError::Disconnected) => Err("The SAM sign-in request stopped.".into()),
            };
            self.waiting = None;
            match result {
                Ok(Reply::SignIn(account)) => return (true, Some(Ok(format!("Signed in to SAM as {account}.")))),
                Ok(Reply::SignedOut) => return (true, Some(Ok("Signed out of SAM.".into()))),
                Ok(Reply::Changed) => {
                    self.action = Action::SignIn;
                    return (false, Some(Ok("Password changed. Sign in with your new password.".into())));
                }
                Ok(Reply::Preview(review)) => self.review = Some(review),
                Err(error) => return (false, Some(Err(error))),
            }
        }
        if let Some(review) = &self.review {
            crate::theme::heading(ui, "Review Changes");
            for line in review["effects"].as_array().into_iter().flatten().filter_map(Value::as_str) { ui.label(told(line)); }
            let (commit, cancel) = crate::dialogs::footer_enabled(ui, "Confirm", true);
            if cancel { self.review = None; }
            if commit && let Some(review) = self.review.take() {
                let approval = json!({"request": review["request"], "preview_sha256": review["preview_sha256"]});
                let result = self.start(ctx, move |origin| {
                    Client::from_saved_session(&origin)?.commit_own_password::<Value>(&approval).map_err(|e| e.to_string())?;
                    Ok(Reply::Changed)
                });
                return (false, result.err().map(Err));
            }
            return (false, None);
        }

        let label = ui.label(tr("SAM Server"));
        ui.add(egui::TextEdit::singleline(&mut self.origin)).labelled_by(label.id);
        let before = self.action;
        crate::kit::row(ui, |ui| {
            if crate::theme::tab(ui, self.action == Action::SignIn, "Sign In").clicked() { self.action = Action::SignIn; }
            if crate::theme::tab(ui, self.action == Action::ChangePassword, "Change Password").clicked() { self.action = Action::ChangePassword; }
            if crate::theme::tab(ui, self.action == Action::SignOut, "Sign Out").clicked() { self.action = Action::SignOut; }
        });
        if before != self.action {
            self.current.clear();
            self.password.clear();
            self.confirmation.clear();
        }
        let (primary, ready) = match self.action {
            Action::SignIn => {
                let label = ui.label(tr("Username"));
                ui.add(egui::TextEdit::singleline(&mut self.username)).labelled_by(label.id);
                password_field(ui, "Password", &mut self.password);
                ("Sign In", !self.username.trim().is_empty() && !self.password.is_empty())
            }
            Action::ChangePassword => {
                password_field(ui, "Current password", &mut self.current);
                password_field(ui, "New password", &mut self.password);
                password_field(ui, "Confirm new password", &mut self.confirmation);
                ("Review Changes…", !self.current.is_empty() && !self.password.is_empty() && self.password == self.confirmation)
            }
            Action::SignOut => ("Sign Out", true),
        };
        let (submit, back) = crate::dialogs::footer_enabled(ui, primary, ready && !self.origin.trim().is_empty());
        if !submit { return (back, None); }
        let result = match self.action {
            Action::SignIn => {
                let username = self.username.trim().to_owned();
                let password = std::mem::take(&mut self.password);
                self.start(ctx, move |origin| Client::sign_in(&origin, &username, &password).map(Reply::SignIn))
            }
            Action::ChangePassword => {
                self.confirmation.clear();
                let current = std::mem::take(&mut self.current);
                let password = std::mem::take(&mut self.password);
                self.start(ctx, move |origin| {
                    Client::from_saved_session(&origin)?.preview_own_password(&current, &password)
.map(Reply::Preview).map_err(|e| e.to_string())
                })
            }
            Action::SignOut => self.start(ctx, |origin| Client::sign_out(&origin).map(|()| Reply::SignedOut)),
        };
        (false, result.err().map(Err))
    }
}
