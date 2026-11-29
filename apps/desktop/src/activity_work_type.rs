//! The activity and duration type pairs SAM calculates (the General tab and the table cells choose them; the
use sam_domain::schedule::Activity;

pub const SCHEDULE: &str = sam_commands::RESOURCE_SCHEDULE_SCOPE;
pub const SCHEDULE_SUMMARY: &str = sam_commands::RESOURCE_SCHEDULE_SCOPE;
pub const EDIT_UNAVAILABLE: &str = "Resource Dependent local activities allow name and WBS editing. ID and duration editing remain unavailable.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkType {
    TaskUnits,
    TaskFixedUnits,
    TaskRate,
    Resource,
}

impl WorkType {
    pub fn for_activity(activity: &Activity) -> Self {
        match (activity.activity_type.as_str(), activity.duration_type.as_str()) {
            ("resource_dependent", _) => Self::Resource,
            ("task_dependent", "fixed_duration") => Self::TaskRate,
            ("task_dependent", "fixed_units") => Self::TaskFixedUnits,
            _ => Self::TaskUnits,
        }
    }

    pub fn pair(self) -> (&'static str, &'static str) {
        match self {
            Self::TaskUnits => ("task_dependent", "fixed_duration_and_units"),
            Self::TaskFixedUnits => ("task_dependent", "fixed_units"),
            Self::TaskRate => ("task_dependent", "fixed_duration"),
            Self::Resource => ("resource_dependent", "fixed_units_per_time"),
        }
    }
}
