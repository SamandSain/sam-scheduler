//! Calculate float based on end date of: each project or all projects (planned owner: FP-1).
use super::{Ctx, radios};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    // The 25.12 release's radio buttons and words: "Calculate float based on finish
    // date of", Each project or Opened projects.
    radios(
        ui,
        c,
        "float_end_date",
        "Calculate float based on finish date of",
        &mut s.float_end_date,
        &[("each_project", "Each project"), ("all_projects", "Opened projects")],
);
}
