//! Sharing one project: the Share window, the Share button in the menu bar, and opening what
//! an address points at (a project's link, or a project of this server).
//!
//! Each choice in the window is saved when it is made, and the server says in words what is true then. A person who may not
//! share sees whose project it is and can still copy its address.
use crate::lang::{told, tr, trs, word};
use crate::{app::{Action, App}, dialogs::Dialog, jobs::{job, spawn, wait}, kit::{self, Btn}, layout::{SP_MD, SP_SM, SP_XS}, theme};
use eframe::egui::{self, Color32};
use sam_domain::sharing::{self, Change, Changed, Person, Role, Sharing, Target, Team};
use sam_lan_client::{Client, sharing::is_visitor};
use std::sync::mpsc::{Receiver, TryRecvError};

const WIDTH: f32 = 440.;
const ROLE_WIDTH: f32 = 116.;

/// The server's sentence. Nobody expects something else to have been saved here, so that is not said.
fn words(error: &sam_lan_client::RequestError) -> String { error.plain().trim_end_matches(" Nothing was saved.").to_owned() }

#[derive(Debug)]
enum Answer {
    Read(Result<Sharing, String>),
    Changed(Result<Changed, String>),
}

#[derive(Debug)]
pub(crate) struct Share {
    origin: String,
    project: String,
    name: String,
    sharing: Option<Sharing>,
    who: String,
    role: Role,
    waiting: Option<Receiver<Answer>>,
    said: Option<String>,
    focused: bool,
}

impl Share {
    pub(crate) fn new(origin: String, project: String, name: String) -> Self {
        Self { origin, project, name, sharing: None, who: String::new(), role: Role::Viewer, waiting: None, said: None, focused: false }
    }

    #[cfg(test)]
    pub(crate) fn sharing(&self) -> Option<&Sharing> { self.sharing.as_ref() }

    fn ask(&mut self, ctx: &egui::Context, change: Option<Change>) -> Result<(), String> {
        let (origin, project) = (self.origin.clone(), self.project.clone());
        self.waiting = Some(spawn("sam-share", ctx, job!(move {
            let client = Client::from_env(&origin);
            match (client, change) {
                (Ok(client), None) => Answer::Read(wait!(client.sharing(&project)).map_err(|e| words(&e))),
                (Ok(client), Some(change)) => Answer::Changed(wait!(client.change_sharing(&project, &change)).map_err(|e| words(&e))),
                (Err(error), _) => Answer::Read(Err(error)),
            }
        })).map_err(|error| format!("Could not start the request: {error}"))?);
        self.said = None;
        Ok(())
    }

    fn hear(&mut self) -> Option<Result<String, String>> {
        let answer = match self.waiting.as_ref()?.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Answer::Read(Err("The request stopped before the server answered. Try again.".into())),
        };
        self.waiting = None;
        match answer {
            Answer::Read(Ok(sharing)) => { self.sharing = Some(sharing); None }
            Answer::Changed(Ok(Changed { sharing, message })) => {
                (self.sharing, self.said) = (Some(sharing), Some(message.clone()));
                Some(Ok(message))
            }
            // What was typed stays, so it can be put right.
            Answer::Read(Err(error)) | Answer::Changed(Err(error)) => Some(Err(error)),
        }
    }

    /// The address to send: the project's link while that is open, else the project's own, which works for the people listed.
    fn address(&self) -> (String, &'static str) {
        match self.sharing.as_ref().and_then(|s| s.token.as_ref()) {
            Some(token) => (sharing::link_address(&self.origin, token), "Link copied. Anyone who gets it can open the project."),
            None => (sharing::project_address(&self.origin, &self.project), "Link copied. It opens for the people who have this project."),
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        let mut outcome = self.hear();
        if matches!(&outcome, Some(Ok(_))) { self.who.clear(); }
        if self.sharing.is_none() && self.waiting.is_none() && outcome.is_none() && !self.focused {
            self.focused = true;
            if let Err(error) = self.ask(ctx, None) { outcome = Some(Err(error)); }
        }
        let busy = self.waiting.is_some();
        if busy { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
        theme::heading(ui, &format!("Share {}", self.name));
        let mut change = None;
        let (address, copied) = self.address();
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, WIDTH);
                ui.spacing_mut().item_spacing.y = SP_XS;
                match &self.sharing {
                    None => { ui.label(if busy { tr("Reading who has this project…") } else { tr("Close this window and open it again to try once more.") }); }
                    Some(sharing) => ui.add_enabled_ui(!busy, |ui| {
                        if sharing.can_share { change = add_row(ui, &mut self.who, &mut self.role, sharing.outside); }
                        // One line of its own, so the window does not jump when an answer comes.
                        ui.label(egui::RichText::new(if busy { tr("Saving…") } else { self.said.as_deref().unwrap_or(" ") }).color(theme::GREEN_TEXT));
                        change = change.take().or(people(ui, sharing));
                        change = change.take().or(anyone_else(ui, sharing));
                    }).inner,
                }
            });
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Done").default()) { close = true; }
                col.gap();
                if col.button(Btn::new("&Copy Link").enabled(self.sharing.is_some()).why("Wait for the server's answer.")) {
                    ctx.copy_text(address);
                    self.said = Some(copied.into());
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-share");
            });
        });
        if let Some(change) = change && let Err(error) = self.ask(ctx, Some(change)) { outcome = Some(Err(error)); }
        (close, outcome)
    }
}

/// The three roles in a list, `extra` under them. Returns what was picked.
fn role_choice<T: Copy + PartialEq>(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, named: egui::Id, now: &str, choices: &[(T, &str, &str)], held: T) -> Option<T> {
    let mut picked = None;
    egui::ComboBox::from_id_salt(("share-role", id)).selected_text(word(now)).width(ROLE_WIDTH).show_ui(ui, |ui| {
        for (value, label, hint) in choices {
            if ui.selectable_label(held == *value, told(*label)).on_hover_text(told(*hint)).clicked() { picked = Some(*value); }
        }
    }).response.labelled_by(named);
    picked.filter(|value| *value != held)
}

const LOOKS: &str = "Sees the schedule and everybody's changes as they are made";
const COMMENTS: &str = "Also comments on activities";
const EDITS: &str = "Also changes the schedule";
const ROLES: [(Role, &str, &str); 3] = [(Role::Viewer, "Viewer", LOOKS), (Role::Commenter, "Commenter", COMMENTS), (Role::Editor, "Editor", EDITS)];

fn add_row(ui: &mut egui::Ui, who: &mut String, role: &mut Role, outside: bool) -> Option<Change> {
    let mut add = false;
    let caption = ui.label(if outside { tr("Add people by email") } else { tr("Add people by account name or email") });
    crate::kit::row(ui, |ui| {
        let width = WIDTH - ROLE_WIDTH - 90.;
        let field = ui.add_sized([width, ui.spacing().interact_size.y], egui::TextEdit::singleline(who).hint_text(tr("name@company.com"))).labelled_by(caption.id);
        add |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if let Some(picked) = role_choice(ui, "new", caption.id, role.label(), &ROLES, *role) { *role = picked; }
        add |= ui.add_enabled(!who.trim().is_empty(), kit::cmd("Add")).on_disabled_hover_text(tr("Type who to add.")).clicked();
    });
    (add && !who.trim().is_empty()).then(|| Change::Add { who: who.trim().to_owned(), role: *role })
}

/// One line of the list: a mark, two lines of text, and `end` at the right.
fn line<R>(ui: &mut egui::Ui, mark: Option<(&str, Color32)>, title: &str, under: &str, end: impl FnOnce(&mut egui::Ui, egui::Id) -> R) -> R {
    crate::kit::row(ui, |ui| {
        crate::kit::set_min_size(ui, egui::vec2(WIDTH, 34.));
        if let Some((letters, colour)) = mark { crate::live_ui::circle(ui, letters, colour, false, title); }
        let text = ui.vertical(|ui| {
            crate::kit::set_width(ui, WIDTH - ROLE_WIDTH - if mark.is_some() { 60. } else { 24. });
            ui.spacing_mut().item_spacing.y = 0.;
            if under.is_empty() { ui.add_space(8.); }
            let title = ui.add(egui::Label::new(told(title)).truncate());
            if !under.is_empty() { ui.add(egui::Label::new(egui::RichText::new(told(under)).size(theme::SMALL).color(theme::SECONDARY)).truncate()); }
            title.id
        }).inner;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| end(ui, text)).inner
    }).inner
}

fn people(ui: &mut egui::Ui, sharing: &Sharing) -> Option<Change> {
    let mut change = None;
    ui.add_space(SP_SM);
    theme::strong(ui, tr("People with access"));
    if sharing.people.is_empty() { ui.label(egui::RichText::new(tr("You opened this project with a link.")).color(theme::SECONDARY)); }
    egui::ScrollArea::vertical().id_salt("share-people").max_height(230.).auto_shrink([false, true]).show(ui, |ui| {
        for person in &sharing.people {
            let title = if person.you { format!("{} (you)", person.name) } else { person.name.clone() };
            let colour = crate::live_ui::colour_for(&person.account);
            line(ui, Some((&crate::live_ui::initials(&person.name), colour)), &title, &about(person), |ui, named| {
                if person.owner { ui.label(tr("Owner")); return; }
                if !sharing.can_share || person.you || person.fixed { ui.label(told(person.role.label())); return; }
                let held = if person.waits_to_edit { Role::Editor } else { person.role };
                let choices: Vec<(Option<Role>, &str, &str)> = ROLES.iter().map(|(role, label, hint)| (Some(*role), *label, *hint)).chain([(None, "Remove", "Takes the project away from them again")]).collect();
                match role_choice(ui, &person.account, named, held.label(), &choices, Some(held)) {
                    Some(Some(role)) => change = Some(Change::Role { account: person.account.clone(), role }),
                    Some(None) => change = Some(Change::Remove { account: person.account.clone() }),
                    None => {}
                }
            });
        }
    });
    change
}

/// The second line under a name: where they are from, and what their role waits for.
fn about(person: &Person) -> String {
    let mut parts = Vec::new();
    if let Some(email) = person.email.as_ref().filter(|email| **email != person.name) { parts.push(email.clone()); }
    // Short, so it fits beside an address: only somebody outside the team needs a plan of their own.
    if person.waits_to_edit { parts.push("Needs a plan to edit".into()); } else if person.guest { parts.push("Not on your team".into()); }
    if person.by_link { parts.push("Came with the link".into()); }
    if person.fixed { parts.push("Role from the company's OBS".into()); }
    parts.join(" · ")
}

fn anyone_else(ui: &mut egui::Ui, sharing: &Sharing) -> Option<Change> {
    let mut change = None;
    ui.add_space(SP_MD);
    theme::strong(ui, tr("Who can open it"));
    let (team, closed) = match sharing.team {
        Team::Everybody => ("Everyone on your team", "Your team and the people above"),
        Team::Administrators => ("Administrators", "Administrators and the people above"),
        Team::Nobody => ("", "Only the people above"),
    };
    if sharing.link.is_some() && !team.is_empty() { line(ui, None, team, "", |_, _| ()); }
    let whoever = if sharing.outside { "Anyone with the link" } else { "Anyone on this server with the link" };
    let (title, under) = match (sharing.link, sharing.outside) {
        (None, _) => (closed, ""),
        (Some(Role::Viewer), _) | (_, false) => (whoever, ""),
        (Some(Role::Commenter), true) => (whoever, "They look without signing in, and sign in to comment"),
        (Some(Role::Editor), true) => (whoever, "They look without signing in, and sign in to edit"),
    };
    line(ui, None, title, under, |ui, named| {
        let now = sharing.link.map_or("Restricted", Role::label);
        if !sharing.can_share { ui.label(now); return; }
        let choices: Vec<(Option<Role>, &str, &str)> = std::iter::once((None, "Restricted", "Closes the link. It never works again; a new one is made the next time"))
.chain(ROLES.iter().map(|(role, label, hint)| (Some(*role), *label, *hint))).collect();
        if let Some(role) = role_choice(ui, "link", named, now, &choices, sharing.link) { change = Some(Change::Link { role }); }
    });
    if sharing.can_decide {
        let (mut costs, mut editors) = (sharing.show_costs, sharing.editors_share);
        if sharing.outside && ui.checkbox(&mut costs, tr("Show costs and rates to people outside your team")).changed() { change = Some(Change::Costs { shown: costs }); }
        if ui.checkbox(&mut editors, tr("Editors can share this project")).changed() { change = Some(Change::EditorsShare { on: editors }); }
    } else if !sharing.can_share {
        let owner = sharing.people.iter().find(|p| p.owner).map_or("its owner", |p| p.name.as_str());
        ui.label(egui::RichText::new(trs(format!("To share it with somebody else, ask {owner} or an administrator."))).color(theme::SECONDARY));
    }
    change
}

/// Opening an address: who asked, and the answer on its way.
pub(crate) struct Following { origin: String, target: Target, answer: Receiver<Result<(Option<String>, String), String>> }

impl App {
    /// The open project is on a server that can share it.
    pub(crate) fn can_share_project(&self) -> bool { self.lan.discussion_target().is_some() && self.live.known() }

    /// This person only opened a link, and has not signed in.
    pub(crate) fn visiting(&self) -> bool { crate::sign_in_ui::signed_in_as(&self.lan.target().0).is_some_and(|account| is_visitor(&account)) }

    pub(crate) fn open_share_window(&mut self) {
        let (origin, project) = self.lan.target();
        let name = self.shared_project_name(&project);
        self.open_dialog(Dialog::Share(Box::new(Share::new(origin, project, name))));
    }

    /// The open shared project's name, or its ID while it has none.
    pub(crate) fn shared_project_name(&self, id: &str) -> String {
        self.session.as_ref().map(|s| s.document().name.clone()).or_else(|| self.lan.project_view().map(|v| v.project_view.name.clone())).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| id.to_owned())
    }

    /// Share, or Sign In for somebody who looks at a project with its link: at the right end of the menu bar.
    pub(crate) fn share_button(&mut self, ui: &mut egui::Ui) {
        if !self.can_share_project() { return; }
        let visiting = self.visiting();
        let (caption, hint) = if visiting { ("Sign In", "Sign in to comment, to edit, or to keep this project among yours") } else { ("Share", "Choose who can open this project, and what they can do") };
        let text = egui::RichText::new(told(caption)).color(theme::BLUE_DEEP).family(theme::semibold(theme::BODY).family);
        ui.spacing_mut().button_padding = egui::vec2(SP_MD, SP_XS);
        if ui.add(egui::Button::new(text).fill(theme::CANVAS).corner_radius(4)).on_hover_text(told(hint)).clicked() {
            if visiting {
                let mut window = crate::sign_in_ui::SignIn::new(self.lan.target().0);
                window.target = self.visited.clone().map(Target::Link);
                self.open_dialog(Dialog::SignIn(Box::new(window)));
            } else {
                self.open_share_window();
            }
        }
    }

    /// Opens what an address points at. A link opens as the person who is signed in to that server; without a sign-in it
    /// opens for looking, and where that is not possible the sign-in window comes first.
    pub(crate) fn open_target(&mut self, origin: String, target: Target, ctx: &egui::Context) -> Result<(), String> {
        // A server of a company SAM Cloud signed this person in to: the sign-in comes from there, as in Open Project.
        #[cfg(not(target_arch = "wasm32"))]
        if let Target::Project(id) = &target && sam_lan_client::cloud_app::knows(&origin) {
            let (server, project) = (origin.clone(), id.clone());
            let answer = spawn("sam-cloud-enter", ctx, job!(move { sam_lan_client::cloud_app::with_server(&server, Client::project_catalog).map(|_| (None, project)) }))
.map_err(|error| format!("Could not start the request: {error}"))?;
            self.following_link = Some(Following { origin, target, answer });
            self.report(Ok("Opening the project…".into()));
            return Ok(());
        }
        let token = match target {
            Target::Project(id) if Client::from_env(&origin).is_ok() => { self.request(Action::OpenShared { origin, id }, ctx); return Ok(()) }
            Target::Project(_) => { self.sign_in_for(origin, target, None); return Ok(()) }
            Target::Link(token) => token,
        };
        let (server, secret) = (origin.clone(), token.clone());
        let answer = spawn("sam-open-link", ctx, job!(move {
            if let Ok(client) = Client::from_env(&server) {
                match wait!(client.open_link(&secret)) {
                    Ok(opened) => return Ok((None, opened.project)),
                    // The sign-in ran out, or it is itself only a visit.
                    Err(error) if matches!(error.status, Some(401 | 422)) => {}
                    Err(error) => return Err(words(&error)),
                }
            }
            wait!(Client::visit_link(&server, &secret)).map(|(account, project)| (Some(account), project))
        })).map_err(|error| format!("Could not start the request: {error}"))?;
        self.following_link = Some(Following { origin, target: Target::Link(token), answer });
        self.report(Ok("Opening the project…".into()));
        Ok(())
    }

    /// Takes the answer of a link that is being opened, when it arrives.
    pub(crate) fn poll_link(&mut self, ctx: &egui::Context) {
        let Some(following) = &self.following_link else { return };
        let answer = match following.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            Err(TryRecvError::Disconnected) => Err("The request stopped before the server answered. Try again.".into()),
        };
        let Some(Following { origin, target, .. }) = self.following_link.take() else { return };
        match answer {
            Ok((visitor, id)) => {
                self.visited = match target { Target::Link(token) if visitor.is_some() => Some(token), _ => None };
                if let Some(account) = visitor { crate::sign_in_ui::remember(&origin, &account); }
                self.request(Action::OpenShared { origin, id }, ctx);
            }
            Err(error) => self.sign_in_for(origin, target, Some(error)),
        }
    }

    fn sign_in_for(&mut self, origin: String, target: Target, why: Option<String>) {
        let mut window = crate::sign_in_ui::SignIn::new(origin);
        #[cfg(target_arch = "wasm32")]
        { window.by_itself = why.is_none() && matches!(target, Target::Project(_)); }
        (window.target, window.error) = (Some(target), why);
        self.open_dialog(Dialog::SignIn(Box::new(window)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_is_described_by_where_they_are_from() {
        let person = Person { account: "dana.guest".into(), name: "Dana Reid".into(), email: Some("dana@example.com".into()), role: Role::Commenter, owner: false, you: false, guest: true, by_link: true, fixed: false, waits_to_edit: false };
        assert_eq!(about(&person), "dana@example.com · Not on your team · Came with the link");
        assert_eq!(about(&Person { name: "dana@example.com".into(), by_link: false, ..person.clone() }), "Not on your team");
        assert_eq!(about(&Person { waits_to_edit: true, by_link: false, ..person.clone() }), "dana@example.com · Needs a plan to edit");
        assert_eq!(about(&Person { guest: false, by_link: false, email: None, ..person }), "");
    }

    #[test]
    fn the_copied_address_is_the_link_while_it_is_open() {
        let mut share = Share::new("https://acme.example".into(), "A 1".into(), "Road".into());
        assert_eq!(share.address().0, "https://acme.example/#project=A%201");
        let token = "ab".repeat(32);
        share.sharing = Some(Sharing { people: vec![], team: Team::Nobody, link: Some(Role::Viewer), token: Some(token.clone()), show_costs: false, editors_share: false, outside: true, can_share: true, can_decide: true });
        assert_eq!(share.address().0, format!("https://acme.example/#share={token}"));
    }
}
