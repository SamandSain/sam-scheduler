//! Calculate start-to-start lag from: Early Start or Actual Start.
//!
//! Qualified on a project made in Sam that is progressed through the reviewed route: started
//! predecessors of Start-to-Start and Start-to-Finish links (C3b).
use super::{Admits, Entry, rows};
use sam_domain::schedule::ScheduleSettings;

const SS_LAG_ORIGIN: &str = "SCHEDULE-011-SS-LAG-ORIGIN";

pub(super) const ENTRY: Entry = Entry::new(
    "start_to_start_lag_from",
    Admits::Words(&["early_start", "actual_start"]),
    &[rows::SINGLE_PROJECT, SS_LAG_ORIGIN],
)
.compat_refuses(refuses);

fn refuses(settings: &ScheduleSettings) -> bool {
    !["actual_start", "early_start"].contains(&settings.start_to_start_lag_from.as_str())
}
