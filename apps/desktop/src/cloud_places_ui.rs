//! File > Open Project on a computer that SAM Cloud has connected (crates/lan-client/src/cloud_app.rs): the projects of this computer
//! and, beside them, those of the person's companies and the ones others share with them. Drawn on design\cloud-and-history
//!. Without that sign-in Open Project is the window it has always been (dialogs.rs).
//!
//! A company's list is asked for when its place is picked and kept while the window is open. Copy to Cloud sends the whole project
//! as SAM's project file; Copy to This Computer brings one the same way. Neither ever replaces a project.
use crate::lang::{told, tr, trs};
use crate::{app::{Action, App}, dialogs::Dialog, jobs::spawn, kit::{self, Btn, Col}, layout::{SP_MD, SP_SM, SP_XS}, rate_display, theme};
use eframe::egui::{self, Stroke};
use sam_commands::{Session, lan::{BroughtIn, CatalogProject, ProjectCatalog, ProjectRead}};
use sam_domain::sharing;
use sam_lan_client::cloud_app::{self, Places};
use std::{cell::Cell, collections::BTreeMap, sync::mpsc::{Receiver, TryRecvError}};

const SIDE_W: f32 = 178.;
const LIST_W: f32 = 620.;
const LIST_H: f32 = 330.;
const PLACE_H: f32 = 34.;
const STOPPED: &str = "The request stopped before the server answered. Try again.";

type Answer<T> = Receiver<Result<T, String>>;

fn heard<T>(slot: &mut Option<Answer<T>>) -> Option<Result<T, String>> {
    let answer = match slot.as_ref()?.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err(STOPPED.into()),
    };
    *slot = None;
    Some(answer)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place { Here, Company(usize), Shared }

/// A project of this computer on its way to a company.
#[derive(Debug)]
struct Sending { id: String, name: String, to: usize, new_id: String }

/// What a company's server answered to a project that came: it is there, or its ID is taken.
enum Sent { There(BroughtIn), Taken(String) }

pub(crate) struct CloudPlaces {
    places: Places,
    at: Place,
    picked: Option<String>,
    /// This computer's projects: ID, name, status and data date.
    here: Vec<[String; 4]>,
    lists: BTreeMap<String, Result<Vec<CatalogProject>, String>>,
    /// The site has been asked which companies there are now.
    asked: bool,
    refreshing: Option<Answer<Places>>,
    reading: Option<(String, Option<Answer<ProjectCatalog>>)>,
    /// A shared project whose server is being signed in to: what to open then.
    entering: Option<((String, sharing::Target), Option<Answer<String>>)>,
    sending: Option<Sending>,
    sent: Option<(String, Option<Answer<Sent>>)>,
    bringing: Option<Answer<Vec<u8>>>,
    error: Option<String>,
    said: Option<String>,
}

impl std::fmt::Debug for CloudPlaces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("CloudPlaces").field("at", &self.at).field("picked", &self.picked).finish_non_exhaustive() }
}

#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) close: bool,
    pub(crate) action: Option<Action>,
    pub(crate) replacement: Option<Dialog>,
    /// A project that arrived from a company, as SAM's project file.
    pub(crate) arrived: Option<Vec<u8>>,
}

enum Pressed { Open, Share, Send, Bring, CopyLink, Several, Cancel }

impl CloudPlaces {
    pub(crate) fn new(places: Places, here: Vec<[String; 4]>, picked: Option<String>) -> Self {
        Self {
            places, at: Place::Here, picked, here, lists: BTreeMap::new(), asked: false, refreshing: None, reading: None, entering: None, sending: None, sent: None,
            bringing: None, error: None, said: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn answered(mut self, address: &str, projects: Vec<CatalogProject>) -> Self { self.asked = true; self.lists.insert(address.into(), Ok(projects)); self }

    fn company(&self) -> Option<&cloud_app::Company> { match self.at { Place::Company(n) => self.places.companies.get(n), _ => None } }

    fn hear(&mut self, shown: &mut Shown) {
        match heard(&mut self.refreshing) {
            Some(Ok(places)) => {
                let name = self.company().map(|company| company.slug.clone());
                self.places = places;
                // The same company stays picked, wherever it is in the list now.
                if let Some(slug) = name { self.at = self.places.companies.iter().position(|company| company.slug == slug).map_or(Place::Here, Place::Company); }
            }
            Some(Err(error)) => {
                if error == cloud_app::SIGNED_OUT { self.places = Places::default(); self.at = Place::Here; }
                self.error = Some(error);
            }
            None => {}
        }
        if let Some((address, answer)) = &mut self.reading && let Some(answer) = heard(answer) {
            let mut projects = answer.map(|catalog| catalog.projects);
            if let Ok(projects) = &mut projects { projects.sort_by_key(|p| p.name.to_lowercase()); }
            self.lists.insert(std::mem::take(address), projects);
            self.reading = None;
        }
        if let Some((target, answer)) = &mut self.entering && let Some(answer) = heard(answer) {
            match answer {
                Ok(_) => { shown.action = Some(Action::OpenTarget { origin: target.0.clone(), target: target.1.clone() }); shown.close = true; }
                Err(error) => self.error = Some(error),
            }
            self.entering = None;
        }
        if let Some((address, answer)) = &mut self.sent && let Some(answer) = heard(answer) {
            match answer {
                Ok(Sent::There(project)) => {
                    let (address, name) = (std::mem::take(address), project.name.clone());
                    self.said = Some(format!("{name} is copied. The project on this computer stays as it is."));
                    if let Some(to) = self.places.companies.iter().position(|company| company.address == address) { self.at = Place::Company(to); }
                    self.picked = Some(project.project_id);
                    self.lists.remove(&address);
                    self.sending = None;
                }
                Ok(Sent::Taken(why)) => self.error = Some(why),
                Err(error) => self.error = Some(error),
            }
            self.sent = None;
        }
        match heard(&mut self.bringing) { Some(Ok(file)) => { shown.arrived = Some(file); shown.close = true; } Some(Err(error)) => self.error = Some(error), None => {} }
    }

    fn busy(&self) -> bool { self.reading.is_some() || self.entering.is_some() || self.sent.is_some() || self.bringing.is_some() }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, project_file: impl Fn(&str) -> Result<Vec<u8>, String>) -> Shown {
        let mut shown = Shown::default();
        self.hear(&mut shown);
        if shown.close { return shown; }
        // The window shows the companies it knew while the site says which there are now.
        if !std::mem::replace(&mut self.asked, true) { self.refreshing = spawn("sam-cloud-places", ctx, cloud_app::places).ok(); }
        if self.busy() || self.refreshing.is_some() { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
        if let Some(address) = self.company().filter(|company| company.closed.is_none()).map(|company| company.address.clone())
            && !self.lists.contains_key(&address) && self.reading.is_none()
        {
            let ask = address.clone();
            match spawn("sam-cloud-list", ctx, move || cloud_app::catalog(&ask)) {
                Ok(answer) => self.reading = Some((address, Some(answer))),
                Err(error) => { self.lists.insert(address, Err(format!("Could not start the request: {error}"))); }
            }
        }
        theme::heading(ui, "Open Project");
        if self.sending.is_some() { self.send_form(ui, ctx, &project_file); } else { self.window(ui, ctx, &mut shown); }
        if let Some(said) = &self.said { ui.label(egui::RichText::new(told(said.as_str())).color(theme::GREEN_TEXT)); }
        if let Some(error) = &self.error { ui.add(egui::Label::new(egui::RichText::new(told(error.as_str())).color(theme::CRITICAL)).wrap()); }
        crate::dialog_help::topic_text(ui, "dlg-open");
        shown
    }

    fn window(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shown: &mut Shown) {
        let wide = crate::kit::beside_commands(ui, SIDE_W + SP_MD + LIST_W) - SIDE_W - SP_MD;
        let (panel, pressed) = crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = SP_MD;
            self.side(ui);
            let opened = self.list(ui, wide);
            (opened, kit::command_column(ui, |col| self.commands(col)))
        }).inner;
        match pressed.or(panel.then_some(Pressed::Open)) {
            Some(Pressed::Cancel) => shown.close = true,
            Some(Pressed::Several) => shown.replacement = Some(Dialog::OpenTogether { ids: Default::default() }),
            Some(Pressed::Open) => self.open(ctx, shown),
            Some(Pressed::Share) => if let (Some(company), Some(id)) = (self.company(), &self.picked) {
                let name = self.lists.get(&company.address).and_then(|list| list.as_ref().ok()?.iter().find(|p| p.id == *id)).map_or_else(|| id.clone(), |p| p.name.clone());
                shown.replacement = Some(Dialog::Share(Box::new(crate::share_ui::Share::new(company.address.clone(), id.clone(), name))));
            },
            Some(Pressed::Send) => if let Some(row) = self.here.iter().find(|row| Some(&row[0]) == self.picked.as_ref()) {
                let to = self.places.companies.iter().position(|company| company.closed.is_none()).unwrap_or(0);
                self.sending = Some(Sending { id: row[0].clone(), name: row[1].clone(), to, new_id: row[0].clone() });
                (self.error, self.said) = (None, None);
            },
            Some(Pressed::Bring) => self.bring(ctx),
            Some(Pressed::CopyLink) => if let Some(shared) = self.shared() { ctx.copy_text(shared.address.clone()); self.said = Some("Link copied. It opens for the people who have this project.".into()); },
            None => {}
        }
    }

    fn shared(&self) -> Option<&cloud_app::Shared> { self.places.shared.iter().find(|shared| Some(&shared.address) == self.picked.as_ref()) }

    fn open(&mut self, ctx: &egui::Context, shown: &mut Shown) {
        let Some(id) = self.picked.clone() else { return };
        (self.error, self.said) = (None, None);
        match self.at {
            Place::Here => { shown.action = Some(Action::Open(id)); shown.close = true; }
            // The list was read with a sign-in to this server, which opening uses again.
            Place::Company(_) => if let Some(company) = self.company() { shown.action = Some(Action::OpenShared { origin: company.address.clone(), id }); shown.close = true; },
            Place::Shared => {
                let Some(target) = sharing::read_address(&id) else { self.error = Some("This project's address is not valid.".into()); return };
                let address = target.0.clone();
                match spawn("sam-cloud-enter", ctx, move || cloud_app::with_server(&address, sam_lan_client::Client::project_catalog).map(|_| address)) {
                    Ok(answer) => self.entering = Some((target, Some(answer))),
                    Err(error) => self.error = Some(format!("Could not start the request: {error}")),
                }
            }
        }
    }

    /// Asks a company's server for the whole project and makes SAM's project file of it.
    fn bring(&mut self, ctx: &egui::Context) {
        let (Some(address), Some(id)) = (self.company().map(|company| company.address.clone()), self.picked.clone()) else { return };
        (self.error, self.said) = (None, None);
        let work = move || {
            let opened = cloud_app::with_server(&address, |client| client.open_visible(&id))?;
            let ProjectRead::Full(project) = opened.read else { return Err("You do not see all of this project, such as its costs, so it cannot be copied whole. Ask an administrator of the company for a copy.".into()) };
            Session::from_persisted_state(project.state, project.revision)?.export_project_bytes()
        };
        match spawn("sam-cloud-bring", ctx, work) { Ok(answer) => self.bringing = Some(answer), Err(error) => self.error = Some(format!("Could not start the request: {error}")) }
    }

    /// The places at the left.
    fn side(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
        egui::Frame::new().stroke(Stroke::new(1., theme::BORDER)).fill(theme::PANEL).show(ui, |ui| {
            crate::kit::set_width(ui, SIDE_W);
            ui.set_height(LIST_H);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                caption(ui, tr("Local"));
                if place(ui, tr("On This Computer"), None, self.at == Place::Here) { pick = Some(Place::Here); }
                if self.places == Places::default() { return; }
                caption(ui, tr("Cloud"));
                for (n, company) in self.places.companies.iter().enumerate() {
                    if place(ui, &company.name, company.closed.as_deref(), self.at == Place::Company(n)) { pick = Some(Place::Company(n)); }
                }
                if place(ui, tr("Shared with me"), None, self.at == Place::Shared) { pick = Some(Place::Shared); }
            });
        });
        if let Some(at) = pick && at != self.at {
            (self.at, self.picked, self.error, self.said) = (at, None, None, None);
            // Asked again after a mistake, so a lost connection is not the last word.
            if let Some(address) = self.company().map(|company| company.address.clone()) && self.lists.get(&address).is_some_and(Result::is_err) { self.lists.remove(&address); }
        }
    }

    /// The projects of the picked place. True when one was double-clicked.
    fn list(&mut self, ui: &mut egui::Ui, wide: f32) -> bool {
        let inner = wide - 14.;
        let part = |share: f32| (inner * share).floor();
        let (cols, rows, empty): (Vec<Col>, Vec<(String, Vec<String>)>, Option<String>) = match self.at {
            Place::Here => (
                vec![Col::new("Project", part(0.44)), Col::new("Project ID", part(0.22)), Col::new("Status", part(0.16)), Col::new("Data Date", part(0.18))],
                self.here.iter().map(|[id, name, status, date]| (id.clone(), vec![name.clone(), id.clone(), tr(status).to_owned(), rate_display::date(date)])).collect(),
                self.here.is_empty().then(|| "There are no projects on this computer yet. Choose File > New to create one.".to_owned()),
),
            Place::Company(_) => {
                let company = self.company();
                let list = company.and_then(|company| self.lists.get(&company.address));
                let empty = match (company.and_then(|company| company.closed.clone()), list) {
                    (Some(closed), _) => Some(closed),
                    (None, None) => Some("Waiting for the server…".to_owned()),
                    (None, Some(Err(error))) => Some(error.clone()),
                    (None, Some(Ok(projects))) if projects.is_empty() => Some("There are no projects here yet. Copy one from this computer: pick On This Computer, then Copy to Cloud.".to_owned()),
                    _ => None,
                };
                let changed = |p: &CatalogProject| p.saved.as_ref().map_or_else(String::new, |(at, who)| format!("{who}, {}", crate::history_ui::when_text(at)));
                // On a small screen the data date gives its room to the names and to who is there.
                let roomy = inner > 480.;
                let cols = if roomy {
                    vec![Col::new("Project", part(0.35)), Col::new("Data Date", part(0.15)), Col::new("Last Change", part(0.32)), Col::new("Open Now", part(0.18))]
                } else {
                    vec![Col::new("Project", part(0.42)), Col::new("Last Change", part(0.34)), Col::new("Open Now", part(0.24))]
                };
                let cells = |p: &CatalogProject| {
                    let date = roomy.then(|| p.dates.as_ref().map_or_else(String::new, |d| rate_display::date(&d.data_date)));
                    [Some(p.name.clone()), date, Some(changed(p)), Some(p.here.join(", "))].into_iter().flatten().collect()
                };
                (cols, list.and_then(|list| list.as_ref().ok()).into_iter().flatten().map(|p| (p.id.clone(), cells(p))).collect(), empty)
            }
            Place::Shared => (
                vec![Col::new("Project", part(0.44)), Col::new("Shared By", part(0.36)), Col::new("You Are", part(0.20))],
                self.places.shared.iter().map(|s| (s.address.clone(), vec![s.project.clone(), format!("{}, {}", s.shared_by, s.company), tr(sharing::Role::parse(&s.role).map_or("Viewer", sharing::Role::label)).to_owned()])).collect(),
                self.places.shared.is_empty().then(|| "Nobody has shared a project with you yet.".to_owned()),
),
        };
        if self.picked.as_ref().is_some_and(|id| !rows.is_empty() && !rows.iter().any(|(row, _)| row == id)) { self.picked = None; }
        let mut opened = false;
        kit::list_panel(ui, ("open-place", format!("{:?}", self.at)), &cols, LIST_H, None, empty.as_deref(), |ui| {
            kit::rows_in_view(ui, rows.len(), |ui, n| {
                let (id, cells) = &rows[n];
                let cells: Vec<&str> = cells.iter().map(String::as_str).collect();
                let response = kit::list_row(ui, &cols, self.picked.as_ref() == Some(id), Some(crate::icons::IconId::Projects), &cells);
                if response.double_clicked() { opened = true; }
                if response.clicked() { self.picked = Some(id.clone()); self.error = None; }
            });
        });
        opened
    }

    fn commands(&self, col: &mut kit::Column) -> Option<Pressed> {
        let mut pressed = None;
        let one = self.picked.is_some() && !self.busy();
        let why = if self.busy() { "Wait for the server's answer." } else { "Select a project." };
        if col.button(Btn::new("&Open").default().enabled(one).why(why)) { pressed = Some(Pressed::Open); }
        if col.button(Btn::new("Cancel")) { pressed = Some(Pressed::Cancel); }
        col.gap();
        match self.at {
            Place::Here => {
                let somewhere = self.places.companies.iter().any(|company| company.closed.is_none());
                if col.button(Btn::new("Copy to &Cloud...").enabled(one && somewhere).why(if somewhere { why } else { "You are not on a company's team whose server is running." }).hint("Puts a copy of this project on your company's server")) { pressed = Some(Pressed::Send); }
                if col.button(Btn::new("Open &Several...").enabled(self.here.len() > 1).why("The workspace needs at least two projects").hint("Open several projects together, so their links and resources show at once")) { pressed = Some(Pressed::Several); }
            }
            Place::Company(_) => {
                if col.button(Btn::new("&Share...").enabled(one).why(why).hint("Choose who can open this project, and what they can do")) { pressed = Some(Pressed::Share); }
                if col.button(Btn::new("Copy to This &Computer...").enabled(one).why(why).hint("Puts a copy of this project on this computer")) { pressed = Some(Pressed::Bring); }
            }
            Place::Shared => if col.button(Btn::new("Copy &Link").enabled(one).why(why)) { pressed = Some(Pressed::CopyLink); },
        }
        col.gap();
        crate::dialog_help::column_help(col, "dlg-open");
        pressed
    }

    /// Copy to Cloud: which company, and under which ID.
    fn send_form(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, project_file: &impl Fn(&str) -> Result<Vec<u8>, String>) {
        let waiting = self.sent.is_some();
        let Some(sending) = &mut self.sending else { return };
        let mut back = false;
        let mut go = false;
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 430.);
                ui.spacing_mut().item_spacing.y = SP_SM;
                theme::strong(ui, trs(format!("Copy {} to the cloud", sending.name)));
                ui.add(egui::Label::new(tr("The whole project goes along: its baselines, layouts and dates. The project on this computer stays as it is, and the two are separate from then on.")).wrap());
                crate::layout::form_grid("cloud-send").show(ui, |ui| {
                    let caption = ui.label(tr("Company"));
                    let named = |n: usize| self.places.companies.get(n).map_or("", |company| company.name.as_str());
                    egui::ComboBox::from_id_salt("cloud-send-to").selected_text(named(sending.to)).width(crate::kit::within(ui, crate::layout::W_LONG)).show_ui(ui, |ui| {
                        for (n, company) in self.places.companies.iter().enumerate().filter(|(_, company)| company.closed.is_none()) { ui.selectable_value(&mut sending.to, n, &company.name); }
                    }).response.labelled_by(caption.id);
                    ui.end_row();
                    let caption = ui.label(tr("Project ID there"));
                    ui.add_enabled(!waiting, egui::TextEdit::singleline(&mut sending.new_id).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(caption.id);
                    ui.end_row();
                });
                if waiting { crate::kit::row(ui, |ui| { ui.spinner(); ui.label(tr("Copying the project…")); }); }
            });
            kit::command_column(ui, |col| {
                let ready = !waiting && !sending.new_id.trim().is_empty();
                go = col.button(Btn::new("&Copy").default().enabled(ready).why(if waiting { "Wait for the server's answer." } else { "Type an ID for the project." }));
                back = col.button(Btn::new("&Back").enabled(!waiting).why("Wait for the server's answer."));
                col.gap();
                crate::dialog_help::column_help(col, "dlg-open");
            });
        });
        if back { self.sending = None; self.error = None; return; }
        if !go { return; }
        self.error = None;
        let Some(address) = self.places.companies.get(sending.to).map(|company| company.address.clone()) else { return };
        let (server, id) = (address.clone(), sending.new_id.trim().to_owned());
        let work = project_file(&sending.id).and_then(|file| spawn("sam-cloud-send", ctx, move || {
            // An ID that is taken is a question to the person, not a mistake.
            let taken = Cell::new(false);
            let answer = cloud_app::with_server(&server, |client| client.bring_in(file.clone(), Some(&id), None).inspect_err(|error| taken.set(error.status == Some(409))));
            match answer { Ok(project) => Ok(Sent::There(project)), Err(why) if taken.get() => Ok(Sent::Taken(why)), Err(why) => Err(why) }
        }).map_err(|error| format!("Could not start the request: {error}")));
        match work { Ok(answer) => self.sent = Some((address, Some(answer))), Err(error) => self.error = Some(error) }
    }
}

fn caption(ui: &mut egui::Ui, text: &str) {
    ui.add_space(SP_SM);
    crate::kit::row(ui, |ui| { ui.add_space(SP_MD); ui.label(egui::RichText::new(text).size(theme::SMALL).color(theme::SECONDARY)); });
    ui.add_space(SP_XS);
}

/// One place: the whole width can be clicked. A closed one is grey and says why under the pointer.
fn place(ui: &mut egui::Ui, name: &str, closed: Option<&str>, picked: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), PLACE_H), egui::Sense::click());
    if picked { theme::paint_selected(ui.painter(), rect); } else if response.hovered() { ui.painter().rect_filled(rect, 0., theme::BLUE_TINT); }
    let font = if picked { theme::semibold(theme::BODY) } else { theme::font(theme::BODY) };
    let cut = kit::paint_cell_text(ui.painter(), rect, rect.left() + SP_MD, rect.center().y, name, font, if closed.is_some() { theme::DISABLED_TEXT } else { theme::INK });
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, name));
    let response = match closed { Some(why) => response.on_hover_text(told(why)), None if cut => response.on_hover_text(name), None => response };
    response.clicked()
}

impl App {
    /// The window for File > Open Project: with the cloud places on a computer that SAM Cloud has connected.
    pub(crate) fn open_project_window(&mut self) -> Dialog {
        // The tests of the window that has always been there must not depend on whether this computer is connected.
        if cfg!(test) { return Dialog::OpenProject; }
        let Some(places) = cloud_app::known() else { return Dialog::OpenProject };
        Dialog::OpenPlaces(Box::new(CloudPlaces::new(places, self.projects_here(), Some(self.selected_project.clone()).filter(|id| !id.is_empty()))))
    }

    /// This computer's projects for the list, each read once.
    pub(crate) fn projects_here(&self) -> Vec<[String; 4]> {
        let Some(store) = &self.store else { return Vec::new() };
        self.projects.items.iter().filter(|row| !row.group).map(|row| {
            let read = store.load(&row.id).ok().map(|record| (sam_domain::project_record::effective(&record.state.document).status.label().to_owned(), record.state.document.input.project.data_date));
            let (status, date) = read.unwrap_or_default();
            [row.id.clone(), row.name.clone(), status, date]
        }).collect()
    }

    /// A project of this computer as SAM's project file.
    pub(crate) fn project_file(&self, id: &str) -> Result<Vec<u8>, String> {
        if let Some(session) = self.session.as_ref().filter(|session| !self.lan.active() && session.document().input.project.id == id && session.dirty()) {
            let name = &session.document().name;
            return Err(format!("{name} has changes that are not saved. Save them first (Ctrl+S), then copy it."));
        }
        Session::open(self.store.as_ref().ok_or("No workspace")?, id)?.export_project_bytes()
    }

    /// Adds a project that came from a company to this computer, saved, and opens it.
    pub(crate) fn keep_arrived(&mut self, file: &[u8], ctx: &egui::Context) -> Result<String, String> {
        let mut session = sam_commands::import_session_bytes(file)?;
        let old = session.document().input.project.id.clone();
        let copy = self.free_import_id(&old)?;
        if let Some(copy) = &copy { session.as_new_project(copy)?; }
        let (id, name) = (session.document().input.project.id.clone(), session.document().name.clone());
        session.save(self.store.as_mut().ok_or("No workspace")?)?;
        self.refresh_projects()?;
        self.perform(Action::Open(id.clone()), ctx)?;
        Ok(if copy.is_some() { format!("{name} is on this computer now, as {id}, because there is already a project {old} here.") } else { format!("{name} is on this computer now.") })
    }
}
