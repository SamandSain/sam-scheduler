//! Sign In to a SAM server (File > Open Shared Project... > Sign In..., design\0.4\SHARED-SERVER.md; 4 Dec 2026): the
//! account name and its password, or the company directory's password when the server offers directory sign-in. The
//! password goes to the server over its encrypted connection and is dropped as soon as the request is sent; the server's
//! session is kept as sam-lan-client keeps it (Windows: the user's protected store; elsewhere in memory while SAM runs).
//! Built on the 0.4 kit, replacing the earlier sign-in form.
use crate::kit::{self, Btn};
use crate::layout::SP_XS;
use crate::theme;
use eframe::egui;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Mutex, OnceLock};

/// A password while it is typed: never printed in a debug line, cleared when the window lets it go.
#[derive(Default)]
struct Hidden(String);

impl std::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        self.0.clear();
    }
}

#[derive(Debug)]
pub(crate) struct SignIn {
    pub(crate) origin: String,
    account: String,
    password: Hidden,
    directory: bool,
    waiting: Option<Receiver<Result<String, String>>>,
    error: Option<String>,
    focused: bool,
}

/// Who signed in to which server in this run of SAM (the account name the server returned), for the Open Shared Project
/// window's "Signed in as" line.
fn accounts() -> &'static Mutex<HashMap<String, String>> {
    static ACCOUNTS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    ACCOUNTS.get_or_init(Default::default)
}

fn key(origin: &str) -> String {
    origin.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// The account signed in to `origin` in this run of SAM, if any.
pub(crate) fn signed_in_as(origin: &str) -> Option<String> {
    accounts().lock().ok()?.get(&key(origin)).cloned()
}

/// Sign out of `origin`: the server ends the session and this computer forgets it.
pub(crate) fn sign_out(origin: &str) -> Result<String, String> {
    let result = sam_lan_client::Client::sign_out(origin.trim());
    if let Ok(mut map) = accounts().lock() {
        map.remove(&key(origin));
    }
    result.map(|()| format!("Signed out of {}.", origin.trim()))
}

impl SignIn {
    pub(crate) fn new(origin: String) -> Self {
        Self { origin, account: String::new(), password: Hidden::default(), directory: false, waiting: None, error: None, focused: false }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (origin, account, password, directory) = (self.origin.trim().to_owned(), self.account.trim().to_owned(), std::mem::take(&mut self.password.0), self.directory);
        let (send, receive) = std::sync::mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let mut password = password;
            let result = if directory {
                sam_lan_client::Client::sign_in_ldap(&origin, &account, &password)
            } else {
                sam_lan_client::Client::sign_in(&origin, &account, &password)
            };
            password.clear();
            if let Ok(id) = &result
                && let Ok(mut map) = accounts().lock()
            {
                map.insert(key(&origin), id.clone());
            }
            let _ = send.send(result);
            repaint.request_repaint();
        });
        self.error = None;
        self.waiting = Some(receive);
    }

    /// Draws the window. Returns (go back to Open Shared Project, a status line): back after Cancel and after a sign-in.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut back = false;
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(Ok(account)) => {
                    self.waiting = None;
                    return (true, Some(Ok(format!("Signed in to {} as {account}.", self.origin.trim()))));
                }
                Ok(Err(error)) => {
                    self.waiting = None;
                    self.error = Some(error);
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.error = Some("The sign-in stopped before the server answered. Sign in again.".into());
                }
            }
        }
        let busy = self.waiting.is_some();
        let ready = !busy && !self.origin.trim().is_empty() && !self.account.trim().is_empty() && !self.password.0.is_empty();
        let mut submit = false;
        theme::heading(ui, "Sign In to SAM Server");
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                ui.set_width(380.);
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                ui.label(egui::RichText::new(format!("Server: {}", self.origin.trim())).color(theme::SECONDARY));
                crate::layout::form_grid("sign-in").show(ui, |ui| {
                    let caption = ui.label("Account");
                    let account = ui.add_enabled_ui(!busy, |ui| ui.add_sized([crate::layout::W_LONG - 60., ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.account))).inner.labelled_by(caption.id);
                    if !self.focused {
                        account.request_focus();
                        self.focused = true;
                    }
                    ui.end_row();
                    let field = password_field(ui, "Password", &mut self.password.0);
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && ready {
                        submit = true;
                    }
                    ui.end_row();
                });
                kit::mn_checkbox(ui, &mut self.directory, "Use my company &directory password");
                ui.label(egui::RichText::new("Only when your server is set up for directory sign-in; ask IT if you are not sure.").color(theme::SECONDARY));
                if busy {
                    ui.label("Signing in…");
                }
                if let Some(error) = &self.error {
                    ui.add(egui::Label::new(egui::RichText::new(error).color(theme::CRITICAL)).wrap());
                }
                ui.label(
                    egui::RichText::new("The password goes to the server over its encrypted connection and is not kept on this computer.")
.color(theme::SECONDARY),
);
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Sign In").default().enabled(ready).why("Type the account name and the password.")) {
                    submit = true;
                }
                if col.button(Btn::new("Cancel")) {
                    back = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-open");
            });
        });
        if submit && ready {
            self.start(ctx);
            outcome = Some(Ok("Signing in…".into()));
        }
        (back, outcome)
    }
}

/// A password field in a form grid row: its caption, then the text drawn as dots. Returns the field's response.
pub(crate) fn password_field(ui: &mut egui::Ui, caption: &str, value: &mut String) -> egui::Response {
    let label = ui.label(caption);
    ui.add_sized([crate::layout::W_LONG - 60., ui.spacing().interact_size.y], egui::TextEdit::singleline(value).password(true)).labelled_by(label.id)
}
