//! Calendar table (CALENDAR): the project calendar, its weekdays, shifts and
//! dated exceptions. Edited by: CAL-TYPES and any later calendar bundle.
use super::{field, Ctx, Record};
use chrono::NaiveDate;
use sam_domain::{calendars::CalendarType, schedule::{Calendar, DatedCalendarOverride}, workspace::ProjectDocument};
use std::collections::BTreeMap;

/// Refusals: every calendar name fits the standard name field and is unique, and every
/// activity names a calendar the document holds. (Multi-calendar writing uses
/// The 22.12 release project calendars.)
pub(super) fn check(doc: &ProjectDocument) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for c in doc.input.calendars() {
        field(&c.id, 120, "XER Calendar Name")?;
        if !seen.insert(c.id.as_str()) {
            return Err(format!("XER calendars must have distinct names; {:?} repeats", c.id));
        }
        // A shift that differs on a weekday the calendar does not work is not representable.
        if c.weekday_intervals.keys().any(|d| !c.working_weekdays.contains(d)) {
            return Err(format!("Calendar {:?}: a weekday shift list needs a working weekday", c.id));
        }
    }
    // Type and base references must be coherent before they become columns.
    sam_domain::calendars::validate_links(&doc.input)?;
    for a in &doc.input.activities {
        if !seen.contains(a.calendar.as_str()) {
            return Err(format!("Activity {} uses calendar {:?}, which the project does not hold", a.id, a.calendar));
        }
    }
    Ok(())
}

/// calendar IDs: the project calendar is 1001; additional calendars follow
/// in calendar-name order from 1002.
pub(super) fn ids(doc: &ProjectDocument) -> BTreeMap<&str, usize> {
    let mut more: Vec<_> = doc.input.additional_calendars.iter().map(|c| c.id.as_str()).collect();
    more.sort();
    let mut ids = BTreeMap::from([(doc.input.calendar.id.as_str(), 1001)]);
    ids.extend(more.into_iter().enumerate().map(|(i, id)| (id, 1002 + i)));
    ids
}

/// One shift list; the standard behaviour writes a shift ending at midnight as 00:00.
fn shifts(intervals: &[[String; 2]]) -> String {
    intervals
.iter()
.enumerate()
.map(|(i, [start, end])| {
            let end = if end == "24:00" { "00:00" } else { end.as_str() };
            format!("(0||{i}(s|{start}|f|{end})())")
        })
.collect()
}

fn calendar_row(ctx: &Ctx, c: &Calendar, id: usize) -> Result<Record, String> {
    let exported_on = ctx.exported_on;
    let mut week = String::new();
    for day in 1..=7 {
        let iso_day = if day == 1 { 7 } else { day - 1 };
        let listed = if c.working_weekdays.contains(&iso_day) {
            shifts(c.weekday_intervals.get(&iso_day).unwrap_or(&c.work_intervals))
        } else {
            String::new()
        };
        week.push_str(&format!("(0||{day}()({listed}))"));
    }
    let mut exceptions = String::new();
    let mut days = std::collections::BTreeSet::new();
    for (index, value) in c.exceptions.iter().enumerate() {
        let item = DatedCalendarOverride::read(value).map_err(|_| format!("Calendar {:?}: an exception SAM does not recognize cannot be written", c.id))?;
        let day = NaiveDate::parse_from_str(&item.date, "%Y-%m-%d")
.ok()
.filter(|d| d.format("%Y-%m-%d").to_string() == item.date && (1900..=2200).contains(&chrono::Datelike::year(d)))
.ok_or_else(|| format!("Calendar {:?}: exception date {:?} must be YYYY-MM-DD in years 1900 to 2200", c.id, item.date))?;
        if !days.insert(day) {
            return Err(format!("Calendar {:?}: exception date {} repeats", c.id, item.date));
        }
        let serial = day.signed_duration_since(NaiveDate::from_ymd_opt(1899, 12, 30).unwrap()).num_days();
        // they were written as closed days).
        exceptions.push_str(&format!("(0||{index}(d|{serial})({}))", shifts(&item.work_intervals)));
    }
    let data = format!("(0||CalendarData()((0||DaysOfWeek()({week}))(0||Exceptions()({exceptions}))))");
    // The 22.12 release classes: Global is CA_Base with no project, Project is CA_Project
    // owned by the project, Resource is CA_Rsrc with no project. An unclassified
    // calendar keeps its earlier CA_Project row, unless a resource uses it: then it is written as Global, which
    // accepts for projects and resources alike (SAM lets a resource use an unclassified calendar; found in the
    let resource_uses = ctx.doc.resource_directory.iter().any(|r| r.calendar_id.as_deref() == Some(c.id.as_str()));
    let (kind, owner) = match c.calendar_type {
        Some(CalendarType::Global) => ("CA_Base", String::new()),
        Some(CalendarType::Resource) => ("CA_Rsrc", String::new()),
        None if resource_uses => ("CA_Base", String::new()),
        Some(CalendarType::Project) | None => ("CA_Project", "1000".to_owned()),
    };
    let base = match &c.base_calendar_id {
        Some(base) => ctx.calendar_ids.get(base.as_str()).map(ToString::to_string)
.ok_or_else(|| format!("Calendar {:?}: base calendar {base:?} is not exported", c.id))?,
        None => String::new(),
    };
    Ok(row![
        "clndr_id"=>id,"default_flag"=>"N","clndr_name"=>c.id,"proj_id"=>owner,
        "base_clndr_id"=>base,"last_chng_date"=>format!("{exported_on} 00:00"),"clndr_type"=>kind,
        "day_hr_cnt"=>c.hours_per_day,"week_hr_cnt"=>c.hours_per_week,
        "month_hr_cnt"=>c.hours_per_month,"year_hr_cnt"=>c.hours_per_year,
        "rsrc_private"=>if c.personal { "Y" } else { "N" },"clndr_data"=>data
    ])
}

pub(super) fn calendar(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let p = &ctx.doc.input;
    let mut rows = vec![calendar_row(ctx, &p.calendar, 1001)?];
    let mut more: Vec<_> = p.additional_calendars.iter().collect();
    more.sort_by_key(|c| &c.id);
    for c in more {
        rows.push(calendar_row(ctx, c, ctx.calendar_ids[c.id.as_str()])?);
    }
    Ok(rows)
}
