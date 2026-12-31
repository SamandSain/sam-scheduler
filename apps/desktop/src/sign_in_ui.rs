//! Sign In to a SAM server (File > Open Shared Project... > Sign In..., design\0.4\SHARED-SERVER.md; 4 Dec 2026): the
//! account name and its password, or the company directory's password when the server offers directory sign-in. The
//! password goes to the server over its encrypted connection and is dropped as soon as the request is sent; the server's
//! session is kept as sam-lan-client keeps it (Windows: the user's protected store; elsewhere in memory while SAM runs).
//! Built on the 0.4 kit, replacing the earlier sign-in form.
//! A server run by Sam&Sain Cloud also offers "Sign in with Sam&Sain" (18 Dec 2026): the person signs in on the cloud site in
//! their browser, and SAM never sees that password. The window asks the server whether to show it.
use crate::lang::{told, tr, trs};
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
    pub(crate) error: Option<String>,
    focused: bool,
    /// What to open once signed in: the address the person came with (share_ui.rs).
    pub(crate) target: Option<sam_domain::sharing::Target>,
    /// The cloud site this server takes sign-ins from: asked once when the window opens.
    offer: Option<Receiver<Result<Option<String>, String>>>,
    asked: bool,
    cloud: Option<String>,
    /// On Sam&Sain Cloud the SAM password form stays behind a small link until it is asked for.
    use_password: bool,
    /// The browser's page asks the cloud site by itself: whoever pressed "Open SAM" there is in SAM without another button.
    #[cfg(target_arch = "wasm32")]
    pub(crate) by_itself: bool,
    /// When this page set out for the cloud site (egui's time). Somebody who comes back with the browser's Back button finds the form again.
    #[cfg(target_arch = "wasm32")]
    leaving: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    in_browser: Option<InBrowser>,
}

/// A server in the map is signed in. A saved session can give access without returning the account name.
type Accounts = HashMap<String, Option<String>>;

fn accounts() -> &'static Mutex<Accounts> {
    static ACCOUNTS: OnceLock<Mutex<Accounts>> = OnceLock::new();
    ACCOUNTS.get_or_init(Default::default)
}

fn key(origin: &str) -> String {
    let key = origin.trim().trim_end_matches('/').to_ascii_lowercase();
    if key.starts_with("https://") && let Some(origin) = key.strip_suffix(":443") {
        return origin.to_owned();
    }
    if key.starts_with("http://") && let Some(origin) = key.strip_suffix(":80") {
        return origin.to_owned();
    }
    key
}

pub(crate) fn remember(origin: &str, account: &str) {
    if let Ok(mut map) = accounts().lock() {
        map.insert(key(origin), Some(account.to_owned()));
    }
    // The browser keeps this tab's session across a reload (browser_storage.rs).
    #[cfg(target_arch = "wasm32")]
    crate::browser_storage::keep_session(origin, account);
}

pub(crate) fn forget(origin: &str) {
    if let Ok(mut map) = accounts().lock() {
        map.remove(&key(origin));
    }
    #[cfg(target_arch = "wasm32")]
    crate::browser_storage::forget_session();
}

/// A connection failure or refused project says nothing about the session.
fn update_session<T>(map: &mut Accounts, origin: &str, result: &Result<T, sam_lan_client::RequestError>) {
    match result {
        Ok(_) => {
            map.entry(key(origin)).or_default();
        }
        Err(error) if error.status == Some(401) => {
            map.remove(&key(origin));
            #[cfg(target_arch = "wasm32")]
            crate::browser_storage::forget_session();
        }
        Err(_) => {}
    }
}

/// Use the reply SAM already asked for, including when a project opens directly.
pub(crate) fn server_reply<T>(origin: &str, result: Result<T, sam_lan_client::RequestError>) -> Result<T, String> {
    if let Ok(mut map) = accounts().lock() {
        update_session(&mut map, origin, &result);
    }
    result.map_err(|error| error.to_string())
}

/// After closing the last project, keep its server available for Sign Out. Never guess between servers.
pub(crate) fn initial_server(origin: String) -> String {
    let origin = fixed_origin(origin);
    if origin.is_empty() && let Ok(map) = accounts().lock() && map.len() == 1 {
        return map.keys().next().cloned().unwrap_or_default();
    }
    origin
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
    accounts().lock().ok()?.get(&key(origin)).cloned().flatten()
}

/// One rule for the command column, the password form, the browser and the directory form.
pub(crate) struct Controls {
    pub(crate) sign_in: Btn<'static>,
    pub(crate) sign_out: Btn<'static>,
}

impl Controls {
    pub(crate) fn new(signed: bool, has_server: bool, busy: bool, open: bool) -> Self {
        let hold = if !has_server {
            Some("Type the server address first.")
        } else if open {
            Some("Close the open shared projects first.")
        } else if busy {
            Some("Wait for the server to finish.")
        } else {
            None
        };
        let sign_in = if signed { Some("You are signed in. Sign out first to use another account.") } else { hold };
        let sign_out = if signed { hold } else { Some("You are not signed in.") };
        Self {
            sign_in: Btn::new("Sign &In...").enabled(sign_in.is_none()).why(sign_in.unwrap_or_default()),
            sign_out: Btn::new("Sign O&ut").enabled(sign_out.is_none()).why(sign_out.unwrap_or_default()),
        }
    }

    pub(crate) fn submit(&self, caption: &'static str, filled: bool) -> Btn<'static> {
        let why = if self.sign_in.enabled && !filled { "Type the account name and the password." } else { self.sign_in.why };
        Btn::new(caption).enabled(self.sign_in.enabled && filled).why(why)
    }
}

/// One accessible label, with the server's account in the theme's heavier face. The dot is decorative.
fn status_text(origin: &str, account: Option<&str>, role: Option<&str>) -> egui::text::LayoutJob {
    let server = key(origin);
    let host = server.strip_prefix("https://").or_else(|| server.strip_prefix("http://")).unwrap_or(&server);
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::text::TextFormat { font_id: theme::font(theme::HEADING), color: theme::INK, ..Default::default() };
    let bold = egui::text::TextFormat { font_id: theme::semibold(theme::HEADING), ..plain.clone() };
    // One sentence, so that a language can order it its own way; the account is then found in it for its heavier face.
    let said = match (account, role) {
        (Some(name), Some(role)) => trs(format!("Signed in as {name} on {host} ({role})")),
        (Some(name), None) => trs(format!("Signed in as {name} on {host}")),
        (None, Some(role)) => trs(format!("Signed in to {host} ({role})")),
        (None, None) => trs(format!("Signed in to {host}")),
    };
    match account.and_then(|name| said.split_once(name).map(|(before, after)| (before, name, after))) {
        Some((before, name, after)) => {
            job.append(before, 0., plain.clone());
            job.append(name, 0., bold);
            job.append(after, 0., plain);
        }
        None => job.append(&said, 0., plain),
    }
    job
}

pub(crate) fn signed_line(ui: &mut egui::Ui, origin: &str, account: Option<&str>, role: Option<&str>) {
    crate::kit::row(ui, |ui| {
        let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(crate::layout::SP_SM), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), dot.width() / 2., theme::GREEN_TEXT);
        ui.add(egui::Label::new(status_text(origin, account, role)).wrap());
    });
}

/// A loaded catalog confirms access even when a saved session supplied no account name.
pub(crate) fn catalog_status(ui: &mut egui::Ui, origin: &str, loaded: bool) -> bool {
    let session = accounts().lock().ok().and_then(|map| map.get(&key(origin)).cloned());
    // Opening a link to one project is no sign-in: this person can still sign in as themselves.
    if session.as_ref().and_then(|account| account.as_deref()).is_some_and(sam_lan_client::sharing::is_visitor) {
        theme::strong(ui, tr("You opened a project with a link. Sign in to comment or edit."));
        return false;
    }
    if loaded || session.is_some() {
        signed_line(ui, origin, session.flatten().as_deref(), None);
        true
    } else {
        theme::strong(ui, tr("Not signed in"));
        false
    }
}

/// Show the status for this address and return the same state to the buttons.
pub(crate) fn status(ui: &mut egui::Ui, origin: &str) -> bool {
    catalog_status(ui, origin, false)
}

/// Sign out of `origin`: the server ends the session and this computer forgets it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sign_out(origin: &str) -> Result<String, String> {
    // web: blocking server call on the UI thread
    let result = ui_blocking!([()] sam_lan_client::Client::sign_out(origin.trim()));
    if result.is_ok() {
        forget(origin);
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
        forget(&origin);
        result.map(|()| format!("Signed out of {origin}."))
    }))
.map_err(|error| format!("Could not start the request: {error}"))
}

impl SignIn {
    pub(crate) fn new(origin: String) -> Self {
        Self {
            origin, account: String::new(), password: Hidden::default(), directory: false, waiting: None, error: None, focused: false,
            target: None,
            offer: None,
            asked: false,
            cloud: None,
            use_password: false,
            #[cfg(target_arch = "wasm32")]
            by_itself: false,
            #[cfg(target_arch = "wasm32")]
            leaving: None,
            #[cfg(not(target_arch = "wasm32"))]
            in_browser: None,
        }
    }

    /// The secret of the project link this sign-in is for. The server needs it to let in somebody it does not know yet.
    fn link(&self) -> Option<String> {
        match &self.target { Some(sam_domain::sharing::Target::Link(token)) => Some(token.clone()), _ => None }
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
        self.error = crate::browser_storage::leave_to_sign_in(self.origin.trim(), site, self.target.as_ref()).err();
    }

    /// SAM in the browser, back from the cloud site with its answer.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn finish_in_browser(&mut self, ctx: &egui::Context, fragment: String, kept: String) {
        let (origin, link) = (self.origin.trim().to_owned(), self.link());
        self.waiting = crate::jobs::spawn("sam-sign-in-browser", ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(sam_lan_client::cloud_sign_in::come_back(&origin, &fragment, &kept, link.as_deref()));
            if let Ok(id) = &result {
                remember(&origin, id);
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
        let (flag, link) = (cancelled.clone(), self.link());
        match crate::jobs::spawn("sam-sign-in-browser", ctx, move || {
            let result = attempt.finish(&flag, link.as_deref());
            if let Ok(id) = &result {
                remember(&origin, id);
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
            if let Ok(id) = &result {
                remember(&origin, id);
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
        #[cfg(target_arch = "wasm32")]
        {
            let now = ctx.input(|input| input.time);
            if self.by_itself && self.asked && self.offer.is_none() {
                self.by_itself = false;
                if self.waiting.is_none() && let Some(site) = self.cloud.clone() && crate::browser_storage::first_sign_in_of_this_tab() {
                    self.start_in_browser(ctx, &site);
                    self.leaving = self.error.is_none().then_some(now);
                }
            }
            // Until the server has said how people sign in, and while the page is on its way, no form stands here to be filled in for nothing.
            if self.offer.is_some() || self.leaving.is_some_and(|since| now - since < 8.) {
                theme::heading(ui, "Sign In");
                ui.label(tr("Signing in…"));
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return (false, None);
            }
        }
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
        let mut submit = false;
        // On the cloud only "Sign in with Sam&Sain" shows, the password form behind a small link.
        let simple = offered && crate::menus::browser() && !self.use_password;
        theme::heading(ui, if crate::menus::browser() { "Sign In" } else { "Sign In to SAM Server" });
        let signed = status(ui, &self.origin);
        let controls = Controls::new(signed, !self.origin.trim().is_empty(), busy, false);
        let sign_in = controls.submit("&Sign In", !self.account.trim().is_empty() && !self.password.0.is_empty());
        let ready = sign_in.enabled;
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, kit::beside_commands(ui, 380.));
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                ui.label(egui::RichText::new(trs(format!("Server: {}", self.origin.trim()))).color(theme::SECONDARY));
                if offered {
                    if kit::button(ui, controls.submit("Sign in &with Sam&&Sain", true).default()).clicked() {
                        open_browser = true;
                    }
                    ui.label(egui::RichText::new(if cfg!(target_arch = "wasm32") { tr("You need no SAM password.") } else { tr("Opens your browser. You need no SAM password.") }).color(theme::SECONDARY));
                    ui.add_space(SP_XS);
                    if simple {
                        if ui.link(tr("Use a SAM password")).clicked() {
                            self.use_password = true;
                        }
                    } else {
                        ui.label(tr("Or use a SAM password:"));
                    }
                }
                if !simple {
                crate::layout::form_grid("sign-in").show(ui, |ui| {
                    let caption = ui.label(tr("Account"));
                    let account = ui.add_enabled_ui(!busy, |ui| ui.add_sized([field_width(ui), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.account))).inner.labelled_by(caption.id);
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
                // The company directory password is the desktop's own; Sam&Sain Cloud has no directory sign-in.
                if !(offered && crate::menus::browser()) {
                    kit::mn_checkbox(ui, &mut self.directory, "Use my company &directory password");
                    ui.label(egui::RichText::new(tr("Only when your server is set up for directory sign-in; ask IT if you are not sure.")).color(theme::SECONDARY));
                }
                }
                if in_browser {
                    ui.label(tr("Finish signing in in your browser, then come back here."));
                } else if busy {
                    ui.label(tr("Signing in…"));
                }
                if let Some(error) = &self.error {
                    ui.add(egui::Label::new(egui::RichText::new(told(error)).color(theme::CRITICAL)).wrap());
                }
                if !simple {
                    ui.label(
                        egui::RichText::new(tr("The password goes to the server over its encrypted connection and is not kept on this computer."))
.color(theme::SECONDARY),
);
                }
            });
            kit::command_column(ui, |col| {
                // One main button: Sign In steps back when the cloud sign-in is offered above.
                if !simple && col.button(if offered { sign_in } else { sign_in.default() }) {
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

/// As wide as a name needs, or what a phone has beside the captions.
fn field_width(ui: &egui::Ui) -> f32 { (kit::beside_commands(ui, 380.) - 130.).min(crate::layout::W_LONG - 60.) }

/// A password field in a form grid row: its caption, then the text drawn as dots. Returns the field's response.
pub(crate) fn password_field(ui: &mut egui::Ui, caption: &str, value: &mut String) -> egui::Response {
    let label = ui.label(told(caption));
    ui.add_sized([field_width(ui), ui.spacing().interact_size.y], egui::TextEdit::singleline(value).password(true)).labelled_by(label.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_buttons_offer_only_the_next_action() {
        for signed in [false, true] {
            for has_server in [false, true] {
                for busy in [false, true] {
                    for open in [false, true] {
                        let buttons = Controls::new(signed, has_server, busy, open);
                        let available = has_server && !busy && !open;
                        assert_eq!(buttons.sign_in.enabled, available && !signed);
                        assert_eq!(buttons.sign_out.enabled, available && signed);
                        assert_eq!(buttons.submit("Sign In", true).enabled, buttons.sign_in.enabled);
                        assert!(!buttons.submit("Sign In", false).enabled);
                        for button in [buttons.sign_in, buttons.sign_out] {
                            assert_eq!(button.why.is_empty(), button.enabled);
                        }
                    }
                }
            }
        }
        assert!(Controls::new(true, true, false, false).sign_in.why.contains("Sign out first"));
    }

    #[test]
    fn saved_sessions_are_scoped_to_the_server_and_expire_on_unauthorized() {
        let mut map = Accounts::new();
        let first = "https://team.example";
        let other = "https://other.example";
        map.insert(key(first), Some("Alex".to_owned()));
        update_session(&mut map, first, &Ok(()));
        update_session(&mut map, other, &Ok(()));
        assert_eq!(map[other], None);
        for status in [None, Some(403), Some(503), Some(401)] {
            let error = sam_lan_client::RequestError::new(status, None, "Unavailable");
            update_session(&mut map, "https://TEAM.example:443/", &Err::<(), _>(error));
            if status == Some(401) {
                assert!(!map.contains_key(first));
            } else {
                assert_eq!(map[first].as_deref(), Some("Alex"));
            }
            assert!(map.contains_key(other));
        }
    }

    #[test]
    fn status_emphasizes_the_account_and_identifies_the_server() {
        let job = status_text(" https://TEAM.example:8443/ ", Some("Alex"), None);
        assert_eq!(job.text, "Signed in as Alex on team.example:8443");
        // The account name is the one section in the heading's semibold face.
        let bold: Vec<_> = job.sections.iter().filter(|section| section.format.font_id == theme::semibold(theme::HEADING)).collect();
        assert_eq!(bold.len(), 1, "one emphasised section");
        assert_eq!(status_text("https://team.example", None, None).text, "Signed in to team.example");
        assert_eq!(key("https://TEAM.example:443/"), key("https://team.example"));
        assert_ne!(key("https://team.example:8443"), key("https://team.example"));
    }
}
