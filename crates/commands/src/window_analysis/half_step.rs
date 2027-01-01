//! The half-step schedule of a window: the earlier update's activities, relationships, durations (original and remaining
//! planning values), constraints and calendars, with the later update's progress for every activity present in both;
//! activities only the later update has are left out, activities only the earlier one has keep its values; the data date
//! is the later update's. The progress effect is the half-step's finish against the earlier finish; the revision effect
//! is the later update's finish against the half-step's, so the two add up to the movement exactly.
use super::measure::{CalcView, recalculate};
use super::report::HalfStepSchedule;
use crate::Result;
use sam_domain::{assignments::ResourceAssignment, schedule::Activity, workspace::ProjectDocument};
use std::collections::BTreeMap;

/// What the construction did, for the Half-Step tab.
pub(super) struct Built {
    pub document: ProjectDocument,
    pub progress_applied: usize,
    pub left_out_added: usize,
    pub kept_deleted: usize,
}

/// What a status update tells of an activity's people and machines goes with its progress: the hours worked, what they cost, their own
/// actual dates, and no hours left once the activity is finished. What a planner decides (planned units, Units/Time, prices) stays the
/// earlier update's. Without it a started activity whose assignments have hours of their own could not be calculated (31 Dec 2026, two.mpp).
fn take_work_done(activity: &mut Activity, update: &Activity) {
    let told: Vec<ResourceAssignment> = update.resources.iter().filter_map(|value| ResourceAssignment::read(value).ok()).collect();
    let (started, finished) = (activity.status != "not_started", activity.status == "completed");
    for value in &mut activity.resources {
        let Ok(mut row) = ResourceAssignment::read(value) else { continue };
        match told.iter().find(|later| later.resource_id == row.resource_id) {
            Some(later) => {
                row.actual_units_hours.clone_from(&later.actual_units_hours);
                row.actual_overtime_units_hours.clone_from(&later.actual_overtime_units_hours);
                row.actual_cost.clone_from(&later.actual_cost);
                row.actual_start.clone_from(&later.actual_start);
                row.actual_finish.clone_from(&later.actual_finish);
            }
            // The later update dropped it: the revision's doing. It stays here, with the hours it had.
            None if started => {}
            None => (row.actual_units_hours, row.actual_overtime_units_hours, row.actual_cost, row.actual_start, row.actual_finish) = (None, None, None, None, None),
        }
        if started && row.actual_units_hours.is_none() { row.actual_units_hours = Some("0".into()); }
        if finished { row.remaining_units_hours = "0".into(); }
        if let Ok(row) = serde_json::to_value(row) { *value = row; }
    }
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
        take_work_done(activity, update);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, msp_exchange};
    use sam_exchange::{TextEncoding, msp_xml::Format, project_import::ImportContext};

    /// The course's three updates as XER and as the.mpp files made from them: every window splits the same way.
    #[test]
    fn updates_from_mpp_files_split_like_their_xer_files() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/course-mgcc/");
        let context = || ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true };
        let mut read: Vec<(ProjectDocument, ProjectDocument)> = Vec::new();
        for name in ["MGCC update 0 baseline.xer", "MGCC update 1.xer", "MGCC update 2.xer"] {
            let xer = sam_exchange::project_import::preview_source(std::fs::read(format!("{folder}{name}")).unwrap(), TextEncoding::Utf8, context()).unwrap().document;
            let mut session = Session::new(xer.clone()).unwrap();
            session.schedule().unwrap();
            let (_, back) = msp_exchange::import_check(Format::Mpp, session.export_mpp_bytes().unwrap().0, context()).unwrap();
            read.push((xer, back.document().clone()));
        }
        assert!(read[1].1.input.activities.iter().any(|a| a.status != "not_started" && !a.resources.is_empty()), "the later .mpp has started work with people on it");
        for pair in read.windows(2) {
            let (from_xer, _) = run(&pair[0].0, &pair[1].0).unwrap();
            let (from_mpp, built) = run(&pair[0].1, &pair[1].1).unwrap();
            assert!(built.progress_applied > 0);
            assert_eq!(from_mpp.finish, from_xer.finish);
        }
    }
}
