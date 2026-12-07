//! The half-step schedule of a window: the earlier update's activities, relationships, durations (original and remaining
//! planning values), constraints and calendars, with the later update's progress for every activity present in both;
//! activities only the later update has are left out, activities only the earlier one has keep its values; the data date
//! is the later update's. The progress effect is the half-step's finish against the earlier finish; the revision effect
//! is the later update's finish against the half-step's, so the two add up to the movement exactly.
use super::measure::{CalcView, recalculate};
use super::report::HalfStepSchedule;
use crate::Result;
use sam_domain::workspace::ProjectDocument;
use std::collections::BTreeMap;

/// What the construction did, for the Half-Step tab.
pub(super) struct Built {
    pub document: ProjectDocument,
    pub progress_applied: usize,
    pub left_out_added: usize,
    pub kept_deleted: usize,
}

/// The progress fields of an activity (everything a status update changes and nothing a planner revises):
/// status, actual start, actual finish, remaining duration (once the activity has started), percent complete,
/// suspend and resume dates.
pub(super) fn build(earlier: &ProjectDocument, later: &ProjectDocument) -> Built {
    let in_later: BTreeMap<&str, &sam_domain::schedule::Activity> = later.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut document = earlier.clone();
    let mut progress_applied = 0;
    let mut kept_deleted = 0;
    for activity in &mut document.input.activities {
        let Some(update) = in_later.get(activity.id.as_str()) else {
            kept_deleted += 1;
            continue;
        };
        let before = (
            activity.status.clone(),
            activity.actual_start.clone(),
            activity.actual_finish.clone(),
            activity.remaining_duration_hours,
            activity.physical_percent_complete.clone(),
            activity.suspend_date.clone(),
            activity.resume_date.clone(),
);
        activity.status.clone_from(&update.status);
        activity.actual_start.clone_from(&update.actual_start);
        activity.actual_finish.clone_from(&update.actual_finish);
        // A not-started activity's remaining duration is its planning value: it stays the earlier update's.
        let old_remaining = activity.remaining_duration_hours.unwrap_or(activity.duration_hours);
        if update.status != "not_started" {
            activity.remaining_duration_hours = update.remaining_duration_hours;
        }
        activity.physical_percent_complete.clone_from(&update.physical_percent_complete);
        activity.suspend_date.clone_from(&update.suspend_date);
        activity.resume_date.clone_from(&update.resume_date);
        // R26-UNITS: the activity's assignments follow its new Remaining Duration by its duration type; one the types' rule cannot
        // follow (an assignment the earlier update typed differently) is left as it was and the calculation names it.
        let _ = crate::assignments::follow_duration_change(activity, activity.duration_hours, old_remaining);
        let after = (
            activity.status.clone(),
            activity.actual_start.clone(),
            activity.actual_finish.clone(),
            activity.remaining_duration_hours,
            activity.physical_percent_complete.clone(),
            activity.suspend_date.clone(),
            activity.resume_date.clone(),
);
        if before != after {
            progress_applied += 1;
        }
    }
    let earlier_ids: std::collections::BTreeSet<&str> = earlier.input.activities.iter().map(|a| a.id.as_str()).collect();
    let left_out_added = later.input.activities.iter().filter(|a| !earlier_ids.contains(a.id.as_str())).count();
    document.input.project.data_date.clone_from(&later.input.project.data_date);
    Built { document, progress_applied, left_out_added, kept_deleted }
}

/// Calculate the half-step of the window (earlier, later) with the earlier update's own saved options at the later data date.
pub(super) fn run(earlier: &ProjectDocument, later: &ProjectDocument) -> Result<(CalcView, Built)> {
    let built = build(earlier, later);
    let date = built.document.input.project.data_date.clone();
    let view = recalculate(&built.document, &date)?;
    Ok((view, built))
}

/// The three schedules behind a window's split, as the Half-Step tab lists them.
pub(super) fn schedules(
    from_label: &str,
    to_label: &str,
    from_date: &str,
    to_date: &str,
    start_finish: Option<&str>,
    half_finish: Option<&str>,
    end_finish: Option<&str>,
    built: Option<&Built>,
) -> Vec<HalfStepSchedule> {
    let row = |name: String, data_date: &str, logic: &str, progress: &str, finish: Option<&str>, built: Option<&Built>| HalfStepSchedule {
        name,
        data_date: data_date.to_owned(),
        logic_from: logic.to_owned(),
        progress_from: progress.to_owned(),
        finish: finish.map(str::to_owned),
        left_out_added: built.map_or(0, |b| b.left_out_added),
        kept_deleted: built.map_or(0, |b| b.kept_deleted),
        progress_applied: built.map_or(0, |b| b.progress_applied),
    };
    vec![
        row(format!("{from_label} as it was"), from_date, from_label, from_label, start_finish, None),
        row("Half-step".to_owned(), to_date, from_label, to_label, half_finish, built),
        row(format!("{to_label} as it was"), to_date, to_label, to_label, end_finish, None),
    ]
}
