//! Calculate multiple float paths, Advanced tab (FP-2: SCHEDULE-017/018 part 2).
//!
//! The checkbox is the stored option. Under it, a project on the rules chooses the method (Free
//! Float or Total Float), whether to limit the number of paths, how many, and the ending activity
//! (blank is automatic). The choices are kept while the option is off, as the engine keeps them.
use crate::lang::{told, tr};
use super::{Ctx, check, flag};
use eframe::egui;
use sam_domain::schedule::{FLOAT_PATH_FREE_FLOAT, FLOAT_PATH_TOTAL_FLOAT, FloatPathSettings, ScheduleSettings};

/// The settings a project gets when the option is first turned on: Free Float, every path, automatic ending.
pub(super) fn first_choice() -> FloatPathSettings {
    FloatPathSettings { method: FLOAT_PATH_FREE_FLOAT.into(), limit_paths: false, max_paths: 1, endpoint: None }
}

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    if !c.editable {
        check(ui, s.multiple_float_paths, "Calculate multiple float paths");
        return;
    }
    let mut on = s.multiple_float_paths;
    flag(ui, c.converted, "multiple_float_paths", &mut on, "Calculate multiple float paths");
    if on != s.multiple_float_paths {
        s.multiple_float_paths = on;
        if on && s.float_paths.is_none() {
            s.float_paths = Some(first_choice());
        }
    }
    let enabled = s.multiple_float_paths;
    // The standard behaviour shows the path fields greyed while the option is off; a project that never chose them shows the standard first
    // choice, which nothing saves (the fields are disabled).
    let mut placeholder = first_choice();
    let f = match s.float_paths.as_mut() {
        Some(f) => f,
        None => &mut placeholder,
    };
    crate::layout::group(ui, |ui| {
        crate::kit::set_min_width(ui, 610.);
        ui.label(tr("Multiple float paths"));
        ui.add_enabled_ui(enabled, |ui| {
            // The standard Advanced tab, in its words.
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Calculate multiple paths using"));
                ui.radio_value(&mut f.method, FLOAT_PATH_TOTAL_FLOAT.to_string(), tr("Total Float"));
                ui.radio_value(&mut f.method, FLOAT_PATH_FREE_FLOAT.to_string(), tr("Free Float"));
            });
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Display multiple float paths ending with activity"));
                let mut text = f.endpoint.clone().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut text).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(caption.id).changed() {
                    f.endpoint = if text.trim().is_empty() { None } else { Some(text.trim().to_string()) };
                }
            });
            ui.checkbox(&mut f.limit_paths, tr("Limit number of paths to calculate"));
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Number of paths to calculate"));
                ui.add_enabled(f.limit_paths, egui::DragValue::new(&mut f.max_paths).range(1..=u32::MAX)).labelled_by(caption.id);
            });
        });
        if let Some(why) = enabled.then(|| f.problem()).flatten() {
            ui.colored_label(crate::theme::CRITICAL, told(why));
        }
    });
}
