//! The Schedule Options controls, one section function per option (ENG-0B).
//!
//! `dialogs.rs::schedule_options` calls the sections in the dialog's order and holds no control of
//! its own, so a bundle that gives an option its calculation edits that option's file and none
//! other. The widgets every section uses live here. the project documentation names each file's
//! planned owner.
use crate::lang::{told, tr, trs, word};
use crate::theme::{SECONDARY};
use eframe::egui::{self, RichText};

mod assignment_costs;
mod automatic;
mod calendar_conversions;
mod critical_method;
mod expected_finish;
mod float_end;
mod forecast_start;
mod lag_calendar;
mod lag_origin;
mod leveling;
mod multiple_paths;
mod open_ended;
mod progress;
mod relationships;
mod total_float;

pub(crate) use assignment_costs::show as assignment_costs;
pub(crate) use automatic::show as automatic;
pub(crate) use calendar_conversions::show as calendar_conversions;
pub(crate) use critical_method::show as critical_method;
pub(crate) use expected_finish::{COMPAT_WORDS as EXPECTED_FINISH_WORDS, SAM_WORDS as EXPECTED_FINISH_SAM_WORDS, show as expected_finish};
pub(crate) use float_end::show as float_end;
pub(crate) use forecast_start::show as forecast_start;
pub(crate) use lag_calendar::row as lag_calendar_row;
pub(crate) use lag_origin::show as lag_origin;
pub(crate) use leveling::show as leveling;
pub(crate) use multiple_paths::show as multiple_paths;
pub(crate) use open_ended::show as open_ended;
pub(crate) use progress::show as progress;
pub(crate) use relationships::show as relationships;
pub(crate) use total_float::show as total_float;

/// What every section needs to know about the project it shows.
#[derive(Clone, Copy)]
pub(crate) struct Ctx {
    /// A project on the 22.12 release rules: its controls change what the project can save.
    pub editable: bool,
    /// A project moved to the rules: only the values its admission table names are offered.
    pub converted: bool,
    /// The last Schedule did not calculate Longest Path.
    pub longest_not_calculated: bool,
}

pub(super) fn check(ui: &mut egui::Ui, mut value: bool, label: &str) {
    crate::kit::row(ui, |ui| {
        ui.scope(|ui| {
            ui.visuals_mut().disabled_alpha = 1.;
            ui.add_enabled(false, egui::Checkbox::new(&mut value, told(label)));
        });
        ui.label(RichText::new(tr("Read only")).small().color(SECONDARY));
    });
}
/// One of 25.12 release's radio groups on the General tab: When scheduling
/// progressed activities use, Calculate start-to-start lag from, Calculate float based on finish date of. A line
/// above, the caption, then the choices side by side in the standard columns. A project moved to the rules greys the values
/// its admission table does not name; a project on SAM's own rules shows the stored choice read-only.
pub(super) fn radios(ui: &mut egui::Ui, c: Ctx, field: &str, title: &str, value: &mut String, options: &[(&str, &str)]) {
    ui.separator();
    ui.label(told(title));
    ui.add_enabled_ui(c.editable, |ui| {
        crate::kit::row(ui, |ui| {
            for (key, words) in options {
                let admitted = !c.converted || sam_commands::compat_conversion::admits_value(field, &serde_json::Value::String((*key).into()));
                let size = egui::vec2(170., ui.spacing().interact_size.y);
                ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if ui.add_enabled(admitted, egui::RadioButton::new(value == key, told(*words))).clicked() {
                        *value = (*key).to_string();
                    }
                });
            }
        });
    });
    if !options.iter().any(|(key, _)| value == key) {
        ui.label(trs(format!("Stored value: {value}")));
    }
}
/// One of the standard drop-downs (Compute Total Float as): the caption, then the drop-down named by it under it, as the 25.12 release
/// draws it. A project moved to the rules greys the values its admission table does not name; a project on SAM's own
/// rules shows it read-only.
pub(super) fn combo(ui: &mut egui::Ui, c: Ctx, field: &str, title: &str, value: &mut String, options: &[(&str, &str)]) {
    ui.vertical(|ui| {
        let caption = ui.label(told(title));
        let shown = options.iter().find(|(key, _)| value == key).map_or_else(|| value.clone(), |(_, words)| (*words).to_owned());
        ui.add_enabled_ui(c.editable, |ui| {
            egui::ComboBox::from_id_salt(("schedule-option", field))
.selected_text(word(shown))
.width(crate::kit::within(ui, 300.))
.show_ui(ui, |ui| {
                    for (key, words) in options {
                        if c.converted && !sam_commands::compat_conversion::admits_value(field, &serde_json::Value::String((*key).into())) {
                            ui.add_enabled(false, egui::Button::selectable(false, told(*words)));
                        } else {
                            ui.selectable_value(value, (*key).to_string(), told(*words));
                        }
                    }
                })
.response
.labelled_by(caption.id);
        });
    });
}
/// A true/false option. A project moved to the rules keeps one fixed where its table admits
/// only the value it holds.
pub(super) fn flag(ui: &mut egui::Ui, converted: bool, field: &str, value: &mut bool, label: &str) {
    if converted && !sam_commands::compat_conversion::admits_value(field, &serde_json::Value::Bool(!*value)) {
        let mut shown = *value;
        crate::kit::row(ui, |ui| {
            ui.scope(|ui| {
                ui.visuals_mut().disabled_alpha = 1.;
                ui.add_enabled(false, egui::Checkbox::new(&mut shown, told(label)));
            });
            ui.label(RichText::new(tr("Not available yet for this project")).small().color(SECONDARY));
        });
    } else {
        ui.checkbox(value, told(label));
    }
}
