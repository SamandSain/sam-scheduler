//! The Welcome window: opened once when SAM starts with no project open, unless Edit > User
//! Preferences > Application turns it off. It reuses the existing New Project, Open Project and Open Shared Project
//! dialogs and writes nothing itself. From help (Welcome dialog box), to be confirmed by the
//! interface inventory. SAM's own labels.
//!
//! The project opened last comes first, by its name: one of this workspace, or one on a server (recent_projects.rs keeps both
//! between sessions).
use crate::lang::{tr, trs};
use eframe::egui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Last,
    New,
    Open,
    OpenShared,
    Close,
}

/// SAM Cloud's page. Whoever has SAM for free meets the cloud here. SAM itself
/// asks nothing of it: the person's browser opens the page, and only when the button is pressed.
pub(crate) const CLOUD_URL: &str = "https://cloud.samandsain.com/";

/// Not on a computer that SAM Cloud has connected already: its projects are then in Open Project. Looked up once for the window.
pub(crate) fn offers_the_cloud(ui: &egui::Ui) -> bool {
    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    let connected = || sam_lan_client::cloud_app::known().is_some();
    #[cfg(any(test, target_arch = "wasm32"))]
    let connected = || cfg!(target_arch = "wasm32");
    !ui.data_mut(|data| *data.get_temp_mut_or_insert_with(egui::Id::new("welcome-cloud"), connected))
}

/// What SAM Cloud is, in one sentence, and the button to its page: here and in Open Shared Project (open_shared_ui.rs).
pub(crate) fn cloud_offer(ui: &mut egui::Ui, size: egui::Vec2) {
    ui.allocate_ui_with_layout(egui::vec2(size.x, 0.), egui::Layout::top_down(egui::Align::Min), |ui| {
        crate::kit::set_width(ui, size.x);
        ui.label(tr("Your schedules on any computer, backed up every night, alone or with your team."));
    });
    ui.add_space(crate::layout::SP_XS);
    let caption = egui::RichText::new(tr("Get SAM Cloud")).font(crate::theme::semibold(crate::theme::BODY)).color(crate::theme::CANVAS);
    if ui.add_sized(size, egui::Button::new(caption).fill(crate::theme::BLUE)).on_hover_text(CLOUD_URL).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(CLOUD_URL));
    }
}

/// Whether the Welcome window opens at startup: no project open, no other window, and the preference on. A
/// preference that cannot be read counts as the default (on).
pub(crate) fn wanted(project_open: bool, other_window: bool, preference: Option<bool>) -> bool {
    !project_open && !other_window && preference.unwrap_or(true)
}

pub(crate) fn show(ui: &mut egui::Ui, has_projects: bool, last: Option<&str>) -> Option<Choice> {
    crate::theme::heading(ui, "Welcome to SAM Scheduler");
    crate::kit::rule(ui);
    let mut choice = None;
    // The ways in are one width, stacked; Close and Help stand in the dialog's button column (r13-uiwalk: the choices
    // were three different widths and Help stood alone far to the right).
    let size = egui::vec2(280., 30.);
    ui.add_space(crate::layout::SP_XS);
    if let Some(name) = last {
        let icon = crate::icons::atom(crate::kit::icon_for("Open an existing project…").unwrap_or(crate::icons::IconId::LayoutOpen), 16.);
        if ui.add_sized(size, egui::Button::new((icon, trs(format!("Open {name}")))).truncate()).on_hover_text(name).clicked() { choice = Some(Choice::Last); }
    }
    if ui.add_sized(size, crate::kit::cmd("Create a new project…")).clicked() {
        choice = Some(Choice::New);
    }
    let open = ui.add_enabled_ui(has_projects, |ui| ui.add_sized(size, crate::kit::cmd("Open an existing project…"))).inner;
    if open.on_disabled_hover_text(tr("This workspace has no saved projects yet. Create one first.")).clicked() {
        choice = Some(Choice::Open);
    }
    // Shared-server windows are hidden in the first release (menus::SHARED_SERVER_UI).
    if crate::menus::shown(crate::menus::Cmd::OpenShared) && ui.add_sized(size, crate::kit::cmd("Open a shared project…")).clicked() {
        choice = Some(Choice::OpenShared);
    }
    if offers_the_cloud(ui) {
        ui.add_space(crate::layout::SP_SM);
        crate::kit::rule(ui);
        cloud_offer(ui, size);
    }
    ui.add_space(crate::layout::SP_XS);
    ui.small(tr("Turn this window off in Edit > User Preferences > Application."));
    if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
        choice = Some(Choice::Close);
    }
    choice
}

impl crate::app::App {
    /// The browser's start (SAM in the browser, stage 4): straight to the sign-in to the page's own SAM server, the
    /// server fixed to the page's address; after the sign-in the same flow as File > Open Shared Project lists the
    /// projects this account can open. No Welcome window and no local choices. Called once by the browser's entry point.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn open_browser_start(&mut self, ctx: &eframe::egui::Context) {
        let Some(origin) = crate::browser_storage::page_origin() else {
            self.report(Err("SAM could not find the address of the server this page came from. Reload the page.".into()));
            return;
        };
        // A reload of this tab: the session it kept is put back, and the project that was open is opened again, or the one
        // the page's address points at.
        let fresh = crate::browser_storage::back_from_sign_in_pending().is_none();
        let kept = crate::browser_storage::kept_session().filter(|kept| fresh && kept.origin == origin);
        if let Some(kept) = &kept {
            sam_lan_client::Client::restore_session(&kept.origin, &kept.token);
            crate::sign_in_ui::remember(&kept.origin, &kept.account);
        }
        if fresh && let Some(target) = crate::browser_storage::address_target() {
            if let Err(error) = self.open_target(origin, target, ctx) { self.report(Err(error)); }
            return;
        }
        if let Some(kept) = kept {
            match kept.project.filter(|id| !id.is_empty()) {
                Some(id) => {
                    if let Err(error) = self.perform(crate::app::Action::OpenShared { origin: kept.origin.clone(), id }, ctx) {
                        self.report(Err(error));
                        self.open_dialog(crate::dialogs::Dialog::OpenShared { origin: kept.origin, id: String::new(), together: false, picker: Default::default() });
                    }
                }
                None => self.open_dialog(crate::dialogs::Dialog::OpenShared { origin: kept.origin, id: String::new(), together: false, picker: Default::default() }),
            }
            return;
        }
        let mut window = crate::sign_in_ui::SignIn::new(origin);
        // Back from the cloud site: finish that sign-in instead of asking again.
        if let Some((fragment, kept, target)) = crate::browser_storage::back_from_sign_in() {
            window.target = target;
            window.finish_in_browser(ctx, fragment, kept);
        } else { window.by_itself = true; }
        self.open_dialog(crate::dialogs::Dialog::SignIn(Box::new(window)));
    }

    /// Called once by the real launch (renderer.rs), never by the headless harness, so scripted checks start as before.
    /// The preference is the standalone workspace's; a shared account's preference is read only once connected.
    pub(crate) fn open_welcome_at_startup(&mut self) {
        let preference = self.store.as_ref()
.and_then(|store| store.user_preferences().ok())
.map(|saved| saved.settings.application.show_welcome);
        if wanted(self.session.is_some(), self.dialog.is_some(), preference) {
            self.open_dialog(crate::dialogs::Dialog::Welcome);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wanted;

    #[test]
    fn opens_only_at_an_empty_start_with_the_preference_on() {
        assert!(wanted(false, false, Some(true)));
        assert!(wanted(false, false, None), "an unreadable preference counts as the default");
        assert!(!wanted(false, false, Some(false)));
        assert!(!wanted(true, false, Some(true)), "a project is already open");
        assert!(!wanted(false, true, Some(true)), "another window is open");
    }
}
