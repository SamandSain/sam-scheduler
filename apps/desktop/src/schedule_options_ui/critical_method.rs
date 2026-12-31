//! Define critical activities as: Total Float less than or equal to [a duration], or Longest Path (the standard radio buttons
use crate::lang::{told, tr, trs};
use super::Ctx;
use crate::theme::COPPER_TEXT;
use eframe::egui::{self, RichText};
use sam_domain::schedule::ScheduleSettings;

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    // The 25.12 release's order: "Total Float less than or equal to", its threshold
    // under it, then "Longest Path", one above the other.
    ui.separator();
    ui.label(tr("Define critical activities as"));
    ui.add_enabled_ui(c.editable, |ui| {
        let admitted = |key: &str| !c.converted || sam_commands::compat_conversion::admits_value("critical_method", &serde_json::Value::String(key.into()));
        if ui.add_enabled(admitted("total_float"), egui::RadioButton::new(s.critical_method == "total_float", tr("Total Float less than or equal to"))).clicked() {
            s.critical_method = "total_float".into();
        }
        threshold(ui, s, c);
        if ui.add_enabled(admitted("longest_path"), egui::RadioButton::new(s.critical_method == "longest_path", tr("Longest Path"))).clicked() {
            s.critical_method = "longest_path".into();
        }
        if !matches!(s.critical_method.as_str(), "total_float" | "longest_path") {
            ui.label(trs(format!("Stored value: {}", s.critical_method)));
        }
    });
    if c.longest_not_calculated && s.critical_method == "longest_path" {
        ui.label(RichText::new(tr("The last Schedule did not calculate Longest Path; nothing is marked critical by it.")).small().color(COPPER_TEXT));
    }
}

/// The Total Float threshold as expected: a duration in the user's time units ("0d", "-1d", "8h"), kept by SAM in
/// whole hours. A value that is not a whole number of hours is refused beside the field.
fn threshold(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    let shown = crate::rate_display::float_hours(i64::from(s.critical_threshold_hours));
    let error_key = egui::Id::unique("schedule-options-threshold-error");
    crate::kit::row(ui, |ui| {
        ui.add_space(crate::layout::SP_XL);
        let enabled = c.editable && s.critical_method == "total_float";
        if let Some(typed) = crate::compat_fields::commit_field(ui, "schedule-options-threshold", &shown, "Total Float threshold", 90., enabled) {
            let read = crate::rate_display::parse_signed_duration(&typed, None).and_then(|m| {
                if m % 60 != 0 {
                    Err("The Total Float threshold is kept in whole hours.".to_owned())
                } else {
                    i32::try_from(m / 60).map_err(|_| "The Total Float threshold is out of range.".to_owned())
                }
            });
            match read {
                Ok(hours) => {
                    s.critical_threshold_hours = hours;
                    ui.data_mut(|d| d.remove::<String>(error_key));
                }
                Err(error) => {
                    ui.data_mut(|d| d.insert_temp(error_key, error));
                }
            }
        }
        if let Some(error) = ui.data(|d| d.get_temp::<String>(error_key)) {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
    });
}
