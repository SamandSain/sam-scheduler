//! field; fix at the root" and "Same as in how it works; SAM keeps its own look").
//!
//! - [`DurationEdit`] and [`duration_row`]: a duration field that shows the value in the user's Time Units
//!   preference and reads what is typed the way the standard behaviour does ("5d", "40h", "2w", "1.5mo", or a bare number in the
//!   user's unit; `sam_domain::user_preferences::parse_duration`). An untouched field keeps the stored minutes
//!   exactly, so a value shown rounded (1h shown as "0d") is never written back rounded.
//! - [`Choice`] lists and [`choice_row`]: every enumeration a dialog offers, with the standard option labels and
//!   order, so each dialog draws the same list. SAM's rules still decide whether a chosen value is accepted when
//!   it is applied; an unfamiliar stored value is kept and shown as it is.
//!
//! Option labels and order follow help (documented, not captured); the screen
//! the drop-down lists.
use eframe::egui;
use sam_domain::schedule::Calendar;
use sam_domain::user_preferences::{TimeUnits, UnitScale, format_duration, parse_duration, parse_signed_duration};
use sam_domain::work_time::{Hours, SignedHours};

/// One option of a drop-down: SAM's stored key and the standard label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub key: &'static str,
    pub label: &'static str,
}

const fn c(key: &'static str, label: &'static str) -> Choice {
    Choice { key, label }
}

/// Activity Details > General > Activity Type, in the 25.12 release's order.
pub(crate) const ACTIVITY_TYPES: [Choice; 6] = [
    c("finish_milestone", "Finish Milestone"),
    c("level_of_effort", "Level of Effort"),
    c("resource_dependent", "Resource Dependent"),
    c("start_milestone", "Start Milestone"),
    c("task_dependent", "Task Dependent"),
    c("wbs_summary", "WBS Summary"),
];

/// with an ampersand). SAM's key `fixed_duration` is the standard Fixed Duration and Units/Time.
pub(crate) const DURATION_TYPES: [Choice; 4] = [
    c("fixed_duration_and_units", "Fixed Duration & Units"),
    c("fixed_duration", "Fixed Duration and Units/Time"),
    c("fixed_units", "Fixed Units"),
    c("fixed_units_per_time", "Fixed Units/Time"),
];

/// Activity Details > General > % Complete Type, in the 25.12 release's order.
pub(crate) const PERCENT_COMPLETE_TYPES: [Choice; 3] =
    [c("duration", "Duration"), c("physical", "Physical"), c("units", "Units")];

/// Relationship Type in the Relationships, Predecessors and Successors tabs, in the standard order. The captions keep SAM's
pub(crate) const RELATIONSHIP_TYPES: [Choice; 4] = [
    c("FS", "FS  Finish to Start"),
    c("FF", "FF  Finish to Finish"),
    c("SS", "SS  Start to Start"),
    c("SF", "SF  Start to Finish"),
];

/// alphabetical after "< None >"; a start milestone's list holds only the start kinds and As Late As Possible, a finish
/// milestone's the finish kinds; [`primary_constraints_for`]).
pub(crate) const PRIMARY_CONSTRAINTS: [Choice; 10] = [
    c("", "< None >"),
    c("as_late_as_possible", "As Late As Possible"),
    c("finish_on", "Finish On"),
    c("finish_on_or_after", "Finish On or After"),
    c("finish_on_or_before", "Finish On or Before"),
    c("mandatory_finish", "Mandatory Finish"),
    c("mandatory_start", "Mandatory Start"),
    c("start_on", "Start On"),
    c("start_on_or_after", "Start On or After"),
    c("start_on_or_before", "Start On or Before"),
];

/// Activity Details > Status > Constraints > Secondary, the 25.12 release's list.
pub(crate) const SECONDARY_CONSTRAINTS: [Choice; 5] = [
    c("", "< None >"),
    c("finish_on_or_after", "Finish On or After"),
    c("finish_on_or_before", "Finish On or Before"),
    c("start_on_or_after", "Start On or After"),
    c("start_on_or_before", "Start On or Before"),
];

/// Possible, Mandatory Start, Start On, Start On or After, Start On or Before).
pub(crate) fn primary_constraints_for(activity_type: &str) -> Vec<Choice> {
    let start = |k: &str| k.starts_with("start_") || k == "mandatory_start";
    let finish = |k: &str| k.starts_with("finish_") || k == "mandatory_finish";
    PRIMARY_CONSTRAINTS
.iter()
.copied()
.filter(|c| match activity_type {
            "start_milestone" => !finish(c.key),
            "finish_milestone" => !start(c.key),
            _ => true,
        })
.collect()
}

/// The standard label for a stored key of `list`, else the stored value as it is.
pub(crate) fn label_of(list: &[Choice], key: &str) -> String {
    list.iter().find(|c| c.key == key).map_or_else(|| crate::theme::display_value(key), |c| c.label.to_string())
}

/// The standard label for any enumeration value SAM stores (activity type, duration type, % complete type,
/// relationship type, constraint), or None for a value that is not one of them.
pub(crate) fn compat_label(key: &str) -> Option<&'static str> {
    [&ACTIVITY_TYPES[..], &DURATION_TYPES[..], &PERCENT_COMPLETE_TYPES[..], &PRIMARY_CONSTRAINTS[1..]]
.into_iter()
.flatten()
.find(|c| c.key == key)
.map(|c| c.label)
}

/// One labelled drop-down row of a form grid carrying an option list. A stored value that is not on the list
/// stays selected and is shown as it is. Returns true when the user picked another value.
pub(crate) fn choice_row(ui: &mut egui::Ui, label: &str, value: &mut String, list: &[Choice], enabled: bool) -> bool {
    let caption = ui.label(label);
    let before = value.clone();
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(("compat-choice", label))
.selected_text(label_of(list, value))
.width(310.)
.show_ui(ui, |ui| {
                for choice in list {
                    ui.selectable_value(value, choice.key.to_string(), choice.label);
                }
            })
.response
.labelled_by(caption.id);
    });
    ui.end_row();
    *value != before
}

/// A duration as a field holds it: the text shown and typed, and the stored minutes it started from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DurationEdit {
    pub text: String,
    shown: String,
    minutes: i64,
    signed: bool,
}

impl DurationEdit {
    /// A duration field showing `minutes` in the user's unit (the calendar sizes a day when Admin Preferences
    /// say so).
    pub fn new(minutes: i64, calendar: Option<&Calendar>) -> Self {
        let (scale, units) = crate::rate_display::duration_reading(calendar);
        Self::with(minutes, &scale, &units, false)
    }
    pub fn hours(hours: Hours, calendar: Option<&Calendar>) -> Self {
        Self::new(i64::from(hours.minutes()), calendar)
    }
    /// A lag field: as a duration, and it may be negative.
    pub fn lag(lag: SignedHours, calendar: Option<&Calendar>) -> Self {
        Self { signed: true, ..Self::new(i64::from(lag.minutes()), calendar) }
    }
    fn with(minutes: i64, scale: &UnitScale, units: &TimeUnits, signed: bool) -> Self {
        // The user's Duration Format as expected, its label only when Show Duration label is on (the 25.12 release's factory
        // alone reads in the Duration Format's unit (parse_duration) as expected.
        let shown = format_duration(minutes, scale, units)
.unwrap_or_else(|_| format!("{}h", sam_domain::work_time::format_minutes(minutes)));
        Self { text: shown.clone(), shown, minutes, signed }
    }
    /// True once the user changed what the field showed.
    pub fn edited(&self) -> bool {
        self.text.trim() != self.shown.trim()
    }
    /// The value in minutes: the stored minutes when untouched, else what was typed, read as expected.
    pub fn minutes(&self, calendar: Option<&Calendar>) -> Result<i64, String> {
        let (scale, units) = crate::rate_display::duration_reading(calendar);
        self.minutes_with(&scale, &units)
    }
    fn minutes_with(&self, scale: &UnitScale, units: &TimeUnits) -> Result<i64, String> {
        if !self.edited() {
            return Ok(self.minutes);
        }
        if self.signed { parse_signed_duration(&self.text, scale, units) } else { parse_duration(&self.text, scale, units) }
    }
    pub fn to_hours(&self, calendar: Option<&Calendar>) -> Result<Hours, String> {
        let minutes = self.minutes(calendar)?;
        u32::try_from(minutes).map(Hours::from_minutes).map_err(|_| "The duration is out of range.".into())
    }
    pub fn to_lag(&self, calendar: Option<&Calendar>) -> Result<SignedHours, String> {
        let minutes = self.minutes(calendar)?;
        i32::try_from(minutes).map(SignedHours::from_minutes).map_err(|_| "The lag is out of range.".into())
    }
}

/// A duration typed in the standard time units (5d, 40h, -2d for a lag) for a value a draft keeps as decimal hours text
/// (the progress dialog, the New Activity wizard): the field shows `hours` in the user's unit, and what is typed
/// is read as the standard behaviour reads it and stored back as hours. Text that is not a duration is kept as typed, so the draft's
/// own check refuses it with its reason. The shown text is kept per `salt` while it still stands for `hours`.
pub(crate) fn hours_text(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, hours: &mut String, signed: bool, size: [f32; 2]) -> egui::Response {
    let key = ui.make_persistent_id(salt);
    let (mut text, _) = ui
.data_mut(|d| d.get_temp::<(String, String)>(key))
.filter(|(_, h)| h == hours)
.unwrap_or_else(|| {
            (if hours.trim().is_empty() { String::new() } else { crate::rate_display::duration_text(hours) }, hours.clone())
        });
    let response = ui
.add_sized(size, egui::TextEdit::singleline(&mut text))
.on_hover_text("Type a number and a time unit, such as 5d or 40h; a number alone uses your Time Units preference.");
    if response.changed() {
        let read = if signed {
            crate::rate_display::parse_signed_duration(&text, None)
        } else {
            crate::rate_display::parse_duration(&text, None)
        };
        *hours = match read {
            Ok(minutes) => sam_domain::work_time::format_minutes(minutes),
            Err(_) if text.trim().is_empty() => String::new(),
            Err(_) => text.clone(),
        };
    }
    ui.data_mut(|d| d.insert_temp(key, (text, hours.clone())));
    response
}

/// True when a field's edit is over, the moment commits a field in Activity Details: Enter or leaving the field,
/// or a value set without typing in it (a pick, the calendar's Select, a screen reader's set value).
pub(crate) fn edit_finished(response: &egui::Response) -> bool {
    response.lost_focus() || (response.changed() && !response.has_focus())
}

/// A calendar as the standard boxes name it: an imported calendar's ID is "calendar <n>: <name>", the standard behaviour shows the name alone.
pub(crate) fn calendar_shown(id: &str) -> &str {
    // r19: imported calendars are named "Source calendar <n>: <name>" or "Calendar <n>: <name>"; both show the name alone.
    // Only a number before the colon is an imported ID, so a planner's own "Calendar for crew: night" stays whole.
    ["Source calendar ", "Calendar "]
.iter()
.find_map(|prefix| id.strip_prefix(prefix))
.and_then(|rest| rest.split_once(": "))
.filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
.map_or(id, |(_, name)| name)
}

/// A field of a details tab, edited in place as the standard are: it shows `stored` until the user types; the
/// typed text stays while `stored` is unchanged, and is returned once the edit is over ([`edit_finished`]) when it
/// differs. The field then shows `stored` again: the new value once the change is applied, the old one when it was
/// refused (the standard behaviour puts the value back after its message).
pub(crate) fn commit_field(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, stored: &str, name: &str, width: f32, enabled: bool) -> Option<String> {
    let key = ui.make_persistent_id(("compat-commit-field", salt));
    let mut text = ui
.data(|d| d.get_temp::<(String, String)>(key))
.filter(|(_, s)| s == stored)
.map_or_else(|| stored.to_owned(), |(t, _)| t);
    if !enabled {
        // The standard behaviour keeps a field it will not take a value in as a read-only box, not a disabled one.
        ui.data_mut(|d| d.remove::<(String, String)>(key));
        shown_field(ui, stored, name, width);
        return None;
    }
    let response = ui.add(egui::TextEdit::singleline(&mut text).desired_width(crate::theme::fit_width(ui, width))).accessible_name(name);
    let done = edit_finished(&response);
    ui.data_mut(|d| {
        if done || text == stored {
            d.remove::<(String, String)>(key);
        } else {
            d.insert_temp(key, (text.clone(), stored.to_owned()));
        }
    });
    (done && text.trim() != stored.trim()).then_some(text)
}

/// A read-only value of a details tab (the standard behaviour shows Total Float, Project and the like in a greyed box). The standard read-only
/// boxes (TCDBEdit / TCDBEditButton set read only) are enabled controls that take no typing: its windows report them
/// enabled, so this box is
/// drawn greyed and read only, not disabled. Inside a disabled Ui (no row selected, as the standard behaviour greys a pane without a
/// record) it is disabled with it. Tools > Schedule's two boxes are disabled in the standard behaviour: [`greyed_field`].
pub(crate) fn shown_field(ui: &mut egui::Ui, value: &str, name: &str, width: f32) -> egui::Response {
    let mut text = value.to_owned();
    let response = ui
.add(egui::TextEdit::singleline(&mut text).desired_width(crate::theme::fit_width(ui, width)).interactive(false).background_color(crate::theme::PANEL))
.accessible_name(name);
    mark_read_only(ui, &response);
    response
}

/// A box the standard behaviour draws disabled whatever the row (Tools > Schedule's Project(s) to schedule and Project Forecast Start
pub(crate) fn greyed_field(ui: &mut egui::Ui, value: &str, name: &str, width: f32) -> egui::Response {
    let mut text = value.to_owned();
    ui.add_enabled(false, egui::TextEdit::singleline(&mut text).desired_width(crate::theme::fit_width(ui, width))).accessible_name(name)
}

/// Reports a widget read only to screen readers and the screen dump (AccessKit), as reports its read-only boxes.
pub(crate) fn mark_read_only(ui: &egui::Ui, response: &egui::Response) {
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_read_only());
}

/// A date field of a details tab, committed as [`commit_field`] commits text: the shared calendar control, and the
/// stored form of the chosen date once the edit is over. `open_on` is where an empty field's calendar opens.
pub(crate) fn commit_date(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, stored: &str, name: &str, kind: crate::date_picker::Kind, enabled: bool, open_on: Option<&str>) -> Option<String> {
    let key = ui.make_persistent_id(("compat-commit-date", salt));
    let mut value = ui
.data(|d| d.get_temp::<(String, String)>(key))
.filter(|(_, s)| s == stored)
.map_or_else(|| stored.to_owned(), |(t, _)| t);
    // A date the field will not take now stays a read-only box with its button greyed, as the standard does.
    if !enabled {
        ui.data_mut(|d| d.remove::<(String, String)>(key));
        let mut shown = stored.to_owned();
        ui.add(crate::date_picker::DateEdit::new(&mut shown, kind).name(name).width(132.).read_only(true));
        return None;
    }
    let mut edit = crate::date_picker::DateEdit::new(&mut value, kind).name(name).width(132.);
    if let Some(day) = open_on.filter(|d| !d.is_empty()) {
        edit = edit.open_on(day.to_owned());
    }
    let response = ui.add(edit);
    let done = edit_finished(&response);
    ui.data_mut(|d| {
        if done || value == stored {
            d.remove::<(String, String)>(key);
        } else {
            d.insert_temp(key, (value.clone(), stored.to_owned()));
        }
    });
    (done && value.trim() != stored.trim()).then_some(value)
}

/// A drop-down of a details tab carrying a list: the stored key selected (an unfamiliar value shown as it is), and
/// the chosen key when the user picks another.
pub(crate) fn commit_choice(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, stored: &str, list: &[Choice], name: &str, width: f32, enabled: bool) -> Option<String> {
    let mut value = stored.to_owned();
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(("compat-commit-choice", salt))
.selected_text(label_of(list, &value))
.width(crate::theme::fit_width(ui, width))
.show_ui(ui, |ui| {
                for choice in list {
                    ui.selectable_value(&mut value, choice.key.to_string(), choice.label);
                }
            })
.response
.accessible_name(name);
    });
    (value != stored).then_some(value)
}

/// The standard "..." button beside a field that opens a Select window (Select Activity Calendar, Select WBS,...). Its
/// accessible name is that window's title.
pub(crate) fn lookup_button(ui: &mut egui::Ui, window: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new("...").min_size(egui::vec2(22., 20.))).accessible_name(window).clicked()
}

/// A duration's text in the user's units (as [`DurationEdit`] shows it).
pub(crate) fn duration_shown(minutes: i64, calendar: Option<&Calendar>) -> String {
    DurationEdit::new(minutes, calendar).text
}

/// A typed duration read as expected, into minutes.
pub(crate) fn duration_typed(text: &str, calendar: Option<&Calendar>) -> Result<i64, String> {
    let mut edit = DurationEdit::new(-1, calendar);
    edit.text = text.to_owned();
    edit.minutes(calendar)
}

/// One labelled duration row of a form grid. The hover text says how a duration may be typed.
pub(crate) fn duration_row(ui: &mut egui::Ui, label: &str, edit: &mut DurationEdit, enabled: bool) -> egui::Response {
    let caption = ui.label(label);
    let response = ui
.add_enabled(enabled, egui::TextEdit::singleline(&mut edit.text).desired_width(crate::layout::W_MEDIUM))
.labelled_by(caption.id)
.on_hover_text("Type a number and a time unit, such as 5d, 40h, 2w or 1.5m; a number alone uses your Time Units preference.");
    ui.end_row();
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::{admin_preferences::Settings as Admin, user_preferences::{Settings, TimeUnit}};

    #[test]
    fn a_duration_field_shows_and_reads_compat_time_units() {
        // Explicit scale and units: the shared display preferences are process-wide, so this test leaves them.
        let scale = UnitScale::from_admin(&Admin::default().time_periods);
        let mut units = Settings::default().time_units;
        units.unit = TimeUnit::Day;
        // The standard factory Time Units show no label (row 99): the field reads 5, and a number typed alone is days.
        assert_eq!(DurationEdit::with(2400, &scale, &units, false).text, "5");
        // With Show Duration label on, the field carries the unit.
        units.show_label = true;
        let mut edit = DurationEdit::with(2400, &scale, &units, false);
        assert_eq!(edit.text, "5d");
        assert_eq!(edit.minutes_with(&scale, &units).unwrap(), 2400);
        for (typed, minutes) in [("3d", 1440), ("40h", 2400), ("2w", 4800), ("1.5d", 720), ("7", 7 * 480)] {
            edit.text = typed.into();
            assert_eq!(edit.minutes_with(&scale, &units).unwrap(), minutes, "{typed}");
        }
        edit.text = "-1d".into();
        assert!(edit.minutes_with(&scale, &units).is_err());
        // A value the field shows rounded keeps its exact minutes until the user edits it.
        let rounded = DurationEdit::with(60, &scale, &units, false);
        assert_eq!(rounded.text, "0d");
        assert_eq!(rounded.minutes_with(&scale, &units).unwrap(), 60);
        let mut lag = DurationEdit::with(-480, &scale, &units, true);
        assert_eq!(lag.text, "-1d");
        lag.text = "-2d".into();
        assert_eq!(lag.minutes_with(&scale, &units).unwrap(), -960);
        // Hours, the default unit, with the label shown.
        let mut hour_units = Settings::default().time_units;
        hour_units.show_label = true;
        let hours = DurationEdit::with(960, &scale, &hour_units, false);
        assert_eq!(hours.text, "16h");
    }

    #[test]
    fn compat_option_lists_carry_compat_labels_for_sam_keys() {
        assert_eq!(label_of(&DURATION_TYPES, "fixed_duration"), "Fixed Duration and Units/Time");
        // The 25.12 release's word for it: "Fixed Duration & Units".
        assert_eq!(label_of(&DURATION_TYPES, "fixed_duration_and_units"), "Fixed Duration & Units");
        assert_eq!(label_of(&PERCENT_COMPLETE_TYPES, "physical"), "Physical");
        assert_eq!(ACTIVITY_TYPES.len(), 6);
        assert_eq!(label_of(&ACTIVITY_TYPES, "retained_value"), "retained_value");
        assert_eq!(compat_label("level_of_effort"), Some("Level of Effort"));
        assert_eq!(compat_label("start_on_or_after"), Some("Start On or After"));
    }
}
