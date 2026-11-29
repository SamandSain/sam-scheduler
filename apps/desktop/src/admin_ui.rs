//! The SAM accounts window (SAM-only server administration, not Admin > Users) with its Profiles page
//! (SAM security profiles: named privilege sets, not security profiles). A server
//! administrator lists accounts, picks an action, reviews the server's Preview in Review Changes and
//! confirms it. A new token is shown once, in this window, and is dropped when it is dismissed.
use crate::lan::admin::{self, Operation, Reply};
use crate::{app::App, dialogs::footer_enabled};
use eframe::egui;
use serde_json::{Value, json};
use std::{fmt, sync::mpsc::{Receiver, TryRecvError}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act { Create, Disable, Enable, Rotate, Revoke, SetPassword, RevokePassword, RevokeSessions, Grant, ChangeRole, RemoveRole, MakeAdmin, RemoveAdmin, Delete }

const ACTS: [Act; 14] = [Act::Create, Act::Disable, Act::Enable, Act::SetPassword, Act::RevokePassword,
    Act::RevokeSessions, Act::Rotate, Act::Revoke, Act::Grant, Act::ChangeRole, Act::RemoveRole, Act::MakeAdmin, Act::RemoveAdmin, Act::Delete];

impl Act {
    fn label(self) -> &'static str {
        match self {
            Self::Create => "Create account", Self::Disable => "Disable account", Self::Enable => "Enable account",
            Self::Rotate => "Rotate token", Self::Revoke => "Revoke token", Self::Grant => "Grant project role",
            Self::ChangeRole => "Change project role", Self::RemoveRole => "Remove project role",
            Self::MakeAdmin => "Make administrator", Self::RemoveAdmin => "Remove administrator",
            Self::SetPassword => "Set or reset password", Self::RevokePassword => "Revoke password",
            Self::RevokeSessions => "End password sessions",
            Self::Delete => "Delete account",
        }
    }
    fn wire(self) -> &'static str {
        match self {
            Self::Create => "create", Self::Disable => "disable", Self::Enable => "enable", Self::Rotate => "rotate-token",
            Self::Revoke => "revoke-token", Self::Grant => "grant", Self::ChangeRole => "change-role",
            Self::RemoveRole => "remove-grant", Self::MakeAdmin => "make-admin", Self::RemoveAdmin => "remove-admin",
            Self::SetPassword => "set-password", Self::RevokePassword => "revoke-password",
            Self::RevokeSessions => "revoke-sessions",
            Self::Delete => "delete",
        }
    }
    fn needs_project(self) -> bool { matches!(self, Self::Grant | Self::ChangeRole | Self::RemoveRole) }
    fn needs_role(self) -> bool { matches!(self, Self::Grant | Self::ChangeRole) }
}

#[derive(Default)]
struct Secret(String);
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("<hidden>") }
}

#[derive(Debug)]
struct Row {
    id: String,
    disabled: bool,
    deleted: bool,
    has_token: bool,
    has_password: bool,
    administrator: bool,
    revision: i64,
    grants: Vec<(String, String)>,
}

impl Row {
    fn parse(value: &Value) -> Option<Self> {
        Some(Self {
            id: value["account_id"].as_str()?.into(),
            disabled: value["disabled"].as_bool()?,
            deleted: value["deleted"].as_bool().unwrap_or(false),
            has_token: value["has_token"].as_bool()?,
            has_password: value["has_password"].as_bool().unwrap_or(false),
            administrator: value["administrator"].as_bool()?,
            revision: value["revision"].as_i64()?,
            grants: value["grants"].as_array()?.iter()
.map(|g| Some((g["project_id"].as_str()?.to_owned(), g["profile"].as_str().or(g["role"].as_str())?.to_owned()))).collect::<Option<_>>()?,
        })
    }
    fn label(&self) -> String {
        if self.deleted {
            return format!("{} · deleted · name kept in history", self.id);
        }
        let roles = if self.grants.is_empty() { "no project roles".to_owned() }
            else { self.grants.iter().map(|(p, r)| format!("{p} {r}")).collect::<Vec<_>>().join(", ") };
        let credential = match (self.has_token, self.has_password) {
            (true, true) => "token and password",
            (true, false) => "token",
            (false, true) => "password",
            (false, false) => "no sign-in credential",
        };
        format!("{} · {} · {} · {}{}", self.id, if self.disabled { "disabled" } else { "enabled" },
            credential, if self.administrator { "administrator · " } else { "" }, roles)
    }
}

#[derive(Debug)]
struct Review {
    request: Value,
    sha: String,
    lines: Vec<String>,
    /// True when this review is of a profile change (its Commit goes to the profiles route).
    profile: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page { Accounts, Profiles }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ProfileAct { Create, Edit, Delete }

#[derive(Debug)]
struct ProfileRow {
    name: String,
    builtin: bool,
    privileges: Vec<String>,
    grants: i64,
    revision: i64,
}

impl ProfileRow {
    fn parse(value: &Value) -> Option<Self> {
        Some(Self {
            name: value["profile_name"].as_str()?.into(),
            builtin: value["builtin"].as_bool()?,
            privileges: value["privileges"].as_array()?.iter().map(|p| p.as_str().map(str::to_owned)).collect::<Option<_>>()?,
            grants: value["grants"].as_i64()?,
            revision: value["revision"].as_i64()?,
        })
    }
    fn label(&self) -> String {
        format!("{} · {} · {} privilege(s) · {} grant(s) · revision {}", self.name,
            if self.builtin { "built in" } else { "custom" }, self.privileges.len(), self.grants, self.revision)
    }
}

#[derive(Debug)]
pub(crate) struct Accounts {
    origin: String,
    rows: Option<Vec<Row>>,
    selected: Option<usize>,
    act: Act,
    new_name: String,
    create_with_password: bool,
    password: Secret,
    confirmation: Secret,
    project: String,
    role: String,
    page: Page,
    profiles: Option<Vec<ProfileRow>>,
    /// The privilege catalog the server returned with the profile list: (id, words).
    catalog: Vec<(String, String)>,
    profile_selected: Option<usize>,
    profile_act: ProfileAct,
    profile_name: String,
    profile_checks: Vec<bool>,
    /// The privilege template last picked on the Profiles page and the words about ids the server did not offer.
    template: Option<usize>,
    template_note: Option<String>,
    review: Option<Review>,
    token: Option<(String, Secret)>,
    waiting: Option<Receiver<Reply>>,
    committing: bool,
    /// LDAP Sign-In Settings was pressed; the dialog opens the page.
    ldap_page: bool,
}

impl Accounts {
    pub(crate) fn new(origin: String) -> Self {
        Self { origin, rows: None, selected: None, act: Act::Disable, new_name: String::new(), project: String::new(),
               create_with_password: false, password: Secret::default(), confirmation: Secret::default(),
               role: "Viewer".into(), page: Page::Accounts, profiles: None, catalog: Vec::new(),
               profile_selected: None, profile_act: ProfileAct::Create, profile_name: String::new(), profile_checks: Vec::new(), template: None, template_note: None, review: None, token: None, waiting: None, committing: false, ldap_page: false }
    }

    fn request(&self) -> Result<Value, String> {
        if self.act == Act::Create {
            let name = self.new_name.trim();
            if name.is_empty() { return Err("Type the new account name.".into()); }
            return Ok(json!({"action": "create", "account_id": name, "expected_revision": 0}));
        }
        let row = self.selected.and_then(|i| self.rows.as_ref()?.get(i)).ok_or("Select an account.")?;
        let mut request = json!({"action": self.act.wire(), "account_id": row.id, "expected_revision": row.revision});
        if self.act.needs_project() {
            if self.project.trim().is_empty() { return Err("Type the project ID.".into()); }
            request["project_id"] = json!(self.project.trim());
        }
        if self.act.needs_role() { request["profile"] = json!(self.role); }
        Ok(request)
    }

    fn profile_request(&self) -> Result<Value, String> {
        let privileges = |me: &Self| -> Vec<String> {
            me.catalog.iter().zip(&me.profile_checks).filter(|(_, on)| **on).map(|((id, _), _)| id.clone()).collect()
        };
        if self.profile_act == ProfileAct::Create {
            let name = self.profile_name.trim();
            if name.is_empty() { return Err("Type the new profile name.".into()); }
            return Ok(json!({"action": "create", "profile_name": name, "expected_revision": 0, "privileges": privileges(self)}));
        }
        let row = self.profile_selected.and_then(|i| self.profiles.as_ref()?.get(i)).ok_or("Select a profile.")?;
        if self.profile_act == ProfileAct::Delete {
            return Ok(json!({"action": "delete", "profile_name": row.name, "expected_revision": row.revision}));
        }
        Ok(json!({"action": "edit", "profile_name": row.name, "expected_revision": row.revision, "privileges": privileges(self)}))
    }

    fn profile_names(&self) -> Vec<String> {
        match &self.profiles {
            Some(rows) if !rows.is_empty() => rows.iter().map(|r| r.name.clone()).collect(),
            _ => vec!["Viewer".to_owned(), "Editor".to_owned()],
        }
    }

    fn start(&mut self, ctx: &egui::Context, operation: Operation) -> Result<(), String> {
        self.waiting = Some(admin::start(ctx, self.origin.trim().into(), operation)?);
        Ok(())
    }

    fn receive(&mut self, reply: Reply, ctx: &egui::Context) -> Result<String, String> {
        match reply {
            Reply::List(result) => {
                let value = result?;
                let rows = value.as_array().ok_or("The server returned an unexpected account list.")?
.iter().map(|v| Row::parse(v).ok_or("The server returned an unexpected account.")).collect::<Result<Vec<_>, _>>()?;
                let keep = self.selected.and_then(|i| self.rows.as_ref()?.get(i)).map(|r| r.id.clone());
                self.selected = keep.and_then(|id| rows.iter().position(|r| r.id == id));
                let count = rows.len();
                self.rows = Some(rows);
                Ok(format!("Loaded {count} SAM account(s)."))
            }
            Reply::Preview(result) => {
                let value = result.map_err(|e| { self.review = None; e })?;
                let sha = value["preview_sha256"].as_str().ok_or("The server returned no Preview identity.")?.to_owned();
                let effects = value["effects"].as_array().ok_or("The server returned no effects.")?;
                let mut lines: Vec<String> = effects.iter().filter_map(|e| e.as_str().map(str::to_owned)).collect();
                if let (Some(before), Some(after)) = (Row::parse(&value["before"]), Row::parse(&value["after"])) {
                    lines.push(format!("Before: {}", before.label()));
                    lines.push(format!("After: {}", after.label()));
                } else if let Some(after) = Row::parse(&value["after"]) {
                    lines.push(format!("After: {}", after.label()));
                }
                let request = value.get("request").ok_or("The server returned no reviewed account request.")?.clone();
                self.review = Some(Review { request, sha, lines, profile: false });
                Ok("Review the change, then confirm it.".into())
            }
            Reply::Profiles(result) => {
                let value = result?;
                // The privileges, then the access items an older server may not list (they ride in the same list).
                let catalog: Vec<(String, String)> = value["privileges"].as_array().ok_or("The server returned no privilege list.")?
.iter().chain(value["access_items"].as_array().into_iter().flatten()).map(|p| Some((p["id"].as_str()?.to_owned(), p["label"].as_str()?.to_owned()))).collect::<Option<_>>()
.ok_or("The server returned an unexpected privilege.")?;
                let rows = value["profiles"].as_array().ok_or("The server returned an unexpected profile list.")?
.iter().map(|v| ProfileRow::parse(v).ok_or("The server returned an unexpected profile.")).collect::<Result<Vec<_>, _>>()?;
                if self.profile_checks.len() != catalog.len() { self.profile_checks = vec![false; catalog.len()]; }
                let keep = self.profile_selected.and_then(|i| self.profiles.as_ref()?.get(i)).map(|r| r.name.clone());
                self.profile_selected = keep.and_then(|name| rows.iter().position(|r| r.name == name));
                self.catalog = catalog;
                let count = rows.len();
                self.profiles = Some(rows);
                Ok(format!("Loaded {count} SAM profile(s)."))
            }
            Reply::ProfilePreview(result) => {
                let value = result.map_err(|e| { self.review = None; e })?;
                let sha = value["preview_sha256"].as_str().ok_or("The server returned no Preview identity.")?.to_owned();
                let effects = value["effects"].as_array().ok_or("The server returned no effects.")?;
                let mut lines: Vec<String> = effects.iter().filter_map(|e| e.as_str().map(str::to_owned)).collect();
                if let Some(before) = ProfileRow::parse(&value["before"]) { lines.push(format!("Before: {}", before.label())); }
                if let Some(after) = ProfileRow::parse(&value["after"]) { lines.push(format!("After: {}", after.label())); }
                self.review = Some(Review { request: self.profile_request()?, sha, lines, profile: true });
                Ok("Review the change, then confirm it.".into())
            }
            Reply::ProfileCommit(result) => {
                self.review = None;
                self.committing = false;
                let value = result?;
                let name = value["request"]["profile_name"].as_str().unwrap_or_default().to_owned();
                self.start(ctx, Operation::ListProfiles)?;
                Ok(format!("Profile {name} saved."))
            }
            Reply::Commit(result) => {
                self.review = None;
                self.committing = false;
                let value = result?;
                let account = value["request"]["account_id"].as_str().unwrap_or_default().to_owned();
                if value["after"]["deleted"].as_bool() == Some(true) {
                    if let Some(rows) = self.rows.as_mut() { rows.retain(|row| row.id != account); }
                    self.selected = None;
                    return Ok(format!("Account {account} deleted. Its name remains in history."));
                }
                if let Some(token) = value["token"].as_str() { self.token = Some((account.clone(), Secret(token.to_owned()))); }
                self.start(ctx, Operation::List)?;
                Ok(format!("Account {account} saved at revision {}.", value["after"]["revision"]))
            }
        }
    }

    pub(crate) fn show(&mut self, _app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "SAM Accounts");
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    let result = self.receive(reply, ctx);
                    if result.is_err() { self.committing = false; }
                    outcome = Some(result);
                }
                Err(TryRecvError::Empty) => {
                    ui.label("Contacting the SAM server…");
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return (false, None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.review = None;
                    outcome = Some(Err("The accounts request stopped. Load the accounts again.".into()));
                }
            }
        }
        let mut close = false;
        let mut operation = None;
        if let Some((account, token)) = self.token.as_ref().map(|(a, t)| (a.clone(), t.0.clone())) {
            ui.label(format!("New token for {account}. It is shown only once. Copy it now."));
            let mut shown = token.clone();
            let label = ui.label("New token");
            ui.add(egui::TextEdit::singleline(&mut shown).desired_width(520.)).labelled_by(label.id);
            ui.horizontal(|ui| {
                if ui.add(crate::kit::cmd("Copy Token")).clicked() { ui.ctx().copy_text(token.clone()); }
                if ui.add(crate::kit::cmd("I Have Saved The Token")).clicked() { self.token = None; }
            });
            return (false, outcome);
        }
        if let Some(review) = self.review.as_ref().map(|r| (r.request.clone(), r.sha.clone(), r.lines.clone(), r.profile)) {
            crate::theme::heading(ui, "Review Changes");
            egui::ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                for line in &review.2 { ui.label(line); }
            });
            let confirm_label = if review.0["action"] == "delete" && !review.3 { "Delete Account" } else { "Confirm" };
            let (confirm, cancel) = footer_enabled(ui, confirm_label, !self.committing);
            if confirm {
                self.committing = true;
                operation = Some(if review.3 { Operation::CommitProfile(review.0, review.1) } else { Operation::Commit(review.0, review.1) });
            }
            if cancel { self.review = None; }
        } else if self.page == Page::Profiles {
            self.profiles_page(ui, &mut operation, &mut outcome, &mut close);
        } else {
            let label = ui.label("SAM Server");
            ui.add(egui::TextEdit::singleline(&mut self.origin).hint_text("Address of your SAM server").desired_width(crate::layout::W_LONG)).labelled_by(label.id);
            // One column of commands at the right: Close, then the page buttons, then Help.
            close = crate::list_dialog::close_button(ui);
            let server = !self.origin.trim().is_empty();
            if crate::dialogs::column_button(ui, crate::kit::cmd("Profiles")).on_hover_text("Open the security profiles page").clicked() { self.page = Page::Profiles; }
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Directory Sign-In"), |ui: &mut egui::Ui| ui.add_enabled(server, crate::kit::cmd("Directory Sign-In"))).on_hover_text("Settings for signing in with your organization's directory").on_disabled_hover_text("Enter the server address first.").clicked() {
                self.ldap_page = true;
            }
            if crate::dialogs::column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(server, crate::kit::cmd("Load Accounts"))).on_disabled_hover_text("Enter the server address first.").clicked() {
                operation = Some(Operation::List);
            }
            if self.rows.is_none() {
                crate::list_dialog::empty_note(ui, "Enter the server address and choose Load Accounts to list its accounts.");
            }
            if let Some(rows) = &self.rows {
                egui::ScrollArea::vertical().max_height(150.).show(ui, |ui| {
                    if rows.is_empty() {
                        crate::file_grid::empty_note(ui, "The server has no accounts to list. Create one with the account fields below.");
                    }
                    for (index, row) in rows.iter().enumerate() {
                        if crate::file_grid::row(ui, self.selected == Some(index), row.label()).clicked() { self.selected = Some(index); }
                    }
                });
                egui::ComboBox::from_label("Account action").selected_text(self.act.label()).show_ui(ui, |ui| {
                    for act in ACTS {
                        if ui.selectable_value(&mut self.act, act, act.label()).changed() {
                            self.password.0.clear();
                            self.confirmation.0.clear();
                        }
                    }
                });
                if self.act == Act::Create {
                    let label = ui.label("New account name");
                    ui.add(egui::TextEdit::singleline(&mut self.new_name)).labelled_by(label.id);
                    ui.checkbox(&mut self.create_with_password, "Use password sign-in");
                }
                let uses_password = self.act == Act::SetPassword || (self.act == Act::Create && self.create_with_password);
                if uses_password {
                    crate::shared_credentials_ui::password_field(ui, "New password", &mut self.password.0);
                    crate::shared_credentials_ui::password_field(ui, "Confirm new password", &mut self.confirmation.0);
                } else {
                    self.password.0.clear();
                    self.confirmation.0.clear();
                }
                if self.act.needs_project() {
                    let label = ui.label("Project ID");
                    ui.add(egui::TextEdit::singleline(&mut self.project)).labelled_by(label.id);
                }
                if self.act.needs_role() {
                    egui::ComboBox::from_label("Project profile").selected_text(self.role.clone()).show_ui(ui, |ui| {
                        for name in self.profile_names() { ui.selectable_value(&mut self.role, name.clone(), name); }
                    });
                }
                if ui.add(crate::kit::cmd("Review Changes…")).clicked() {
                    match self.request() {
                        Ok(_) if uses_password && (self.password.0.is_empty() || self.password.0 != self.confirmation.0) => {
                            outcome = Some(Err("Enter the same new password in both fields.".into()));
                        }
                        Ok(request) if uses_password => {
                            self.confirmation.0.clear();
                            operation = Some(Operation::PreviewPassword(request, std::mem::take(&mut self.password.0)));
                        }
                        Ok(request) => operation = Some(Operation::Preview(request)),
                        Err(error) => outcome = Some(Err(error)),
                    }
                }
            }
        }
        if let Some(operation) = operation {
            if let Err(error) = self.start(ctx, operation) { outcome = Some(Err(error)); }
        }
        (close, outcome)
    }
}

impl Accounts {
    /// The Profiles page: the server's profiles and privileges, create, edit and delete through Review Changes.
    fn profiles_page(&mut self, ui: &mut egui::Ui, operation: &mut Option<Operation>, outcome: &mut Option<Result<String, String>>, close: &mut bool) {
        crate::theme::heading(ui, "Security Profiles");
        ui.label("SAM profiles are named sets of project privileges. Viewer and Editor are built in. Only a SAM administrator changes them.");
        if ui.add_enabled(!self.origin.trim().is_empty(), crate::kit::cmd("Load Profiles")).clicked() {
            *operation = Some(Operation::ListProfiles);
        }
        if self.profiles.is_some() {
            let mut picked = None;
            egui::ScrollArea::vertical().max_height(110.).show(ui, |ui| {
                if self.profiles.iter().flatten().next().is_none() {
                    crate::file_grid::empty_note(ui, "The server has no profiles to list yet.");
                }
                for (index, row) in self.profiles.iter().flatten().enumerate() {
                    if crate::file_grid::row(ui, self.profile_selected == Some(index), row.label()).clicked() { picked = Some(index); }
                }
            });
            if let Some(index) = picked {
                self.profile_selected = Some(index);
                if let Some(row) = self.profiles.as_ref().and_then(|r| r.get(index)) {
                    self.profile_checks = self.catalog.iter().map(|(id, _)| row.privileges.contains(id)).collect();
                }
            }
            egui::ComboBox::from_label("Profile action").selected_text(match self.profile_act {
                ProfileAct::Create => "Create profile", ProfileAct::Edit => "Edit privileges", ProfileAct::Delete => "Delete profile" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.profile_act, ProfileAct::Create, "Create profile");
                ui.selectable_value(&mut self.profile_act, ProfileAct::Edit, "Edit privileges");
                ui.selectable_value(&mut self.profile_act, ProfileAct::Delete, "Delete profile");
            });
            if self.profile_act == ProfileAct::Create {
                let label = ui.label("New profile name");
                ui.add(egui::TextEdit::singleline(&mut self.profile_name)).labelled_by(label.id);
            }
            if self.profile_act != ProfileAct::Delete {
                crate::privilege_ui::picker(ui, &self.catalog, &mut self.profile_checks, &mut self.template, &mut self.template_note);
                for ((_, words), on) in self.catalog.iter().zip(self.profile_checks.iter_mut()) { ui.checkbox(on, words.as_str()); }
                crate::privilege_ui::effects_panel(ui, &self.catalog, &self.profile_checks);
            }
            if ui.add(crate::kit::cmd("Review Changes…")).clicked() {
                match self.profile_request() {
                    Ok(request) => *operation = Some(Operation::PreviewProfile(request)),
                    Err(error) => *outcome = Some(Err(error)),
                }
            }
        }
        for line in crate::privilege_ui::not_built_lines() { ui.label(line); }
        ui.horizontal(|ui| {
            if ui.add(crate::kit::cmd("Accounts Page")).clicked() { self.page = Page::Accounts; }
            *close = crate::list_dialog::close_button(ui);
        });
    }
}

// Called by dialogs.rs in every build (it was inside the headless-qa test block, which broke ordinary builds).
impl Accounts {
    /// The server whose LDAP settings page was asked for (once).
    pub(crate) fn take_ldap_page(&mut self) -> Option<String> {
        std::mem::take(&mut self.ldap_page).then(|| self.origin.trim().to_owned())
    }
}

