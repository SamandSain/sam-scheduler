//! Compute Total Float as: Start Float, Finish Float or the smaller of the two.
use super::{Admits, Entry, rows};
use sam_domain::schedule::ScheduleSettings;

pub(super) const ENTRY: Entry = Entry::new(
    "total_float_method",
    Admits::Words(&["finish_float", "start_float", "smallest_of_start_and_finish"]),
    &[rows::SINGLE_PROJECT, rows::CRITICALITY],
)
.compat_refuses(refuses);

fn refuses(settings: &ScheduleSettings) -> bool {
    !["finish_float", "start_float", "smallest_of_start_and_finish"].contains(&settings.total_float_method.as_str())
}
