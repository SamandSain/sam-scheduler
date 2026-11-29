//! Schedule automatically when a change affects dates (planned owner: AUTO-1).
use super::{Ctx, flag};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    flag(ui, c.converted, "automatic_scheduling", &mut s.automatic_scheduling,
        "Schedule automatically when a change affects dates");
}
