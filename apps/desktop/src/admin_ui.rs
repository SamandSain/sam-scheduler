//! The SAM accounts window (SAM-only server administration, not Admin > Users) with its Profiles page
//! (SAM security profiles: named privilege sets, not security profiles). A server
//! administrator lists accounts, picks an action, reviews the server's Preview in Review Changes and
//! confirms it. A new token is shown once, in this window, and is dropped when it is dismissed.
use crate::lang::{told, tr, trs, word};
use crate::lan::admin::{self, Operation, Reply};
use crate::app::App;
use crate::kit::{self, Btn};
use eframe::egui;
use serde_json::{Value, json};
use std::{fmt, sync::mpsc::{Receiver, TryRecvError}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act { Create, Disable, Enable, Rotate, Revoke, SetPassword, RevokePassword, RevokeSessions, Grant, ChangeRole, RemoveRole, MakeAdmin, RemoveAdmin, SetSeat, Delete }

impl Act {
    fn wire(self) -> &'static str {
        match self {
            Self::Create => "create", Self::Disable => "disable", Self::Enable => "enable", Self::Rotate => "rotate-token",
            Self::Revoke => "revoke-token", Self::Grant => "grant", Self::ChangeRole => "change-role",
            Self::RemoveRole => "remove-grant", Self::MakeAdmin => "make-admin", Self::RemoveAdmin => "remove-admin", Self::SetSeat => "set-seat",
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

/// The company's Team page on the website: who is on the team, their seats and the bill. The company is the first part
/// of the server's address (https://company.cloud.samandsain.com).
fn team_page(origin: &str) -> String {
    let host = origin.trim().trim_start_matches("https://").trim_start_matches("http://");
    let company = host.split('.').next().unwrap_or_default();
    format!("https://cloud.samandsain.com/c/{company}/team")
}

#[derive(Debug)]
struct Row {
    id: String,
    disabled: bool,
    deleted: bool,
    has_token: bool,
    has_password: bool,
    administrator: bool,
    /// editor or viewer (an older server does not say, and every account there is an editor).
    seat: String,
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
            seat: value["seat"].as_str().unwrap_or("editor").to_owned(),
            revision: value["revision"].as_i64()?,
            grants: value["grants"].as_array()?.iter()
.map(|g| Some((g["project_id"].as_str()?.to_owned(), g["profile"].as_str().or(g["role"].as_str())?.to_owned()))).collect::<Option<_>>()?,
        })
    }
    /// The list's six cells: account, how it signs in, administrator, seat, status, project roles.
    fn cells(&self) -> [String; 6] {
        let signs_in = match (self.has_password, self.has_token) {
            (true, true) => "Password and token",
            (true, false) => "Password",
            (false, true) => "Token",
            // On the cloud an account with no password and no token signs in with Sam&Sain.
            (false, false) if crate::menus::browser() => "Sam&Sain",
            (false, false) => "Nothing yet",
        };
        let status = if self.deleted { "Deleted" } else if self.disabled { "Disabled" } else { "Active" };
        [self.id.clone(), signs_in.into(), if self.administrator { "Yes".into() } else { String::new() }, self.seat.clone(), status.into(), self.roles_text()]
    }

    fn roles_text(&self) -> String {
        self.grants.iter().map(|(p, r)| format!("{p} {r}")).collect::<Vec<_>>().join(", ")
    }

    #[allow(dead_code)]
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
    connections: crate::ai_agent_ui::connections::Panel,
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
    /// The action whose inputs show under the list (Add, Set Password, Project Roles).
    form: Option<Act>,
    /// The Profiles page shows Add's or Edit's inputs.
    profile_form: bool,
    /// The profile list was asked for once when the page opened.
    profiles_asked: bool,
    /// The list was asked for once when the window opened.
    asked: bool,
    /// Why the last thing asked for was not done.
    problem: Option<String>,
}

impl Accounts {
    pub(crate) fn new(origin: String) -> Self {
        // The list reads itself only when the window opens with a server named; one typed in is read by Refresh.
        let asked = origin.trim().is_empty();
        Self { origin, connections: Default::default(), rows: None, selected: None, act: Act::Disable, new_name: String::new(), project: String::new(),
               create_with_password: true, password: Secret::default(), confirmation: Secret::default(),
               role: "Viewer".into(), page: Page::Accounts, profiles: None, catalog: Vec::new(),
               profile_selected: None, profile_act: ProfileAct::Create, profile_name: String::new(), profile_checks: Vec::new(), template: None, template_note: None, review: None, token: None, waiting: None, committing: false, ldap_page: false, form: None, profile_form: false, profiles_asked: false, asked, problem: None }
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
        if self.act == Act::SetSeat { request["seat"] = json!(if row.seat == "viewer" { "editor" } else { "viewer" }); }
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

    /// The reason, where the person is looking: the status line can be behind this window.
    fn problem_line(&self, ui: &mut egui::Ui) {
        if let Some(words) = &self.problem { ui.add(egui::Label::new(egui::RichText::new(told(words)).color(crate::theme::CRITICAL)).wrap()); }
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
                // On Sam&Sain Cloud the server's own service account is not a person: it is left out of the list.
                let rows: Vec<Row> = if crate::menus::browser() { rows.into_iter().filter(|r| !r.id.starts_with("samcloud")).collect() } else { rows };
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
                self.profile_form = false;
                self.start(ctx, Operation::ListProfiles)?;
                Ok(format!("Profile {name} saved."))
            }
            Reply::Commit(result) => {
                self.review = None;
                self.committing = false;
                let value = result?;
                let account = value["request"]["account_id"].as_str().unwrap_or_default().to_owned();
                self.form = None;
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
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    let result = self.receive(reply, ctx);
                    if result.is_err() { self.committing = false; }
                    outcome = Some(result);
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.review = None;
                    outcome = Some(Err("The accounts request stopped. Load the accounts again.".into()));
                }
            }
        }
        let mut close = false;
        let mut operation = None;
        // The list reads itself when the window opens with a server named (design\0.4\SHARED-SERVER.md).
        if !self.asked && !self.origin.trim().is_empty() && self.waiting.is_none() && self.page == Page::Accounts {
            self.asked = true;
            operation = Some(Operation::List);
        }
        let busy = self.waiting.is_some();
        if let Some((account, token)) = self.token.as_ref().map(|(a, t)| (a.clone(), t.0.clone())) {
            crate::theme::heading(ui, "New Token");
            crate::sign_in_ui::status(ui, &self.origin);
            crate::kit::beside(ui, |ui| {
                ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
                kit::band_section(ui, &format!("The new token for {account}"), 560., |ui| {
                    ui.label(tr("A token signs in scripts and the command line as this account. It is shown only once: copy it now and keep it safe."));
                    let mut shown = token.clone();
                    let label = ui.label(tr("New token"));
                    ui.add(egui::TextEdit::singleline(&mut shown).desired_width(crate::kit::within(ui, 520.))).labelled_by(label.id);
                });
                kit::command_column(ui, |col| {
                    if col.button(Btn::new("&Copy Token").default()) { col.ui().ctx().copy_text(token.clone()); }
                    if col.button(Btn::new("I Have Saved The Token")) { self.token = None; }
                });
            });
            return (false, outcome);
        }
        if let Some(review) = self.review.as_ref().map(|r| (r.request.clone(), r.sha.clone(), r.lines.clone(), r.profile)) {
            crate::theme::heading(ui, "Review Changes");
            crate::sign_in_ui::status(ui, &self.origin);
            let confirm_label = if review.0["action"] == "delete" && !review.3 { "&Delete Account" } else { "&Confirm" };
            let (mut confirm, mut cancel) = (false, false);
            crate::kit::beside(ui, |ui| {
                ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
                kit::band_section(ui, "What the server will change", 560., |ui| {
                    egui::ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                        for line in &review.2 { ui.add(egui::Label::new(told(line)).wrap()); }
                    });
                });
                kit::command_column(ui, |col| {
                    confirm = col.button(Btn::new(confirm_label).default().enabled(!self.committing));
                    cancel = col.button(Btn::new("Cancel"));
                });
            });
            if confirm {
                self.committing = true;
                operation = Some(if review.3 { Operation::CommitProfile(review.0, review.1) } else { Operation::Commit(review.0, review.1) });
            }
            if cancel { self.review = None; }
        } else if self.page == Page::Profiles {
            self.profiles_page(ui, &mut operation, &mut outcome, &mut close);
        } else {
            crate::theme::heading(ui, "SAM Accounts");
            crate::sign_in_ui::status(ui, &self.origin);
            crate::layout::form_grid("sam-accounts-server").show(ui, |ui| {
                let label = ui.label(tr("SAM Server"));
                ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG + 60.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.origin).hint_text(tr("Address of your SAM server"))).labelled_by(label.id);
                ui.end_row();
            });
            let cloud = crate::menus::browser();
            if cloud {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(tr("People, seats and billing are managed on the Sam&Sain website:")).color(crate::theme::SECONDARY));
                    ui.hyperlink_to(tr("Open the Team page"), team_page(&self.origin));
                });
            } else {
                ui.label(egui::RichText::new(tr("Only a SAM administrator lists and changes accounts. Every change shows the server's preview first.")).color(crate::theme::SECONDARY));
            }
            let rows = self.rows.as_deref().unwrap_or_default();
            let cells: Vec<[String; 6]> = rows.iter().map(Row::cells).collect();
            let cols = [
                kit::Col::fit(ui, "Account", cells.iter().map(|c| c[0].clone()).chain(std::iter::once("a.planner.name".to_owned()))),
                kit::Col::fit(ui, "Signs in with", cells.iter().map(|c| c[1].clone()).chain(std::iter::once("Password and token".to_owned()))),
                kit::Col::fit(ui, "Administrator", cells.iter().map(|c| c[2].clone())),
                kit::Col::fit(ui, "Seat", cells.iter().map(|c| c[3].clone()).chain(std::iter::once("Viewer".to_owned()))),
                kit::Col::fit(ui, "Status", cells.iter().map(|c| c[4].clone()).chain(std::iter::once("Disabled".to_owned()))),
                kit::Col::fit(ui, "Project roles", cells.iter().map(|c| c[5].clone()).chain(std::iter::once("TERMINAL-2 Editor, PLANT-7 Viewer".to_owned()))),
            ];
            let empty = match (&self.rows, busy) {
                (None, true) => Some("Reading the accounts…"),
                (None, false) if self.origin.trim().is_empty() => Some("Type the SAM server's address, then choose Refresh."),
                (None, false) => Some("Choose Refresh to list the server's accounts."),
                (Some(r), _) if r.is_empty() => Some("The server has no accounts to list. Add one with Add..."),
                _ => None,
            };
            let selected = self.selected;
            let sel = selected.and_then(|i| rows.get(i));
            let live = sel.is_some_and(|r| !r.deleted) && !busy;
            let server = !self.origin.trim().is_empty() && !busy;
            let (panel, pressed) = kit::list_window(
                ui,
                "sam-accounts",
                &cols,
                8,
                None,
                empty,
                |ui| {
                    let mut picked = None;
                    for (index, c) in cells.iter().enumerate() {
                        let refs: Vec<&str> = c.iter().map(String::as_str).collect();
                        if kit::list_row(ui, &cols, selected == Some(index), Some(crate::icons::IconId::ProjectAccess), &refs).clicked() { picked = Some(index); }
                    }
                    picked
                },
                |col| {
                    let mut p = None;
                    if !cloud && col.button(Btn::new("&Add...").enabled(server && self.rows.is_some()).why("Refresh the list first.")) { p = Some(Pressed::Form(Act::Create)); }
                    if !cloud && col.button(Btn::new("&Delete").enabled(live).why("Select an account.")) { p = Some(Pressed::Now(Act::Delete)); }
                    col.gap();
                    if !cloud && col.button(Btn::new("Set &Password...").enabled(live).why("Select an account.")) { p = Some(Pressed::Form(Act::SetPassword)); }
                    if !cloud && col.button(Btn::new("Revoke Pass&word").enabled(live && sel.is_some_and(|r| r.has_password)).why("Select an account that signs in with a password.")) { p = Some(Pressed::Now(Act::RevokePassword)); }
                    if col.button(Btn::new("&End Sessions").enabled(live).why("Select an account.").hint("Sign the account out everywhere")) { p = Some(Pressed::Now(Act::RevokeSessions)); }
                    let disabled = sel.is_some_and(|r| r.disabled);
                    if !cloud && col.button(Btn::new(if disabled { "E&nable" } else { "Di&sable" }).enabled(live).why("Select an account.")) { p = Some(Pressed::Now(if disabled { Act::Enable } else { Act::Disable })); }
                    let admin = sel.is_some_and(|r| r.administrator);
                    if !cloud && col.button(Btn::new(if admin { "Remove Ad&ministrator" } else { "Make Ad&ministrator" }).enabled(live).why("Select an account.")) { p = Some(Pressed::Now(if admin { Act::RemoveAdmin } else { Act::MakeAdmin })); }
                    let viewer = sel.is_some_and(|r| r.seat == "viewer");
                    if !cloud && col.button(Btn::new(if viewer { "Make Editor Seat" } else { "Make &Viewer Seat" }).enabled(live).why("Select an account.").hint("A viewer seat can hold read-only profiles only and cannot be an administrator")) { p = Some(Pressed::Now(Act::SetSeat)); }
                    if col.button(Btn::new("Project &Roles...").enabled(live).why("Select an account.")) { p = Some(Pressed::Form(Act::Grant)); }
                    col.gap();
                    if !cloud && col.button(Btn::new("New &Token").enabled(live).why("Select an account.").hint("A token for scripts and the command line; the old one stops working")) { p = Some(Pressed::Now(Act::Rotate)); }
                    if !cloud && col.button(Btn::new("Revoke T&oken").enabled(live && sel.is_some_and(|r| r.has_token)).why("Select an account that has a token.")) { p = Some(Pressed::Now(Act::Revoke)); }
                    col.gap();
                    if col.button(Btn::new("Pro&files...").enabled(server)) { p = Some(Pressed::Profiles); }
                    if !cloud && col.button(Btn::new("Directory Sign-&In...").enabled(server).hint("Settings for signing in with your organization's directory")) { p = Some(Pressed::Directory); }
                    if col.button(Btn::new("Re&fresh").enabled(server).why("Type the server's address.")) { p = Some(Pressed::Refresh); }
                    if col.button(Btn::new("Close")) { p = Some(Pressed::Close); }
                    crate::dialog_help::column_help(col, "dlg-accounts");
                    p
                },
);
            if let Some(index) = panel.inner && self.selected != Some(index) {
                self.selected = Some(index);
                self.form = self.form.filter(|f| *f == Act::Create);
            }
            match pressed {
                Some(Pressed::Form(act)) => {
                    self.act = act;
                    self.form = Some(act);
                    self.problem = None;
                    self.password.0.clear();
                    self.confirmation.0.clear();
                }
                Some(Pressed::Now(act)) => {
                    self.act = act;
                    self.form = None;
                    match self.request() {
                        Ok(request) => operation = Some(Operation::Preview(request)),
                        Err(error) => outcome = Some(Err(error)),
                    }
                }
                Some(Pressed::Profiles) => self.page = Page::Profiles,
                Some(Pressed::Directory) => self.ldap_page = true,
                Some(Pressed::Refresh) => operation = Some(Operation::List),
                Some(Pressed::Close) => close = true,
                None => {}
            }
            if self.form.is_none() && !busy && let Some(row) = self.selected.and_then(|n| self.rows.as_ref()?.get(n)) {
                if !row.deleted {
                    ui.collapsing(trs(format!("Connected apps for {}",row.id)), |ui| {
                        self.connections.show(ui,ctx,&self.origin,Some(&row.id));
                    });
                }
            }
            if let Some(form) = self.form {
                self.form_band(ui, form, &mut operation, &mut outcome);
            } else {
                self.problem_line(ui);
            }
            if busy { ui.label(tr("Contacting the SAM server…")); }
        }
        if let Some(operation) = operation {
            self.problem = None;
            if let Err(error) = self.start(ctx, operation) { outcome = Some(Err(error)); }
        }
        if let Some(result) = &outcome {
            self.problem = result.as_ref().err().cloned();
            ctx.request_repaint();
        }
        (close, outcome)
    }

    /// The inputs of Add, Set Password and Project Roles, in a band under the list, with their Review Changes button.
    fn form_band(&mut self, ui: &mut egui::Ui, form: Act, operation: &mut Option<Operation>, outcome: &mut Option<Result<String, String>>) {
        let who = self.selected.and_then(|i| self.rows.as_ref()?.get(i)).map(|r| r.id.clone()).unwrap_or_default();
        let roles = self.selected.and_then(|i| self.rows.as_ref()?.get(i)).map(|r| r.roles_text()).unwrap_or_default();
        let caption = match form {
            Act::Create => "Add an account".to_owned(),
            Act::SetPassword => format!("A new password for {who}"),
            _ => format!("Project roles of {who}"),
        };
        let mut review = None;
        kit::band_section(ui, &caption, 560., |ui| {
            crate::layout::form_grid(("sam-accounts-form", form.wire())).show(ui, |ui| {
                if form == Act::Create {
                    let label = ui.label(tr("New account name"));
                    let first = ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG - 60.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.new_name)).labelled_by(label.id);
                    crate::kit::first_field(ui, &first);
                    ui.end_row();
                }
                if form == Act::Create {
                    ui.label("");
                    kit::mn_checkbox(ui, &mut self.create_with_password, "Signs in with a &password");
                    ui.end_row();
                }
                if form == Act::SetPassword || (form == Act::Create && self.create_with_password) {
                    crate::sign_in_ui::password_field(ui, "New password", &mut self.password.0);
                    ui.end_row();
                    crate::sign_in_ui::password_field(ui, "Confirm new password", &mut self.confirmation.0);
                    ui.end_row();
                }
                if matches!(form, Act::Grant | Act::ChangeRole | Act::RemoveRole) {
                    let label = ui.label(tr("Roles now"));
                    ui.label(told(if roles.is_empty() { "none".to_owned() } else { roles.clone() })).labelled_by(label.id);
                    ui.end_row();
                    let label = ui.label(tr("Project ID"));
                    ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG - 60.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.project)).labelled_by(label.id);
                    ui.end_row();
                    let label = ui.label(tr("Role"));
                    egui::ComboBox::from_id_salt("sam-accounts-role").selected_text(self.role.clone()).show_ui(ui, |ui| {
                        for name in self.profile_names() { ui.selectable_value(&mut self.role, name.clone(), word(name)); }
                    }).response.labelled_by(label.id);
                    ui.end_row();
                }
            });
            self.problem_line(ui);
            ui.add_space(crate::layout::SP_XS);
            crate::kit::row(ui, |ui| {
                if matches!(form, Act::Grant | Act::ChangeRole | Act::RemoveRole) {
                    if kit::button(ui, Btn::new("&Give Role")).clicked() { review = Some(Act::Grant); }
                    if kit::button(ui, Btn::new("C&hange Role")).clicked() { review = Some(Act::ChangeRole); }
                    if kit::button(ui, Btn::new("Remove Ro&le")).clicked() { review = Some(Act::RemoveRole); }
                } else if kit::button(ui, Btn::new("Review Changes…").default()).clicked() {
                    review = Some(form);
                }
            });
        });
        let Some(act) = review else { return };
        self.act = act;
        let uses_password = act == Act::SetPassword || (act == Act::Create && self.create_with_password);
        match self.request() {
            Ok(_) if uses_password && (self.password.0.is_empty() || self.password.0 != self.confirmation.0) => {
                *outcome = Some(Err("Enter the same new password in both fields.".into()));
            }
            Ok(request) if uses_password => {
                self.confirmation.0.clear();
                *operation = Some(Operation::PreviewPassword(request, std::mem::take(&mut self.password.0)));
            }
            Ok(request) => *operation = Some(Operation::Preview(request)),
            Err(error) => *outcome = Some(Err(error)),
        }
    }
}

/// The command column's buttons on the accounts page.
enum Pressed {
    /// Show the inputs of this action under the list.
    Form(Act),
    /// Ask the server's preview of this action for the selected account now.
    Now(Act),
    Profiles,
    Directory,
    Refresh,
    Close,
}

impl Accounts {
    /// The Profiles page: the server's profiles and privileges, create, edit and delete through Review Changes. On the 0.4
    /// kit: the profiles in a list panel, the command column at the right, the chosen action's inputs in a band under it.
    fn profiles_page(&mut self, ui: &mut egui::Ui, operation: &mut Option<Operation>, outcome: &mut Option<Result<String, String>>, close: &mut bool) {
        crate::theme::heading(ui, "Security Profiles");
        crate::sign_in_ui::status(ui, &self.origin);
        ui.label(egui::RichText::new(tr("SAM profiles are named sets of project privileges. Viewer and Editor are built in. Only a SAM administrator changes them.")).color(crate::theme::SECONDARY));
        if self.profiles.is_none() && !self.profiles_asked && !self.origin.trim().is_empty() && self.waiting.is_none() {
            self.profiles_asked = true;
            *operation = Some(Operation::ListProfiles);
        }
        let busy = self.waiting.is_some();
        let cells: Vec<[String; 4]> = self.profiles.iter().flatten()
.map(|r| [r.name.clone(), if r.builtin { "Built in".into() } else { "Custom".into() }, r.privileges.len().to_string(), r.grants.to_string()])
.collect();
        let cols = [
            kit::Col::fit(ui, "Profile", cells.iter().map(|c| c[0].clone()).chain(std::iter::once("A profile name".to_owned()))),
            kit::Col::fit(ui, "Kind", cells.iter().map(|c| c[1].clone())),
            kit::Col::fit(ui, "Privileges", cells.iter().map(|c| c[2].clone())),
            kit::Col::fit(ui, "Roles given", cells.iter().map(|c| c[3].clone())),
        ];
        let empty = match (&self.profiles, busy) {
            (None, true) => Some("Reading the profiles…"),
            (None, false) => Some("Choose Refresh to list the server's profiles."),
            (Some(r), _) if r.is_empty() => Some("The server has no profiles to list yet."),
            _ => None,
        };
        let selected = self.profile_selected;
        let custom = selected.and_then(|i| self.profiles.as_ref()?.get(i)).is_some_and(|r| !r.builtin) && !busy;
        enum P { Add, Edit, Delete, Refresh, Back, Close }
        let (panel, pressed) = kit::list_window(
            ui,
            "sam-profiles",
            &cols,
            8,
            None,
            empty,
            |ui| {
                let mut picked = None;
                for (index, c) in cells.iter().enumerate() {
                    let refs: Vec<&str> = c.iter().map(String::as_str).collect();
                    if kit::list_row(ui, &cols, selected == Some(index), None, &refs).clicked() { picked = Some(index); }
                }
                picked
            },
            |col| {
                let mut p = None;
                if col.button(Btn::new("&Add...").enabled(self.profiles.is_some() && !busy)) { p = Some(P::Add); }
                if col.button(Btn::new("&Edit...").enabled(custom).why("Select a custom profile; the built-in ones stay as they are.")) { p = Some(P::Edit); }
                if col.button(Btn::new("&Delete").enabled(custom).why("Select a custom profile.")) { p = Some(P::Delete); }
                col.gap();
                if col.button(Btn::new("Re&fresh").enabled(!self.origin.trim().is_empty() && !busy)) { p = Some(P::Refresh); }
                if col.button(Btn::new("&Accounts")) { p = Some(P::Back); }
                if col.button(Btn::new("Close")) { p = Some(P::Close); }
                crate::dialog_help::column_help(col, "dlg-accounts");
                p
            },
);
        if let Some(index) = panel.inner && self.profile_selected != Some(index) {
            self.profile_selected = Some(index);
            // A new profile that is being filled in stays as it is; the form of another profile closes.
            self.profile_form &= self.profile_act == ProfileAct::Create;
        }
        match pressed {
            Some(P::Add) => {
                self.profile_act = ProfileAct::Create;
                self.profile_form = true;
                self.problem = None;
                self.profile_name.clear();
                self.profile_checks = vec![false; self.catalog.len()];
            }
            Some(P::Edit) => {
                self.profile_act = ProfileAct::Edit;
                self.profile_form = true;
                self.problem = None;
                if let Some(row) = self.profile_selected.and_then(|i| self.profiles.as_ref()?.get(i)) {
                    self.profile_checks = self.catalog.iter().map(|(id, _)| row.privileges.contains(id)).collect();
                }
            }
            Some(P::Delete) => {
                self.profile_act = ProfileAct::Delete;
                self.profile_form = false;
                match self.profile_request() {
                    Ok(request) => *operation = Some(Operation::PreviewProfile(request)),
                    Err(error) => *outcome = Some(Err(error)),
                }
            }
            Some(P::Refresh) => *operation = Some(Operation::ListProfiles),
            Some(P::Back) => self.page = Page::Accounts,
            Some(P::Close) => *close = true,
            None => {}
        }
        if self.profile_form {
            let caption = if self.profile_act == ProfileAct::Create { "Add a profile".to_owned() } else {
                format!("The privileges of {}", self.profile_selected.and_then(|i| self.profiles.as_ref()?.get(i)).map(|r| r.name.clone()).unwrap_or_default())
            };
            let mut review = false;
            kit::band_section(ui, &caption, 640., |ui| {
                if self.profile_act == ProfileAct::Create {
                    crate::layout::form_grid("sam-profile-name").show(ui, |ui| {
                        let label = ui.label(tr("New profile name"));
                        ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG - 60.), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut self.profile_name)).labelled_by(label.id);
                        ui.end_row();
                    });
                }
                crate::privilege_ui::picker(ui, &self.catalog, &mut self.profile_checks, &mut self.template, &mut self.template_note);
                egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                    for ((_, words), on) in self.catalog.iter().zip(self.profile_checks.iter_mut()) { ui.checkbox(on, told(words.as_str())); }
                });
                crate::privilege_ui::effects_panel(ui, &self.catalog, &self.profile_checks);
                self.problem_line(ui);
                ui.add_space(crate::layout::SP_XS);
                review = kit::button(ui, Btn::new("Review Changes…").default()).clicked();
            });
            if review {
                match self.profile_request() {
                    Ok(request) => *operation = Some(Operation::PreviewProfile(request)),
                    Err(error) => *outcome = Some(Err(error)),
                }
            }
        }
        if !self.profile_form { self.problem_line(ui); }
    }
}

// Called by dialogs.rs in every build (it was inside the headless-qa test block, which broke ordinary builds).
impl Accounts {
    /// The server whose LDAP settings page was asked for (once).
    pub(crate) fn take_ldap_page(&mut self) -> Option<String> {
        std::mem::take(&mut self.ldap_page).then(|| self.origin.trim().to_owned())
    }
}

