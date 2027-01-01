//! What export, import and apply share: dates in the sheet's words, the project's working-day length, each
//! activity's current dates and the names the sheet shows.
use chrono::{Datelike, NaiveDate, Weekday};
use sam_domain::workspace::{ProjectDocument, ProjectState};
use std::collections::BTreeMap;

pub(super) type Result<T> = std::result::Result<T, String>;

/// The marker the last row of every sheet starts with; the rest names the project.
pub(super) const LAST_ROW: &str = "This progress sheet belongs to project ";

/// Column keys, in the fingerprint's column map.
pub(super) const COL_ACTIVITY: &str = "activity";
pub(super) const COL_NAME: &str = "name";
pub(super) const COL_PLANNED_START: &str = "planned_start";
pub(super) const COL_PLANNED_FINISH: &str = "planned_finish";
pub(super) const COL_ACTUAL_START: &str = "actual_start";
pub(super) const COL_ACTUAL_FINISH: &str = "actual_finish";
pub(super) const COL_REMAINING: &str = "remaining";
pub(super) const COL_PERCENT: &str = "percent_complete";
pub(super) const COL_NOTES: &str = "notes";

/// The title of each column, as the sheet and the screens write it.
pub(super) fn column_title(key: &str) -> &'static str {
    match key {
        COL_ACTIVITY => "Activity",
        COL_NAME => "Activity Name",
        COL_PLANNED_START => "Planned Start",
        COL_PLANNED_FINISH => "Planned Finish",
        COL_ACTUAL_START => "Actual Start",
        COL_ACTUAL_FINISH => "Actual Finish",
        COL_REMAINING => "Remaining (days)",
        COL_PERCENT => "% Complete",
        COL_NOTES => "Notes",
        _ => "",
    }
}

/// 24-May-27, as the screens and the sheet write a date.
pub(super) fn date_text(date: NaiveDate) -> String {
    date.format("%d-%b-%y").to_string()
}

/// The date part of "YYYY-MM-DD" or "YYYY-MM-DD HH:MM".
pub(super) fn iso_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim().get(..10)?, "%Y-%m-%d").ok()
}

/// The date of an Excel serial number.
pub(super) fn from_serial(serial: f64) -> Option<NaiveDate> {
    if !(1.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let base = NaiveDate::from_ymd_opt(1899, 12, 30)?;
    base.checked_add_signed(chrono::Duration::days(serial.floor() as i64))
}

/// A date typed as text: 21-May-27, 21-May-2027, 2027-05-21, 2027/05/21 (and 21 May 27).
pub(super) fn parse_date_text(text: &str) -> Option<NaiveDate> {
    let t = text.trim();
    for format in ["%d-%b-%y", "%d-%b-%Y", "%Y-%m-%d", "%Y/%m/%d", "%Y.%m.%d", "%d %b %y", "%d %b %Y", "%d-%B-%y", "%d-%B-%Y"] {
        if let Ok(date) = NaiveDate::parse_from_str(t, format) {
            return Some(date);
        }
    }
    iso_date(t).filter(|_| t.len() > 10 && t.as_bytes().get(10).is_some_and(|b| *b == b' ' || *b == b'T'))
}

/// Minutes of one working day: the project's default calendar (a day's hours always come from the calendar).
pub(super) fn day_minutes(doc: &ProjectDocument) -> Result<i64> {
    let minutes = i64::from(doc.input.calendar.hours_per_day.minutes());
    if minutes <= 0 {
        return Err("The project's default calendar has no hours in a working day, so remaining days cannot be counted. Fix the calendar first.".into());
    }
    Ok(minutes)
}

/// "8d", "1.5d": minutes as working days, with up to two decimals.
pub(super) fn days_text(minutes: i64, day: i64) -> String {
    let days = (minutes as f64 / day as f64 * 100.0).round() / 100.0;
    format!("{days}d")
}

/// The time the working day opens and closes on `date`, from the activity's calendar (the project's default when the
/// activity has none of its own): "HH:MM".
pub(super) fn workday(doc: &ProjectDocument, calendar: &str, date: NaiveDate) -> (String, String) {
    let calendar = doc.input.calendar_by_id(calendar).unwrap_or(&doc.input.calendar);
    let iso = match date.weekday() {
        Weekday::Mon => 1,
        Weekday::Tue => 2,
        Weekday::Wed => 3,
        Weekday::Thu => 4,
        Weekday::Fri => 5,
        Weekday::Sat => 6,
        Weekday::Sun => 7,
    };
    let intervals = calendar.weekday_intervals.get(&iso).filter(|v| !v.is_empty()).unwrap_or(&calendar.work_intervals);
    let clip = |t: &String| t.get(..5).unwrap_or(t).to_owned();
    match (intervals.first(), intervals.last()) {
        (Some(first), Some(last)) => (clip(&first[0]), clip(&last[1])),
        _ => ("08:00".into(), "16:00".into()),
    }
}

/// Where each activity stands now: its start and finish (the actual date when it has one, else the calculated early
/// date; none when the project has not been scheduled).
#[derive(Clone, Debug, Default)]
pub(super) struct Dates {
    pub start: Option<String>,
    pub finish: Option<String>,
}

pub(super) fn current_dates(state: &ProjectState) -> BTreeMap<String, Dates> {
    // End test pass (4 Dec 2026): a project just imported and not yet scheduled in SAM shows the imported file's own dates
    // (file_dates), read here when the state does not carry them, so the sheet's Planned Start and Finish are never blank
    // for a scheduled file (the public airport sample's sheet had both columns empty).
    let derived = if state.display_calculation().is_none() { crate::file_dates::derive(state) } else { None };
    let results: BTreeMap<&str, &BTreeMap<String, String>> = state
.display_calculation()
.or(derived.as_deref())
.map(|calc| calc.activities.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect())
.unwrap_or_default();
    let text = |v: Option<&String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    state
.document
.input
.activities
.iter()
.map(|a| {
            let values = results.get(a.id.as_str());
            let get = |k: &str| text(values.and_then(|v| v.get(k)));
            let start = text(a.actual_start.as_ref()).or_else(|| get("early_start_date"));
            let finish = text(a.actual_finish.as_ref()).or_else(|| get("early_end_date")).or_else(|| get("act_end_date"));
            (a.id.clone(), Dates { start, finish })
        })
.collect()
}

/// Activity types a foreman cannot report on: their progress comes from the activities they span.
pub(super) fn derived_type(activity_type: &str) -> bool {
    matches!(activity_type, "level_of_effort" | "wbs_summary")
}

/// The WBS element as the sheet names it: its code and its name ("1.2 Wet well").
pub(super) fn wbs_label(doc: &ProjectDocument, wbs: &str) -> String {
    let name = doc.wbs_names.get(wbs).map(|n| n.trim()).unwrap_or("");
    let code = doc.wbs_source_code(wbs);
    if name.is_empty() {
        code.to_owned()
    } else if name.starts_with(code) || code.is_empty() {
        name.to_owned()
    } else {
        format!("{code} {name}")
    }
}

/// A worksheet name: from `label`, nothing Excel refuses, at most 31 characters, unique among `taken` (any case).
pub(super) fn sheet_name(label: &str, taken: &[String]) -> String {
    let cleaned: String = label
.chars()
.map(|c| if matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\') || c.is_control() { ' ' } else { c })
.collect();
    let mut base = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    base = base.trim_matches('\'').trim().to_owned();
    if base.is_empty() {
        base = "Sheet".into();
    }
    let cut = |text: &str, max: usize| -> String { text.chars().take(max).collect::<String>().trim_end().to_owned() };
    let reserved = |n: &str| n.eq_ignore_ascii_case("history") || n.eq_ignore_ascii_case(super::FINGERPRINT_SHEET);
    let free = |n: &str| !reserved(n) && !taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    let first = cut(&base, 31);
    if free(&first) {
        return first;
    }
    for n in 2.. {
        let suffix = format!(" ({n})");
        let candidate = format!("{}{suffix}", cut(&base, 31 - suffix.chars().count()));
        if free(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

/// How a count reads in the window: "64 activities", "1 activity".
pub(super) fn activities_text(count: usize) -> String {
    if count == 1 { "1 activity".into() } else { format!("{count} activities") }
}
