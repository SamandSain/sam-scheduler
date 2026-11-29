//! The Window Analysis report: every field the screens show. One serde type tree, the same JSON
//! for the desktop's export, `sam-scheduler window-analysis` and the agent operation `window_analysis.run`.
//!
//! Dates are text `YYYY-MM-DD HH:MM`, as the schedule engine writes them. Every amount of time is an `Amount`: exact
//! working (or calendar) minutes, the same in days of the chosen calendar, and the calendar days between the two dates.
//! Every number states whether it is SAM's recalculation or the file's own (`Basis`).
use serde::{Deserialize, Serialize};

pub const REPORT_KIND: &str = "sam_window_analysis_v1";
pub const REPORT_VERSION: u32 = 1;

/// Where an update came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    /// An XER (or a ZIP of one) or a XML (or a ZIP of one) on disk. Read only.
    File { path: String },
    /// A project of the workspace as one of its saved revisions; no revision names the current one.
    Revision { project_id: String, #[serde(default, skip_serializing_if = "Option::is_none")] revision: Option<i64> },
    /// A baseline of a workspace project.
    Baseline { project_id: String, baseline_id: String },
}

/// What the numbers of the analysis rest on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// SAM recalculated every update at its own data date with its own saved schedule options.
    SamRecalculation,
    /// The dates the files hold, as they are (no recalculation, so no half-step split).
    FileDates,
}

/// How movement is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    WorkingDays,
    CalendarDays,
}

/// A span of time in the analysis's unit. Positive is later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Amount {
    /// Exact minutes of the chosen calendar's working time (working days) or of elapsed time (calendar days).
    pub minutes: i64,
    /// `minutes` in days of the unit: a working day is the chosen calendar's hours per day, a calendar day 24 hours.
    /// Rounded to two decimals.
    pub days: f64,
    /// The calendar days between the two dates (a whole number; the dates' own day count), whatever the unit.
    pub calendar_days: i64,
}

/// A length of working time that is not a move between two dates (total float).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub minutes: i64,
    /// `minutes` in days of the window's calendar (a working day is its hours per day), two decimals.
    pub days: f64,
}

/// One measured finish at one update.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MilestoneFinish {
    pub activity_id: String,
    pub name: String,
    /// SAM's recalculated finish; absent when the update was not recalculated or the activity is not in it.
    pub sam_finish: Option<String>,
    /// The file's own finish (XER dates, or a workspace revision's stored schedule); absent when it holds none.
    pub file_finish: Option<String>,
    pub present: bool,
}

/// The schedule options an update was calculated with (its own saved ones).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptionsUsed {
    pub critical_method: String,
    pub progress_mode: String,
    pub total_float_method: String,
    pub calculation_rules: Option<String>,
}

/// The calendar movement is counted on in one window or one update.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalendarUsed {
    pub id: String,
    pub hours_per_day: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckResult {
    Pass,
    /// A finding the analyst should read; the update is kept in.
    Warning,
    /// SAM's recalculation differs from the file's own dates.
    Difference,
    /// The check could not be made (no file dates to compare, no recalculation).
    NotChecked,
    /// The update could not be calculated; it is kept in the list and named in the windows it touches.
    Error,
}

/// One row of Update Checks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Check {
    /// open_starts, open_finishes, mandatory_constraints, out_of_sequence, actuals_after_data_date, sam_against_file,
    /// milestones_present, calculation.
    pub check: String,
    pub title: String,
    pub result: CheckResult,
    /// What was found, in plain words.
    pub what: String,
    pub count: usize,
    /// The activity IDs the finding names (at most `CHECK_ACTIVITY_LIMIT`; `count` is the whole number).
    pub activities: Vec<String>,
}
pub const CHECK_ACTIVITY_LIMIT: usize = 200;

/// One update of the set, in data date order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateRow {
    /// The name the windows use (UP03): the request's label, else the file name without its extension, else the revision.
    pub label: String,
    /// The project's name in this update.
    pub name: String,
    pub project_id: String,
    pub data_date: String,
    pub source: Source,
    /// SHA-256 of the file's bytes (a stored revision's payload, a baseline's document), so a changed source is named.
    pub source_sha256: String,
    pub source_bytes: u64,
    /// The release the file came from ("22.12", "25.12"), when it states one.
    pub source_version: Option<String>,
    pub activity_count: usize,
    pub relationship_count: usize,
    /// SAM's recalculated project finish.
    pub sam_finish: Option<String>,
    /// The file's own project finish.
    pub file_finish: Option<String>,
    /// SAM's finish against the file's, in the analysis's unit; absent when either is.
    pub finish_difference: Option<Amount>,
    pub milestones: Vec<MilestoneFinish>,
    pub calendar: CalendarUsed,
    pub options: OptionsUsed,
    pub checks: Vec<Check>,
    /// Checks that are a warning or an error.
    pub warnings: usize,
    /// Checks that are a difference against the file.
    pub differences: usize,
    /// False when the analyst left the update out; the reason is then required.
    pub included: bool,
    pub left_out_reason: Option<String>,
    /// Why the update could not be calculated, when it could not.
    pub problem: Option<String>,
}

/// How a path activity is read in the window tables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathActivity {
    pub id: String,
    pub name: String,
    pub on_path_at_start: bool,
    pub on_path_at_end: bool,
    /// Present in the later update only (added between the two updates).
    pub added: bool,
    /// Present in the earlier update only (deleted between the two updates).
    pub deleted: bool,
    pub finish_at_start: Option<String>,
    pub finish_at_end: Option<String>,
    pub moved: Option<Amount>,
    pub total_float_at_start: Option<Span>,
    pub total_float_at_end: Option<Span>,
    /// Plain words: inherited from its predecessor, own delay, float changed with no effect, added, deleted.
    pub why: String,
}

/// The activity that introduced the window's movement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrivingActivity {
    pub id: String,
    pub name: String,
    /// The activity's own finish movement.
    pub moved: Amount,
    /// The movement of its driving predecessor on the path, which it inherited.
    pub inherited: Amount,
    /// moved minus inherited: the delay (or gain) it introduced.
    pub introduced: Amount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressResult {
    OnPlan,
    Behind,
    Early,
    NotStarted,
    /// The activity is not in the later update.
    Removed,
}

/// Planned against actual inside the window, one activity (Progress tab).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProgressRow {
    pub id: String,
    pub name: String,
    pub planned_start: Option<String>,
    pub planned_finish: Option<String>,
    /// Percent of its planned working time the earlier update planned to have passed by the later data date (0 to 100).
    pub planned_percent: u32,
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
    /// Percent complete in the later update by duration (0 to 100).
    pub percent_complete: u32,
    pub result: ProgressResult,
    pub on_path: bool,
    /// For a Behind activity: how far its forecast finish moved between the updates.
    pub finish_movement: Option<Amount>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProgressSummary {
    pub planned: usize,
    pub on_plan: usize,
    pub behind: usize,
    pub early: usize,
    pub not_started: usize,
    pub removed: usize,
    /// Behind activities that were on the driving path at the start.
    pub behind_on_path: usize,
}

/// What kind of non-progress change a revision is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionKind {
    ActivityAdded,
    ActivityDeleted,
    Duration,
    Relationship,
    Lag,
    Constraint,
    Calendar,
    Wbs,
    ActivityType,
    Settings,
    Other,
}

/// One non-progress change between the two updates (Revisions tab).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RevisionRow {
    pub kind: RevisionKind,
    /// The activity the change belongs to; for a relationship the successor; empty for a project-level change.
    pub activity_id: String,
    pub name: String,
    /// The other end of a relationship change.
    pub related_activity_id: Option<String>,
    pub field: Option<String>,
    pub in_start: Option<String>,
    pub in_end: Option<String>,
    /// On the later update's driving path.
    pub on_path: bool,
    /// For a change on the path: the activity's finish movement between the half-step and the later update, in words.
    pub effect: Option<Amount>,
    pub effect_note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RevisionCounts {
    pub total: usize,
    pub added: usize,
    pub deleted: usize,
    pub duration: usize,
    pub relationship: usize,
    pub constraint: usize,
    pub calendar: usize,
    pub other: usize,
    pub on_path: usize,
}

/// One of the three schedules behind a window's split (Half-Step tab).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HalfStepSchedule {
    pub name: String,
    pub data_date: String,
    /// The update whose logic, durations, constraints and calendars the schedule uses.
    pub logic_from: String,
    /// The update whose progress the schedule uses.
    pub progress_from: String,
    pub finish: Option<String>,
    /// Activities of the later update the half-step leaves out (added in it).
    pub left_out_added: usize,
    /// Activities only the earlier update has: they keep its values.
    pub kept_deleted: usize,
    /// Activities that took the later update's progress.
    pub progress_applied: usize,
}

/// The analyst's own cause code and note for one window; SAM suggests neither.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnalystNote {
    pub code: String,
    pub text: String,
}

/// A measured milestone's movement in one window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MilestoneMovement {
    pub activity_id: String,
    pub name: String,
    pub finish_at_start: Option<String>,
    pub finish_at_end: Option<String>,
    pub moved: Option<Amount>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Later,
    Earlier,
    Unchanged,
}

/// How the driving path was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathBasis {
    /// SAM's longest path, traced from the project finish.
    LongestPath,
    /// The file's own Longest Path flag (the file's dates are used as they are).
    FileFlag,
    /// The longest path is not calculated for this network: the activities with no total float stand in.
    ZeroTotalFloat,
}

/// One window: the time between two updates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// W1, W2...
    pub id: String,
    pub from_update: String,
    pub to_update: String,
    pub from_data_date: String,
    pub to_data_date: String,
    pub calendar: CalendarUsed,
    pub finish_at_start: Option<String>,
    pub finish_at_end: Option<String>,
    /// Movement of the project finish, positive later.
    pub movement: Option<Amount>,
    pub direction: Direction,
    /// Sum of the movements from the first window.
    pub cumulative: Option<Amount>,
    /// The finish of the half-step schedule.
    pub half_step_finish: Option<String>,
    /// Half-step finish minus the finish at start.
    pub progress_effect: Option<Amount>,
    /// The finish at end minus the half-step finish.
    pub revision_effect: Option<Amount>,
    /// The two effects add up to the movement exactly, in minutes.
    pub split_adds_up: Option<bool>,
    pub milestones: Vec<MilestoneMovement>,
    pub driving_activity: Option<DrivingActivity>,
    /// The end's driving path shares no activity before the project finish with the start's, or its first non-shared
    /// activity is new.
    pub path_moved: bool,
    pub path_moved_reason: Option<String>,
    pub path_basis: Option<PathBasis>,
    /// The longest path of the earlier update, in path order, with each activity's finish at start and end.
    pub driving_path_start: Vec<PathActivity>,
    /// The longest path of the later update.
    pub driving_path_end: Vec<PathActivity>,
    /// Activities off the end's path with total float within the chosen days of it.
    pub near_path: Vec<PathActivity>,
    pub progress: Vec<ProgressRow>,
    pub progress_summary: ProgressSummary,
    pub revisions: Vec<RevisionRow>,
    pub revision_counts: RevisionCounts,
    /// The three schedules behind the split: the earlier update as it was, the half-step, the later update as it was.
    pub schedules: Vec<HalfStepSchedule>,
    pub note: Option<AnalystNote>,
    /// Why a number is missing (an update that could not be calculated, a half-step that failed), in plain words.
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub updates: usize,
    pub windows: usize,
    /// Finish of the first and last update in the windows.
    pub first_finish: Option<String>,
    pub last_finish: Option<String>,
    /// The forecast finish moved this far from the first update to the last.
    pub total_movement: Option<Amount>,
    pub total_progress_effect: Option<Amount>,
    pub total_revision_effect: Option<Amount>,
    /// Windows whose driving path moved.
    pub path_moved_in: Vec<String>,
    /// Windows with a delay, a gain and no change.
    pub windows_later: usize,
    pub windows_earlier: usize,
    pub windows_unchanged: usize,
    /// The largest single-window movement and which window.
    pub largest_window: Option<String>,
    pub warnings: usize,
    pub differences: usize,
}

/// The settings the analysis used, so it can be reproduced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub basis: Basis,
    pub unit: Unit,
    /// The calendar working days are counted on; absent is each window's project default calendar.
    pub calendar: Option<String>,
    pub half_step: bool,
    pub near_days: u32,
    /// The finishes measured besides the project finish.
    pub milestones: Vec<String>,
    /// "consecutive" or "chosen".
    pub windows: String,
    pub import_context: ImportContextUsed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportContextUsed {
    pub automatic_scheduling: bool,
    pub level_during_scheduling: bool,
    pub recalculate_assignment_costs: bool,
    pub admin_use_assigned_calendar_conversions: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub kind: String,
    pub schema_version: u32,
    pub name: String,
    pub project_id: String,
    pub project_name: String,
    pub settings: Settings,
    pub updates: Vec<UpdateRow>,
    pub windows: Vec<Window>,
    pub summary: Summary,
    /// The standing statements: what each number rests on and that the split adds up.
    pub notes: Vec<String>,
}
