//! Financial Periods tab: financial calendars and their periods. The forms for `Kind::Calendar`
//! and `Kind::Period` (labels, which fields are choices or keys, titles, hints, the record they
//! build) and the tab's list. Edited by the financial-period bundles only; a financial calendar is
//! a date dictionary, not a working calendar.
use crate::lang::{told, tr, trs};
use super::{Draft, Kind, Removal, StoreAsk, View, edit_button, total_text};
use eframe::egui;
use sam_domain::finance::Record;

pub(super) fn labels(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Calendar => &["Calendar ID", "Calendar name", "Default calendar (Y or N)"],
        Kind::Period => &["Period ID", "Period calendar", "Period name", "Start date (YYYY-MM-DD)", "End date (YYYY-MM-DD)"],
        _ => &[],
    }
}
/// Fields that choose among existing records rather than take typed text.
pub(super) fn is_choice(kind: Kind, i: usize) -> bool {
    matches!((kind, i), (Kind::Period, 1))
}
/// Fields that name the record; they stay fixed while an existing record is edited.
pub(super) fn is_key(kind: Kind, i: usize) -> bool {
    matches!((kind, i), (Kind::Calendar | Kind::Period, 0))
}
pub(super) fn save_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Calendar => "Save calendar",
        _ => "Save period",
    }
}
pub(super) fn title(kind: Kind, replace: bool) -> &'static str {
    match (kind, replace) {
        (Kind::Calendar, false) => "Add financial calendar",
        (Kind::Calendar, true) => "Edit financial calendar",
        (_, false) => "Add financial period",
        (_, true) => "Edit financial period",
    }
}
pub(super) fn hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Calendar => "A financial calendar groups periods. It is not a working calendar.",
        _ => "Dates are whole days, both included. Periods in one calendar cannot overlap.",
    }
}
/// The draft fields of an existing calendar or period record; `None` for any other record.
pub(super) fn fields(r: &Record) -> Option<Vec<String>> {
    match r {
        Record::Calendar { id, name, default } => Some(vec![id.clone(), name.clone(), if *default { "Y" } else { "N" }.into()]),
        Record::Period { id, calendar_id, name, start, end } => Some(vec![id.clone(), calendar_id.clone(), name.clone(), start.clone(), end.clone()]),
        _ => None,
    }
}
pub(super) fn record(d: &Draft) -> Record {
    let f = &d.fields;
    match d.kind {
        Kind::Calendar => Record::Calendar { id: f[0].clone(), name: f[1].clone(), default: f.get(2).is_some_and(|d| d.trim().eq_ignore_ascii_case("y")) },
        _ => Record::Period { id: f[0].clone(), calendar_id: f[1].clone(), name: f[2].clone(), start: f[3].clone(), end: f[4].clone() },
    }
}
pub(super) fn choice_options(i: usize, v: &View) -> Vec<(String, String)> {
    let mut out = vec![];
    if i == 1 {
        for r in &v.records {
            if let Record::Calendar { id, name, .. } = r {
                out.push((id.clone(), format!("{id} | {name}")));
            }
        }
    }
    out
}

pub(super) fn list(ui: &mut egui::Ui, v: &View, ok: bool, start: &mut Option<Draft>, removal: &mut Option<Removal>, store: &mut Option<StoreAsk>) {
    let range = crate::rate_display::financial_periods();
    if !range.is_open() {
        ui.small(trs(format!("Showing {} (Edit > User Preferences > Financial Periods).", range.words())));
    }
    let has_calendar = v.records.iter().any(|r| matches!(r, Record::Calendar { .. }));
    ui.horizontal_wrapped(|ui| {
        if edit_button(ui, ok, "Add Calendar…".into()) {
            *start = Some(Draft::new(Kind::Calendar, None));
        }
        if edit_button(ui, ok && has_calendar, "Add Period…".into()) {
            *start = Some(Draft::new(Kind::Period, None));
        }
    });
    if let Some(report) = &v.report {
        for notice in &report.notices {
            ui.colored_label(super::COPPER_TEXT, told(notice));
        }
    }
    if !has_calendar {
        ui.label(tr("No financial calendars in this project. Add a calendar first, then its periods."));
    }
    if let Some(report) = &v.report
        && !report.planned_expenses_unavailable.is_empty()
    {
        egui::CollapsingHeader::new(tr("Unavailable planned expense projections")).show(ui, |ui| {
            for notice in &report.planned_expenses_unavailable {
                ui.label(told(notice));
            }
        });
    }
    for r in &v.records {
        if let Record::Calendar { id, name, default } = r {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(trs(format!("Calendar {id} | {name}{}", if *default { " (default)" } else { "" })));
                if edit_button(ui, ok, format!("Edit calendar {id}…")) {
                    *start = Some(Draft::new(Kind::Calendar, Some(r)));
                }
                if edit_button(ui, ok, format!("Remove calendar {id}…")) {
                    *removal = Some(Removal { key: r.key(), text: format!("calendar {id} | {name}") });
                }
            });
            let (mut any, mut hidden) = (false, 0usize);
            for p in &v.records {
                if let Record::Period { id: pid, calendar_id, name: pname, start: from, end: to } = p
                    && calendar_id == id
                {
                    if !range.shows(from, to) {
                        hidden += 1;
                        continue;
                    }
                    any = true;
                    let stored = v.report.as_ref().and_then(|r| r.stored_periods.iter().find(|s| s.period_id == *pid));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(trs(format!("Period {pid} | {pname} | {} to {}", crate::rate_display::date(from), crate::rate_display::date(to))));
                        let text = format!("{pid} | {pname} | {from} to {to}");
                        if let Some(s) = stored {
                            ui.label(trs(format!(
                                "Stored at Data Date {}: {} rows, actual cost {}, actual hours {}",
                                crate::gantt::display_date_time(&s.data_date, false), s.row_count, total_text(&s.actual_cost), crate::rate_display::units(&s.actual_units_hours)
)));
                            if edit_button(ui, ok, format!("Replace stored performance {pid}…")) {
                                *store = Some(StoreAsk { period_id: pid.clone(), text: text.clone(), replace: true });
                            }
                            if edit_button(ui, ok, format!("Remove stored performance {pid}…")) {
                                *removal = Some(Removal { key: format!("performance:{pid}"), text: format!("stored performance of period {pid}") });
                            }
                        } else if edit_button(ui, ok, format!("Store performance {pid}…")) {
                            *store = Some(StoreAsk { period_id: pid.clone(), text, replace: false });
                        }
                        if edit_button(ui, ok, format!("Edit period {pid}…")) {
                            *start = Some(Draft::new(Kind::Period, Some(p)));
                        }
                        if edit_button(ui, ok, format!("Remove period {pid}…")) {
                            *removal = Some(Removal { key: p.key(), text: format!("period {pid} | {pname}") });
                        }
                    });
                    if let Some(report) = &v.report {
                        for amount in report.planned_expenses_by_period.iter().filter(|a| a.period_id.as_deref() == Some(pid)) {
                            ui.label(trs(format!("Planned expenses {}", crate::rate_display::money(&amount.currency, &amount.planned))));
                        }
                    }
                    if let Some(rows) = v.records.iter().find_map(|record| match record {
                        Record::PeriodPerformance { period_id, rows, .. } if period_id == pid => Some(rows),
                        _ => None,
                    }) {
                        egui::CollapsingHeader::new(trs(format!("Posted assignments ({})", rows.len())))
.id_salt(("posted-assignments", pid))
.show(ui, |ui| {
                                for row in rows {
                                    let hours = row.actual_units_hours.as_deref().map(crate::rate_display::units).unwrap_or_else(|| "Unavailable".into());
                                    let cost = crate::costs::label(row.actual_cost.as_ref());
                                    ui.label(trs(format!("{} / {} | Actual hours {} | Actual cost {}", row.activity_id, row.resource_id, hours, cost)));
                                }
                            });
                    }
                }
            }
            if let Some(report) = &v.report {
                for amount in report.planned_expenses_by_period.iter().filter(|a| a.calendar_id == *id && a.period_id.is_none()) {
                    ui.label(trs(format!("Planned expenses outside this calendar's periods: {}", crate::rate_display::money(&amount.currency, &amount.planned))));
                }
            }
            if !any && hidden == 0 {
                ui.label(tr("No periods in this calendar."));
            }
            if hidden > 0 {
                ui.small(trs(format!("{hidden} period(s) outside the displayed range are not listed.")));
            }
        }
    }
}
