//! Independent equal-unit, signed working-lag FS scheduling profile.
//! Driving resource windows stay separate; an activity is their civil envelope.
//! A nondriving assignment (RES-13) takes the activity window and a derived rate.
use crate::WholeHours;
use crate::calendar::{HORIZON_DAYS, WorkCalendar, date};
use chrono::NaiveDateTime;
use sam_domain::{
    ActivityKey, ActivityResult,
    assignments::{
        LATE_WINDOW_FIELD, RESULT_FIELD, ResourceAssignment, ResourceCalculation,
        ResourceLateWindow,
    },
    schedule::{ProjectSnapshot, ScheduleSettings},
    workspace::LocalResource,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn present(p: &ProjectSnapshot) -> bool {
    p.activities
.iter()
.any(|a| a.activity_type == "resource_dependent")
}

/// The historical placement has only these date-affecting options and whole-hour inputs.
pub(crate) fn supports(p: &ProjectSnapshot, s: &ScheduleSettings, directory: &[LocalResource]) -> bool {
    s.critical_method == "total_float"
        && !s.multiple_float_paths
        && !s.make_open_ended_critical
        && s.float_end_date == "each_project"
        && p.project.planned_start <= p.project.data_date
        && date(&p.project.data_date).is_ok()
        && p.relationships.iter().all(|r| crate::validate_lag_hours(r.lag_hours).is_ok())
        && p.activities.iter().all(|a| a.resume_date.is_none()
            && a.external_early_start.is_none() && a.external_late_finish.is_none())
        && p.calendars().all(|c| p.resolved(c).and_then(|resolved| WorkCalendar::new(&resolved)).is_ok())
        && validate(p, directory).is_ok()
}

fn validate(p: &ProjectSnapshot, directory: &[LocalResource]) -> Result<(), String> {
    crate::resources::validate_resource_preview(p, directory)?;
    if p.project.must_finish_by.is_some()
        || p.relationships.iter().any(|r| r.relationship_type != "FS")
    {
        return Err("Resource Dependent Schedule requires FS relationships and no project finish constraint".into());
    }
    for a in &p.activities {
        if a.status != "not_started"
            || a.remaining_duration_hours.is_some()
            || a.actual_start.is_some()
            || a.actual_finish.is_some()
            || a.expected_finish.is_some()
            || !a.constraints.is_empty()
            || !sam_domain::percent_complete::TYPES.contains(&a.percent_complete_type.as_str())
            || !matches!(
                (a.activity_type.as_str(), a.duration_type.as_str()),
                ("task_dependent", "fixed_duration_and_units")
                    | ("resource_dependent", "fixed_units_per_time")
)
        {
            return Err(format!(
                "Activity {}: Resource Dependent networks require unstarted supported tasks without progress, milestones or constraints",
                a.id
));
        }
        crate::validate_duration("task_dependent", a.duration_hours)?;
        if a.activity_type != "resource_dependent" {
            continue;
        }
        if a.resources.is_empty() {
            return Err(format!(
                "Activity {}: Resource Dependent Schedule needs at least one driving assignment",
                a.id
));
        }
        let mut driving = 0;
        for value in &a.resources {
            let row = ResourceAssignment::read(value)?;
            let context =
                |e: String| format!("Activity {}, resource {}: {e}", a.id, row.resource_id);
            if !row.drives_activity {
                // Nondriving: no rate decides its dates, so only the resource calendar
                // and equal planned/remaining units are required.
                if sam_domain::costs::decimal(&row.planned_units_hours)?
                    != sam_domain::costs::decimal(&row.remaining_units_hours)?
                {
                    return Err(context("Resource Dependent Schedule requires equal planned and remaining units on a nondriving assignment".into()));
                }
                let resource = directory
.iter()
.find(|r| r.id == row.resource_id)
.ok_or_else(|| context("Unknown resource".into()))?;
                let id = resource.calendar_id.as_deref().ok_or_else(|| {
                    context("Explicit resource calendar required; no fallback".into())
                })?;
                WorkCalendar::new(&p.resolved(p.calendar_by_id(id)
.ok_or_else(|| context("Unknown resource calendar".into()))?)?)
.map_err(context)?;
                continue;
            }
            driving += 1;
            let rate = row
.fixed_units_per_hour
.as_deref()
.ok_or_else(|| context("Missing saved fixed rate".into()))?;
            let hours = crate::resource_preview::work_hours(&row.remaining_units_hours, rate)
.map_err(context)?;
            if hours
                != crate::resource_preview::work_hours(&row.planned_units_hours, rate)
.map_err(context)?
            {
                return Err(context("Resource Dependent Schedule requires equal planned and remaining units; unequal estimates remain available in isolated Preview Dates".into()));
            }
            let resource = directory
.iter()
.find(|r| r.id == row.resource_id)
.ok_or_else(|| context("Unknown resource".into()))?;
            let id = resource.calendar_id.as_deref().ok_or_else(|| {
                context("Explicit resource calendar required; no fallback".into())
            })?;
            WorkCalendar::new(&p.resolved(p.calendar_by_id(id)
.ok_or_else(|| context("Unknown resource calendar".into()))?)?)
.map_err(context)?;
        }
        if driving == 0 {
            return Err(format!(
                "Activity {}: Resource Dependent Schedule needs at least one driving assignment; a nondriving assignment never sets the activity dates",
                a.id
));
        }
    }
    Ok(())
}

struct Work<'a> {
    resource: Option<ResourceAssignment>,
    calendar: &'a WorkCalendar,
    hours: u32,
    drives: bool,
}
type Window = (NaiveDateTime, NaiveDateTime);
fn envelope(windows: &[Window]) -> Window {
    (
        windows.iter().map(|w| w.0).min().unwrap(),
        windows.iter().map(|w| w.1).max().unwrap(),
)
}

/// Greatest civil finish cap satisfying the original signed-lag inequalities.
/// All shifts are monotone even across calendar gaps; their negation is NOT an
/// inverse. Resource finishes may lie outside this activity's lag calendar.
/// Every actual finish <= this cap is feasible, and every greater whole-hour
/// finish is infeasible. Independent backward resource windows are therefore
/// componentwise latest. Early finish is a known feasible lower bracket.
fn finish_cap(
    // The finish's own calendar no longer counts the lags (each link carries its own, B33); kept so the
    // callers' shape is unchanged.
    _calendar: &WorkCalendar,
    early_finish: NaiveDateTime,
    project_finish: NaiveDateTime,
    successors: &[(usize, i64, crate::relationships::LagOn<'_>)],
    dates: &[Window],
) -> Result<NaiveDateTime, String> {
    if successors.is_empty() {
        return Ok(project_finish);
    }
    let feasible = |cap| -> Result<bool, String> {
        for &(j, lag, on) in successors {
            if on.shift(cap, lag)? > dates[j].0 {
                return Ok(false);
            }
        }
        Ok(true)
    };
    if !feasible(early_finish)? {
        return Err("Resource Schedule early finish is outside successor feasibility".into());
    }
    let mut low = 0;
    let mut high = (project_finish - early_finish).num_hours();
    while low < high {
        let mid = low + (high - low + 1) / 2;
        if feasible(early_finish + chrono::TimeDelta::hours(mid))? {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    Ok(early_finish + chrono::TimeDelta::hours(low))
}

pub(crate) fn calculate(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
) -> Result<Vec<ActivityResult>, String> {
    // Entry is limited to the compatibility profile checked by supports.
    // Reuse the established structural/settings/calendar/graph validation. Its
    // dates are discarded. One-hour substitutes validate structure only, never
    // turn retained original RD duration into a scheduling denominator.
    let mut structural = p.clone();
    for a in &mut structural.activities {
        a.resources.clear();
        if a.activity_type == "resource_dependent" {
            a.activity_type = "task_dependent".into();
            a.duration_type = "fixed_duration_and_units".into();
            a.duration_hours = sam_domain::schedule::Hours::from_whole(1);
        }
    }
    crate::calculate(&structural, s)?;
    let anchor = date(&p.project.data_date)?;
    let bound = anchor + chrono::TimeDelta::days(HORIZON_DAYS);
    let bounded = |w: Window| -> Result<Window, String> {
        for t in [w.0, w.1] {
            if t < anchor || t > bound {
                return Err("Resource Schedule endpoint exceeds the 3660-day horizon from original Data Date".into());
            }
            date(&t.format("%Y-%m-%d %H:%M").to_string())?;
        }
        Ok(w)
    };
    let calendars: BTreeMap<_, _> = p
.calendars()
.map(|c| Ok((c.id.as_str(), WorkCalendar::new(&p.resolved(c)?)?)))
.collect::<Result<_, String>>()?;
    let ids: BTreeMap<_, _> = p
.activities
.iter()
.enumerate()
.map(|(i, a)| (a.id.as_str(), i))
.collect();
    let n = p.activities.len();
    let mut pred = vec![Vec::new(); n];
    let mut succ = vec![Vec::new(); n];
    // B33: each link counts its lag on the calendar Schedule Options names.
    let lag_on = |a: usize, b: usize| -> Result<crate::relationships::LagOn<'_>, String> {
        let get = |id: &str| calendars.get(id).ok_or_else(|| format!("Unknown calendar {id:?}"));
        crate::relationships::lag_on(
            &s.lag_calendar,
            get(p.activities[a].calendar.as_str())?,
            get(p.activities[b].calendar.as_str())?,
            get(p.calendar.id.as_str())?,
)
    };
    for edge in &p.relationships {
        let (a, b) = (ids[edge.predecessor.as_str()], ids[edge.successor.as_str()]);
        let on = lag_on(a, b)?;
        pred[b].push((a, edge.lag_hours.whole_hours(), on));
        succ[a].push((b, edge.lag_hours.whole_hours(), on));
    }
    let mut degrees: Vec<_> = pred.iter().map(Vec::len).collect();
    let mut ready: BTreeSet<_> = (0..n).filter(|i| degrees[*i] == 0).collect();
    let mut order = Vec::new();
    while let Some(i) = ready.pop_first() {
        order.push(i);
        for &(j, _, _) in &succ[i] {
            degrees[j] -= 1;
            if degrees[j] == 0 {
                ready.insert(j);
            }
        }
    }
    if order.len() != n {
        return Err("Resource Schedule relationship cycle".into());
    }
    let mut work = Vec::new();
    for a in &p.activities {
        let mut rows = Vec::new();
        if a.activity_type == "resource_dependent" {
            for value in &a.resources {
                let row = ResourceAssignment::read(value)?;
                let resource = directory.iter().find(|r| r.id == row.resource_id).unwrap();
                let drives = row.drives_activity;
                let hours = if drives {
                    crate::resource_preview::work_hours(
                        &row.remaining_units_hours,
                        row.fixed_units_per_hour.as_deref().unwrap(),
)?
                } else {
                    0
                };
                rows.push(Work {
                    calendar: &calendars[resource.calendar_id.as_deref().unwrap()],
                    hours,
                    drives,
                    resource: Some(row),
                });
            }
        } else {
            rows.push(Work {
                calendar: &calendars[a.calendar.as_str()],
                hours: a.duration_hours.whole_int(),
                drives: true,
                resource: None,
            });
        }
        work.push(rows);
    }
    let mut early = vec![(anchor, anchor); n];
    let mut ew = vec![Vec::new(); n];
    for &i in &order {
        let mut release = anchor;
        for &(j, lag, on) in &pred[i] {
            release = release.max(on.shift(early[j].1, lag).map_err(|e| {
                format!("Activity {} relationship release: {e}", p.activities[i].id)
            })?);
        }
        let mut driving = Vec::new();
        for row in work[i].iter().filter(|row| row.drives) {
            driving.push(
                crate::resource_preview::forward_window(row.calendar, anchor, release, row.hours)
.map_err(|e| format!("Activity {}: {e}", p.activities[i].id))?,
);
        }
        // A nondriving assignment takes the activity envelope as its window.
        let own = envelope(&driving);
        let mut next = driving.into_iter();
        for row in &work[i] {
            ew[i].push(if row.drives { next.next().unwrap() } else { own });
        }
        early[i] = own;
    }
    let finish = early.iter().map(|w| w.1).max().unwrap();
    let mut late = vec![(finish, finish); n];
    let mut lw = vec![Vec::new(); n];
    let backward = |i: usize, cap| -> Result<Vec<Window>, String> {
        let driving = work[i]
.iter()
.filter(|row| row.drives)
.map(|row| {
                crate::resource_deadline::backward_window(row.calendar, cap, row.hours)
.and_then(bounded)
.map_err(|e| format!("Activity {}: {e}", p.activities[i].id))
            })
.collect::<Result<Vec<_>, String>>()?;
        let own = envelope(&driving);
        let mut next = driving.into_iter();
        Ok(work[i]
.iter()
.map(|row| if row.drives { next.next().unwrap() } else { own })
.collect())
    };
    for &i in order.iter().rev() {
        let cap = finish_cap(
            &calendars[p.activities[i].calendar.as_str()],
            early[i].1,
            finish,
            &succ[i],
            &late,
)
.map_err(|e| format!("Activity {} late window: {e}", p.activities[i].id))?;
        lw[i] = backward(i, cap)?;
        late[i] = envelope(&lw[i]);
    }
    let fmt = |t: NaiveDateTime| t.format("%Y-%m-%d %H:%M").to_string();
    let mut results = Vec::new();
    for (i, a) in p.activities.iter().enumerate() {
        let cal = &calendars[a.calendar.as_str()];
        let free_cap = finish_cap(cal, early[i].1, finish, &succ[i], &early)
.map_err(|e| format!("Activity {} free window: {e}", a.id))?;
        let free = envelope(&backward(i, free_cap)?);
        let start_float = cal.hours_between(early[i].0, late[i].0)?;
        let finish_float = cal.hours_between(early[i].1, late[i].1)?;
        let total = match s.total_float_method.as_str() {
            "start_float" => start_float,
            "finish_float" => finish_float,
            _ => start_float.min(finish_float),
        };
        let duration = cal.hours_between(early[i].0, early[i].1)?;
        let mut values: BTreeMap<String, String> = [
            ("early_start_date", fmt(early[i].0)),
            ("early_end_date", fmt(early[i].1)),
            ("late_start_date", fmt(late[i].0)),
            ("late_end_date", fmt(late[i].1)),
            ("total_float_hr_cnt", total.to_string()),
            (
                "free_float_hr_cnt",
                cal.hours_between(early[i].0, free.0)?
.min(cal.hours_between(early[i].1, free.1)?)
.to_string(),
),
            ("remain_drtn_hr_cnt", duration.to_string()),
        ]
.into_iter()
.map(|(k, v)| (k.into(), v))
.collect();
        if a.activity_type == "resource_dependent" {
            let mut allocations = Vec::new();
            let mut windows = Vec::new();
            for (j, row) in work[i].iter().enumerate() {
                let assignment = row.resource.as_ref().unwrap();
                let (rate, hours) = if row.drives {
                    (assignment.fixed_units_per_hour.clone().unwrap(), row.hours)
                } else {
                    // Nondriving: units over the resource calendar working hours inside
                    // the activity dates, as an exact reduced fraction.
                    let span = row.calendar.hours_between(ew[i][j].0, ew[i][j].1)?;
                    if span <= 0 {
                        return Err(format!(
                            "Activity {}, resource {}: a nondriving assignment needs working time on its resource calendar within the activity dates",
                            a.id, assignment.resource_id
));
                    }
                    let hours = u32::try_from(span).map_err(|e| e.to_string())?;
                    (crate::resources::rate(&assignment.remaining_units_hours, hours)?, hours)
                };
                allocations.push(ResourceCalculation {
                    resource_id: assignment.resource_id.clone(),
                    planned_units_per_hour: rate.clone(),
                    remaining_units_per_hour: rate,
                    start: fmt(ew[i][j].0),
                    finish: fmt(ew[i][j].1),
                    remaining_units_scale: None,
                });
                windows.push(ResourceLateWindow {
                    resource_id: assignment.resource_id.clone(),
                    work_hours: hours,
                    late_start: fmt(lw[i][j].0),
                    late_finish: fmt(lw[i][j].1),
                });
            }
            allocations.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
            windows.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
            values.insert(
                RESULT_FIELD.into(),
                serde_json::to_string(&allocations).map_err(|e| e.to_string())?,
);
            values.insert(
                LATE_WINDOW_FIELD.into(),
                serde_json::to_string(&windows).map_err(|e| e.to_string())?,
);
        }
        results.push(ActivityResult {
            key: ActivityKey {
                project: p.project.id.clone(),
                activity: a.id.clone(),
            },
            values,
        });
    }
    results.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(results)
}
