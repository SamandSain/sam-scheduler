//! Compute Total Float as: Start Float, Finish Float or the smaller of the two.
use super::{Ctx, combo};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

/// The 25.12 release's words.
pub(crate) const CHOICES: [(&str, &str); 3] = [
    ("start_float", "Start Float = Late Start - Early Start"),
    ("finish_float", "Finish Float = Late Finish - Early Finish"),
    ("smallest_of_start_and_finish", "Smallest of Start Float and Finish Float"),
];

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    ui.separator();
    combo(ui, c, "total_float_method", "Compute Total Float as", &mut s.total_float_method, &CHOICES);
}
