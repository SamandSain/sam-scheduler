//! Calendar for scheduling Relationship Lag (LAG-CALENDAR, B33, SCHEDULE-016): Predecessor activity
//! calendar, Successor activity calendar, Project default calendar or 24 Hour calendar. The rules
//! calculate all four (engine compat/setup.rs) and Sam's own rules too (engine relationships.rs `LagOn`), so
//! a converted project and a native one may save any of them.
use super::{Admits, Entry, rows};
use sam_domain::schedule::ScheduleSettings;

pub(super) const ENTRY: Entry = Entry::new(
    "lag_calendar",
    Admits::Words(&["predecessor", "successor", "project_default", "twenty_four_hour"]),
    &[rows::SINGLE_PROJECT],
)
.compat_refuses(refuses);

fn refuses(settings: &ScheduleSettings) -> bool {
    !["predecessor", "successor", "project_default", "twenty_four_hour"].contains(&settings.lag_calendar.as_str())
}
