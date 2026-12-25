//! The one window: signed out, waiting for the browser, or connected.
use eframe::egui::{self, Color32};
use sam_lan_client::cloud_app::{self, Connecting, Places};
use sam_ui_kit::{kit, lang::{told, tr, trs}, layout::{SP_LG, SP_MD, SP_SM, SP_XS}, theme};
use std::{collections::BTreeMap, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, Sender, channel}}};

pub(crate) const WIDTH: f32 = 380.;
const SAM_PAGE: &str = "https://github.com/SamandSain/sam-scheduler/releases/latest";

pub(crate) enum Heard {
    Places(Result<Places, String>),
    /// How many projects somebody can open at a company, or why not.
    Count(String, Result<usize, String>),
    SignedOut(Result<(), String>),
}

enum State {
    SignedOut,
    /// The person finishes in the browser. Setting the flag ends the wait.
    Browser { cancelled: Arc<AtomicBool>, url: String },
    Connected(Places),
    SigningOut,
}

pub(crate) struct Window {
    state: State,
    counts: BTreeMap<String, Result<usize, String>>,
    error: Option<String>,
    height: f32,
    tell: Sender<Heard>,
    heard: Receiver<Heard>,
}

/// Work that waits for the network, away from the window.
fn away(ctx: &egui::Context, tell: &Sender<Heard>, work: impl FnOnce(&dyn Fn(Heard)) + Send + 'static) {
    let (ctx, tell) = (ctx.clone(), tell.clone());
    std::thread::spawn(move || work(&|heard| { let _ = tell.send(heard); ctx.request_repaint(); }));
}

/// The companies' projects are counted one server after the other.
fn count(places: &Places, say: &dyn Fn(Heard)) {
    for company in places.companies.iter().filter(|company| company.closed.is_none()) {
        say(Heard::Count(company.address.clone(), cloud_app::catalog(&company.address).map(|catalog| catalog.projects.len())));
    }
}

/// This computer's name, for the sign-in page and the list of devices on the person's account page.
fn computer() -> String {
    std::env::var("COMPUTERNAME").ok()
.or_else(|| std::process::Command::new(if cfg!(target_os = "macos") { "/usr/sbin/scutil" } else { "hostname" }).args(cfg!(target_os = "macos").then_some(["--get", "ComputerName"]).into_iter().flatten()).output().ok()
.and_then(|out| String::from_utf8(out.stdout).ok()))
.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()).unwrap_or_else(|| "this computer".into())
}

/// "4 projects, 1 shared with you" under a company's name.
fn under(count: Option<&Result<usize, String>>) -> String {
    match count {
        None => tr("Counting the projects…").to_owned(),
        Some(Ok(0)) => tr("No projects yet").to_owned(),
        Some(Ok(1)) => tr("1 project").to_owned(),
        Some(Ok(n)) => trs(format!("{n} projects")),
        Some(Err(why)) => told(why.as_str()).into_owned(),
    }
}

fn initials(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric()).filter_map(|word| word.chars().next()).take(2).flat_map(char::to_uppercase).collect()
}

impl Window {
    pub(crate) fn new(ctx: &egui::Context) -> Self {
        let mut window = Self::with(cloud_app::known().map_or(State::SignedOut, State::Connected));
        if matches!(window.state, State::Connected(_)) { window.refresh(ctx); }
        window
    }

    fn with(state: State) -> Self {
        let (tell, heard) = channel();
        Self { state, counts: BTreeMap::new(), error: None, height: 0., tell, heard }
    }

    #[cfg(test)]
    pub(crate) fn connected(places: Places, counts: impl IntoIterator<Item = (String, Result<usize, String>)>) -> Self {
        let mut window = Self::with(State::Connected(places));
        window.counts = counts.into_iter().collect();
        window
    }

    #[cfg(test)]
    pub(crate) fn signed_out() -> Self { Self::with(State::SignedOut) }

    #[cfg(test)]
    pub(crate) fn hear(&mut self, heard: Heard) { let _ = self.tell.send(heard); }

    fn refresh(&mut self, ctx: &egui::Context) {
        away(ctx, &self.tell, |say| {
            let places = cloud_app::places();
            let found = places.clone();
            say(Heard::Places(places));
            if let Ok(places) = found { count(&places, say); }
        });
    }

    fn sign_in(&mut self, ctx: &egui::Context) {
        self.error = None;
        match Connecting::begin(&computer()) {
            Ok(connecting) => {
                let (cancelled, url) = (Arc::new(AtomicBool::new(false)), connecting.url.clone());
                ctx.open_url(egui::OpenUrl::new_tab(&url));
                let flag = cancelled.clone();
                self.state = State::Browser { cancelled, url };
                away(ctx, &self.tell, move |say| {
                    let places = connecting.finish(&flag);
                    if flag.load(Ordering::Relaxed) { return; }
                    let found = places.clone();
                    say(Heard::Places(places));
                    if let Ok(places) = found { count(&places, say); }
                });
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn listen(&mut self, ctx: &egui::Context) {
        while let Ok(heard) = self.heard.try_recv() {
            match heard {
                Heard::Places(Ok(places)) => {
                    let came = matches!(self.state, State::Browser { .. });
                    (self.state, self.error) = (State::Connected(places), None);
                    // The person is in the browser: this window says that it worked.
                    if came { ctx.send_viewport_cmd(egui::ViewportCommand::Focus); }
                }
                Heard::Places(Err(error)) => {
                    // Without a connection the last known places stay; a sign-in that has ended does not.
                    if !matches!(self.state, State::Connected(_)) || error == cloud_app::SIGNED_OUT { self.state = State::SignedOut; }
                    self.error = Some(error);
                }
                Heard::Count(address, count) => { self.counts.insert(address, count); }
                Heard::SignedOut(result) => { (self.state, self.error) = (State::SignedOut, result.err()); self.counts.clear(); }
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.listen(&ctx);
        ui.spacing_mut().item_spacing.y = SP_MD;
        let mut sign_in = false;
        let mut sign_out = false;
        let mut back = false;
        match &self.state {
            State::SignedOut => {
                ui.label(tr("Open your company's projects in SAM Scheduler."));
                sign_in = wide(ui, theme::main_button("Sign In", true));
                quiet(ui, tr("Your browser opens. Sign in there as you do on the cloud site."));
            }
            State::Browser { url, .. } => {
                ui.horizontal(|ui| { ui.spinner(); ui.label(tr("Finish signing in in your browser.")); });
                back = wide(ui, kit::cmd("Cancel"));
                if ui.link(tr("The browser did not open? Copy the address")).clicked() { ctx.copy_text(url.clone()); }
            }
            State::Connected(places) => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SP_SM;
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(10., 10.), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 5., theme::GREEN_TEXT);
                    ui.label(egui::RichText::new(tr("Connected")).color(theme::GREEN_TEXT).font(theme::semibold(theme::BODY)));
                });
                person(ui, places);
                for company in &places.companies {
                    two_lines(ui, &company.name, &company.closed.as_ref().map_or_else(|| under(self.counts.get(&company.address)), |why| told(why.as_str()).into_owned()));
                }
                match places.shared.len() {
                    0 if places.companies.is_empty() => { quiet(ui, tr("You are not on a company's team yet, and nobody has shared a project with you.")); }
                    0 => {}
                    1 => two_lines(ui, tr("Shared with me"), tr("1 project")),
                    n => two_lines(ui, tr("Shared with me"), &trs(format!("{n} projects"))),
                }
                if wide(ui, theme::main_button("Open SAM Scheduler", true)) {
                    self.error = cloud_app::open_program().err();
                    if self.error.is_some() { ctx.open_url(egui::OpenUrl::new_tab(SAM_PAGE)); }
                }
                quiet(ui, tr("Your company is in File > Open Project there, beside the projects of this computer."));
                sign_out = wide(ui, kit::cmd("Sign Out"));
            }
            State::SigningOut => { ui.horizontal(|ui| { ui.spinner(); ui.label(tr("Signing out…")); }); }
        }
        if let Some(error) = &self.error { ui.add(egui::Label::new(egui::RichText::new(told(error.as_str())).color(theme::CRITICAL)).wrap()); }
        if sign_in { self.sign_in(&ctx); }
        if back && let State::Browser { cancelled, .. } = &self.state { cancelled.store(true, Ordering::Relaxed); self.state = State::SignedOut; }
        if sign_out {
            self.state = State::SigningOut;
            away(&ctx, &self.tell, |say| say(Heard::SignedOut(cloud_app::sign_out())));
        }
    }
}

fn wide(ui: &mut egui::Ui, button: egui::Button<'static>) -> bool { ui.add_sized([ui.available_width(), 32.], button).clicked() }

fn quiet(ui: &mut egui::Ui, text: &str) { ui.add(egui::Label::new(egui::RichText::new(text).size(theme::SMALL).color(theme::SECONDARY)).wrap()); }

fn two_lines(ui: &mut egui::Ui, title: &str, text: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.;
        ui.add(egui::Label::new(title).truncate());
        quiet(ui, text);
    });
}

fn person(ui: &mut egui::Ui, places: &Places) {
    let name = if places.person.name.trim().is_empty() { &places.person.email } else { &places.person.name };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SP_MD;
        let (circle, _) = ui.allocate_exact_size(egui::vec2(32., 32.), egui::Sense::hover());
        ui.painter().circle_filled(circle.center(), 16., theme::BLUE);
        ui.painter().text(circle.center(), egui::Align2::CENTER_CENTER, initials(name), theme::semibold(theme::BODY), Color32::WHITE);
        two_lines(ui, name, &places.person.email);
    });
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let shown = egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::CANVAS).inner_margin(SP_LG)).show(ui, |ui| {
            ui.vertical(|ui| self.show(ui)).response.rect.height()
        });
        // The window is as tall as what it says.
        let height = (shown.inner + 2. * SP_LG + SP_XS).ceil();
        if (height - self.height).abs() > 1. {
            self.height = height;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(WIDTH, height)));
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) { if let State::Browser { cancelled, .. } = &self.state { cancelled.store(true, Ordering::Relaxed); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    use sam_lan_client::cloud_app::{Company, Person, Shared};

    fn keep(h: &mut Harness<'_, Window>, name: &str) {
        let Some(out) = std::env::var_os("SAM_CLOUD_OUT").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        h.render().expect("Offscreen GPU render").save(out.join(format!("{name}.png"))).unwrap();
    }

    fn open(window: Window) -> Harness<'static, Window> {
        let mut h = Harness::builder().with_size([WIDTH, 430.]).with_theme(egui::Theme::Light).build_eframe(|cc| { cc.egui_ctx.set_theme(egui::Theme::Light); theme::install(&cc.egui_ctx); window });
        h.run_steps(4);
        h
    }

    #[test]
    fn signed_out_says_what_it_is_for() {
        let mut h = open(Window::signed_out());
        assert!(h.query_by_label("Sign In").is_some() && h.query_by_label("Open your company's projects in SAM Scheduler.").is_some());
        keep(&mut h, "1-signed-out");
        h.state_mut().hear(Heard::Places(Err("Sam&Sain Cloud could not be reached. Check your connection and try again.".into())));
        h.run_steps(4);
        assert!(h.query_by_label_contains("could not be reached").is_some() && h.query_by_label("Sign In").is_some());
    }

    #[test]
    fn connected_names_the_person_the_companies_and_what_is_shared() {
        let company = |slug: &str, name: &str, closed: Option<&str>| Company { slug: slug.into(), name: name.into(), address: format!("https://{slug}.cloud.samandsain.com"), closed: closed.map(Into::into) };
        let places = Places {
            person: Person { name: "Dana Reid".into(), email: "dana@maplegrove.example".into() },
            companies: vec![company("maple", "Maple Grove Builders", None), company("pier", "Pier Works", Some("The server is paused. The owner can start it again on the Billing page."))],
            shared: vec![Shared { company: "Quay".into(), project: "North Pier".into(), role: "commenter".into(), shared_by: "Omar".into(), address: "https://quay.cloud.samandsain.com/#project=NP".into() }],
        };
        let mut h = open(Window::connected(places, [("https://maple.cloud.samandsain.com".to_owned(), Ok(4))]));
        for text in ["Connected", "Dana Reid", "Maple Grove Builders", "4 projects", "Pier Works", "Shared with me", "1 project", "Open SAM Scheduler", "Sign Out"] { assert!(h.query_by_label(text).is_some(), "{text}"); }
        assert!(h.query_by_label_contains("The server is paused").is_some());
        keep(&mut h, "2-connected");
        // Without the internet the last known places stay; a sign-in that has ended leaves nothing of them.
        h.state_mut().hear(Heard::Places(Err("Sam&Sain Cloud could not be reached. Check your connection and try again.".into())));
        h.run_steps(4);
        assert!(h.query_by_label("Maple Grove Builders").is_some());
        h.state_mut().hear(Heard::Places(Err(cloud_app::SIGNED_OUT.into())));
        h.run_steps(4);
        assert!(h.query_by_label("Maple Grove Builders").is_none() && h.query_by_label("Sign In").is_some());
        keep(&mut h, "3-ended");
    }
}
