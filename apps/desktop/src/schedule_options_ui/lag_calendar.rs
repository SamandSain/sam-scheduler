//! Calendar for scheduling Relationship Lag (SCHEDULE-016): Predecessor, Successor, 24 Hour or Project default. Since
//! LAG-CALENDAR both rule sets honour all four, so every project chooses one; a project moved to the
//! rules still offers only what its admission table names.
use crate::lang::{told, tr, word};
use super::Ctx;
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

/// The standard words.
const CHOICES: [(&str, &str); 4] = [
    ("predecessor", "Predecessor Activity Calendar"),
    ("successor", "Successor Activity Calendar"),
    ("twenty_four_hour", "24 Hour Calendar"),
    ("project_default", "Project Default Calendar"),
];

/// The caption, then the drop-down under it, as the 25.12 release draws it under Compute Total Float as (capture
pub(crate) fn row(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    let label = ui.label(tr("Calendar for scheduling Relationship Lag"));
    let shown = CHOICES.iter().find(|(k, _)| *k == s.lag_calendar).map_or(s.lag_calendar.clone(), |(_, w)| (*w).to_string());
    egui::ComboBox::from_id_salt("lag-calendar")
.selected_text(word(shown))
.width(crate::kit::within(ui, 300.))
.show_ui(ui, |ui| {
            for (key, words) in CHOICES {
                let admitted = !c.converted || sam_commands::compat_conversion::admits_value("lag_calendar", &serde_json::Value::String(key.into()));
                if admitted {
                    ui.selectable_value(&mut s.lag_calendar, key.to_string(), told(words));
                } else {
                    ui.add_enabled(false, egui::Button::selectable(false, told(words)));
                }
            }
        })
.response
.labelled_by(label.id);
}
