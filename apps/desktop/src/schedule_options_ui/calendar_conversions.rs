//! Use assigned calendar conversion factors, Advanced tab.
use super::{Ctx, flag};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    flag(ui, c.converted, "admin_use_assigned_calendar_conversions", &mut s.admin_use_assigned_calendar_conversions,
        "Use assigned calendar conversion factors");
}
