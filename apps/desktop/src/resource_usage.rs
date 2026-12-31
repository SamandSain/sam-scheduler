use crate::lang::{told, tr, trs};
use crate::theme::HintResponse;
use crate::rate_display::exact;
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui;
use sam_commands::Command;
use sam_domain::resource_usage::{ResourceUsageReport, SCOPE};
pub fn capacity_form(
    ui: &mut egui::Ui,
    id: &str,
    enabled: &mut bool,
    value: &mut String,
) -> (Option<Command>, bool) {
    crate::theme::heading(ui, "Resource Capacity");
    ui.label(trs(format!("Resource: {id}")));
    ui.checkbox(enabled, tr("Store explicit flat capacity"));
    let l = ui.label(tr("Max units/time (h/h)"));
    ui.add_enabled_ui(*enabled, |ui| {
        ui.add_sized([crate::kit::within(ui, 240.), 24.], egui::TextEdit::singleline(value))
    })
.inner
.labelled_by(l.id);
    ui.label(tr("Resource hours per working hour, on the calendar selected in Details. Zero means no capacity; a missing capacity or calendar means unknown."));
    ui.small(tr("Flat across all dates. Changing capacity does not level or move activities. Apply sets the input and clears Schedule results; Commit saves it. Clear the checkbox to remove capacity."));
    let valid = if *enabled {
        sam_domain::resource_usage::validate_capacity(value)
    } else {
        Ok(())
    };
    if let Err(e) = &valid {
        ui.colored_label(CRITICAL, told(e));
    }
    let (mut command, mut close) = (None, false);
    crate::kit::row(ui, |ui| {
        if ui
.add_enabled(valid.is_ok(), crate::kit::cmd("Apply"))
.clicked()
        {
            command = Some(Command::SetResourceCapacity {
                resource_id: id.into(),
                units_per_hour: enabled.then(|| value.clone()),
            });
        }
        close = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
    });
    (command, close)
}
impl App {
    pub fn show_resource_usage(
        &self,
        ui: &mut egui::Ui,
        report: &ResourceUsageReport,
        selected: &mut String,
) -> bool {
        crate::theme::heading(ui, "Remaining Resource Usage");
        let current = self
.session
.as_ref()
.and_then(|s| serde_json::to_vec(s.document()).ok())
.is_some_and(|b| sam_domain::sha256(&b) == report.document_sha256);
        if !current {
            ui.colored_label(
                CRITICAL,
                tr("Inputs changed. Close and run Remaining Usage again; previous results are hidden."),
);
        } else {
            ui.small(tr("Current project, remaining work only; no leveling. Hover for the full scope."))
.with_hint(SCOPE);
            ui.label(trs(format!(
                "Project {} / Data Date {}",
                report.project_id, crate::gantt::display_date_time(&report.data_date, false)
)));
            if report.resources.is_empty() {
                ui.label(tr("No local Labor/Nonlabor resources."));
            } else {
                let resource_name = |id: &str| {
                    self.session
.as_ref()
.and_then(|s| sam_commands::resource_copy::view_directory(s.document()).into_iter().find(|r| r.id == id))
.map(|r| format!("{} — {}", r.id, r.name))
.unwrap_or_else(|| id.into())
                };
                egui::ComboBox::from_label(tr("Resource"))
.selected_text(resource_name(selected))
.show_ui(ui, |ui| {
                        for r in &report.resources {
                            ui.selectable_value(
                                selected,
                                r.resource_id.clone(),
                                resource_name(&r.resource_id),
);
                        }
                    });
                if let Some(r) = report.resources.iter().find(|r| r.resource_id == *selected) {
                    // The user's Units and Units/Time Formats (fmtsweep); exact hours in the hover.
                    crate::theme::strong(ui, trs(format!(
                        "Remaining demand: {}",
                        crate::rate_display::units(&r.remaining_units_hours)
))).on_hover_text(format!("{} h", exact(&r.remaining_units_hours)));
                    crate::theme::strong(ui, trs(format!(
                        "Overload: {}",
                        r.overload_units_hours
.as_deref()
.map(crate::rate_display::units)
.unwrap_or_else(|| "Unknown".into())
)));
                    ui.label(trs(format!(
                        "Capacity {} on {}",
                        r.capacity_units_per_hour
.as_deref()
.map(crate::rate_display::units_per_time)
.unwrap_or_else(|| "Unknown".into()),
                        r.calendar_id.as_deref().unwrap_or("no assigned calendar")
)));
                    ui.small(&r.note);
                    ui.small(tr("A period includes its start but not its finish. Units follow your User Preferences; hover for exact values. Overload counts demand above capacity at the same time."));
                    egui::ScrollArea::both().max_height(220.).show(ui, |ui| {
                        crate::layout::table_grid("usage-results").striped(true)
.show(ui, |ui| {
                                for h in [
                                    "Start / Finish",
                                    "Activities",
                                    "Demand h/h",
                                    "Capacity h/h",
                                    "Overload h/h",
                                ] {
                                    crate::theme::strong(ui, h);
                                }
                                ui.end_row();
                                for row in &r.intervals {
                                    ui.label(format!("{}\n{}", crate::rate_display::date(&row.start), crate::rate_display::date(&row.finish)));
                                    ui.label(row.activity_ids.join(", "));
                                    ui.label(crate::rate_display::units_per_time(&row.demand_units_per_hour))
.on_hover_text(format!("{} h/h", exact(&row.demand_units_per_hour)));
                                    ui.label(row.capacity_units_per_hour.as_deref().map_or_else(|| "Unknown".into(), crate::rate_display::units_per_time));
                                    let text =
                                        row.overload_units_per_hour.as_deref().unwrap_or("Unknown");
                                    ui.colored_label(
                                        if text != "0" && text != "Unknown" {
                                            CRITICAL
                                        } else {
                                            INK
                                        },
                                        if text == "Unknown" { text.to_owned() } else { crate::rate_display::units_per_time(text) },
);
                                    ui.end_row();
                                }
                            });
                        if r.intervals.is_empty() {
                            ui.label(tr("No positive remaining demand."));
                        }
                    });
                }
            }
        }
        crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked()
    }
    pub fn open_resource_usage(&mut self) {
        let Some(s) = &self.session else {
            return;
        };
        match sam_commands::resource_usage(s.document()) {
            Ok(report) => {
                let selected = report
.resources
.iter()
.find(|r| r.resource_id == self.selected_resource)
.or(report.resources.first())
.map(|r| r.resource_id.clone())
.unwrap_or_default();
                self.open_dialog(Dialog::ResourceUsage {
                    report: Box::new(report),
                    selected,
                });
            }
            Err(e) => self.report(Err(e)),
        }
    }
}
