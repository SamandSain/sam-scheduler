//! Whole-hour endpoint bounds. Calendar gaps make signed shifts non-invertible.
use crate::calendar::WorkCalendar;
use chrono::NaiveDateTime;

/// The calendar a relationship's lag is counted on: Schedule Options "Calendar for scheduling
/// Relationship Lag" (LAG-CALENDAR, B33, SCHEDULE-016). The 24 Hour calendar counts elapsed hours.
#[derive(Clone, Copy)]
pub(crate) enum LagOn<'a> {
    Calendar(&'a WorkCalendar),
    Elapsed,
}
impl LagOn<'_> {
    pub(crate) fn shift(self, time: NaiveDateTime, hours: i64) -> Result<NaiveDateTime, String> {
        match self {
            Self::Calendar(c) => c.shift(time, hours),
            Self::Elapsed => time
.checked_add_signed(chrono::TimeDelta::hours(hours))
.ok_or_else(|| "Lag exceeds the calculation horizon".to_string()),
        }
    }
}
/// The lag calendar of one link under the option: the predecessor's or successor's activity
/// calendar, the project's default calendar, or 24 hours a day.
pub(crate) fn lag_on<'a>(
    option: &str,
    predecessor: &'a WorkCalendar,
    successor: &'a WorkCalendar,
    project: &'a WorkCalendar,
) -> Result<LagOn<'a>, String> {
    Ok(match option {
        "predecessor" => LagOn::Calendar(predecessor),
        "successor" => LagOn::Calendar(successor),
        "project_default" => LagOn::Calendar(project),
        "twenty_four_hour" => LagOn::Elapsed,
        other => return Err(format!("Relationship lag calendar {other:?} is not covered")),
    })
}
