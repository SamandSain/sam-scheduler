//! Level resources during scheduling (planned owner: LEV-1, LEV-2, LEV-3).
use super::{Ctx, flag};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    flag(ui, c.converted, "level_during_scheduling", &mut s.level_during_scheduling,
        "Level resources during scheduling");
    // What it does is in Help.
}
