//! Use forecast start during scheduling, Advanced tab (planned owner: DATADATE).
use super::check;
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &ScheduleSettings) {
    check(
        ui,
        s.forecast_start_during_scheduling,
        "Use forecast start during scheduling",
);
}
