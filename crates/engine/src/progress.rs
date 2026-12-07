//! Progress entry and historical in-sequence diagnostics. Dates come from the engine.
use crate::WholeHours;
use crate::calendar::{WorkCalendar, date};
use sam_domain::{
    schedule::{Activity, ProjectSnapshot},
};
use std::collections::BTreeMap;

pub fn validate_project_progress(p: &ProjectSnapshot) -> Result<(), String> {
    let constrained: Vec<_> = p
.activities
.iter()
.filter(|a| !a.constraints.is_empty())
.map(|a| a.id.as_str())
.collect();
    if !constrained.is_empty() {
        return Err(format!(
            "Remove constraints from {} before editing or scheduling progress; constrained progress is unsupported and actuals stay unchanged",
            constrained.join(", ")
));
    }
    Ok(())
}

pub fn validate_progress_edit(a: &Activity) -> Result<(), String> {
    if a.activity_type != "task_dependent"
        || !matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration" | "fixed_units" | "fixed_units_per_time")
        || !sam_domain::percent_complete::TYPES.contains(&a.percent_complete_type.as_str())
        || !a.constraints.is_empty()
        || !a.resources.is_empty()
        || a.expected_finish.is_some()
        || !matches!(
            a.status.as_str(),
            "not_started" | "in_progress" | "completed"
)
    {
        return Err("Progress editing supports task-dependent duration progress without assignments, constraints or expected finish; retained data was not removed".into());
    }
    crate::validate_duration(&a.activity_type, a.duration_hours)
}

/// Progress entry under the rules, with the historical input validator for legacy edits.
pub fn validate_project_progress_for(p: &ProjectSnapshot, compat: bool) -> Result<(), String> {
    if compat { Ok(()) } else { validate_project_progress(p) }
}

pub fn validate_progress_edit_for(a: &Activity, compat: bool) -> Result<(), String> {
    if !compat {
        return validate_progress_edit(a);
    }
    // activity (554 of 554 started ones exported with the date they were imported with), so it is entered here like a Task
    // Dependent activity's, and the activity is scheduled from it by its assignments. The standard behaviour sets the actual dates of Level of
    // Effort and WBS Summary activities itself. Refusesweep row 94 (the 25.12 release behaviour,, ROW94-RESULT.md): ACCEPTS
    // ticking Finished on both (actual duration the full length, remaining 0, 100%, no message, nothing greyed); Schedule
    // keeps it on the Level of Effort activity and reverts it on the WBS Summary activity (back to unfinished, rolled up
    // from its linked activities). So both are entered like any activity's here, never refused. ASSUMPTION until captured:
    // Started and a typed Actual Start behave the same way.
    match a.activity_type.as_str() {
        "task_dependent" | "start_milestone" | "finish_milestone" | "resource_dependent" | "level_of_effort" | "wbs_summary" => {}
        _ => return Err("Unsupported activity type for progress".into()),
    }
    // Every percent complete type (B34): progress is the dates and remaining duration; Physical % Complete is its
    // own entry and Units % Complete follows the assignments.
    sam_domain::percent_complete::validate_type(&a.percent_complete_type)?;
    // A Resource Dependent activity always works through its assignments; its own dates are entered as expected.
    // R27-TYPEDPROG: a Task Dependent activity takes its own status, actual dates and Remaining Duration too, and its
    // assignments follow at the shared root (commands::assignments); only the other kinds still go through their assignments.
    if !a.resources.is_empty() && !matches!(a.activity_type.as_str(), "resource_dependent" | "task_dependent") {
        return Err("Progress of an activity with resource assignments is entered with its assignments".into());
    }
    if !matches!(a.status.as_str(), "not_started" | "in_progress" | "completed") {
        return Err("Unsupported activity progress status".into());
    }
    // A Resource Dependent activity's duration is checked as a Task Dependent one's (as the assignment route does).
    // Level of Effort and WBS Summary progress is entered like a task's (row 94), so their duration is checked the same way.
    let kind = if matches!(a.activity_type.as_str(), "resource_dependent" | "level_of_effort" | "wbs_summary") { "task_dependent" } else { a.activity_type.as_str() };
    crate::validate_activity_duration(kind, a.duration_hours.minutes().div_ceil(60))
}

/// A date to the minute, as the rules store actual dates.
fn minute_date(value: &str) -> Result<chrono::NaiveDateTime, String> {
    use chrono::Datelike;
    let d = chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Invalid date {value:?}; use YYYY-MM-DD HH:MM"))?;
    if d.format("%Y-%m-%d %H:%M").to_string() != value || !(1900..=2200).contains(&d.year()) {
        return Err("Dates must use YYYY-MM-DD HH:MM in years 1900..2200".into());
    }
    Ok(d)
}

pub fn validate_progress_for(a: &Activity, data_date: &str, compat: bool) -> Result<(), String> {
    if !compat {
        return validate_progress(a, data_date);
    }
    let milestone = matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone");
    if a.status == "not_started" {
        if a.actual_start.is_some() || a.actual_finish.is_some() || a.remaining_duration_hours.is_some_and(|n| n != a.duration_hours) {
            return Err("Not Started requires no actual dates and Remaining equal to Original Duration".into());
        }
        return Ok(());
    }
    validate_progress_edit_for(a, true)?;
    let dd = minute_date(data_date)?;
    let start = minute_date(a.actual_start.as_deref().ok_or("Started requires an Actual Start")?)?;
    if start > dd {
        return Err("Actual Start must not be after the Data Date".into());
    }
    let remaining = a.remaining_duration_hours.ok_or("Progress requires explicit Remaining Duration")?.minutes();
    match a.status.as_str() {
        "in_progress" => {
            if milestone {
                return Err("A milestone is Not Started or Finished: it has no In Progress state".into());
            }
            if a.actual_finish.is_some() {
                return Err("Started requires no Actual Finish; mark Finished to record it".into());
            }
            // An In Progress activity may have no remaining duration left: The 25.12 release exports hold 187 such Task and Resource
            // Dependent activities in 101 files.
            if !(0..=87840 * 60).contains(&remaining) {
                return Err("Started requires a Remaining Duration of up to 87840 hours".into());
            }
            Ok(())
        }
        "completed" => {
            if remaining != 0 {
                return Err("Finished requires zero Remaining hours".into());
            }
            let finish = minute_date(a.actual_finish.as_deref().ok_or("Finished requires an Actual Finish")?)?;
            if finish > dd {
                return Err("Actual Finish must not be after the Data Date".into());
            }
            if milestone {
                if finish != start {
                    return Err("A finished milestone has one date: its Actual Start and Actual Finish are the same".into());
                }
            } else if finish <= start {
                return Err("Actual Finish must be after Actual Start and not after Data Date".into());
            }
            if (finish - start).num_days() > crate::calendar::HORIZON_DAYS {
                return Err("Actual span exceeds calculation horizon".into());
            }
            Ok(())
        }
        _ => Err("Unsupported activity progress status".into()),
    }
}

/// Repair check under the rules: each activity's own entry is checked; ordering against
/// predecessors is the schedule options' business (Retained Logic, Progress Override), so no
/// out-of-sequence refusal applies.
pub fn validate_progress_repair_for(before: &ProjectSnapshot, after: &ProjectSnapshot, edited: &str, compat: bool) -> Result<Vec<String>, String> {
    if !compat {
        return validate_progress_repair(before, after, edited);
    }
    let a = after.activities.iter().find(|a| a.id == edited).ok_or("Unknown activity")?;
    validate_progress_for(a, &after.project.data_date, true).map_err(|e| format!("{}: {e}", a.id))?;
    Ok(vec![])
}

pub fn validate_progress(a: &Activity, data_date: &str) -> Result<(), String> {
    if a.status == "not_started" {
        if a.actual_start.is_some()
            || a.actual_finish.is_some()
            || a.remaining_duration_hours
.is_some_and(|n| n != a.duration_hours)
        {
            return Err(
                "Not Started requires no actual dates and Remaining equal to Original Duration"
.into(),
);
        }
        return Ok(());
    }
    validate_progress_edit(a)?;
    let dd = date(data_date)?;
    let start = date(
        a.actual_start
.as_deref()
.ok_or("Started requires an Actual Start")?,
)?;
    if start > dd {
        return Err("Actual Start must not be after the Data Date".into());
    }
    let remaining = a
.remaining_duration_hours
.ok_or("Progress requires explicit Remaining Duration")?
.whole()
.ok_or("Remaining holds part of an hour; SAM's own engine schedules whole hours")?;
    match a.status.as_str() {
        "in_progress" => {
            if a.actual_finish.is_some() {
                return Err("Started requires no Actual Finish; mark Finished to record it".into());
            }
            if !(1..=87840 * 60).contains(&remaining) {
                return Err("Started requires positive Remaining Duration of up to 87840 hours".into());
            }
            Ok(())
        }
        "completed" => {
            if remaining != 0 {
                return Err("Finished requires zero Remaining hours".into());
            }
            let finish = date(
                a.actual_finish
.as_deref()
.ok_or("Finished requires an Actual Finish")?,
)?;
            if finish <= start || finish > dd {
                return Err(
                    "Actual Finish must be after Actual Start and not after Data Date".into(),
);
            }
            if (finish - start).num_days() > crate::calendar::HORIZON_DAYS {
                return Err("Actual span exceeds calculation horizon".into());
            }
            Ok(())
        }
        _ => Err("Unsupported activity progress status".into()),
    }
}

/// Same sequence/release rule used by the progress draft and calculation.
/// Commands may stage intermediate states; this reports whether they can schedule.
pub fn validate_progress_sequence(p: &ProjectSnapshot) -> Result<(), String> {
    if p.activities.iter().all(|a| a.status == "not_started") {
        return Ok(());
    }
    match inspect_sequence(p)?.first() {
        Some(conflict) => Err(conflict.message(date(&p.project.data_date)?)),
        None => Ok(()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SequenceConflict {
    predecessor: String,
    successor: String,
    actual_start: chrono::NaiveDateTime,
    // None means the predecessor is unfinished, not an unknown or invalid date.
    bound: Option<chrono::NaiveDateTime>,
    lag_hours: i32,
    original_duration: u32,
    /// An SS link: the bound counts from the predecessor's Actual Start, not its Actual Finish.
    from_start: bool,
}
impl SequenceConflict {
    fn message(&self, data_date: chrono::NaiveDateTime) -> String {
        match self.bound {
            None => format!(
                "Out-of-sequence progress at {}: predecessor {} must be marked {} to validate this Actual Start",
                self.successor, self.predecessor, if self.from_start { "Started" } else { "Finished" }
),
            Some(bound) => {
                let detail = format!(
                    "{} ({} {} {} {}h lag)",
                    bound.format("%d-%b-%y %H:%M"),
                    self.predecessor,
                    if self.from_start { "start" } else { "finish" },
                    if self.lag_hours < 0 { "-" } else { "+" },
                    self.lag_hours.unsigned_abs()
);
                if bound > data_date {
                    format!(
                        "Out-of-sequence progress at {}: release {} is after Data Date; leave Not Started. Clear Started/Finished and actual dates; set Remaining to {}h (Original Duration). If entered incorrectly, correct {}'s {} or the lag.",
                        self.successor, detail, self.original_duration, self.predecessor,
                        if self.from_start { "Actual Start" } else { "Actual Finish" }
)
                } else {
                    format!(
                        "Out-of-sequence progress at {}: Actual Start must be at or after {}",
                        self.successor, detail
)
                }
            }
        }
    }
    fn no_worse_than(&self, old: &Self) -> bool {
        self.actual_start >= old.actual_start
            && match (self.bound, old.bound) {
                (None, None) | (Some(_), None) => true,
                (Some(new), Some(old)) => new <= old,
                (None, Some(_)) => false,
            }
    }
}

/// Guard one progress-only edit. The command service owns structural validation.
/// Unknown/unsupported input is an error, never a recoverable conflict.
pub fn validate_progress_repair(
    before: &ProjectSnapshot,
    after: &ProjectSnapshot,
    edited_activity: &str,
) -> Result<Vec<String>, String> {
    for p in [before, after] {
        validate_project_progress(p)?;
        for a in &p.activities {
            validate_progress_edit(a).map_err(|e| format!("{}: {e}", a.id))?;
            validate_progress(a, &p.project.data_date).map_err(|e| format!("{}: {e}", a.id))?;
        }
    }
    let old = inspect_sequence(before)?;
    let new = inspect_sequence(after)?;
    let by_edge: BTreeMap<_, _> = old
.iter()
.map(|c| ((c.predecessor.as_str(), c.successor.as_str()), c))
.collect();
    let dd = date(&after.project.data_date)?;
    for conflict in &new {
        let prior = by_edge.get(&(conflict.predecessor.as_str(), conflict.successor.as_str()));
        if !prior.is_some_and(|c| conflict.no_worse_than(c)) {
            if old.is_empty() {
                return Err(conflict.message(dd));
            }
            return Err(format!(
                "Repair would add or worsen a conflict. {}",
                conflict.message(dd)
));
        }
    }
    if !new.is_empty() && new == old {
        if let Some(conflict) = new.iter().find(|c| c.successor == edited_activity) {
            return Err(conflict.message(dd));
        }
        let activities = new
.iter()
.map(|c| c.successor.as_str())
.collect::<std::collections::BTreeSet<_>>()
.into_iter()
.collect::<Vec<_>>()
.join(", ");
        return Err(format!(
            "Fix out-of-sequence progress at {activities} first; this edit doesn't change those conflicts."
));
    }
    Ok(new
.into_iter()
.map(|c| c.successor)
.collect::<std::collections::BTreeSet<_>>()
.into_iter()
.collect())
}

fn inspect_sequence(p: &ProjectSnapshot) -> Result<Vec<SequenceConflict>, String> {
    if p.activities.iter().any(|a| a.calendar != p.calendar.id) {
        return Err("Progress with non-default activity calendars is not supported; original inputs are retained".into());
    }
    if p.activities
.iter()
.any(|a| a.activity_type != "task_dependent")
    {
        return Err("Progress calculations currently require task-dependent activities only; milestone progress is unimplemented".into());
    }
    if p.relationships.iter().any(|r| !matches!(r.relationship_type.as_str(), "FS" | "SS")) {
        return Err("Progress calculations currently support signed FS and SS lag only; FF/SF remain unsupported".into());
    }
    let by_id: BTreeMap<_, _> = p.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let calendar = WorkCalendar::new(&p.calendar)?;
    // Parse each actual once for relationship checks, not strings once per edge.
    let actuals: BTreeMap<_, _> = p
.activities
.iter()
.map(|a| {
            Ok((
                a.id.as_str(),
                (
                    a.actual_start.as_deref().map(date).transpose()?,
                    a.actual_finish.as_deref().map(date).transpose()?,
),
))
        })
.collect::<Result<_, String>>()?;
    let mut conflicts = Vec::new();
    for r in &p.relationships {
        let pred = by_id.get(r.predecessor.as_str()).ok_or("Unknown relationship predecessor")?;
        let succ = by_id.get(r.successor.as_str()).ok_or("Unknown relationship successor")?;
        crate::validate_lag_hours(r.lag_hours)?;
        let from_start = r.relationship_type == "SS";
        let (start, finish) = actuals[pred.id.as_str()];
        let source = if from_start && pred.status != "not_started" {
            Some(start.ok_or("Started predecessor requires Actual Start")?)
        } else if !from_start && pred.status == "completed" {
            Some(finish.ok_or("Completed predecessor requires Actual Finish")?)
        } else {
            None
        };
        let sequence = source.map(|at| calendar.shift(at, r.lag_hours.whole_hours())).transpose()?;
        if succ.status != "not_started" {
            let start = actuals[succ.id.as_str()]
.0
.ok_or("Started successor requires Actual Start")?;
            if sequence.is_none_or(|bound| bound > start) {
                conflicts.push(SequenceConflict {
                    predecessor: pred.id.clone(),
                    successor: succ.id.clone(),
                    actual_start: start,
                    bound: sequence,
                    lag_hours: r.lag_hours.whole_int(),
                    original_duration: succ.duration_hours.whole_int(),
                    from_start,
                });
            }
        }
    }
    conflicts.sort_by(|a, b| (&a.predecessor, &a.successor).cmp(&(&b.predecessor, &b.successor)));
    Ok(conflicts)
}
