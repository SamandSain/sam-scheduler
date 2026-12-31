//! LDAP sign-in on the desktop: the administrator's LDAP settings page and
//! the directory sign-in beside SAM Sign-In. The standard behaviour keeps an authentication mode (Native or LDAP) and, for LDAP, a list
//! of directory servers with their URL, Use SSL, the search base directory node, the account that searches, the
//! attribute the standard USER_NAME maps to and Chase Referrals; this page shows the same, OFF by default, plus SAM's own
//! two additions (the CA certificate file that SSL trusts, and which SAM accounts sign in through the directory).
//! The rules are the server's. Passwords are masked on screen, sent only in their request, never written to disk
//! by SAM, never logged, and hidden from this window's Debug text; the session is kept exactly as a SAM password
//! sign-in keeps it (Windows DPAPI, `sam_lan_client` sign-in store). Each call runs on its own thread.
use crate::lang::{told, tr, trs};
use eframe::egui;
use sam_lan_client::{
    Client,
    ldap::{BindPassword, LdapPreview, LdapReading, LdapRequest, LdapServer},
};
use std::{
    collections::BTreeMap,
    fmt,
    sync::mpsc::{Receiver, TryRecvError},
};

/// A password typed into this window. Its Debug text never shows it.
#[derive(Default)]
pub(crate) struct Typed(String);
impl fmt::Debug for Typed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "<empty>" } else { "<hidden>" })
    }
}
impl Typed {
    /// Empty the field once its request is built (the text stays only in that request).
    fn take(&mut self) -> String {
        std::mem::take(&mut self.0)
    }
}

/// One labelled grid row with a hint, as the other dialogs lay theirs out.
fn row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    let label = ui.label(told(label));
    ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG), ui.spacing().interact_size.y], egui::TextEdit::singleline(value).hint_text(told(hint))).labelled_by(label.id);
    ui.end_row();
}

fn password(ui: &mut egui::Ui, label: &str, value: &mut Typed) {
    crate::kit::row(ui, |ui| {
        let label = ui.label(told(label));
        ui.add(egui::TextEdit::singleline(&mut value.0).password(true).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(label.id);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn run<T: Send + 'static>(ctx: &egui::Context, name: &str, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<Receiver<Result<T, String>>, String> {
    crate::jobs::spawn(name, ctx, work).map_err(|error| format!("Could not start the request: {error}"))
}
#[cfg(target_arch = "wasm32")]
fn run<T: 'static>(ctx: &egui::Context, name: &str, work: impl std::future::Future<Output = Result<T, String>> + 'static) -> Result<Receiver<Result<T, String>>, String> {
    crate::jobs::spawn(name, ctx, work).map_err(|error| format!("Could not start the request: {error}"))
}

fn poll<T>(waiting: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
    let answer = match waiting.as_ref()?.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err("The request stopped before it answered.".into()),
    };
    *waiting = None;
    Some(answer)
}

// ---- Directory sign-in -------------------------------------------------------------------------------------------

#[derive(Debug)]
pub(crate) struct LdapSignIn {
    pub origin: String,
    username: String,
    password: Typed,
    waiting: Option<Receiver<Result<String, String>>>,
}

impl LdapSignIn {
    pub(crate) fn new(origin: String) -> Self {
        Self { origin, username: std::env::var("SAM_LAN_ACCOUNT").unwrap_or_default(), password: Typed::default(), waiting: None }
    }

    /// (back to Open Shared Project, outcome).
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut outcome = poll(&mut self.waiting);
        let signed_in = matches!(outcome, Some(Ok(_)));
        crate::theme::heading(ui, "Directory (LDAP) Sign-In");
        let busy = self.waiting.is_some();
        crate::layout::form_grid("ldap-sign-in").show(ui, |ui| {
            row(ui, "SAM Server", &mut self.origin, "https://sam.example:8443");
        });
        let signed = crate::sign_in_ui::status(ui, &self.origin);
        let controls = crate::sign_in_ui::Controls::new(signed, !self.origin.trim().is_empty(), busy, false);
        ui.label(tr("Use your company directory password. The server checks it against its LDAP servers and SAM keeps no copy of it."));
        crate::layout::form_grid("ldap-account").show(ui, |ui| {
            row(ui, "Username", &mut self.username, "");
        });
        password(ui, "Directory password", &mut self.password);
        let sign_in = controls.submit("Sign In", !self.username.trim().is_empty() && !self.password.0.is_empty());
        let mut back = signed_in;
        crate::kit::row(ui, |ui| {
            if crate::kit::button(ui, sign_in.default()).clicked() {
                let (origin, username, secret) = (self.origin.trim().to_owned(), self.username.trim().to_owned(), self.password.take());
                let shown = origin.clone();
                match run(ctx, "sam-ldap-sign-in", crate::jobs::job!(move {
                    crate::jobs::wait!(Client::sign_in_ldap(&origin, &username, &secret))
.inspect(|account| crate::sign_in_ui::remember(&origin, account))
.map(|account| format!("Signed in to {shown} as {account} through the directory."))
                })) {
                    Ok(rx) => {
                        self.waiting = Some(rx);
                        outcome = Some(Ok("Signing in through the directory…".into()));
                    }
                    Err(error) => outcome = Some(Err(error)),
                }
            }
            if ui.add_enabled(!busy, crate::kit::cmd("Back")).clicked() {
                back = true;
            }
        });
        (back, outcome)
    }
}

// ---- LDAP settings (administrators) ------------------------------------------------------------------------------

#[derive(Debug)]
enum Done {
    Read(Box<LdapReading>),
    Previewed(LdapPreview),
    Saved,
}

#[derive(Debug)]
pub(crate) struct LdapSettings {
    pub origin: String,
    reading: Option<LdapReading>,
    servers: Vec<LdapServer>,
    enabled: bool,
    /// SAM account -> directory name, as rows the page edits.
    accounts: Vec<(String, String)>,
    bind_password: Typed,
    clear_bind_password: bool,
    review: Option<(LdapRequest, LdapPreview)>,
    waiting: Option<Receiver<Result<Done, String>>>,
}

impl LdapSettings {
    pub(crate) fn new(origin: String) -> Self {
        Self {
            origin, reading: None, servers: Vec::new(), enabled: false, accounts: Vec::new(), bind_password: Typed::default(),
            clear_bind_password: false, review: None, waiting: None,
        }
    }

    fn load(&mut self, reading: LdapReading) {
        self.enabled = reading.settings.enabled;
        self.servers = reading.settings.servers.clone();
        self.accounts = reading.accounts.iter().map(|(a, d)| (a.clone(), d.clone())).collect();
        self.bind_password = Typed::default();
        self.clear_bind_password = false;
        self.review = None;
        self.reading = Some(reading);
    }

    /// The save request of what the page shows. The typed search password goes into it and leaves the field.
    pub(crate) fn request(&mut self) -> Result<LdapRequest, String> {
        let reading = self.reading.as_ref().ok_or("Load the LDAP settings first.")?;
        let mut accounts = BTreeMap::new();
        for (account, name) in &self.accounts {
            let (account, name) = (account.trim(), name.trim());
            if account.is_empty() && name.is_empty() {
                continue;
            }
            if account.is_empty() || name.is_empty() {
                return Err("Give each mapped account both its SAM account and its directory name.".into());
            }
            if accounts.insert(account.to_owned(), name.to_owned()).is_some() {
                return Err(format!("{account} is listed twice."));
            }
        }
        let bind_password = if self.clear_bind_password {
            BindPassword::Clear
        } else if self.bind_password.0.is_empty() {
            BindPassword::Keep
        } else {
            BindPassword::Set { value: self.bind_password.take() }
        };
        Ok(LdapRequest {
            expected_revision: reading.revision,
            settings: sam_lan_client::ldap::LdapSettings { enabled: self.enabled, servers: self.servers.clone() },
            bind_password,
            accounts,
        })
    }

    fn server_editor(ui: &mut egui::Ui, index: usize, server: &mut LdapServer) -> bool {
        let mut remove = false;
        egui::CollapsingHeader::new(trs(format!("LDAP server {}: {}", index + 1, server.url))).id_salt(("ldap-server", index)).default_open(true).show(ui, |ui| {
            crate::layout::form_grid(("ldap-server-grid", index)).show(ui, |ui| {
                row(ui, "URL", &mut server.url, "ldaps://directory.example.com:636");
                ui.label(tr("Use SSL"));
                let mut ssl = server.uses_ssl();
                if ui.checkbox(&mut ssl, "").changed() {
                    server.set_ssl(ssl);
                }
                ui.end_row();
                row(ui, "Search base directory node", &mut server.base_dn, "ou=people,dc=example,dc=com");
                row(ui, "Search account (bind DN)", &mut server.bind_dn, "cn=sam-search,dc=example,dc=com");
                row(ui, "USER_NAME maps to attribute", &mut server.user_attribute, "uid or sAMAccountName");
                ui.label(tr("Chase referrals"));
                ui.checkbox(&mut server.chase_referrals, tr("kept; SAM does not follow referrals"));
                ui.end_row();
                ui.label(tr("Time limit (seconds)"));
                ui.add(egui::DragValue::new(&mut server.timeout_seconds).range(1..=60));
                ui.end_row();
                row(ui, "CA certificate file (SSL)", &mut server.ca_certificate_file, if cfg!(windows) { "C:\\SAM\\directory-ca.pem" } else { "/etc/sam/directory-ca.pem" });
            });
            remove = ui.small_button(tr("Remove Server")).clicked();
        });
        remove
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut outcome = match poll(&mut self.waiting) {
            Some(Ok(Done::Read(reading))) => {
                self.load(*reading);
                Some(Ok("LDAP settings read.".to_owned()))
            }
            Some(Ok(Done::Previewed(preview))) => {
                if let Some((_, slot)) = &mut self.review { *slot = preview; }
                Some(Ok("Review the LDAP changes. Nothing is saved until Confirm.".to_owned()))
            }
            Some(Ok(Done::Saved)) => {
                self.review = None;
                let origin = self.origin.trim().to_owned();
                match run(ctx, "sam-ldap-settings", crate::jobs::job!(move { crate::jobs::wait!(Client::from_env(&origin)?.ldap_settings())
.map(|r| Done::Read(Box::new(r))).map_err(|e| e.to_string()) })) {
                    Ok(rx) => self.waiting = Some(rx),
                    Err(error) => return (false, Some(Err(error))),
                }
                Some(Ok("LDAP settings saved.".to_owned()))
            }
            Some(Err(error)) => {
                self.review = None;
                Some(Err(error))
            }
            None => None,
        };
        let busy = self.waiting.is_some();
        crate::theme::heading(ui, "LDAP Sign-In");
        crate::sign_in_ui::status(ui, &self.origin);
        ui.small(tr("LDAP authentication settings, kept by SAM's server. Off until an administrator turns it on."));
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("SAM Server"));
            ui.add(egui::TextEdit::singleline(&mut self.origin)).labelled_by(label.id);
            if ui.add_enabled(!busy && !self.origin.trim().is_empty(), crate::kit::cmd("Load")).clicked() {
                let origin = self.origin.trim().to_owned();
                match run(ctx, "sam-ldap-settings", crate::jobs::job!(move { crate::jobs::wait!(Client::from_env(&origin)?.ldap_settings())
.map(|r| Done::Read(Box::new(r))).map_err(|e| e.to_string()) })) {
                    Ok(rx) => self.waiting = Some(rx),
                    Err(error) => outcome = Some(Err(error)),
                }
            }
        });
        let mut close = false;
        if let Some((_, preview)) = &self.review {
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Review"));
            if preview.lines.is_empty() {
                ui.label(tr("Reviewing on the server…"));
            }
            for line in &preview.lines {
                ui.label(told(line));
            }
            let ready = !busy && !preview.preview_sha256.is_empty();
            crate::kit::row(ui, |ui| {
                if ui.add_enabled(ready, crate::kit::cmd("Confirm")).clicked()
                    && let Some((request, preview)) = self.review.clone()
                {
                    let origin = self.origin.trim().to_owned();
                    match run(ctx, "sam-ldap-save", crate::jobs::job!(move { crate::jobs::wait!(Client::from_env(&origin)?.commit_ldap(&request, &preview.preview_sha256))
.map(|_| Done::Saved).map_err(|e| e.to_string()) })) {
                        Ok(rx) => self.waiting = Some(rx),
                        Err(error) => outcome = Some(Err(error)),
                    }
                }
                if ui.add_enabled(!busy, crate::kit::cmd("Back to Edit")).clicked() {
                    self.review = None;
                }
            });
            return (false, outcome);
        }
        if self.reading.is_some() {
            crate::kit::row(ui, |ui| {
                ui.label(tr("Authentication mode"));
                ui.radio_value(&mut self.enabled, false, tr("Native (SAM passwords and tokens)"));
                ui.radio_value(&mut self.enabled, true, tr("LDAP"));
            });
            egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                let mut remove = None;
                for (index, server) in self.servers.iter_mut().enumerate() {
                    if Self::server_editor(ui, index, server) { remove = Some(index); }
                }
                if let Some(index) = remove { self.servers.remove(index); }
                if self.servers.len() < 8 && ui.add(crate::kit::cmd("Add LDAP Server")).clicked() {
                    self.servers.push(LdapServer::new_row());
                }
                crate::kit::rule(ui);
                let saved = self.reading.as_ref().is_some_and(|r| r.bind_password_saved);
                ui.label(if saved { tr("Search account password: saved (never shown)") } else { tr("Search account password: none saved") });
                password(ui, "New search account password", &mut self.bind_password);
                ui.checkbox(&mut self.clear_bind_password, tr("Remove the saved search account password"));
                crate::kit::rule(ui);
                crate::theme::strong(ui, tr("Accounts that sign in through the directory"));
                let mut drop = None;
                for (index, (account, name)) in self.accounts.iter_mut().enumerate() {
                    crate::kit::row(ui, |ui| {
                        ui.add(egui::TextEdit::singleline(account).hint_text(tr("SAM account")).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)));
                        ui.add(egui::TextEdit::singleline(name).hint_text(tr("Directory name (USER_NAME)")).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)));
                        if ui.small_button(tr("Remove")).clicked() { drop = Some(index); }
                    });
                }
                if let Some(index) = drop { self.accounts.remove(index); }
                if ui.add(crate::kit::cmd("Add Account")).clicked() {
                    self.accounts.push((String::new(), String::new()));
                }
            });
        } else {
            ui.label(tr("Load the server's LDAP settings to change them (administrators only)."));
        }
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(!busy && self.reading.is_some(), crate::kit::cmd("Preview Changes")).clicked() {
                match self.request() {
                    Ok(request) => {
                        let origin = self.origin.trim().to_owned();
                        let sent = request.clone();
                        match run(ctx, "sam-ldap-preview", crate::jobs::job!(move { crate::jobs::wait!(Client::from_env(&origin)?.preview_ldap(&sent))
.map(Done::Previewed).map_err(|e| e.to_string()) })) {
                            Ok(rx) => {
                                self.waiting = Some(rx);
                                self.review = Some((request, LdapPreview::default()));
                            }
                            Err(error) => outcome = Some(Err(error)),
                        }
                    }
                    Err(error) => outcome = Some(Err(error)),
                }
            }
            close = ui.add_enabled(!busy, crate::kit::cmd("Close")).clicked();
        });
        (close, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> LdapSettings {
        let mut page = LdapSettings::new("https://sam.example:8443".into());
        page.load(LdapReading { revision: 3, bind_password_saved: true, ..LdapReading::default() });
        page
    }

    #[test]
    fn the_page_starts_off_and_keeps_the_saved_search_password_unless_told() {
        let mut page = loaded();
        let request = page.request().unwrap();
        assert!(!request.settings.enabled);
        assert_eq!(request.expected_revision, 3);
        assert_eq!(request.bind_password, BindPassword::Keep);
        page.bind_password = Typed("s3cret".into());
        assert!(!format!("{page:?}").contains("s3cret"), "the typed password never shows in Debug text");
        let request = page.request().unwrap();
        assert_eq!(request.bind_password, BindPassword::Set { value: "s3cret".into() });
        assert!(page.bind_password.0.is_empty(), "the field empties once the request holds the password");
        page.clear_bind_password = true;
        assert_eq!(page.request().unwrap().bind_password, BindPassword::Clear);
    }

    #[test]
    fn account_rows_need_both_names_once() {
        let mut page = loaded();
        page.accounts = vec![("ann".into(), "ann.smith".into()), (String::new(), String::new())];
        assert_eq!(page.request().unwrap().accounts.len(), 1, "an empty row is left out");
        page.accounts.push(("bob".into(), String::new()));
        assert!(page.request().is_err());
        page.accounts = vec![("ann".into(), "a".into()), ("ann".into(), "b".into())];
        assert!(page.request().is_err());
    }

    #[test]
    fn the_sign_in_window_hides_its_password() {
        let mut window = LdapSignIn::new("https://sam.example:8443".into());
        window.password = Typed("directory-pass".into());
        assert!(!format!("{window:?}").contains("directory-pass"));
    }
}
