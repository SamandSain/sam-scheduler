//! MSPDI (Microsoft Project XML) reader: the file becomes the neutral `Project`.
//!
//! Read through the same strict parser as XML (no DTD, no entities beyond the five, no foreign
//! encodings). Everything SAM has no place for and that would change the schedule is refused;
//! display and computed elements are counted in `ignored` and reported.
use super::{Assignment, Calendar, Link, Project, Resource, Result, SamTypes, Task, more, sam_date};
use crate::xml::CompatXmlDocument;
use sam_domain::mspdi::{Exception, Rate, RateSheet};

/// The word among the saved settings of a file that is Microsoft Project's own with SAM's changes in it.
pub(crate) const MERGED: &str = "merged";
pub(crate) const NS: &str = "http://schemas.microsoft.com/project";

pub(super) struct Doc(CompatXmlDocument);
impl Doc {
    pub(super) fn kids(&self, i: usize) -> &[usize] {
        self.0.kids(i)
    }
    pub(super) fn named(&self, i: usize) -> Option<&str> {
        (self.0.namespace_of(i) == NS).then(|| self.0.local_name(i))
    }
    pub(super) fn kid(&self, i: usize, name: &str) -> Option<usize> {
        self.0.kids(i).iter().copied().find(|&k| self.named(k) == Some(name))
    }
    pub(super) fn text(&self, i: usize, name: &str) -> Option<String> {
        self.kid(i, name).map(|k| self.0.text_of(k).trim().to_owned())
    }
    fn custom_value(&self, node: usize, field: &str) -> Option<String> {
        self.0.kids(node).iter().copied()
.find(|&x| self.named(x) == Some("ExtendedAttribute") && self.text(x, "FieldID").as_deref() == Some(field))
.and_then(|x| self.text(x, "Value")).filter(|v| !v.is_empty())
    }
    /// Notes with their line breaks, without anything a note cannot hold; None for none.
    fn notes(&self, i: usize) -> Option<String> {
        let text = self.text(i, "Notes")?.replace("\r\n", "\n").replace('\r', "\n");
        let text: String = text.trim().chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
        (!text.is_empty()).then_some(text)
    }
    fn at(&self, i: usize, message: &str) -> String {
        format!("{message} (byte {})", self.0.start_of(i))
    }
}

thread_local! {
    /// How many dates and durations of the file being read held seconds and were rounded to the minute.
    static ROUNDED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// One more time rounded to the minute; `rounding_note` tells how many.
pub(super) fn rounded() {
    ROUNDED.with(|n| n.set(n.get() + 1));
}
/// Says in the import report how many times were rounded since the last file, and starts counting again.
pub(super) fn rounding_note(p: &mut Project) {
    let rounded = ROUNDED.with(|n| n.replace(0));
    if rounded > 0 {
        p.notes.push(format!("Dates and durations with seconds, rounded to the nearest minute: {rounded}. SAM keeps no finer time than that."));
    }
}

/// Microsoft Project writes `PT8H0M0S`, and `PT57H8M24S` where work divided unevenly: to the nearest minute, which is as fine as SAM
/// keeps time. Assignments may hold parts of a second (`PT77H59M54.94S`), and other programs a day part (`P1DT8H0M0S`).
pub(crate) fn iso_minutes(text: &str, what: &str) -> Result<i64> {
    let bad = || format!("{what} {text:?} is not a duration such as PT8H0M0S");
    let whole = text.trim();
    let (sign, rest) = whole.strip_prefix('-').map_or((1., whole), |rest| (-1., rest));
    let rest = rest.strip_prefix('P').ok_or_else(bad)?;
    let (mut seconds, mut digits, mut clock, mut any) = (0f64, String::new(), false, false);
    for c in rest.chars() {
        match c {
            '0'..='9' | '.' => digits.push(c),
            'T' if digits.is_empty() && !clock => clock = true,
            'D' | 'H' | 'M' | 'S' if clock != (c == 'D') => {
                let n: f64 = digits.parse().map_err(|_| bad())?;
                digits.clear();
                any = true;
                seconds += n * match c { 'D' => 86_400., 'H' => 3_600., 'M' => 60., _ => 1. };
            }
            _ => return Err(bad()),
        }
    }
    if !digits.is_empty() || !clock && !any || !seconds.is_finite() || seconds > 1e13 {
        return Err(bad());
    }
    let minutes = (seconds / 60.).round();
    if (minutes * 60. - seconds).abs() > 1e-6 {
        ROUNDED.with(|n| n.set(n.get() + 1));
    }
    Ok((sign * minutes) as i64)
}

/// `sam_date`, a date that holds seconds rounded to the nearest minute.
pub(super) fn file_date(text: &str, what: &str) -> Result<String> {
    let t = text.trim();
    match chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S") {
        Ok(at) if chrono::Timelike::second(&at) != 0 => {
            ROUNDED.with(|n| n.set(n.get() + 1));
            let at = at + chrono::Duration::seconds(30);
            Ok(at.format("%Y-%m-%d %H:%M").to_string())
        }
        _ => sam_date(t, what),
    }
}

fn number<T: std::str::FromStr>(text: &str, what: &str) -> Result<T> {
    text.trim().parse().map_err(|_| format!("{what} {text:?} is not a whole number"))
}
fn flag(text: &str) -> bool {
    matches!(text.trim(), "1" | "true")
}
fn clock(text: &str, what: &str) -> Result<String> {
    let t = text.trim();
    // 24:00:00 is the end of the day (SAM's own export writes a shift that ends at midnight so).
    let ok = t.len() == 8 && t.as_bytes()[2] == b':' && t.as_bytes()[5] == b':' && &t[6..] == "00"
        && (t[..5] == *"24:00" || (t[..2].parse::<u32>().is_ok_and(|h| h < 24) && t[3..5].parse::<u32>().is_ok_and(|m| m < 60)));
    if !ok {
        return Err(format!("{what} {text:?} is not a time such as 08:00:00"));
    }
    Ok(t[..5].to_owned())
}
/// A shift that ends at 00:00 (Microsoft Project's way) or 24:00 ends at midnight, the end of its day.
pub(super) fn shift_end(to: String) -> String {
    if to == "00:00" { "24:00".to_owned() } else { to }
}

const PROJECT_READ: &[&str] = &[
    "Name", "Title", "StartDate", "StatusDate", "ScheduleFromStart", "MinutesPerDay", "MinutesPerWeek", "DaysPerMonth", "CalendarUID",
    "Calendars", "Tasks", "Resources", "Assignments", "ExtendedAttributes", "CurrencyCode", "HonorConstraints", "OutlineCodes", "BuildNumber",
];
const TASK_READ: &[&str] = &[
    "UID", "ID", "Name", "Active", "Type", "IsNull", "WBS", "OutlineNumber", "OutlineLevel", "Summary", "Milestone", "Manual", "Duration", "RemainingDuration",
    "ActualStart", "ActualFinish", "PercentComplete", "PhysicalPercentComplete", "ConstraintType", "ConstraintDate", "CalendarUID", "IgnoreResourceCalendar", "PredecessorLink", "ExtendedAttribute",
    "Notes", "Priority", "Deadline", "FixedCost", "FixedCostAccrual", "Baseline", "OutlineCode",
];

pub(crate) fn project(bytes: &[u8]) -> Result<Project> {
    let d = Doc(CompatXmlDocument::parse_any_root(bytes.to_vec())?);
    let root = 0;
    if d.named(root) != Some("Project") {
        return Err(format!("Expected a Microsoft Project XML root Project in the namespace {NS}"));
    }
    let mut p = Project { days_per_month: 20, minutes_per_day: 480, minutes_per_week: 2400, ..Project::default() };
    let ignore = |p: &mut Project, path: String| *p.ignored.entry(path).or_default() += 1;
    ROUNDED.with(|n| n.set(0));
    for &k in d.0.kids(root) {
        let name = d.0.local_name(k).to_owned();
        if d.named(k).is_none() {
            return Err(d.at(k, &format!("Element {name} is outside the Microsoft Project namespace")));
        }
        if !PROJECT_READ.contains(&name.as_str()) {
            ignore(&mut p, format!("Project/{name}"));
        }
    }
    p.from_finish = d.text(root, "ScheduleFromStart").is_some_and(|v| !flag(&v));
    p.name = d.text(root, "Name").filter(|n| !n.is_empty()).or_else(|| d.text(root, "Title")).unwrap_or_default();
    let start = d.text(root, "StartDate").ok_or("The project has no StartDate")?;
    p.start = file_date(&start, "StartDate")?;
    p.status = d.text(root, "StatusDate").filter(|s| !s.is_empty() && s != "NA").map(|s| file_date(&s, "StatusDate")).transpose()?;
    if let Some(v) = d.text(root, "MinutesPerDay") {
        p.minutes_per_day = number(&v, "MinutesPerDay")?;
    }
    if let Some(v) = d.text(root, "MinutesPerWeek") {
        p.minutes_per_week = number(&v, "MinutesPerWeek")?;
    }
    if let Some(v) = d.text(root, "DaysPerMonth") {
        p.days_per_month = number(&v, "DaysPerMonth")?;
    }
    if p.minutes_per_day <= 0 || p.minutes_per_week <= 0 || p.days_per_month <= 0 {
        return Err("MinutesPerDay, MinutesPerWeek and DaysPerMonth must be positive".into());
    }
    p.default_calendar = number(&d.text(root, "CalendarUID").ok_or("The project names no CalendarUID")?, "CalendarUID")?;
    p.currency = d.text(root, "CurrencyCode").filter(|c| !c.trim().is_empty());
    // The one flag the program writes the other way round: 0 is "tasks will always honor their constraint dates".
    p.honors = d.text(root, "HonorConstraints").is_some_and(|v| v == "0" || v == "false");
    (p.fields, p.codes) = (more::fields(&d, root), more::codes(&d, root));
    // The aliases that carry the SAM activity ID and SAM's own types on export (Text1 and Text2 extended attributes
    // named "Activity ID" and "SAM Types"); the project summary task's "Activity ID" is the project's own ID.
    let (mut id_field, mut types_field, mut settings_field, mut assignment_field) = (None, None, None, None);
    if let Some(x) = d.kid(root, "ExtendedAttributes") {
        for &a in d.0.kids(x) {
            // A project code may share a SAM alias. Older files have no FieldName.
            if d.text(a, "FieldName").is_some_and(|s| s.starts_with("Outline Code")) {
                continue;
            }
            match d.text(a, "Alias").as_deref() {
                Some("Activity ID") => id_field = d.text(a, "FieldID"),
                Some("SAM Types") => types_field = d.text(a, "FieldID"),
                Some("SAM Settings") => settings_field = d.text(a, "FieldID"),
                Some("SAM Assignment") => assignment_field = d.text(a, "FieldID"),
                _ => {}
            }
        }
    }
    // Resources and assignments (EXCHANGE-005). Microsoft Project's unnamed resource (UID 0) and its
    // "unassigned" assignments (ResourceUID -65535) carry nothing and are counted, not imported.
    if let Some(r) = d.kid(root, "Resources") {
        for &res in d.0.kids(r) {
            let name = d.text(res, "Name").unwrap_or_default();
            if name.is_empty() {
                ignore(&mut p, "Resources/Resource (unnamed)".into());
                continue;
            }
            let uid: i64 = number(&d.text(res, "UID").ok_or_else(|| d.at(res, "A Resource has no UID"))?, "Resource UID")?;
            if d.text(res, "IsInactive").is_some_and(|v| flag(&v)) {
                ignore(&mut p, "Resources/Resource (inactive)".into());
                continue;
            }
            p.resources.push(Resource {
                uid,
                name,
                // A cost resource is Type 2, or a material (0) with a mark of its own.
                kind: if d.text(res, "IsCostResource").is_some_and(|v| flag(&v)) { 2 } else { number(&d.text(res, "Type").unwrap_or_else(|| "1".into()), "Resource Type")? },
                max_units: d.text(res, "MaxUnits").filter(|v| !v.is_empty()),
                label: d.text(res, "MaterialLabel").filter(|v| !v.trim().is_empty()),
                rate: d.text(res, "StandardRate").filter(|v| !v.is_empty()),
                calendar: d.text(res, "CalendarUID").filter(|v| !matches!(v.as_str(), "" | "-1")).map(|v| number(&v, "Resource CalendarUID")).transpose()?,
                rates: Some(rate_sheet(&d, res, p.currency.as_deref().unwrap_or("USD"))?),
                notes: d.notes(res),
                email: d.text(res, "EmailAddress").unwrap_or_default(),
                code: d.text(res, "Code").unwrap_or_default(),
                group: d.text(res, "Group").unwrap_or_default(),
            });
        }
    }
    let mut spreads: std::collections::BTreeMap<i64, Vec<(Vec<more::Stretch>, Vec<more::Stretch>)>> = Default::default();
    if let Some(a) = d.kid(root, "Assignments") {
        for &asg in d.0.kids(a) {
            let resource_uid: i64 = number(&d.text(asg, "ResourceUID").ok_or_else(|| d.at(asg, "An Assignment has no ResourceUID"))?, "Assignment ResourceUID")?;
            if let Some(task) = d.text(asg, "TaskUID").and_then(|v| v.parse::<i64>().ok()) {
                let spread = more::spread(&d, asg);
                if !spread.0.is_empty() { spreads.entry(task).or_default().push(spread); }
            }
            if resource_uid < 0 {
                // SAM writes one itself for a paused task without resources; it says nothing the task does not.
                if p.tasks.iter().all(|t| t.sam.is_none()) {
                    ignore(&mut p, "Assignments/Assignment (unassigned)".into());
                }
                continue;
            }
            let minutes = |field: &str| -> Result<Option<i64>> {
                d.text(asg, field).filter(|v| !v.is_empty()).map(|v| iso_minutes(&v, &format!("Assignment {field}"))).transpose()
            };
            p.assignments.push(Assignment {
                task_uid: number(&d.text(asg, "TaskUID").ok_or_else(|| d.at(asg, "An Assignment has no TaskUID"))?, "Assignment TaskUID")?,
                resource_uid,
                work: minutes("Work")?.unwrap_or(0),
                remaining: minutes("RemainingWork")?,
                actual: minutes("ActualWork")?,
                rate_table: optional_number(&d, asg, "CostRateTable")?.unwrap_or(0),
                // Hundredths of the currency's unit, as every amount in the file that is not a price.
                actual_cost: d.text(asg, "ActualCost").and_then(|v| more::hundredths(&v)).map(more::amount),
                planned: more::planned(&d, asg),
                cost: d.text(asg, "Cost").and_then(|v| more::hundredths(&v)).unwrap_or(0.),
                units: d.text(asg, "Units").filter(|v| !v.is_empty()),
                // Earlier exports put a single record on the assignment itself.
                sam: assignment_field.as_deref().and_then(|field| d.custom_value(asg, field)),
            });
        }
    }
    if let Some(c) = d.kid(root, "Calendars") {
        // A base calendar that takes days from another waits until that one is read.
        let mut waiting: Vec<usize> = d.0.kids(c).to_vec();
        while !waiting.is_empty() {
            let mut later = Vec::new();
            let last_round = waiting.len();
            for &cal in &waiting {
                match calendar(&d, cal, &mut p, false)? {
                    Read::Base(read) => p.calendars.push(read),
                    Read::Resource => {}
                    Read::Waits => later.push(cal),
                }
            }
            if later.len() == last_round {
                for &cal in &later {
                    if let Read::Base(read) = calendar(&d, cal, &mut p, true)? {
                        p.calendars.push(read);
                    }
                }
                break;
            }
            waiting = later;
        }
    }
    if p.calendars.is_empty() {
        return Err("The file holds no base calendar".into());
    }
    if let Some(t) = d.kid(root, "Tasks") {
        // Match by both UIDs. A missing assignment stays deleted even if its task still has a saved record.
        let mut records = std::collections::BTreeMap::new();
        for &task in d.0.kids(t) {
            if let Some(read) = self::task(&d, task, id_field.as_deref(), types_field.as_deref(), &mut p)? {
                if let Some(text) = assignment_field.as_deref().and_then(|field| d.custom_value(task, field)) {
                    match serde_json::from_str::<std::collections::BTreeMap<i64, serde_json::Value>>(&text) {
                        Ok(rows) => {
                            for (uid, row) in rows {
                                records.insert((read.uid, uid), row);
                            }
                        }
                        Err(_) => p.notes.push(format!("Activity {}: SAM could not read the saved assignments. Check the work and duration fields before saving.", read.id)),
                    }
                }
                p.tasks.push(read);
            }
        }
        for t in &mut p.tasks {
            t.stops = spreads.remove(&t.uid).map(|s| more::pauses(&s)).unwrap_or_default();
        }
        for a in &mut p.assignments {
            if let Some(row) = records.remove(&(a.task_uid, a.resource_uid)) {
                a.sam = Some(row.to_string());
            }
        }
    }
    // The calculation settings SAM wrote on the project summary task (its "SAM Settings" field): `name=value` words.
    if let (Some(field), Some(summary)) = (settings_field.as_deref(), d.kid(root, "Tasks").and_then(|t| d.0.kids(t).iter().copied().find(|&k| d.text(k, "UID").as_deref() == Some("0")))) {
        for &x in d.0.kids(summary) {
            if d.named(x) == Some("ExtendedAttribute") && d.text(x, "FieldID").as_deref() == Some(field) {
                for word in d.text(x, "Value").unwrap_or_default().split('|') {
                    let Some((name, value)) = word.split_once('=') else { continue };
                    let name = name.trim();
                    if name == MERGED { p.merged = true; }
                    if super::SETTING_NAMES.contains(&name) || name.starts_with("cal.") {
                        p.settings.insert(name.to_owned(), value.trim().to_owned());
                    }
                }
            }
        }
    }
    rounding_note(&mut p);
    p.id = p.tasks.iter().find(|t| t.uid == 0 || t.outline_level == 0).and_then(|t| t.ext_id.clone());
    p.notes.push("Microsoft Project's own start, finish, slack and cost results are not imported: SAM calculates dates itself when you schedule.".into());
    p.notes.push("Without SAM Types, Fixed Units maps to Fixed Units/Time, Fixed Duration to Fixed Duration and Units/Time, and Fixed Work to Fixed Units. Must Start On and Must Finish On map to Mandatory Start and Mandatory Finish where the file keeps constraint dates above links, else to Start On and Finish On. A milestone with a finish constraint becomes a Finish Milestone, otherwise a Start Milestone.".into());
    if !p.settings.contains_key("sched_calendar_on_relationship_lag") {
        p.notes.push("No lag calendar was supplied. SAM uses the predecessor's calendar.".into());
    }
    Ok(p)
}

fn optional_number<T: std::str::FromStr>(d: &Doc, node: usize, field: &str) -> Result<Option<T>> {
    d.text(node, field).filter(|v| !v.is_empty()).map(|v| number(&v, field)).transpose()
}

fn rate_sheet(d: &Doc, resource: usize, currency: &str) -> Result<RateSheet> {
    let text = |node, field| d.text(node, field).filter(|v| !v.is_empty());
    let mut rows: Vec<Rate> = Vec::new();
    if let Some(rates) = d.kid(resource, "Rates") {
        for &r in d.0.kids(rates) {
            if d.named(r) != Some("Rate") {
                return Err(d.at(r, "Unrecognized Microsoft Project Rates element"));
            }
            rows.push(Rate {
                table: optional_number(d, r, "RateTable")?.unwrap_or(0),
                from: text(r, "RatesFrom"),
                to: text(r, "RatesTo"),
                standard: text(r, "StandardRate"),
                standard_format: optional_number(d, r, "StandardRateFormat")?,
                overtime: text(r, "OvertimeRate"),
                overtime_format: optional_number(d, r, "OvertimeRateFormat")?,
                per_use: text(r, "CostPerUse"),
            });
        }
    }
    // Some programs end a price a minute before the next one begins (07:59, then 08:00). Nothing goes without a price in that minute.
    let at = |text: &Option<String>| text.as_deref().and_then(|t| chrono::NaiveDateTime::parse_from_str(t.trim(), "%Y-%m-%dT%H:%M:%S").ok());
    for n in 0..rows.len() {
        let Some(ends) = at(&rows[n].to) else { continue };
        let next = rows.iter().filter(|r| r.table == rows[n].table).filter_map(|r| at(&r.from).map(|from| (from, r.from.clone())))
.find(|(from, _)| *from > ends && *from - ends <= chrono::Duration::minutes(1));
        if let Some((_, from)) = next { rows[n].to = from; }
    }
    let sheet = RateSheet {
        currency: currency.to_owned(),
        standard: text(resource, "StandardRate"),
        standard_format: optional_number(d, resource, "StandardRateFormat")?,
        overtime: text(resource, "OvertimeRate"),
        overtime_format: optional_number(d, resource, "OvertimeRateFormat")?,
        per_use: text(resource, "CostPerUse"),
        rows,
    };
    sheet.validate().map_err(|err| d.at(resource, &err))?;
    Ok(sheet)
}

/// What one Calendar element gave.
enum Read {
    Base(Calendar),
    /// A resource's own calendar, kept with the resource calendars.
    Resource,
    /// It takes days from a base calendar that is not read yet.
    Waits,
}
/// Microsoft Project's own working day, for a working day whose times the file leaves out.
fn usual_shifts() -> Vec<(String, String)> {
    vec![("08:00".into(), "12:00".into()), ("13:00".into(), "17:00".into())]
}
/// The WorkingTimes under `node`; one that does not run forward is left out.
fn working_times(d: &Doc, node: usize, uid: i64) -> Result<Vec<(String, String)>> {
    let mut shifts = Vec::new();
    if let Some(times) = d.kid(node, "WorkingTimes") {
        for &wt in d.0.kids(times) {
            let (Some(from), Some(to)) = (d.text(wt, "FromTime").filter(|t| !t.is_empty()), d.text(wt, "ToTime").filter(|t| !t.is_empty())) else { continue };
            let from = clock(&from, &format!("Calendar {uid} FromTime"))?;
            let to = shift_end(clock(&to, &format!("Calendar {uid} ToTime"))?);
            if to > from {
                shifts.push((from, to));
            }
        }
    }
    Ok(shifts)
}
/// The first and last day of `node`'s TimePeriod.
fn period(d: &Doc, node: usize, uid: i64) -> Result<(chrono::NaiveDate, chrono::NaiveDate)> {
    let period = d.kid(node, "TimePeriod").ok_or_else(|| d.at(node, &format!("Calendar {uid}: a dated entry has no TimePeriod")))?;
    let day = |f| -> Result<chrono::NaiveDate> {
        let raw = d.text(period, f).ok_or_else(|| d.at(period, "Calendar exception has an incomplete TimePeriod"))?;
        raw.get(..10).and_then(|t| t.parse::<chrono::NaiveDate>().ok()).ok_or_else(|| d.at(period, &format!("Calendar {uid}: the date {raw:?} is not a date")))
    };
    Ok((day("FromDate")?, day("ToDate")?))
}
/// One day of a calendar with its own shifts (none: closed), as Project 2007 writes a one-day exception.
fn one_day(date: chrono::NaiveDate, shifts: Vec<[String; 2]>) -> Exception {
    Exception {
        name: None, from: format!("{date}T00:00:00"), to: format!("{date}T23:59:00"),
        entered_by_occurrences: false, occurrences: Some(1), kind: Some(1), interval: None,
        weekdays: None, month: None, position: None, item: None, month_day: None, shifts,
    }
}
/// Alternate work weeks (Project 2007 on): each day of the period whose weekday the work week sets becomes a dated day. SAM's
/// calendars hold dated days, not dated weeks, so a work week is followed for ten years from a year before the project starts.
fn work_weeks(d: &Doc, i: usize, uid: i64, p: &mut Project) -> Result<Vec<Exception>> {
    let mut out = Vec::new();
    let Some(weeks) = d.kid(i, "WorkWeeks") else { return Ok(out) };
    let start = p.start.get(..10).and_then(|t| t.parse::<chrono::NaiveDate>().ok()).unwrap_or_default();
    let (low, high) = (start - chrono::Duration::days(366), start + chrono::Duration::days(3660));
    let mut cut = false;
    for &w in d.0.kids(weeks) {
        let Some(days) = d.kid(w, "WeekDays") else { continue };
        let mut set: std::collections::BTreeMap<u32, Vec<[String; 2]>> = Default::default();
        for &day in d.0.kids(days) {
            let kind: u32 = number(&d.text(day, "DayType").unwrap_or_default(), "DayType")?;
            let working = d.text(day, "DayWorking").is_some_and(|v| flag(&v));
            let shifts = if working { Some(working_times(d, day, uid)?).filter(|s| !s.is_empty()).unwrap_or_else(usual_shifts) } else { Vec::new() };
            if (1..=7).contains(&kind) {
                set.insert(kind, shifts.into_iter().map(|(from, to)| [from, to]).collect());
            }
        }
        if set.is_empty() {
            continue;
        }
        let (first, last) = period(d, w, uid)?;
        cut |= first < low || last > high;
        let mut date = first.max(low);
        while date <= last.min(high) {
            if let Some(shifts) = set.get(&(chrono::Datelike::weekday(&date).num_days_from_sunday() + 1)) {
                out.push(one_day(date, shifts.clone()));
            }
            date = date.succ_opt().ok_or("The date is out of range")?;
        }
    }
    if !out.is_empty() {
        p.notes.push(format!("Calendar {uid} has work weeks of its own for some dates; they came in as {} dated days{}.", out.len(),
            if cut { ", for ten years from a year before the project starts" } else { "" }));
    }
    Ok(out)
}

/// `settle`: its base calendar is not in the file, or waits for this one, so read it without.
fn calendar(d: &Doc, i: usize, p: &mut Project, settle: bool) -> Result<Read> {
    let uid: i64 = number(&d.text(i, "UID").ok_or_else(|| d.at(i, "A Calendar has no UID"))?, "Calendar UID")?;
    let name = d.text(i, "Name").unwrap_or_default();
    let resource = !d.text(i, "IsBaseCalendar").is_some_and(|v| flag(&v));
    let base = d.text(i, "BaseCalendarUID").filter(|b| !matches!(b.as_str(), "" | "-1")).map(|b| number::<i64>(&b, "BaseCalendarUID")).transpose()?;
    // Newer files name a base calendar on base calendars too, often one that is not there (0); it matters only for days left out here.
    let parent = base.filter(|b| !resource && *b != uid).and_then(|b| p.calendars.iter().find(|c| c.uid == b)).cloned();
    if !resource && parent.is_none() && !settle && base.is_some_and(|b| b != uid && b > 0) {
        return Ok(Read::Waits);
    }
    // Calendar exceptions: a nonworking exception closes each day it covers; a working
    // one gives each day its own shifts.
    let mut exceptions = parent.as_ref().map(|c| c.exceptions.clone()).unwrap_or_default();
    // Before the calendar's own exceptions, which win on the same date.
    exceptions.extend(work_weeks(d, i, uid, p)?);
    if let Some(e) = d.kid(i, "Exceptions") {
        for &x in d.0.kids(e) {
            let working = d.text(x, "DayWorking").is_some_and(|v| flag(&v));
            let shifts = if working { Some(working_times(d, x, uid)?).filter(|s| !s.is_empty()).unwrap_or_else(usual_shifts) } else { Vec::new() };
            let period = d.kid(x, "TimePeriod").ok_or_else(|| d.at(x, "Calendar exception has no TimePeriod"))?;
            let date = |f| -> Result<String> {
                let raw = d.text(period, f).ok_or_else(|| d.at(period, "Calendar exception has an incomplete TimePeriod"))?;
                Ok(if raw.len() == 10 { format!("{raw}T00:00:00") } else { raw })
            };
            exceptions.push(Exception {
                name: d.text(x, "Name"),
                from: date("FromDate")?,
                to: date("ToDate")?,
                entered_by_occurrences: d.text(x, "EnteredByOccurrences").is_some_and(|v| flag(&v)),
                occurrences: optional_number(d, x, "Occurrences")?,
                kind: optional_number(d, x, "Type")?,
                interval: optional_number(d, x, "Period")?,
                weekdays: optional_number(d, x, "DaysOfWeek")?,
                month: optional_number(d, x, "Month")?,
                position: optional_number(d, x, "MonthPosition")?,
                item: optional_number(d, x, "MonthItem")?,
                month_day: optional_number(d, x, "MonthDay")?,
                shifts: shifts.into_iter().map(|(from, to)| [from, to]).collect(),
            });
        }
    }
    // Microsoft Project 2002 and 2003 (and the standard "XML 2002/3" export) write each exception as a WeekDay of DayType 0
    // over a time period: each of its days becomes a one-day exception, as Project 2007 writes it.
    if let Some(week) = d.kid(i, "WeekDays") {
        for &w in d.0.kids(week) {
            if d.text(w, "DayType").as_deref() != Some("0") {
                continue;
            }
            let (first, last) = period(d, w, uid)?;
            if last < first || (last - first).num_days() > 3660 {
                return Err(d.at(w, &format!("Calendar {uid}: a dated WeekDay's period does not run forward within ten years")));
            }
            let working = d.text(w, "DayWorking").is_some_and(|v| flag(&v));
            let shifts = if working { Some(working_times(d, w, uid)?).filter(|s| !s.is_empty()).unwrap_or_else(usual_shifts) } else { Vec::new() };
            let mut date = first;
            while date <= last {
                exceptions.push(one_day(date, shifts.iter().map(|(from, to)| [from.clone(), to.clone()]).collect()));
                date = date.succ_opt().ok_or_else(|| d.at(w, "The date is out of range"))?;
            }
        }
    }
    let (mut holidays, mut special) = (Vec::new(), Vec::new());
    for (date, shifts) in sam_domain::mspdi::effective_days(&exceptions).map_err(|err| d.at(i, &format!("Calendar {uid}: {err}")))? {
        let date = date.parse::<chrono::NaiveDate>().map_err(|e| e.to_string())?;
        if shifts.is_empty() {
            holidays.push(date);
        } else {
            special.push((date, shifts.into_iter().map(|[from, to]| (from, to)).collect()));
        }
    }
    let mut days: [Option<Vec<(String, String)>>; 7] = Default::default();
    if let Some(week) = d.kid(i, "WeekDays") {
        for &w in d.0.kids(week) {
            let kind: usize = number(&d.text(w, "DayType").ok_or_else(|| d.at(w, "A WeekDay has no DayType"))?, "DayType")?;
            if kind == 0 {
                // A dated exception (Project 2002/2003's form), read above.
                continue;
            }
            if kind > 7 {
                *p.ignored.entry("Calendars/Calendar/WeekDay (of an unknown DayType)".into()).or_default() += 1;
                continue;
            }
            let working = d.text(w, "DayWorking").is_some_and(|v| flag(&v));
            let shifts = if working { Some(working_times(d, w, uid)?).filter(|s| !s.is_empty()).unwrap_or_else(usual_shifts) } else { Vec::new() };
            days[kind - 1].get_or_insert(shifts);
        }
    }
    if !resource {
        // A day the file leaves out is the base calendar's, else Microsoft Project's own: Monday to Friday, 08:00 to 17:00.
        for (n, day) in days.iter_mut().enumerate() {
            day.get_or_insert_with(|| match &parent {
                Some(c) => c.days[n].clone(),
                None if (1..=5).contains(&n) => usual_shifts(),
                None => Vec::new(),
            });
        }
    }
    let name = if name.is_empty() { format!("Calendar {uid}") } else { name };
    if resource {
        // A resource calendar: its base calendar's week with the days and exceptions it sets.
        let Some(base) = base else {
            let days = std::array::from_fn(|n| days[n].clone().or_else(|| Some(if (1..=5).contains(&n) { usual_shifts() } else { Vec::new() })));
            p.resource_calendars.push(super::ResourceCalendar { uid, name, base: None, days, holidays, special, exceptions });
            return Ok(Read::Resource);
        };
        p.resource_calendars.push(super::ResourceCalendar { uid, name, base: Some(base), days, holidays, special, exceptions });
        return Ok(Read::Resource);
    }
    Ok(Read::Base(Calendar { uid, name, days: days.map(Option::unwrap_or_default), holidays, special, exceptions }))
}

fn task(d: &Doc, i: usize, id_field: Option<&str>, types_field: Option<&str>, p: &mut Project) -> Result<Option<Task>> {
    let uid: i64 = number(&d.text(i, "UID").ok_or_else(|| d.at(i, "A Task has no UID"))?, "Task UID")?;
    if d.text(i, "IsNull").is_some_and(|v| flag(&v)) {
        *p.ignored.entry("Tasks/Task (blank row)".into()).or_default() += 1;
        return Ok(None);
    }
    let what = format!("Task {uid}");
    for &k in d.0.kids(i) {
        let n = d.0.local_name(k);
        if !TASK_READ.contains(&n) {
            *p.ignored.entry(format!("Tasks/Task/{n}")).or_default() += 1;
        }
    }
    let mut t = Task { uid, inactive: d.text(i, "Active").is_some_and(|v| !flag(&v)), ..Task::default() };
    for (field, slot) in [("Start", &mut t.file_start), ("Finish", &mut t.file_finish), ("Resume", &mut t.resume)] {
        *slot = d.text(i, field).filter(|v| !v.is_empty() && v != "NA").and_then(|v| file_date(&v, field).ok());
    }
    t.name = d.text(i, "Name").unwrap_or_default();
    t.outline_level = number(&d.text(i, "OutlineLevel").unwrap_or_else(|| "1".into()), "OutlineLevel")?;
    t.summary = d.text(i, "Summary").is_some_and(|v| flag(&v));
    t.milestone = d.text(i, "Milestone").is_some_and(|v| flag(&v));
    t.manual = d.text(i, "Manual").is_some_and(|v| flag(&v));
    t.with_crew = d.text(i, "IgnoreResourceCalendar").is_some_and(|v| !flag(&v));
    t.wbs = d.text(i, "WBS").filter(|w| !w.is_empty()).or_else(|| d.text(i, "OutlineNumber")).unwrap_or_default();
    t.id = d.text(i, "ID").unwrap_or_else(|| uid.to_string());
    if let Some(field) = id_field {
        for &x in d.0.kids(i) {
            if d.named(x) == Some("ExtendedAttribute") && d.text(x, "FieldID").as_deref() == Some(field) {
                if let Some(v) = d.text(x, "Value").filter(|v| !v.is_empty()) {
                    t.id.clone_from(&v);
                    t.ext_id = Some(v);
                }
            }
        }
    }
    if let Some(field) = types_field {
        for &x in d.0.kids(i) {
            if d.named(x) == Some("ExtendedAttribute") && d.text(x, "FieldID").as_deref() == Some(field) {
                if let Some(v) = d.text(x, "Value").filter(|v| !v.is_empty()) {
                    t.sam = Some(SamTypes::parse(&v));
                }
            }
        }
    }
    t.notes = d.notes(i);
    if uid == 0 || t.outline_level == 0 {
        return Ok(Some(t));
    }
    for &x in d.0.kids(i) {
        let Some(field) = d.text(x, "FieldID").and_then(|v| v.parse::<i64>().ok()) else { continue };
        match d.named(x) {
            Some("ExtendedAttribute") => if let Some(v) = d.text(x, "Value") { t.fields.push((field, v)); },
            Some("OutlineCode") => if let Some(v) = d.text(x, "ValueID") { t.codes.push((field, v)); },
            _ => {}
        }
    }
    t.priority = d.text(i, "Priority").and_then(|v| v.parse().ok()).filter(|n| *n <= 1000);
    t.deadline = d.text(i, "Deadline").filter(|v| !v.is_empty() && v != "NA").and_then(|v| file_date(&v, "Deadline").ok());
    t.fixed_cost = d.text(i, "FixedCost").and_then(|v| more::hundredths(&v)).unwrap_or(0.);
    t.accrual = d.text(i, "FixedCostAccrual").and_then(|v| v.parse().ok()).unwrap_or(3);
    t.planned = more::planned(d, i);
    if let Some(v) = d.text(i, "Duration") {
        t.duration = iso_minutes(&v, &format!("{what} Duration"))?;
    }
    // Elapsed minutes to months (4 to 12, 32 more when estimated).
    t.elapsed = d.text(i, "DurationFormat").and_then(|v| v.trim().parse::<u32>().ok()).is_some_and(|f| matches!(if f >= 32 { f - 32 } else { f }, 4 | 6 | 8 | 10 | 12 | 14));
    t.remaining = d.text(i, "RemainingDuration").filter(|v| !v.is_empty()).map(|v| iso_minutes(&v, &format!("{what} RemainingDuration"))).transpose()?;
    for (field, slot) in [("ActualStart", &mut t.actual_start), ("ActualFinish", &mut t.actual_finish)] {
        *slot = d.text(i, field).filter(|v| !v.is_empty() && v != "NA").map(|v| file_date(&v, &format!("{what} {field}"))).transpose()?;
    }
    t.percent = number(&d.text(i, "PercentComplete").unwrap_or_else(|| "0".into()), "PercentComplete")?;
    t.physical = d.text(i, "PhysicalPercentComplete").filter(|v| !v.is_empty()).map(|v| number::<u32>(&v, "PhysicalPercentComplete")).transpose()?.unwrap_or(0).min(100);
    t.constraint = number(&d.text(i, "ConstraintType").unwrap_or_else(|| "0".into()), "ConstraintType")?;
    t.constraint_date = d.text(i, "ConstraintDate").filter(|v| !v.is_empty() && v != "NA").map(|v| file_date(&v, &format!("{what} ConstraintDate"))).transpose()?;
    t.calendar = d.text(i, "CalendarUID").map(|v| number(&v, "Task CalendarUID")).transpose()?;
    if t.calendar.is_none_or(|c| c < 0) {
        if let Some(own) = t.sam.as_ref().and_then(|own| own.calendar.parse().ok()) { t.calendar = Some(own); }
    }
    t.task_type = number(&d.text(i, "Type").unwrap_or_else(|| "0".into()), "Task Type")?;
    for &k in d.0.kids(i) {
        if d.named(k) != Some("PredecessorLink") {
            continue;
        }
        if d.text(k, "CrossProject").is_some_and(|v| flag(&v)) {
            *p.ignored.entry("Tasks/Task/PredecessorLink (to a task of another project)".into()).or_default() += 1;
            continue;
        }
        let format: u32 = number(&d.text(k, "LagFormat").unwrap_or_else(|| "7".into()), "LagFormat")?;
        // An estimated lag ("3d?") is the same code and 32 more. 4, 6, 8, 10, 12 and 14 are elapsed time; 19 and 20 percent of the
        // predecessor's duration, where LinkLag is the percent itself.
        let lag_kind = match if format >= 32 { format - 32 } else { format } {
            4 | 6 | 8 | 10 | 12 | 14 => super::LagKind::Elapsed,
            19 => super::LagKind::Percent,
            20 => super::LagKind::ElapsedPercent,
            _ => super::LagKind::Work,
        };
        // Tenths of a minute, to the nearest minute.
        let lag: f64 = number(&d.text(k, "LinkLag").filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "0".into()), "LinkLag")?;
        let lag = if matches!(lag_kind, super::LagKind::Percent | super::LagKind::ElapsedPercent) { lag } else { lag / 10. };
        // An elapsed lag SAM wrote itself has its working hours beside it.
        let hours = t.sam.as_ref().filter(|_| lag_kind == super::LagKind::Elapsed)
.and_then(|own| own.lags.split(',').filter_map(|l| l.split_once('=')).find(|(minutes, _)| minutes.parse() == Ok(lag))?.1.parse::<f64>().ok());
        let (lag, lag_kind) = hours.map_or((lag, lag_kind), |h| ((h * 60.).round(), super::LagKind::Work));
        if lag.fract() != 0. {
            ROUNDED.with(|n| n.set(n.get() + 1));
        }
        t.links.push(Link {
            uid: number(&d.text(k, "PredecessorUID").ok_or_else(|| d.at(k, "A PredecessorLink has no PredecessorUID"))?, "PredecessorUID")?,
            kind: number(&d.text(k, "Type").unwrap_or_else(|| "1".into()), "Link Type")?,
            lag: lag.round() as i64,
            lag_kind,
        });
    }
    // The other links from the same activities, as long as the file still links the two.
    for said in t.sam.iter().flat_map(|own| own.links.split(',')).map(str::to_owned).collect::<Vec<_>>() {
        let mut parts = said.split(':');
        let (Some(Ok(uid)), Some(kind), Some(Ok(hours))) = (parts.next().map(str::parse::<i64>), parts.next(), parts.next().map(str::parse::<f64>)) else { continue };
        let Some(kind) = ["FF", "FS", "SF", "SS"].iter().position(|k| *k == kind).map(|n| n as u32) else { continue };
        let lag = (hours * 60.).round() as i64;
        if t.links.iter().any(|l| l.uid == uid) && !t.links.iter().any(|l| l.uid == uid && l.kind == kind) {
            t.links.push(Link { uid, kind, lag, lag_kind: super::LagKind::Work });
        }
    }
    Ok(Some(t))
}
