use crate::{Result, require_resource_directory_edit};
use sam_domain::{
    assignments::{AssignmentKind, ResourceAssignment},
    schedule::{Activity, Hours},
    workspace::{ProjectDocument, ResourceType},
};
use serde_json::Value;
use sam_domain::duration_types::DurationType;
use std::collections::BTreeSet;

// DURATION-TYPES-3 (B05): exact arithmetic for the cells of the duration-type table
// (sam_domain::duration_types). SAM never rounds: a Units/Time that is not an exact decimal is cleared
// where the type lets it be derived (units over duration), and refused where the type fixes it.

fn decimal_text(n: u128, scale: u32) -> String {
    if scale == 0 {
        return n.to_string();
    }
    let digits = format!("{n:0width$}", width = scale as usize + 1);
    let (int, frac) = digits.split_at(digits.len() - scale as usize);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() { int.to_string() } else { format!("{int}.{frac}") }
}

/// What `follow_activity_progress` did to an activity's assignments, counted by assignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FollowedProgress {
    /// Assignments that took the activity's actual start.
    pub start_filled: usize,
    /// Assignments that took the activity's actual finish.
    pub finish_filled: usize,
    /// Assignments whose remaining units went to nothing because the activity finished.
    pub remaining_cleared: usize,
    /// Assignments whose actual dates were removed (the activity went back to Not Started, or a finished activity was
    /// reopened and the assignment's finish was the activity's old one).
    pub dates_cleared: usize,
}

impl FollowedProgress {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// R25-RESPROG: an assignment's actual dates and remaining units follow its activity's progress. This is the one place
/// the rule lives; every progress route (the Excel progress sheet, Apply Actuals, Update Progress, the desktop Status
/// tab, the command line and MCP) reaches it through `Command::ActivityProgress` or `assignments::set_progress`.
/// Evidence: The standard-written exports in the evidence folder `r25-resprog` (4,377 files; 16,103 assignments of
/// started activities and 56,179 of finished ones): an assignment of a started activity takes the activity's actual
/// start (99.7 %; a lag on the assignment is not added to it, 205 of 220 lagged ones are equal), has no actual finish and
/// keeps remaining units; one of a finished activity has both dates equal to the activity's (99.8 %) and no remaining
/// units or duration (all of them); one of a Not Started activity has no actual date.
///
/// `a` has its new status and dates set. `before_status` and `before_finish` are the activity's earlier status and
/// actual finish. An assignment's own date that is still valid is kept: a later actual start on a started activity, an
/// earlier or later actual finish on a finished one.
///
/// `zero_remaining`: a finished activity's assignments lose their remaining units and duration (true for an activity
/// progress edit, which names no assignment hours). False when the planner typed each assignment's hours (assigned
/// progress, Apply Actuals): their hours stay as typed, so remaining hours typed on a finished activity are refused by the
/// progress checks instead of being cleared unseen (assignment_progress_contract).
pub(crate) fn follow_activity_progress(a: &mut Activity, before_status: &str, before_finish: Option<&str>, zero_remaining: bool) -> Result<FollowedProgress> {
    let mut done = FollowedProgress::default();
    if a.resources.is_empty() {
        return Ok(done);
    }
    let status = a.status.clone();
    let (start, finish) = (a.actual_start.clone(), a.actual_finish.clone());
    let id = a.id.clone();
    let task_dependent = a.activity_type == "task_dependent";
    for value in &mut a.resources {
        let Ok(mut row) = ResourceAssignment::read(value) else { continue };
        let before = (row.actual_start.clone(), row.actual_finish.clone(), row.remaining_units_hours.clone(), row.remaining_duration_hours, row.remaining_units_per_hour.clone());
        // R27 end test: a started or finished activity's assignments hold explicit actual units (validate_progress_units).
        // A plain progress edit names no hours, and actual units move only by Auto Compute Actuals or typed hours, so an
        // assignment that held none holds 0.
        if task_dependent && status != "not_started" && row.actual_units_hours.is_none() {
            row.actual_units_hours = Some("0".into());
        }
        match status.as_str() {
            "not_started" => {
                if row.actual_start.take().is_some() | row.actual_finish.take().is_some() {
                    done.dates_cleared += 1;
                }
                // R26-UNITS: an activity set back to Not Started has all its work ahead of it again: the remaining units are
                // the planned ones at the planned Units/Time, and no remaining duration of the assignment's own (a Remaining
                // Duration edit while it was In Progress had moved them, and the remaining side must agree with the
                // activity's duration again, or the project cannot be calculated).
                if task_dependent && before_status != "not_started" && row.actual_units_hours.as_deref().is_none_or(sam_domain::assignments::zero_hours) {
                    row.remaining_units_hours = row.planned_units_hours.clone();
                    row.remaining_units_per_hour = None;
                    row.remaining_duration_hours = None;
                }
            }
            "in_progress" => {
                if before_status == "completed" && row.actual_finish.is_some() && row.actual_finish.as_deref() == before_finish {
                    row.actual_finish = None;
                    done.dates_cleared += 1;
                }
                if row.actual_start.is_none() {
                    // A finish that is already held and earlier than the activity's start takes its own place as the start.
                    row.actual_start = match (&start, &row.actual_finish) {
                        (Some(s), Some(f)) if f.as_str() < s.as_str() => Some(f.clone()),
                        (Some(s), _) => Some(s.clone()),
                        (None, _) => None,
                    };
                    if row.actual_start.is_some() {
                        done.start_filled += 1;
                    }
                }
            }
            "completed" => {
                if row.actual_start.is_none() {
                    row.actual_start = start.clone();
                    if row.actual_start.is_some() {
                        done.start_filled += 1;
                    }
                }
                if let (Some(own_start), Some(end)) = (row.actual_start.clone(), &finish) {
                    if own_start.as_str() > end.as_str() {
                        // Its own start is after the activity's finish: the activity's start takes its place.
                        row.actual_start = start.clone();
                    }
                }
                let valid = match (&row.actual_start, &row.actual_finish) {
                    (Some(s), Some(f)) => f.as_str() >= s.as_str(),
                    _ => false,
                };
                if !valid && finish.is_some() {
                    row.actual_finish = finish.clone();
                    done.finish_filled += 1;
                }
                if zero_remaining && !sam_domain::assignments::zero_hours(&row.remaining_units_hours) {
                    row.remaining_units_hours = "0".into();
                    done.remaining_cleared += 1;
                }
                if zero_remaining && row.remaining_duration_hours.is_some() {
                    row.remaining_duration_hours = Some(Hours::from_whole(0));
                }
            }
            _ => {}
        }
        let after = (row.actual_start.clone(), row.actual_finish.clone(), row.remaining_units_hours.clone(), row.remaining_duration_hours, row.remaining_units_per_hour.clone());
        if before == after {
            continue;
        }
        row.validate_units().map_err(|e| format!("Activity {id}, resource {}: {e}", row.resource_id))?;
        *value = serde_json::to_value(row).map_err(|e| e.to_string())?;
    }
    Ok(done)
}

/// AUTO-COMPUTE-ACTUALS (B09 follow-up): the assignment progress an activity's own progress entry gives when its
/// Auto Compute Actuals switch is on as expected: each hour assignment's actual units are its planned units
/// times the activity's duration % complete ((Original - Remaining) / Original; 0 when not started, all when
/// finished) and its remaining units the rest. None when the switch is off or the activity has no assignments.
/// An amount that is not an exact decimal of at most 18 places is refused, naming the resource.
pub(crate) fn auto_computed(doc: &ProjectDocument, id: &str, status: &str, remaining: Hours) -> Result<Option<Vec<sam_domain::assignments::AssignmentProgress>>> {
    let a = doc.input.activities.iter().find(|a| a.id == id).ok_or("Unknown activity")?;
    if !a.auto_compute_actuals || a.resources.is_empty() {
        return Ok(None);
    }
    let original = u128::from(a.duration_hours.minutes());
    let (num, den) = match status {
        "completed" => (1, 1),
        "not_started" => (0, 1),
        _ if original == 0 => (0, 1),
        _ => (original.saturating_sub(u128::from(remaining.minutes())), original),
    };
    let mut rows = vec![];
    for value in &a.resources {
        let row = ResourceAssignment::read(value)?;
        let (n, scale) = sam_domain::costs::decimal(&row.planned_units_hours)?;
        let product = n.checked_mul(num).ok_or("Units exceed exact arithmetic range")?;
        let mut actual = None;
        for k in 0..=18u32 {
            let scaled = product.checked_mul(10u128.pow(k)).ok_or("Units exceed exact arithmetic range")?;
            if scaled % den == 0 {
                actual = Some(decimal_text(scaled / den, scale + k));
                break;
            }
        }
        let actual = actual.ok_or_else(|| format!("Auto Compute Actuals: the planned units of resource {} do not split exactly by the duration % complete", row.resource_id))?;
        let remaining_units = sam_domain::costs::difference(&row.planned_units_hours, &actual)?;
        rows.push(sam_domain::assignments::AssignmentProgress { resource_id: row.resource_id, actual_units_hours: actual, remaining_units_hours: remaining_units, actual_start: None, actual_finish: None });
    }
    Ok(Some(rows))
}

/// Units/Time = `units` / `hours`, when that is an exact decimal of at most 18 places.
fn exact_rate(units: &str, hours: u32) -> Result<Option<String>> {
    if hours == 0 {
        return Ok(None);
    }
    let (n, scale) = sam_domain::costs::decimal(units)?;
    let denominator = 10u128.checked_pow(scale).and_then(|p| p.checked_mul(u128::from(hours))).ok_or("Units exceed exact arithmetic range")?;
    for k in 0..=18u32 {
        let numerator = n.checked_mul(10u128.pow(k)).ok_or("Units exceed exact arithmetic range")?;
        if numerator % denominator == 0 {
            let rate = numerator / denominator;
            return Ok((rate != 0).then(|| decimal_text(rate, k)));
        }
    }
    Ok(None)
}

/// Duration = `units` / `rate` in whole working hours; refused when it is not whole (SAM never rounds it).
fn hours_from_rate(units: &str, rate: &str) -> Result<u32> {
    let (un, us) = sam_domain::costs::decimal(units)?;
    let (rn, rs) = sam_domain::costs::decimal(rate)?;
    let numerator = un.checked_mul(10u128.checked_pow(rs).ok_or("Units exceed exact arithmetic range")?).ok_or("Units exceed exact arithmetic range")?;
    let denominator = rn.checked_mul(10u128.checked_pow(us).ok_or("Units exceed exact arithmetic range")?).ok_or("Units exceed exact arithmetic range")?;
    if denominator == 0 || numerator % denominator != 0 {
        return Err("The Units divided by the Units/Time must give a whole-hour Duration; SAM never rounds it".into());
    }
    let hours = u32::try_from(numerator / denominator).map_err(|_| "The recalculated Duration is outside the supported range")?;
    sam_engine::validate_duration("task_dependent", Hours::from_whole(hours))?;
    Ok(hours)
}

/// The assignment's Units/Time: its fixed rate, or the units over the activity's duration.
fn current_rate(row: &ResourceAssignment, hours: u32) -> Result<String> {
    match &row.fixed_units_per_hour {
        Some(rate) => Ok(rate.clone()),
        None => exact_rate(&row.planned_units_hours, hours)?
.ok_or_else(|| "This assignment's Units/Time is not an exact decimal; set its Units/Time first".into()),
    }
}

fn validate_progress_units(
    a: &sam_domain::schedule::Activity,
    row: &ResourceAssignment,
) -> Result<()> {
    use sam_domain::assignments::zero_hours;
    match a.status.as_str() {
        "not_started" => {
            if row
.actual_units_hours
.as_ref()
.is_some_and(|v| !zero_hours(v))
            {
                return Err("Not Started requires zero Actual units".into());
            }
            if row.actual_start.is_some() || row.actual_finish.is_some() {
                return Err("Not Started requires no assignment actual dates".into());
            }
        }
        "in_progress" | "completed" => {
            if row.actual_units_hours.is_none() || a.remaining_duration_hours.is_none() {
                return Err("Progressed local assignments require explicit Actual units and Remaining Duration".into());
            }
            if a.status == "completed" && !zero_hours(&row.remaining_units_hours) {
                return Err("Finished requires zero Remaining assignment units".into());
            }
        }
        _ => return Err("Unsupported local assignment progress status".into()),
    }
    Ok(())
}

/// Input date validation; Schedule separately validates assignments and sequence. Units are
/// checked for every status (Not Started too); dates are checked on the rules (E3).
pub(crate) fn validate_input_progress(
    a: &sam_domain::schedule::Activity,
    date: &str,
) -> Result<()> {
    for value in &a.resources {
        let row = ResourceAssignment::read(value)?;
        validate_progress_units(a, &row)?;
    }
    let mut dates = a.clone();
    dates.resources.clear();
    if dates.activity_type == "resource_dependent" {
        dates.activity_type = "task_dependent".into();
    }
    sam_engine::validate_progress_for(&dates, date, true)
}

pub fn require_assigned_progress(doc: &ProjectDocument, id: &str) -> Result<()> {
    if doc.source_xer.is_some() {
        return Err(
            "Assignment progress accepts local documents only; retained source schedule is unchanged"
.into(),
);
    }
    require_resource_directory_edit(doc)?;
    validate(doc)?;
    let mut a = doc
.input
.activities
.iter()
.find(|a| a.id == id)
.ok_or("Unknown activity")?
.clone();
    if a.resources.is_empty() {
        return Err("Assignment progress requires at least one local assignment".into());
    }
    // Fixed Duration & Units/Time (B08): progress is admitted; `set_progress` checks remaining units against the
    // rate times the remaining duration.
    a.resources.clear();
    // RD-2: validate task progress entry, then place remaining units
    // on the resource calendars when Schedule runs.
    if a.activity_type == "resource_dependent" {
        a.activity_type = "task_dependent".into();
    }
    sam_engine::validate_progress_edit_for(&a, true)
}

pub fn set_progress(
    doc: &mut ProjectDocument,
    id: &str,
    status: String,
    actual_start: Option<String>,
    actual_finish: Option<String>,
    remaining: Hours,
    rows: Vec<sam_domain::assignments::AssignmentProgress>,
) -> Result<()> {
    require_assigned_progress(doc, id)?;
    // The project's choice when actual units are updated (B09 follow-up; PROJECT.add_act_remain_flag).
    let add_to_remaining = sam_domain::project_record::effective(doc).add_actual_to_remaining;
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == id)
.ok_or("Unknown activity")?;
    if rows.len() != a.resources.len() {
        return Err("Enter actual and remaining hours for every assignment exactly once".into());
    }
    let mut ids = BTreeSet::new();
    for input in rows {
        if !ids.insert(input.resource_id.clone()) {
            return Err("Duplicate assignment progress Resource ID".into());
        }
        let value = a
.resources
.iter_mut()
.find(|v| {
                v.get("resource_id").and_then(serde_json::Value::as_str) == Some(&input.resource_id)
            })
.ok_or("Unknown assignment progress Resource ID")?;
        let mut row = ResourceAssignment::read(value)?;
        // "Subtract Actual from At Completion" (the standard default): when only the actual units change, the remaining
        // units become the at-completion units less the new actual (never below 0). "Add Actual to Remaining"
        // keeps the remaining units as entered. An explicitly changed remaining is always kept.
        let old_actual = row.actual_units_hours.clone().unwrap_or_else(|| "0".into());
        let remaining_after = if !add_to_remaining
            && input.actual_units_hours != old_actual
            && input.remaining_units_hours == row.remaining_units_hours
        {
            let at_completion = sam_domain::costs::sum(&old_actual, &row.remaining_units_hours)?;
            let left = sam_domain::costs::difference(&at_completion, &input.actual_units_hours)?;
            if left.starts_with('-') { "0".to_string() } else { left }
        } else {
            input.remaining_units_hours
        };
        row.actual_units_hours = Some(input.actual_units_hours);
        row.remaining_units_hours = remaining_after;
        if status == "not_started" {
            row.actual_start = None;
            row.actual_finish = None;
        } else {
            if input.actual_start.is_some() {
                row.actual_start = input.actual_start;
            }
            if input.actual_finish.is_some() {
                row.actual_finish = input.actual_finish;
            } else if !sam_domain::assignments::zero_hours(&row.remaining_units_hours) {
                // Remaining work entered on a finished assignment reopens it.
                row.actual_finish = None;
            }
        }
        row.validate_units()?;
        *value = serde_json::to_value(row).map_err(|e| e.to_string())?;
    }
    let (before_status, before_finish) = (a.status.clone(), a.actual_finish.clone());
    a.status = status;
    a.actual_start = actual_start;
    a.actual_finish = actual_finish;
    a.remaining_duration_hours = Some(remaining);
    // R25-RESPROG: an assignment without its own actual dates takes the activity's. A completion names each assignment's
    // zero remaining units itself (assignment_progress_contract: no inference on this route); the desktop's progress entry
    // sends them (progress_dialog::Draft, r28 walk I1).
    follow_activity_progress(a, &before_status, before_finish.as_deref(), false)?;
    validate_input_progress(a, &doc.input.project.data_date)?;
    // Run 7 E3: progress entry is on the rules for every project.
    crate::progress_residual::reconcile_status(a, &doc.input.project.data_date, true)?;
    if a.status == "not_started" {
        a.remaining_duration_hours = None;
    }
    if a.activity_type == "task_dependent" && a.duration_type == "fixed_duration" {
        for value in &a.resources {
            let row = ResourceAssignment::read(value)?;
            if row.fixed_units_per_hour.is_some() {
                sam_engine::validate_fixed_duration_assignment(a, &row).map_err(|e| format!("Activity {}, resource {}: {e}", a.id, row.resource_id))?;
            }
        }
    }
    Ok(())
}

/// A Remaining Duration entered on an In Progress activity whose assignments carry the work (a Resource Dependent
/// activity, the one kind whose own progress is entered with assignments): each driving assignment with remaining units
/// takes the standard duration-type rule on its remaining side (`sam_engine::remaining_after_duration_edit`, the shared table in
/// `sam_domain::duration_types`): Fixed Units and Fixed Duration & Units keep the units and take a new remaining
/// Units/Time, Fixed Units/Time and Fixed Duration & Units/Time keep the Units/Time and take new remaining units. An
///: "a Remaining Duration edit on an RD Fixed Duration and Units activity must rescale the assignment's Units/Time
/// the way the standard duration-type rule does... one rule for every duration type"); SAM kept the units and rate before.
pub(crate) fn remaining_duration_edit(a: &mut Activity, old_minutes: i64) -> Result<()> {
    let new_minutes = i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes());
    if a.status != "in_progress" || new_minutes == old_minutes || a.resources.is_empty() {
        return Ok(());
    }
    let Some(kind) = DurationType::parse(&a.duration_type) else { return Ok(()) };
    let id = a.id.clone();
    // A Task Dependent activity's assignments all follow its Remaining Duration; only a Resource Dependent one is driven by its driving assignments.
    let a_task_dependent = a.activity_type == "task_dependent";
    for value in &mut a.resources {
        let mut row = ResourceAssignment::read(value)?;
        let own = row.remaining_duration_hours.map(|h| i64::from(h.minutes()));
        if (!row.drives_activity && !a_task_dependent) || sam_domain::assignments::zero_hours(&row.remaining_units_hours)
            || own.is_some_and(|m| m != old_minutes)
        {
            continue;
        }
        let held = row.remaining_units_per_hour.clone().or_else(|| row.fixed_units_per_hour.clone());
        let (units, rate) = sam_engine::remaining_after_duration_edit(kind, &row.remaining_units_hours, held.as_deref(), old_minutes, new_minutes)
.map_err(|e| format!("Activity {id}, resource {}: {e}", row.resource_id))?;
        row.remaining_units_hours = units;
        // The remaining Units/Time is held apart from the planned one only when the assignment holds a planned Units/Time and they
        // differ; with none held the rate is the units over the duration, derived, and a remaining rate beside no planned one is not valid.
        row.remaining_units_per_hour = rate.filter(|r| row.fixed_units_per_hour.as_deref().is_some_and(|planned| planned != r.as_str()));
        if own.is_some() {
            row.remaining_duration_hours = a.remaining_duration_hours;
        }
        row.validate_units()?;
        *value = serde_json::to_value(row).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// R26-UNITS: every Task Dependent assignment follows a change of its activity's Duration and Remaining Duration that did not
/// come through the typed Duration edit (`duration_edit`): the critical path test's copy, which lengthens an activity, and any
/// other route that sets the two durations directly. `old_duration` and `old_remaining` are what they were before. One rule for
/// the four duration types (`sam_domain::duration_types`, the same table every other edit uses): a type that holds Units/Time
/// (Fixed Units/Time, Fixed Duration & Units/Time) takes units = Units/Time x duration; a type that holds the units (Fixed Units,
/// Fixed Duration & Units) takes Units/Time = units over the duration. The planned side follows the Duration; the remaining side
/// follows the Remaining Duration (`remaining_duration_edit` when In Progress; a Not Started activity's remaining units are
/// its planned ones again). An assignment with a duration of its own keeps its units and Units/Time. The units of the reference
/// program's own files agree this way on 97 to 99 of every 100 rows of each type (r26-units evidence).
pub(crate) fn follow_duration_change(a: &mut Activity, old_duration: Hours, old_remaining: Hours) -> Result<()> {
    if a.activity_type != "task_dependent" || a.resources.is_empty() || a.status == "completed" {
        return Ok(());
    }
    let Some(kind) = DurationType::parse(&a.duration_type) else { return Ok(()) };
    let id = a.id.clone();
    let (new_duration, status) = (a.duration_hours, a.status.clone());
    if new_duration != old_duration {
        let (old_minutes, new_minutes) = (i64::from(old_duration.minutes()), i64::from(new_duration.minutes()));
        for value in &mut a.resources {
            let mut row = ResourceAssignment::read(value)?;
            if row.planned_duration_hours.is_some() {
                continue;
            }
            let remaining_followed_planned = row.remaining_units_hours == row.planned_units_hours && row.remaining_units_per_hour.is_none();
            match kind {
                DurationType::FixedUnitsPerTime | DurationType::FixedDurationAndUnitsPerTime => {
                    let held = match &row.fixed_units_per_hour {
                        Some(rate) => Some(rate.clone()),
                        None => sam_engine::compat_rate(&row.planned_units_hours, old_minutes).map_err(|e| format!("Activity {id}, resource {}: {e}", row.resource_id))?,
                    };
                    let Some(rate) = held else { continue };
                    let hours = sam_domain::work_time::format_minutes(new_minutes);
                    row.planned_units_hours = sam_domain::assignments::compat_units(&rate, &hours)
.map_err(|e| format!("Activity {id}, resource {}: {e}", row.resource_id))?;
                }
                DurationType::FixedUnits | DurationType::FixedDurationAndUnits => {
                    if row.fixed_units_per_hour.is_some() {
                        let rate = sam_engine::compat_rate(&row.planned_units_hours, new_minutes)
.map_err(|e| format!("Activity {id}, resource {}: {e}", row.resource_id))?;
                        row.fixed_units_per_hour = rate;
                    }
                }
            }
            if status == "not_started" && remaining_followed_planned {
                row.remaining_units_hours = row.planned_units_hours.clone();
            }
            row.validate_units()?;
            *value = serde_json::to_value(row).map_err(|e| e.to_string())?;
        }
    }
    // The remaining side: an In Progress activity's assignments follow its Remaining Duration by the same table.
    let remaining_now = a.remaining_duration_hours.unwrap_or(a.duration_hours);
    if status == "in_progress" && remaining_now != old_remaining {
        remaining_duration_edit(a, i64::from(old_remaining.minutes()))?;
    }
    Ok(())
}

/// Recompute every assignment before allowing the activity duration to change.
pub(crate) fn duration_edit(
    doc: &ProjectDocument, activity: &Activity, duration: Hours,
) -> Result<Option<Vec<Value>>> {
    if activity.activity_type != "task_dependent" || activity.resources.is_empty() || activity.duration_hours == duration {
        return Ok(None);
    }
    // Editing Duration (B05): Fixed Units and Fixed Duration & Units keep Units and recalculate Units/Time;
    // Fixed Units/Time and Fixed Duration & Units/Time keep Units/Time and recalculate Units.
    match DurationType::parse(&activity.duration_type) {
        Some(DurationType::FixedDurationAndUnitsPerTime) | None => {}
        Some(kind) => {
            require_assignment_edit(doc, &activity.id)?;
            let (old, new) = (
                activity.duration_hours.whole().ok_or("Duration holds part of an hour; enter whole hours")?,
                duration.whole().ok_or("Enter whole hours of Duration")?,
);
            let updates = activity.resources.iter().map(|value| -> Result<Value> {
                let row = ResourceAssignment::read(value)?;
                let context = |error: String| format!("Activity {}, resource {}: {error}", activity.id, row.resource_id);
                let mut updated = value.clone();
                if kind == DurationType::FixedUnitsPerTime {
                    let rate = current_rate(&row, old).map_err(&context)?;
                    let units = sam_domain::costs::product(&rate, &new.to_string())?;
                    updated["planned_units_hours"] = units.clone().into();
                    updated["remaining_units_hours"] = units.into();
                } else if row.fixed_units_per_hour.is_some() {
                    match exact_rate(&row.planned_units_hours, new)? {
                        Some(rate) => updated["fixed_units_per_hour"] = rate.into(),
                        None => { updated.as_object_mut().ok_or("Invalid assignment")?.remove("fixed_units_per_hour"); }
                    }
                }
                Ok(updated)
            }).collect::<Result<Vec<_>>>()?;
            return Ok(Some(updates));
        }
    }
    if activity.duration_type != "fixed_duration" {
        return Ok(None);
    }
    require_assignment_edit(doc, &activity.id)?;
    let updates = activity.resources.iter().map(|value| -> Result<Value> {
        let row = ResourceAssignment::read(value)?;
        let context = |error: String| format!("Activity {}, resource {}: {error}", activity.id, row.resource_id);
        sam_engine::validate_fixed_duration_assignment(activity, &row).map_err(&context)?;
        let units = sam_engine::fixed_duration_assignment_units(activity, &row, duration).map_err(context)?;
        let mut updated = value.clone();
        updated["planned_units_hours"] = units.clone().into();
        updated["remaining_units_hours"] = units.into();
        Ok(updated)
    }).collect::<Result<Vec<_>>>()?;
    Ok(Some(updates))
}

/// One shared refusal for command calculation and every desktop Schedule entry.
pub fn require_local_assignment_calculation(doc: &ProjectDocument) -> Result<()> {
    assignment_calculation(doc, false)
}

/// A project's own Schedule (not a linked-group or closed-project calculation). An imported project with Resource
/// Dependent activities is scheduled on the assignments typed from its retained file for that calculation
pub fn require_schedule_calculation(doc: &ProjectDocument) -> Result<()> {
    assignment_calculation(doc, true)
}

/// An imported project (retained source) with Resource Dependent activities.
pub(crate) fn retained_resource_dependent(doc: &ProjectDocument) -> bool {
    doc.source_xer.is_some() && doc.input.activities.iter().any(|a| a.activity_type == "resource_dependent")
}

/// An imported project whose own Schedule types its assignments from the retained file
/// (`resource_copy::schedule_projection`): Resource Dependent activities, or TASKRSRC rows for Task Dependent ones
///.
/// A project whose activities already hold typed assignments keeps them.
pub(crate) fn retained_assignments(doc: &ProjectDocument) -> bool {
    retained_resource_dependent(doc)
        || (doc.source_xer.is_some()
            && (crate::resource_copy::adopted(doc) || doc.input.activities.iter().all(|a| a.resources.is_empty()))
            && crate::resource_copy::retained_assignment_rows(doc))
}

fn assignment_calculation(doc: &ProjectDocument, typed_from_source: bool) -> Result<()> {
    crate::compat_conversion::require_scheduling(doc)?;
    if typed_from_source && retained_assignments(doc) {
        // The projection's assignments and resources are checked where Schedule builds them.
        return validate(doc);
    }
    if doc
.input
.activities
.iter()
.any(|a| a.activity_type == "resource_dependent")
    {
        // A Resource Dependent activity is scheduled on its assignments and their resource
        // calendars. A project read from an XER keeps TASKRSRC and RSRC in the retained file,
        // resource copy (resource_copy.rs) types them into an editable project, which schedules
        if doc.source_xer.is_some() && !crate::resource_copy::adopted(doc) {
            return Err("Resource Dependent Schedule accepts local documents only; retained source schedule is unchanged. The assignments and resource calendars that set a Resource Dependent activity's dates stay untyped in the retained source file. Copy them into an editable project with the reviewed resource copy (workspace prepare-resource-copy, then apply-resource-copy) and schedule that project".into());
        }
        require_resource_directory_edit(doc)?;
    }
    validate(doc)?;
    sam_engine::validate_resource_calculation(&doc.input, &doc.resource_directory)
}

pub fn require_assignment_edit(doc: &ProjectDocument, activity_id: &str) -> Result<()> {
    // CURVES-3 (B17): a curve respreads with the edit (the standard behaviour); a manual hour-by-hour plan is never respread.
    if doc.input.activities.iter().filter(|a|a.id==activity_id).flat_map(|a|&a.resources).any(|v|v.get("distribution").and_then(|d|d.get("mode")).and_then(|m|m.as_str())==Some("manual")) {
        return Err("Clear manual assignment distributions explicitly before editing assignment inputs; no automatic respread or plan removal".into());
    }
    require_resource_directory_edit(doc)?;
    let a = doc
.input
.activities
.iter()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
    if a.activity_type != "task_dependent"
        && !(a.activity_type == "resource_dependent" && a.duration_type == "fixed_units_per_time")
    {
        return Err("Local hour assignments support Task Dependent or Resource Dependent Fixed Units/Time inputs only; Schedule support is separate".into());
    }
    Ok(())
}
pub fn referenced(doc: &ProjectDocument, resource_id: &str) -> bool {
    doc.input
.activities
.iter()
.flat_map(|a| &a.resources)
.any(|v| ResourceAssignment::read(v).is_ok_and(|r| r.resource_id == resource_id))
}
pub fn validate(doc: &ProjectDocument) -> Result<()> {
    sam_domain::primary_resource::validate(doc)?;
    for a in &doc.input.activities {
        let mut ids = BTreeSet::new();
        for v in &a.resources {
            if !ResourceAssignment::recognized(v) {
                continue;
            }
            let row = ResourceAssignment::read(v).map_err(|e| format!("Activity {}: {e}", a.id))?;
            validate_progress_units(a, &row)?;
            crate::saved_resource_identity(&row.resource_id)?;
            if !ids.insert(row.resource_id.clone()) {
                return Err(format!(
                    "Activity {} has duplicate local resource assignments",
                    a.id
));
            }
            let resource = doc
.resource_directory
.iter()
.find(|r| r.id == row.resource_id)
.ok_or("Local assignment references an unknown Resource ID")?;
            if resource.resource_type == ResourceType::Material {
                return Err("Material quantities require a unit of measure; local assignments support Labor and Nonlabor hours only".into());
            }
            // resource copy admits a file's Fixed Units ones); editing them is still limited to Fixed Units/Time
            // (require_assignment_edit).
            if a.activity_type != "task_dependent"
                && !(a.activity_type == "resource_dependent"
                    && matches!(a.duration_type.as_str(), "fixed_units_per_time" | "fixed_units" | "fixed_duration_and_units" | "fixed_duration"))
            {
                return Err("Local hour assignments support Task Dependent or Resource Dependent inputs only; Schedule support is separate".into());
            }
        }
    }
    Ok(())
}
pub fn upsert(
    doc: &mut ProjectDocument,
    activity_id: &str,
    resource_id: String,
    planned_units_hours: String,
    remaining_units_hours: String,
    existing: bool,
) -> Result<()> {
    require_assignment_edit(doc, activity_id)?;
    if doc
.input
.activities
.iter()
.any(|a| a.id == activity_id && a.status != "not_started")
    {
        return Err("Use Edit progress to enter all assignment actual and remaining hours together; estimate editing requires Not Started".into());
    }
    let pricing = (!existing).then(|| doc.project_record.as_ref()?.default_rate_type).flatten()
.filter(|&rate| rate != 1)
.map(|price_type| sam_domain::assignments::AssignmentPricing { price_type, override_price_per_hour: None, rate_role: None, role_prices: Vec::new() });
    // Project Details > Resources "Drive activity dates by default": a new
    // assignment takes it. A Resource Dependent activity keeps one driving assignment, so its first one always drives.
    let drives_activity = existing
        || sam_domain::project_record::effective(doc).options.drive_dates_by_default
        || doc.input.activities.iter().any(|a| {
            a.id == activity_id
                && a.activity_type == "resource_dependent"
                && !a.resources.iter().any(|v| ResourceAssignment::read(v).is_ok_and(|r| r.drives_activity))
        });
    let row = ResourceAssignment {
        distribution:None, pricing, overtime_factor: None, actual_overtime_units_hours: None,
        kind: AssignmentKind::LocalHours,
        actual_cost: None,
        planned_cost: None,
        resource_id,
        planned_units_hours,
        remaining_units_hours,
        actual_units_hours: None,
        fixed_units_per_hour: None,
        primary: false,
        drives_activity,
        actual_start: None,
        actual_finish: None,
        remaining_units_per_hour: None,
        planned_duration_hours: None,
        remaining_duration_hours: None,
        lag_hours: None,
        planned_start: None,
        planned_finish: None,
    };
    row.validate_units()?;
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
    let index = a
.resources
.iter()
.position(|v| ResourceAssignment::read(v).is_ok_and(|r| r.resource_id == row.resource_id));
    let mut value = serde_json::to_value(&row).map_err(|e| e.to_string())?;
    // Legacy hour-edit commands do not consent to clearing or changing a fixed rate.
    if let Some(index) = index {
        for field in ["fixed_units_per_hour", "actual_units_hours", "actual_cost", "pricing", "primary", "drives_activity", "overtime_factor", "actual_overtime_units_hours", "actual_start", "actual_finish"] {
            if let Some(saved) = a.resources[index].get(field) {
                value[field] = saved.clone();
            }
        }
    }
    // Editing Units (B05): Fixed Duration & Units and Fixed Duration & Units/Time keep Duration and
    // recalculate Units/Time; Fixed Units/Time keeps Units/Time and recalculates Duration (below).
    if existing && a.activity_type == "task_dependent"
        && matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration")
        && let Some(index) = index
        && ResourceAssignment::read(&a.resources[index])?.planned_units_hours != row.planned_units_hours
        && value.get("fixed_units_per_hour").is_some()
    {
        let hours = a.duration_hours.whole().ok_or("Duration holds part of an hour; enter whole hours")?;
        match exact_rate(&row.planned_units_hours, hours)? {
            Some(rate) => value["fixed_units_per_hour"] = rate.into(),
            None if a.duration_type == "fixed_duration" => {
                return Err("Fixed Duration & Units/Time recalculates Units/Time from the new Units, and that is not an exact decimal; SAM never rounds it".into());
            }
            None => { value.as_object_mut().ok_or("Invalid assignment")?.remove("fixed_units_per_hour"); }
        }
    }
    if a.duration_type == "fixed_duration" && value.get("fixed_units_per_hour").is_some() {
        sam_engine::validate_fixed_duration_assignment(a, &ResourceAssignment::read(&value)?)?;
    }
    if existing && a.activity_type == "task_dependent" && a.duration_type == "fixed_units_per_time"
        && let Some(index) = index
    {
        let old = ResourceAssignment::read(&a.resources[index])?;
        if old.planned_units_hours != row.planned_units_hours {
            if a.resources.len() != 1 {
                return Err("Fixed Units/Time recalculates the activity Duration when Units change; with several assignments change Original Duration instead".into());
            }
            let hours = a.duration_hours.whole().ok_or("Duration holds part of an hour; Fixed Units/Time needs whole hours")?;
            let rate = current_rate(&old, hours)?;
            a.duration_hours = Hours::from_whole(hours_from_rate(&row.planned_units_hours, &rate)?);
        }
    }
    // Fixed Units keeps units/time constant, so changing Units recalculates the activity
    // Duration (ACTIVITIES-010; sam_domain::duration_types).
    if existing && a.activity_type == "task_dependent" && a.duration_type == "fixed_units" {
        if let Some(index) = index {
            let old = ResourceAssignment::read(&a.resources[index])?;
            if old.planned_units_hours != row.planned_units_hours {
                if a.resources.len() != 1 {
                    return Err("Fixed Units recalculates the activity Duration when Units change; with several assignments change Original Duration instead".into());
                }
                let hours = sam_engine::duration_after_units_edit(
                    a.duration_hours.whole().ok_or("Duration holds part of an hour; Fixed Units needs whole hours")?,
                    &old.planned_units_hours,
                    &row.planned_units_hours,
)?;
                a.duration_hours = sam_domain::schedule::Hours::from_whole(hours);
            }
        }
    }
    match (existing, index) {
        (true, Some(index)) => a.resources[index] = value,
        (false, None) => a.resources.push(value),
        (true, None) => return Err("Resource is not assigned to this activity".into()),
        (false, Some(_)) => return Err("Resource is already assigned to this activity".into()),
    }
    Ok(())
}

/// RES-13: mark an assignment as driving or nondriving. Only a Resource Dependent
/// activity uses the flag (a nondriving assignment is scheduled inside the dates the
/// driving ones set); a Task Dependent activity keeps it as an input, unused.
pub fn set_driving(
    doc: &mut ProjectDocument,
    activity_id: &str,
    resource_id: &str,
    drives: bool,
) -> Result<()> {
    require_assignment_edit(doc, activity_id)?;
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
    let index = a
.resources
.iter()
.position(|v| ResourceAssignment::read(v).is_ok_and(|r| r.resource_id == resource_id))
.ok_or("Resource is not assigned to this activity")?;
    if !drives && a.activity_type == "resource_dependent" {
        let others = a.resources.iter().enumerate().any(|(i, v)| {
            i != index && ResourceAssignment::read(v).is_ok_and(|r| r.drives_activity)
        });
        if !others {
            return Err("A Resource Dependent activity needs at least one driving assignment; make another assignment drive first".into());
        }
    }
    let object = a.resources[index].as_object_mut().ok_or("Invalid assignment")?;
    if drives {
        object.remove("drives_activity");
    } else {
        object.insert("drives_activity".into(), false.into());
    }
    Ok(())
}

pub fn set_fixed_rate(
    doc: &mut ProjectDocument,
    activity_id: &str,
    resource_id: &str,
    rate: Option<String>,
) -> Result<()> {
    require_assignment_edit(doc, activity_id)?;
    if let Some(value) = &rate {
        sam_domain::assignments::validate_fixed_rate(value)?;
    }
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
    let index = a
.resources
.iter()
.position(|v| ResourceAssignment::read(v).is_ok_and(|r| r.resource_id == resource_id))
.ok_or("Resource is not assigned to this activity")?;
    let updated_units = match &rate {
        Some(rate) if a.duration_type == "fixed_duration" => {
            let mut row = ResourceAssignment::read(&a.resources[index])?;
            row.fixed_units_per_hour = Some(rate.clone());
            Some(sam_engine::fixed_duration_assignment_units(a, &row, a.duration_hours)?)
        }
        // Editing Units/Time (B05): Fixed Duration & Units keeps Duration and recalculates Units.
        Some(rate) if a.activity_type == "task_dependent" && a.duration_type == "fixed_duration_and_units" => {
            let hours = a.duration_hours.whole().ok_or("Duration holds part of an hour; enter whole hours")?;
            Some(sam_domain::costs::product(rate, &hours.to_string())?)
        }
        // Fixed Units and Fixed Units/Time keep Units and recalculate Duration.
        Some(rate) if a.activity_type == "task_dependent" && matches!(a.duration_type.as_str(), "fixed_units" | "fixed_units_per_time") => {
            if a.resources.len() != 1 {
                return Err("This duration type recalculates the activity Duration when Units/Time change; with several assignments change Original Duration instead".into());
            }
            let row = ResourceAssignment::read(&a.resources[index])?;
            a.duration_hours = Hours::from_whole(hours_from_rate(&row.planned_units_hours, rate)?);
            None
        }
        _ => None,
    };
    let object = a.resources[index].as_object_mut().ok_or("Invalid assignment")?;
    if let Some(rate) = rate {
        object.insert("fixed_units_per_hour".into(), rate.into());
    } else {
        object.remove("fixed_units_per_hour");
    }
    if let Some(units) = updated_units {
        object.insert("planned_units_hours".into(), units.clone().into());
        object.insert("remaining_units_hours".into(), units.into());
    }
    Ok(())
}
