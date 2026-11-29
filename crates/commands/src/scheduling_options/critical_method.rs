//! Define critical activities as: Total Float or Longest Path.
use super::{Admits, Entry, rows};
use sam_domain::schedule::ScheduleSettings;

pub(super) const ENTRY: Entry = Entry::new(
    "critical_method",
    Admits::Words(&["total_float", "longest_path"]),
    &[rows::SINGLE_PROJECT, rows::LONGEST_PATH],
)
.compat_refuses(refuses);

fn refuses(settings: &ScheduleSettings) -> bool {
    !["total_float", "longest_path"].contains(&settings.critical_method.as_str())
}
