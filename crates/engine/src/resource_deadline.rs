//! Backward per-assignment windows; does not admit Resource Dependent CPM.
use crate::calendar::{HORIZON_DAYS, WorkCalendar, date};
use sam_domain::{
    resource_deadline::{
        ResourceDeadlineAnalysis, ResourceDeadlineAssignment, ResourceDeadlineWindow,
    },
    resource_preview::{ResourcePreview, ResourcePreviewRate},
    schedule::{ProjectSnapshot, ScheduleSettings},
    workspace::LocalResource,
};

pub(crate) fn backward_window(
    calendar: &WorkCalendar,
    cap: chrono::NaiveDateTime,
    hours: u32,
) -> Result<(chrono::NaiveDateTime, chrono::NaiveDateTime), String> {
    let finish = calendar.finish_at_or_before(cap)?;
    let start = calendar.subtract(cap, i64::from(hours))?;
    if calendar.add(start, i64::from(hours))? != finish {
        return Err("Backward window failed duration reconciliation".into());
    }
    Ok((start, finish))
}

/// Same semantic admission as the forward preview. Shared commands additionally
/// validate document structure, original-source boundaries and request hash.
pub fn preview_resource_deadline(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
    activity_id: &str,
    rates: &[ResourcePreviewRate],
    finish_by: &str,
) -> Result<(ResourcePreview, ResourceDeadlineAnalysis), String> {
    let context = |e: &str| format!("Activity {activity_id} finish-by scenario: {e}");
    let cap = date(finish_by).map_err(|e| context(&e))?;
    let data_date = date(&p.project.data_date)?;
    let horizon = chrono::TimeDelta::days(HORIZON_DAYS);
    if cap < data_date || cap > data_date + horizon {
        return Err(context(
            "Finish By must be between Data Date and Data Date + 3660 elapsed days, inclusive",
));
    }
    if let Some(row) = rates.iter().find(|row| !row.drives_activity) {
        return Err(format!(
            "Resource {}: non-driving assignments are not supported by finish-by windows",
            row.resource_id
));
    }
    let preview = crate::preview_resource_windows(p, s, directory, activity_id, rates)?;
    let mut windows = Vec::new();
    for early in &preview.assignment_windows {
        let context = |e: &str| {
            format!(
                "Activity {activity_id}, resource {}: {e}",
                early.resource_id
)
        };
        let calendar = WorkCalendar::new(
            p.calendar_by_id(&early.calendar_id)
.ok_or_else(|| context("Unknown resource calendar"))?,
)?;
        let finish = calendar.finish_at_or_before(cap).map_err(|e| context(&e))?;
        let format = |v: chrono::NaiveDateTime, label: &str| -> Result<String, String> {
            if v < data_date - horizon || v > data_date + horizon {
                return Err(context(&format!(
                    "{label} exceeds the +/-3660-day finish-by horizon from Data Date"
)));
            }
            let text = v.format("%Y-%m-%d %H:%M").to_string();
            date(&text).map_err(|e| context(&format!("{label}: {e}")))?;
            Ok(text)
        };
        let latest_finish = format(finish, "Latest finish")?;
        let window = |hours: u32,
                      early_finish: &str,
                      label: &str|
         -> Result<ResourceDeadlineWindow, String> {
            let (start, _) = backward_window(&calendar, cap, hours)
.map_err(|e| context(&format!("{label}: {e}")))?;
            let latest_start = format(start, &format!("{label} latest start"))?;
            // Each resource retains its own calendar; no common-slot intersection.
            // The equal duration forward check also protects this primitive's contract.
            if calendar
.add(start, i64::from(hours))
.map_err(|e| context(&e))?
                != finish
            {
                return Err(context(&format!(
                    "{label} backward window failed duration reconciliation"
)));
            }
            let early_start = date(&early.start)?;
            // The two endpoints may be on opposite sides of Data Date. Each
            // side is bounded, but their combined span can exceed one horizon.
            let margin = if start < data_date {
                -(calendar
.hours_between(start, data_date)
.map_err(|e| context(&e))?
                    + calendar
.hours_between(data_date, early_start)
.map_err(|e| context(&e))?)
            } else {
                calendar
.hours_between(early_start, start)
.map_err(|e| context(&e))?
            };
            Ok(ResourceDeadlineWindow {
                latest_start,
                latest_finish: latest_finish.clone(),
                start_margin_hours: margin,
                meets_finish_by: date(early_finish)? <= cap,
            })
        };
        windows.push(ResourceDeadlineAssignment {
            resource_id: early.resource_id.clone(),
            calendar_id: early.calendar_id.clone(),
            planned: window(early.planned_work_hours, &early.planned_finish, "Planned")?,
            remaining: window(
                early.remaining_work_hours,
                &early.remaining_finish,
                "Remaining",
)?,
        });
    }
    let analysis = ResourceDeadlineAnalysis {
        profile:"isolated-all-driving-finish-by-windows-v1".into(), finish_by:finish_by.into(),
        planned_meets_finish_by:windows.iter().all(|w|w.planned.meets_finish_by),
        remaining_meets_finish_by:windows.iter().all(|w|w.remaining.meets_finish_by),
        assignment_windows:windows,
        limits:vec![
            "Hypothetical finish-by scenario, not a saved constraint or Schedule calculation. No inputs, rates, history or cached results change.".into(),
            "Latest windows use each resource calendar separately. Negative start margins indicate work would have to start before its earliest window; they are not activity total or free float.".into(),
            "Backward endpoints may precede Data Date; all must stay within +/-3660 elapsed days of it and years 1900..2200. Forward-preview bounds still apply.".into(),
            "No relationships, lag, constraints, progress, non-driving resources, leveling, activity duration or criticality integration. No installed-release calculation parity.".into(),
        ],
    };
    Ok((preview, analysis))
}
