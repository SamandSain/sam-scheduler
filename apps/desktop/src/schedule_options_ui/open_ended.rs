//! Make open-ended activities critical (planned owner: THRESHOLDS).
use super::{Ctx, check, flag};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    if c.editable {
        flag(ui, c.converted, "make_open_ended_critical", &mut s.make_open_ended_critical, "Make open-ended activities critical");
    } else {
        check(ui, s.make_open_ended_critical, "Make open-ended activities critical");
    }
}
