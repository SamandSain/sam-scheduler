//! When scheduling progressed activities use: Retained Logic, Progress Override, Actual Dates.
//!
//! Progress Override is qualified on a project made in Sam that is progressed through the reviewed
//! route (C3c): FS, SS, FF and SF links and lags between not started, started and finished
//! activities, as Sam's bounded rule applied by the existing engine. Actual Dates (SCHEDULE-010,
//! PROG-MODES) is admitted the same way: Sam's own rule for a project made in Sam, calculated by
//! the existing engine's Actual Dates branch; it claims no
//! parity.
use super::{Admits, Entry, rows};
use sam_domain::schedule::ScheduleSettings;

const PROGRESS_OVERRIDE: &str = "SCHEDULE-009-PROGRESS-OVERRIDE-CONVERTED";
const ACTUAL_DATES: &str = "SCHEDULE-010-ACTUAL-DATES-CONVERTED";

pub(super) const ENTRY: Entry = Entry::new(
    "progress_mode",
    Admits::Words(&["retained_logic", "progress_override", "actual_dates"]),
    &[rows::SINGLE_PROJECT, rows::LONGEST_PATH, PROGRESS_OVERRIDE, ACTUAL_DATES],
)
.compat_refuses(refuses);

fn refuses(settings: &ScheduleSettings) -> bool {
    !["retained_logic", "progress_override", "actual_dates"].contains(&settings.progress_mode.as_str())
}
