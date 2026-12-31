//! Help > About: The standard About window has three tabs, About, System and Contact, each a read-only memo, with
//! Copy (the System text to the clipboard) and Close. SAM names itself, its version and licence on About, its system
//! facts on System and how to reach its makers on Contact (r8 look; the words are CONTACT_TEXT, in one place).
use crate::lang::{told, tr, trs};
use eframe::egui;

const PRODUCT: &str = "SAM Scheduler";
/// The product version: the workspace version in Cargo.toml, the one number the installers (build-msi.ps1 -Version) are stamped with.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The product mark at 64 px (the same pixels as the window icon).
const MARK: &[u8] = include_bytes!("../../../packaging/windows/sam-scheduler-64.rgba");

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    }
}

fn arch_name() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "64-bit Intel or AMD",
        "aarch64" => "64-bit ARM",
        other => other,
    }
}

fn mark_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("about-mark-texture");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) { return t; }
    let image = egui::ColorImage::from_rgba_unmultiplied([64, 64], MARK);
    let t = ctx.load_texture("sam-mark", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// in one place). Plain selectable text: nothing opens a browser or a mail program.
pub(crate) const CONTACT_TEXT: &str = "Contact us
For help with SAM Scheduler, questions about your licence, or to report a problem, get in touch:
Company: Sam&Sain
Website: samandsain.com
Email: hello@samandsain.com
When you report a problem, please include the version number shown on the About tab and, if you can, the schedule you were working on when it happened.";

/// The tabs, in the standard order.
const TABS: [&str; 3] = ["About", "System", "Contact"];

fn system_text(workspace: &str) -> String {
    // The browser try-out has no workspace to name.
    if crate::app::in_tryout() {
        return format!("SAM Scheduler {VERSION}\nBrowser try-out");
    }
    // In the browser the system is the web browser, and there is no workspace folder to name.
    if crate::menus::browser() {
        return format!("SAM Scheduler {VERSION}\nOperating system: Web browser");
    }
    format!(
        "SAM Scheduler {VERSION}\nOperating system: {} {}\nWorkspace: {}",
        os_name(), arch_name(), workspace
)
}

/// Draws the About dialog's body; returns (close, copied).
pub(crate) fn show(ui: &mut egui::Ui, workspace: &str) -> (bool, bool) {
    crate::kit::set_width(ui, 460.);
    let tab_id = egui::Id::new("about-tab");
    let mut tab = ui.data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0).min(TABS.len() - 1);
    crate::kit::row(ui, |ui| {
        for (i, caption) in TABS.iter().enumerate() {
            if crate::theme::tab(ui, tab == i, caption).clicked() { tab = i; }
        }
    });
    ui.data_mut(|d| d.insert_temp(tab_id, tab));
    let system = tab == 1;
    crate::kit::tab_body(ui, |ui| if tab == 0 {
        let mark = mark_texture(ui.ctx());
        ui.add_space(crate::layout::SP_SM);
        crate::kit::row(ui, |ui| {
            ui.add_space(crate::layout::SP_SM);
            ui.add(egui::Image::new(&mark).fit_to_exact_size(egui::vec2(72., 72.)));
            ui.add_space(crate::layout::SP_SM);
            ui.vertical(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(told(PRODUCT)).font(crate::theme::semibold(crate::theme::TITLE)).color(crate::theme::INK)));
                ui.label(trs(format!("Version {VERSION}")));
                // A company's own version (crates/own) says whose it is.
                if !sam_own::OWN.company.is_empty() { ui.label(trs(format!("Made for {}", sam_own::OWN.company))); }
                ui.add_space(crate::layout::SP_XS);
                ui.label(tr("Plan, schedule and track projects."));
                ui.label(tr("Licence: GPL-3.0-only"));
                ui.label(tr("Sam&Sain"));
            });
        });
        ui.add_space(crate::layout::SP_MD);
    } else {
        let mut text = if system { system_text(workspace) } else { CONTACT_TEXT.to_owned() };
        let rows = if system { if crate::menus::browser() { 3 } else { 5 } } else { 8 };
        ui.add(egui::TextEdit::multiline(&mut text).desired_rows(rows).desired_width(f32::INFINITY).interactive(true))
.accessible_name(if system { tr("System information") } else { tr("Contact") });
    });
    let mut close = false;
    let mut copied = false;
    crate::kit::row(ui, |ui| {
        if system && crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Copy"), crate::kit::cmd("Copy")).clicked() {
            ui.ctx().copy_text(system_text(workspace));
            copied = true;
        }
        if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() || crate::dialogs::enter_pressed(ui) { close = true; }
    });
    (close, copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_tab_follows_about_and_system_and_names_the_makers_without_a_phone() {
        assert_eq!(TABS, ["About", "System", "Contact"], "The standard three tabs, in its order");
        for line in ["Contact us", "Company: Sam&Sain", "Website: samandsain.com", "Email: hello@samandsain.com", "version number shown on the About tab"] {
            assert!(CONTACT_TEXT.contains(line), "{line}");
        }
        assert!(!CONTACT_TEXT.to_lowercase().contains("phone"), "no phone line");
    }
}
