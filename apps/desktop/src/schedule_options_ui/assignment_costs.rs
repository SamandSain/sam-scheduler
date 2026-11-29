//! Recalculate assignment costs after scheduling (planned owner: COSTRECALC).
use super::{Ctx, flag};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    flag(ui, c.converted, "recalculate_assignment_costs", &mut s.recalculate_assignment_costs,
        // The standard help is read two ways ("after scheduling" here, "after leveling" in Level Resources); kept until
        "Recalculate assignment costs after scheduling");
}
