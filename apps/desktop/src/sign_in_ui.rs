//! Sign In to a SAM server (File > Open Shared Project... > Sign In..., design\0.4\SHARED-SERVER.md; 4 Dec 2026): the
//! account name and its password, or the company directory's password when the server offers directory sign-in. The
//! password goes to the server over its encrypted connection and is dropped as soon as the request is sent; the server's
//! session is kept as sam-lan-client keeps it (Windows: the user's protected store; elsewhere in memory while SAM runs).
//! Built on the 0.4 kit, replacing the earlier sign-in form.
//! A server run by Sam&Sain Cloud also offers "Sign in with Sam&Sain" (18 Dec 2026): the person signs in on the cloud site in
//! their browser, and SAM never sees that password. The window asks the server whether to show it.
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

/// A sign-in under way in the person's browser. Letting go of it (a cancel, or the window closing) ends SAM's wait for the answer.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct InBrowser(std::sync::Arc<std::sync::atomic::AtomicBool>);

#[cfg(not(target_arch = "wasm32"))]
impl Drop for InBrowser {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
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
    /// The cloud site this server takes sign-ins from: asked once when the window opens.
    offer: Option<Receiver<Result<Option<String>, String>>>,
    asked: bool,
    cloud: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    in_browser: Option<InBrowser>,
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

/// The server SAM talks to: in the browser always the page's own address (the server the page came from), whatever was
/// passed; on the desktop the address as given.
pub(crate) fn fixed_origin(origin: String) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        crate::browser_storage::page_origin().unwrap_or(origin)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        origin
    }
}

/// A server this run of SAM is signed in to (the page's own in the browser), if any: where the shared EPS manager
/// goes when there is no local workspace.
pub(crate) fn signed_in_origin() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::browser_storage::page_origin()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        accounts().lock().ok()?.keys().next().cloned()
    }
}

/// The account signed in to `origin` in this run of SAM, if any.
pub(crate) fn signed_in_as(origin: &str) -> Option<String> {
    accounts().lock().ok()?.get(&key(origin)).cloned()
}

/// Sign out of `origin`: the server ends the session and this computer forgets it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sign_out(origin: &str) -> Result<String, String> {
    // web: blocking server call on the UI thread
    let result = ui_blocking!([()] sam_lan_client::Client::sign_out(origin.trim()));
    if let Ok(mut map) = accounts().lock() {
        map.remove(&key(origin));
    }
    result.map(|()| format!("Signed out of {}.", origin.trim()))
}

/// The browser's sign out: the same work as a job (the page cannot block on the server); the receiver answers with the
/// same status line the desktop shows. The page forgets the account when the job ends, whatever the server answered.
#[cfg(target_arch = "wasm32")]
pub(crate) fn start_sign_out(origin: &str, ctx: &egui::Context) -> Result<Receiver<Result<String, String>>, String> {
    let origin = origin.trim().to_owned();
    crate::jobs::spawn("sam-sign-out", ctx, crate::jobs::job!(move {
        let result = crate::jobs::wait!(sam_lan_client::Client::sign_out(&origin));
        if let Ok(mut map) = accounts().lock() {
            map.remove(&key(&origin));
        }
        result.map(|()| format!("Signed out of {origin}."))
    }))
.map_err(|error| format!("Could not start the request: {error}"))
}

impl SignIn {
    pub(crate) fn new(origin: String) -> Self {
        Self {
            origin, account: String::new(), password: Hidden::default(), directory: false, waiting: None, error: None, focused: false,
            offer: None,
            asked: false,
            cloud: None,
            #[cfg(not(target_arch = "wasm32"))]
            in_browser: None,
        }
    }

    /// Asks the server once whether it takes Sam&Sain sign-ins. No answer means no button: the password form is there either way.
    fn ask_for_cloud(&mut self, ctx: &egui::Context) {
        if !self.asked && !self.origin.trim().is_empty() {
            self.asked = true;
            let origin = self.origin.trim().to_owned();
            self.offer = crate::jobs::spawn("sam-sign-in-methods", ctx, crate::jobs::job!(move {
                crate::jobs::wait!(sam_lan_client::cloud_sign_in::cloud_site(&origin))
            })).ok();
        }
        if let Some(answer) = self.offer.as_ref().and_then(|offer| offer.try_recv().ok()) {
            self.offer = None;
            self.cloud = answer.ok().flatten();
        }
    }

    /// SAM in the browser: this page itself goes to the cloud site (and comes back to `finish_in_browser`).
    #[cfg(target_arch = "wasm32")]
    fn start_in_browser(&mut self, _ctx: &egui::Context, site: &str) {
        self.error = crate::browser_storage::leave_to_sign_in(self.origin.trim(), site).err();
    }

    /// SAM in the browser, back from the cloud site with its answer.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn finish_in_browser(&mut self, ctx: &egui::Context, fragment: String, kept: String) {
        let origin = self.origin.trim().to_owned();
        self.waiting = crate::jobs::spawn("sam-sign-in-browser", ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(sam_lan_client::cloud_sign_in::come_back(&origin, &fragment, &kept));
            if let Ok(id) = &result
                && let Ok(mut map) = accounts().lock()
            {
                map.insert(key(&origin), id.clone());
            }
            result
        }))
.ok();
    }

    /// Opens the person's browser at the cloud site and waits for the answer on a job.
    #[cfg(not(target_arch = "wasm32"))]
    fn start_in_browser(&mut self, ctx: &egui::Context, site: &str) {
        let origin = self.origin.trim().to_owned();
        let attempt = match sam_lan_client::cloud_sign_in::CloudSignIn::begin(&origin, site) {
            Ok(attempt) => attempt,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let url = attempt.url.clone();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = cancelled.clone();
        match crate::jobs::spawn("sam-sign-in-browser", ctx, move || {
            let result = attempt.finish(&flag);
            if let Ok(id) = &result
                && let Ok(mut map) = accounts().lock()
            {
                map.insert(key(&origin), id.clone());
            }
            result
        }) {
            Ok(receive) => {
                self.error = None;
                self.waiting = Some(receive);
                self.in_browser = Some(InBrowser(cancelled));
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
            Err(error) => self.error = Some(format!("Could not start the request: {error}")),
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (origin, account, password, directory) = (self.origin.trim().to_owned(), self.account.trim().to_owned(), std::mem::take(&mut self.password.0), self.directory);
        match crate::jobs::spawn("sam-sign-in", ctx, crate::jobs::job!(move {
            let mut password = password;
            let result = if directory {
                crate::jobs::wait!(sam_lan_client::Client::sign_in_ldap(&origin, &account, &password))
            } else {
                crate::jobs::wait!(sam_lan_client::Client::sign_in(&origin, &account, &password))
            };
            password.clear();
            if let Ok(id) = &result
                && let Ok(mut map) = accounts().lock()
            {
                map.insert(key(&origin), id.clone());
            }
            result
        })) {
            Ok(receive) => {
                self.error = None;
                self.waiting = Some(receive);
            }
            Err(error) => self.error = Some(format!("Could not start the request: {error}")),
        }
    }

    /// Draws the window. Returns (go back to Open Shared Project, a status line): back after Cancel and after a sign-in.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut back = false;
        let mut outcome = None;
        self.ask_for_cloud(ctx);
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
        let cloud = self.cloud.clone();
        let offered = cloud.is_some();
        let mut open_browser = false;
        #[cfg(not(target_arch = "wasm32"))]
        let in_browser = {
            if !busy {
                self.in_browser = None;
            }
            self.in_browser.is_some()
        };
        #[cfg(target_arch = "wasm32")]
        let in_browser = false;
        let ready = !busy && !self.origin.trim().is_empty() && !self.account.trim().is_empty() && !self.password.0.is_empty();
        let mut submit = false;
        theme::heading(ui, "Sign In to SAM Server");
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                ui.set_width(380.);
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                ui.label(egui::RichText::new(format!("Server: {}", self.origin.trim())).color(theme::SECONDARY));
                if offered {
                    if kit::button(ui, Btn::new("Sign in &with Sam&&Sain").default().enabled(!busy)).clicked() {
                        open_browser = true;
                    }
                    ui.label(egui::RichText::new(if cfg!(target_arch = "wasm32") { "You need no SAM password." } else { "Opens your browser. You need no SAM password." }).color(theme::SECONDARY));
                    ui.add_space(SP_XS);
                    ui.label("Or use a SAM password:");
                }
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
                if in_browser {
                    ui.label("Finish signing in in your browser, then come back here.");
                } else if busy {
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
                // One main button: Sign In steps back when the cloud sign-in is offered above.
                let sign_in = Btn::new("&Sign In").enabled(ready).why("Type the account name and the password.");
                if col.button(if offered { sign_in } else { sign_in.default() }) {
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
        if open_browser && let Some(site) = cloud {
            self.start_in_browser(ctx, &site);
        }
        (back, outcome)
    }
}

/// A password field in a form grid row: its caption, then the text drawn as dots. Returns the field's response.
pub(crate) fn password_field(ui: &mut egui::Ui, caption: &str, value: &mut String) -> egui::Response {
    let label = ui.label(caption);
    ui.add_sized([crate::layout::W_LONG - 60., ui.spacing().interact_size.y], egui::TextEdit::singleline(value).password(true)).labelled_by(label.id)
}
