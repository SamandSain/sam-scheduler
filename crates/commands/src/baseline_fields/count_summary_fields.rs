//! DD-06 counts and their admitted activity populations.

use super::catalog::{Selection, field};
use super::{Cell, Field, Metric::*, Rule::Current as now, Subject, Subject::*, Unit, Values};

const USAGE_SUBJECTS: &[Subject] = &[Resource, Role, Obs];
const RESOURCE: &[Subject] = &[Resource];
const ACTIVITY_ROLLUPS: &[Subject] = &[Activity, Wbs, Project];
const EPS: &[Subject] = &[Eps];
const ACTIVITY: &[Subject] = &[Activity];
const DASHBOARD: &[Subject] = &[Dashboard];
const TOTAL_ROLLUPS: &[Subject] = &[Wbs, Project, Eps];
const MODULE: &[Subject] = &[Module];

pub(super) const DD06_FIELDS: [Field; 13] = [
    field!(
        "dd06.active_project_count",
        "Active Project Count field",
        USAGE_SUBJECTS,
        Count,
        Current,
        now(ActiveProjectCount),
        unverified_description
),
    field!(
        "dd06.active_projects",
        "Active Projects",
        RESOURCE,
        Count,
        Current,
        now(ActiveProjects),
        unverified_description
),
    field!(
        "dd06.actual_completed_activities",
        "Actual Completed Activities",
        ACTIVITY_ROLLUPS,
        Count,
        Current,
        now(ActualCompletedActivities),
        unverified_description
),
    field!(
        "dd06.actual_in_progress_activities",
        "Actual In-Progress Activities",
        ACTIVITY_ROLLUPS,
        Count,
        Current,
        now(ActualInProgressActivities),
        unverified_description
),
    field!(
        "dd06.actual_not_started_activities",
        "Actual Not-Started Activities (Activities)",
        ACTIVITY_ROLLUPS,
        Count,
        Current,
        now(ActualNotStartedActivities),
        unverified_description
),
    field!(
        "dd06.actual_not_started_activities_eps",
        "Actual Not-Started Activities (EPS)",
        EPS,
        Count,
        Current,
        now(ActualNotStartedActivities),
        unverified_description
),
    field!(
        "dd06.inactive_project_count",
        "Inactive Project Count field",
        USAGE_SUBJECTS,
        Count,
        Current,
        now(InactiveProjectCount),
        unverified_description
),
    field!(
        "dd06.remaining_late_finish",
        "Remaining Late Finish (Activities)",
        ACTIVITY,
        DateTime,
        Current,
        now(ActivityRemainingLateFinish),
        vendor_formula
),
    field!(
        "dd06.remaining_late_start",
        "Remaining Late Start (Activities)",
        ACTIVITY,
        DateTime,
        Current,
        now(ActivityRemainingLateStart),
        vendor_formula
),
    field!(
        "dd06.show_activities",
        "Show Activities",
        DASHBOARD,
        CalendarDays,
        Current,
        now(ShowActivities),
        unverified_description
),
    field!(
        "dd06.steps_completed",
        "Steps Completed",
        ACTIVITY,
        Count,
        Current,
        now(StepsCompleted),
        unverified_description
),
    field!(
        "dd06.total_activities",
        "Total Activities",
        TOTAL_ROLLUPS,
        Count,
        Current,
        now(TotalActivities),
        unverified_description
),
    field!(
        "dd06.user_count",
        "User Count",
        MODULE,
        Count,
        Current,
        now(UserCount),
        unverified_description
),
];

use sam_domain::schedule::Activity;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityCountScope {
    Project,
    VisibleActivities,
    Eps,
}

impl ActivityCountScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "Live project activities",
            Self::VisibleActivities => "Live visible activities",
            Self::Eps => "Saved projects in this EPS scope",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ActualProgress {
    Completed,
    InProgress,
    NotStarted,
}

/// Only includes admitted activities. The project key keeps repeated activity IDs
/// in different projects distinct. Stored publish/clear state belongs to summaries.
#[derive(Debug, Serialize)]
pub struct ActivityCountPopulation {
    pub scope: ActivityCountScope,
    projects: BTreeMap<String, BTreeMap<String, ActualProgress>>,
}

impl ActualProgress {
    fn of(activity: &Activity) -> Self {
        if activity.actual_finish.is_some() {
            Self::Completed
        } else if activity.actual_start.is_some() {
            Self::InProgress
        } else {
            Self::NotStarted
        }
    }
}

impl ActivityCountPopulation {
    pub(super) fn live<'a>(
        project: &str,
        scoped: bool,
        activities: impl IntoIterator<Item = &'a Activity>,
) -> Self {
        let scope = if scoped {
            ActivityCountScope::VisibleActivities
        } else {
            ActivityCountScope::Project
        };
        let members = activities
.into_iter()
.map(|activity| (activity.id.clone(), ActualProgress::of(activity)))
.collect();
        Self {
            scope,
            projects: BTreeMap::from([(project.into(), members)]),
        }
    }

    pub(super) fn eps<'a>(populations: impl IntoIterator<Item = &'a Self>) -> Self {
        Self {
            scope: ActivityCountScope::Eps,
            projects: populations
.into_iter()
.flat_map(|population| &population.projects)
.map(|(id, activities)| (id.clone(), activities.clone()))
.collect(),
        }
    }

    fn filter(field: &Field) -> Option<Option<ActualProgress>> {
        match field.rule {
            now(ActualCompletedActivities) => Some(Some(ActualProgress::Completed)),
            now(ActualInProgressActivities) => Some(Some(ActualProgress::InProgress)),
            now(ActualNotStartedActivities) => Some(Some(ActualProgress::NotStarted)),
            now(TotalActivities) => Some(None),
            _ => None,
        }
    }

    pub fn members<'a>(
        &'a self,
        field: &Field,
) -> Option<impl Iterator<Item = (&'a str, &'a str)>> {
        let filter = Self::filter(field)?;
        Some(self.projects.iter().flat_map(move |(project, activities)| {
            activities
.iter()
.filter(move |(_, progress)| filter.is_none_or(|status| **progress == status))
.map(|(activity, _)| (project.as_str(), activity.as_str()))
        }))
    }

    pub(super) fn add_counts(&self, values: &mut Values) {
        let (mut completed, mut in_progress, mut not_started) = (0, 0, 0);
        for progress in self
.projects
.values()
.flat_map(|activities| activities.values())
        {
            match progress {
                ActualProgress::Completed => completed += 1,
                ActualProgress::InProgress => in_progress += 1,
                ActualProgress::NotStarted => not_started += 1,
            }
        }
        values.put(ActualCompletedActivities, Some(Cell::Integer(completed)));
        values.put(ActualInProgressActivities, Some(Cell::Integer(in_progress)));
        values.put(ActualNotStartedActivities, Some(Cell::Integer(not_started)));
        values.put(
            TotalActivities,
            Some(Cell::Integer(completed + in_progress + not_started)),
);
    }
}
