use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::grid_role::CellWidth;
use crate::app::{Action, App};
use eframe::egui;
use sam_commands::{Session, lan::PreviewCommit};
use sam_domain::new_project::{Placement, Preview, Receipt, Request};
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::{path::PathBuf, sync::mpsc};

/// One EPS node as the Select EPS tree shows it: its placement, ID, name and depth, in the EPS's own order.
#[derive(Clone, Debug)]
struct EpsRow {
    placement: Placement,
    id: String,
    name: String,
    depth: usize,
}

#[derive(Debug)]
struct Choices {
    eps: Vec<EpsRow>,
    managers: Vec<(String, String)>,
    rates: [String; 5],
    /// The picker can add an EPS node (the standard behaviour: an administrator adds one in the same tree): in a local workspace, and on a
    /// server for an account that manages at least one EPS namespace.
    can_add_eps: bool,
    /// On a server: the EPS namespaces this account manages (an added node goes into one of them).
    managed: Vec<String>,
}

/// The standard Select EPS picker, opened by the EPS field's button: the tree, and the Add row when adding a node.
#[derive(Debug, Default)]
struct Picker {
    selected: Option<Placement>,
    adding: Option<(String, String)>,
    error: Option<String>,
}

/// The pages of the standard Create a New Project wizard, in the standard order, then SAM's review of what Finish creates.
const PAGES: [&str; 5] = ["Select EPS", "Project details", "Project Start and End Dates", "Responsible Manager", "Assignment Rate Type"];

#[derive(Clone, Debug)]
enum Target {
    Local(PathBuf),
    Shared(String),
    /// The browser try-out: the project opens in memory (tryout.rs).
    #[cfg(target_arch = "wasm32")]
    Tryout,
}

#[derive(Debug)]
enum Reply { Choices(Choices), Review(Preview), Saved(Receipt) }

#[derive(Debug)]
pub(crate) struct Wizard {
    target: Target,
    request: Request,
    step: usize,
    finish: String,
    choices: Option<Choices>,
    review: Option<Preview>,
    work: Option<mpsc::Receiver<Result<Reply, String>>>,
    error: Option<String>,
    picker: Option<Picker>,
}

/// The EPS tree in its saved sibling order, depth first (a shared server's namespaces are the top level).
fn tree(nodes: &sam_domain::eps::Directory, namespace: Option<&str>) -> Vec<EpsRow> {
    let base = usize::from(namespace.is_some());
    let mut out = Vec::new();
    let mut stack: Vec<(usize, String)> = nodes.children(None).into_iter().rev().map(|id| (base, id)).collect();
    while let Some((depth, id)) = stack.pop() {
        if out.len() > nodes.nodes.len() { break; }
        stack.extend(nodes.children(Some(&id)).into_iter().rev().map(|child| (depth + 1, child)));
        let name = nodes.nodes.get(&id).map(|n| n.name.clone()).unwrap_or_default();
        out.push(EpsRow { placement: Placement { namespace: namespace.map(str::to_owned), node: id.clone() }, id, name, depth });
    }
    out
}

fn eps_label(choices: &Choices, placement: Option<&Placement>) -> String {
    placement.and_then(|p| choices.eps.iter().find(|r| &r.placement == p))
.map(|r| {
            let named = if r.name == r.id { r.name.clone() } else { format!("{} ({})", r.name, r.id) };
            match &r.placement.namespace { Some(ns) => format!("{ns} / {named}"), None => named }
        })
.unwrap_or_default()
}

/// The EPS a workspace starts with, as a server does: without one a new user could not create a project before finding out
/// how to add an EPS (a teacher's first try with 0.4.9, 24 Dec 2026).
fn first_eps(db: &mut Workspace) -> Result<(), String> {
    let saved = db.eps_directory()?;
    if !saved.nodes.is_empty() { return Ok(()); }
    db.apply_eps(sam_domain::eps::Change {
        expected_revision: saved.revision,
        nodes: std::collections::BTreeMap::from([("Projects".to_owned(), sam_domain::eps::Node { name: "Projects".to_owned(), parent_source_id: None })]),
        placements: Default::default(), remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None,
    }).map(|_| ())
}

/// What Finish still waits for, in the words of the pages.
fn missing(request: &Request) -> Vec<&'static str> {
    [("an EPS", request.placement.is_none()), ("a Project ID", request.id.trim().is_empty()), ("a Project Name", request.name.trim().is_empty()),
     ("a Planned Start", request.planned_start.trim().is_empty())].into_iter().filter(|(_, empty)| *empty).map(|(name, _)| name).collect()
}

/// "a Project ID and a Project Name".
fn listed(names: &[&str]) -> String {
    // Another language names the boxes themselves, one after the other: articles and "and" are English grammar.
    if crate::lang::spoken() != "en" {
        return names.iter().map(|name| crate::lang::tr(name.trim_start_matches("an ").trim_start_matches("a "))).collect::<Vec<_>>().join(", ");
    }
    match names { [] => String::new(), [one] => (*one).to_owned(), [first @ .., last] => format!("{} and {last}", first.join(", ")) }
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn load_choices(target: &Target) -> Result<Choices, String> {
    let (eps, obs, preferences, can_add_eps, managed) = match target {
        #[cfg(target_arch = "wasm32")]
        Target::Tryout => return Ok(Choices {
            eps: vec![EpsRow {
                placement: Placement { namespace: None, node: "TRYOUT".into() },
                id: "TRYOUT".into(),
                name: "Your projects in this browser".into(),
                depth: 0,
            }],
            managers: Vec::new(),
            rates: ["Price / Unit", "Price / Unit2", "Price / Unit3", "Price / Unit4", "Price / Unit5"].map(String::from),
            can_add_eps: false,
            managed: Vec::new(),
        }),
        Target::Local(path) => {
            let mut db = Workspace::open(path)?;
            // A workspace that cannot be written to now says so when the project is made; the window opens all the same.
            let _ = first_eps(&mut db);
            (tree(&db.eps_directory()?, None), db.obs()?, db.admin_preferences()?, true, Vec::new())
        }
        Target::Shared(origin) => {
            let client = Client::from_env(origin)?;
            let mut eps = Vec::new();
            let managed = client.eps_namespaces().await.map_err(|e| e.to_string())?;
            for namespace in managed.iter() {
                let directory = client.managed_eps(namespace).await.map_err(|e| e.to_string())?.directory;
                eps.extend(tree(&directory, Some(namespace)));
            }
            (eps, client.obs().await.map_err(|e| e.to_string())?, client.project_creation_preferences().await.map_err(|e| e.to_string())?, !managed.is_empty(), managed)
        }
    };
    Ok(Choices {
        eps,
        managers: obs.nodes.into_iter().map(|(id, node)| (id.clone(), format!("{} ({id})", node.name))).collect(),
        rates: preferences.settings.rate_types,
        can_add_eps,
        managed,
    })
}

/// A new EPS node on the server, under `parent` (a top-level node when none), through the server's Preview and Commit.
#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn add_shared_node(origin: &str, namespace: &str, id: &str, name: &str, parent: Option<String>) -> Result<(), String> {
    let client = Client::from_env(origin)?;
    let saved = client.managed_eps(namespace).await.map_err(|e| e.to_string())?.directory;
    if saved.nodes.contains_key(id) {
        return Err(format!("EPS ID {id} already exists."));
    }
    let change = sam_domain::eps::Change {
        expected_revision: saved.revision,
        nodes: std::collections::BTreeMap::from([(id.to_owned(), sam_domain::eps::Node { name: name.to_owned(), parent_source_id: parent })]),
        placements: Default::default(), remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None,
    };
    let request = sam_commands::lan::EpsRequest { change, new_nodes: vec![id.to_owned()] };
    let preview = client.preview_eps(namespace, &request).await.map_err(|e| e.to_string())?;
    client.commit_eps(namespace, &PreviewCommit { request, preview_sha256: preview.preview_sha256 }).await.map_err(|e| e.to_string())?;
    Ok(())
}

impl Wizard {
    pub(crate) fn new(app: &App, ctx: &egui::Context) -> Self {
        #[cfg(target_arch = "wasm32")]
        if crate::tryout::active() {
            return Self::for_target(Target::Tryout, ctx);
        }
        // Signed in to a company server (the browser, or the desktop with a shared project open): the project is made there.
        let origin = app.import_server().unwrap_or_default();
        let target = if origin.is_empty() { Target::Local(app.workspace_path.clone()) } else { Target::Shared(origin) };
        Self::for_target(target, ctx)
    }

    pub(crate) fn for_server(origin: String, ctx: &egui::Context) -> Self {
        Self::for_target(Target::Shared(origin), ctx)
    }

    fn for_target(target: Target, ctx: &egui::Context) -> Self {
        let mut wizard = Self {
            target,
            request: Request {
                id: String::new(), name: String::new(),
                planned_start: crate::file_picker::today_at_eight(), confirmed_start: String::new(),
                must_finish_by: None, placement: None, manager: None, rate_type: 1,
            },
            step: 0, finish: String::new(), choices: None, review: None, work: None, error: None, picker: None,
        };
        let target = wizard.target.clone();
        wizard.start(ctx, crate::jobs::job!(move { crate::jobs::wait!(load_choices(&target)).map(Reply::Choices) }));
        wizard
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Result<Reply, String> + Send + 'static) {
        self.work = match crate::jobs::spawn("sam-new-project", ctx, job) {
            Ok(receiver) => Some(receiver),
            Err(error) => { self.error = Some(format!("Could not start the request: {error}")); return; }
        };
        self.error = None;
    }

    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, ctx: &egui::Context, job: impl std::future::Future<Output = Result<Reply, String>> + 'static) {
        self.work = match crate::jobs::spawn("sam-new-project", ctx, job) {
            Ok(receiver) => Some(receiver),
            Err(error) => { self.error = Some(format!("Could not start the request: {error}")); return; }
        };
        self.error = None;
    }

    pub(crate) fn busy(&self) -> bool { self.work.is_some() }

    /// The first page shown: Select EPS, except in the browser try-out, which has only "Your projects in this browser".
    fn first_step(&self) -> usize {
        #[cfg(target_arch = "wasm32")]
        if matches!(self.target, Target::Tryout) {
            return 1;
        }
        0
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context)
        -> (bool, Option<Result<String, String>>, Option<Action>)
    {
        crate::theme::heading(ui, "New Project");
        if let Some(work) = &self.work {
            match work.try_recv() {
                Ok(reply) => {
                    self.work = None;
                    match reply {
                        Ok(Reply::Choices(choices)) => {
                            // starts on an EPS node (the first one), never on none.
                            if self.request.placement.is_none() {
                                self.request.placement = choices.eps.first().map(|r| r.placement.clone());
                            }
                            // The browser try-out has one place for projects, so its wizard starts at the Project ID page.
                            if self.first_step() > self.step {
                                self.step = self.first_step();
                            }
                            self.choices = Some(choices);
                        }
                        Ok(Reply::Review(review)) => self.review = Some(review),
                        Ok(Reply::Saved(receipt)) => {
                            let note = Ok(format!("Created {}.", receipt.project));
                            return match &self.target {
                                Target::Shared(origin) => {
                                    app.planner_profiles.refresh_if_idle(ctx);
                                    (true, Some(note), Some(Action::OpenShared { origin: origin.clone(), id: receipt.project }))
                                }
                                #[cfg(target_arch = "wasm32")]
                                Target::Tryout => {
                                    let result = crate::tryout::new_project(app, &self.request).map(|made| if made { format!("Created {}.", receipt.project) } else { String::new() });
                                    (true, Some(result), None)
                                }
                                Target::Local(_) => {
                                    let opened = app.store.as_ref().ok_or("No workspace is open.".to_string())
.and_then(|store| Session::open(store, &receipt.project));
                                    match opened {
                                        Ok(session) => {
                                            app.open_projects = Default::default();
                                            app.show_local_session(session);
                                            let result = app.refresh_projects().map_or_else(
                                                |e| Ok(format!("Created {}. Could not refresh the project list: {e}", receipt.project)),
                                                |_| note,
);
                                            (true, Some(result), None)
                                        }
                                        Err(e) => (true, Some(Ok(format!("Created {}. Could not open it: {e}", receipt.project))), None),
                                    }
                                }
                            };
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return (false, None, None);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.work = None;
                    self.error = Some("The project request did not return a result.".into());
                }
            }
        }
        if let Some(error) = &self.error { ui.colored_label(crate::theme::CRITICAL, told(error)); }
        if self.choices.is_none() {
            if ui.add(crate::kit::cmd("Reload project choices")).clicked() {
                let target = self.target.clone();
                self.start(ctx, crate::jobs::job!(move { crate::jobs::wait!(load_choices(&target)).map(Reply::Choices) }));
            }
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked(), None, None);
        }
        if self.picker.is_some() {
            return self.show_picker(ui, ctx);
        }
        let Some(choices) = &self.choices else { return (false, None, None) };
        let last = PAGES.len();
        if self.step < last {
            crate::theme::strong(ui, PAGES[self.step]);
        } else {
            crate::theme::strong(ui, tr("Review New Project"));
        }
        ui.add_space(crate::layout::SP_SM);
        let mut open_picker = false;
        crate::layout::form_grid(("new-project-page", self.step)).num_columns(2).show(ui, |ui| match self.step {
            0 => {
                let caption = ui.label(tr("EPS"));
                ui.horizontal(|ui| {
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut eps_label(choices, self.request.placement.as_ref())).hint_text(tr("No EPS chosen yet")).cell_width(300.))
.labelled_by(caption.id);
                    open_picker = ui.add(crate::kit::cmd("Choose\u{2026}")).on_hover_text(tr("Select EPS: the enterprise folder the project is created in")).clicked();
                });
                ui.end_row();
            }
            1 => {
                for (label, value) in [("Project ID", &mut self.request.id), ("Project Name", &mut self.request.name)] {
                    let caption = ui.label(told(label));
                    let field = ui.add(egui::TextEdit::singleline(value).cell_width(300.)).labelled_by(caption.id);
                    if label == "Project ID" { crate::kit::first_field(ui, &field); }
                    ui.end_row();
                }
            }
            2 => {
                // The standard dates page with the shared date field; a typed or picked day without a time starts at 08:00.
                let caption = ui.label(tr("Planned Start"));
                ui.add(crate::date_picker::DateEdit::new(&mut self.request.planned_start, crate::date_picker::Kind::DateTime).name("Planned Start").default_time(8, 0))
.labelled_by(caption.id);
                ui.end_row();
                let caption = ui.label(tr("Must Finish By"));
                ui.add(crate::date_picker::DateEdit::new(&mut self.finish, crate::date_picker::Kind::DateTime).name("Must Finish By"))
.labelled_by(caption.id);
                ui.end_row();
            }
            3 => {
                let caption = ui.label(tr("Responsible Manager"));
                let selected = choices.managers.iter().find(|(id, _)| Some(id) == self.request.manager.as_ref());
                egui::ComboBox::from_id_salt("new-project-manager").selected_text(selected.map_or("", |(_, name)| name)).width(300.)
.show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.request.manager, None, "");
                        for (id, name) in &choices.managers { ui.selectable_value(&mut self.request.manager, Some(id.clone()), word(name)); }
                    }).response.labelled_by(caption.id);
                ui.end_row();
            }
            4 => {
                let caption = ui.label(tr("Rate Type"));
                egui::ComboBox::from_id_salt("new-project-rate-type").selected_text(word(&choices.rates[usize::from(self.request.rate_type.clamp(1, 5) - 1)])).width(300.)
.show_ui(ui, |ui| {
                        for (index, name) in choices.rates.iter().enumerate() {
                            ui.selectable_value(&mut self.request.rate_type, index as u8 + 1, word(name));
                        }
                    }).response.labelled_by(caption.id);
                ui.end_row();
            }
            _ => {
                if let Some(review) = &self.review {
                    for line in &review.lines { ui.label(told(line)); ui.end_row(); }
                }
            }
        });
        if open_picker {
            self.picker = Some(Picker { selected: self.request.placement.clone(), ..Picker::default() });
            return (false, None, None);
        }
        let missing = missing(&self.request);
        let ready = missing.is_empty();
        ui.add_space(crate::layout::SP_SM);
        if !ready && self.step < last { ui.label(trs(format!("Finish still needs {}.", listed(&missing)))); }
        let primary = project_action(self.step, ready, self.review.is_some());
        let clicks = crate::dialogs::wizard_footer(ui, ("Prev", self.step > self.first_step()), self.step + 1 < last, Some(primary), Some("Cancel"));
        if clicks.finish && self.step == last && let Some(review) = &self.review {
            let approval = PreviewCommit { request: self.request.clone(), preview_sha256: review.preview_sha256.clone() };
            let target = self.target.clone();
            self.start(ctx, crate::jobs::job!(move {
                let receipt = match target {
                    Target::Local(path) => {
                        let state = sam_commands::new_project::state(&approval.request)?;
                        let receipt = Workspace::open(&path)?.commit_new_project(&approval.request, &state, &approval.preview_sha256)?;
                        // The new project takes the enterprise default financial period calendar.
                        sam_commands::finance_dictionary::seed_default_calendar(&path, &approval.request.id)?;
                        receipt
                    }
                    Target::Shared(origin) => crate::jobs::wait!(Client::from_env(&origin)?.commit_new_project(&approval)).map_err(|e| e.to_string())?,
                    #[cfg(target_arch = "wasm32")]
                    Target::Tryout => Receipt { project: approval.request.id.clone(), revision: 0 },
                };
                Ok(Reply::Saved(receipt))
            }));
            self.review = None;
            return (false, None, None);
        }
        if clicks.back {
            self.step -= 1;
            self.review = None;
            self.error = None;
        }
        if clicks.next {
            self.step += 1;
            self.error = None;
        }
        let finish = clicks.finish && self.step < last;
        let cancel = clicks.cancel;
        if finish {
            // The standard Finish: the project as the pages set it; the Planned Start is also the first Data Date.
            self.request.confirmed_start.clone_from(&self.request.planned_start);
            self.request.must_finish_by = (!self.finish.trim().is_empty()).then(|| self.finish.trim().to_owned());
            self.step = last;
            let request = self.request.clone();
            let target = self.target.clone();
            self.start(ctx, crate::jobs::job!(move {
                let preview = match target {
                    Target::Local(path) => {
                        let state = sam_commands::new_project::state(&request)?;
                        Workspace::open(&path)?.preview_new_project(&request, &state)?
                    }
                    Target::Shared(origin) => crate::jobs::wait!(Client::from_env(&origin)?.preview_new_project(&request)).map_err(|e| e.to_string())?,
                    #[cfg(target_arch = "wasm32")]
                    Target::Tryout => crate::tryout::preview_new_project(&request)?,
                };
                Ok(Reply::Review(preview))
            }));
        }
        (cancel, None, None)
    }

    /// The standard Select EPS: the EPS tree; Select takes the highlighted node, Add puts a new node under it (local
    /// workspaces, and servers where the account manages an EPS, as Enterprise > Enterprise Project Structure does), Cancel leaves the choice as it was.
    fn show_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>, Option<Action>) {
        let (Some(choices), Some(picker)) = (&self.choices, &mut self.picker) else { return (false, None, None) };
        crate::theme::strong(ui, tr("Select EPS"));
        if let Some(error) = &picker.error { ui.colored_label(crate::theme::CRITICAL, told(error)); }
        egui::ScrollArea::vertical().id_salt("select-eps-tree").max_height(280.).show(ui, |ui| {
            crate::layout::table_grid("select-eps-rows").num_columns(2).show(ui, |ui| {
                crate::theme::strong(ui, tr("EPS ID"));
                crate::theme::strong(ui, tr("EPS Name"));
                ui.end_row();
                for row in &choices.eps {
                    let chosen = picker.selected.as_ref() == Some(&row.placement);
                    let id = match &row.placement.namespace { Some(ns) if row.depth == 1 => format!("{ns} / {}", row.id), _ => row.id.clone() };
                    if crate::file_grid::cell(ui, chosen, format!("{}{id}", "    ".repeat(row.depth))).clicked() {
                        picker.selected = Some(row.placement.clone());
                    }
                    ui.label(&row.name);
                    ui.end_row();
                }
            });
        });
        let mut added = None;
        if let Some((id, name)) = &mut picker.adding {
            crate::layout::form_grid("select-eps-add").num_columns(2).show(ui, |ui| {
                for (label, value) in [("EPS ID", id), ("EPS Name", name)] {
                    let caption = ui.label(told(label));
                    let field = ui.add(egui::TextEdit::singleline(value).cell_width(240.)).labelled_by(caption.id);
                    if label == "EPS ID" { crate::kit::first_field(ui, &field); }
                    ui.end_row();
                }
            });
            if ui.add_enabled(!picker.adding.as_ref().is_some_and(|(i, n)| i.trim().is_empty() || n.trim().is_empty()), crate::kit::cmd("Save")).clicked() {
                added = picker.adding.clone();
            }
        }
        let mut select = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            select = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Select"), |ui: &mut eframe::egui::Ui| ui.add_enabled(picker.selected.is_some(), crate::kit::cmd("Select"))).clicked();
            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Add"), |ui: &mut eframe::egui::Ui| ui.add_enabled(choices.can_add_eps && picker.adding.is_none(), crate::kit::cmd("Add")))
.on_disabled_hover_text(tr("Your account does not manage an EPS on the server. An administrator adds EPS nodes in Enterprise > Enterprise Project Structure.")).clicked()
            {
                picker.adding = Some((String::new(), String::new()));
            }
            cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
        });
        if let Some((id, name)) = added {
            let parent = picker.selected.as_ref().map(|p| p.node.clone());
            if let Target::Shared(origin) = &self.target {
                // On the server the node is added through the server's own Preview and Commit, in the namespace of the
                // chosen node (or the first one this account manages).
                let namespace = picker.selected.as_ref().and_then(|p| p.namespace.clone())
.or_else(|| choices.managed.first().cloned());
                let Some(namespace) = namespace else {
                    if let Some(p) = &mut self.picker { p.error = Some("Your account does not manage an EPS on the server.".into()); }
                    return (false, None, None);
                };
                let (origin, target) = (origin.clone(), self.target.clone());
                let (id, name) = (id.trim().to_owned(), name.trim().to_owned());
                self.request.placement = Some(Placement { namespace: Some(namespace.clone()), node: id.clone() });
                self.picker = None;
                self.start(ctx, crate::jobs::job!(move {
                    match crate::jobs::wait!(add_shared_node(&origin, &namespace, &id, &name, parent)) {
                        Ok(()) => crate::jobs::wait!(load_choices(&target)).map(Reply::Choices),
                        Err(error) => Err(error),
                    }
                }));
                return (false, None, None);
            }
            match self.add_eps_node(id.trim(), name.trim(), parent) {
                Ok(()) => {
                    self.request.placement = Some(Placement { namespace: None, node: id.trim().to_owned() });
                    self.picker = None;
                    let target = self.target.clone();
                    self.start(ctx, crate::jobs::job!(move { crate::jobs::wait!(load_choices(&target)).map(Reply::Choices) }));
                }
                Err(error) => { if let Some(p) = &mut self.picker { p.error = Some(error); } }
            }
            return (false, None, None);
        }
        if select {
            self.request.placement = self.picker.take().and_then(|p| p.selected);
        } else if cancel {
            self.picker = None;
        }
        (false, None, None)
    }

    /// A new EPS node in the local workspace's EPS, under `parent` (the workspace root when none).
    fn add_eps_node(&self, id: &str, name: &str, parent: Option<String>) -> Result<(), String> {
        let Target::Local(path) = &self.target else { return Err("Add EPS nodes on the server in Enterprise > Enterprise Project Structure.".into()) };
        let mut db = Workspace::open(path)?;
        let saved = db.eps_directory()?;
        if saved.nodes.contains_key(id) {
            return Err(format!("EPS ID {id} already exists."));
        }
        let change = sam_domain::eps::Change {
            expected_revision: saved.revision,
            nodes: std::collections::BTreeMap::from([(id.to_owned(), sam_domain::eps::Node { name: name.to_owned(), parent_source_id: parent })]),
            placements: Default::default(), remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None,
        };
        db.apply_eps(change).map(|_| ())
    }
}

fn project_action(step: usize, ready: bool, reviewed: bool) -> (&'static str, bool) {
    if step == PAGES.len() { ("Create Project", reviewed) } else { ("Finish", ready) }
}

#[test]
fn a_new_workspace_can_take_its_first_project_and_the_window_says_what_is_missing() {
    let dir = crate::test_dir::TestDir::new();
    let path = dir.join("first.db");
    drop(Workspace::create(&path).unwrap());
    let choices = load_choices(&Target::Local(path.clone())).unwrap();
    assert_eq!(choices.eps.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["Projects"]);
    assert_eq!(eps_label(&choices, Some(&choices.eps[0].placement)), "Projects");
    // Once only, and never beside an EPS somebody made.
    assert_eq!(load_choices(&Target::Local(path.clone())).unwrap().eps.len(), 1);
    let mut request = Request { id: String::new(), name: " ".into(), planned_start: "2027-01-04 08:00".into(), confirmed_start: String::new(), must_finish_by: None, placement: None, manager: None, rate_type: 1 };
    assert_eq!(listed(&missing(&request)), "an EPS, a Project ID and a Project Name");
    request.placement = Some(choices.eps[0].placement.clone());
    request.id = "FIRST".into();
    assert_eq!(listed(&missing(&request)), "a Project Name");
    request.name = "First project".into();
    assert!(missing(&request).is_empty());
    request.confirmed_start.clone_from(&request.planned_start);
    let state = sam_commands::new_project::state(&request).unwrap();
    let mut db = Workspace::open(&path).unwrap();
    let review = db.preview_new_project(&request, &state).unwrap();
    db.commit_new_project(&request, &state, &review.preview_sha256).unwrap();
    assert_eq!(db.eps_directory().unwrap().placements.get("FIRST").map(String::as_str), Some("Projects"));
}

#[test]
fn project_creation_has_one_primary_action_per_step() {
    assert_ne!(PAGES[1], "Project ID");
    assert_eq!(project_action(1, true, false), ("Finish", true));
    assert_eq!(project_action(PAGES.len(), true, false), ("Create Project", false));
    assert_eq!(project_action(PAGES.len(), true, true), ("Create Project", true));
}
