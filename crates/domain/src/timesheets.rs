//! Timesheet approval records: timesheets with their status, hours, notes and an
//! append-only history, and approval delegates, for an enterprise (a local workspace or SAM's shared
//! server). After the standard Tools > Approvals > Timesheets (EPPM only): a resource
//! submits a timesheet for a period; its resource manager and the project managers of the projects
//! it books to approve or reject it, at zero, one or two approval levels; any of them may add notes;
//! a manager may assign a delegate (per project for a project manager, overall for a resource
//! manager) and activate the delegation later.
//!
//! 25.12 connected to EPPM 25.12 with Team Member data: which
//! status each approval at each level produces, whether a rejection by one manager resets the other's
//! approval, who may add notes, and how delegates act for project and resource managers.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    NotStarted,
    Active,
    Submitted,
    Resubmitted,
    ResourceManagerApproved,
    ProjectManagerApproved,
    Approved,
    Rejected,
    Reopened,
}

impl Status {
    /// The Web Services reference's name of the status.
    pub fn label(self) -> &'static str {
        match self {
            Self::NotStarted => "Not Started",
            Self::Active => "Active",
            Self::Submitted => "Submitted",
            Self::Resubmitted => "Resubmitted",
            Self::ResourceManagerApproved => "Resource Manager Approved",
            Self::ProjectManagerApproved => "Project Manager Approved",
            Self::Approved => "Approved",
            Self::Rejected => "Rejected",
            Self::Reopened => "Reopened",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [
            Self::NotStarted,
            Self::Active,
            Self::Submitted,
            Self::Resubmitted,
            Self::ResourceManagerApproved,
            Self::ProjectManagerApproved,
            Self::Approved,
            Self::Rejected,
            Self::Reopened,
        ]
.into_iter()
.find(|status| status.label().eq_ignore_ascii_case(label.trim()))
    }

    /// Waiting for a manager's decision.
    pub fn awaiting(self) -> bool {
        matches!(self, Self::Submitted | Self::Resubmitted | Self::ResourceManagerApproved | Self::ProjectManagerApproved)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovingAs {
    ResourceManager,
    ProjectManager,
}

/// How many manager approvals a timesheet needs (the standard behaviour: none, one or two levels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Levels {
    None,
    One,
    Two,
}

/// Hours booked on one day: to an activity of a project, or to an overhead code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub date: String,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub activity: Option<String>,
    #[serde(default)]
    pub overhead: Option<String>,
    /// Exact minutes, so totals add without rounding.
    pub regular_minutes: i64,
    #[serde(default)]
    pub overtime_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub at: String,
    pub by: String,
    pub text: String,
}

/// One entry of the immutable history: who did what, when, from and to which status, and for whom
/// a delegate acted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub at: String,
    pub by: String,
    pub action: String,
    pub from: Status,
    pub to: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acting_for: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Where an imported timesheet came from (provider and its key), kept as read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub provider: String,
    pub key: String,
    #[serde(default)]
    pub status_code: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timesheet {
    /// Stable ID: `<period start>/<resource>`.
    pub id: String,
    pub period_start: String,
    pub period_end: String,
    pub resource: String,
    /// The resource's own login, when it has one.
    #[serde(default)]
    pub resource_login: Option<String>,
    /// The resource's timesheet approval manager (login).
    #[serde(default)]
    pub resource_manager: Option<String>,
    /// Project code to the login of its timesheet project manager.
    #[serde(default)]
    pub project_managers: BTreeMap<String, String>,
    pub levels: Levels,
    pub status: Status,
    #[serde(default)]
    pub submitted_at: Option<String>,
    #[serde(default)]
    pub lines: Vec<Line>,
    /// Who approved at each level in the current submission.
    #[serde(default)]
    pub approvals: BTreeMap<ApprovingAs, String>,
    #[serde(default)]
    pub notes: Vec<Note>,
    #[serde(default)]
    pub history: Vec<Event>,
    #[serde(default)]
    pub source: Option<Source>,
}

impl Timesheet {
    pub fn total_minutes(&self) -> i64 {
        self.lines.iter().map(|line| line.regular_minutes + line.overtime_minutes).sum()
    }

    pub fn projects(&self) -> impl Iterator<Item = &str> {
        let mut projects: Vec<&str> = self.lines.iter().filter_map(|line| line.project.as_deref()).collect();
        projects.sort_unstable();
        projects.dedup();
        projects.into_iter()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DelegateScope {
    ProjectManager { project: String },
    ResourceManager,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delegate {
    pub id: String,
    pub scope: DelegateScope,
    pub approver: String,
    pub delegate: String,
    pub active: bool,
}

/// All timesheets and delegates of an enterprise, saved as one revisioned record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub revision: i64,
    #[serde(default)]
    pub timesheets: Vec<Timesheet>,
    #[serde(default)]
    pub delegates: Vec<Delegate>,
    /// Idempotency keys already applied, with the revision they produced (the last 1,000).
    #[serde(default)]
    pub applied: BTreeMap<String, i64>,
}

/// The status after an approval as `role`, given the levels and the approvals already given.
/// Unverified: The standard exact sequence (see the module note).
pub fn approved_status(levels: Levels, role: ApprovingAs, approvals: &BTreeMap<ApprovingAs, String>) -> Option<Status> {
    match levels {
        Levels::None => None,
        Levels::One => Some(Status::Approved),
        Levels::Two => {
            let other = match role {
                ApprovingAs::ResourceManager => ApprovingAs::ProjectManager,
                ApprovingAs::ProjectManager => ApprovingAs::ResourceManager,
            };
            Some(if approvals.contains_key(&other) {
                Status::Approved
            } else if role == ApprovingAs::ResourceManager {
                Status::ResourceManagerApproved
            } else {
                Status::ProjectManagerApproved
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_round_trip_and_awaiting_states() {
        for status in [Status::Submitted, Status::Approved, Status::ResourceManagerApproved, Status::Rejected] {
            assert_eq!(Status::from_label(status.label()), Some(status));
        }
        assert!(Status::Resubmitted.awaiting());
        assert!(!Status::Approved.awaiting());
    }

    #[test]
    fn two_levels_need_both_managers() {
        let mut approvals = BTreeMap::new();
        assert_eq!(approved_status(Levels::Two, ApprovingAs::ResourceManager, &approvals), Some(Status::ResourceManagerApproved));
        approvals.insert(ApprovingAs::ResourceManager, "rm".to_owned());
        assert_eq!(approved_status(Levels::Two, ApprovingAs::ProjectManager, &approvals), Some(Status::Approved));
        assert_eq!(approved_status(Levels::One, ApprovingAs::ProjectManager, &BTreeMap::new()), Some(Status::Approved));
        assert_eq!(approved_status(Levels::None, ApprovingAs::ProjectManager, &BTreeMap::new()), None);
    }
}
