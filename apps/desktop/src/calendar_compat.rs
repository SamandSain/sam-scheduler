//! > Used By..., Add's "Select Calendar To Copy From"): the list window (Global / Resource / Project, the calendar
//! grid, Add, Delete, Modify..., Used By..., To Global, To Shared, To Personal, Close) and the Modify... window
//! (Total or Detailed work hours/day, the month grid with Work, Nonwork and Standard, Workweek..., Time Periods, the
//! inherited Global calendar, OK and Cancel). Every change is a draft of one `Calendar`; OK and the To buttons send
//! the same `CalendarUpdate` / `AddCalendar` / `DeleteCalendar` commands as before, so the reviewed save routes and
//! the calendar engine are untouched. Date edits are SAM's dated overrides (`DatedCalendarOverride`).
use sam_ui_kit::shown_calendar;
use crate::lang::{told, tr, trs};
use crate::calendar_dialog::CopyInfo;
use crate::grid_role::GridRole;
use crate::theme::HintResponse;
use chrono::{Datelike, NaiveDate};
use eframe::egui;
use sam_commands::Command;
use sam_domain::calendars::CalendarType;
use sam_domain::schedule::{Calendar, DatedCalendarOverride, ProjectSnapshot};
use sam_domain::workspace::ProjectDocument;
use std::collections::BTreeSet;

/// The three radio buttons of the list window.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Global,
    Resource,
    Project,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Global => "Global",
            Kind::Resource => "Resource",
            Kind::Project => "Project",
        }
    }
    /// The type a new or listed calendar of this radio has. Global also lists unclassified calendars.
    fn calendar_type(self) -> CalendarType {
        match self {
            Kind::Global => CalendarType::Global,
            Kind::Resource => CalendarType::Resource,
            Kind::Project => CalendarType::Project,
        }
    }
    pub(crate) fn of(calendar: &Calendar) -> Kind {
        match calendar.calendar_type {
            Some(CalendarType::Resource) => Kind::Resource,
            Some(CalendarType::Project) => Kind::Project,
            _ => Kind::Global,
        }
    }
    fn lists(self, calendar: &Calendar) -> bool {
        Kind::of(calendar) == self
    }
}

/// Which window of the standard Calendars family is showing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum View {
    #[default]
    List,
    Modify,
    /// Calendar Weekly Hours: the draft hours of Sunday to Saturday.
    Workweek([u32; 7]),
    /// Hours per Time Period: hours per day, week, month and year.
    TimePeriods([f64; 4]),
    UsedBy,
    /// Select Calendar To Copy From (Add): the chosen Global calendar.
    CopyFrom(Option<String>),
    ConfirmDelete,
}

#[derive(Debug, Default)]
pub struct State {
    pub view: View,
    pub kind: Kind,
    started: bool,
    /// Detailed work hours/day instead of Total work hours/day.
    pub detailed: bool,
    /// The month shown: year and month number.
    pub month: Option<(i32, u32)>,
    pub selected: BTreeSet<NaiveDate>,
    anchor: Option<NaiveDate>,
    /// The calendar the Modify... window was opened on (restored by Cancel).
    editing: String,
    pub error: Option<String>,
    /// A command was sent from Modify... or Delete; once it is stored (after its review) the window returns to the list.
    after_command: bool,
    /// Display: Calendars > Find: the text being looked for (None: no Find open) and the match last shown.
    find: Option<String>,
    found: usize,
    /// A Display menu item that opens SAM's shared window (Print Preview: the print window; Table Font and Row: the
    /// layout window); the dialog closes and the command runs.
    pub launch: Option<crate::menus::Cmd>,
    /// The window opened with no project (Enterprise > Calendars before a project): The standard behaviour greys the Project radio.
    pub catalog: bool,
    /// Calendar Used By shows Resources (else Projects, the standard first choice).
    pub used_by_resources: bool,
}

impl State {
    /// A Modify window already open on the draft, for the tests and for a draft that must not be lost.
    pub fn modifying(calendar: &Calendar) -> Self {
        Self { view: View::Modify, kind: Kind::of(calendar), started: true, editing: calendar.id.clone(), ..Self::default() }
    }
}

// ---- Pure calendar helpers (tested below) ----------------------------------------------------------------------

/// `c` with its base calendar applied (its own weekdays and dated overrides win).
pub(crate) fn resolved(input: &ProjectSnapshot, c: &Calendar) -> Calendar {
    match c.base_calendar_id.as_deref().and_then(|b| input.calendar_by_id(b)) {
        Some(base) => sam_domain::calendars::resolve(c, base).unwrap_or_else(|_| c.clone()),
        None => c.clone(),
    }
}

fn minutes_of(text: &str) -> u32 {
    text.split_once(':').and_then(|(h, m)| Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)).unwrap_or(0)
}

pub(crate) fn shift_minutes(shifts: &[[String; 2]]) -> u32 {
    shifts.iter().map(|[s, f]| minutes_of(f).saturating_sub(minutes_of(s))).sum()
}

fn date_text(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// The shifts a date works in `resolved` (a calendar with its base applied): its dated override, else its weekday's.
pub(crate) fn effective_shifts(resolved: &Calendar, date: NaiveDate) -> Vec<[String; 2]> {
    let text = date_text(date);
    for value in &resolved.exceptions {
        if let Ok(item) = DatedCalendarOverride::read(value)
            && item.date == text
        {
            return item.work_intervals;
        }
    }
    weekday_shifts(resolved, date.weekday().number_from_monday())
}

fn weekday_shifts(resolved: &Calendar, day: u32) -> Vec<[String; 2]> {
    if resolved.working_weekdays.contains(&day) {
        resolved.weekday_intervals.get(&day).unwrap_or(&resolved.work_intervals).clone()
    } else {
        Vec::new()
    }
}

/// The reason the saved route would refuse this draft (CalendarUpdate's own rule family), or None.
pub(crate) fn draft_problem(calendar: &Calendar) -> Option<String> {
    let mut known = calendar.clone();
    known.exceptions.retain(|v| DatedCalendarOverride::read(v).is_ok());
    sam_commands::calendars::validate_catalog_definition(&known).err().map(|e| e.to_string())
}

/// Whether the draft itself (not its base) overrides this date.
pub(crate) fn has_own_override(calendar: &Calendar, date: NaiveDate) -> bool {
    let text = date_text(date);
    calendar.exceptions.iter().any(|v| DatedCalendarOverride::read(v).is_ok_and(|o| o.date == text))
}

pub(crate) fn set_override(calendar: &mut Calendar, date: NaiveDate, shifts: Vec<[String; 2]>) {
    let text = date_text(date);
    clear_override(calendar, date);
    calendar.exceptions.push(serde_json::to_value(DatedCalendarOverride::new(text, shifts)).expect("serializable override"));
}

pub(crate) fn clear_override(calendar: &mut Calendar, date: NaiveDate) {
    let text = date_text(date);
    calendar.exceptions.retain(|v| !DatedCalendarOverride::read(v).is_ok_and(|o| o.date == text));
}

/// One shift of `hours` whole hours that starts where `like` starts (08:00 when it has no shift), moved earlier when
/// it would run past midnight. SAM's shifts are whole hours (HH:00).
pub(crate) fn hours_shift(like: &[[String; 2]], hours: u32) -> Result<Vec<[String; 2]>, String> {
    if hours == 0 {
        return Ok(Vec::new());
    }
    if hours > 24 {
        return Err("A day has at most 24 hours.".into());
    }
    let start = like.first().map_or(8, |[s, _]| minutes_of(s) / 60).min(24 - hours);
    Ok(vec![[format!("{start:02}:00"), format!("{:02}:00", start + hours)]])
}

/// Work on a date. A nonworking date gets the shifts of the calendar's usual working day.
pub(crate) fn mark_work(calendar: &mut Calendar, resolved: &Calendar, date: NaiveDate) {
    if shift_minutes(&effective_shifts(resolved, date)) > 0 {
        return;
    }
    let usual = if !resolved.work_intervals.is_empty() && shift_minutes(&resolved.work_intervals) > 0 {
        resolved.work_intervals.clone()
    } else {
        (1..=7).map(|d| weekday_shifts(resolved, d)).find(|s| shift_minutes(s) > 0).unwrap_or_else(|| vec![["08:00".into(), "16:00".into()]])
    };
    set_override(calendar, date, usual);
}

/// A nonwork date: a dated override with no hours.
pub(crate) fn mark_nonwork(calendar: &mut Calendar, resolved: &Calendar, date: NaiveDate) {
    if shift_minutes(&effective_shifts(resolved, date)) == 0 && !has_own_override(calendar, date) {
        return;
    }
    set_override(calendar, date, Vec::new());
}

/// Hours on a date (Total work hours/day).
pub(crate) fn set_day_hours(calendar: &mut Calendar, resolved: &Calendar, date: NaiveDate, hours: u32) -> Result<(), String> {
    let like = effective_shifts(resolved, date);
    let shifts = hours_shift(&like, hours)?;
    set_override(calendar, date, shifts);
    Ok(())
}

/// Hours on every such weekday (Workweek...). Zero makes the weekday nonworking, with an explicit empty entry when a
/// base calendar would otherwise supply its hours.
pub(crate) fn set_weekday_hours(calendar: &mut Calendar, resolved: &Calendar, day: u32, hours: u32) -> Result<(), String> {
    if !(1..=7).contains(&day) {
        return Err("Weekday must be 1 to 7.".into());
    }
    let like = weekday_shifts(resolved, day);
    let shifts = hours_shift(&like, hours)?;
    calendar.working_weekdays.retain(|d| *d != day);
    if shifts.is_empty() {
        calendar.weekday_intervals.remove(&day);
        if calendar.base_calendar_id.is_some() {
            calendar.weekday_intervals.insert(day, Vec::new());
        }
    } else {
        calendar.working_weekdays.push(day);
        calendar.working_weekdays.sort_unstable();
        calendar.weekday_intervals.insert(day, shifts);
    }
    Ok(())
}

/// Hours per weekday, Sunday first (the order of the standard Calendar Weekly Hours window).
pub(crate) fn weekday_hours_sunday_first(resolved: &Calendar) -> [u32; 7] {
    let mut out = [0u32; 7];
    for (slot, day) in [7u32, 1, 2, 3, 4, 5, 6].into_iter().enumerate() {
        out[slot] = shift_minutes(&weekday_shifts(resolved, day)).div_ceil(60);
    }
    out
}

fn month_start(year: i32, month: u32) -> NaiveDate {
    shown_calendar::day(year, month, 1).unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).expect("valid date"))
}

fn month_name(month: u32) -> &'static str {
    shown_calendar::month_name(month, true)
}

fn shift_month(year: i32, month: u32, by: i32) -> (i32, u32) {
    let index = year * 12 + month as i32 - 1 + by;
    (index.div_euclid(12), index.rem_euclid(12) as u32 + 1)
}

// ---- The windows -----------------------------------------------------------------------------------------------

fn unchanged(doc: &ProjectDocument, calendar: &Calendar) -> bool {
    doc.input.calendar_by_id(&calendar.id).is_some_and(|c| serde_json::to_value(c).ok() == serde_json::to_value(calendar).ok())
}

pub fn show(
    ui: &mut egui::Ui,
    calendar: &mut Calendar,
    imported: bool,
    adding: &mut bool,
    doc: &ProjectDocument,
    copy: &mut CopyInfo,
    compat: &mut State,
) -> (Option<Command>, bool) {
    crate::kit::set_width(ui, 650.);
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    if !compat.started {
        compat.started = true;
        compat.kind = Kind::of(calendar);
    }
    if std::mem::take(&mut compat.after_command) {
        let stored = unchanged(doc, calendar);
        let gone = doc.input.calendar_by_id(&calendar.id).is_none();
        if (compat.view == View::Modify && stored) || (compat.view == View::ConfirmDelete && gone) {
            if gone {
                *calendar = doc.input.calendar.clone();
            }
            *adding = false;
            compat.view = View::List;
        }
    }
    // The list shows the stored calendar: To Global and the other buttons change it, and OK stores the draft.
    if compat.view == View::List && !*adding && let Some(stored) = doc.input.calendar_by_id(&calendar.id) && !unchanged(doc, calendar) {
        *calendar = stored.clone();
    }
    let (command, close) = match compat.view.clone() {
        View::List => list(ui, calendar, adding, doc, copy, compat),
        View::Modify => modify(ui, calendar, imported, adding, doc, copy, compat),
        View::Workweek(hours) => (workweek(ui, calendar, doc, compat, hours), false),
        View::TimePeriods(hours) => (time_periods(ui, calendar, compat, hours), false),
        View::UsedBy => (used_by(ui, calendar, doc, compat), false),
        View::CopyFrom(chosen) => (copy_from(ui, calendar, adding, doc, copy, compat, chosen), false),
        View::ConfirmDelete => confirm_delete(ui, calendar, doc, compat),
    };
    compat.after_command = command.is_some();
    (command, close)
}

/// The list shows one type at a time. When the project has calendars of the other types, say so and where they are
/// (an imported project's Global calendars stay in the project until the person chooses Global).
pub(crate) fn other_kinds_note(input: &ProjectSnapshot, shown: Kind) -> Option<String> {
    let parts: Vec<String> = [Kind::Global, Kind::Resource, Kind::Project]
.into_iter()
.filter(|k| *k != shown)
.filter_map(|k| {
            let n = input.calendars().filter(|c| k.lists(c)).count();
            (n > 0).then(|| format!("{n} {}", k.word()))
        })
.collect();
    (!parts.is_empty()).then(|| format!("This project also has {} calendar(s). Choose the type above to see them.", parts.join(", ")))
}

/// The standard Calendars window.
fn list(ui: &mut egui::Ui, calendar: &mut Calendar, adding: &mut bool, doc: &ProjectDocument, copy: &mut CopyInfo, compat: &mut State) -> (Option<Command>, bool) {
    let input = &doc.input;
    crate::theme::heading(ui, "Calendars");
    crate::kit::row(ui, |ui| {
        for kind in [Kind::Global, Kind::Resource, Kind::Project] {
            let pick = ui.add_enabled(!(compat.catalog && kind == Kind::Project), egui::RadioButton::new(compat.kind == kind, told(kind.word())));
            if pick.clicked() {
                compat.kind = kind;
            }
        }
        ui.add_space(crate::layout::SP_XL);
        crate::kit::display_menu(ui, "Display: Calendars", |ui| {
            // The 25.12 release's menu: Find, Find Next (off until a Find is open), Print Preview, Table Font and Row.
            if ui.add(crate::kit::cmd("Find").shortcut_text(crate::menus::key_label("Ctrl+F"))).clicked() {
                compat.find.get_or_insert_with(String::new);
                ui.close();
            }
            if ui.add_enabled(compat.find.as_ref().is_some_and(|f| !f.is_empty()), crate::kit::cmd("Find Next").shortcut_text(crate::menus::key_label("F3"))).clicked() {
                compat.found += 1;
                ui.close();
            }
            if ui.add(crate::kit::cmd("Print Preview")).clicked() {
                compat.launch = Some(crate::menus::Cmd::Print);
                ui.close();
            }
            if ui.add(crate::kit::cmd("Table Font and Row...")).clicked() {
                compat.launch = Some(crate::menus::Cmd::Layouts);
                ui.close();
            }
        });
    });
    let listed: Vec<&Calendar> = input.calendars().filter(|c| compat.kind.lists(c)).collect();
    if !compat.catalog && let Some(note) = other_kinds_note(input, compat.kind) {
        ui.small(told(note));
    }
    if let Some(text) = &mut compat.find {
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("Find"));
            ui.text_edit_singleline(text).labelled_by(label.id);
            if ui.add(crate::kit::cmd("Close Find")).clicked() {
                text.clear();
            }
        });
        let needle = text.to_uppercase();
        let hits: Vec<&&Calendar> = listed.iter().filter(|c| !needle.is_empty() && c.id.to_uppercase().contains(&needle) || sam_domain::calendars::display_name(&c.id).to_uppercase().contains(&needle)).collect();
        if let Some(hit) = hits.get(compat.found % hits.len().max(1)) && calendar.id != hit.id {
            *calendar = (***hit).clone();
        }
        ui.small(trs(format!("{} found", hits.len())));
    }

    let selected_here = listed.iter().any(|c| c.id == calendar.id);
    let default_here = calendar.id == input.calendar.id;
    let mut command = None;
    let mut close = false;
    // The standard Calendars window: the list on the left and one column of buttons right of it, Close,
    // sweep: SAM had them in a row under the list, Close at the foot and Help in the frame).
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            crate::kit::set_width(ui, 470.);
            // r18 (window rule 3): a framed list of fixed height, one note under its headings (there were two).
            crate::layout::group_frame(ui).show(ui, |ui| {
            crate::kit::set_min_size(ui, egui::vec2(456., 220.));
            egui::ScrollArea::vertical().id_salt("calendar-list").max_height(220.).auto_shrink([false, false]).show(ui, |ui| {
                let _rows = crate::kit::ListRows::begin(ui);
                crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("calendar-list-grid").striped(true).num_columns(3).min_col_width(80.).show(ui, |ui| {
                    crate::theme::strong(ui, tr("Calendar Name"));
                    crate::theme::strong(ui, tr("Default"));
                    ui.end_row();
                    for c in &listed {
                        let shown = sam_domain::calendars::display_label(input, &c.id);
                        let name = if c.personal { format!("{shown}  (personal)") } else { shown };
                        if crate::file_grid::cell(ui, c.id == calendar.id, name).clicked() && c.id != calendar.id {
                            *calendar = (**c).clone();
                        }
                        let mut is_default = c.id == input.calendar.id;
                        ui.add_enabled(false, egui::Checkbox::without_text(&mut is_default)).accessible_name(trs(format!("{} Default", sam_domain::calendars::display_label(input, &c.id))));
                        ui.end_row();
                    }
                // The standard list is a grid control; the screen dump found none.
                })).as_grid(ui, "Calendars");
                if listed.is_empty() {
                    crate::file_grid::empty_note(ui, &format!("There are no {} calendars to show here. Choose another view from the Display menu, or press Add to create one.", compat.kind.word().to_lowercase()));
                }
            });
            });
        });
        ui.vertical(|ui| {
            use crate::compat_dictionary::column_button as button;
            close = button(ui, true, crate::kit::cmd("Close")).clicked();
            if button(ui, true, crate::kit::cmd("Add")).clicked() {
                compat.view = View::CopyFrom(None);
            }
            let deletable = selected_here && !default_here;
            if button(ui, deletable, crate::kit::cmd("Delete")).with_disabled_hint("Select a calendar other than the project's default calendar.").clicked() {
                compat.view = View::ConfirmDelete;
            }
            if button(ui, selected_here, crate::kit::cmd("Modify...")).clicked() {
                compat.view = View::Modify;
                compat.editing = calendar.id.clone();
                compat.error = None;
                compat.selected.clear();
                compat.anchor = None;
                compat.month = None;
            }
            if button(ui, selected_here, crate::kit::cmd("Used By...")).clicked() {
                compat.view = View::UsedBy;
                compat.used_by_resources = false;
            }
            // The standard To Global, To Shared and To Personal: a project calendar becomes global, a personal resource calendar
            // shared again, a shared one a resource's own. Each is the same type or personal edit Modify... makes.
            let project = selected_here && calendar.calendar_type == Some(CalendarType::Project);
            let resource = selected_here && calendar.calendar_type == Some(CalendarType::Resource);
            let mut change = |edit: &dyn Fn(&mut Calendar)| {
                let mut next = calendar.clone();
                edit(&mut next);
                command = Some(Command::CalendarUpdate { calendar: next });
            };
            if button(ui, project, crate::kit::cmd("To Global")).clicked() {
                change(&|c| c.calendar_type = Some(CalendarType::Global));
            }
            if button(ui, resource && calendar.personal, crate::kit::cmd("To Shared")).clicked() {
                change(&|c| c.personal = false);
            }
            if button(ui, resource && !calendar.personal, crate::kit::cmd("To Personal")).clicked() {
                change(&|c| c.personal = true);
            }
            crate::dialog_help::column_button(ui, "dlg-calendars", crate::compat_dictionary::COLUMN_BUTTON);
        });
    });
    crate::dialog_help::topic_text(ui, "dlg-calendars");
    // The standard list shows no usage counts or notes: Used By... lists the uses.
    if let Some(error) = &compat.error {
        ui.colored_label(crate::theme::CRITICAL, told(error));
    }
    ui.add_space(crate::layout::SP_XS);
    crate::calendar_dialog::calendars_in_use_table(ui, doc);
    *adding = false;
    let _ = copy;
    (command, close)
}

/// Add: Select Calendar To Copy From (Display: Global Calendars).
fn copy_from(
    ui: &mut egui::Ui,
    calendar: &mut Calendar,
    adding: &mut bool,
    doc: &ProjectDocument,
    copy: &mut CopyInfo,
    compat: &mut State,
    chosen: Option<String>,
) -> Option<Command> {
    let input = &doc.input;
    crate::theme::heading(ui, "Select Calendar To Copy From");
    crate::theme::strong(ui, tr("Display: Global Calendars"));
    let mut chosen = chosen.or_else(|| input.calendars().find(|c| Kind::Global.lists(c) && c.id == calendar.id).map(|c| c.id.clone()));
    egui::ScrollArea::vertical().id_salt("calendar-copy-from").max_height(220.).auto_shrink([false, true]).show(ui, |ui| {
        for c in input.calendars().filter(|c| Kind::Global.lists(c)) {
            if crate::file_grid::row(ui, chosen.as_deref() == Some(c.id.as_str()), &sam_domain::calendars::display_label(input, &c.id)).clicked() {
                chosen = Some(c.id.clone());
            }
        }
    });
    compat.view = View::CopyFrom(chosen.clone());
    ui.add_space(crate::layout::SP_MD);
    crate::kit::rule(ui);
    let (mut select, mut cancel) = (false, false);
    crate::kit::row(ui, |ui| {
        select = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Select"), |ui: &mut eframe::egui::Ui| ui.add_enabled(chosen.is_some(), crate::kit::cmd("Select"))).clicked();
        cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
    });
    if cancel {
        compat.view = View::List;
    } else if select && let Some(id) = chosen && let Some(source) = input.calendar_by_id(&id) {
        let mut next = source.clone();
        let before = next.exceptions.len();
        next.exceptions.retain(|v| DatedCalendarOverride::read(v).is_ok());
        copy.source = id;
        copy.excluded = before - next.exceptions.len();
        next.id.clear();
        // The new calendar is of the type the list shows (the standard behaviour adds to the list that is open). r28 walk E1: the Global list's
        // new calendar is a Global one too; it kept a copied unclassified calendar's type and read "Unclassified".
        next.calendar_type = Some(compat.kind.calendar_type());
        next.personal = false;
        next.base_calendar_id = None;
        *calendar = next;
        *adding = true;
        compat.editing = copy.source.clone();
        compat.view = View::Modify;
        compat.error = None;
        compat.selected.clear();
        compat.month = None;
    }
    None
}

/// Delete: The standard confirmation, with Select Replacement Calendar when the calendar is in use.
fn confirm_delete(ui: &mut egui::Ui, calendar: &mut Calendar, doc: &ProjectDocument, compat: &mut State) -> (Option<Command>, bool) {
    let input = &doc.input;
    crate::theme::heading(ui, "Delete Calendar");
    let rows = sam_commands::calendars::used_by(doc, &calendar.id);
    let unknown = calendar.exceptions.iter().any(|v| DatedCalendarOverride::read(v).is_err());
    let mut command = None;
    if rows.is_empty() {
        ui.label(trs(format!("Delete calendar {}?", sam_domain::calendars::display_label(input, &calendar.id))));
        if unknown {
            ui.colored_label(crate::theme::CRITICAL, tr("This calendar holds records SAM does not recognize, so it cannot be deleted."));
        }
        ui.add_space(crate::layout::SP_MD);
        crate::kit::rule(ui);
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(!unknown, crate::kit::cmd("Yes")).clicked() {
                command = Some(Command::DeleteCalendar { id: calendar.id.clone() });
            }
            if ui.add(crate::kit::cmd("No")).clicked() {
                compat.view = View::List;
            }
        });
    } else {
        ui.label(trs(format!("Calendar {} is in use. Choose the calendar that takes over its uses; the calendar is then deleted.", sam_domain::calendars::display_label(input, &calendar.id))));
        crate::calendar_dialog::show_usage(ui, &rows);
        // The standard behaviour refuses to delete a calendar in use without a replacement (UI-03): say so, with the rule's own words.
        if let Err(reason) = sam_commands::replacement::calendar_without_replacement(doc, &calendar.id) {
            ui.small(told(reason));
        }
        let others: Vec<(String, String)> = crate::replacement_ui::choices(input.calendars().map(|c| (c.id.as_str(), "")), &calendar.id)
.into_iter().map(|(id, _)| { let shown = sam_domain::calendars::display_label(input, &id); (id, shown) }).collect();
        let id = calendar.id.clone();
        let preset = crate::replacement_ui::Preset {
            label: "Link to Default Global Calendar",
            choice: sam_commands::replacement::default_global_calendar(doc),
            unavailable: "This project has no default global calendar: an imported project keeps the calendar its file marks as the default Global calendar, and SAM's own projects have none. Choose a replacement below.",
        };
        command = crate::replacement_ui::picker_with_preset(
            ui,
            "calendar",
            "Select Replacement Calendar",
            "Delete calendar and move its uses",
            &others,
            Some(preset),
            |to| sam_commands::replacement::calendar(doc, &id, to),
            |to, plan| Command::ReplaceCalendar { id: id.clone(), replacement: to.to_string(), resource_ids: plan.resource_ids.clone() },
);
        ui.add_space(crate::layout::SP_MD);
        crate::kit::rule(ui);
        if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
            compat.view = View::List;
        }
    }
    (command, false)
}

/// The rows of the standard Calendar Used By: with `resources` the resources whose calendar this is (Resource ID, Resource
/// Name), otherwise the projects that use it as their default or on an activity (Project ID, Project). A window opened
/// with no project (`catalog`) lists no projects: its document is the calendar catalog's, not a project.
pub(crate) fn used_by_rows(doc: &ProjectDocument, calendar_id: &str, resources: bool, catalog: bool) -> Vec<[String; 2]> {
    use sam_commands::calendars::UsageKind;
    let usage = sam_commands::calendars::used_by(doc, calendar_id);
    let mut rows: Vec<[String; 2]> = Vec::new();
    for u in usage {
        let row = match u.kind {
            UsageKind::Resource if resources => {
                let name = doc.resource_directory.iter().find(|r| r.id == u.id).map(|r| r.name.clone()).unwrap_or_default();
                [u.id.clone(), name]
            }
            UsageKind::ProjectDefault | UsageKind::Activity if !resources && !catalog => {
                let name = if u.project_id == doc.input.project.id { doc.name.clone() } else { String::new() };
                [u.project_id.clone(), name]
            }
            _ => continue,
        };
        if !rows.contains(&row) {
            rows.push(row);
        }
    }
    rows
}

/// The standard Calendar Used By: Projects or Resources, the list "Projects using
/// <calendar>" (or "Resources using <calendar>") and Help and Close at the foot.
fn used_by(ui: &mut egui::Ui, calendar: &Calendar, doc: &ProjectDocument, compat: &mut State) -> Option<Command> {
    crate::theme::heading(ui, "Calendar Used By");
    crate::kit::row(ui, |ui| {
        ui.radio_value(&mut compat.used_by_resources, false, tr("Projects"));
        ui.add_space(120.);
        ui.radio_value(&mut compat.used_by_resources, true, tr("Resources"));
    });
    let resources = compat.used_by_resources;
    let what = if resources { "Resources" } else { "Projects" };
    let rows = used_by_rows(doc, &calendar.id, resources, compat.catalog);
    crate::layout::group_frame(ui).show(ui, |ui| {
        crate::kit::set_min_size(ui, egui::vec2(320., 200.));
        crate::theme::strong(ui, trs(format!("{what} using {}", sam_domain::calendars::display_label(&doc.input, &calendar.id))));
        egui::ScrollArea::vertical().id_salt("calendar-used-by").max_height(180.).show(ui, |ui| {
            let _rows = crate::kit::ListRows::begin(ui);
            crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("calendar-used-by-rows").striped(true).num_columns(2).min_col_width(100.).show(ui, |ui| {
                let header = if resources { ["Resource ID", "Resource Name"] } else { ["Project ID", "Project"] };
                for title in header {
                    crate::theme::strong(ui, told(title));
                }
                ui.end_row();
                for [id, name] in &rows {
                    ui.label(id);
                    ui.label(name);
                    ui.end_row();
                }
            })).as_grid(ui, "Calendar Used By");
        });
    });
    ui.add_space(crate::layout::SP_SM);
    // dialog sweep: SAM had Close alone and the frame's Help in its column).
    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
        if crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(egui::vec2(89., 25.))).clicked() {
            compat.view = View::List;
        }
        crate::dialog_help::column_button(ui, "dlg-calendars", egui::vec2(89., 25.));
    });
    crate::dialog_help::topic_text(ui, "dlg-calendars");
    None
}

/// Whole hours typed in a Calendar Weekly Hours box ("8", "8.0" or "8h"), 0 to 24.
fn whole_hours(text: &str) -> Option<u32> {
    let t = text.trim();
    let t = t.strip_suffix(['h', 'H']).unwrap_or(t).trim();
    let v: f64 = t.parse().ok()?;
    (v.fract() == 0. && (0. ..=24.).contains(&v)).then_some(v as u32)
}

/// spinner). The typed text stays while it is not whole hours; a valid entry becomes the day's hours at once.
/// Returns whether the box holds whole hours.
fn day_hours_box(ui: &mut egui::Ui, slot: usize, value: &mut u32, label: egui::Id) -> bool {
    let key = ui.make_persistent_id(("calendar-weekly-hours", slot));
    let mut text = ui
.data(|d| d.get_temp::<(String, u32)>(key))
.filter(|(_, v)| v == value)
.map_or_else(|| value.to_string(), |(t, _)| t);
    ui.add(egui::TextEdit::singleline(&mut text).desired_width(44.)).labelled_by(label);
    let parsed = whole_hours(&text);
    if let Some(hours) = parsed {
        *value = hours;
    }
    ui.data_mut(|d| d.insert_temp(key, (text, *value)));
    parsed.is_some()
}

/// Calendar Weekly Hours.
fn workweek(ui: &mut egui::Ui, calendar: &mut Calendar, doc: &ProjectDocument, compat: &mut State, mut hours: [u32; 7]) -> Option<Command> {
    crate::theme::heading(ui, "Calendar Weekly Hours");
    let mut valid = true;
    crate::kit::row(ui, |ui| {
        for (slot, name) in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"].into_iter().enumerate() {
            ui.vertical(|ui| {
                let label = ui.label(told(name));
                valid &= day_hours_box(ui, slot, &mut hours[slot], label.id);
            });
        }
    });
    compat.view = View::Workweek(hours);
    let total: u32 = hours.iter().sum();
    ui.small(trs(format!("Total {total} hours")));
    if let Some(error) = &compat.error {
        ui.colored_label(crate::theme::CRITICAL, told(error));
    }
    // The standard column, the dialog frame's; the frame adds Help
    //.
    {
        let ok = crate::dialogs::column_button(ui, crate::theme::primary_button("OK")).clicked();
        if ok && !valid {
            compat.error = Some("Enter whole hours from 0 to 24 for each day.".into());
        } else if ok {
            let base = resolved(&doc.input, calendar);
            let current = weekday_hours_sunday_first(&base);
            let mut draft = calendar.clone();
            let mut result = Ok(());
            for (slot, day) in [7u32, 1, 2, 3, 4, 5, 6].into_iter().enumerate() {
                if hours[slot] != current[slot] {
                    result = result.and_then(|()| set_weekday_hours(&mut draft, &base, day, hours[slot]));
                }
            }
            match result.and_then(|()| draft_problem(&draft).map_or(Ok(()), Err)) {
                Ok(()) => {
                    *calendar = draft;
                    compat.error = None;
                    compat.view = View::Modify;
                }
                Err(error) => compat.error = Some(error),
            }
        }
        if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
            compat.error = None;
            compat.view = View::Modify;
        }
    }
    None
}

/// Hours per Time Period.
fn time_periods(ui: &mut egui::Ui, calendar: &mut Calendar, compat: &mut State, mut hours: [f64; 4]) -> Option<Command> {
    crate::theme::heading(ui, "Hours per Time Period");
    crate::layout::form_grid("calendar-time-periods").show(ui, |ui| {
        for (slot, name) in ["Hours per Day", "Hours per Week", "Hours per Month", "Hours per Year"].into_iter().enumerate() {
            let label = ui.label(told(name));
            ui.add(egui::DragValue::new(&mut hours[slot]).speed(0.25).range(0.0..=8784.0).max_decimals(2)).labelled_by(label.id);
            ui.end_row();
        }
    });
    compat.view = View::TimePeriods(hours);
    // OK and Cancel in the dialog frame's column, where the standard behaviour keeps a window's commands; the frame adds Help.
    {
        if crate::dialogs::column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(hours.iter().all(|h| *h > 0.), crate::theme::main_button("OK", hours.iter().all(|h| *h > 0.)))).clicked() {
            let to = |h: f64| sam_domain::schedule::Hours::from_minutes((h * 60.0).round().clamp(1.0, f64::from(u32::MAX)) as u32);
            calendar.hours_per_day = to(hours[0]);
            calendar.hours_per_week = to(hours[1]);
            calendar.hours_per_month = to(hours[2]);
            calendar.hours_per_year = to(hours[3]);
            compat.view = View::Modify;
        }
        if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
            compat.view = View::Modify;
        }
    }
    None
}

/// The standard Modify... window for one calendar.
fn modify(
    ui: &mut egui::Ui,
    calendar: &mut Calendar,
    imported: bool,
    adding: &mut bool,
    doc: &ProjectDocument,
    copy: &mut CopyInfo,
    compat: &mut State,
) -> (Option<Command>, bool) {
    let input = &doc.input;
    let title = if *adding { "New Calendar".to_string() } else { format!("{} Calendar: {}", Kind::of(calendar).word(), sam_domain::calendars::display_label(input, &calendar.id)) };
    crate::theme::heading(ui, title);
    crate::calendar_dialog::settings_notices(ui, calendar, imported);
    let height = (ui.ctx().content_rect().height() - ui.min_rect().height() - 150.).max(100.);
    let mut command = None;
    let mut back = false;
    egui::ScrollArea::vertical().id_salt("calendar-modify").max_height(height).auto_shrink([false, true])
.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).show(ui, |ui| {
        if *adding {
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("New Calendar ID"));
                ui.text_edit_singleline(&mut calendar.id).labelled_by(label.id);
            });
            ui.small(trs(format!("Copied from {}. Enter a unique ID; OK adds without assigning activities.", copy.source)));
            if copy.excluded > 0 {
                ui.colored_label(crate::theme::NEGATIVE_FLOAT, trs(format!("{} unrecognized records not copied. The original calendar and source remain unchanged.", copy.excluded)));
            }
        }
        crate::kit::row(ui, |ui| {
            ui.radio_value(&mut compat.detailed, false, tr("Total work hours/day"));
            ui.radio_value(&mut compat.detailed, true, tr("Detailed work hours/day"));
        });
        month_grid(ui, calendar, input, compat);
        day_panel(ui, calendar, input, compat);
        ui.add_space(crate::layout::SP_XS);
        crate::kit::row(ui, |ui| {
            for (fill, text) in [(nonwork_fill(ui), "Nonwork day"), (exception_fill(), "Exception to the workweek")] {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(15., 15.), egui::Sense::hover());
                ui.painter().rect_filled(rect, 2., fill);
                ui.label(told(text));
            }
        });
        crate::kit::rule(ui);
        egui::CollapsingHeader::new(tr("Calendar settings")).default_open(true).show(ui, |ui| {
            crate::calendar_dialog::settings_form(ui, calendar, *adding, doc);
        });
        if let Some(error) = &compat.error {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
    });
    let problem = draft_problem(calendar);
    if let Some(problem) = &problem {
        ui.colored_label(crate::theme::CRITICAL, told(problem));
    }
    let blocked = problem.is_some() || (*adding && calendar.id.trim().is_empty()) || crate::calendar_dialog::type_problem(calendar, *adding, input, &doc.resource_directory).is_some();
    let (ok, cancel) = if problem.is_none() && *adding && calendar.id.trim().is_empty() {
        crate::dialogs::footer_why(ui, "OK", Some("Give the calendar an ID first, under Calendar settings."))
    } else {
        crate::dialogs::footer_enabled(ui, "OK", !blocked)
    };
    // The standard column: OK, Cancel, Help, then Work, Nonwork, Standard, Workweek...
    // Workweek... and Time Periods in a row under the month grid).
    crate::dialog_help::frame_column_button(ui, "dlg-calendars");
    day_buttons(ui, calendar, input, compat);
    if crate::dialogs::column_button(ui, crate::kit::cmd("Workweek...")).clicked() {
        let base = resolved(input, calendar);
        compat.view = View::Workweek(weekday_hours_sunday_first(&base));
        compat.error = None;
    }
    if crate::dialogs::column_button(ui, crate::kit::cmd("Time Periods")).clicked() {
        compat.view = View::TimePeriods([
            f64::from(calendar.hours_per_day.minutes()) / 60.,
            f64::from(calendar.hours_per_week.minutes()) / 60.,
            f64::from(calendar.hours_per_month.minutes()) / 60.,
            f64::from(calendar.hours_per_year.minutes()) / 60.,
        ]);
    }
    crate::dialog_help::topic_text(ui, "dlg-calendars");
    if cancel {
        back = true;
    } else if ok {
        command = Some(if *adding { Command::AddCalendar { calendar: calendar.clone() } } else { Command::CalendarUpdate { calendar: calendar.clone() } });
    }
    if back {
        // Cancel drops the draft and returns to the list.
        if let Some(original) = input.calendar_by_id(&compat.editing) {
            *calendar = original.clone();
        }
        *adding = false;
        compat.view = View::List;
        compat.error = None;
    }
    (command, false)
}

/// A nonwork day's fill: the theme's border grey (SAM draws its light look only).
fn nonwork_fill(_ui: &egui::Ui) -> egui::Color32 {
    crate::theme::BORDER
}

fn exception_fill() -> egui::Color32 {
    crate::theme::COPPER_TINT
}

/// The month's days with their hours. Click selects a date, Ctrl adds one, Shift extends the range.
fn month_grid(ui: &mut egui::Ui, calendar: &mut Calendar, input: &ProjectSnapshot, compat: &mut State) {
    if compat.month.is_none() {
        // no day chosen.
        let today = crate::date_picker::local_today();
        let (year, month, _) = shown_calendar::parts(today);
        compat.month = Some((year, month));
        if compat.selected.is_empty() {
            compat.selected.insert(today);
            compat.anchor = Some(today);
        }
    }
    let (year, month) = compat.month.unwrap_or((2026, 1));
    crate::kit::row(ui, |ui| {
        if ui.button("<").clicked() {
            compat.month = Some(shift_month(year, month, -1));
        }
        // The standard month caption is a button that picks the month to show.
        ui.menu_button(format!("{} {year}", month_name(month)), |ui| {
            for m in 1..=12 {
                if ui.button(told(month_name(m))).clicked() {
                    compat.month = Some((year, m));
                    ui.close();
                }
            }
        });
        if ui.button(">").clicked() {
            compat.month = Some(shift_month(year, month, 1));
        }
    });
    let base = resolved(input, calendar);
    let first = month_start(year, month);
    // The Persian week begins on Saturday.
    let persian = shown_calendar::is_persian();
    let lead = (first.weekday().num_days_from_sunday() + u32::from(persian)) % 7;
    egui::Grid::new("calendar-month").spacing([4., 4.]).show(ui, |ui| {
        let mut names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        if persian { names.rotate_right(1); }
        for name in names {
            let name = crate::lang::tr(name);
            ui.add_sized([52., 18.], egui::Label::new(egui::RichText::new(name).small().weak()));
        }
        ui.end_row();
        let modifiers = ui.input(|i| i.modifiers);
        for cell in 0..42u32 {
            let Some(date) = first.checked_add_signed(chrono::Duration::days(i64::from(cell) - i64::from(lead))) else { continue };
            let minutes = shift_minutes(&effective_shifts(&base, date));
            let (its_year, its_month, its_day) = shown_calendar::parts(date);
            let outside = its_month != month;
            let own = has_own_override(calendar, date);
            let mut text = egui::RichText::new(format!("{}\n{}", its_day, if minutes == 0 { "".to_string() } else { format!("{:.1}", f64::from(minutes) / 60.) }));
            if outside {
                text = text.weak();
            }
            let fill = if own { exception_fill() } else if minutes == 0 { nonwork_fill(ui) } else { egui::Color32::TRANSPARENT };
            let button = egui::Button::new(text).fill(fill).selected(compat.selected.contains(&date)).min_size(egui::vec2(52., 36.));
            let response = ui.add(button);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{}", date_text(date))));
            if response.clicked() {
                if modifiers.shift && let Some(anchor) = compat.anchor {
                    let (a, b) = if anchor <= date { (anchor, date) } else { (date, anchor) };
                    compat.selected.clear();
                    let mut d = a;
                    while d <= b {
                        compat.selected.insert(d);
                        d += chrono::Duration::days(1);
                    }
                } else if modifiers.command {
                    if !compat.selected.remove(&date) {
                        compat.selected.insert(date);
                    }
                    compat.anchor = Some(date);
                } else {
                    compat.selected.clear();
                    compat.selected.insert(date);
                    compat.anchor = Some(date);
                }
                if outside {
                    compat.month = Some((its_year, its_month));
                }
            }
            if cell % 7 == 6 {
                ui.end_row();
            }
        }
    });
}

/// The selected dates' hours (or shifts in Detailed mode) and the Work, Nonwork and Standard buttons.
/// The standard Work, Nonwork and Standard for the chosen days, in the dialog frame's column under Help.
fn day_buttons(ui: &mut egui::Ui, calendar: &mut Calendar, input: &ProjectSnapshot, compat: &State) {
    let dates: Vec<NaiveDate> = compat.selected.iter().copied().collect();
    let base = resolved(input, calendar);
    let any_own = dates.iter().any(|d| has_own_override(calendar, *d));
    let some = !dates.is_empty();
    if crate::dialogs::column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(some, crate::kit::cmd("Work"))).clicked() {
        for d in &dates {
            mark_work(calendar, &base, *d);
        }
    }
    if crate::dialogs::column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(some, crate::kit::cmd("Nonwork"))).clicked() {
        for d in &dates {
            mark_nonwork(calendar, &base, *d);
        }
    }
    if crate::dialogs::column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(any_own, crate::kit::cmd("Standard"))).clicked() {
        for d in &dates {
            clear_override(calendar, *d);
        }
    }
}

fn day_panel(ui: &mut egui::Ui, calendar: &mut Calendar, input: &ProjectSnapshot, compat: &mut State) {
    let dates: Vec<NaiveDate> = compat.selected.iter().copied().collect();
    let base = resolved(input, calendar);
    let Some(first) = dates.first().copied() else {
        if !compat.detailed {
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("Hours"));
                let mut none = 0.0_f64;
                ui.add(egui::DragValue::new(&mut none).speed(1.0).range(0.0..=24.0).fixed_decimals(1)).labelled_by(label.id);
            });
        }
        return;
    };
    let shifts = effective_shifts(&base, first);
    if !compat.detailed {
        let mut hours = f64::from(shift_minutes(&shifts)) / 60.;
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("Hours"));
            let response = ui.add(egui::DragValue::new(&mut hours).speed(1.0).range(0.0..=24.0).fixed_decimals(1)).labelled_by(label.id);
            if response.changed() {
                let whole = hours.round() as u32;
                compat.error = None;
                for d in &dates {
                    if let Err(error) = set_day_hours(calendar, &base, *d, whole) {
                        compat.error = Some(error);
                    }
                }
            }
        });
    } else {
        let mut edited = shifts.clone();
        let mut remove = None;
        crate::layout::table_grid("calendar-day-shifts").show(ui, |ui| {
            for (index, [start, finish]) in edited.iter_mut().enumerate() {
                let label = ui.label(trs(format!("Start {}", index + 1)));
                ui.add_sized([crate::layout::W_SHORT, ui.spacing().interact_size.y], egui::TextEdit::singleline(start)).labelled_by(label.id);
                let label = ui.label(trs(format!("Finish {}", index + 1)));
                ui.add_sized([crate::layout::W_SHORT, ui.spacing().interact_size.y], egui::TextEdit::singleline(finish)).labelled_by(label.id);
                if ui.button(trs(format!("Remove {}", index + 1))).clicked() {
                    remove = Some(index);
                }
                ui.end_row();
            }
        });
        if let Some(index) = remove {
            edited.remove(index);
        }
        if ui.add(crate::kit::cmd("Add hours")).clicked() {
            edited.push(["08:00".into(), "09:00".into()]);
        }
        if edited != shifts {
            for d in &dates {
                set_override(calendar, *d, edited.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weekday_calendar() -> Calendar {
        let mut c = sam_commands::new_document("CAL-COMPAT", "Month grid", "2026-11-09 08:00").unwrap().input.calendar;
        c.id = "G".into();
        c.working_weekdays = vec![1, 2, 3, 4, 5];
        c.work_intervals = vec![["08:00".into(), "16:00".into()]];
        c.weekday_intervals.clear();
        c.exceptions.clear();
        c
    }

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn nonwork_work_and_standard_are_dated_overrides_that_leave_the_workweek_alone() {
        let mut c = weekday_calendar();
        let base = c.clone();
        let monday = date("2026-11-16");
        let saturday = date("2026-11-21");
        mark_nonwork(&mut c, &base, monday);
        assert!(has_own_override(&c, monday));
        assert_eq!(shift_minutes(&effective_shifts(&resolved_alone(&c), monday)), 0);
        mark_work(&mut c, &base, saturday);
        assert_eq!(shift_minutes(&effective_shifts(&resolved_alone(&c), saturday)), 480);
        // Standard restores the workweek and removes the override record.
        clear_override(&mut c, monday);
        clear_override(&mut c, saturday);
        assert!(c.exceptions.is_empty());
        assert_eq!(c.working_weekdays, vec![1, 2, 3, 4, 5]);
        // A weekend day that is already off stays untouched by Nonwork.
        mark_nonwork(&mut c, &base, saturday);
        assert!(c.exceptions.is_empty());
        // One override per date, whatever is pressed twice.
        mark_nonwork(&mut c, &base, monday);
        set_day_hours(&mut c, &base, monday, 6).unwrap();
        assert_eq!(c.exceptions.len(), 1);
        assert_eq!(shift_minutes(&effective_shifts(&resolved_alone(&c), monday)), 360);
    }

    fn resolved_alone(c: &Calendar) -> Calendar {
        c.clone()
    }

    #[test]
    fn day_hours_keep_the_start_time_and_whole_hours() {
        let like = vec![["09:00".to_string(), "17:00".to_string()]];
        assert_eq!(hours_shift(&like, 6).unwrap(), vec![["09:00".to_string(), "15:00".to_string()]]);
        assert_eq!(hours_shift(&like, 0).unwrap(), Vec::<[String; 2]>::new());
        assert_eq!(hours_shift(&[], 8).unwrap(), vec![["08:00".to_string(), "16:00".to_string()]]);
        assert_eq!(hours_shift(&like, 24).unwrap(), vec![["00:00".to_string(), "24:00".to_string()]]);
        assert!(hours_shift(&like, 25).is_err());
    }

    #[test]
    fn workweek_hours_change_one_weekday_and_validate() {
        let mut c = weekday_calendar();
        let base = c.clone();
        assert_eq!(weekday_hours_sunday_first(&base), [0, 8, 8, 8, 8, 8, 0]);
        set_weekday_hours(&mut c, &base, 5, 4).unwrap();
        set_weekday_hours(&mut c, &base, 6, 8).unwrap();
        set_weekday_hours(&mut c, &base, 2, 0).unwrap();
        assert_eq!(c.working_weekdays, vec![1, 3, 4, 5, 6]);
        assert_eq!(weekday_hours_sunday_first(&c), [0, 8, 0, 8, 8, 4, 8]);
        assert_eq!(draft_problem(&c), None);
        // Friday's four hours start where the shared shift starts.
        assert_eq!(c.weekday_intervals[&5], vec![["08:00".to_string(), "12:00".to_string()]]);
    }

    #[test]
    fn a_derived_calendar_can_take_a_weekday_off_explicitly() {
        let mut doc = sam_commands::new_document("CAL-COMPAT", "Month grid", "2026-11-09 08:00").unwrap();
        let mut global = weekday_calendar();
        global.calendar_type = Some(CalendarType::Global);
        let mut project = weekday_calendar();
        project.id = "P".into();
        project.calendar_type = Some(CalendarType::Project);
        project.base_calendar_id = Some("G".into());
        project.working_weekdays.clear();
        project.work_intervals.clear();
        doc.input.additional_calendars = vec![global, project.clone()];
        let base = resolved(&doc.input, &project);
        assert_eq!(weekday_hours_sunday_first(&base), [0, 8, 8, 8, 8, 8, 0]);
        set_weekday_hours(&mut project, &base, 3, 0).unwrap();
        let after = resolved(&doc.input, &project);
        assert_eq!(weekday_hours_sunday_first(&after)[3], 0);
        assert_eq!(project.weekday_intervals[&3], Vec::<[String; 2]>::new());
    }

    #[test]
    fn weekly_hours_boxes_take_whole_hours_from_0_to_24() {
        assert_eq!(whole_hours("8"), Some(8));
        assert_eq!(whole_hours(" 8.0 "), Some(8));
        assert_eq!(whole_hours("10h"), Some(10));
        assert_eq!(whole_hours("0"), Some(0));
        assert_eq!(whole_hours("24"), Some(24));
        for bad in ["", "8.5", "25", "-1", "eight"] {
            assert_eq!(whole_hours(bad), None, "{bad}");
        }
    }

    #[test]
    fn months_step_across_the_year() {
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
        assert_eq!(month_name(11), "November");
        assert_eq!(month_start(2026, 11).weekday().num_days_from_sunday(), 0);
    }
    /// The dialog only edits a draft: the saved calendar goes through the ordinary CalendarUpdate, and the engine
    /// schedules the same dates as for the hand-written override, and the original dates once Standard removes it.
    #[test]
    fn a_month_grid_edit_schedules_like_the_hand_written_override() {
        use sam_commands::{Command, Session};
        let finish = |s: &Session| s.state().calculation.as_ref().unwrap().activities[0].values["early_end_date"].clone();
        let mut s = Session::new(sam_commands::new_document("CAL-COMPAT", "Month grid", "2026-11-09 08:00").unwrap()).unwrap();
        s.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 40 }).unwrap();
        s.schedule().unwrap();
        let standard = finish(&s);
        let wednesday = date("2026-11-11");
        let mut from_grid = s.document().input.calendar.clone();
        let view = resolved(&s.document().input, &from_grid);
        mark_nonwork(&mut from_grid, &view, wednesday);
        let mut by_hand = s.document().input.calendar.clone();
        by_hand.exceptions.push(serde_json::to_value(DatedCalendarOverride::new("2026-11-11".into(), vec![])).unwrap());
        assert_eq!(serde_json::to_value(&from_grid).unwrap(), serde_json::to_value(&by_hand).unwrap());
        s.execute(Command::CalendarUpdate { calendar: from_grid.clone() }).unwrap();
        s.schedule().unwrap();
        let moved = finish(&s);
        assert_ne!(moved, standard, "a closed working day moves the finish");
        clear_override(&mut from_grid, wednesday);
        s.execute(Command::CalendarUpdate { calendar: from_grid }).unwrap();
        s.schedule().unwrap();
        assert_eq!(finish(&s), standard, "Standard restores the original dates");
    }
}
