//! MSPDI (Microsoft Project XML) reader: the file becomes the neutral `Project`.
//!
//! Read through the same strict parser as XML (no DTD, no entities beyond the five, no foreign
//! encodings). Everything SAM has no place for and that would change the schedule is refused;
//! display and computed elements are counted in `ignored` and reported.
use super::{Assignment, Calendar, Link, Project, Resource, Result, SamTypes, Task, sam_date};
use crate::xml::CompatXmlDocument;
use sam_domain::mspdi::{Exception, Rate, RateSheet};

pub(crate) const NS: &str = "http://schemas.microsoft.com/project";

struct Doc(CompatXmlDocument);
impl Doc {
    fn named(&self, i: usize) -> Option<&str> {
        (self.0.namespace_of(i) == NS).then(|| self.0.local_name(i))
    }
    fn kid(&self, i: usize, name: &str) -> Option<usize> {
        self.0.kids(i).iter().copied().find(|&k| self.named(k) == Some(name))
    }
    fn text(&self, i: usize, name: &str) -> Option<String> {
        self.kid(i, name).map(|k| self.0.text_of(k).trim().to_owned())
    }
    fn custom_value(&self, node: usize, field: &str) -> Option<String> {
        self.0.kids(node).iter().copied()
.find(|&x| self.named(x) == Some("ExtendedAttribute") && self.text(x, "FieldID").as_deref() == Some(field))
.and_then(|x| self.text(x, "Value")).filter(|v| !v.is_empty())
    }
    fn at(&self, i: usize, message: &str) -> String {
        format!("{message} (byte {})", self.0.start_of(i))
    }
}

/// Microsoft Project writes `PT8H0M0S`; whole minutes only.
pub(crate) fn iso_minutes(text: &str, what: &str) -> Result<i64> {
    let bad = || format!("{what} {text:?} is not a duration such as PT8H0M0S");
    let rest = text.trim().strip_prefix("PT").ok_or_else(bad)?;
    let (mut total, mut digits) = (0i64, String::new());
    for c in rest.chars() {
        match c {
            '0'..='9' => digits.push(c),
            'H' | 'M' | 'S' => {
                let n: i64 = digits.parse().map_err(|_| bad())?;
                digits.clear();
                match c {
                    'H' => total += n * 60,
                    'M' => total += n,
                    _ if n != 0 => return Err(format!("{what} {text:?} has seconds; SAM keeps durations to the minute")),
                    _ => {}
                }
            }
            _ => return Err(bad()),
        }
    }
    if !digits.is_empty() {
        return Err(bad());
    }
    Ok(total)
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
fn shift_end(to: String) -> String {
    if to == "00:00" { "24:00".to_owned() } else { to }
}

const PROJECT_READ: &[&str] = &[
    "Name", "Title", "StartDate", "StatusDate", "ScheduleFromStart", "MinutesPerDay", "MinutesPerWeek", "DaysPerMonth", "CalendarUID",
    "Calendars", "Tasks", "Resources", "Assignments", "ExtendedAttributes", "CurrencyCode",
];
const TASK_READ: &[&str] = &[
    "UID", "ID", "Name", "Active", "Type", "IsNull", "WBS", "OutlineNumber", "OutlineLevel", "Summary", "Milestone", "Duration", "RemainingDuration",
    "ActualStart", "ActualFinish", "PercentComplete", "PhysicalPercentComplete", "ConstraintType", "ConstraintDate", "CalendarUID", "PredecessorLink", "ExtendedAttribute",
];

pub(crate) fn project(bytes: &[u8]) -> Result<Project> {
    let d = Doc(CompatXmlDocument::parse_any_root(bytes.to_vec())?);
    let root = 0;
    if d.named(root) != Some("Project") {
        return Err(format!("Expected a Microsoft Project XML root Project in the namespace {NS}"));
    }
    let mut p = Project { days_per_month: 20, minutes_per_day: 480, minutes_per_week: 2400, ..Project::default() };
    let ignore = |p: &mut Project, path: String| *p.ignored.entry(path).or_default() += 1;
    for &k in d.0.kids(root) {
        let name = d.0.local_name(k).to_owned();
        if d.named(k).is_none() {
            return Err(d.at(k, &format!("Element {name} is outside the Microsoft Project namespace")));
        }
        if !PROJECT_READ.contains(&name.as_str()) {
            ignore(&mut p, format!("Project/{name}"));
        }
    }
    if d.text(root, "ScheduleFromStart").is_some_and(|v| !flag(&v)) {
        return Err("The project is scheduled from its finish date; SAM imports forward-scheduled projects only. Nothing was imported.".into());
    }
    p.name = d.text(root, "Name").filter(|n| !n.is_empty()).or_else(|| d.text(root, "Title")).unwrap_or_default();
    let start = d.text(root, "StartDate").ok_or("The project has no StartDate")?;
    p.start = sam_date(&start, "StartDate")?;
    p.status = d.text(root, "StatusDate").filter(|s| !s.is_empty() && s != "NA").map(|s| sam_date(&s, "StatusDate")).transpose()?;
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
                kind: number(&d.text(res, "Type").unwrap_or_else(|| "1".into()), "Resource Type")?,
                max_units: d.text(res, "MaxUnits").filter(|v| !v.is_empty()),
                rate: d.text(res, "StandardRate").filter(|v| !v.is_empty()),
                calendar: d.text(res, "CalendarUID").filter(|v| !matches!(v.as_str(), "" | "-1")).map(|v| number(&v, "Resource CalendarUID")).transpose()?,
                rates: Some(rate_sheet(&d, res, p.currency.as_deref().unwrap_or("USD"))?),
                notes: None,
            });
        }
    }
    if let Some(a) = d.kid(root, "Assignments") {
        for &asg in d.0.kids(a) {
            let resource_uid: i64 = number(&d.text(asg, "ResourceUID").ok_or_else(|| d.at(asg, "An Assignment has no ResourceUID"))?, "Assignment ResourceUID")?;
            if resource_uid < 0 {
                ignore(&mut p, "Assignments/Assignment (unassigned)".into());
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
                actual_cost: d.text(asg, "ActualCost").filter(|v| !v.is_empty()),
                units: d.text(asg, "Units").filter(|v| !v.is_empty()),
                // Earlier exports put a single record on the assignment itself.
                sam: assignment_field.as_deref().and_then(|field| d.custom_value(asg, field)),
            });
        }
    }
    if let Some(c) = d.kid(root, "Calendars") {
        for &cal in d.0.kids(c) {
            if let Some(read) = calendar(&d, cal, &mut p)? {
                p.calendars.push(read);
            }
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
                    if super::SETTING_NAMES.contains(&name) || name.starts_with("cal.") {
                        p.settings.insert(name.to_owned(), value.trim().to_owned());
                    }
                }
            }
        }
    }
    p.id = p.tasks.iter().find(|t| t.uid == 0 || t.outline_level == 0).and_then(|t| t.ext_id.clone());
    p.notes.push("Microsoft Project's own start, finish, slack and cost results are not imported: SAM calculates dates itself when you schedule.".into());
    p.notes.push("Without SAM Types, Fixed Units maps to Fixed Units/Time, Fixed Duration to Fixed Duration and Units/Time, and Fixed Work to Fixed Units. Must Start On and Must Finish On map to Start On and Finish On. A milestone with a finish constraint becomes a Finish Milestone, otherwise a Start Milestone.".into());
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
    let mut rows = Vec::new();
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

fn calendar(d: &Doc, i: usize, p: &mut Project) -> Result<Option<Calendar>> {
    let uid: i64 = number(&d.text(i, "UID").ok_or_else(|| d.at(i, "A Calendar has no UID"))?, "Calendar UID")?;
    let name = d.text(i, "Name").unwrap_or_default();
    let resource = !d.text(i, "IsBaseCalendar").is_some_and(|v| flag(&v));
    let base = d.text(i, "BaseCalendarUID").filter(|b| !matches!(b.as_str(), "" | "-1")).map(|b| number::<i64>(&b, "BaseCalendarUID")).transpose()?;
    if !resource && base.is_some() {
        return Err(d.at(i, &format!("Calendar {uid}: a base calendar derived from another is not imported")));
    }
    if d.kid(i, "WorkWeeks").is_some() {
        return Err(d.at(i, &format!("Calendar {uid}: alternate work weeks are not imported")));
    }
    // Calendar exceptions: a nonworking exception closes each day it covers; a working
    // one gives each day its own shifts.
    let mut exceptions = Vec::new();
    if let Some(e) = d.kid(i, "Exceptions") {
        for &x in d.0.kids(e) {
            let working = d.text(x, "DayWorking").is_some_and(|v| flag(&v));
            let mut shifts = vec![];
            if working {
                if let Some(times) = d.kid(x, "WorkingTimes") {
                    for &wt in d.0.kids(times) {
                        let from = clock(&d.text(wt, "FromTime").unwrap_or_default(), &format!("Calendar {uid} exception FromTime"))?;
                        let to = shift_end(clock(&d.text(wt, "ToTime").unwrap_or_default(), &format!("Calendar {uid} exception ToTime"))?);
                        if to <= from {
                            return Err(d.at(wt, &format!("Calendar {uid}: an exception shift {from} to {to} does not end after it starts")));
                        }
                        shifts.push((from, to));
                    }
                }
                if shifts.is_empty() {
                    return Err(d.at(x, &format!("Calendar {uid}: a working exception lists no working times")));
                }
            }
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
            let period = d.kid(w, "TimePeriod").ok_or_else(|| d.at(w, &format!("Calendar {uid}: a dated WeekDay has no TimePeriod")))?;
            let day = |f| -> Result<chrono::NaiveDate> {
                let raw = d.text(period, f).ok_or_else(|| d.at(period, "Calendar exception has an incomplete TimePeriod"))?;
                raw.get(..10).and_then(|t| t.parse::<chrono::NaiveDate>().ok()).ok_or_else(|| d.at(period, &format!("Calendar {uid}: the date {raw:?} is not a date")))
            };
            let (first, last) = (day("FromDate")?, day("ToDate")?);
            if last < first || (last - first).num_days() > 3660 {
                return Err(d.at(w, &format!("Calendar {uid}: a dated WeekDay's period does not run forward within ten years")));
            }
            let mut shifts = vec![];
            if d.text(w, "DayWorking").is_some_and(|v| flag(&v)) {
                if let Some(times) = d.kid(w, "WorkingTimes") {
                    for &wt in d.0.kids(times) {
                        let from = clock(&d.text(wt, "FromTime").unwrap_or_default(), &format!("Calendar {uid} exception FromTime"))?;
                        let to = shift_end(clock(&d.text(wt, "ToTime").unwrap_or_default(), &format!("Calendar {uid} exception ToTime"))?);
                        if to <= from {
                            return Err(d.at(wt, &format!("Calendar {uid}: an exception shift {from} to {to} does not end after it starts")));
                        }
                        shifts.push([from, to]);
                    }
                }
                if shifts.is_empty() {
                    return Err(d.at(w, &format!("Calendar {uid}: a working exception lists no working times")));
                }
            }
            let mut date = first;
            while date <= last {
                exceptions.push(Exception {
                    name: None, from: format!("{date}T00:00:00"), to: format!("{date}T23:59:00"),
                    entered_by_occurrences: false, occurrences: Some(1), kind: Some(1), interval: None,
                    weekdays: None, month: None, position: None, item: None, month_day: None,
                    shifts: shifts.clone(),
                });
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
                return Err(d.at(w, &format!("Calendar {uid}: a dated WeekDay (DayType {kind}) is not imported")));
            }
            let working = d.text(w, "DayWorking").is_some_and(|v| flag(&v));
            let mut shifts = vec![];
            if let Some(times) = d.kid(w, "WorkingTimes") {
                for &wt in d.0.kids(times) {
                    let from = clock(&d.text(wt, "FromTime").unwrap_or_default(), &format!("Calendar {uid} FromTime"))?;
                    let to = shift_end(clock(&d.text(wt, "ToTime").unwrap_or_default(), &format!("Calendar {uid} ToTime"))?);
                    if to <= from {
                        return Err(d.at(wt, &format!("Calendar {uid}: a shift {from} to {to} does not end after it starts")));
                    }
                    shifts.push((from, to));
                }
            }
            if working && shifts.is_empty() {
                return Err(d.at(w, &format!("Calendar {uid}: day {kind} is working but lists no working times")));
            }
            if !working {
                shifts.clear();
            }
            if days[kind - 1].replace(shifts).is_some() {
                return Err(d.at(w, &format!("Calendar {uid}: day {kind} appears twice")));
            }
        }
    } else if !resource {
        return Err(d.at(i, &format!("Calendar {uid} has no WeekDays")));
    }
    let name = if name.is_empty() { format!("Calendar {uid}") } else { name };
    if resource {
        // A resource calendar: its base calendar's week with the days and exceptions it sets.
        let Some(base) = base else {
            if days.iter().any(Option::is_none) {
                return Err(d.at(i, &format!("Calendar {uid}: a resource calendar without a base calendar must list all seven days")));
            }
            p.resource_calendars.push(super::ResourceCalendar { uid, name, base: None, days, holidays, special, exceptions });
            return Ok(None);
        };
        p.resource_calendars.push(super::ResourceCalendar { uid, name, base: Some(base), days, holidays, special, exceptions });
        return Ok(None);
    }
    let [a, b, c, e, f, g, h] = days;
    let all = [a, b, c, e, f, g, h];
    if all.iter().any(Option::is_none) {
        return Err(d.at(i, &format!("Calendar {uid}: WeekDays must list all seven days")));
    }
    Ok(Some(Calendar { uid, name, days: all.map(Option::unwrap_or_default), holidays, special, exceptions }))
}

fn task(d: &Doc, i: usize, id_field: Option<&str>, types_field: Option<&str>, p: &mut Project) -> Result<Option<Task>> {
    let uid: i64 = number(&d.text(i, "UID").ok_or_else(|| d.at(i, "A Task has no UID"))?, "Task UID")?;
    if d.text(i, "IsNull").is_some_and(|v| flag(&v)) {
        *p.ignored.entry("Tasks/Task (blank row)".into()).or_default() += 1;
        return Ok(None);
    }
    let what = format!("Task {uid}");
    if d.text(i, "Active").is_some_and(|v| !flag(&v)) {
        return Err(d.at(i, &format!("{what}: an inactive task is not imported")));
    }
    for &k in d.0.kids(i) {
        let n = d.0.local_name(k);
        if !TASK_READ.contains(&n) {
            *p.ignored.entry(format!("Tasks/Task/{n}")).or_default() += 1;
        }
    }
    let mut t = Task { uid, ..Task::default() };
    t.name = d.text(i, "Name").unwrap_or_default();
    t.outline_level = number(&d.text(i, "OutlineLevel").unwrap_or_else(|| "1".into()), "OutlineLevel")?;
    t.summary = d.text(i, "Summary").is_some_and(|v| flag(&v));
    t.milestone = d.text(i, "Milestone").is_some_and(|v| flag(&v));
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
    if uid == 0 || t.outline_level == 0 {
        return Ok(Some(t));
    }
    if let Some(v) = d.text(i, "Duration") {
        t.duration = iso_minutes(&v, &format!("{what} Duration"))?;
    }
    t.remaining = d.text(i, "RemainingDuration").filter(|v| !v.is_empty()).map(|v| iso_minutes(&v, &format!("{what} RemainingDuration"))).transpose()?;
    for (field, slot) in [("ActualStart", &mut t.actual_start), ("ActualFinish", &mut t.actual_finish)] {
        *slot = d.text(i, field).filter(|v| !v.is_empty() && v != "NA").map(|v| sam_date(&v, &format!("{what} {field}"))).transpose()?;
    }
    t.percent = number(&d.text(i, "PercentComplete").unwrap_or_else(|| "0".into()), "PercentComplete")?;
    t.physical = d.text(i, "PhysicalPercentComplete").filter(|v| !v.is_empty()).map(|v| number::<u32>(&v, "PhysicalPercentComplete")).transpose()?.unwrap_or(0).min(100);
    t.constraint = number(&d.text(i, "ConstraintType").unwrap_or_else(|| "0".into()), "ConstraintType")?;
    t.constraint_date = d.text(i, "ConstraintDate").filter(|v| !v.is_empty() && v != "NA").map(|v| sam_date(&v, &format!("{what} ConstraintDate"))).transpose()?;
    t.calendar = d.text(i, "CalendarUID").map(|v| number(&v, "Task CalendarUID")).transpose()?;
    t.task_type = number(&d.text(i, "Type").unwrap_or_else(|| "0".into()), "Task Type")?;
    for &k in d.0.kids(i) {
        if d.named(k) != Some("PredecessorLink") {
            continue;
        }
        if d.text(k, "CrossProject").is_some_and(|v| flag(&v)) {
            return Err(d.at(k, &format!("{what}: a link to another project is not imported")));
        }
        let format: u32 = number(&d.text(k, "LagFormat").unwrap_or_else(|| "7".into()), "LagFormat")?;
        // 4, 6, 8, 10, 12 and 14 are elapsed time; 19 and 20 are percent of the predecessor's duration.
        if matches!(format, 4 | 6 | 8 | 10 | 12 | 14 | 19 | 20) {
            return Err(d.at(k, &format!("{what}: a lag in elapsed time or percent (LagFormat {format}) is not imported")));
        }
        let tenths: i64 = number(&d.text(k, "LinkLag").unwrap_or_else(|| "0".into()), "LinkLag")?;
        if tenths % 10 != 0 {
            return Err(d.at(k, &format!("{what}: LinkLag {tenths} is not a whole number of minutes")));
        }
        t.links.push(Link {
            uid: number(&d.text(k, "PredecessorUID").ok_or_else(|| d.at(k, "A PredecessorLink has no PredecessorUID"))?, "PredecessorUID")?,
            kind: number(&d.text(k, "Type").unwrap_or_else(|| "1".into()), "Link Type")?,
            lag: tenths / 10,
        });
    }
    Ok(Some(t))
}
