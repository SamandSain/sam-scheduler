//! Tracking layouts (CONTROLS-007). A Tracking layout is a saved layout whose `tracking`
//! settings are not empty: it reads the project's stored summary (CONTROLS-011) and shows its
//! project, WBS or resource totals as a table. SAM's own specification: The 22.12 release help
//! (page 49098) mentions Tracking layouts only where they are published to a project web site, so
//! the field list, the percent calculation and the period columns below are SAM's choices.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Which stored-summary rows the Tracking table lists.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TrackingSubject {
    Project,
    Wbs,
    Resources,
}
impl TrackingSubject {
    pub const ALL: [TrackingSubject; 3] = [Self::Project, Self::Wbs, Self::Resources];
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Wbs => "WBS",
            Self::Resources => "Resources",
        }
    }
}

/// A column of a Project or WBS Tracking table, read from the stored summary row.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum TrackingField {
    ActivityCount,
    NotStarted,
    InProgress,
    Completed,
    /// Completed activities as a share of all activities (SAM's own count-based figure, not a percent complete type).
    PercentComplete,
    Start,
    Finish,
    ActualStart,
    ActualFinish,
    LowestTotalFloat,
    PlannedDuration,
    RemainingDuration,
    LaborHours,
    NonlaborHours,
}
impl TrackingField {
    pub const ALL: [TrackingField; 14] = [
        Self::ActivityCount, Self::NotStarted, Self::InProgress, Self::Completed, Self::PercentComplete,
        Self::Start, Self::Finish, Self::ActualStart, Self::ActualFinish, Self::LowestTotalFloat,
        Self::PlannedDuration, Self::RemainingDuration, Self::LaborHours, Self::NonlaborHours,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::ActivityCount => "Activities",
            Self::NotStarted => "Not Started",
            Self::InProgress => "In Progress",
            Self::Completed => "Completed",
            Self::PercentComplete => "% Activities Complete",
            Self::Start => "Start",
            Self::Finish => "Finish",
            Self::ActualStart => "Actual Start",
            Self::ActualFinish => "Actual Finish",
            Self::LowestTotalFloat => "Lowest Total Float (h)",
            Self::PlannedDuration => "Planned Duration (h)",
            Self::RemainingDuration => "Remaining Duration (h)",
            Self::LaborHours => "Labor Hours (planned)",
            Self::NonlaborHours => "Nonlabor Hours (planned)",
        }
    }
}
/// The columns shown when the layout names none.
pub const DEFAULT_TRACKING_FIELDS: [TrackingField; 7] = [
    TrackingField::ActivityCount,
    TrackingField::Completed,
    TrackingField::PercentComplete,
    TrackingField::Start,
    TrackingField::Finish,
    TrackingField::LowestTotalFloat,
    TrackingField::RemainingDuration,
];
pub const MAX_TRACKING_FIELDS: usize = 14;
pub const MAX_WBS_DEPTH: u8 = 20;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TrackingSort {
    pub field: TrackingField,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TrackingSettings {
    /// None means this is not a Tracking layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<TrackingSubject>,
    /// Project and WBS columns, left to right; empty shows `DEFAULT_TRACKING_FIELDS`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<TrackingField>,
    /// WBS tables only: the deepest WBS level listed (the root is level 1); none lists every level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_depth: Option<u8>,
    /// Leave out WBS rows whose activities are all completed (and Resources rows with no assignments).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_finished: bool,
    /// Add one planned and one remaining hours column per period when the stored summary has periods.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub period_columns: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<TrackingSort>,
}
impl TrackingSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn is_tracking(&self) -> bool {
        self.subject.is_some()
    }
    pub fn shown_fields(&self) -> Vec<TrackingField> {
        if self.fields.is_empty() { DEFAULT_TRACKING_FIELDS.to_vec() } else { self.fields.clone() }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.is_default() {
            return Ok(());
        }
        let Some(subject) = self.subject else {
            return Err("Tracking settings need a subject (project, wbs or resources).".into());
        };
        if self.fields.len() > MAX_TRACKING_FIELDS {
            return Err(format!("A Tracking layout shows at most {MAX_TRACKING_FIELDS} columns."));
        }
        if self.fields.iter().collect::<BTreeSet<_>>().len() != self.fields.len() {
            return Err("Tracking columns must be listed once each.".into());
        }
        if let Some(depth) = self.wbs_depth {
            if subject != TrackingSubject::Wbs {
                return Err("A WBS depth applies only to a WBS Tracking layout.".into());
            }
            if !(1..=MAX_WBS_DEPTH).contains(&depth) {
                return Err(format!("The WBS depth is 1 to {MAX_WBS_DEPTH} levels."));
            }
        }
        if subject == TrackingSubject::Resources && (!self.fields.is_empty() || self.sort.is_some()) {
            return Err("A Resources Tracking layout has fixed columns and no column choice or sort.".into());
        }
        if let Some(sort) = self.sort {
            if !self.shown_fields().contains(&sort.field) {
                return Err(format!("{} is a sort key but not a column of this Tracking layout.", sort.field.label()));
            }
        }
        if self.period_columns && subject == TrackingSubject::Resources {
            // Resource rows carry their own spreads; allowed.
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_is_not_tracking_and_valid() {
        let s = TrackingSettings::default();
        assert!(s.is_default() && !s.is_tracking() && s.validate().is_ok());
    }
    #[test]
    fn rules_refuse_plainly() {
        let mut s = TrackingSettings { hide_finished: true, ..Default::default() };
        assert!(s.validate().unwrap_err().contains("subject"));
        s = TrackingSettings { subject: Some(TrackingSubject::Project), wbs_depth: Some(2), ..Default::default() };
        assert!(s.validate().unwrap_err().contains("WBS"));
        s = TrackingSettings { subject: Some(TrackingSubject::Wbs), wbs_depth: Some(0), ..Default::default() };
        assert!(s.validate().is_err());
        s = TrackingSettings { subject: Some(TrackingSubject::Wbs), fields: vec![TrackingField::Start, TrackingField::Start], ..Default::default() };
        assert!(s.validate().unwrap_err().contains("once"));
        s = TrackingSettings { subject: Some(TrackingSubject::Wbs), sort: Some(TrackingSort { field: TrackingField::LaborHours, descending: false }), ..Default::default() };
        assert!(s.validate().unwrap_err().contains("sort key"));
        s = TrackingSettings { subject: Some(TrackingSubject::Resources), fields: vec![TrackingField::Start], ..Default::default() };
        assert!(s.validate().is_err());
    }
}
