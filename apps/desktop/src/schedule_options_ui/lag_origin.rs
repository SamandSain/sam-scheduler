//! B02) SAM's own engine honours both lag origins, so a native project saves either choice too; a
//! project moved to the rules still offers only what its admission table names.
use super::{Ctx, radios};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    // The 25.12 release's radio buttons, Early Start first.
    radios(
        ui,
        c,
        "start_to_start_lag_from",
        "Calculate start-to-start lag from",
        &mut s.start_to_start_lag_from,
        &[
            ("early_start", "Early Start"),
            ("actual_start", "Actual Start"),
        ],
);
}
