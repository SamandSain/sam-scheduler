//! Milestone columns of TASK: task_type TT_Mile (start milestone) and TT_FinMile
//! (finish milestone), their zero durations and the progress states a milestone
//! can carry. Owner: A7-NETWORK-2 (ACTIVITIES-007 part 1). The importer already
//! reads both types back (project_import.rs `task_type`).
//!
//! A milestone has zero original and remaining duration, no resource
//! assignment and either has not happened (Not Started) or has (Completed, its
//! one actual date written to both actual columns). An in-progress state and an
//! expected finish do not exist for it.
use sam_domain::schedule::Activity;

/// True for the two milestone types.
pub(super) fn is_milestone(a: &Activity) -> bool {
    matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone")
}

/// TASK.task_type for an activity this export admits.
pub(super) fn task_type(a: &Activity) -> &'static str {
    match a.activity_type.as_str() {
        "start_milestone" => "TT_Mile",
        "finish_milestone" => "TT_FinMile",
        "level_of_effort" => "TT_LOE",
        "resource_dependent" => "TT_Rsrc",
        "wbs_summary" => "TT_WBS",
        _ => "TT_Task",
    }
}

/// Refusals for a milestone: zero durations, not in progress, no expected
/// finish, and a completed milestone has one date for both actuals.
pub(super) fn check(a: &Activity) -> Result<(), String> {
    if !is_milestone(a) {
        return Ok(());
    }
    let id = &a.id;
    if a.duration_hours.minutes() != 0 || a.remaining_duration_hours.is_some_and(|r| r.minutes() != 0) {
        return Err(format!("Activity {id}: a milestone has zero original and remaining duration"));
    }
    if a.status == "in_progress" {
        return Err(format!("Activity {id}: a milestone is Not Started or Completed, never In Progress"));
    }
    if a.expected_finish.is_some() {
        return Err(format!("Activity {id}: a milestone has no expected finish"));
    }
    if a.status == "completed" && a.actual_start != a.actual_finish {
        return Err(format!("Activity {id}: a completed milestone has one actual date, the same actual start and actual finish"));
    }
    Ok(())
}

/// A milestone carries no resource assignment: refuse any quantity or primary resource.
pub(super) fn check_unassigned(a: &Activity, quantities: Option<&[String; 4]>, has_primary: bool) -> Result<(), String> {
    if !is_milestone(a) {
        return Ok(());
    }
    let any = quantities.is_some_and(|q| q.iter().any(|v| v.parse::<f64>().map_or(true, |n| n != 0.0)));
    if any || has_primary {
        return Err(format!("Activity {}: a milestone has no resource assignment", a.id));
    }
    Ok(())
}
