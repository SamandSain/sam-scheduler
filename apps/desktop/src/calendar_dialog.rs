use crate::lang::{told, tr, trs, word};
use chrono::Datelike;
use eframe::egui;
use sam_commands::Command;
#[cfg(test)]
use sam_commands::in_use::WeeklyHours;
use sam_domain::calendars::CalendarType;
use sam_domain::schedule::{Calendar, DatedCalendarOverride};

#[derive(Debug, Default)]
pub struct CopyInfo {
    pub source: String,
    pub excluded: usize,
}

/// Draft-only UI; changes reach the session through one atomic shared command.
/// Enterprise > Calendars: The standard list window and its Modify... window (crate::calendar_compat).
pub fn show(
    ui: &mut egui::Ui,
    calendar: &mut Calendar,
    imported: bool,
    adding: &mut bool,
    doc: &sam_domain::workspace::ProjectDocument,
    copy: &mut CopyInfo,
    compat: &mut crate::calendar_compat::State,
) -> (Option<Command>, bool) {
    crate::calendar_compat::show(ui, calendar, imported, adding, doc, copy, compat)
}

/// The one notice a calendar draft keeps above its scrolling fields: unrecognized exception records, which block
/// scheduling. The standard Modify... window carries no other notes; the profile, the dated-override rules, an imported
/// project's export limits and what OK does are in Help.
pub(crate) fn settings_notices(ui: &mut egui::Ui, calendar: &Calendar, imported: bool) {
    let _ = imported;
    let unknown = calendar
.exceptions
.iter()
.filter(|v| DatedCalendarOverride::read(v).is_err())
.count();
    if unknown > 0 {
        ui.colored_label(crate::theme::CRITICAL, trs(format!("{unknown} unrecognized exception records kept unchanged. Scheduling stays blocked.")));
    }
}

/// Every setting of one calendar draft: type, base, notices, dated overrides, workweek, shifts and hours per time
/// period. The standard Modify... window shows the same data as a month grid (crate::calendar_compat); this form keeps the
/// exact shift and date entry SAM has always had.
pub(crate) fn settings_form(
    ui: &mut egui::Ui,
    calendar: &mut Calendar,
    adding: bool,
    doc: &sam_domain::workspace::ProjectDocument,
) {
    let input = &doc.input;
    let resources = &doc.resource_directory;
    type_and_base(ui, calendar, adding, input, resources);
    {
        crate::kit::rule(ui);
        dated_overrides(ui, calendar);
        ui.label(egui::RichText::new(tr("Workweek")).font(crate::theme::semibold(crate::theme::HEADING)));
        ui.horizontal_wrapped(|ui| {
            for (index, day) in ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].iter().enumerate() {
                let value = index as u32 + 1;
                let mut selected = calendar.working_weekdays.contains(&value);
                let response=ui.checkbox(&mut selected, word(*day));
                if response.changed() {
                    calendar.working_weekdays.retain(|d| *d != value);
                    if selected { calendar.working_weekdays.push(value); }
                    calendar.working_weekdays.sort_unstable();
                }
            }
        });
        ui.add_space(crate::layout::SP_SM);
        ui.label(egui::RichText::new(tr("Working hours")).font(crate::theme::semibold(crate::theme::HEADING)));
        let week_error = sam_engine::validate_weekly_calendar(calendar).err();
        let shift_color = if week_error.is_some() { crate::theme::CRITICAL } else { ui.visuals().text_color() };
        let mut remove = None;
        crate::layout::form_grid("calendar-shifts").show(ui, |ui| {
            for (index, [start, finish]) in calendar.work_intervals.iter_mut().enumerate() {
                    let label = ui.label(trs(format!("Shift {} start", index + 1)));
                    ui.add_sized([crate::layout::W_SHORT, ui.spacing().interact_size.y], egui::TextEdit::singleline(start).id_salt(("shift-start", index)).text_color(shift_color)).labelled_by(label.id);
                    let label = ui.label(trs(format!("Shift {} finish", index + 1)));
                    ui.add_sized([crate::layout::W_SHORT, ui.spacing().interact_size.y], egui::TextEdit::singleline(finish).id_salt(("shift-finish", index)).text_color(shift_color)).labelled_by(label.id);
                    if ui.button(trs(format!("Remove shift {}", index + 1))).clicked() { remove = Some(index); }
                    ui.end_row();
            }
        });
        if let Some(error) = week_error { ui.colored_label(crate::theme::CRITICAL, told(error)); }
        if let Some(index) = remove { calendar.work_intervals.remove(index); }
        if ui.add(crate::kit::cmd("Add shift")).clicked() {
            // Blank values deliberately require explicit input, never guessed hours.
            calendar.work_intervals.push([String::new(), String::new()]);
        }
        ui.add_space(crate::layout::SP_SM);
        // The standard Time Periods button opens Hours per Time Period; this form keeps the same four values.
        ui.label(egui::RichText::new(tr("Hours per Time Period")).font(crate::theme::semibold(crate::theme::HEADING)));
        crate::layout::form_grid("calendar-conversions").show(ui, |ui| {
            for (label, value) in [
                ("Hours per day", &mut calendar.hours_per_day),
                ("Hours per week", &mut calendar.hours_per_week),
                ("Hours per month", &mut calendar.hours_per_month),
                ("Hours per year", &mut calendar.hours_per_year),
            ] {
                let label = ui.label(told(label));
                // Hours to the minute: The standard behaviour allows part hours such as 9.5.
                let drag = egui::DragValue::from_get_set(|set| {
                    if let Some(h) = set {
                        let minutes = (h * 60.0).round().clamp(1.0, f64::from(u32::MAX));
                        *value = sam_domain::schedule::Hours::from_minutes(minutes as u32);
                    }
                    f64::from(value.minutes()) / 60.0
                });
                ui.add(drag.speed(0.25).max_decimals(4)).labelled_by(label.id);
                ui.end_row();
            }
        });
    }
}

pub(crate) fn show_usage(ui: &mut egui::Ui, rows: &[sam_commands::calendars::Usage]) {
    if rows.is_empty() {
        ui.label(tr("No visible usage."));
        return;
    }
    egui::ScrollArea::vertical().id_salt("calendar-usage").max_height(150.).show(ui, |ui| {
        crate::layout::table_grid("calendar-usage-rows").striped(true).show(ui, |ui| {
            for header in ["Project ID", "Use", "ID"] {
                crate::theme::strong(ui, told(header));
            }
            ui.end_row();
            for row in rows {
                ui.label(&row.project_id);
                ui.label(told(row.kind.label()));
                ui.label(&row.id);
                ui.end_row();
            }
        });
    });
}

fn dated_overrides(ui: &mut egui::Ui, calendar: &mut Calendar) {
    egui::CollapsingHeader::new(egui::RichText::new(tr("Dated overrides")).font(crate::theme::semibold(crate::theme::HEADING))).show(ui, |ui| {
        ui.small(tr("YYYY-MM-DD, 1900-2200. Each date replaces the weekly hours, including weekends. Hours use the same whole-hour rules as the week."));
        ui.small(tr("Rows stay in the order you entered them while you edit."));
        if !calendar.mspdi_exceptions.is_empty() {
            ui.label(trs(format!("{} Microsoft Project exception definitions", calendar.mspdi_exceptions.len())));
            if ui.add(crate::kit::cmd("Keep effective dates only")).on_hover_text(tr("Apply reviews the change from recurrence rules to individual dated overrides.")).clicked() {
                calendar.mspdi_exceptions.clear();
            }
        }
        let mut counts = std::collections::BTreeMap::new();
        for value in &calendar.exceptions {
            if let Ok(item) = DatedCalendarOverride::read(value) { *counts.entry(item.date).or_insert(0) += 1; }
        }
        let mut remove = None;
        let mut ordinal = 0;
        for (index, value) in calendar.exceptions.iter_mut().enumerate() {
            let Ok(mut item) = DatedCalendarOverride::read(value) else { continue; };
            ordinal += 1;
            let error = sam_engine::validate_dated_override(&item).err().or_else(|| {
                (counts.get(&item.date).copied().unwrap_or(0) > 1).then(|| "Duplicate date; keep one override for this date".to_string())
            });
            let date_invalid = error.as_ref().is_some_and(|e| e.starts_with("Date") || e.starts_with("Duplicate"));
            let shifts_invalid = error.is_some() && !date_invalid;
            let normal = ui.visuals().text_color();
            ui.push_id(("override", index), |ui| {
                ui.horizontal_wrapped(|ui| {
                    let caption = format!("Override {ordinal} date");
                    let label = ui.label(told(&caption));
                    ui.add(crate::date_picker::DateEdit::new(&mut item.date, crate::date_picker::Kind::Date).name(&caption).width(110.).text_color(if date_invalid {crate::theme::CRITICAL} else {normal})).labelled_by(label.id);
                    if ui.button(trs(format!("Remove override {ordinal}"))).clicked() { remove = Some(index); }
                    if let Ok(day) = chrono::NaiveDate::parse_from_str(&item.date, "%Y-%m-%d") {
                        ui.small(trs(format!("{}, normally {}", day.format("%a"), if calendar.working_weekdays.contains(&day.weekday().number_from_monday()) {"working"} else {"nonworking"})));
                    }
                });
                if item.work_intervals.is_empty() { ui.small(tr("Nonworking date (no hours)")); }
                let mut remove_shift = None;
                for (shift, [start, finish]) in item.work_intervals.iter_mut().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label(trs(format!("Override {ordinal} shift {} start", shift + 1)));
                        ui.add_sized([65., ui.spacing().interact_size.y], egui::TextEdit::singleline(start).text_color(if shifts_invalid {crate::theme::CRITICAL} else {normal})).labelled_by(label.id);
                        let label = ui.label(trs(format!("Override {ordinal} shift {} finish", shift + 1)));
                        ui.add_sized([65., ui.spacing().interact_size.y], egui::TextEdit::singleline(finish).text_color(if shifts_invalid {crate::theme::CRITICAL} else {normal})).labelled_by(label.id);
                        if ui.button(trs(format!("Remove shift {} from override {ordinal}", shift + 1))).clicked() { remove_shift = Some(shift); }
                    });
                }
                if let Some(shift) = remove_shift { item.work_intervals.remove(shift); }
                if let Some(error) = &error {
                    ui.colored_label(crate::theme::CRITICAL, trs(format!("Override {ordinal}: {error}")));
                }
                if ui.button(trs(format!("Add hours to override {ordinal}"))).clicked() { item.work_intervals.push([String::new(), String::new()]); }
            });
            *value = serde_json::to_value(item).expect("serializable override");
            crate::kit::rule(ui);
        }
        if let Some(index) = remove { calendar.exceptions.remove(index); }
        if ui.add(crate::kit::cmd("Add date override")).clicked() {
            calendar.exceptions.push(serde_json::to_value(DatedCalendarOverride::new(String::new(), vec![])).expect("serializable override"));
        }
    });
}

/// Every calendar of the project with its use counts (UI-03, Calendars in Use; from the standard help, to be confirmed
pub(crate) fn calendars_in_use_table(ui: &mut egui::Ui, doc: &sam_domain::workspace::ProjectDocument) {
    egui::CollapsingHeader::new(tr("Calendars in use")).id_salt("calendars-in-use").show(ui, |ui| {
        crate::layout::table_grid("calendars-in-use-grid").striped(true).show(ui, |ui| {
            for heading in ["Calendar", "Default", "Activities", "Resources", "Based on it"] {
                crate::theme::strong(ui, told(heading));
            }
            ui.end_row();
            for row in sam_commands::in_use::calendars_in_use(doc) {
                ui.label(sam_domain::calendars::display_label(&doc.input, &row.id));
                ui.label(default_text(&row));
                ui.label(row.activities.to_string());
                ui.label(row.resources.to_string());
                ui.label(row.based_on_it.to_string());
                ui.end_row();
            }
        });
    });
}

/// The Default column: project default, new-activity default, both or blank.
pub fn default_text(row: &sam_commands::in_use::CalendarUse) -> &'static str {
    match (row.project_default, row.new_activity_default) {
        (true, true) => "Project and new activities",
        (true, false) => "Project",
        (false, true) => "New activities",
        (false, false) => "",
    }
}

/// One line of standard weekly hours (UI-03, Calendar Weekly Hours; from the standard help, to be confirmed by the standard behaviour
#[cfg(test)]
pub fn weekly_hours_line(week: &Result<WeeklyHours, String>) -> String {
    match week {
        Err(e) => format!("Weekly hours not counted: {e}"),
        Ok(w) => {
            let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
.iter()
.zip(w.minutes)
.map(|(d, m)| format!("{d} {}", sam_commands::in_use::hours_text(m)))
.collect::<Vec<_>>()
.join(", ");
            format!("Standard week, base applied: {days}. Total {} hours (dated overrides not included).", sam_commands::in_use::hours_text(w.total_minutes()))
        }
    }
}

/// Type label shown beside a calendar; a calendar with no type is unclassified.
pub fn type_label(c: &Calendar) -> &'static str {
    c.calendar_type.map_or("Unclassified", CalendarType::label)
}

/// A Resource calendar cannot serve activities (STRUCTURE-011); Global,
/// Project and unclassified calendars can.
pub fn serves_activities(c: &Calendar) -> bool {
    c.calendar_type != Some(CalendarType::Resource)
}

/// A Project calendar cannot serve resources; Global, Resource and
/// unclassified calendars can.
pub fn serves_resources(c: &Calendar) -> bool {
    c.calendar_type != Some(CalendarType::Project)
}

/// Why the draft's type would be refused by the shared document check, or None.
/// The same rules run again on Apply; this only tells the user first.
pub fn type_problem(
    calendar: &Calendar,
    adding: bool,
    input: &sam_domain::schedule::ProjectSnapshot,
    resources: &[sam_domain::workspace::LocalResource],
) -> Option<String> {
    let activities = input.activities.iter().filter(|a| a.calendar == calendar.id).count();
    let resource_count = resources.iter().filter(|r| r.calendar_id.as_deref() == Some(calendar.id.as_str())).count();
    match calendar.calendar_type {
        Some(CalendarType::Resource) if !adding && (activities > 0 || input.calendar.id == calendar.id) => Some(format!(
            "A Resource calendar cannot be the default calendar or serve activities ({activities} use it). Reassign them first."
)),
        Some(CalendarType::Project) if !adding && resource_count > 0 => Some(format!(
            "A Project calendar cannot serve resources ({resource_count} use it). Reassign them first."
)),
        Some(CalendarType::Resource) if calendar.personal && !adding && resource_count > 1 => Some(format!(
            "A personal calendar can serve one resource. Reassign the other resources first ({resource_count} use it)."
)),
        _ => {
            let dependents = if adding { vec![] } else { sam_domain::calendars::dependents(input, &calendar.id) };
            (calendar.calendar_type != Some(CalendarType::Global) && !dependents.is_empty()).then(|| {
                format!("Calendars based on this one: {}. Only a Global calendar can be a base.", dependents.join(", "))
            })
        }
    }
}

fn type_and_base(
    ui: &mut egui::Ui,
    calendar: &mut Calendar,
    adding: bool,
    input: &sam_domain::schedule::ProjectSnapshot,
    resources: &[sam_domain::workspace::LocalResource],
) {
    crate::kit::rule(ui);
    crate::kit::row(ui, |ui| {
        let label = ui.label(tr("Calendar type"));
        egui::ComboBox::from_id_salt("calendar-type")
.selected_text(told(type_label(calendar)))
.width(crate::kit::within(ui, 160.))
.show_ui(ui, |ui| {
                for (kind, text) in [
                    (None, "Unclassified"),
                    (Some(CalendarType::Global), "Global"),
                    (Some(CalendarType::Project), "Project"),
                    (Some(CalendarType::Resource), "Resource"),
                ] {
                    ui.selectable_value(&mut calendar.calendar_type, kind, told(text));
                }
            })
.response
.labelled_by(label.id);
    });
    // A Global calendar or an unclassified one cannot have a base.
    if matches!(calendar.calendar_type, None | Some(CalendarType::Global)) {
        calendar.base_calendar_id = None;
    }
    // The standard personal resource calendar (CALENDAR.rsrc_private; SHIFTS-3, CALENDARS-3): only a Resource calendar.
    if calendar.calendar_type == Some(CalendarType::Resource) {
        ui.checkbox(&mut calendar.personal, tr("Personal calendar (one resource's own; no other resource may use it)"));
    } else {
        calendar.personal = false;
    }
    if let Some(problem) = type_problem(calendar, adding, input, resources) {
        ui.colored_label(crate::theme::CRITICAL, told(problem));
    }
    {
        crate::kit::row(ui, |ui| {
            // The standard words and its "(none)" choice.
            let label = ui.label(tr("Inherit holidays and exceptions from Global Calendar"));
            egui::ComboBox::from_id_salt("calendar-base")
.selected_text(calendar.base_calendar_id.as_deref().map_or("(none)".to_owned(), |b| sam_domain::calendars::display_label(input, b)))
.width(crate::kit::within(ui, 280.))
.show_ui(ui, |ui| {
                    ui.selectable_value(&mut calendar.base_calendar_id, None, tr("(none)"));
                    let inherits = matches!(calendar.calendar_type, Some(CalendarType::Project | CalendarType::Resource));
                    for base in input.calendars().filter(|c| {
                        inherits && c.calendar_type == Some(CalendarType::Global) && c.base_calendar_id.is_none() && c.id != calendar.id
                    }) {
                        ui.selectable_value(&mut calendar.base_calendar_id, Some(base.id.clone()), sam_domain::calendars::display_label(input, &base.id));
                    }
                })
.response
.labelled_by(label.id);
        });
    }
    let base = calendar.base_calendar_id.as_deref().and_then(|id| input.calendar_by_id(id));
    if let Some(base) = base {
        if let Ok(resolved) = sam_domain::calendars::resolve(calendar, base) {
            egui::CollapsingHeader::new(egui::RichText::new(trs(format!("Weekdays with base {}", sam_domain::calendars::display_label(input, &base.id)))).font(crate::theme::semibold(crate::theme::HEADING)))
.default_open(true)
.show(ui, |ui| {
                    crate::layout::table_grid("calendar-inherited").show(ui, |ui| {
                        for (index, day) in ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].iter().enumerate() {
                            let d = index as u32 + 1;
                            let own = calendar.working_weekdays.contains(&d) || calendar.weekday_intervals.contains_key(&d);
                            ui.label(format!("{day} ({})", if own { "own" } else { "from base" }));
                            ui.label(told(match resolved.weekday_intervals.get(&d) {
                                Some(shifts) if !shifts.is_empty() => shifts.iter().map(|[a, b]| format!("{a}-{b}")).collect::<Vec<_>>().join(", "),
                                _ => "nonworking".to_string(),
                            }));
                            ui.end_row();
                        }
                    });
                    let own: std::collections::BTreeSet<String> = calendar.exceptions.iter().filter_map(|v| DatedCalendarOverride::read(v).ok()).map(|o| o.date).collect();
                    let inherited = base.exceptions.iter().filter_map(|v| DatedCalendarOverride::read(v).ok()).filter(|o| !own.contains(&o.date)).count();
                    ui.small(trs(format!("{inherited} dated overrides follow the base.")));
                });
        }
    }
    crate::kit::rule(ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calendar(id: &str, kind: Option<CalendarType>) -> Calendar {
        let mut c = sam_commands::new_document("CAL-DESK", "Types", "2026-11-09 08:00").unwrap().input.calendar;
        c.id = id.into();
        c.calendar_type = kind;
        c
    }

    #[test]
    fn calendar_type_decides_which_pickers_offer_it() {
        let global = calendar("G", Some(CalendarType::Global));
        let project = calendar("P", Some(CalendarType::Project));
        let resource = calendar("R", Some(CalendarType::Resource));
        let legacy = calendar("L", None);
        assert!(serves_activities(&global) && serves_resources(&global));
        assert!(serves_activities(&project) && !serves_resources(&project));
        assert!(!serves_activities(&resource) && serves_resources(&resource));
        assert!(serves_activities(&legacy) && serves_resources(&legacy));
        assert_eq!(type_label(&legacy), "Unclassified");
        assert_eq!(type_label(&resource), "Resource");
    }

    #[test]
    fn weekly_hours_and_default_column_are_worded() {
        let week = Ok(WeeklyHours { minutes: [480, 480, 480, 480, 450, 0, 0] });
        let line = weekly_hours_line(&week);
        assert!(line.contains("Mon 8, Tue 8, Wed 8, Thu 8, Fri 7.5, Sat 0, Sun 0"), "{line}");
        assert!(line.contains("Total 39.5 hours"), "{line}");
        assert!(weekly_hours_line(&Err("Shift 17:00-08:00 does not finish after it starts".into())).starts_with("Weekly hours not counted"));
        let mut row = sam_commands::in_use::CalendarUse { id: "C".into(), project_default: true, new_activity_default: false, activities: 0, resources: 0, based_on_it: 0 };
        assert_eq!(default_text(&row), "Project");
        row.new_activity_default = true;
        assert_eq!(default_text(&row), "Project and new activities");
        row.project_default = false;
        assert_eq!(default_text(&row), "New activities");
        assert!(row.in_use());
    }

    #[test]
    fn type_problem_names_the_refusal_before_apply() {
        let mut doc = sam_commands::new_document("CAL-DESK", "Types", "2026-11-09 08:00").unwrap();
        let mut base = calendar("G", Some(CalendarType::Global));
        base.working_weekdays = vec![1, 2, 3, 4, 5];
        let mut child = calendar("C", Some(CalendarType::Project));
        child.base_calendar_id = Some("G".into());
        doc.input.additional_calendars = vec![base.clone(), child.clone()];
        // A Global calendar with a dependent may not become a Project calendar.
        let mut draft = base.clone();
        draft.calendar_type = Some(CalendarType::Project);
        let message = type_problem(&draft, false, &doc.input, &[]).unwrap();
        assert!(message.contains("Calendars based on this one: C"), "{message}");
        // The default calendar may not become a Resource calendar.
        let mut default = doc.input.calendar.clone();
        default.calendar_type = Some(CalendarType::Resource);
        assert!(type_problem(&default, false, &doc.input, &[]).unwrap().contains("default"));
        // A clean Project calendar has no problem; adding skips use checks.
        assert!(type_problem(&child, false, &doc.input, &[]).is_none());
        assert!(type_problem(&default, true, &doc.input, &[]).is_none());
    }
}
