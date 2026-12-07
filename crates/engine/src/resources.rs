//! Task Dependent allocation, deliberately separate from resource leveling.
use crate::WholeHours;
use sam_domain::{
    ActivityResult,
    assignments::{RESULT_FIELD, ResourceAssignment, ResourceCalculation},
    schedule::{Activity, Hours, ProjectSnapshot, ScheduleSettings},
    workspace::{ClosedProjectLink, InterprojectRelationship, LocalResource, ResourceType},
};
use std::collections::{BTreeMap, BTreeSet};

/// Saved result field identifying bounded SAM placement or result projections.
pub const SCHEDULE_COMPATIBILITY_FIELD: &str = "sam_schedule_compatibility_v1";
const RESOURCE_WINDOWS_COMPATIBILITY: &str = "SAM Resource Dependent compatibility: whole-hour signed FS and separate early and late assignment windows.";

/// Work for one saved rate and a proposed whole-hour duration.
pub fn fixed_duration_assignment_units(
    activity: &Activity, row: &ResourceAssignment, duration: Hours,
) -> Result<String, String> {
    if activity.status != "not_started"
        || activity.remaining_duration_hours.is_some()
        || activity.actual_start.is_some() || activity.actual_finish.is_some()
        || activity.expected_finish.is_some() || activity.resume_date.is_some()
        // A constraint moves dates, not units: The standard behaviour recalculates the units of a constrained activity's Duration edit as of
        // any other, so it no longer refuses.
        || !sam_domain::percent_complete::TYPES.contains(&activity.percent_complete_type.as_str())
        || row.actual_units_hours.as_deref().is_some_and(|units| !sam_domain::assignments::zero_hours(units))
        || row.actual_cost.as_ref().is_some_and(|cost| !sam_domain::assignments::zero_hours(&cost.amount))
    {
        return Err("Fixed Duration & Units/Time requires an unstarted activity with no actual work or separate remaining duration.".into());
    }
    crate::validate_duration("task_dependent", duration)?;
    let saved = row.fixed_units_per_hour.as_deref()
.ok_or("Set an explicit fixed units/time rate for every assignment.")?;
    let units = sam_domain::costs::product(saved, &duration.whole_int().to_string())?;
    sam_domain::costs::decimal(&units)?;
    Ok(units)
}

/// Units equal the saved rate times the duration, exactly or to the standard precision (`within_compat_precision`). The rate and
/// the units are read without the 9-place limit of money, because the standard behaviour writes a rate such as 10.0416666666667 (241
pub fn validate_fixed_duration_assignment(activity: &Activity, row: &ResourceAssignment) -> Result<(), String> {
    let rate = row.fixed_units_per_hour.as_deref().ok_or("Set an explicit fixed units/time rate for every assignment.")?;
    use crate::resource_usage::Ratio;
    // The planned side at the planned rate over the planned duration; the remaining side at the remaining rate
    // holds apart (real-expressway, the 7.0 release) over the remaining duration. Each duration is the assignment's own when
    // it has one (`assignment_durations`).
    let remaining_rate = row.remaining_units_per_hour.as_deref().unwrap_or(rate);
    let (planned_duration, remaining_duration) = assignment_durations(activity, row);
    let at = |rate_text: &str, duration: Hours| -> Result<Ratio, String> {
        wide_ratio(rate_text)?.multiply(Ratio::new(u128::from(duration.minutes()), 60)?)
    };
    if !units_fit(&row.planned_units_hours, rate, planned_duration)?
        || !units_fit(&row.remaining_units_hours, remaining_rate, remaining_duration)?
    {
        // R26-UNITS: plain words; the callers add "Activity X, resource Y:". What the assignment holds, what its Units/Time over the
        // duration gives, and what to change.
        return Err(format!(
            "Fixed Duration & Units/Time keeps the Units/Time and the duration, so the assignment's units must equal their product, and they do not. It holds {} planned and {} remaining units, and at {} an hour over {} planned and {} remaining hours they should be {} planned and {} remaining. Change the assignment's Units, its Units/Time or the activity's Duration so that they agree.",
            row.planned_units_hours, row.remaining_units_hours, rate, planned_duration, remaining_duration,
            at(rate, planned_duration)?.text(), at(remaining_rate, remaining_duration)?.text()
));
    }
    Ok(())
}

/// Whether `units` are the standard units for `rate` over `duration`: exactly their product, the 7.0 release's product rounded to 6
/// places (0.11111111 x 1,125 h written 124.999999; real-expressway), the 7.0 release's rate held to 8 places (units over
/// duration rounded half up), or a rate within the standard 15 significant digits of units over duration
/// (`within_compat_precision`, release 22 and later).
pub fn units_fit(units: &str, rate: &str, duration: Hours) -> Result<bool, String> {
    use crate::resource_usage::Ratio;
    let saved_rate = wide_ratio(rate)?;
    let at_rate = saved_rate.multiply(Ratio::new(u128::from(duration.minutes()), 60)?)?;
    let units_ratio = wide_ratio(units)?;
    if units_ratio == at_rate {
        return Ok(true);
    }
    // The 7.0 release holds the rate to 8 places, so only such a rate gives its units this way (a 15-digit rate is release 22's).
    let places = rate.split_once('.').map_or(0, |(_, f)| f.trim_end_matches('0').len());
    if places <= 8 && sam_domain::assignments::compat_units(rate, &duration.to_string()).is_ok_and(|compat| wide_ratio(&compat).ok() == Some(units_ratio)) {
        return Ok(true);
    }
    if duration.minutes() == 0 {
        return Ok(false);
    }
    let quotient = units_ratio.multiply(Ratio::new(60, u128::from(duration.minutes()))?)?;
    // The 7.0 release holds a Units/Time to 8 decimal places, units over duration rounded half up (real-expressway: 15 units
    // over 333 hours held as 0.04504505).
    let eight = || -> Option<bool> {
        let scale = 100_000_000u128;
        let rounded = quotient.0.checked_mul(2 * scale)?.checked_add(quotient.1)? / quotient.1.checked_mul(2)?;
        let held = saved_rate.0.checked_mul(scale)?;
        Some(held % saved_rate.1 == 0 && held / saved_rate.1 == rounded)
    };
    if eight() == Some(true) {
        return Ok(true);
    }
    within_compat_precision(saved_rate, quotient)
}

/// The duration of its own a Task Dependent assignment holds: None when
/// its units fit its Units/Time over the activity's duration (`units_fit`), else the whole minutes of units over
/// Units/Time, which must fit in turn. No units over a duration of work is a duration of zero (real-expressway: a
/// Material row with no remaining units and no remaining rate ends where it starts, and its late dates are both the
/// activity's late finish); units at a zero rate hold no duration of their own.
pub fn own_assignment_duration(units: &str, rate: &str, activity: Hours) -> Result<Option<Hours>, String> {
    use crate::resource_usage::Ratio;
    let (rate_ratio, units_ratio) = (wide_ratio(rate)?, wide_ratio(units)?);
    if units_ratio.0 == 0 {
        return Ok((activity.minutes() > 0).then_some(Hours::ZERO));
    }
    if rate_ratio.0 == 0 || units_fit(units, rate, activity)? {
        return Ok(None);
    }
    // minutes = units / rate x 60, to the nearest minute.
    let exact = units_ratio.multiply(Ratio::new(60 * rate_ratio.1, rate_ratio.0)?)?;
    let minutes = (exact.0 + exact.1 / 2) / exact.1;
    let own = Hours::from_minutes(u32::try_from(minutes).map_err(|_| "An assignment duration exceeds SAM's range")?);
    if !units_fit(units, rate, own)? {
        return Err(format!("{units} units at {rate} an hour fit neither the activity's {activity} hours nor a duration of whole minutes"));
    }
    Ok(Some(own))
}

/// A Task Dependent assignment's Planned and Remaining Duration: its own when it holds one (the standard behaviour keeps an assignment
/// duration of its own, real-expressway), else its activity's. An own remaining duration never runs past the
/// activity's remaining duration.
pub fn assignment_durations(activity: &Activity, row: &ResourceAssignment) -> (Hours, Hours) {
    let activity_remaining = activity.remaining_duration_hours.unwrap_or(activity.duration_hours);
    let planned = row.planned_duration_hours.unwrap_or(activity.duration_hours);
    let remaining = row.remaining_duration_hours.map_or(activity_remaining, |own| own.min(activity_remaining));
    (planned, remaining)
}

/// Exact unsigned decimal text as (coefficient, fractional places), without the 9-place limit of money: The standard behaviour writes a
/// Units/Time with up to 15 significant digits (10.0416666666667, 1.05263157894737), and SAM keeps that text.
pub(crate) fn wide_decimal(text: &str) -> Result<(u128, u32), String> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(fraction) || (text.contains('.') && fraction.is_empty()) {
        return Err(format!("{text:?} is not an unsigned decimal"));
    }
    let fraction = fraction.trim_end_matches('0');
    let coefficient = format!("{}{fraction}", whole.trim_start_matches('0'));
    let significant = coefficient.trim_start_matches('0');
    let value = if significant.is_empty() { 0 } else { significant.parse::<u128>().map_err(|_| format!("{text} exceeds the exact range"))? };
    Ok((value, u32::try_from(fraction.len()).map_err(|_| format!("{text} exceeds the exact range"))?))
}

fn wide_ratio(text: &str) -> Result<crate::resource_usage::Ratio, String> {
    let (n, scale) = wide_decimal(text)?;
    crate::resource_usage::Ratio::new(n, 10u128.checked_pow(scale).ok_or_else(|| format!("{text} exceeds the exact range"))?)
}

/// Dependent TASKRSRC rates the standard behaviour wrote with more than 9 fractional places, in the 22.12 and 25.12 files retained here):
/// The standard behaviour writes units over duration to 15 significant digits, from its double arithmetic (14 units over 81 hours,
/// 0.172839506172839506..., is written 0.172839506172839). A rate within one unit of the 15th significant digit of
/// the exact quotient is that rendering: every survey row any rounding explains lies within 0.53 of a unit, and the
/// rows further off (138, an assignment duration unlike the activity's) stay refused. Exact arithmetic throughout.
/// Arithmetic past the exact range counts as not within.
pub(crate) fn within_compat_precision(rate: crate::resource_usage::Ratio, quotient: crate::resource_usage::Ratio) -> Result<bool, String> {
    if quotient.0 == 0 {
        return Ok(rate.0 == 0);
    }
    let pow = |k: i32| 10u128.checked_pow(k.unsigned_abs());
    // Whether quotient < 10^e.
    let below = |e: i32| -> Option<bool> {
        Some(if e >= 0 { quotient.0 < quotient.1.checked_mul(pow(e)?)? } else { quotient.0.checked_mul(pow(e)?)? < quotient.1 })
    };
    let check = || -> Option<bool> {
        // e with 10^(e-1) <= quotient < 10^e.
        let length = |v: u128| v.to_string().len() as i32;
        let mut e = length(quotient.0) - length(quotient.1);
        while !below(e)? {
            e += 1;
        }
        while below(e - 1)? {
            e -= 1;
        }
        let difference = rate.excess(quotient).ok()?.add(quotient.excess(rate).ok()?).ok()?;
        // difference <= 10^(e - 15), one unit of the 15th significant digit.
        let k = e - 15;
        Some(if k >= 0 { difference.0 <= difference.1.checked_mul(pow(k)?)? } else { difference.0.checked_mul(pow(k)?)? <= difference.1 })
    };
    Ok(check().unwrap_or(false))
}

/// Exact fraction, with explicit bounded arithmetic and no mutation of input text.
pub(crate) fn rate(text: &str, duration: u32) -> Result<String, String> {
    let (integer, fraction) = text.split_once('.').unwrap_or((text, ""));
    let fraction = fraction.trim_end_matches('0');
    let coefficient = format!("{}{fraction}", integer.trim_start_matches('0'));
    let significant = coefficient.trim_start_matches('0');
    if significant.len() > 18 || fraction.len() > 18 || (fraction.len() > 9 && significant.len() < 10) || duration == 0 {
        return Err("Resource calculation requires at most 18 significant coefficient digits and 9 fractional places after removing trailing zeros; stored hours are unchanged".into());
    }
    let numerator: u128 = if significant.is_empty() {
        0
    } else {
        significant.parse().map_err(|_| "Invalid resource hours")?
    };
    let denominator = 10u128.pow(fraction.len() as u32);
    Ok(crate::resource_usage::Ratio::new(numerator, denominator)?
.multiply(crate::resource_usage::Ratio::new(1, u128::from(duration))?)?
.text())
}

pub(crate) fn rate_per_minutes(text: &str, minutes: i64) -> Result<String, String> {
    use crate::resource_usage::Ratio;
    if sam_domain::assignments::zero_hours(text) {
        return Ok("0".into());
    }
    let duration = u32::try_from(minutes).map_err(|_| "Invalid allocation duration")?;
    Ratio::parse(&rate(text, duration)?)?
.multiply(Ratio::new(60, 1)?)
.map(Ratio::text)
}

/// Validate references and numeric scope before removing any assignments for CPM.
/// Snapshot-only `calculate` still refuses assignments: it has no directory.
pub fn validate_resource_calculation(
    p: &ProjectSnapshot,
    directory: &[LocalResource],
) -> Result<(), String> {
    // CURVES-3 (B17): a curve plan is live and moves no date; only a manual hour-by-hour plan is planning-only.
    if sam_domain::resource_distribution::manual_present(p) {
        return Err("Saved manual distributions are planning-only; clear them before ordinary Schedule, allocation, costs or Level calculations".into());
    }
    crate::costs::validate(p, directory)?;
    validate_resource_inputs(p, directory, false)
}

/// Preview may read a saved Resource Dependent pair; CPM admission stays unchanged.
pub(crate) fn validate_resource_preview(
    p: &ProjectSnapshot,
    directory: &[LocalResource],
) -> Result<(), String> {
    validate_resource_inputs(p, directory, true)
}

fn validate_resource_inputs(
    p: &ProjectSnapshot,
    directory: &[LocalResource],
    preview: bool,
) -> Result<(), String> {
    if sam_domain::resource_distribution::manual_present(p) {
        return Err("Saved manual distributions are planning-only; clear them before ordinary Schedule, allocation, costs or Level calculations".into());
    }
    for r in directory {
        if let Some(id) = &r.calendar_id {
            if p.calendar_by_id(id).is_none() {
                return Err(format!(
                    "Resource {} references unknown Calendar ID {id:?}",
                    r.id
));
            }
            if r.resource_type == ResourceType::Material {
                return Err(format!(
                    "Resource {}: Material cannot have a calendar",
                    r.id
));
            }
        }
    }
    if p.activities.iter().all(|a| a.resources.is_empty()) {
        return Ok(());
    }
    let mut resources = BTreeMap::new();
    for r in directory {
        if r.id.trim().is_empty() || resources.insert(r.id.as_str(), r.resource_type).is_some() {
            return Err("Resource IDs must be nonempty and unique".into());
        }
    }
    if preview && p.activities.iter().any(|a| a.status != "not_started") {
        return Err("Resource preview requires every activity to be Not Started; progressed scenarios are unsupported.".into());
    }
    for a in &p.activities {
        if a.resources.is_empty() {
            continue;
        }
        let context = |e: &str| format!("Activity {}: {e}", a.id);
        let task = a.activity_type == "task_dependent";
        let resource = a.activity_type == "resource_dependent";
        if !(task || resource)
            || !matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration" | "fixed_units" | "fixed_units_per_time")
            || !sam_domain::percent_complete::TYPES.contains(&a.percent_complete_type.as_str())
            || p.calendar_by_id(&a.calendar).is_none()
            || (preview && (!a.constraints.is_empty() || a.expected_finish.is_some()))
        {
            return Err(context("Assignments require a supported Task Dependent or Resource Dependent activity and calendar"));
        }
        let fixed_rate = task && a.duration_type == "fixed_duration";
        // A Resource Dependent Fixed Units/Time activity takes its dates from its assignments' own rates, so an Original Duration
        // of 0 on its activity calendar (its assignments working only when that calendar does not, as SAM's own export writes it:
        // xerformat2's corpus round trips a reference case and 9 more, 24 h of a 00:00-24:00 crew on a Sunday beside a Monday to
        // fuzzfix1 (2 reffuzz2 files, check against the expected result rows 34 to 58): a Task Dependent activity of Original Duration 0 whose
        // assignments all hold 0 Planned and 0 Remaining units (the standard behaviour keeps the units per time beside them) has no rate to
        // spread, so it is admitted; one with units still needs a positive duration. A Resource Dependent one the same way
        // activities of Original Duration 0 whose assignments hold 0 Planned and 0 Remaining units beside 8 actual).
        let zero_units = (task || resource) && !a.resources.is_empty() && a.resources.iter().all(|value| {
            ResourceAssignment::read(value).is_ok_and(|row| {
                sam_domain::assignments::zero_hours(&row.planned_units_hours) && sam_domain::assignments::zero_hours(&row.remaining_units_hours)
            })
        });
        if a.duration_hours == Hours::ZERO && !(resource && a.duration_type == "fixed_units_per_time") && !zero_units {
            return Err(context("Assigned activities require positive Original Duration"));
        }
        let mut seen = BTreeSet::new();
        for value in &a.resources {
            let row = ResourceAssignment::read(value).map_err(|e| context(&e))?;
            if a.status == "not_started"
                && row
.actual_units_hours
.as_ref()
.is_some_and(|v| !sam_domain::assignments::zero_hours(v))
            {
                return Err(context("Not Started requires zero Actual units"));
            }
            if a.status != "not_started" {
                if row.actual_units_hours.is_none() || a.remaining_duration_hours.is_none() {
                    return Err(context(
                        "Progressed assignments require explicit Actual units and Remaining Duration",
));
                }
                if a.status == "completed"
                    && !sam_domain::assignments::zero_hours(&row.remaining_units_hours)
                {
                    return Err(context("Finished requires zero Remaining assignment units"));
                }
            }
            if !seen.insert(row.resource_id.clone()) {
                return Err(context("Duplicate resource assignment"));
            }
            match resources.get(row.resource_id.as_str()) {
                Some(ResourceType::Labor | ResourceType::Nonlabor) => {}
                _ => {
                    return Err(context(
                        "Assignment requires a known Labor or Nonlabor resource",
));
                }
            }
            if fixed_rate {
                validate_fixed_duration_assignment(a, &row)
.map_err(|error| format!("Activity {}, resource {}: {error}", a.id, row.resource_id))?;
            }
            if task {
                rate_per_minutes(&row.planned_units_hours, i64::from(a.duration_hours.minutes()))
.map_err(|e| format!("Activity {}, resource {}: {e}", a.id, row.resource_id))?;
            }
        }
    }
    Ok(())
}

pub fn calculate_with_resources(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
) -> Result<Vec<ActivityResult>, String> {
    Ok(calculate_schedule(p, s, directory)?.activities)
}

pub fn calculate_schedule(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
) -> Result<crate::ScheduleOutcome, String> {
    calculate_schedule_at_group_finish(p, s, directory, None)
}

pub fn calculate_schedule_at_group_finish(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
    group_finish: Option<&str>,
) -> Result<crate::ScheduleOutcome, String> {
    calculate_schedule_with_detail_assignments(p, s, directory, group_finish, false)
}

/// As above, with a fact only the document knows: `detail_assignments` is true
/// when the document keeps a Material assignment in its resource
/// details. The Longest Path guard then refuses membership, as it does for an
/// hour assignment, because dates are calculated on a clone without assignments.
pub fn calculate_schedule_with_detail_assignments(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
    group_finish: Option<&str>,
    detail_assignments: bool,
) -> Result<crate::ScheduleOutcome, String> {
    crate::compat::validate_scheduling_options(s)?;
    validate_resource_calculation(p, directory)?;
    if group_finish.is_some() && s.float_end_date != "all_projects" {
        return Err("Group latest finish requires Opened projects float scope".into());
    }

    let resource_dependent = crate::resource_schedule::present(p);
    let hour_assignments = p.activities.iter().any(|a| !a.resources.is_empty());
    let mut outcome = if resource_dependent
        && group_finish.is_none()
        && crate::resource_schedule::supports(p, s, directory)
    {
        // Compatibility for the established signed-FS placement and assignment windows.
        let mut activities = crate::resource_schedule::calculate(p, s, directory)?;
        for activity in &mut activities {
            activity.values.insert(SCHEDULE_COMPATIBILITY_FIELD.into(), RESOURCE_WINDOWS_COMPATIBILITY.into());
        }
        let forward_finish = activities.iter().filter_map(|activity| activity.values.get("early_end_date")).max().cloned();
        crate::ScheduleOutcome { activities, updated_activities: BTreeMap::new(), forward_finish }
    } else if resource_dependent {
        crate::compat::calculate_schedule_with_directory(p, s, directory, group_finish, hour_assignments || detail_assignments)?
    } else {
        crate::compat::calculate_schedule_with_assignments(p, s, group_finish, hour_assignments || detail_assignments)?
    };
    attach_assignments(p, directory, &mut outcome.activities)?;
    Ok(outcome)
}

pub struct LinkedScheduleMember<'a> {
    pub input: &'a ProjectSnapshot,
    pub resources: &'a [LocalResource],
}

pub fn calculate_schedule_with_closed_peers(
    input: &ProjectSnapshot,
    settings: &ScheduleSettings,
    directory: &[LocalResource],
    links: &[ClosedProjectLink],
) -> Result<crate::ScheduleOutcome, String> {
    if links.is_empty() {
        return Err("Closed-peer scheduling requires a retained relationship".into());
    }
    validate_resource_calculation(input, directory)?;
    let mut outcome = crate::compat::calculate_closed_peer_dates(input, settings, links, directory)?;
    attach_assignments(input, directory, &mut outcome.activities)?;
    Ok(outcome)
}

/// Apply the group's effective options on one relationship graph. Return one
/// outcome per member in the same order as the supplied projects.
pub fn calculate_linked_schedule(
    members: &[LinkedScheduleMember<'_>],
    settings: &ScheduleSettings,
    links: &[InterprojectRelationship],
) -> Result<Vec<crate::ScheduleOutcome>, String> {
    calculate_linked_schedule_with_closed_peers(members, settings, links, &[])
}

/// The same, with the closed-peer links of members to projects outside the group (B03): each
/// holds one open endpoint and the peer's saved dates, or none when the options ignore
/// relationships to other projects.
pub fn calculate_linked_schedule_with_closed_peers(
    members: &[LinkedScheduleMember<'_>],
    settings: &ScheduleSettings,
    links: &[InterprojectRelationship],
    closed: &[ClosedProjectLink],
) -> Result<Vec<crate::ScheduleOutcome>, String> {
    calculate_linked_schedule_with_member_options(members, settings, links, closed, None)
}

/// Use the group's common date and float rules and project the requested members' own
/// criticality and ending activity on the combined graph. Replay can request one member.
pub fn calculate_linked_schedule_with_member_options(
    members: &[LinkedScheduleMember<'_>],
    settings: &ScheduleSettings,
    links: &[InterprojectRelationship],
    closed: &[ClosedProjectLink],
    member_options: Option<&BTreeMap<&str, &ScheduleSettings>>,
) -> Result<Vec<crate::ScheduleOutcome>, String> {
    crate::compat::validate_scheduling_options(settings)?;
    for member in members {
        validate_resource_calculation(member.input, member.resources)?;
    }
    let input: Vec<_> = members.iter().map(|member| member.input).collect();
    let directories: Vec<_> = members.iter().map(|member| member.resources).collect();
    let mut outcomes = crate::compat::calculate_linked_dates(&input, settings, links, closed, &directories, member_options)?;
    for (member, outcome) in members.iter().zip(&mut outcomes) {
        attach_assignments(member.input, member.resources, &mut outcome.activities)?;
    }
    Ok(outcomes)
}

/// the receipts). `scheduled` is the project's Schedule on the same inputs (its results, including each assignment's
/// remaining Units/Time, and its scheduled finish); `extra` the Material rows Schedule typed for Task Dependent
/// activities (`attach_extra_assignments`). The result's schedule holds the values the standard behaviour writes after Level.
pub fn level_compat(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
    scheduled: &crate::ScheduleOutcome,
    extra: &BTreeMap<String, Vec<ResourceAssignment>>,
    request: &sam_domain::leveling::LevelingRequest,
    closed: &[sam_domain::leveling::ClosedProjectDemand],
) -> Result<CompatLeveling, String> {
    crate::compat::validate_scheduling_options(s)?;
    let mut rates: BTreeMap<String, Vec<(String, crate::resource_usage::Ratio)>> = BTreeMap::new();
    for result in &scheduled.activities {
        let Some(text) = result.values.get(RESULT_FIELD) else { continue };
        let rows: Vec<ResourceCalculation> = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for row in rows {
            if row.remaining_units_per_hour.is_empty() {
                continue;
            }
            let rate = crate::resource_usage::Ratio::parse(&row.remaining_units_per_hour)
.map_err(|e| format!("Activity {}, resource {}: {e}", result.key.activity, row.resource_id))?;
            if rate != crate::resource_usage::Ratio(0, 1) {
                rates.entry(result.key.activity.clone()).or_default().push((row.resource_id, rate));
            }
        }
    }
    // Run8-lev2: each assignment's own length in working minutes (its remaining units over its Units/Time), for the backward pass's
    // per-assignment late windows of Task Dependent activities.
    let mut lengths: BTreeMap<String, Vec<(String, i64)>> = BTreeMap::new();
    let activity_minutes: BTreeMap<&str, i64> = scheduled.activities.iter()
.filter_map(|r| Some((r.key.activity.as_str(), (r.values.get("remain_drtn_hr_cnt")?.parse::<f64>().ok()? * 60.0).round() as i64)))
.collect();
    let per_hour_of = |text: &str| text.parse::<f64>().ok().or_else(|| {
        let (n, d) = text.split_once('/')?;
        Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?)
    });
    for a in &p.activities {
        for value in &a.resources {
            let Ok(row) = ResourceAssignment::read(value) else { continue };
            let Some(rate) = rates.get(&a.id).and_then(|rows| rows.iter().find(|(r, _)| *r == row.resource_id)).map(|(_, rate)| *rate) else { continue };
            let Ok(units) = row.remaining_units_hours.trim().parse::<f64>() else { continue };
            let Some(per_hour) = per_hour_of(&rate.text()) else { continue };
            if !(units > 0.0 && per_hour > 0.0) {
                continue;
            }
            let mut minutes = (units / per_hour * 60.0).round() as i64;
            // Run9-lev4: an In Progress Task Dependent row keeps the Units/Time of the file (its remaining rate when held apart, else
            // the planned one), and its length is its units over that rate when that is shorter than the activity's remaining
            // duration. Schedule derives the rate over the activity's whole duration (fz-s3462880 A1570 RES2: 186 units over 147.5 h
            // = 1.261 an hour, and the file 2 an hour for 93 h), which gave every row the activity's length, so the late windows
            // and the row stayed under RES2's 1.5 an hour limit instead of being one cannot level. The leveled demand takes that
            // rate too. The 25.12 release lev-all: 25 of 25 In Progress rows shorter than their activity end early and start with it
            // (run9-fix iplen3.py); the 2,158 others have the activity's length.
            if a.status == "in_progress" && a.activity_type == "task_dependent"
                && let Some(held) = row.remaining_units_per_hour.as_deref().or(row.fixed_units_per_hour.as_deref())
                && let (Some(held_per_hour), Ok(held_rate), Some(activity)) = (per_hour_of(held), crate::resource_usage::Ratio::parse(held), activity_minutes.get(a.id.as_str()))
                && held_per_hour > 0.0
            {
                let own = (units / held_per_hour * 60.0).round() as i64;
                if own > 0 && own + 1 < *activity {
                    minutes = own;
                    if let Some(row_rate) = rates.get_mut(&a.id).and_then(|rows| rows.iter_mut().find(|(r, _)| *r == row.resource_id)) {
                        row_rate.1 = held_rate;
                    }
                }
            }
            lengths.entry(a.id.clone()).or_default().push((row.resource_id.clone(), minutes));
        }
    }
    let assigned = p.activities.iter().any(|a| !a.resources.is_empty()) || !extra.is_empty();
    let leveled = crate::compat::level_project(p, s, directory, &rates, &lengths, request, assigned, closed)?;
    let mut activities = leveled.leveled.activities;
    // Run8-lev3: an In Progress Task Dependent assignment whose remaining units over its
    // Units/Time are shorter than the activity's leveled Remaining Duration keeps that length of its own: its row starts with the
    // activity, ends that much working time later on the activity calendar and its late start is that much before the late finish
    // exports: every In Progress Task Dependent row with remain_qty / remain_qty_per_hr below the activity's remaining duration
    // (9 of 9: fz-s3462880 A1300 RES3 / A1570 RES2 / A1590 RES3, fz-s1547402 A1040 / A1120 RES3, fz-s4043565 A1320 RES5,
    // fz-s5511811 A1540 RES3 / A1580 RES1,...) ends early, and none of the 541 rows whose length equals it does.
    let mut with_own = p.clone();
    let mut own_given = false;
    for result in &activities {
        let Some(a) = with_own.activities.iter_mut().find(|a| a.id == result.key.activity) else { continue };
        if a.status != "in_progress" || a.activity_type != "task_dependent" {
            continue;
        }
        let Some(own) = lengths.get(&a.id) else { continue };
        let Some(remaining) = result.values.get("remain_drtn_hr_cnt").and_then(|t| t.parse::<f64>().ok()) else { continue };
        let remaining_minutes = (remaining * 60.0).round() as i64;
        for value in &mut a.resources {
            let Ok(mut row) = ResourceAssignment::read(value) else { continue };
            let Some((_, minutes)) = own.iter().find(|(r, _)| *r == row.resource_id) else { continue };
            if *minutes > 0 && *minutes + 1 < remaining_minutes
                && let Ok(minutes) = u32::try_from(*minutes)
            {
                row.remaining_duration_hours = Some(Hours::from_minutes(minutes));
                if let Ok(v) = serde_json::to_value(&row) {
                    *value = v;
                    own_given = true;
                }
            }
        }
    }
    attach_assignments(if own_given { &with_own } else { p }, directory, &mut activities)?;
    attach_extra_assignments(p, extra, &mut activities)?;
    let preserve = request.preserve_scheduled_dates != Some(false);
    let before: BTreeMap<&str, &ActivityResult> = scheduled.activities.iter().map(|r| (r.key.activity.as_str(), r)).collect();
    // Values the standard behaviour keeps from the Schedule: the multiple float paths always; with preserved dates also the early and
    // late dates, floats, remaining duration (not a not-started Resource Dependent activity's, below) and late
    // assignment windows.
    let mut kept = vec!["float_path", "float_path_order"];
    if preserve {
        kept.extend(["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt",
            "free_float_hr_cnt", "remain_drtn_hr_cnt", sam_domain::assignments::LATE_WINDOW_FIELD]);
    }
    let completed: BTreeSet<&str> = p.activities.iter().filter(|a| a.status == "completed").map(|a| a.id.as_str()).collect();
    for result in &mut activities {
        // A completed activity has no remaining dates (the standard behaviour writes them blank: steps-level-recalc-costs A1070).
        let early = if completed.contains(result.key.activity.as_str()) {
            (String::new(), String::new())
        } else {
            // A Resource Dependent activity's remaining dates are its assignments' span, which may start after its early start
            //.
            (result.values.get("restart_date").or_else(|| result.values.get("early_start_date")).cloned().unwrap_or_default(),
                result.values.get("reend_date").or_else(|| result.values.get("early_end_date")).cloned().unwrap_or_default())
        };
        if let Some(own) = before.get(result.key.activity.as_str()) {
            for key in &kept {
                match own.values.get(*key) {
                    Some(value) => { result.values.insert((*key).to_owned(), value.clone()); }
                    None => { result.values.remove(*key); }
                }
            }
        }
        result.values.insert("restart_date".into(), early.0);
        result.values.insert("reend_date".into(), early.1);
        // A not-started Resource Dependent activity's Remaining Duration is the leveled one in both date modes
        //.
        if let Some(hours) = leveled.rd_remaining.get(result.key.activity.as_str()) {
            result.values.insert("remain_drtn_hr_cnt".into(), hours.clone());
        }
    }
    Ok(CompatLeveling {
        activities: leveled.rows,
        unable_to_level: leveled.unable_to_level,
        overallocated_within_float: leveled.overallocated_within_float,
        schedule: sam_domain::leveling::LeveledSchedule {
            preserve_scheduled_dates: preserve,
            scheduled_finish: if preserve { scheduled.forward_finish.clone() } else { leveled.leveled_finish },
            activities,
        },
    })
}

/// What `level_compat` returns: the report rows, the activities the standard behaviour could not level and the schedule after Level.
pub struct CompatLeveling {
    pub activities: Vec<sam_domain::leveling::LevelingActivity>,
    pub unable_to_level: Vec<String>,
    pub overallocated_within_float: Vec<String>,
    pub schedule: sam_domain::leveling::LeveledSchedule,
}

fn attach_assignments(p: &ProjectSnapshot, directory: &[LocalResource], results: &mut [ActivityResult]) -> Result<(), String> {
    let by_id: BTreeMap<_, _> = p.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut calendars = BTreeMap::new();
    for result in &mut *results {
        let a = by_id[result.key.activity.as_str()];
        if a.resources.is_empty() || a.activity_type == "resource_dependent" {
            continue;
        }
        let rows = a.resources.iter().map(ResourceAssignment::read).collect::<Result<Vec<_>, _>>()?;
        let (allocations, late_windows) = task_assignment_results(p, a, &rows, result, &mut calendars)?;
        put_assignment_results(result, allocations, late_windows)?;
    }
    crate::costs::attach(p, directory, results)
}

/// Task Dependent activities, typed from the retained file for the imported project's own Schedule): their windows
/// and rates the way `attach_assignments` gives an hour assignment's, merged into the same result fields. They price
/// nothing and move no date.
pub fn attach_extra_assignments(
    p: &ProjectSnapshot,
    extra: &BTreeMap<String, Vec<ResourceAssignment>>,
    results: &mut [ActivityResult],
) -> Result<(), String> {
    let by_id: BTreeMap<_, _> = p.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut calendars = BTreeMap::new();
    for result in &mut *results {
        let Some(rows) = extra.get(&result.key.activity) else { continue };
        let a = by_id.get(result.key.activity.as_str()).copied().ok_or("An extra assignment names an unknown activity")?;
        if rows.is_empty() || a.activity_type != "task_dependent" {
            continue;
        }
        let (mut allocations, mut late_windows) = task_assignment_results(p, a, rows, result, &mut calendars)?;
        if let Some(text) = result.values.get(RESULT_FIELD) {
            allocations.extend(serde_json::from_str::<Vec<ResourceCalculation>>(text).map_err(|e| e.to_string())?);
        }
        if let Some(text) = result.values.get(sam_domain::assignments::LATE_WINDOW_FIELD) {
            late_windows.extend(serde_json::from_str::<Vec<sam_domain::assignments::ResourceLateWindow>>(text).map_err(|e| e.to_string())?);
        }
        put_assignment_results(result, allocations, late_windows)?;
    }
    Ok(())
}

fn put_assignment_results(
    result: &mut ActivityResult,
    mut allocations: Vec<ResourceCalculation>,
    mut late_windows: Vec<sam_domain::assignments::ResourceLateWindow>,
) -> Result<(), String> {
    allocations.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
    result.values.insert(RESULT_FIELD.into(), serde_json::to_string(&allocations).map_err(|e| e.to_string())?);
    if !late_windows.is_empty() {
        late_windows.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
        result.values.insert(sam_domain::assignments::LATE_WINDOW_FIELD.into(), serde_json::to_string(&late_windows).map_err(|e| e.to_string())?);
    }
    Ok(())
}

/// One Task Dependent activity's assignment results. An assignment's own durations (real-expressway, the 7.0 release) give
/// its rates (its units over them), its finish (that much work after the activity's start, on the activity calendar)
/// and its late start (that much work before the activity's late finish); every remaining assignment gets a late
/// window, as the standard behaviour writes TASKRSRC rem_late_start_date and rem_late_end_date for each (real-hotel: 2,278 of 2,278 are
/// the activity's late dates).
fn task_assignment_results<'p>(
    p: &'p ProjectSnapshot,
    a: &'p Activity,
    rows: &[ResourceAssignment],
    result: &ActivityResult,
    calendars: &mut BTreeMap<&'p str, Option<sam_domain::schedule::Calendar>>,
) -> Result<(Vec<ResourceCalculation>, Vec<sam_domain::assignments::ResourceLateWindow>), String> {
    let completed = a.status == "completed";
    let mut allocations = Vec::new();
    let mut late_windows = Vec::new();
    for row in rows {
        let context = |e: String| format!("Activity {}, resource {}: {e}", a.id, row.resource_id);
        let (planned_duration, _) = assignment_durations(a, row);
        let activity_remaining = Hours::parse(&result.values["remain_drtn_hr_cnt"])?;
        // Run10 expfinish (batch 4): an Expected Finish that moved a Task Dependent activity's Remaining Duration makes apply its
        // duration-type rule to the assignments, as for a Remaining Duration edit: Fixed Units/Time and Fixed Duration & Units/Time keep
        // the Units/Time and take units = Units/Time x the new duration; Fixed Units and Fixed Duration & Units keep the units and take
        // Units/Time = units over the new duration, whatever remaining duration of its own the file's rate gave the assignment (the 25.12 release
        // fuzz true inputs and corpus, Task Dependent rows with an Expected Finish whose remaining duration changed: fz-s1433653 A1040
        // 8 h to 36 h, 8 units to 36 at 1 an hour; fz-s5227962 A1280 Fixed Units 76 units, 0.5 to 0.405333 over 187.5 h; a reference case X9).
        let old_remaining = a.remaining_duration_hours.unwrap_or(a.duration_hours);
        let expected_moved = !completed && a.expected_finish.is_some() && activity_remaining != old_remaining;
        let own_remaining = row.remaining_duration_hours.filter(|_| !expected_moved);
        let remaining_duration = own_remaining.map_or(activity_remaining, |own| own.min(activity_remaining));
        let mut units_scale = None;
        let rate_kept = expected_moved
            && sam_domain::duration_types::DurationType::parse(&a.duration_type)
.is_some_and(|k| k.recalculates(sam_domain::duration_types::Quantity::Duration) == sam_domain::duration_types::Quantity::Units)
            && !sam_domain::assignments::zero_hours(&row.remaining_units_hours);
        let remaining = if completed {
            "0".into()
        } else if rate_kept {
            let old_row = row.remaining_duration_hours.map_or(old_remaining, |own| own.min(old_remaining));
            let held = row.remaining_units_per_hour.as_deref().or(row.fixed_units_per_hour.as_deref());
            let window = match held.and_then(|h| h.parse::<f64>().ok()).filter(|h| *h > 0.0) {
                Some(rate) => row.remaining_units_hours.parse::<f64>().ok().map(|u| (u / rate * 60.0).round() as i64),
                None => Some(i64::from(old_row.minutes())),
            }.filter(|w| *w > 0);
            match window {
                Some(window) => {
                    units_scale = Some([i64::from(remaining_duration.minutes()), window]);
                    match held {
                        Some(h) => h.to_owned(),
                        None => rate_per_minutes(&row.remaining_units_hours, window).map_err(context)?,
                    }
                }
                None => rate_per_minutes(&row.remaining_units_hours, i64::from(remaining_duration.minutes())).map_err(context)?,
            }
        } else {
            rate_per_minutes(&row.remaining_units_hours, i64::from(remaining_duration.minutes())).map_err(context)?
        };
        let (start, finish) = if completed {
            (String::new(), String::new())
        } else {
            (result.values["early_start_date"].clone(), result.values["early_end_date"].clone())
        };
        let late_finish = result.values.get("late_end_date").cloned().unwrap_or_default();
        let (finish, late_start) = if !completed && remaining_duration != activity_remaining {
            let calendar = calendars.entry(a.calendar.as_str())
.or_insert_with(|| p.calendar_by_id(&a.calendar).and_then(|c| p.resolved(c).ok()))
.as_ref().ok_or_else(|| context("its activity calendar does not resolve".into()))?;
            crate::compat::assignment_span(calendar, &start, &late_finish, i64::from(remaining_duration.minutes())).map_err(context)?
        } else {
            (finish, result.values.get("late_start_date").cloned().unwrap_or_default())
        };
        if !completed {
            late_windows.push(sam_domain::assignments::ResourceLateWindow {
                resource_id: row.resource_id.clone(),
                work_hours: remaining_duration.minutes() / 60,
                late_start,
                late_finish,
            });
        }
        allocations.push(ResourceCalculation {
            resource_id: row.resource_id.clone(),
            planned_units_per_hour: rate_per_minutes(&row.planned_units_hours, i64::from(planned_duration.minutes())).map_err(context)?,
            remaining_units_per_hour: remaining,
            start,
            finish,
            remaining_units_scale: units_scale,
        });
    }
    Ok((allocations, late_windows))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn within(rate: &str, units: &str, hours: u128) -> bool {
        let quotient = wide_ratio(units).unwrap().multiply(crate::resource_usage::Ratio::new(1, hours).unwrap()).unwrap();
        within_compat_precision(wide_ratio(rate).unwrap(), quotient).unwrap()
    }

    /// The standard rates: 15 significant digits of its double
    /// arithmetic, within one unit of the 15th significant digit of units over duration; further off is not the standard.
    #[test]
    fn a_rate_within_reference_fifteenth_digit_is_reference_rendering() {
        assert!(within("10.0416666666667", "241", 24), "real-hotel HCSWB4Z6340");
        assert!(within("0.172839506172839", "14", 81), "double rounding: 0.506 of a unit from 14/81");
        assert!(within("0.474254742547425", "175", 369), "exact rounding where the double differs");
        assert!(within("0.0961538461538462", "10", 104));
        assert!(within("0.25", "6", 24), "exact");
        assert!(!within("10.0416666666668", "241", 24), "1.3 units of the 15th digit off");
        assert!(!within("0.00369685767097967", "18", 4878), "real-expressway: an assignment duration unlike the activity's");
        assert!(!within("1", "0", 8));
        assert!(within("0", "0", 8));
    }
}
