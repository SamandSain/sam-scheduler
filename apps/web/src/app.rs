//! The browser window: connecting, sign-in, the list of projects, one open project, and the notices between them.
use crate::{
    api::{Api, Fail, FailKind, NamedLayout, Opened, ProjectChoice},
    inbox::Inbox,
    viewer::{self, Viewer},
};
use eframe::egui::{self, Color32, RichText};
use sam_ui_kit::{gantt, kit, layout, rate_display, theme};

/// What a finished background job brings back.
enum Msg {
    Connected(Result<Api, Fail>),
    /// The first look at the server: a sign-in that is still good goes straight to the projects.
    Resumed(Result<Vec<ProjectChoice>, Fail>),
    SignedIn(Result<Vec<ProjectChoice>, Fail>),
    Projects(Result<Vec<ProjectChoice>, Fail>),
    Opened { id: String, result: Result<(Opened, Vec<NamedLayout>, Option<sam_domain::user_preferences::Settings>), Fail> },
}

enum Screen {
    /// Finding the server.
    Connecting,
    SignIn(SignIn),
    Projects(Vec<ProjectChoice>),
    Viewer(Box<Viewer>),
}

#[derive(Default)]
struct SignIn {
    account: String,
    password: String,
}

/// A line the person must see, with how serious it is.
struct Notice {
    text: String,
    problem: bool,
}

pub struct WebApp {
    api: Option<Api>,
    screen: Screen,
    inbox: Inbox<Msg>,
    notice: Option<Notice>,
    /// What the window is waiting for, in words ("Signing in…"), while a server call runs.
    busy: Option<&'static str>,
    /// Set by the bar's Sign out button during a frame.
    sign_out_requested: bool,
}

impl WebApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let app = Self { api: None, screen: Screen::Connecting, inbox: Inbox::new(), notice: None, busy: Some("Connecting to your SAM server…"), sign_out_requested: false };
        let origin = web_sys::window().and_then(|window| window.location().origin().ok()).unwrap_or_default();
        app.inbox.run(&cc.egui_ctx, async move { Msg::Connected(Api::connect(&origin).await) });
        app
    }

    fn problem(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice { text: text.into(), problem: true });
    }

    /// A failed call: an ended sign-in goes back to the sign-in, anything else is said and the person stays where they are.
    fn failed(&mut self, fail: Fail) {
        self.busy = None;
        if fail.kind == FailKind::SessionEnded {
            self.screen = Screen::SignIn(SignIn::default());
        }
        self.problem(fail.text);
    }

    fn pump(&mut self, ctx: &egui::Context) {
        while let Some(message) = self.inbox.take() {
            match message {
                Msg::Connected(Ok(api)) => {
                    let ask = api.clone();
                    self.api = Some(api);
                    self.busy = Some("Looking for your sign-in…");
                    self.inbox.run(ctx, async move { Msg::Resumed(ask.projects().await) });
                }
                Msg::Connected(Err(fail)) => {
                    self.busy = None;
                    self.screen = Screen::Connecting;
                    self.problem(fail.text);
                }
                Msg::Resumed(Ok(projects)) | Msg::SignedIn(Ok(projects)) | Msg::Projects(Ok(projects)) => {
                    self.busy = None;
                    self.screen = Screen::Projects(projects);
                }
                Msg::Resumed(Err(_)) => {
                    // No sign-in yet (or an old one): the sign-in is the next screen, and says nothing about it.
                    self.busy = None;
                    self.screen = Screen::SignIn(SignIn::default());
                }
                Msg::SignedIn(Err(fail)) | Msg::Projects(Err(fail)) => self.failed(fail),
                Msg::Opened { id, result: Ok((opened, server_layouts, preferences)) } => {
                    self.busy = None;
                    if let Some(settings) = preferences {
                        rate_display::set_display(&settings, &sam_domain::admin_preferences::Settings::default().time_periods);
                    }
                    let role = match opened.role {
                        Some(sam_lan_client::Role::Editor) => "Editor · opened read-only here",
                        Some(sam_lan_client::Role::Viewer) => "Read-only",
                        None => "Role unavailable · Read-only",
                    };
                    match Viewer::open(&id, opened, server_layouts, role.to_owned()) {
                        Ok(viewer) => {
                            self.notice = None;
                            self.screen = Screen::Viewer(Box::new(viewer));
                        }
                        Err(text) => self.problem(text),
                    }
                }
                Msg::Opened { result: Err(fail), .. } => self.failed(fail),
            }
        }
    }

    fn open(&mut self, ctx: &egui::Context, id: String) {
        let Some(api) = self.api.clone() else { return };
        self.busy = Some("Opening the project…");
        self.inbox.run(ctx, async move {
            let result = async {
                let opened = api.open_project(&id).await?;
                let layouts = api.layouts(&id).await;
                let preferences = api.preferences().await;
                Ok::<_, Fail>((opened, layouts, preferences))
            }
.await;
            Msg::Opened { id, result }
        });
    }

    fn list(&mut self, ctx: &egui::Context) {
        let Some(api) = self.api.clone() else { return };
        self.busy = Some("Reading the list of projects…");
        self.inbox.run(ctx, async move { Msg::Projects(api.projects().await) });
    }

    fn sign_out(&mut self, ctx: &egui::Context) {
        if let Some(api) = self.api.clone() {
            self.inbox.run(ctx, async move {
                api.sign_out().await;
                Msg::Resumed(Err(Fail { kind: FailKind::SessionEnded, text: String::new() }))
            });
        }
        self.screen = Screen::SignIn(SignIn::default());
        self.notice = None;
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("sam-web-bar")
.frame(egui::Frame::NONE.fill(theme::BLUE).inner_margin(egui::Margin::symmetric(8, 5)))
.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SAM Scheduler").font(theme::semibold(theme::HEADING)).color(Color32::WHITE));
                    if let Some(wait) = self.busy {
                        ui.add_space(12.);
                        ui.label(RichText::new(wait).color(Color32::WHITE));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if matches!(self.screen, Screen::Projects(_) | Screen::Viewer(_)) && ui.add(kit::cmd("Sign out")).clicked() {
                            self.sign_out_requested = true;
                        }
                    });
                });
            });
    }
}

impl eframe::App for WebApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::sync_scale(&ctx);
        gantt::set_read_only(&ctx, true);
        self.pump(&ctx);
        self.top_bar(ui);
        if std::mem::take(&mut self.sign_out_requested) {
            self.sign_out(&ctx);
        }
        let mut dismiss = false;
        if let Some(notice) = &self.notice {
            egui::Panel::top("sam-web-notice")
.frame(egui::Frame::NONE.fill(theme::PANEL).inner_margin(egui::Margin::symmetric(8, 4)))
.show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(if notice.problem { theme::CRITICAL } else { theme::INK }, &notice.text);
                        if ui.add(kit::cmd("Dismiss")).clicked() {
                            dismiss = true;
                        }
                    });
                });
        }
        if dismiss {
            self.notice = None;
        }
        let mut open = None;
        let mut refresh_list = false;
        let mut sign_in = None;
        let mut viewer_action = None;
        egui::CentralPanel::default().show(ui, |ui| match &mut self.screen {
            Screen::Connecting => {
                ui.add_space(24.);
                ui.label(if self.busy.is_some() { "Connecting to your SAM server…" } else { "SAM could not reach its server. Reload the page to try again." });
            }
            Screen::SignIn(form) => sign_in = sign_in_form(ui, form, self.busy.is_some()),
            Screen::Projects(projects) => match projects_list(ui, projects) {
                ListAction::Open(id) => open = Some(id),
                ListAction::Refresh => refresh_list = true,
                ListAction::None => {}
            },
            Screen::Viewer(viewer) => viewer_action = viewer.show(ui),
        });
        if let Some((account, password)) = sign_in {
            if let Some(api) = self.api.clone() {
                self.busy = Some("Signing in…");
                self.notice = None;
                self.inbox.run(&ctx, async move {
                    let result = async {
                        api.sign_in(&account, &password).await?;
                        api.projects().await
                    }
.await;
                    Msg::SignedIn(result)
                });
            }
        }
        if let Some(id) = open {
            self.open(&ctx, id);
        }
        if refresh_list {
            self.list(&ctx);
        }
        match viewer_action {
            Some(viewer::Action::Close) => self.list(&ctx),
            Some(viewer::Action::Reload) => {
                if let Screen::Viewer(viewer) = &self.screen {
                    let id = viewer.id.clone();
                    self.open(&ctx, id);
                }
            }
            None => {}
        }
    }
}

/// The sign-in form; returns the account and password when the person submits them.
fn sign_in_form(ui: &mut egui::Ui, form: &mut SignIn, waiting: bool) -> Option<(String, String)> {
    let mut submit = false;
    ui.add_space(32.);
    ui.vertical_centered(|ui| {
        ui.set_max_width(360.);
        theme::heading(ui, "Sign in");
        ui.add_space(8.);
        layout::form_grid("sam-web-sign-in").show(ui, |ui| {
            let name = ui.label("Account name");
            ui.add(egui::TextEdit::singleline(&mut form.account).desired_width(220.)).labelled_by(name.id);
            ui.end_row();
            let word = ui.label("Password");
            let password = ui
.add(egui::TextEdit::singleline(&mut form.password).password(true).desired_width(220.))
.labelled_by(word.id);
            if password.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit = true;
            }
            ui.end_row();
        });
        ui.add_space(8.);
        let ready = !waiting && !form.account.trim().is_empty() && !form.password.is_empty();
        if ui.add_enabled(ready, theme::main_button("Sign in", ready)).clicked() {
            submit = true;
        }
    });
    (submit && !waiting && !form.account.trim().is_empty() && !form.password.is_empty())
.then(|| (form.account.trim().to_owned(), std::mem::take(&mut form.password)))
}

enum ListAction {
    None,
    Open(String),
    Refresh,
}

fn projects_list(ui: &mut egui::Ui, projects: &[ProjectChoice]) -> ListAction {
    let mut action = ListAction::None;
    ui.horizontal(|ui| {
        theme::heading(ui, "Projects");
        if ui.add(kit::cmd("Refresh")).clicked() {
            action = ListAction::Refresh;
        }
    });
    if projects.is_empty() {
        ui.label("No projects are shared with this account yet.");
        return action;
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        layout::table_grid("sam-web-projects").show(ui, |ui| {
            theme::strong(ui, "ID");
            theme::strong(ui, "Name");
            ui.label("");
            ui.end_row();
            for project in projects {
                ui.label(&project.id);
                ui.label(&project.name);
                if ui.add(kit::cmd("Open")).on_hover_text("Open this project to read it.").clicked() {
                    action = ListAction::Open(project.id.clone());
                }
                ui.end_row();
            }
        });
    });
    action
}
