//! Activity Details > Summary tab (INTERFACE-035): the Units, Cost and Dates options for the
//! selected activity. Read-only; values come from `sam_commands::activity_summary`, which reads the
//! saved inputs and the current calculation. The chosen option is kept in egui memory, so it stays
//! the same when the selected activity changes and when the tab is closed and opened again.
use crate::lang::{told, tr};
use crate::app::App;
use eframe::egui;
use sam_commands::activity_summary::{self, ActivitySummary, DateRow, Row};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Option3 {
    Units,
    Cost,
    Dates,
}

impl Option3 {
    pub(crate) const ALL: [(Option3, &'static str); 3] = [(Option3::Units, "Display units"), (Option3::Cost, "Display cost"), (Option3::Dates, "Display dates")];
}

fn shown(v: &Option<String>) -> &str {
    v.as_deref().unwrap_or("unknown")
}

/// The standard row name for one of SAM's summary rows: "Labor (h)" is the standard Labor Units, "Nonlabor (h)" its Nonlabor Units
///.
fn row_name(label: &str) -> &str {
    match label {
        "Labor (h)" => "Labor Units",
        "Nonlabor (h)" => "Nonlabor Units",
        other => other,
    }
}

/// The standard % Complete cell: the percentage, "0%" when nothing is complete of a known zero total (the standard behaviour shows 0% on a new
/// activity), empty when the total is unknown.
fn percent_cell(r: &Row) -> String {
    match (&r.percent_complete, &r.at_completion) {
        (Some(p), _) => format!("{p}%"),
        (None, Some(_)) => "0%".to_owned(),
        (None, None) => String::new(),
    }
}

/// The standard Duration row of the Units option, already in the Duration Format: Budgeted (Original), Actual, Remaining,
/// % Complete, At Completion and Complete Variance.
pub(crate) type DurationRow = [String; 6];

fn amount_grid(ui: &mut egui::Ui, id: &str, rows: &[Row], duration: Option<&DurationRow>) {
    crate::layout::table_grid(id).striped(true).show(ui, |ui| {
        // The standard columns in the standard order (25.12 Summary tab): Budgeted, Actual, Remaining, % Complete, At Completion, Complete Variance.
        for head in ["", "Budgeted", "Actual", "Remaining", "% Complete", "At Completion", "Complete Variance"] {
            crate::theme::strong(ui, head);
        }
        ui.end_row();
        for r in rows {
            // Labor and Nonlabor units (SAM's hours) in the standard Units Format, under the standard row names.
            let hours = r.label.strip_suffix(" (h)");
            ui.label(row_name(&r.label));
            let cell = |ui: &mut egui::Ui, v: &Option<String>| {
                match (hours, v) {
                    (Some(_), Some(value)) => ui.label(crate::rate_display::units(value)),
                    // Costs ("USD 1234.5") in the user's Currency format (fmtsweep).
                    (None, Some(value)) => ui.label(crate::rate_display::money_text(value)),
                    _ => ui.label(shown(v)),
                };
            };
            for v in [&r.budgeted, &r.actual, &r.remaining] { cell(ui, v); }
            ui.label(percent_cell(r));
            for v in [&r.at_completion, &r.variance] { cell(ui, v); }
            ui.end_row();
        }
        // The standard third Units row, Duration.
        if let Some(cells) = duration {
            ui.label(tr("Duration"));
            for text in cells {
                ui.label(told(text));
            }
            ui.end_row();
        }
    });
}

fn date_grid(ui: &mut egui::Ui, rows: &[DateRow]) {
    crate::layout::table_grid("activity-summary-dates").striped(true).show(ui, |ui| {
        for head in ["", "Start", "Finish"] {
            crate::theme::strong(ui, head);
        }
        ui.end_row();
        for r in rows {
            ui.label(&r.label);
            // The user's Dates format (fmtsweep).
            ui.label(r.start.as_deref().map_or_else(|| "none".into(), crate::rate_display::date));
            ui.label(r.finish.as_deref().map_or_else(|| "none".into(), crate::rate_display::date));
            ui.end_row();
        }
    });
}

/// Draws one option of a computed summary; `duration` is the Units option's Duration row.
pub(crate) fn draw(ui: &mut egui::Ui, summary: &ActivitySummary, option: Option3, duration: Option<&DurationRow>) {
    match option {
        Option3::Units => amount_grid(ui, "activity-summary-units", &summary.units, duration),
        // the reasons are in `summary.notes` for Help and the CLI).
        Option3::Cost => amount_grid(ui, "activity-summary-cost", &summary.cost, None),
        Option3::Dates => date_grid(ui, &summary.dates),
    }
}

/// The Duration row as the Status tab reads the same values: Original Duration, Actual Duration (started activities),
/// Remaining Duration, the standard Duration % Complete ((Original - Remaining) / Original, 0% for a zero Original), At
/// Completion (Actual + Remaining) and Complete Variance (Budgeted - At Completion), in the calendar's Duration Format.
pub(crate) fn duration_row(doc: &sam_domain::workspace::ProjectDocument, activity_id: &str) -> Option<DurationRow> {
    let a = doc.input.activities.iter().find(|a| a.id == activity_id)?;
    let calendar = doc.input.calendar_by_id(&a.calendar);
    let started = a.status != "not_started";
    let original = i64::from(a.duration_hours.minutes());
    let actual = if started { sam_commands::progress_residual::actual_duration_minutes(doc, activity_id).unwrap_or(0) } else { 0 };
    let remaining = if a.status == "completed" { 0 } else { i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes()) };
    let at_completion = actual + remaining;
    let percent = if original > 0 {
        sam_commands::activity_summary::percent(&(original - remaining).clamp(0, original).to_string(), &original.to_string())
.map_or_else(|| "0%".to_owned(), |p| format!("{p}%"))
    } else {
        "0%".to_owned()
    };
    let shown = |m: i64| crate::compat_fields::duration_shown(m, calendar);
    Some([shown(original), shown(actual), shown(remaining), percent, shown(at_completion), shown(original - at_completion)])
}

impl App {
    pub fn summary_details(&mut self, ui: &mut egui::Ui, activity_id: &str) {
        let key = egui::Id::new("activity-summary-option");
        let mut option = ui.data(|d| d.get_temp::<Option3>(key)).unwrap_or(Option3::Units);
        let Some(session) = self.session.as_ref() else {
            ui.label(tr("The Summary tab reads the open local project; this project has no local session here."));
            return;
        };
        let duration = duration_row(session.document(), activity_id);
        match activity_summary::activity_summary(session, activity_id) {
            Ok(summary) => draw(ui, &summary, option, duration.as_ref()),
            Err(e) => {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
        }
        // The standard three radio buttons sit under the table (Display units, Display cost, Display dates).
        crate::kit::row(ui, |ui| {
            for (value, caption) in Option3::ALL {
                ui.radio_value(&mut option, value, told(caption));
            }
        });
        ui.data_mut(|d| d.insert_temp(key, option));
    }
}
