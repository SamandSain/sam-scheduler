//! A separate scenario; these dates are never a persisted CPM calculation.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The scope of a leveling proposal for a project imported from the standard behaviour: The standard Level Resources rules.
pub const COMPAT_SCOPE: &str = "Level Resources on an imported source project: activities in Activity Leveling Priority and Activity ID order, each delayed past the intervals where a leveled resource would exceed its Max Units/Time; with Preserve scheduled early and late dates the leveled dates are the remaining dates, otherwise the early dates, with late dates from a backward leveling pass. The retained source file is unchanged.";
pub const SCOPE: &str = "Read-only Task Dependent leveling proposal. Unstarted whole-hour work, zero-lag FS and explicit flat capacity for leveled resources. Lower numeric priority and then Activity ID order the ready tasks. Whole-task placement uses remaining demand. Ordinary Schedule dates and float remain CPM.";

/// Saved Level settings are separate from ordinary Schedule options and results.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SavedLevelingOptions {
    pub within_total_float: bool,
    pub overallocation_percent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_group: Option<LevelingOptionsSource>,
    /// Working hours of Total Float every delayed activity keeps (Level's minimum float). Omitted
    /// or zero reserves none; a nonzero value needs `within_total_float`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_preserved_float_hours: Option<u32>,
    /// Level Resources "Preserve scheduled early and late dates" (SCHEDOPTIONS.level_keep_sched_date_flag;
    /// B06 follow-up). None or true is the standard default (the ordinary late dates and float are kept); false resets each
    /// activity's late dates to its leveled dates and its float to 0, as the standard behaviour does with it off (RLF3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserve_scheduled_dates: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LevelingOptionsSource {
    pub options_from: String,
    pub member_ids: Vec<String>,
}

impl SavedLevelingOptions {
    pub fn validate(&self, project_id: &str) -> Result<(), String> {
        let (percent, _) = crate::costs::decimal(&self.overallocation_percent)
.map_err(|_| "Saved Level overallocation must be a nonnegative decimal percentage.")?;
        if percent > 0 && !self.within_total_float {
            return Err("Saved Level overallocation requires leveling within total float.".into());
        }
        if let Some(hours) = self.minimum_preserved_float_hours {
            if hours > MAX_MINIMUM_PRESERVED_FLOAT_HOURS {
                return Err(format!("Saved Level minimum float must be at most {MAX_MINIMUM_PRESERVED_FLOAT_HOURS} working hours."));
            }
            if hours > 0 && !self.within_total_float {
                return Err("Saved Level minimum float requires leveling within total float; choose Level settings that are within total float.".into());
            }
        }
        if let Some(group) = &self.open_group {
            if group.member_ids.len() < 2
                || group.member_ids.iter().any(|id| id.trim().is_empty())
                || group.member_ids.windows(2).any(|ids| ids[0] >= ids[1])
                || !group.member_ids.iter().any(|id| id == project_id)
                || !group.member_ids.contains(&group.options_from)
            {
                return Err("Saved Level settings require distinct ordered group IDs and a source in the group.".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LevelingRequest {
    pub kind: LevelingKind,
    pub document_sha256: String,
    pub priorities: Vec<ActivityPriority>,
    /// Omitted for all assigned resources. An explicit selection must be nonempty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_resource_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity_calendar: Option<LevelingCapacityCalendar>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub within_total_float: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overallocation_percent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_projects: Option<ClosedProjectScope>,
    /// Working hours of Total Float every delayed activity must keep (on its own calendar). Only valid
    /// with `within_total_float`; omitted or zero means no float is reserved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_preserved_float_hours: Option<u32>,
    /// Level Resources "Preserve scheduled early and late dates" (SCHEDOPTIONS.level_keep_sched_date_flag;
    /// B06 follow-up). None or true is the standard default (the ordinary late dates and float are kept); false resets each
    /// activity's late dates to its leveled dates and its float to 0, as the standard behaviour does with it off (RLF3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserve_scheduled_dates: Option<bool>,
    /// Level Resources "Recalculate assignment costs after leveling": the proposal also prices every
    /// assignment at its activity's leveled dates (`LevelingReport::leveled_costs`). Off, the standard default, prices nothing
    /// and the request bytes are as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recalculate_assignment_costs: bool,
}

/// Largest accepted `minimum_preserved_float_hours`.
pub const MAX_MINIMUM_PRESERVED_FLOAT_HOURS: u32 = 100_000;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ClosedProjectScope {
    pub priority_cutoff: u8,
    pub projects: Vec<ClosedProjectSource>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ClosedProjectSource {
    pub project_id: String,
    pub revision: i64,
    /// The retained file's SHA-256; for a project made in SAM, its saved state's.
    pub xer_sha256: String,
    /// Explicit source Resource ID to target Resource ID mapping (a retained file's RSRC rsrc_id, or a SAM-made
    /// project's own Resource ID).
    pub resource_ids: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ClosedProjectDemand {
    pub project_id: String,
    pub priority: u8,
    pub calendars: Vec<crate::schedule::Calendar>,
    pub reservations: Vec<ClosedProjectReservation>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ClosedProjectReservation {
    pub source_assignment_id: String,
    pub resource_id: String,
    pub calendar_id: String,
    pub start: String,
    pub finish: String,
    pub units_per_hour: String,
    pub remaining_units: String,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum LevelingKind {
    #[serde(rename = "sam_serial_leveling_v1")]
    Serial,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LevelingCapacityCalendar {
    Resource,
    Activity,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActivityPriority {
    pub activity_id: String,
    pub priority: i32,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LevelingActivity {
    pub activity_id: String,
    pub priority: i32,
    pub placement_order: usize,
    pub baseline_start: String,
    pub baseline_finish: String,
    pub proposed_start: String,
    pub proposed_finish: String,
    pub delay_elapsed_hours: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay: Option<LevelingDelay>,
    pub remaining_rates: Vec<LevelingRate>,
    /// Resources whose remaining units follow a saved curve or manual plan on this activity: the
    /// `remaining_rates` value is then the plan's average and Level used the per-hour values (CURVES-LEVEL).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve_spread_resource_ids: Vec<String>,
    /// Ordinary CPM late dates, carried unchanged, except with Preserve scheduled early and late dates off, when
    /// they are the leveled dates (B06 follow-up, RLF3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub late_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub late_finish: Option<String>,
    /// Ordinary CPM Total Float in working hours of the activity calendar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_float_hours: Option<i64>,
    /// SAM-only: the same Total Float rule measured from the proposed dates to the ordinary late
    /// dates, in working hours of the activity calendar. Negative when the proposal passes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leveled_total_float_hours: Option<i64>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LevelingDelay {
    pub predecessor_elapsed_hours: i64,
    pub resource_elapsed_hours: i64,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LevelingRate {
    pub resource_id: String,
    pub units_per_hour: String,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LevelingMaterial {
    pub activity_id: String,
    pub resource_id: String,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LevelingReport {
    pub kind: String,
    pub document_sha256: String,
    pub request_sha256: String,
    pub engine_source_sha256: String,
    pub project_id: String,
    pub data_date: String,
    pub scope: String,
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_resource_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity_calendar: Option<LevelingCapacityCalendar>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub within_total_float: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overallocation_percent: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unable_to_level: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overallocated_within_float: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_project_demand_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_preserved_float_hours: Option<u32>,
    /// Material quantities are never capacity-limited, so Level leaves them out of every placement.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub material_assignments_not_leveled: Vec<LevelingMaterial>,
    /// Activity-ID order; placement_order preserves the actual priority dispatch.
    pub activities: Vec<LevelingActivity>,
    /// Level Resources on a project imported from the standard behaviour: the schedule the standard behaviour writes after Level. Absent on
    /// SAM's own leveling of a local project.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "source_schedule")]
    pub compat_schedule: Option<LeveledSchedule>,
    /// With "Recalculate assignment costs after leveling": every assignment priced at its activity's leveled
    /// dates, as Tools > Recalculate Assignment Costs prices the current dates. Empty without the option.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leveled_costs: Vec<crate::cost_recalc::RecalculatedAssignment>,
}

/// The values the standard behaviour holds after Level Resources (sam_engine's leveler): every activity's Schedule results with the
/// leveled ones. With "Preserve scheduled early and late dates" on, the early and late dates and floats are the
/// Schedule's and the leveled dates are the remaining dates (`restart_date`, `reend_date`); off, the leveled dates
/// are the early dates and the late dates and floats are leveled too. Assignment windows follow the leveled dates.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LeveledSchedule {
    pub preserve_scheduled_dates: bool,
    /// The project's scheduled finish after Level: the Schedule's when dates are preserved, else the leveled one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_finish: Option<String>,
    pub activities: Vec<crate::ActivityResult>,
}

/// A proposal for one exact committed workspace state, never authority by itself.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceLevelingProposal {
    pub kind: WorkspaceLevelingKind,
    pub revision: i64,
    pub state_sha256: String,
    pub guard_source_sha256: String,
    /// Exact request bytes as UTF-8, retained for its hash and recomputation.
    pub request_json: String,
    /// Frozen archive inputs used for independent recomputation after reopen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed_project_demand: Vec<ClosedProjectDemand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_group: Option<Box<GroupLevelingProposal>>,
    pub report: LevelingReport,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GroupLevelingRequest {
    pub projects: Vec<GroupLevelingMember>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GroupLevelingMember {
    pub project_id: String,
    pub revision: i64,
    pub priorities: Vec<ActivityPriority>,
    /// Local Resource ID to an explicitly shared resource identity.
    pub shared_resource_ids: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GroupLevelingInput {
    pub project_id: String,
    pub state_sha256: String,
    pub document_json: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GroupLevelingProposal {
    pub guard_source_sha256: String,
    pub request: GroupLevelingRequest,
    pub options: SavedLevelingOptions,
    pub inputs: Vec<GroupLevelingInput>,
    pub reports: BTreeMap<String, LevelingReport>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum WorkspaceLevelingKind {
    #[serde(rename = "sam_workspace_leveling_proposal_v1")]
    Proposal,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AcceptedLeveling {
    pub kind: AcceptedLevelingKind,
    pub proposal: WorkspaceLevelingProposal,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum AcceptedLevelingKind {
    #[serde(rename = "sam_accepted_leveling_scenario_v1")]
    Accepted,
}
