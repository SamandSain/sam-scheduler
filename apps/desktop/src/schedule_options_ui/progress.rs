//! When scheduling progressed activities use: Retained Logic, Progress Override, Actual Dates (the 25.12 release's radio buttons,
use super::{Ctx, radios};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    radios(
        ui,
        c,
        "progress_mode",
        "When scheduling progressed activities use",
        &mut s.progress_mode,
        &[
            ("retained_logic", "Retained Logic"),
            ("progress_override", "Progress Override"),
            ("actual_dates", "Actual Dates"),
        ],
);
}
