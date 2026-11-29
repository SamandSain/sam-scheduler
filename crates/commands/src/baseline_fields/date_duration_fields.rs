//! DD-04 dates, duration and float for the shared field report.
mod catalogue;
mod retained;

pub(super) use catalogue::DD04_FIELDS;
pub(super) use retained::Retained;

use super::{Cell, Metric::*, Row, Subject, Values, amounts, row, working_delta};
use chrono::{NaiveDate, NaiveDateTime};
use sam_domain::{
    activity_steps,
    baselines::BaselineSlot,
    project_issues, risk,
    schedule::{Activity, Calendar},
    workspace::{LocalResource, ProjectDocument},
};
use std::collections::BTreeMap;

pub(super) fn date_time(value: &str) -> Option<&str> {
    let date = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").ok()?;
    (date.format("%Y-%m-%d %H:%M").to_string() == value).then_some(value)
}

fn civil_date(value: &str) -> Option<Cell> {
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()?;
    (date.format("%Y-%m-%d").to_string() == value).then(|| Cell::Date(value.into()))
}

fn date_cell(value: Option<&str>) -> Option<Cell> {
    value
.and_then(date_time)
.map(|stamp| Cell::DateTime(stamp.into()))
}

pub(super) fn step_counts(doc: &ProjectDocument) -> BTreeMap<String, (i64, i64)> {
    if doc.original_source_xer.is_some() {
        return BTreeMap::new();
    }
    // An imported project's steps are the ones its file holds (resource_copy::view_document types the families).
    let shown = crate::resource_copy::view_document(doc);
    activity_steps::summarize_document(&shown)
.unwrap_or_default()
.into_iter()
.filter_map(|step| {
            Some((
                step.activity_id,
                (
                    i64::try_from(step.total - step.completed).ok()?,
                    i64::try_from(step.completed).ok()?,
),
))
        })
.collect()
}

pub(super) fn sole_shift_hour(
    resource: &LocalResource,
    shifts: &[sam_domain::shifts::Shift],
) -> Option<Cell> {
    let id = &resource.shift.as_ref()?.shift_id;
    let shift = shifts.iter().find(|shift| &shift.id == id)?;
    match shift.period_starts.as_slice() {
        [hour] => Some(Cell::Integer(i64::from(*hour))),
        _ => None,
    }
}

/// The ordinary task calendar measures actual work in this projection. Resource-dependent
/// work needs its own effective calendars, and an incomplete suspension interval is unknown.
fn actual_minutes(
    activity: &Activity,
    calendar: Option<&Calendar>,
    data_date: &str,
    retained: Option<&Retained>,
) -> Option<i64> {
    if activity.status == "not_started" {
        return Some(0);
    }
    if !matches!(
        activity.activity_type.as_str(),
        "task_dependent" | "start_milestone" | "finish_milestone"
) {
        return None;
    }
    let start = date_time(activity.actual_start.as_deref()?)?;
    let end = date_time(match activity.status.as_str() {
        "in_progress" => data_date,
        "completed" => activity.actual_finish.as_deref()?,
        _ => return None,
    })?;
    let calendar = calendar?;
    let span = |from, to| sam_engine::compat::actual_duration_minutes(calendar, from, to).ok();
    let whole = span(start, end)?;
    let source = retained.and_then(|source| source.activities.get(&activity.id));
    let suspend = source.and_then(|dates| dates.get("suspend_date"));
    let resume = activity
.resume_date
.as_deref()
.or_else(|| source.and_then(|dates| dates.get("resume_date")));
    match (suspend, resume) {
        (None, None) => Some(whole),
        (Some(suspend), Some(resume))
            if retained.is_some_and(|source| source.matches_inputs)
                && start <= suspend
                && suspend <= resume
                && (activity.status == "in_progress" || resume <= end) =>
        {
            let inactive = if suspend < end {
                span(suspend, resume.min(end))?
            } else {
                0
            };
            whole.checked_sub(inactive)
        }
        (Some(suspend), None)
            if activity.status == "in_progress"
                && retained.is_some_and(|source| source.matches_inputs)
                && start <= suspend =>
        {
            span(start, suspend.min(end))
        }
        _ => None,
    }
}

fn current_percent(values: &Values) -> Option<Cell> {
    let planned = values.integer(PlannedDuration)?;
    let remaining = values.integer(RemainingDuration)?;
    let completed = planned.saturating_sub(remaining).max(0);
    amounts::ratio(&completed.to_string(), &planned.to_string(), 100).map(Cell::Exact)
}

pub(super) fn percent_of_plan(
    pairs: impl IntoIterator<Item = (Option<i64>, Option<i64>)>,
) -> Option<Cell> {
    let (actual, baseline) = pairs
.into_iter()
.try_fold((0i64, 0i64), |(a, b), (actual, baseline)| {
            Some((a.checked_add(actual?)?, b.checked_add(baseline?)?))
        })?;
    amounts::ratio(&actual.to_string(), &baseline.to_string(), 100).map(Cell::Exact)
}

pub(super) fn add_activity(
    values: &mut Values,
    activity: &Activity,
    calendar: Option<&Calendar>,
    data_date: &str,
    retained: Option<&Retained>,
    remaining_and_late: Option<(&str, &str)>,
) {
    let actual = actual_minutes(activity, calendar, data_date, retained);
    values.put(MeasuredActualDuration, actual.map(Cell::Integer));
    values.put(
        TotalActivityDuration,
        actual
.zip(values.integer(RemainingDuration))
.and_then(|(actual, remaining)| actual.checked_add(remaining))
.map(Cell::Integer),
);
    values.put(CurrentDurationPercent, current_percent(values));
    let float = remaining_and_late.and_then(|(remaining, late)| {
        (activity.status != "completed" && activity.activity_type != "resource_dependent")
.then_some(())?;
        working_delta(calendar?, date_time(remaining)?, date_time(late)?)
    });
    values.put(RemainingFloat, float.map(Cell::Integer));
}

pub(super) fn add_activity_record(
    values: &mut Values,
    dates: Option<&retained::Dates>,
    steps: Option<(i64, i64)>,
) {
    if let Some(dates) = dates {
        values.put(AddedDate, date_cell(dates.get("create_date")));
        values.put(LastModifiedDate, date_cell(dates.get("update_date")));
    }
    if let Some((not_started, completed)) = steps {
        values.put(StepsNotStarted, Some(Cell::Integer(not_started)));
        values.put(StepsCompleted, Some(Cell::Integer(completed)));
    }
}

pub(super) fn add_project(
    values: &mut Values,
    doc: &ProjectDocument,
    retained: Option<&Retained>,
    minimum_preserved_float: Option<u32>,
) {
    values.put(
        ProjectPlannedStart,
        date_cell(Some(&doc.input.project.planned_start)),
);
    values.put(
        ForecastStartDate,
        date_cell(
            doc.project_record
.as_ref()
.and_then(|r| r.forecast_start.as_deref()),
),
);
    values.put(
        MinimumPreservedFloat,
        minimum_preserved_float.map(|hours| Cell::Integer(i64::from(hours) * 60)),
);
    if let Some(source) = retained {
        values.put(AddedDate, date_cell(source.project.get("add_date")));
        values.put(
            LastApplyActualsDate,
            date_cell(
                source
.matches_inputs
.then(|| source.project.get("apply_actuals_date"))
.flatten(),
),
);
        if let Some(root) = doc.input.wbs.iter().find(|node| node.parent.is_none()) {
            add_anticipated(values, source, &root.id);
        }
    }
}

pub(super) fn add_anticipated(values: &mut Values, source: &Retained, wbs: &str) {
    if let Some(dates) = source.wbs.get(wbs) {
        values.put(AnticipatedStart, date_cell(dates.get("anticip_start_date")));
        values.put(AnticipatedFinish, date_cell(dates.get("anticip_end_date")));
    }
}

pub(super) fn assignment_finish<'a>(
    activity: &'a Activity,
    planned: Option<&'a str>,
    remaining: Option<&'a str>,
) -> Option<&'a str> {
    match activity.status.as_str() {
        "not_started" => planned,
        "in_progress" => remaining,
        "completed" => activity.actual_finish.as_deref(),
        _ => None,
    }
}

pub(super) fn add_source_assignments(
    rows: &mut Vec<Row>,
    source: &Retained,
    activities: &BTreeMap<&str, &Activity>,
    slot: BaselineSlot,
    recalculated: bool,
    current_activity_finish: impl Fn(&str) -> Option<Cell>,
) {
    let use_source_schedule = source.matches_inputs && !recalculated;
    for assignment in &source.assignments {
        let Some(&activity) = activities.get(assignment.activity.as_str()) else {
            continue;
        };
        let mut values = Values::default();
        if let Some(dates) = source.activities.get(activity.id.as_str())
            && use_source_schedule
        {
            let finish = assignment_finish(
                activity,
                dates.get("target_end_date"),
                dates.get("reend_date"),
);
            values.put(AssignmentActivityFinish, date_cell(finish));
            values.put(
                AssignmentRemainingLateStart,
                date_cell(assignment.dates.get("rem_late_start_date")),
);
            if activity.status != "completed" {
                values.put(
                    AssignmentRemainingLateFinish,
                    date_cell(assignment.dates.get("rem_late_end_date")),
);
            }
        }
        if !use_source_schedule {
            values.put(
                AssignmentActivityFinish,
                current_activity_finish(&activity.id),
);
        }
        let mut row = row(
            Subject::Assignment,
            &assignment.id,
            Some(&activity.id),
            None,
            Some(values),
);
        row.assignment_kind = Some("retained_source");
        row.retained_date_inputs = assignment.dates.cells();
        row.resolve_fields(slot, None, false);
        row.mark_dates(
            if use_source_schedule {
                "retained_source"
            } else {
                "activity_plan_progress_or_schedule"
            },
            &[AssignmentActivityFinish],
);
        row.mark_dates(
            "retained_source",
            &[AssignmentRemainingLateStart, AssignmentRemainingLateFinish],
);
        rows.push(row);
    }
}

pub(super) fn add_issue_and_risk_rows<'a>(
    rows: &mut Vec<Row>,
    doc: &'a ProjectDocument,
    slot: BaselineSlot,
    project_dates: (Option<&'a str>, Option<&'a str>),
    dates: impl Fn(&str) -> (Option<&'a str>, Option<&'a str>),
    provenance: &'static str,
) {
    let issues = super::risk_issue_fields::IssueFields::new(doc);
    for issue in project_issues::edit_document(doc).unwrap_or_default() {
        let mut values = Values::default();
        let origin = issues.add(&mut values, &issue, &doc.input.project.id);
        values.put(
            IssueIdentifiedDate,
            issue.date_identified.as_deref().and_then(civil_date),
);
        let mut row = row(Subject::Issue, &issue.id, None, None, Some(values));
        row.issue_origin = origin;
        row.resolve_fields(slot, None, false);
        row.mark_dates("stored_record", &[IssueIdentifiedDate]);
        rows.push(row);
    }
    let matrix = risk::matrix_of(doc).ok();
    for risk in risk::risks_of(doc).unwrap_or_default() {
        let mut values = Values::default();
        super::risk_issue_fields::add_risk(&mut values, &risk, matrix.as_ref());
        values.put(
            RiskIdentifiedDate,
            risk.date_identified.as_deref().and_then(civil_date),
);
        let (start, finish) = exposure_dates(&risk.activity_ids, project_dates, &dates);
        values.put(ExposureStart, date_cell(start));
        values.put(ExposureFinish, date_cell(finish));
        let mut row = row(Subject::Risk, &risk.id, None, None, Some(values));
        row.resolve_fields(slot, None, false);
        row.mark_dates("stored_record", &[RiskIdentifiedDate]);
        row.mark_dates(provenance, &[ExposureStart, ExposureFinish]);
        rows.push(row);
    }
}

fn exposure_dates<'a>(
    activities: &[String],
    project: (Option<&'a str>, Option<&'a str>),
    dates: impl Fn(&str) -> (Option<&'a str>, Option<&'a str>),
) -> (Option<&'a str>, Option<&'a str>) {
    let mut dates = activities.iter().map(|id| dates(id));
    let Some(first) = dates.next() else {
        return project;
    };
    dates.fold(first, |(start, finish), (next_start, next_finish)| {
        (
            start.zip(next_start).map(|(a, b)| a.min(b)),
            finish.zip(next_finish).map(|(a, b)| a.max(b)),
)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dd04_working_minutes_use_the_activity_calendar_and_suspension_bounds() {
        let doc = crate::new_document("DD04", "Date fields", "2025-01-06 08:00").unwrap();
        let mut activity: Activity = serde_json::from_value(serde_json::json!({
            "id": "A", "wbs": "ROOT", "type": "task_dependent",
            "calendar": "SHORT", "duration_hours": 16, "remaining_duration_hours": 6,
            "status": "in_progress", "duration_type": "fixed_duration_and_units",
            "percent_complete_type": "duration", "actual_start": "2025-01-06 08:00",
            "actual_finish": null, "constraints": [], "resources": [],
            "expected_finish": null, "resume_date": null
        }))
.unwrap();
        let standard = doc.input.calendar;
        let mut short = standard.clone();
        short.id = "SHORT".into();
        short.work_intervals = vec![["08:00".into(), "12:00".into()]];
        let data_date = "2025-01-08 08:00";
        assert_eq!(
            actual_minutes(&activity, Some(&standard), data_date, None),
            Some(960)
);
        assert_eq!(
            actual_minutes(&activity, Some(&short), data_date, None),
            Some(480)
);
        let mut values = Values::default();
        values.put(PlannedDuration, Some(Cell::Integer(960)));
        values.put(RemainingDuration, Some(Cell::Integer(360)));
        add_activity(
            &mut values,
            &activity,
            Some(&short),
            data_date,
            None,
            Some(("2025-01-09 12:00", "2025-01-09 08:00")),
);
        assert_eq!(values.integer(TotalActivityDuration), Some(840));
        // Exact field values are reduced fractions, as amounts::ratio writes every percent and index
        // (earned_value.rs expects "3/2"); 125/2 is 62.5.
        assert_eq!(values.exact(CurrentDurationPercent), Some("125/2"));
        assert_eq!(values.integer(RemainingFloat), Some(-240));

        activity.resume_date = Some("2025-01-09 08:00".into());
        assert_eq!(
            actual_minutes(&activity, Some(&short), data_date, None),
            None
);
        let mut suspended = Values::default();
        suspended.put(PlannedDuration, Some(Cell::Integer(0)));
        suspended.put(RemainingDuration, Some(Cell::Integer(0)));
        add_activity(
            &mut suspended,
            &activity,
            Some(&short),
            data_date,
            None,
            None,
);
        assert!(suspended.get(TotalActivityDuration).is_none());
        assert!(suspended.get(CurrentDurationPercent).is_none());
    }

    #[test]
    fn dd04_baseline_ratio_preserves_missing_and_can_exceed_one_hundred() {
        assert!(
            matches!(percent_of_plan([(Some(120), Some(60))]), Some(Cell::Exact(v)) if v == "200")
);
        assert!(percent_of_plan([(Some(120), Some(0))]).is_none());
        assert!(percent_of_plan([(Some(120), Some(60)), (None, Some(60))]).is_none());
    }
}
