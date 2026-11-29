//! Ignore relationships to and from other projects.
use super::{Ctx, flag};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    flag(ui, c.converted, "ignore_external_relationships", &mut s.ignore_external_relationships,
        "Ignore relationships to and from other projects");
}
