//! Read-only, all-driving Fixed Units/Time scenario; deliberately not CPM output.
use crate::calendar::{HORIZON_DAYS, WorkCalendar, date};
use sam_domain::{
    assignments::ResourceAssignment,
    resource_preview::{ResourcePreview, ResourcePreviewRate, ResourceSpan, ResourceWindow},
    schedule::{ProjectSnapshot, ScheduleSettings},
    workspace::LocalResource,
};
use std::collections::{BTreeMap, BTreeSet};

/// Exact bounded positive decimal as coefficient/scale. Trailing zeros are not precision.
fn decimal(text: &str) -> Result<(u128, u128), String> {
    let mut parts = text.split('.');
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let integer = parts.next().unwrap_or("");
    let fraction = parts.next();
    if text.len() > 128
        || !digits(integer)
        || fraction.is_some_and(|s| !digits(s))
        || parts.next().is_some()
    {
        return Err(
            "Use unsigned decimal hours or hours/hour, without signs, spaces or exponents".into(),
);
    }
    let fraction = fraction.unwrap_or("").trim_end_matches('0');
    let coefficient = format!("{}{fraction}", integer.trim_start_matches('0'));
    let significant = coefficient.trim_start_matches('0');
    if significant.len() > 18 || fraction.len() > 9 {
        return Err("Preview requires at most 18 significant coefficient digits and 9 fractional places after trailing zeros".into());
    }
    let numerator = if significant.is_empty() {
        0
    } else {
        significant.parse::<u128>().map_err(|e| e.to_string())?
    };
    if numerator == 0 {
        return Err("Preview requires positive units and a positive fixed rate".into());
    }
    Ok((numerator, 10u128.pow(fraction.len() as u32)))
}
/// Exact positive decimal as (coefficient, scale) for the duration-type arithmetic.
pub(crate) fn decimal_pair(text: &str) -> Result<(u128, u128), String> {
    decimal(text)
}
pub(crate) fn work_hours(units: &str, units_per_hour: &str) -> Result<u32, String> {
    let (u, us) = decimal(units)?;
    let (r, rs) = decimal(units_per_hour)?;
    let numerator = u
.checked_mul(rs)
.ok_or("Units exceed exact arithmetic range")?;
    let denominator = r
.checked_mul(us)
.ok_or("Rate exceeds exact arithmetic range")?;
    // A held Units/Time may be 0 (an assignment with no units as expected; sam_domain::assignments::validate_held_rate).
    if denominator == 0 {
        return Err("A driving assignment needs a positive Units/Time to give a working duration".into());
    }
    if numerator % denominator != 0 {
        return Err(
            "Units divided by rate must give a whole-hour duration; preview never rounds".into(),
);
    }
    let hours = numerator / denominator;
    if !(1..=HORIZON_DAYS as u128 * 24).contains(&hours) {
        return Err("Preview working duration must be 1..87840 hours".into());
    }
    Ok(hours as u32)
}

/// A release is not a new Data Date: retain the original whole-project horizon.
pub(crate) fn forward_window(
    calendar: &WorkCalendar,
    data_date: chrono::NaiveDateTime,
    release: chrono::NaiveDateTime,
    hours: u32,
) -> Result<(chrono::NaiveDateTime, chrono::NaiveDateTime), String> {
    let start = calendar.next_start(release.max(data_date))?;
    let finish = calendar.add(start, i64::from(hours))?;
    for value in [start, finish] {
        if value < data_date || value > data_date + chrono::TimeDelta::days(HORIZON_DAYS) {
            return Err(
                "Resource window exceeds the 3660-day horizon from original Data Date".into(),
);
        }
        date(&value.format("%Y-%m-%d %H:%M").to_string())?;
    }
    Ok((start, finish))
}

/// Pure semantic calculation. Shared commands additionally validate document structure,
/// source preservation and the exact saved-document hash before calling this function.
pub fn preview_resource_windows(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
    activity_id: &str,
    rates: &[ResourcePreviewRate],
) -> Result<ResourcePreview, String> {
    crate::compat::validate_scheduling_options(s)?;
    if s.default_project != p.project.id {
        return Err("Resource preview options must belong to the project".into());
    }
    crate::resources::validate_resource_preview(p, directory)?;
    if p.project.must_finish_by.is_some() {
        return Err("Resource preview does not support Project Must Finish By".into());
    }
    let data_date = date(&p.project.data_date)?;
    // Calendar searches have their own safety horizons. They must not reset this
    // preview's total civil-time bound when the first working slot is delayed.
    let preview_deadline = data_date + chrono::TimeDelta::days(HORIZON_DAYS);
    if date(&p.project.planned_start)? > data_date {
        return Err("Planned start must not be after Data Date".into());
    }
    let mut ids = BTreeSet::new();
    for a in &p.activities {
        if !ids.insert(&a.id) {
            return Err("Duplicate Activity ID".into());
        }
        crate::validate_progress(a, &p.project.data_date)?;
        if a.status != "not_started" {
            return Err("Resource preview requires all activities Not Started".into());
        }
    }
    let a = p
.activities
.iter()
.find(|a| a.id == activity_id)
.ok_or("Unknown preview Activity ID")?;
    // hold assignments (a file's, through the reviewed resource copy). The standard behaviour places those by other rules
    // (compat/resource_dependent.rs: Fixed Units on the crew calendars from the activity's remaining duration (E5), the
    // Fixed Duration types and an Expected Finish in use by the activity's own window), which this preview does not
    // calculate, so it refuses them rather than give Fixed Units/Time windows.
    if !matches!(
        (a.activity_type.as_str(), a.duration_type.as_str()),
        ("task_dependent", _) | ("resource_dependent", "fixed_units_per_time")
) || a.resources.is_empty()
    {
        return Err("Preview requires a supported local work-type pair with assignments (Resource Dependent: Fixed Units/Time); it does not convert inputs".into());
    }
    if p.relationships
.iter()
.any(|r| r.predecessor == a.id || r.successor == a.id)
    {
        return Err("Resource preview requires an isolated activity; incident relationship lag/float rules are not implemented".into());
    }
    let mut calendars = BTreeMap::new();
    for c in p.calendars() {
        if calendars
.insert(c.id.as_str(), WorkCalendar::new(&p.resolved(c)?)?)
.is_some()
        {
            return Err("Duplicate Calendar ID".into());
        }
    }
    let activity_calendar = calendars
.get(a.calendar.as_str())
.ok_or("Unknown activity calendar")?;
    let mut by_rate = BTreeMap::new();
    for row in rates {
        if by_rate.insert(row.resource_id.as_str(), row).is_some() {
            return Err("Duplicate preview Resource ID".into());
        }
    }
    if rates.len() != a.resources.len() {
        return Err(
            "Provide exactly one explicit fixed rate for every selected activity assignment".into(),
);
    }
    let mut windows = Vec::new();
    // Nondriving assignments (RES-13) take the driving envelope after it is known.
    let mut deferred: Vec<(ResourceAssignment, String)> = Vec::new();
    for value in &a.resources {
        let assignment = ResourceAssignment::read(value)?;
        let resource = directory
.iter()
.find(|r| r.id == assignment.resource_id)
.ok_or("Unknown assignment Resource ID")?;
        let context = |e: &str| format!("Activity {}, resource {}: {e}", a.id, resource.id);
        let within_horizon = |value: chrono::NaiveDateTime, label: &str| {
            if value < data_date || value > preview_deadline {
                Err(context(&format!(
                    "{label} exceeds the {HORIZON_DAYS}-day preview horizon from Data Date"
)))
            } else {
                Ok(())
            }
        };
        let rate = by_rate
.remove(resource.id.as_str())
.ok_or_else(|| context("Missing explicit fixed rate"))?;
        let calendar_id = resource
.calendar_id
.as_deref()
.ok_or_else(|| context("Resource calendar must be explicitly assigned; no fallback"))?;
        let calendar = calendars
.get(calendar_id)
.ok_or_else(|| context("Unknown resource calendar"))?;
        if !rate.drives_activity {
            deferred.push((assignment, calendar_id.to_string()));
            continue;
        }
        let planned = work_hours(&assignment.planned_units_hours, &rate.units_per_hour)
.map_err(|e| context(&e))?;
        let remaining = work_hours(&assignment.remaining_units_hours, &rate.units_per_hour)
.map_err(|e| context(&e))?;
        let start = calendar.next_start(data_date).map_err(|e| context(&e))?;
        within_horizon(start, "Start")?;
        let planned_finish = calendar
.add(start, i64::from(planned))
.map_err(|e| context(&e))?;
        within_horizon(planned_finish, "Planned finish")?;
        let remaining_finish = calendar
.add(start, i64::from(remaining))
.map_err(|e| context(&e))?;
        within_horizon(remaining_finish, "Remaining finish")?;
        let format = |v: chrono::NaiveDateTime| -> Result<String, String> {
            let text = v.format("%Y-%m-%d %H:%M").to_string();
            date(&text).map_err(|e| context(&e))?;
            Ok(text)
        };
        windows.push(ResourceWindow {
            resource_id: resource.id.clone(),
            calendar_id: calendar_id.into(),
            units_per_hour: rate.units_per_hour.clone(),
            planned_units_hours: assignment.planned_units_hours,
            remaining_units_hours: assignment.remaining_units_hours,
            planned_work_hours: planned,
            remaining_work_hours: remaining,
            start: format(start)?,
            planned_finish: format(planned_finish)?,
            remaining_finish: format(remaining_finish)?,
            drives_activity: true,
        });
    }
    if !by_rate.is_empty() {
        return Err("Preview rate references an unassigned resource".into());
    }
    if windows.is_empty() {
        return Err(format!(
            "Activity {}: a nondriving assignment never sets the activity dates; at least one driving assignment is required",
            a.id
));
    }
    let has_nondriving = !deferred.is_empty();
    if has_nondriving {
        let start = windows.iter().map(|w| w.start.clone()).min().unwrap();
        let planned_finish = windows.iter().map(|w| w.planned_finish.clone()).max().unwrap();
        let remaining_finish = windows.iter().map(|w| w.remaining_finish.clone()).max().unwrap();
        for (assignment, calendar_id) in deferred {
            let context = |e: &str| format!("Activity {}, resource {}: {e}", a.id, assignment.resource_id);
            let calendar = calendars
.get(calendar_id.as_str())
.ok_or_else(|| context("Unknown resource calendar"))?;
            let from = date(&start)?;
            let hours = |finish: &str| -> Result<u32, String> {
                let span = calendar.hours_between(from, date(finish)?).map_err(|e| context(&e))?;
                u32::try_from(span)
.ok()
.filter(|h| *h > 0)
.ok_or_else(|| context("A nondriving assignment needs working time on its resource calendar within the activity dates"))
            };
            let (planned, remaining) = (hours(&planned_finish)?, hours(&remaining_finish)?);
            windows.push(ResourceWindow {
                resource_id: assignment.resource_id.clone(),
                calendar_id,
                units_per_hour: crate::resources::rate(&assignment.planned_units_hours, planned)
.map_err(|e| context(&e))?,
                planned_units_hours: assignment.planned_units_hours,
                remaining_units_hours: assignment.remaining_units_hours,
                planned_work_hours: planned,
                remaining_work_hours: remaining,
                start: start.clone(),
                planned_finish: planned_finish.clone(),
                remaining_finish: remaining_finish.clone(),
                drives_activity: false,
            });
        }
    }
    windows.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
    let span = |planned: bool| -> Result<ResourceSpan, String> {
        let start = windows
.iter()
.map(|r| r.start.as_str())
.min()
.ok_or("No assignment windows")?;
        let finish = windows
.iter()
.map(|r| {
                if planned {
                    r.planned_finish.as_str()
                } else {
                    r.remaining_finish.as_str()
                }
            })
.max()
.ok_or("No assignment windows")?;
        let (from, to) = (date(start)?, date(finish)?);
        Ok(ResourceSpan {
            start: start.into(),
            finish: finish.into(),
            elapsed_hours: (to - from).num_hours(),
            activity_calendar_hours: activity_calendar
.hours_between(from, to)
.map_err(|e| format!("Activity {} preview span: {e}", a.id))?,
        })
    };
    let (planned_span, remaining_span) = (span(true)?, span(false)?);
    let mut excluded: Vec<_> = p
.activities
.iter()
.filter(|other| other.id != a.id)
.map(|other| other.id.clone())
.collect();
    excluded.sort();
    let mut limits: Vec<String> = vec![
            "Hypothetical Resource Dependent conversion only; original activity type, duration, units and saved schedule are unchanged.".into(),
            "Every assignment drives its separate calendar window. No common-slot intersection, availability check, resource competition or leveling.".into(),
            "Planned and remaining windows are separate estimates from explicit rates. Activity spans are not persisted durations.".into(),
            "Every resource start and planned/remaining finish must be within 3660 elapsed days of Data Date, inclusive.".into(),
            "No relationship lag, late dates, float, criticality, constraints, progress or costs are calculated. This is not a calculation verification.".into(),
    ];
    if has_nondriving {
        limits[1] = "Driving assignments set separate calendar windows; a nondriving assignment takes the activity envelope and a derived rate over its own calendar's working hours (SAM rule from the 22.12 release help, not captured). No common-slot intersection, availability check, resource competition or leveling.".into();
    }
    Ok(ResourcePreview {
        profile: if has_nondriving { "isolated-fixed-units-time-preview-with-nondriving-v1" } else { "isolated-all-driving-fixed-units-time-preview-v1" }.into(), project_id:p.project.id.clone(), activity_id:a.id.clone(),
        data_date:p.project.data_date.clone(), excluded_activity_ids:excluded, assignment_windows:windows,
        planned_span,remaining_span,schedule_integrated:false,compat_parity_verified:false,
        limits,
    })
}
