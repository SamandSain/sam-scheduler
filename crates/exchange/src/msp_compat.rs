//!
//! The form: UTF-8 with byte-order mark, CRLF, two-space indents, no newline at the end. Project settings, then the
//! outline codes (resource codes and project-level activity codes), the extended attributes, the calendars (the project's,
//! the base calendars in use, then one derived calendar per resource), the tasks (the project summary task, then each
//! WBS element followed by its activities, activities of the root WBS first), the resources and the assignments.
//! COMMITS and listed in the report notes: task and resource UIDs are SAM's (the standard behaviour writes database ids), and the rate rows'
//! RatesFrom is the export time as in the standard file.
use crate::msp_xml::{MspExport, MspExportReport, MspVersion};
use crate::xlsx_compat::{Row, Rows, hierarchy, number_of, number_text, path_of};
use crate::{TextEncoding, XerDocument};
use std::collections::HashMap;

type Result<T> = std::result::Result<T, String>;

struct W {
    out: String,
    depth: usize,
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
fn cdata(s: &str) -> String {
    format!("<![CDATA[{}]]>", s.replace("]]>", "]]]]><![CDATA[>"))
}
impl W {
    fn line(&mut self, text: &str) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push_str("\r\n");
    }
    fn open(&mut self, tag: &str) {
        self.line(&format!("<{tag}>"));
        self.depth += 1;
    }
    fn close(&mut self, tag: &str) {
        self.depth -= 1;
        self.line(&format!("</{tag}>"));
    }
    fn leaf(&mut self, tag: &str, value: &str) {
        self.line(&format!("<{tag}>{}</{tag}>", xml(value)));
    }
    fn text(&mut self, tag: &str, value: &str) {
        self.line(&format!("<{tag}>{}</{tag}>", cdata(value)));
    }
    fn empty(&mut self, tag: &str) {
        self.line(&format!("<{tag} />"));
    }
}

fn iso(stamp: &str) -> String {
    let s = stamp.trim();
    match s.len() {
        0 => String::new(),
        10 => format!("{s}T00:00:00"),
        _ => format!("{}T{}:00", &s[..10], &s[11..16]),
    }
}

/// Money as this XML counts it: in hundredths of the currency. (Prices per hour are the exception, they stand as they are.)
fn cents(amount: f64) -> String {
    number_text((amount * 100.0).round())
}

/// `PT40H0M0S` from a number of hours.
fn pt(hours: f64) -> String {
    let minutes = (hours * 60.0).round() as i64;
    format!("PT{}H{}M0S", minutes / 60, minutes % 60)
}

fn first<'a>(r: &Row<'a>, fields: &[&str]) -> &'a str {
    fields.iter().map(|f| r.get(f)).find(|v| !v.is_empty()).unwrap_or("")
}

type Shifts = Vec<(String, String)>;
type CalendarParts = (Vec<Shifts>, Vec<(String, Shifts)>);

/// The shifts in a part of a calendar record, whether it says `(s|07:00|f|17:00)` or, as some files do, `(f|17:00|s|07:00)`.
fn shifts_in(block: &str) -> Shifts {
    // `7:00` is said too; the file needs `07:00`.
    let clock = |t: &str| if t.find(':') == Some(1) { format!("0{t}") } else { t.to_owned() };
    block.split('(').filter_map(|piece| {
        let mut words = piece.split(')').next()?.split('|');
        let (one, first, two, second) = (words.next()?.trim(), words.next()?.trim(), words.next()?.trim(), words.next()?.trim());
        match (one, two) { ("s", "f") => Some((clock(first), clock(second))), ("f", "s") => Some((clock(second), clock(first))), _ => None }
    }).collect()
}

/// Weekday working times (index 0 = Sunday... 6 = Saturday) and the dated exceptions of a calendar record: each
/// date (`YYYY-MM-DDT00:00:00`) with the shifts that replace its weekday's (none: the day is closed).
fn calendar_parts(data: &str) -> CalendarParts {
    let mut days: Vec<Vec<(String, String)>> = vec![Vec::new(); 7];
    let exceptions_at = data.find("Exceptions()").unwrap_or(data.len());
    for (i, times) in days.iter_mut().enumerate() {
        let key = format!("(0||{}()(", i + 1);
        let Some(at) = data.find(&key) else { continue };
        // The day's block ends where the next weekday or the exceptions begin.
        let next = (i + 2..=7).filter_map(|d| data[at + key.len()..].find(&format!("(0||{d}()")).map(|p| at + key.len() + p)).min().unwrap_or(exceptions_at).min(exceptions_at);
        *times = shifts_in(&data[at + key.len()..next.max(at + key.len())]);
    }
    let mut holidays = Vec::new();
    if exceptions_at < data.len() {
        let rest = &data[exceptions_at..];
        let mut i = 0;
        while let Some(p) = rest[i..].find("(d|") {
            let start = i + p + 3;
            let Some(end) = rest[start..].find(')') else { break };
            // The exception's block runs to the next one (a closed day holds nothing, a working one holds its shifts).
            let block_end = rest[start + end..].find("(d|").map_or(rest.len(), |n| start + end + n);
            let shifts = shifts_in(&rest[start + end..block_end]);
            if let Ok(serial) = rest[start..start + end].parse::<i64>() {
                if let Some(d) = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).and_then(|b| b.checked_add_signed(chrono::Duration::days(serial))) {
                    holidays.push((d.format("%Y-%m-%dT00:00:00").to_string(), shifts));
                }
            }
            i = start + end;
        }
    }
    (days, holidays)
}

/// Minutes from one `YYYY-MM-DD HH:MM` to another, nights and holidays too.
fn minutes_between(from: &str, to: &str) -> Option<i64> {
    let read = |s: &str| chrono::NaiveDateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M").ok();
    Some((read(to)? - read(from)?).num_minutes())
}
fn minutes_later(from: &str, minutes: i64) -> Option<String> {
    let at = chrono::NaiveDateTime::parse_from_str(from.trim(), "%Y-%m-%d %H:%M").ok()?.checked_add_signed(chrono::Duration::minutes(minutes))?;
    Some(at.format("%Y-%m-%d %H:%M").to_string())
}

/// When `hours` of work that began at `start` are done, by a calendar: `YYYY-MM-DD HH:MM`, at the end of a shift rather than at the start of
/// the next one. None when the calendar has no such time within ten years.
fn work_done_at(calendar: &CalendarParts, start: &str, hours: f64) -> Option<String> {
    let from = chrono::NaiveDateTime::parse_from_str(start.trim(), "%Y-%m-%d %H:%M").ok()?;
    let at = |time: chrono::NaiveDateTime| time.format("%Y-%m-%d %H:%M").to_string();
    let mut left = (hours * 60.0).round() as i64;
    if left <= 0 {
        return Some(at(from));
    }
    let mut day = from.date();
    for _ in 0..3660 {
        let midnight = day.and_hms_opt(0, 0, 0)?;
        let begin = midnight.max(from);
        let next = midnight + chrono::Duration::days(1);
        let worked = (span_hours(calendar, &at(begin), &at(next)) * 60.0).round() as i64;
        if worked < left {
            left -= worked;
            day = next.date();
            continue;
        }
        // The first minute by which that much is done lies in this day.
        let (mut low, mut high) = (0i64, (next - begin).num_minutes());
        while low < high {
            let middle = (low + high) / 2;
            if (span_hours(calendar, &at(begin), &at(begin + chrono::Duration::minutes(middle))) * 60.0).round() as i64 >= left { high = middle } else { low = middle + 1 }
        }
        return Some(at(begin + chrono::Duration::minutes(low)));
    }
    None
}

/// When the last `hours` of work before `finish` begin, by a calendar: the start of a shift rather than the end of the one before.
fn work_begins_at(calendar: &CalendarParts, finish: &str, hours: f64) -> Option<String> {
    let to = chrono::NaiveDateTime::parse_from_str(finish.trim(), "%Y-%m-%d %H:%M").ok()?;
    let at = |time: chrono::NaiveDateTime| time.format("%Y-%m-%d %H:%M").to_string();
    let mut left = (hours * 60.0).round() as i64;
    if left <= 0 {
        return Some(at(to));
    }
    let mut end = to;
    for _ in 0..3660 {
        let midnight = if end.time() == chrono::NaiveTime::MIN { end - chrono::Duration::days(1) } else { end.date().and_hms_opt(0, 0, 0)? };
        let worked = (span_hours(calendar, &at(midnight), &at(end)) * 60.0).round() as i64;
        if worked < left {
            left -= worked;
            end = midnight;
            continue;
        }
        // The last minute from which that much is still to come lies in this day.
        let (mut low, mut high) = (0i64, (end - midnight).num_minutes());
        while low < high {
            let middle = (low + high + 1) / 2;
            if (span_hours(calendar, &at(midnight + chrono::Duration::minutes(middle)), &at(end)) * 60.0).round() as i64 >= left { low = middle } else { high = middle - 1 }
        }
        return Some(at(midnight + chrono::Duration::minutes(low)));
    }
    None
}

/// A calendar's week, then its dated days.
fn write_week(w: &mut W, (days, holidays): &CalendarParts) {
    let times = |w: &mut W, shifts: &[(String, String)]| {
        w.open("WorkingTimes");
        for (from, to) in shifts {
            w.open("WorkingTime");
            w.leaf("FromTime", &format!("{from}:00"));
            w.leaf("ToTime", &format!("{to}:00"));
            w.close("WorkingTime");
        }
        w.close("WorkingTimes");
    };
    w.open("WeekDays");
    for (i, shifts) in days.iter().enumerate() {
        w.open("WeekDay");
        w.leaf("DayType", &(i + 1).to_string());
        w.leaf("DayWorking", if shifts.is_empty() { "0" } else { "1" });
        if shifts.is_empty() { w.empty("WorkingTimes") } else { times(w, shifts) }
        w.close("WeekDay");
    }
    for (day, shifts) in holidays {
        w.open("WeekDay");
        w.leaf("DayType", "0");
        w.leaf("DayWorking", if shifts.is_empty() { "0" } else { "1" });
        w.open("TimePeriod");
        w.leaf("FromDate", day);
        w.leaf("ToDate", day);
        w.close("TimePeriod");
        // A day with its own working time (a working exception) lists it, as a regular weekday does.
        if !shifts.is_empty() { times(w, shifts) }
        w.close("WeekDay");
    }
    w.close("WeekDays");
}

/// XML base calendars stand alone. Keep the calendar's own week and fill only dates it did not override.
fn effective_calendar(data: &str, parent: Option<&str>) -> CalendarParts {
    let (mut days, mut dated) = calendar_parts(data);
    if data.trim().is_empty() {
        for day in days.iter_mut().skip(1).take(5) {
            *day = vec![("08:00".to_owned(), "16:00".to_owned())];
        }
    }
    if let Some(parent) = parent {
        let (_, mut inherited) = calendar_parts(parent);
        let own: std::collections::HashSet<&str> = dated.iter().map(|(date, _)| date.as_str()).collect();
        inherited.retain(|(date, _)| !own.contains(date.as_str()));
        dated.extend(inherited);
    }
    (days, dated)
}

/// Microsoft Project refuses a whole file when one calendar's name is longer than this.
const CALENDAR_NAME: usize = 51;
/// Calendar names that program takes, each different from the others.
fn fitting_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let cut = |text: &str, most: usize| -> String {
        let mut used = 0;
        text.chars().take_while(|c| { used += c.len_utf16(); used <= most }).collect::<String>().trim_end().to_owned()
    };
    let mut taken = std::collections::HashSet::new();
    names.map(|name| {
        let mut fits = cut(name, CALENDAR_NAME);
        for n in 2.. {
            if taken.insert(fits.to_lowercase()) { break }
            let mark = format!(" ({n})");
            fits = format!("{}{mark}", cut(name, CALENDAR_NAME - mark.len()));
        }
        fits
    }).collect()
}

/// The dated days of `above` that a calendar has no word of its own on.
fn dated_days_missing((_, own): &CalendarParts, above: &[(String, Shifts)]) -> Vec<(String, Shifts)> {
    above.iter().filter(|(day, _)| !own.iter().any(|(mine, _)| mine == day)).cloned().collect()
}

/// Sunday is 0, as in a calendar record's week.
fn weekday(day: &str) -> Option<usize> {
    use chrono::Datelike;
    Some(chrono::NaiveDate::parse_from_str(day.get(..10)?, "%Y-%m-%d").ok()?.weekday().num_days_from_sunday() as usize)
}

/// The dated days in the order of their dates, for `span_hours`; the first one said for a date stays first.
fn in_order(mut calendar: CalendarParts) -> CalendarParts {
    calendar.1.sort_by(|a, b| a.0.cmp(&b.0));
    calendar
}

/// The rows by one of their fields, each group in the order of the table.
fn by_field<'a>(rows: &[Row<'a>], field: &str) -> HashMap<&'a str, Vec<Row<'a>>> {
    let mut groups: HashMap<&'a str, Vec<Row<'a>>> = HashMap::new();
    for row in rows { groups.entry(row.get(field)).or_default().push(*row); }
    groups
}

/// Working hours of a calendar record between two `YYYY-MM-DD HH:MM` stamps (shifts clipped to the span; holidays and
/// non-working weekdays count nothing).
fn span_hours(calendar: &CalendarParts, start: &str, finish: &str) -> f64 {
    use chrono::{Datelike, NaiveDateTime, Timelike};
    let parse = |s: &str| NaiveDateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M").ok();
    let (Some(from), Some(to)) = (parse(start), parse(finish)) else { return 0.0 };
    if to <= from {
        return 0.0;
    }
    let (days, holidays) = calendar;
    let minutes = |t: &str| -> Option<i64> {
        let (h, m) = t.split_once(':')?;
        Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
    };
    let mut total = 0i64;
    let mut day = from.date();
    // A calendar may list a thousand dates, and a span may last years.
    let sorted = holidays.is_sorted_by(|a, b| a.0 <= b.0);
    while day <= to.date() {
        let key = format!("{}T00:00:00", day.format("%Y-%m-%d"));
        let dated = if sorted { holidays.get(holidays.partition_point(|(date, _)| *date < key)).filter(|(date, _)| *date == key) } else { holidays.iter().find(|(date, _)| *date == key) }
.map(|(_, shifts)| shifts);
        {
            let compat_day = day.weekday().num_days_from_sunday() as usize;
            for (a, b) in dated.unwrap_or(&days[compat_day]) {
                let (Some(a), Some(b)) = (minutes(a), minutes(b)) else { continue };
                // A shift to midnight is written 00:00.
                let b = if b <= a { 24 * 60 } else { b };
                let lo = if day == from.date() { a.max(i64::from(from.time().hour() * 60 + from.time().minute())) } else { a };
                let hi = if day == to.date() { b.min(i64::from(to.time().hour() * 60 + to.time().minute())) } else { b };
                if hi > lo {
                    total += hi - lo;
                }
            }
        }
        match day.succ_opt() {
            Some(d) => day = d,
            None => break,
        }
    }
    total as f64 / 60.0
}

/// A started task whose work stopped for a while: when, and the hours before and after.
struct Pause {
    stop: String,
    resume: String,
    start: String,
    finish: String,
    done: f64,
    left: f64,
}

/// An assignment's work as Microsoft Project counts it: what was done and what is left. The planned amount only when neither is known yet.
fn work_there(a: &Row, status: &str) -> f64 {
    let there = number_of(a.get("act_reg_qty")) + number_of(a.get("act_ot_qty")) + number_of(a.get("remain_qty"));
    if there > 0.0 || status == "TK_Complete" { there } else { number_of(a.get("target_qty")) }
}

fn link_type(compat: &str) -> &'static str {
    match compat {
        "PR_FF" => "0",
        "PR_SF" => "2",
        "PR_SS" => "3",
        _ => "1",
    }
}

/// Project's priority (0 to 1000, 500 unless somebody said otherwise) for an XER's leveling priority.
fn priority(code: &str) -> &'static str {
    match code {
        "PT_Top" => "900",
        "PT_High" => "700",
        "PT_Low" => "300",
        "PT_Lowest" => "100",
        _ => "500",
    }
}

/// The values a resource's prices take over time, for one of the five price types: from which day, and the price per hour.
fn price_rows(rows: &[Row], price: &str) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    for row in rows {
        let value = number_of(row.get(price));
        if out.last().is_none_or(|(_, last)| (last - value).abs() > 1e-9) {
            out.push((row.get("start_date").to_owned(), value));
        }
    }
    if out.iter().all(|(_, value)| *value == 0.0) { Vec::new() } else { out }
}

/// What the project's own baseline says of one activity or assignment: planned dates, hours of duration and work, and cost.
#[derive(Clone, Debug, Default)]
struct Planned {
    start: String,
    finish: String,
    duration: f64,
    work: f64,
    cost: f64,
}

fn write_baseline(w: &mut W, b: &Planned, task: bool) {
    w.open("Baseline");
    w.leaf("Number", "0");
    if !b.start.is_empty() { w.leaf("Start", &iso(&b.start)); }
    if !b.finish.is_empty() { w.leaf("Finish", &iso(&b.finish)); }
    if task {
        w.leaf("Duration", &pt(b.duration));
        w.leaf("DurationFormat", "7");
    }
    w.leaf("Work", &pt(b.work));
    w.leaf("Cost", &cents(b.cost));
    w.close("Baseline");
}

/// The custom fields Project has for a task, by what they hold, less the four texts SAM uses itself. Asked from Project 2024 with
/// FieldNameToFieldConstant (28 Dec 2026); they are not numbered in one run.
const TEXTS: [i64; 26] = [
    188743743, 188743746, 188743747, 188743748, 188743749, 188743750, 188743997, 188743998, 188743999, 188744000, 188744001, 188744002, 188744003,
    188744004, 188744005, 188744006, 188744007, 188744008, 188744009, 188744010, 188744011, 188744012, 188744013, 188744014, 188744015, 188744016,
];
const NUMBERS: [i64; 20] = [
    188743767, 188743768, 188743769, 188743770, 188743771, 188743982, 188743983, 188743984, 188743985, 188743986, 188743987, 188743988, 188743989,
    188743990, 188743991, 188743992, 188743993, 188743994, 188743995, 188743996,
];
const DATES: [i64; 10] = [188743945, 188743946, 188743947, 188743948, 188743949, 188743950, 188743951, 188743952, 188743953, 188743954];
const COSTS: [i64; 10] = [188743786, 188743787, 188743788, 188743938, 188743939, 188743940, 188743941, 188743942, 188743943, 188743944];

/// One custom field of the file: which of Project's it is, its name there, the user's name for it, and each task's value.
struct Custom<'a> {
    field: i64,
    name: String,
    alias: String,
    values: HashMap<&'a str, String>,
}

fn constraint(code: &str) -> &'static str {
    match code {
        "CS_ALAP" => "1",
        "CS_MANDSTART" | "CS_MSO" => "2",
        "CS_MANDFIN" | "CS_MEO" => "3",
        "CS_MSOA" => "4",
        "CS_MSOB" => "5",
        "CS_MEOA" => "6",
        "CS_MEOB" => "7",
        _ => "0",
    }
}

/// A notebook as one text: Project has a single notes field, so each topic but "Notes" stands above its text.
fn note_text(memos: &[(String, String)]) -> String {
    memos.iter().filter(|(_, text)| !text.trim().is_empty())
.map(|(topic, text)| if topic.eq_ignore_ascii_case(crate::msp_xml::MSP_NOTES_TOPIC) { text.clone() } else { format!("{topic}\n{text}") })
.collect::<Vec<_>>().join("\n\n")
}

// Microsoft Project PjField task IDs. The text fields are not numbered consecutively.
// Keep assignment records on their task, keyed by ResourceUID, so no assignment PID is needed.
const ID_FIELD: &str = "188743731";
const TYPES_FIELD: &str = "188743734";
const SETTINGS_FIELD: &str = "188743737";
const ASSIGNMENT_FIELD: &str = "188743740";
const TASK_FIELDS: [(&str, &str, &str); 4] = [
    (ID_FIELD, "Text1", "Activity ID"),
    (TYPES_FIELD, "Text2", "SAM Types"),
    (SETTINGS_FIELD, "Text3", "SAM Settings"),
    (ASSIGNMENT_FIELD, "Text4", "SAM Assignment"),
];

// PjField task and resource Outline Code1 through Outline Code10. Never extrapolate beyond these fields.
const TASK_CODES: [i64; 10] = [188744096, 188744098, 188744100, 188744102, 188744104, 188744106, 188744108, 188744110, 188744112, 188744114];
const RESOURCE_CODES: [i64; 10] = [205521174, 205521176, 205521178, 205521180, 205521182, 205521184, 205521186, 205521188, 205521190, 205521192];

/// The project as the standard Microsoft Project XML 2002/3 export; `exported_at` is `YYYY-MM-DD HH:MM`.
pub fn export(xer: &[u8], exported_at: &str, version: MspVersion) -> Result<MspExport> {
    export_typed(xer, exported_at, version, &HashMap::new(), None, false)
}

/// As [`export`], with SAM's own record of each assignment (its typed form, as JSON, by Activity ID and the resource's short
/// name) written on the task. These records keep the lag, planned window, remaining rate and Drive Activity Dates.
///
/// `baseline`: the XER of the project's own baseline, when it has one; it becomes Baseline there. Without one the file has none.
/// `all_resources`: also those nobody is assigned to (a project that came from Project keeps its list); else only the ones in use.
pub fn export_typed(xer: &[u8], _exported_at: &str, version: MspVersion, typed: &HashMap<(String, String), String>, baseline: Option<&[u8]>, all_resources: bool) -> Result<MspExport> {
    let read = |bytes: &[u8]| XerDocument::parse(bytes.to_vec(), TextEncoding::Utf8).or_else(|_| XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252));
    let doc = read(xer)?;
    let planned_doc = baseline.map(read).transpose()?;
    let projects = Rows::of(&doc, "PROJECT").each();
    let project = projects.first().ok_or("The XER has no project")?;
    let wbs_rows = Rows::of(&doc, "PROJWBS").each();
    let wbs = hierarchy(&doc, "PROJWBS", "wbs_id", "wbs_short_name", "parent_wbs_id");
    let root = wbs_rows.iter().find(|r| r.get("proj_node_flag") == "Y").ok_or("The project has no root WBS")?;
    let project_name = root.get("wbs_name").to_owned();
    let data_date = project.get("last_recalc_date").to_owned();
    let tasks = Rows::of(&doc, "TASK").each();
    let assignments = Rows::of(&doc, "TASKRSRC").each();
    let assignment_minutes = crate::project_import::assignment_remaining(&doc);
    let costs = Rows::of(&doc, "PROJCOST").each();
    let rsrcs = Rows::of(&doc, "RSRC").each();
    let rsrc_by_id: HashMap<&str, Row> = rsrcs.iter().map(|r| (r.get("rsrc_id"), *r)).collect();
    let calendars = Rows::of(&doc, "CALENDAR").each();
    let calendar_by_id: HashMap<&str, Row> = calendars.iter().map(|r| (r.get("clndr_id"), *r)).collect();
    let currency = Rows::of(&doc, "CURRTYPE").each();
    let (symbol, digits) = currency.iter().find(|c| crate::xer_currency_import::is_one(c.get("base_exch_rate"))).or_else(|| currency.first()).map(|c| (c.get("curr_symbol").to_owned(), c.get("decimal_digit_cnt").to_owned())).unwrap_or(("$".into(), "2".into()));
    // A project that names no default calendar is written with its first activity's calendar (Microsoft Project needs one,
    // and SAM's reader refuses a blank CalendarUID).
    let default_cal = match project.get("clndr_id") {
        "" => tasks.iter().map(|t| t.get("clndr_id")).find(|c| !c.is_empty() && calendar_by_id.contains_key(c)).or_else(|| calendars.first().map(|c| c.get("clndr_id"))).unwrap_or(""),
        named => named,
    };
    // A calendar that holds no hours per day or per week (a blank or zero count) is written with the 8-hour day and five-day week
    // Microsoft Project starts from: the file's reader refuses a zero MinutesPerDay or MinutesPerWeek.
    let day_hours = Some(number_of(calendar_by_id.get(default_cal).map(|c| c.get("day_hr_cnt")).unwrap_or("8"))).filter(|h| *h > 0.0).unwrap_or(8.0);
    let week_hours = Some(number_of(calendar_by_id.get(default_cal).map(|c| c.get("week_hr_cnt")).unwrap_or("40"))).filter(|h| *h > 0.0).unwrap_or(day_hours * 5.0);
    // Below the root by the root's own code: a project's ID may hold a dot itself ("Plan.xml").
    let top = format!("{}.", path_of(root.get("wbs_id"), &wbs));
    let rel_below_root = |wbs_id: &str| path_of(wbs_id, &wbs).strip_prefix(&top).map(str::to_owned);

    // Outline order: the root's activities, then each WBS element (children in sequence) with its activities.
    let mut order: Vec<(Option<Row>, Option<Row>, usize)> = Vec::new(); // (wbs, task, level)
    let mut wbs_sorted: Vec<Row> = wbs_rows.iter().filter(|r| r.get("proj_node_flag") != "Y").copied().collect();
    wbs_sorted.sort_by_key(|r| number_of(r.get("seq_num")) as i64);
    let (wbs_under, tasks_in) = (by_field(&wbs_sorted, "parent_wbs_id"), by_field(&tasks, "wbs_id"));
    order.extend(tasks_in.get(root.get("wbs_id")).into_iter().flatten().map(|t| (None, Some(*t), 1)));
    type Index<'a> = HashMap<&'a str, Vec<Row<'a>>>;
    fn walk<'a>(parent: &str, level: usize, wbs_under: &Index<'a>, tasks_in: &Index<'a>, order: &mut Vec<(Option<Row<'a>>, Option<Row<'a>>, usize)>) {
        for w in wbs_under.get(parent).into_iter().flatten() {
            order.push((Some(*w), None, level));
            order.extend(tasks_in.get(w.get("wbs_id")).into_iter().flatten().map(|t| (None, Some(*t), level + 1)));
            walk(w.get("wbs_id"), level + 1, wbs_under, tasks_in, order);
        }
    }
    walk(root.get("wbs_id"), 1, &wbs_under, &tasks_in, &mut order);
    // UID and ID: the project summary task is 0, the rest follow in outline order.
    let mut uid_of_task: HashMap<&str, usize> = HashMap::new();
    for (i, (_, t, _)) in order.iter().enumerate() {
        if let Some(t) = t.as_ref() {
            uid_of_task.insert(t.get("task_id"), i + 1);
        }
    }

    // Codes: resource code types, and activity code types of this project.
    let rcat_types = Rows::of(&doc, "RCATTYPE").each();
    let rcat_vals = Rows::of(&doc, "RCATVAL").each();
    let actv_vals = Rows::of(&doc, "ACTVCODE").each();
    let task_codes = Rows::of(&doc, "TASKACTV").each();
    // The project's own codes first, then the company's that its activities use.
    let mut actv_types: Vec<Row> = Rows::of(&doc, "ACTVTYPE").each().into_iter()
.filter(|r| r.get("actv_code_type_scope") == "AS_Project" || task_codes.iter().any(|c| c.get("actv_code_type_id") == r.get("actv_code_type_id"))).collect();
    actv_types.sort_by_key(|r| r.get("actv_code_type_scope") != "AS_Project");
    // The user's own fields: each goes into a custom field of Project that holds the same kind of value, as long as there are some.
    let udf_values = Rows::of(&doc, "UDFVALUE").each();
    let mut customs: Vec<Custom> = Vec::new();
    let mut fields_left_out: Vec<String> = Vec::new();
    let (mut texts, mut numbers, mut dates, mut costs_used) = (0, 0, 0, 0);
    let task_ids: std::collections::HashSet<&str> = tasks.iter().map(|t| t.get("task_id")).collect();
    for ty in Rows::of(&doc, "UDFTYPE").each().iter().filter(|t| t.get("table_name") == "TASK") {
        let kind = ty.get("logical_data_type");
        let values: HashMap<&str, String> = udf_values.iter().filter(|v| v.get("udf_type_id") == ty.get("udf_type_id") && task_ids.contains(v.get("fk_id")))
.filter_map(|v| {
                let value = match kind {
                    "FT_START_DATE" | "FT_END_DATE" | "FT_FINISH_DATE" => iso(v.get("udf_date")),
                    "FT_MONEY" => if v.get("udf_number").is_empty() { String::new() } else { cents(number_of(v.get("udf_number"))) },
                    "FT_INT" | "FT_FLOAT" | "FT_FLOAT_2_DECIMALS" => v.get("udf_number").to_owned(),
                    _ => v.get("udf_text").to_owned(),
                };
                (!value.is_empty()).then(|| (v.get("fk_id"), value))
            }).collect();
        let (list, used, name, first): (&[i64], &mut usize, &str, usize) = match kind {
            "FT_START_DATE" | "FT_END_DATE" | "FT_FINISH_DATE" => (&DATES, &mut dates, "Date", 1),
            "FT_MONEY" => (&COSTS, &mut costs_used, "Cost", 1),
            "FT_INT" | "FT_FLOAT" | "FT_FLOAT_2_DECIMALS" => (&NUMBERS, &mut numbers, "Number", 1),
            _ => (&TEXTS, &mut texts, "Text", 5),
        };
        match list.get(*used) {
            Some(field) => {
                customs.push(Custom { field: *field, name: format!("{name}{}", *used + first), alias: ty.get("udf_type_label").to_owned(), values });
                *used += 1;
            }
            None => fields_left_out.push(ty.get("udf_type_label").to_owned()),
        }
    }
    // More codes than Project has: the rest go as texts, with the value's name.
    for ty in actv_types.drain(TASK_CODES.len().min(actv_types.len())..).collect::<Vec<_>>() {
        let names: HashMap<&str, Row> = actv_vals.iter().rev().map(|v| (v.get("actv_code_id"), *v)).collect();
        let values: HashMap<&str, String> = task_codes.iter().filter(|c| c.get("actv_code_type_id") == ty.get("actv_code_type_id"))
.filter_map(|c| names.get(c.get("actv_code_id")).map(|v| (c.get("task_id"), v.get("short_name").to_owned()))).collect();
        match TEXTS.get(texts) {
            Some(field) => {
                customs.push(Custom { field: *field, name: format!("Text{}", texts + 5), alias: ty.get("actv_code_type").to_owned(), values });
                texts += 1;
            }
            None => fields_left_out.push(ty.get("actv_code_type").to_owned()),
        }
    }
    fields_left_out.extend(rcat_types.iter().skip(RESOURCE_CODES.len()).map(|t| t.get("rsrc_catg_type").to_owned()));
    let rcat_types: Vec<Row> = rcat_types.into_iter().take(RESOURCE_CODES.len()).collect();
    // Notes: an activity's notebook, a WBS element's, a resource's.
    let topics: HashMap<&str, &str> = Rows::of(&doc, "MEMOTYPE").each().iter().map(|m| (m.get("memo_type_id"), m.get("memo_type"))).collect();
    let mut notes: HashMap<(&str, &str), Vec<(String, String)>> = HashMap::new();
    for (table, key, text) in [("TASKMEMO", "task_id", "task_memo"), ("WBSMEMO", "wbs_id", "wbs_memo")] {
        for m in Rows::of(&doc, table).each() {
            let plain = sam_domain::rich_text::from_compat_memo(m.get(text)).map_or_else(|_| m.get(text).to_owned(), |html| sam_domain::rich_text::to_plain(&html));
            notes.entry((table, m.get(key))).or_default().push((topics.get(m.get("memo_type_id")).copied().unwrap_or("").to_owned(), plain));
        }
    }
    let mut notes_written = 0usize;
    // The project's own baseline, by Activity ID, and by Activity ID and resource.
    let mut planned_tasks: HashMap<&str, Planned> = HashMap::new();
    let mut planned_work: HashMap<(&str, &str), Planned> = HashMap::new();
    if let Some(b) = &planned_doc {
        let codes: HashMap<&str, &str> = Rows::of(b, "TASK").each().iter().map(|t| (t.get("task_id"), t.get("task_code"))).collect();
        let short: HashMap<&str, &str> = Rows::of(b, "RSRC").each().iter().map(|r| (r.get("rsrc_id"), r.get("rsrc_short_name"))).collect();
        for t in Rows::of(b, "TASK").each() {
            let day = |fields: &[&str]| first(&t, fields).to_owned();
            let (mut start, mut finish) = (day(&["act_start_date", "early_start_date", "target_start_date"]), day(&["act_end_date", "early_end_date", "target_end_date"]));
            match t.get("task_type") {
                "TT_Mile" => finish.clone_from(&start),
                "TT_FinMile" => start.clone_from(&finish),
                _ => {}
            }
            planned_tasks.insert(t.get("task_code"), Planned { start, finish, duration: number_of(t.get("target_drtn_hr_cnt")), ..Planned::default() });
        }
        for a in Rows::of(b, "TASKRSRC").each() {
            let (Some(code), Some(resource)) = (codes.get(a.get("task_id")), short.get(a.get("rsrc_id"))) else { continue };
            let done = number_of(a.get("act_reg_qty")) + number_of(a.get("act_ot_qty"));
            let work = done + number_of(a.get("remain_qty"));
            let cost = number_of(a.get("act_reg_cost")) + number_of(a.get("act_ot_cost")) + number_of(a.get("remain_cost"));
            let row = planned_work.entry((code, resource)).or_default();
            row.start = first(&a, &["act_start_date", "restart_date", "target_start_date"]).to_owned();
            row.finish = first(&a, &["act_end_date", "reend_date", "target_end_date"]).to_owned();
            row.work += work;
            row.cost += cost;
            if let Some(task) = planned_tasks.get_mut(code) {
                if a.get("rsrc_type") != "RT_Mat" { task.work += work; }
                task.cost += cost;
            }
        }
        for c in Rows::of(b, "PROJCOST").each() {
            if let Some(task) = codes.get(c.get("task_id")).and_then(|code| planned_tasks.get_mut(code)) {
                task.cost += number_of(c.get("act_cost")) + number_of(c.get("remain_cost"));
            }
        }
    }

    let activity_dates = |t: &Row| -> (String, String) {
        (first(t, &["act_start_date", "early_start_date", "target_start_date"]).to_owned(), first(t, &["act_end_date", "early_end_date", "target_end_date"]).to_owned())
    };
    let mut w = W { out: String::new(), depth: 0 };
    w.line("<?xml version=\"1.0\" encoding=\"utf-8\"?>");
    w.line("<Project xmlns=\"http://schemas.microsoft.com/project\">");
    w.depth = 1;
    if version != MspVersion::Xml2002_3 {
        w.leaf("SaveVersion", &version.save_version().to_string());
    }
    w.text("Name", &project_name);
    w.text("Title", &project_name);
    w.leaf("ScheduleFromStart", "1");
    // Without a start Project takes today's date.
    let first_day = Some(project.get("plan_start_date")).filter(|d| !d.is_empty()).map(str::to_owned)
.or_else(|| tasks.iter().map(|t| activity_dates(t).0).filter(|d| !d.is_empty()).min()).unwrap_or_else(|| data_date.clone());
    w.leaf("StartDate", &iso(&first_day));
    w.leaf("FYStartDate", "1");
    w.leaf("CriticalSlackLimit", "0");
    w.leaf("CurrencyDigits", &digits);
    let code = doc.header.get(8).map(|c| c.trim()).filter(|c| !c.is_empty())
.or_else(|| currency.iter().find(|c| crate::xer_currency_import::is_one(c.get("base_exch_rate"))).map(|c| c.get("curr_short_name").trim())).unwrap_or("USD");
    // Without a code Project takes the currency of the computer it runs on.
    let code = if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) { code } else { "USD" };
    let symbol = if symbol.is_empty() || symbol == code { sam_domain::currencies::symbol_of(code).map_or(symbol, str::to_owned) } else { symbol };
    w.leaf("CurrencySymbol", &symbol);
    w.leaf("CurrencyCode", code);
    w.leaf("CurrencySymbolPosition", "0");
    w.leaf("CalendarUID", default_cal);
    w.leaf("MinutesPerDay", &number_text(day_hours * 60.0));
    w.leaf("MinutesPerWeek", &number_text(week_hours * 60.0));
    w.leaf("DefaultTaskType", "1");
    w.leaf("DurationFormat", "7");
    w.leaf("WorkFormat", "2");
    // Upside down in Project's own files too: 0 there is its default, "tasks will always honor their constraint dates" (Project 2024).
    // SAM's links go before a date, but for a mandatory one.
    let mandatory = tasks.iter().any(|t| ["cstr_type", "cstr_type2"].iter().any(|f| matches!(t.get(f), "CS_MANDSTART" | "CS_MANDFIN")));
    w.leaf("HonorConstraints", if mandatory { "0" } else { "1" });
    w.leaf("NewTasksEffortDriven", "0");
    w.leaf("NewTasksEstimated", "0");
    w.leaf("TaskUpdatesResource", "1");
    w.leaf("WeekStartDay", "0");
    // A project that has not begun has no status date of its own: its data date is its start.
    if data_date != project.get("plan_start_date") || tasks.iter().any(|t| t.get("status_code") != "TK_NotStart") {
        w.leaf("StatusDate", &iso(&data_date));
    }
    w.leaf("CurrentDate", &iso(&data_date));
    // Without it Microsoft Project works the file out again as another program's, and every task with a resource falls back to 0%
    // (Project 2024, 28 Dec 2026).
    if version != MspVersion::Xml2002_3 {
        w.leaf("ProjectExternallyEdited", "0");
    }

    let code_blocks: Vec<(i64, String, String, Vec<(String, String, String)>)> = rcat_types
.iter()
.enumerate()
.map(|(i, t)| {
            let vals = rcat_vals.iter().filter(|v| v.get("rsrc_catg_type_id") == t.get("rsrc_catg_type_id")).map(|v| (v.get("rsrc_catg_id").to_owned(), v.get("rsrc_catg_short_name").to_owned(), v.get("rsrc_catg_name").to_owned())).collect();
            (RESOURCE_CODES[i], format!("Outline Code{}", i + 1), t.get("rsrc_catg_type").to_owned(), vals)
        })
.chain(actv_types.iter().enumerate().map(|(i, t)| {
            let vals = actv_vals.iter().filter(|v| v.get("actv_code_type_id") == t.get("actv_code_type_id")).map(|v| (v.get("actv_code_id").to_owned(), v.get("short_name").to_owned(), v.get("actv_code_name").to_owned())).collect();
            (TASK_CODES[i], format!("Outline Code{}", i + 1), t.get("actv_code_type").to_owned(), vals)
        }))
.collect();
    if !code_blocks.is_empty() {
        w.open("OutlineCodes");
        for (fid, name, alias, vals) in &code_blocks {
            w.open("OutlineCode");
            w.leaf("FieldID", &fid.to_string());
            w.leaf("FieldName", name);
            w.text("Alias", alias);
            w.open("Values");
            for (id, short, name) in vals {
                w.open("Value");
                w.leaf("ValueID", id);
                w.leaf("ParentValueID", "0");
                w.leaf("Value", short);
                w.leaf("Description", name);
                w.close("Value");
            }
            w.close("Values");
            for (tag, v) in [("Enterprise", "0"), ("ResourceSubstitutionEnabled", "0"), ("LeafOnly", "0"), ("AllLevelsRequired", "0"), ("OnlyTableValuesAllowed", "0")] {
                w.leaf(tag, v);
            }
            w.open("Masks");
            w.open("Mask");
            w.leaf("Level", "1");
            w.leaf("Type", "3");
            w.leaf("Length", "0");
            w.leaf("Separator", ".");
            w.close("Mask");
            w.close("Masks");
            w.close("OutlineCode");
        }
        w.close("OutlineCodes");
    }
    w.open("ExtendedAttributes");
    for (fid, name, alias) in TASK_FIELDS {
        w.open("ExtendedAttribute");
        w.leaf("FieldID", fid);
        w.leaf("FieldName", name);
        w.leaf("Alias", alias);
        w.close("ExtendedAttribute");
    }
    for c in &customs {
        w.open("ExtendedAttribute");
        w.leaf("FieldID", &c.field.to_string());
        w.leaf("FieldName", &c.name);
        w.leaf("Alias", &c.alias);
        w.close("ExtendedAttribute");
    }
    for (fid, name, alias, _) in &code_blocks {
        w.open("ExtendedAttribute");
        w.leaf("FieldID", &fid.to_string());
        w.leaf("FieldName", name);
        w.leaf("Alias", alias);
        w.close("ExtendedAttribute");
    }
    w.close("ExtendedAttributes");

    // Calendars: the project's own, the base calendars in use, then one derived calendar per resource.
    // A resource's personal calendar is that resource's there too, unless an activity uses it as well.
    let mut base: Vec<&str> = Vec::new();
    for id in std::iter::once(default_cal).chain(tasks.iter().map(|t| t.get("clndr_id")))
.chain(calendars.iter().filter(|c| c.get("clndr_type") != "CA_Rsrc").map(|c| c.get("clndr_id"))) {
        if !id.is_empty() && !base.contains(&id) && calendar_by_id.contains_key(id) {
            base.push(id);
        }
    }
    let max_cal = calendars.iter().filter_map(|c| c.get("clndr_id").parse::<i64>().ok()).max().unwrap_or(0);
    let mut used_rsrcs: Vec<&str> = Vec::new();
    if all_resources {
        used_rsrcs.extend(rsrcs.iter().map(|r| r.get("rsrc_id")));
    }
    for a in &assignments {
        let id = a.get("rsrc_id");
        if !used_rsrcs.contains(&id) && rsrc_by_id.contains_key(id) {
            used_rsrcs.push(id);
        }
    }
    let rsrc_cal_uid: HashMap<&str, i64> = used_rsrcs.iter().enumerate().map(|(i, id)| (*id, max_cal + 1 + i as i64)).collect();
    let mut working_time = HashMap::new();
    w.open("Calendars");
    let calendar_names = fitting_names(base.iter().map(|id| calendar_by_id.get(id).map_or("", |c| c.get("clndr_name"))));
    for (id, name) in base.iter().zip(&calendar_names) {
        let Some(c) = calendar_by_id.get(id) else { continue };
        let parent = calendar_by_id.get(c.get("base_clndr_id"))
.filter(|b| matches!(c.get("clndr_type"), "CA_Project" | "CA_Rsrc") && b.get("clndr_type") == "CA_Base")
.map(|b| b.get("clndr_data"));
        let (days, holidays) = effective_calendar(c.get("clndr_data"), parent);
        w.open("Calendar");
        w.leaf("UID", id);
        w.text("Name", name);
        w.leaf("IsBaseCalendar", "1");
        w.leaf("BaseCalendarUID", "-1");
        write_week(&mut w, &(days.clone(), holidays.clone()));
        w.close("Calendar");
        working_time.insert(*id, in_order((days, holidays)));
    }
    for id in used_rsrcs.iter().filter(|id| rsrc_by_id[**id].get("rsrc_type") != "RT_Mat") {
        let r = rsrc_by_id[id];
        let own = r.get("clndr_id");
        let personal = if own.is_empty() || base.contains(&own) { None } else { calendar_by_id.get(own) };
        let base_uid = match personal {
            Some(c) => Some(c.get("base_clndr_id")).filter(|b| base.contains(b)).unwrap_or(default_cal),
            None if own.is_empty() => default_cal,
            None => own,
        };
        w.open("Calendar");
        w.leaf("UID", &rsrc_cal_uid[id].to_string());
        w.text("Name", &fitting_names(std::iter::once(r.get("rsrc_name")))[0]);
        w.leaf("IsBaseCalendar", "0");
        w.leaf("BaseCalendarUID", base_uid);
        if let Some(c) = personal {
            let mut parts = effective_calendar(c.get("clndr_data"), None);
            // There a crew's calendar takes over every dated day of the calendar it stands on. Where it stands on the project's only
            // because the file asks for one, those days are its own ordinary ones, and it has to say so.
            let above = working_time.get(base_uid).map_or_else(Vec::new, |(_, dated)| dated_days_missing(&parts, dated));
            if c.get("base_clndr_id") == base_uid {
                write_week(&mut w, &parts);
                parts.1.extend(above);
            } else {
                let ordinary: Vec<_> = above.into_iter().filter_map(|(day, _)| Some((day.clone(), parts.0[weekday(&day)?].clone()))).collect();
                parts.1.extend(ordinary);
                write_week(&mut w, &parts);
            }
            working_time.insert(own, in_order(parts));
        }
        w.close("Calendar");
    }
    w.close("Calendars");

    // A repeated resource is exported once with the summed work. No single saved record represents that sum.
    let mut repeats: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for (i, a) in assignments.iter().enumerate() {
        repeats.entry((a.get("task_id"), a.get("rsrc_id"))).or_default().push(i);
    }
    // Numbered from 1, as Project does itself. Project 2024 loses every assignment of a resource whose UID is 20 when that resource stands
    // first or second in the list (28 Dec 2026: any project of 19 rows, numbered on from its tasks).
    let resource_uids: HashMap<&str, usize> = used_rsrcs.iter().enumerate().map(|(i, id)| (*id, i + 1)).collect();

    // Tasks.
    let task_by_id: HashMap<&str, Row> = tasks.iter().map(|t| (t.get("task_id"), *t)).collect();
    let (crew_of, costs_of, codes_of) = (by_field(&assignments, "task_id"), by_field(&costs, "task_id"), by_field(&task_codes, "task_id"));
    let lag_calendar = Rows::of(&doc, "SCHEDOPTIONS").each().first().map(|o| o.get("sched_calendar_on_relationship_lag").to_ascii_lowercase()).unwrap_or_default();
    let mut links_to: HashMap<&str, Vec<Row>> = HashMap::new();
    for link in Rows::of(&doc, "TASKPRED").each() { if task_by_id.contains_key(link.get("pred_task_id")) { links_to.entry(link.get("task_id")).or_default().push(link); } }
    let on = |calendar: &CalendarParts, from: &str, lag: f64| if lag > 0.0 { work_done_at(calendar, from, lag) } else if lag < 0.0 { work_begins_at(calendar, from, -lag) } else { Some(from.to_owned()) };
    // A closure, no weekend: a milestone before one waits for its end here, and must say so there.
    let shut = |from: &str, to: &str| minutes_between(from, to).is_some_and(|m| m > 4 * 1_440);
    // How Project takes a link into a task on `calendar`: the date it counts from, the date it gives, and the lag in elapsed minutes where the
    // hours would end elsewhere, because Project counts them on the calendar of the task the link leads to. `open`: where it puts milestones.
    let in_project = |link: &Row, calendar: &str, open: &HashMap<&str, String>| -> Option<(String, String, Option<i64>)> {
        let before = task_by_id.get(link.get("pred_task_id"))?;
        let ((begins, ends), lag) = (activity_dates(before), number_of(link.get("lag_hr_cnt")));
        let own = working_time.get(calendar)?;
        let here = if matches!(link.get("pred_type"), "PR_SS" | "PR_SF") { begins } else { ends };
        let there = open.get(link.get("pred_task_id")).cloned().unwrap_or_else(|| here.clone());
        let plain = on(own, &there, lag)?;
        if lag == 0.0 { return Some((there, plain, None)); }
        let end = if lag_calendar == "rcal_24hour" { minutes_later(&here, (lag * 60.0).round() as i64)? } else {
            let counted = match lag_calendar.as_str() { "rcal_successor" => calendar, "rcal_projdefault" => default_cal, _ => before.get("clndr_id") };
            on(working_time.get(counted).unwrap_or(own), &here, lag)?
        };
        let elapsed = if span_hours(own, (&end).min(&plain), (&end).max(&plain)) > 0.01 { minutes_between(&there, &end).filter(|m| *m != 0) } else { None };
        Some(if elapsed.is_some() { (there, end, elapsed) } else { (there, plain, None) })
    };
    // Project leaves a milestone at the end of the shift before it, where SAM shows the beginning of the next. What follows on another
    // calendar begins from there.
    let mut open_milestones: HashMap<&str, String> = HashMap::new();
    for _ in 0..50 {
        let mut settled = true;
        for t in tasks.iter().filter(|t| matches!(t.get("task_type"), "TT_Mile" | "TT_FinMile") && t.get("status_code") == "TK_NotStart" && matches!(t.get("cstr_type"), "" | "CS_MSOB" | "CS_MEOB")) {
            let (start, finish) = activity_dates(t);
            let here = if t.get("task_type") == "TT_FinMile" { finish } else { start };
            let Some(ends) = links_to.get(t.get("task_id")).into_iter().flatten().map(|l| in_project(l, t.get("clndr_id"), &open_milestones).map(|(_, at, _)| at)).collect::<Option<Vec<_>>>() else { continue };
            let by = ends.into_iter().chain([first_day.clone()]).max().unwrap_or_default();
            let work_between = working_time.get(t.get("clndr_id")).is_some_and(|c| span_hours(c, &by, &here) > 0.01);
            let at = if by < here && !work_between && !shut(&by, &here) { by } else { here };
            if open_milestones.get(t.get("task_id")) != Some(&at) { open_milestones.insert(t.get("task_id"), at); settled = false; }
        }
        if settled { break; }
    }
    w.open("Tasks");
    w.open("Task");
    w.leaf("UID", "0");
    w.leaf("ID", "0");
    w.leaf("OutlineNumber", "0");
    w.leaf("OutlineLevel", "0");
    w.leaf("Priority", "900");
    w.leaf("Summary", "1");
    w.leaf("IsSubproject", "0");
    w.leaf("ExternalTask", "0");
    // The project summary task carries the Project ID (its short name; the Name above is the project's name).
    w.open("ExtendedAttribute");
    w.leaf("FieldID", ID_FIELD);
    w.leaf("Value", project.get("proj_short_name"));
    w.close("ExtendedAttribute");
    // The calculation settings (retained logic, float type, critical path definition and the rest) travel beside it.
    let options = Rows::of(&doc, "SCHEDOPTIONS").each();
    let mut settings = Vec::new();
    for name in crate::msp_xml::SETTING_NAMES {
        let value = if crate::msp_xml::SETTING_FROM_PROJECT.contains(&name) { project.get(name) } else { options.first().map(|o| o.get(name)).unwrap_or("") };
        if !value.is_empty() {
            settings.push(format!("{name}={}", value.replace('|', " ")));
        }
    }
    // Each base calendar's hours per day, week, month and year (a calendar's counts are its own in the XER, not the project's).
    for (id, name) in base.iter().zip(&calendar_names) {
        if let Some(c) = calendar_by_id.get(id) {
            let hours = ["day_hr_cnt", "week_hr_cnt", "month_hr_cnt", "year_hr_cnt"].map(|f| c.get(f).replace([';', '|'], " "));
            // And its name, where it is too long for the calendar itself.
            let whole = c.get("clndr_name");
            let long = if name == whole { String::new() } else { format!(";{}", whole.replace('|', " ")) };
            if hours.iter().all(|h| !h.is_empty()) || !long.is_empty() {
                settings.push(format!("cal.{id}={}{long}", hours.join(";")));
            }
        }
    }
    if !settings.is_empty() {
        w.open("ExtendedAttribute");
        w.leaf("FieldID", SETTINGS_FIELD);
        w.leaf("Value", &settings.join("|"));
        w.close("ExtendedAttribute");
    }
    w.close("Task");
    let mut pauses: HashMap<&str, Pause> = HashMap::new();
    let mut unbegun: HashMap<&str, (String, String, f64)> = HashMap::new();
    let mut links = 0usize;
    let mut links_left_out = 0usize;
    let mut summaries = 0usize;
    let mut uid = 0usize;
    // How many rows stand under each summary so far: a task's own WBS code is its summary's with its place in it, as Project numbers them.
    let mut places: HashMap<&str, usize> = HashMap::new();
    for (wbs_row, task_row, level) in &order {
        uid += 1;
        let parent = wbs_row.as_ref().map(|r| r.get("parent_wbs_id")).or_else(|| task_row.as_ref().map(|t| t.get("wbs_id"))).unwrap_or("");
        let place = places.entry(parent).or_default();
        *place += 1;
        let place = *place;
        if let Some(r) = wbs_row {
            summaries += 1;
            w.open("Task");
            w.leaf("UID", &uid.to_string());
            w.leaf("ID", &uid.to_string());
            w.text("Name", r.get("wbs_name"));
            w.leaf("Type", "0");
            w.leaf("IsNull", "0");
            w.leaf("WBS", &rel_below_root(r.get("wbs_id")).unwrap_or_default());
            w.leaf("OutlineLevel", &level.to_string());
            w.leaf("Summary", "1");
            w.leaf("IsSubproject", "0");
            w.leaf("ExternalTask", "0");
            w.leaf("FixedCostAccrual", "3");
            w.leaf("ConstraintType", "0");
            let text = note_text(notes.get(&("WBSMEMO", r.get("wbs_id"))).map_or(&[][..], Vec::as_slice));
            if !text.is_empty() {
                w.leaf("Notes", &text);
                notes_written += 1;
            }
            w.close("Task");
            continue;
        }
        let Some(t) = task_row else { continue };
        let tid = t.get("task_id");
        let milestone = matches!(t.get("task_type"), "TT_Mile" | "TT_FinMile");
        let status = t.get("status_code");
        let hammock = matches!(t.get("task_type"), "TT_LOE" | "TT_WBS");
        let mut total = number_of(t.get("target_drtn_hr_cnt"));
        let mut remain = number_of(t.get("remain_drtn_hr_cnt"));
        // A curve may have changed remaining work after the dates were calculated. The XML reader
        // attaches assignments after reading durations, so write the full interval the work needs.
        if status == "TK_Active" && t.get("task_type") == "TT_Task"
            && let Some((minutes, _)) = assignment_minutes.get(tid)
        {
            remain = remain.max(f64::from(*minutes) / 60.0);
        }
        let (start, finish) = activity_dates(t);
        let (start, finish) = match t.get("task_type") {
            "TT_Mile" => (start.clone(), start),
            "TT_FinMile" => (finish.clone(), finish),
            _ => (start, finish),
        };
        if hammock {
            // A Level of Effort or WBS Summary task is a Fixed Duration task of the span Schedule calculated (the standard file:
            total = working_time.get(t.get("clndr_id")).map_or(0.0, |calendar| span_hours(calendar, &start, &finish));
        }
        // Microsoft Project's Duration is the work time done plus the work time left; the planned one goes to its baseline and to SAM's own
        // record. A finished task lasted from its actual start to its actual finish. In a started one the rest begins (Resume) where it must
        // to end at SAM's finish; when the done part ended before that (Stop), Project shows the task in two parts, as it was worked.
        let planned = if hammock { number_of(t.get("target_drtn_hr_cnt")) } else { total };
        let mut done = if status == "TK_NotStart" { 0.0 } else { (total - remain).max(0.0) };
        let mut pause = None;
        if !hammock && !milestone {
            let calendar = working_time.get(t.get("clndr_id"));
            match (status, calendar) {
                ("TK_Complete", Some(calendar)) => {
                    remain = 0.0;
                    let lasted = span_hours(calendar, t.get("act_start_date"), t.get("act_end_date"));
                    // Done in no working time at all, it has no length there, else Project ends it later.
                    done = if lasted > 0.0 || !t.get("act_start_date").is_empty() && !t.get("act_end_date").is_empty() { lasted } else { planned };
                }
                ("TK_Active", Some(calendar)) if t.get("task_type") == "TT_Task" => {
                    if let Some(resume) = work_begins_at(calendar, &finish, remain).filter(|r| r.as_str() >= t.get("act_start_date")) {
                        // More work time done than has gone by since the start cannot be shown there: the dates count.
                        let gone = span_hours(calendar, t.get("act_start_date"), &resume);
                        done = done.min(gone);
                        if gone - done > 0.01 {
                            pause = work_done_at(calendar, t.get("act_start_date"), done).map(|stop| (stop, resume));
                        }
                    }
                }
                _ => {}
            }
            total = done + remain;
        }
        let mine: Vec<&Row> = crew_of.get(tid).into_iter().flatten().collect();
        let work: f64 = mine.iter().filter(|a| rsrc_by_id.get(a.get("rsrc_id")).is_some_and(|r| r.get("rsrc_type") != "RT_Mat")).map(|a| work_there(a, status)).sum();
        let actual_work: f64 = mine.iter().filter(|a| rsrc_by_id.get(a.get("rsrc_id")).is_some_and(|r| r.get("rsrc_type") != "RT_Mat")).map(|a| number_of(a.get("act_reg_qty")) + number_of(a.get("act_ot_qty"))).sum();
        let expenses: Vec<&Row> = costs_of.get(tid).into_iter().flatten().collect();
        // An activity's expenses are its fixed cost there: what they come to in the end, paid or not.
        let paid: f64 = expenses.iter().map(|c| number_of(c.get("act_cost"))).sum();
        let fixed: f64 = paid + expenses.iter().map(|c| number_of(c.get("remain_cost"))).sum::<f64>();
        let spent: f64 = paid + mine.iter().map(|a| number_of(a.get("act_reg_cost")) + number_of(a.get("act_ot_cost"))).sum::<f64>();
        let to_come: f64 = fixed - paid + mine.iter().map(|a| number_of(a.get("remain_cost"))).sum::<f64>();
        let accrual = match expenses.first().map(|c| c.get("cost_load_type")) {
            Some("CL_Start") => "1",
            Some("CL_End") => "2",
            _ => "3",
        };
        let percent = match status {
            "TK_Complete" => 100.0,
            "TK_NotStart" => 0.0,
            _ if total > 0.0 => (done / total * 100.0).round(),
            _ => 0.0,
        };
        let early = (first(t, &["early_start_date"]), first(t, &["early_end_date"]));
        let late = (first(t, &["late_start_date"]), first(t, &["late_end_date"]));
        let dd = data_date.as_str();
        let or_dd = |s: &str| if s.is_empty() { dd.to_owned() } else { s.to_owned() };
        w.open("Task");
        w.leaf("UID", &uid.to_string());
        w.leaf("ID", &uid.to_string());
        w.text("Name", t.get("task_name"));
        // Project stretches a Fixed Duration task over a pause; SAM's own record keeps the type.
        w.leaf("Type", if pause.is_some() { "0" } else if hammock { "1" } else { match t.get("duration_type") { "DT_FixedRate" => "0", "DT_FixedQty" => "2", _ => "1" } });
        w.leaf("IsNull", "0");
        w.text("WBS", &match rel_below_root(t.get("wbs_id")) { Some(above) => format!("{above}.{place}"), None => place.to_string() });
        w.leaf("OutlineLevel", &level.to_string());
        w.leaf("Priority", priority(t.get("priority_type")));
        w.leaf("Start", &iso(&start));
        w.leaf("Finish", &iso(&finish));
        w.leaf("Duration", &pt(if milestone { 0.0 } else { total }));
        w.leaf("DurationFormat", "7");
        w.leaf("Work", &pt(work));
        if let Some((stop, resume)) = &pause {
            w.leaf("Stop", &iso(stop));
            w.leaf("Resume", &iso(resume));
            w.leaf("ResumeValid", "1");
            pauses.insert(tid, Pause { stop: stop.clone(), resume: resume.clone(), start: start.clone(), finish: finish.clone(), done, left: remain });
        }
        if status == "TK_NotStart" && !milestone && total > 0.0 && total < day_hours { unbegun.insert(tid, (start.clone(), finish.clone(), total)); }
        w.leaf("EffortDriven", "0");
        w.leaf("Milestone", if milestone { "1" } else { "0" });
        w.leaf("Summary", "0");
        w.leaf("IsSubproject", "0");
        w.leaf("ExternalTask", "0");
        w.leaf("EarlyStart", &iso(&or_dd(early.0)));
        w.leaf("EarlyFinish", &iso(&or_dd(early.1)));
        w.leaf("LateStart", &iso(&or_dd(late.0)));
        w.leaf("LateFinish", &iso(&or_dd(late.1)));
        if !t.get("total_float_hr_cnt").is_empty() || !t.get("free_float_hr_cnt").is_empty() {
            // In tenths of a minute, as a lag is.
            w.leaf("FreeSlack", &number_text((number_of(t.get("free_float_hr_cnt")) * 600.0).round()));
            w.leaf("TotalSlack", &number_text((number_of(t.get("total_float_hr_cnt")) * 600.0).round()));
        }
        w.leaf("FixedCost", &cents(fixed));
        w.leaf("FixedCostAccrual", accrual);
        w.leaf("PercentComplete", &number_text(percent));
        w.leaf("Cost", &cents(spent + to_come));
        if !t.get("act_start_date").is_empty() {
            w.leaf("ActualStart", &iso(t.get("act_start_date")));
        }
        if !t.get("act_end_date").is_empty() {
            w.leaf("ActualFinish", &iso(t.get("act_end_date")));
        }
        w.leaf("ActualDuration", &pt(done));
        w.leaf("ActualCost", &cents(spent));
        w.leaf("ActualWork", &pt(actual_work));
        w.leaf("RemainingDuration", &pt(remain));
        w.leaf("RemainingCost", &cents(to_come));
        // Work that has not begun waits here for the data date, and for a finished activity's own unfinished ones; one that is as late as
        // possible does not move the ones after it. Project knows none of that, so such a task says that it starts no earlier than here, as
        // its own "Reschedule uncompleted work" has it.
        let its_calendar = Some(t.get("clndr_id")).filter(|_| t.get("task_type") != "TT_Rsrc")
.or_else(|| mine.iter().filter_map(|a| rsrc_by_id.get(a.get("rsrc_id"))).map(|r| r.get("clndr_id")).find(|c| working_time.contains_key(c))).unwrap_or(t.get("clndr_id"));
        // The start a link gives the task.
        // The start a link gives the task there.
        let implied = |link: &Row| -> Option<String> {
            let (_, at, _) = in_project(link, its_calendar, &open_milestones)?;
            if matches!(link.get("pred_type"), "PR_FF" | "PR_SF") { work_begins_at(working_time.get(its_calendar)?, &at, total) } else { Some(at) }
        };
        // Microsoft Project holds one link between two tasks: the one that lets the task start last goes, and the report counts the others.
        // SAM Types has those, and SAM takes them from there when it opens the file.
        let mut links_here: Vec<(&Row, Option<String>)> = Vec::new();
        let mut second_links: Vec<&Row> = Vec::new();
        for link in links_to.get(tid).into_iter().flatten() {
            let at = implied(link);
            match links_here.iter_mut().find(|(other, _)| other.get("pred_task_id") == link.get("pred_task_id")) {
                Some(other) => {
                    links_left_out += 1;
                    second_links.push(if at > other.1 { std::mem::replace(other, (link, at)).0 } else { link });
                }
                None => links_here.push((link, at)),
            }
        }
        let limit = t.get("cstr_type");
        let late = limit == "CS_ALAP";
        let held = status == "TK_NotStart" && !hammock && (late || matches!(limit, "" | "CS_MSO" | "CS_MEO" | "CS_MSOA" | "CS_MSOB" | "CS_MEOA" | "CS_MEOB")) && !start.is_empty()
            && (late || working_time.get(its_calendar).is_some_and(|calendar| {
                let own_limit = match limit { "CS_MSO" | "CS_MSOA" => Some(t.get("cstr_date").to_owned()), "CS_MEO" | "CS_MEOA" => work_begins_at(calendar, t.get("cstr_date"), total), _ => None };
                let by = links_here.iter().filter_map(|(_, at)| at.clone()).chain(own_limit).chain([first_day.clone()]).max().unwrap_or_default();
                links_here.iter().all(|(_, at)| at.is_some()) && start > by && (span_hours(calendar, &by, &start) > 0.01 || milestone && shut(&by, &start))
            }));
        if held {
            w.leaf("ConstraintType", "4");
            w.leaf("ConstraintDate", &iso(&start));
        } else {
            w.leaf("ConstraintType", constraint(t.get("cstr_type")));
        }
        if !held && !t.get("cstr_date").is_empty() && constraint(t.get("cstr_type")) != "0" && constraint(t.get("cstr_type")) != "1" {
            w.leaf("ConstraintDate", &iso(t.get("cstr_date")));
        }
        // A limit beside another constraint is a deadline there; it counts for the float, as it does here.
        if t.get("cstr_type2") == "CS_MEOB" && !t.get("cstr_date2").is_empty() {
            w.leaf("Deadline", &iso(t.get("cstr_date2")));
        } else if held && matches!(limit, "CS_MSOB" | "CS_MEOB") && !t.get("cstr_date").is_empty() {
            w.leaf("Deadline", &iso(t.get("cstr_date")));
        }
        // A calendar on the task only where it has one of its own, or where a crew on another calendar must not move it: a task follows the
        // project's calendar there anyway. A Resource Dependent activity follows its crew's.
        let own = t.get("clndr_id");
        let crew_elsewhere = mine.iter().filter_map(|a| rsrc_by_id.get(a.get("rsrc_id"))).filter(|r| r.get("rsrc_type") != "RT_Mat")
.any(|r| !r.get("clndr_id").is_empty() && r.get("clndr_id") != own);
        let by_crew = t.get("task_type") == "TT_Rsrc" && !mine.is_empty();
        // Reading XML, Project counts the hours done on a task without a crew by a calendar of its own, Monday to Friday, 8 to 12 and 1 to 5,
        // and opens a finished one again where the project's is another. A name on the task tells it.
        let begun = status != "TK_NotStart" && !milestone && !mine.iter().any(|a| rsrc_by_id.get(a.get("rsrc_id")).is_some_and(|r| r.get("rsrc_type") != "RT_Mat"));
        let odd = || working_time.get(default_cal).is_some_and(|(days, dated): &CalendarParts| !dated.is_empty() || days.iter().enumerate().any(|(n, day)| {
            let usual: &[(&str, &str)] = if (1..=5).contains(&n) { &[("08:00", "12:00"), ("13:00", "17:00")] } else { &[] };
            !day.iter().map(|(f, t)| (f.as_str(), t.as_str())).eq(usual.iter().copied())
        }));
        let needed = !by_crew && !own.is_empty() && (own != default_cal || crew_elsewhere || begun && odd());
        w.leaf("CalendarUID", if needed { own } else { "-1" });
        w.leaf("IgnoreResourceCalendar", if needed && !milestone { "1" } else { "0" });
        let text = note_text(notes.get(&("TASKMEMO", tid)).map_or(&[][..], Vec::as_slice));
        if !text.is_empty() {
            w.leaf("Notes", &text);
            notes_written += 1;
        }
        w.leaf("PhysicalPercentComplete", &number_text(number_of(t.get("phys_complete_pct")).round()));
        let mut elapsed_lags: Vec<String> = Vec::new();
        for (p, _) in &links_here {
            let Some(pu) = uid_of_task.get(p.get("pred_task_id")) else { continue };
            links += 1;
            w.open("PredecessorLink");
            w.leaf("PredecessorUID", &pu.to_string());
            w.leaf("Type", link_type(p.get("pred_type")));
            w.leaf("CrossProject", "0");
            match in_project(p, its_calendar, &open_milestones).and_then(|(_, _, elapsed)| elapsed) {
                Some(minutes) => {
                    w.leaf("LinkLag", &(minutes * 10).to_string());
                    w.leaf("LagFormat", "8");
                    let said = format!("{minutes}={}", p.get("lag_hr_cnt"));
                    if !elapsed_lags.contains(&said) { elapsed_lags.push(said); }
                }
                None => {
                    w.leaf("LinkLag", &number_text(number_of(p.get("lag_hr_cnt")) * 600.0));
                    w.leaf("LagFormat", "7");
                }
            }
            w.close("PredecessorLink");
        }
        // The Activity ID and SAM's own types, which Microsoft Project has no field for (read back by SAM).
        w.open("ExtendedAttribute");
        w.leaf("FieldID", ID_FIELD);
        w.leaf("Value", t.get("task_code"));
        w.close("ExtendedAttribute");
        let planned_text = pt(planned);
        w.open("ExtendedAttribute");
        w.leaf("FieldID", TYPES_FIELD);
        let mut types = [
                t.get("task_type"), t.get("duration_type"), t.get("complete_pct_type"), t.get("cstr_type"), t.get("cstr_type2"), t.get("cstr_date2"),
                t.get("expect_end_date"), t.get("suspend_date"), t.get("resume_date"), t.get("external_early_start_date"), t.get("external_late_end_date"),
                t.get("phys_complete_pct"), t.get("priority_type"), t.get("auto_compute_act_flag"),
                if (planned - total).abs() > 0.001 && !milestone { planned_text.as_str() } else { "" },
                if !needed && own != default_cal { own } else { "" },
                if held { start.as_str() } else { "" },
                if held { t.get("cstr_date") } else { "" },
                &elapsed_lags.join(","),
            ]
.map(|v| v.replace('|', " "))
.join("|");
        // A text there has 255 characters. A link that would not fit whole is not there at all.
        for (n, link) in second_links.iter().filter_map(|l| Some((uid_of_task.get(l.get("pred_task_id"))?, l))).enumerate() {
            let said = format!("{}{}:{}:{}", if n == 0 { "|" } else { "," }, link.0, link.1.get("pred_type").trim_start_matches("PR_"), link.1.get("lag_hr_cnt"));
            if types.len() + said.len() > 255 { break; }
            types.push_str(&said);
        }
        w.leaf("Value", &types);
        w.close("ExtendedAttribute");
        let mut records = std::collections::BTreeMap::new();
        for a in &mine {
            let id = a.get("rsrc_id");
            let Some(&resource_uid) = resource_uids.get(id) else { continue };
            if repeats[&(tid, id)].len() != 1 {
                continue;
            }
            let key = (t.get("task_code").to_owned(), rsrc_by_id[id].get("rsrc_short_name").to_owned());
            if let Some(record) = typed.get(&key) {
                let row: serde_json::Value = serde_json::from_str(record).map_err(|e| format!("Activity {} has an unreadable assignment: {e}", key.0))?;
                records.insert(resource_uid, row);
            }
        }
        if !records.is_empty() {
            w.open("ExtendedAttribute");
            w.leaf("FieldID", ASSIGNMENT_FIELD);
            w.leaf("Value", &serde_json::to_string(&records).map_err(|e| e.to_string())?);
            w.close("ExtendedAttribute");
        }
        for c in &customs {
            if let Some(value) = c.values.get(tid) {
                w.open("ExtendedAttribute");
                w.leaf("FieldID", &c.field.to_string());
                w.leaf("Value", value);
                w.close("ExtendedAttribute");
            }
        }
        if let Some(planned) = planned_tasks.get(t.get("task_code")) {
            write_baseline(&mut w, planned, true);
        }
        for a in actv_types.iter().enumerate() {
            let (i, ty) = a;
            let code = codes_of.get(tid).into_iter().flatten().find(|x| x.get("actv_code_type_id") == ty.get("actv_code_type_id"));
            if let Some(c) = code {
                w.open("OutlineCode");
                w.leaf("FieldID", &TASK_CODES[i].to_string());
                w.leaf("ValueID", c.get("actv_code_id"));
                w.close("OutlineCode");
            }
        }
        w.close("Task");
    }
    w.close("Tasks");

    // Resources.
    w.open("Resources");
    let units: HashMap<&str, &str> = Rows::of(&doc, "UMEASURE").each().iter().map(|u| (u.get("unit_id"), u.get("unit_abbrev"))).collect();
    let rate_rows = Rows::of(&doc, "RSRCRATE").each();
    for (i, id) in used_rsrcs.iter().enumerate() {
        let r = rsrc_by_id[id];
        let material = r.get("rsrc_type") == "RT_Mat";
        let mut mine: Vec<Row> = rate_rows.iter().filter(|x| x.get("rsrc_id") == *id).copied().collect();
        mine.sort_by_key(|x| x.get("start_date"));
        w.open("Resource");
        w.leaf("UID", &(i + 1).to_string());
        w.leaf("ID", &(i + 1).to_string());
        w.text("Name", r.get("rsrc_name"));
        w.leaf("Type", if material { "0" } else { "1" });
        w.leaf("IsNull", "0");
        w.text("Initials", r.get("rsrc_short_name"));
        if material {
            if let Some(unit) = units.get(r.get("unit_id")).filter(|u| !u.is_empty()) {
                w.leaf("MaterialLabel", unit);
            }
        }
        if !r.get("employee_code").is_empty() {
            w.leaf("Code", r.get("employee_code"));
        }
        if !r.get("email_addr").is_empty() {
            w.leaf("EmailAddress", r.get("email_addr"));
        }
        if !material {
            // How much of it there is: the first capacity its prices give, else one.
            let most = mine.iter().map(|x| x.get("max_qty_per_hr")).find(|q| !q.is_empty()).map_or(1.0, number_of);
            w.leaf("MaxUnits", &number_text(most));
        }
        // What an hour (or a unit of a material) costs, and an hour of overtime.
        let overtime = if r.get("ot_flag") == "Y" { Some(number_of(r.get("ot_factor"))).filter(|f| *f > 0.0).unwrap_or(1.0) } else { 0.0 };
        let tables: Vec<Vec<(String, f64)>> = ["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"].map(|p| price_rows(&mine, p)).into();
        let now = tables[0].first().map_or(0.0, |(_, price)| *price);
        w.leaf("StandardRate", &number_text(now));
        w.leaf("StandardRateFormat", if material { "8" } else { "2" });
        if !material {
            w.leaf("OvertimeRate", &number_text(now * overtime));
            w.leaf("OvertimeRateFormat", "2");
        }
        w.leaf("CostPerUse", "0");
        w.leaf("CalendarUID", &if material { "-1".to_owned() } else { rsrc_cal_uid[id].to_string() });
        let text = r.get("rsrc_notes");
        if !text.trim().is_empty() {
            w.leaf("Notes", &sam_domain::rich_text::from_compat_memo(text).map_or_else(|_| text.to_owned(), |html| sam_domain::rich_text::to_plain(&html)));
            notes_written += 1;
        }
        w.leaf("IsEnterprise", "0");
        for (ti, ty) in rcat_types.iter().enumerate() {
            let found = Rows::of(&doc, "RSRCRCAT").each().into_iter().find(|x| x.get("rsrc_id") == *id && x.get("rsrc_catg_type_id") == ty.get("rsrc_catg_type_id"));
            if let Some(c) = found {
                w.open("OutlineCode");
                w.leaf("FieldID", &RESOURCE_CODES[ti].to_string());
                w.leaf("ValueID", c.get("rsrc_catg_id"));
                w.close("OutlineCode");
            }
        }
        if tables.iter().any(|t| !t.is_empty()) {
            w.open("Rates");
            for (table, rows) in tables.iter().enumerate() {
                for (n, (from, price)) in rows.iter().enumerate() {
                    w.open("Rate");
                    // The first price holds from the beginning of time, as in Project's own files; each later one from its day.
                    w.leaf("RatesFrom", &if n == 0 { "1984-01-01T00:00:00".to_owned() } else { iso(from) });
                    w.leaf("RatesTo", &rows.get(n + 1).map_or_else(|| "2049-12-31T23:59:00".to_owned(), |(next, _)| iso(next)));
                    w.leaf("RateTable", &table.to_string());
                    w.leaf("StandardRate", &number_text(*price));
                    w.leaf("StandardRateFormat", if material { "8" } else { "2" });
                    w.leaf("OvertimeRate", &number_text(price * overtime));
                    w.leaf("OvertimeRateFormat", "2");
                    w.leaf("CostPerUse", "0");
                    w.close("Rate");
                }
            }
            w.close("Rates");
        }
        w.close("Resource");
    }
    w.close("Resources");

    // Assignments.
    w.open("Assignments");
    let mut next = 1usize;
    let (mut assignments_written, mut assignments_skipped, mut assignments_merged) = (0usize, 0usize, 0usize);
    // Microsoft Project holds one assignment per resource per task (and SAM reads it so): a resource assigned to one activity
    // more than once (a source file may hold several rows, each with its own price) is written once, with the rows' work and
    // costs added.
    for (index, a) in assignments.iter().enumerate() {
        let (Some(tu), Some(ru)) = (uid_of_task.get(a.get("task_id")), resource_uids.get(a.get("rsrc_id"))) else {
            assignments_skipped += 1;
            continue;
        };
        let same = &repeats[&(a.get("task_id"), a.get("rsrc_id"))];
        if same[0] != index {
            assignments_merged += 1;
            continue;
        }
        let total = |field: &str| -> f64 { same.iter().map(|i| number_of(assignments[*i].get(field))).sum() };
        assignments_written += 1;
        let act_work = total("act_reg_qty") + total("act_ot_qty");
        let remain_work = total("remain_qty");
        let target = total("target_qty");
        let percent = if act_work + remain_work > 0.0 { (act_work / (act_work + remain_work) * 100.0).round() } else { 0.0 };
        // Work on a started task began when it did, not where the rest of it begins, and lies within the task. Its amount is what was done
        // and what is left; the planned amount is the baseline's.
        let task = task_by_id.get(a.get("task_id")).copied();
        let (task_start, task_end, status) = task.map_or(("", "", ""), |t| (t.get("act_start_date"), t.get("act_end_date"), t.get("status_code")));
        let labor = rsrc_by_id.get(a.get("rsrc_id")).is_some_and(|r| r.get("rsrc_type") != "RT_Mat");
        let whole = if labor { same.iter().map(|i| work_there(&assignments[*i], status)).sum() } else { target };
        let mut start = first(a, &["act_start_date", "restart_date", "target_start_date"]);
        let mut end = first(a, &["act_end_date", "reend_date", "target_end_date"]);
        if !task_start.is_empty() {
            start = if a.get("act_start_date").is_empty() { task_start } else { start.max(task_start) };
            if !task_end.is_empty() {
                start = start.min(task_end);
                end = end.min(task_end);
            }
            end = end.max(start);
        }
        w.open("Assignment");
        w.leaf("UID", &next.to_string());
        next += 1;
        w.leaf("TaskUID", &tu.to_string());
        w.leaf("ResourceUID", &ru.to_string());
        w.leaf("PercentWorkComplete", &number_text(percent));
        if !a.get("act_end_date").is_empty() {
            w.leaf("ActualFinish", &iso(end));
        }
        let (paid, to_pay) = (total("act_reg_cost") + total("act_ot_cost"), total("remain_cost"));
        w.leaf("ActualCost", &cents(paid));
        w.leaf("ActualOvertimeCost", &cents(total("act_ot_cost")));
        w.leaf("ActualOvertimeWork", &pt(total("act_ot_qty")));
        if !a.get("act_start_date").is_empty() || !task_start.is_empty() && act_work > 0.0 {
            w.leaf("ActualStart", &iso(start));
        }
        w.leaf("ActualWork", &pt(act_work));
        w.leaf("Cost", &cents(paid + to_pay));
        let table = match a.get("rate_type") { "COST_PER_QTY2" => "1", "COST_PER_QTY3" => "2", "COST_PER_QTY4" => "3", "COST_PER_QTY5" => "4", _ => "0" };
        w.leaf("CostRateTable", table);
        w.leaf("Delay", &number_text((number_of(a.get("relag_drtn_hr_cnt")) * 600.0).round()));
        w.leaf("Finish", &iso(end));
        w.leaf("OvertimeWork", &pt(0.0));
        w.leaf("RegularWork", &pt(whole));
        w.leaf("RemainingCost", &cents(to_pay));
        w.leaf("RemainingWork", &pt(remain_work));
        w.leaf("Start", &iso(start));
        if let Some(pause) = pauses.get(a.get("task_id")) {
            w.leaf("Stop", &iso(&pause.stop));
            w.leaf("Resume", &iso(&pause.resume));
        }
        // A material counts its units, whatever the task's length; anybody else works at a rate.
        w.leaf("Units", &number_text(if labor { total("target_qty_per_hr").max(0.0) } else { whole }));
        w.leaf("Work", &pt(whole));
        w.leaf("WorkContour", "0");
        if let Some(planned) = task.and_then(|t| planned_work.get(&(t.get("task_code"), rsrc_by_id[a.get("rsrc_id")].get("rsrc_short_name")))) {
            write_baseline(&mut w, planned, false);
        }
        w.close("Assignment");
    }
    // A pause lives in a task's assignments. For a task with none, Project itself writes one of nobody (-65535), its hours those of the
    // duration, and so does SAM; without it Project ends such a task too late. One that has not started has a row as well: without it
    // Project makes a day of anything shorter.
    for (row, task_uid) in tasks.iter().filter_map(|t| Some((t.get("task_id"), *uid_of_task.get(t.get("task_id"))?))) {
        if crew_of.get(row).into_iter().flatten().any(|a| resource_uids.contains_key(a.get("rsrc_id"))) { continue }
        if let Some((start, finish, hours)) = unbegun.get(row) {
            w.open("Assignment");
            w.leaf("UID", &next.to_string());
            next += 1;
            w.leaf("TaskUID", &task_uid.to_string());
            w.leaf("ResourceUID", "-65535");
            w.leaf("Finish", &iso(finish));
            w.leaf("RegularWork", &pt(*hours));
            w.leaf("RemainingWork", &pt(*hours));
            w.leaf("Start", &iso(start));
            w.leaf("Units", "1");
            w.leaf("Work", &pt(*hours));
            w.leaf("WorkContour", "0");
            w.close("Assignment");
            continue;
        }
        let Some(pause) = pauses.get(row) else { continue };
        w.open("Assignment");
        w.leaf("UID", &next.to_string());
        next += 1;
        w.leaf("TaskUID", &task_uid.to_string());
        w.leaf("ResourceUID", "-65535");
        w.leaf("ActualStart", &iso(&pause.start));
        w.leaf("ActualWork", &pt(pause.done));
        w.leaf("Finish", &iso(&pause.finish));
        w.leaf("RegularWork", &pt(pause.done + pause.left));
        w.leaf("RemainingWork", &pt(pause.left));
        w.leaf("Start", &iso(&pause.start));
        w.leaf("Stop", &iso(&pause.stop));
        w.leaf("Resume", &iso(&pause.resume));
        w.leaf("Units", "1");
        w.leaf("Work", &pt(pause.done + pause.left));
        w.leaf("WorkContour", "0");
        w.close("Assignment");
    }
    w.close("Assignments");
    w.depth = 0;
    let mut text = w.out;
    text.push_str("</Project>");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    let about_assignments: Vec<String> = [
        (assignments_skipped, format!("{} assignments name an activity or resource that is not in the project, so they were left out.", assignments_skipped)),
        (assignments_merged, format!("{} assignments repeat a resource on the same activity. Microsoft Project holds one, so their work and costs were added to the first.", assignments_merged)),
    ].into_iter().filter(|(n, _)| *n > 0).map(|(_, said)| said).collect();
    let mut remarks = about_assignments.clone();
    if links_left_out > 0 {
        remarks.push(format!("{} links were left out, because the same two activities are already linked and Microsoft Project holds one link between them.", links_left_out));
    }
    if !fields_left_out.is_empty() {
        remarks.push(format!("Microsoft Project has no custom field left for: {}.", fields_left_out.join(", ")));
    }
    let report = MspExportReport {
        profile: "msp-xml-2002-3-v1",
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.len(),
        activities: tasks.len(),
        summary_tasks: summaries,
        relationships: links,
        calendars: base.len() + used_rsrcs.len(),
        notes_written,
        notes_left_out: 0,
        assignments: assignments_written,
        assignments_left_out: assignments_skipped + assignments_merged,
        assignments_left_out_reason: about_assignments.join(" "),
        fields_left_out,
        remarks,
        note: "",
    };
    Ok(MspExport { bytes, report })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_counts_working_hours_less_holidays() {
        let data = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||3()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||4()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||5()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||6()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||7()())))(0||Exceptions()((0||0(d|46493)())))))";
        // 29 March to 30 April 2027: five weeks of 40 hours less the 16 April holiday (the standard Level of Effort: PT192H).
        assert_eq!(span_hours(&calendar_parts(data), "2027-03-29 08:00", "2027-04-30 17:00"), 192.0);
    }

    #[test]
    fn durations_are_iso_hours() {
        assert_eq!(pt(40.0), "PT40H0M0S");
        assert_eq!(pt(0.5), "PT0H30M0S");
    }

    #[test]
    fn an_active_task_keeps_enough_time_for_the_longest_unlagged_assignment() {
        let file = concat!(
            "ERMHDR\t17.12\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\tclndr_id\tplan_start_date\tlast_recalc_date\n",
            "%R\t1\tWork\t1\t2027-04-19 08:00\t2027-04-28 08:00\n",
            "%T\tPROJWBS\n%F\tproj_node_flag\twbs_id\twbs_name\n%R\tY\t1\tWork\n",
            "%T\tCALENDAR\n%F\tclndr_id\tclndr_name\n%R\t1\tWeekdays\n",
            "%T\tTASK\n%F\ttask_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\tduration_type\tact_start_date\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\n",
            "%R\t1\t1\t1\tA\tWork\tTT_Task\tTK_Active\tDT_FixedRate\t2027-04-26 08:00\t80\t71.316667\n",
            "%T\tRSRC\n%F\trsrc_id\trsrc_name\trsrc_short_name\tclndr_id\n%R\t1\tCrew\tCrew\t1\n",
            "%T\tTASKRSRC\n%F\ttask_id\trsrc_id\ttarget_qty\ttarget_qty_per_hr\tremain_qty\tremain_qty_per_hr\trelag_drtn_hr_cnt\n",
            "%R\t1\t1\t160\t2\t154.4\t2\t0\n%E\n",
);
        for (work, expected) in [("154.4\t2\t0", 4632), ("154.4\t2\t1", 4279), ("80\t2\t0", 4279)] {
            let source = file.replace("154.4\t2\t0", work);
            let xml = export(source.as_bytes(), "2027-04-28 08:00", MspVersion::Xml2010).unwrap();
            let context = crate::project_import::ImportContext {
                automatic_scheduling: false, level_during_scheduling: false,
                recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true,
            };
            let read = crate::msp_xml::preview(crate::msp_xml::Format::Xml, xml.bytes, context).unwrap();
            let task = &read.document.input.activities[0];
            assert_eq!(task.remaining_duration_hours.unwrap().minutes(), expected, "{work}");
        }
    }

    #[test]
    fn a_local_day_off_overrides_inherited_shifts_without_replacing_the_week() {
        let parent = "(0||Exceptions()((0||0(d|46493)((0||0(s|08:00|f|12:00)())))(0||1(d|46494)())))";
        let local = "(0||2()((0||0(s|06:00|f|16:00)())))(0||Exceptions()((0||0(d|46493)())))";
        let (week, dated) = effective_calendar(local, Some(parent));
        assert_eq!(week[1], vec![("06:00".to_owned(), "16:00".to_owned())]);
        assert_eq!(dated, vec![("2027-04-16T00:00:00".to_owned(), vec![]), ("2027-04-17T00:00:00".to_owned(), vec![])]);
    }

    #[test]
    fn a_calendar_name_is_cut_to_what_that_program_takes_and_stays_the_only_one() {
        let long = "Five days a week, ten hours a day, winter shutdown and all statutory holidays";
        let names = fitting_names([long, "Site", long, "Équipe de nuit"].into_iter());
        assert_eq!(names, ["Five days a week, ten hours a day, winter shutdown", "Site", "Five days a week, ten hours a day, winter shutd (2)", "Équipe de nuit"]);
        assert!(names.iter().all(|n| n.encode_utf16().count() <= CALENDAR_NAME));
    }

    #[test]
    fn a_shift_is_read_whether_its_start_or_its_end_comes_first() {
        let of = |shift: &str| calendar_parts(&format!("(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0({shift})()))))(0||Exceptions()((0||0(d|46489)((0||0({shift})())))))))"));
        assert_eq!(of("f|17:00|s|07:00"), of("s|07:00|f|17:00"));
        assert_eq!(of("f|17:00|s|7:00").0[1], [("07:00".to_owned(), "17:00".to_owned())]);
    }

    #[test]
    fn calendar_gives_working_times_and_holidays() {
        let data = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||7()())))(0||Exceptions()((0||0(d|46493)())))))";
        let (days, holidays) = calendar_parts(data);
        assert!(days[0].is_empty());
        assert_eq!(days[1], vec![("08:00".to_owned(), "12:00".to_owned()), ("13:00".to_owned(), "17:00".to_owned())]);
        assert_eq!(holidays, vec![("2027-04-16T00:00:00".to_owned(), vec![])]);
    }

    #[test]
    fn outline_codes_use_only_the_ten_fields_for_each_kind() {
        let write = |tasks: usize, resources: usize| {
            let mut file = String::from("ERMHDR\t17.12\n%T\tPROJECT\n%F\tproj_id\n%R\t1\n%T\tPROJWBS\n%F\tproj_node_flag\twbs_id\n%R\tY\t1\n");
            file.push_str("%T\tACTVTYPE\n%F\tactv_code_type_scope\tactv_code_type\n");
            for n in 1..=tasks {
                file.push_str(&format!("%R\tAS_Project\tGroup {n}\n"));
            }
            file.push_str("%T\tRCATTYPE\n%F\trsrc_catg_type\n");
            for n in 1..=resources {
                file.push_str(&format!("%R\tCrew {n}\n"));
            }
            file.push_str("%E\n");
            export(file.as_bytes(), "2026-01-01 08:00", MspVersion::Xml2010)
        };
        let xml = String::from_utf8(write(10, 10).unwrap().bytes).unwrap();
        let declarations = xml.split_once("<ExtendedAttributes>").unwrap().1.split_once("</ExtendedAttributes>").unwrap().0;
        let declarations = declarations.lines().map(str::trim).collect::<String>();
        assert_eq!(declarations.matches("<FieldName>").count(), 24);
        for (id, name) in [(188744096, "Outline Code1"), (188744114, "Outline Code10"), (205521174, "Outline Code1"), (205521192, "Outline Code10")] {
            assert!(declarations.contains(&format!("<FieldID>{id}</FieldID><FieldName>{name}</FieldName>")));
        }
        // An eleventh activity code goes into a text field; an eleventh resource code has nowhere to go, and the report names it.
        let more = write(11, 1).unwrap();
        assert!(more.report.fields_left_out.is_empty());
        assert!(String::from_utf8(more.bytes).unwrap().contains("<FieldName>Text5</FieldName>"));
        assert_eq!(write(1, 11).unwrap().report.fields_left_out.len(), 1);
    }

    #[test]
    fn a_working_exception_keeps_its_shifts() {
        let data = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|08:00|f|16:00)())))(0||7()())))(0||Exceptions()((0||0(d|46493)())(0||1(d|46494)((0||0(s|08:00|f|12:00)())))))))";
        let (_, dated) = calendar_parts(data);
        assert_eq!(dated, vec![("2027-04-16T00:00:00".to_owned(), vec![]), ("2027-04-17T00:00:00".to_owned(), vec![("08:00".to_owned(), "12:00".to_owned())])]);
        // Saturday 17 April works four hours on its own shifts: two days of the span, 4 h and the Monday 8 h.
        assert_eq!(span_hours(&calendar_parts(data), "2027-04-17 00:00", "2027-04-17 23:00"), 4.0);
        // Friday's holiday is stepped over; work ends at the end of a shift and begins at the start of one.
        let week = calendar_parts(data);
        assert_eq!(work_done_at(&week, "2027-04-12 08:00", 8.0).as_deref(), Some("2027-04-12 16:00"));
        assert_eq!(work_done_at(&week, "2027-04-12 08:00", 10.0).as_deref(), Some("2027-04-17 10:00"));
        assert_eq!(work_done_at(&week, "2027-04-12 08:00", 0.0).as_deref(), Some("2027-04-12 08:00"));
        assert_eq!(work_begins_at(&week, "2027-04-19 16:00", 8.0).as_deref(), Some("2027-04-19 08:00"));
        assert_eq!(work_begins_at(&week, "2027-04-19 16:00", 10.0).as_deref(), Some("2027-04-17 10:00"));
        assert_eq!(work_begins_at(&week, "2027-04-19 16:00", 0.0).as_deref(), Some("2027-04-19 16:00"));
        assert_eq!(work_done_at(&(vec![vec![]; 7], vec![]), "2027-04-12 08:00", 1.0), None);
        // A night shift to midnight, and a calendar that never stops.
        let shift = |from: &str| (vec![vec![(from.to_owned(), "00:00".to_owned())]; 7], vec![]);
        assert_eq!(span_hours(&shift("23:00"), "2027-04-12 08:00", "2027-04-14 08:00"), 2.0);
        assert_eq!(work_done_at(&shift("00:00"), "2027-04-12 08:00", 30.0).as_deref(), Some("2027-04-13 14:00"));
        assert_eq!(work_begins_at(&shift("00:00"), "2027-04-13 14:00", 30.0).as_deref(), Some("2027-04-12 08:00"));
    }
}
