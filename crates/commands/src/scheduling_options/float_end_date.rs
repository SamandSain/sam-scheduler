//! Calculate float based on end date of: each project or all projects (planned owner: FP-1).
use super::{Admits, Entry, rows};
use sam_domain::schedule::ScheduleSettings;

pub(super) const ENTRY: Entry = Entry::new("float_end_date", Admits::Words(&["each_project", "all_projects"]), &[rows::SINGLE_PROJECT]).compat_refuses(refuses);

fn refuses(settings: &ScheduleSettings) -> bool {
    !["each_project", "all_projects"].contains(&settings.float_end_date.as_str())
}
