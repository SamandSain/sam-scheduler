//! Dates on the screens for activities no Schedule has placed yet (r28 walk D1: a new activity showed no Start, no Finish
//! and no bar until the first Schedule, F9). The reference places a new activity at once: at the data date, with its finish
//! after its duration on its own calendar (`sam_engine::compat::new_activity_dates`, measured against the reference). These
//! rows join the last Schedule's results in `ProjectState::last_schedule_v1`: display only, never saved and never a
//! calculation of SAM's, so measures, reports, summaries and exports do not count them, and the "Not scheduled" badge
//! still says a Schedule is due. The next Schedule places every activity by its logic and replaces them.
use sam_domain::{
    ActivityKey, ActivityResult,
    schedule::Activity,
    workspace::{CalculatedSchedule, ProjectDocument, ProjectState},
};
use sam_engine::compat::{NewActivityKind, new_activity_dates};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Marks a row placed here rather than by a Schedule, so it is placed again after the next edit (a changed duration or
/// calendar moves its finish, as the reference's does).
pub const MARK: &str = "sam_provisional_v1";
/// The profile of a display schedule made only of such rows (a project not yet scheduled).
pub const PROFILE: &str = "provisional-v1";

/// Adds the rows of the activities the shown dates leave out, and places again the ones added before. Nothing changes
/// while SAM's own calculation is shown, or the dates an imported file stores (the file's dates stand for every activity
/// it has until the first edit, `Session::replace_following`).
pub(crate) fn fill(state: &mut ProjectState) {
    if state.displayed_calculation().is_some() || state.file_dates_v1.is_some() {
        return;
    }
    let doc = &state.document;
    let base = state.last_schedule_v1.as_deref();
    let rows: BTreeMap<&str, &ActivityResult> = base.map(|b| b.activities.iter().map(|r| (r.key.activity.as_str(), r)).collect()).unwrap_or_default();
    let mut placed = vec![];
    let mut changed = false;
    for a in &doc.input.activities {
        let existing = rows.get(a.id.as_str());
        // A Schedule's own row stays as it was until the next Schedule (D2).
        if existing.is_some_and(|r| !r.values.contains_key(MARK)) {
            continue;
        }
        match place(doc, a) {
            Some(values) => {
                changed |= existing.map(|r| &r.values) != Some(&values);
                placed.push(ActivityResult { key: ActivityKey { project: doc.input.project.id.clone(), activity: a.id.clone() }, values });
            }
            None => changed |= existing.is_some(),
        }
    }
    let ids: BTreeSet<&str> = doc.input.activities.iter().map(|a| a.id.as_str()).collect();
    changed |= rows.iter().any(|(id, r)| r.values.contains_key(MARK) && !ids.contains(id));
    if !changed {
        return;
    }
    let mut shown = base.cloned().unwrap_or_else(|| CalculatedSchedule {
        input_sha256: String::new(),
        settings_sha256: String::new(),
        engine_source_sha256: String::new(),
        profile: PROFILE.into(),
        activities: vec![],
        transition_v1: None,
        open_project_finishes_v1: None,
        linked_schedule_v1: None,
        closed_links_v1: None,
        compat_conversion_v1: None,
        project_finish_v1: None,
        leveled_v1: false,
    });
    shown.activities.retain(|r| !r.values.contains_key(MARK));
    shown.activities.extend(placed);
    state.last_schedule_v1 = Some(Arc::new(shown));
}

/// Where the reference shows an activity it has not scheduled: an actual date where there is one, else from the data date
/// (the planned start when the project has none) by its type, its remaining duration and its calendar. None when its
/// calendar cannot place it (the activity then shows no dates until the Schedule, as before).
fn place(doc: &ProjectDocument, a: &Activity) -> Option<BTreeMap<String, String>> {
    let project = &doc.input.project;
    let from = if project.data_date.trim().is_empty() { project.planned_start.trim() } else { project.data_date.trim() };
    let from = from.get(..16).unwrap_or(from);
    let calendar = doc.input.calendar_by_id(&a.calendar).unwrap_or(&doc.input.calendar);
    let kind = match a.activity_type.as_str() {
        "start_milestone" => NewActivityKind::StartMilestone,
        "finish_milestone" => NewActivityKind::FinishMilestone,
        "wbs_summary" => NewActivityKind::WbsSummary,
        "resource_dependent" | "level_of_effort" => NewActivityKind::ResourceDependent,
        _ => NewActivityKind::Task,
    };
    let minutes = i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes());
    let actual = |d: &Option<String>| d.as_deref().map(str::trim).filter(|d| !d.is_empty()).map(str::to_owned);
    let (start, finish) = match (actual(&a.actual_start), actual(&a.actual_finish)) {
        (Some(start), Some(finish)) => (start, finish),
        (Some(start), None) => (start, new_activity_dates(calendar, from, minutes, NewActivityKind::Task).ok()?.1),
        _ => new_activity_dates(calendar, from, minutes, kind).ok()?,
    };
    Some(BTreeMap::from([
        ("early_start_date".to_owned(), start),
        ("early_end_date".to_owned(), finish),
        (MARK.to_owned(), "Y".to_owned()),
    ]))
}
