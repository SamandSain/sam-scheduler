//! SAM Cloud: a small program of its own that connects SAM Scheduler on this computer to a company's projects on Sam&Sain Cloud
//!. The person signs in once, in their browser. SAM then
//! shows the company beside the projects of this computer in Open Project. The work is in `sam_lan_client::cloud_app`, which SAM
//! uses as well; here is only the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod window;

use eframe::egui;
use sam_ui_kit::{lang, theme};
use std::sync::Arc;

fn main() -> eframe::Result {
    if let Some(locale) = sys_locale::get_locale() { lang::speak(lang::for_locale(&locale).code); }
    let icon = egui::IconData { rgba: include_bytes!("../../../packaging/windows/sam-scheduler-64.rgba").to_vec(), width: 64, height: 64 };
    let start = |renderer| {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([window::WIDTH, 300.]).with_resizable(false).with_maximize_button(false).with_icon(Arc::new(icon.clone())),
            renderer,
            run_and_return: true,
..Default::default()
        };
        eframe::run_native("SAM Cloud", options, Box::new(|cc| { cc.egui_ctx.set_theme(egui::Theme::Light); theme::install(&cc.egui_ctx); Ok(Box::new(window::Window::new(&cc.egui_ctx))) }))
    };
    // A computer without usable OpenGL draws with wgpu, as SAM Scheduler does.
    match start(eframe::Renderer::Glow) {
        Err(eframe::Error::Glutin(_) | eframe::Error::NoGlutinConfigs(..) | eframe::Error::OpenGL(_)) => start(eframe::Renderer::Wgpu),
        result => result,
    }
}
