//! Shared project commands for desktop and CLI.
// Lets in-crate unit tests include test-support/reviewed_seed.rs, which names this crate.
#[cfg(test)]
extern crate self as sam_commands;
use sam_domain::{
    schedule::{Activity, Calendar, Hours, Project, ProjectSnapshot, Relationship, ScheduleSettings, SignedHours, Wbs},
    sha256,
    workspace::{CalculatedSchedule, ClosedProjectLink, LinkedScheduleContext, LocalResource, ProjectDocument, ProjectState, ResourceType, ScheduleTransition},
};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
};

/// Shared scope copy for General, Schedule, Resources and CLI.
pub const RESOURCE_SCHEDULE_SCOPE: &str = "Resource Dependent Schedule uses driving assignments, their resource calendars and their remaining units. Bounded whole-hour FS placement is identified as SAM compatibility in the Schedule results.";
pub const ASSIGNMENT_PROGRESS_SCOPE: &str = "Schedule preserves entered actual dates, units and costs. Task Dependent work follows the activity calendar, and Resource Dependent drivers follow their resource calendars.";

mod activity_steps;
pub mod path_order;
pub mod editing_batches;
pub mod import_safety;
pub mod admin_preferences;
#[cfg(feature = "local-store")]
pub mod compat_database;
mod period_figures;
/// Database Configuration's Load sample data.
#[cfg(feature = "local-store")]
pub mod sample_projects;
/// Database Configuration's Test, Save and the standard command line.
#[cfg(feature = "local-store")]
pub mod database_configuration;
pub mod eppm;
pub mod timesheet_approval;
#[cfg(feature = "local-store")]
pub mod compat_security;
#[cfg(feature = "local-store")]
pub mod compat_settings;
pub mod external_report;
pub mod user_preferences;
pub mod assignment_preferences;
pub mod admin_categories;
#[cfg(feature = "local-store")]
pub mod project_copy;
pub mod new_project;
pub mod currencies;
pub mod finance_dictionary;
mod activity_details;
pub use activity_details::{
    require_shared_document as require_shared_activity_documents,
    require_shared_state as require_shared_activity_state,
};
mod resource_details;
mod primary_resource;
pub mod resource_distribution;
pub mod usage_grid;
pub mod usage_profile;
pub mod project_payload;
pub mod project_provider;
pub mod cost_network;
pub mod finance_network;
pub mod multiple_float_paths;
pub mod controls_network;
pub mod project_record;
pub mod global_change;
pub mod thresholds;
pub mod risk_network;
pub mod risk_analysis;
pub mod summaries;
pub mod tracking;
#[cfg(feature = "local-store")]
pub mod reflection_project;
pub mod reflections;
pub mod baseline_controls;
pub mod baseline_fields;
pub mod baseline_wbs_spans;
mod activity_renumber;
pub use activity_renumber::{RenumberMode, RenumberRow, renumber_proposal, renumber_duplicates, activity_numbering_defaults, next_activity_id, next_free_activity_id};
mod activity_clipboard;
pub use activity_clipboard::{ActivityClipboard, CopyOptions};
mod activity_codes;
pub mod structure_codes;
/// The workspace's enterprise dictionaries with no project open.
pub mod global_dictionaries;
/// Activity Step Templates as one workspace list, and the move of a project's own into it.
pub mod step_templates;
mod enterprise_codes_xer;
pub mod company_activity_codes;
pub mod activity_code_definitions;
pub mod activity_udf_definitions;
pub mod subject_udf;
mod activity_udf;
pub use activity_udf::read as activity_custom_fields;
pub use activity_codes::read as activity_code_directory;
pub use activity_codes::assignments as activity_code_assignments;
/// Edit > Assign > Activity Codes: the command for a value of a project or workspace Global / EPS code type,
/// and the check of a workspace copy a reviewed request carries.
pub use activity_codes::{assignment_command as activity_code_assignment_command, require_workspace_copy as require_workspace_activity_code_copy};
mod activity_notebook;
mod project_issues;
pub use project_issues::notify_draft as issue_notify_draft;
pub mod risk;
pub mod project_group;
pub mod group_schedule_review;
pub mod leveling_group;
mod baseline_compare;
pub mod cost_accounts;
/// N19: primary and secondary constraint descriptions with who changed them and when (the 26.10 release, unconfirmed).
pub mod constraint_descriptions;
pub mod in_use;
pub mod replacement;
/// WBS Code and Resource ID renames: every record that names them follows.
mod renames;
/// A new Project ID: the project, its history and every record naming it follow in one transaction.
pub mod project_rename;
mod earned_value;
mod expense_categories;
mod expenses;
pub mod pasted_rows;
mod planned_value;
pub mod typed_links;
pub mod typed_resources;
pub mod outline;
mod schedule_indicators;
pub use expenses::require_edit as require_expense_edit;
#[cfg(feature = "local-store")]
pub use sam_storage::platform::local_folder;
#[cfg(feature = "local-store")]
pub use sam_storage::locks as project_locks;
#[cfg(feature = "local-store")]
pub use sam_storage::checkout_transfer;
#[cfg(feature = "local-store")]
pub use sam_storage::offline;
/// The record-level reconcile is plain JSON work (no database): a build without the local store takes the same source file.
#[cfg(not(feature = "local-store"))]
#[path = "../../storage/src/offline.rs"]
pub mod offline;
/// Record-level merging of concurrent shared edits.
pub mod record_merge;
pub use schedule_indicators::{WbsIndicatorAmounts, WbsIndicatorReport, WbsIndicatorRow};
mod layouts;
pub use layouts::{LayoutChange, LayoutReview, duration_done};
mod layout_fields;
pub mod shared_layouts;
pub mod shared_reports;
/// The 0.4 features' records (marks, saved analyses, submissions, pack settings) on a shared project.
pub mod shared_records;
pub mod local_records;
pub use layouts::{ActivityReport, ActivityReportRow, ReportCell, ReportCellBasis};
pub use layouts::{compat_band_total, BandDates, BandTotals, ReportGroup, ReportGroupRow};
mod reports;
mod builtin_report_tables;
pub mod compat_builtin_reports;
mod report_batches;
pub use reports::{BaselineContext, sheet_from, ReportSheet, SheetRow};
mod website;
pub use website::{SiteDisplay, Website, WebsiteFile, WebsiteOptions, SCHEMES as WEBSITE_SCHEMES};
mod baselines;
mod check_schedule;
pub mod circular;
pub mod driving_path;
pub mod project_checker;
pub mod project_checker_compat;
pub mod project_checker_sql;
pub mod xlsx_exchange;
pub mod wbs_xlsx;
pub mod spreadsheet_range;
pub mod exchange_templates;
pub mod sdef_exchange;
pub mod msp_exchange;
pub mod bring;
mod bring_sheet;
mod newer_file;
pub mod ipmdar_exchange;
pub mod cpp_export;
pub mod uncefact_exchange;
pub mod lan;
pub mod live_steps;
pub mod wbs;
mod wbs_branch;
pub mod calendars;
pub mod criticality;
/// Activity critical paths: View > Activity Critical Path.
pub mod critical_paths;
/// Trace Logic (INTERFACE-010): predecessors and successors of one activity by level.
pub mod trace_logic;
/// OBS elements from an XER.
pub mod obs_import;
mod xml_baseline_import;
pub mod obs_xer;
/// What a company adds to its own version of SAM: reports and files (the list is the crate sam-own).
pub mod own;
pub mod report_page;
pub mod schedule_reports;
/// Schedule Comparison (INTERFACE-023): original against revised project or baseline.
pub mod schedule_comparison;
pub mod schedule_moves;
pub mod schd;
pub mod standards;
pub mod outside;
pub mod pool;
pub mod project_facts;
pub mod version_changes;
pub mod exercises;
pub mod week;
pub mod version_restore;
pub mod time_impact;
pub mod schedule_health;
/// Schedule Health and Time Impact Analysis laid out as report pages (0.4).
pub mod printed_pages;
/// Submission Pack: the month's package built from the open update (0.4).
pub mod submission_pack;
pub mod window_analysis;
pub mod progress_sheet;
pub mod activity_network;
pub mod apply_actuals;
mod pricing_freeze;
pub mod update_progress;
pub mod progress_residual;
pub mod resource_network;
pub mod resource_schedule_review;
pub mod resource_local_review;
pub mod reviewed_families;
pub mod schedule_options;
pub mod schedule_log;
pub mod compat_conversion;
pub mod project_creation;
mod scheduling_options;

/// Whether the project's calculation rules are the rules (progress entry follows them).
pub fn uses_compat_rules(doc: &ProjectDocument) -> bool {
    doc.settings.calculation_rules.as_deref() == Some(sam_engine::compat::RULES)
}

pub fn validate_editor_lag(doc: &ProjectDocument, lag: SignedHours) -> Result<()> {
    if !uses_compat_rules(doc) {
        return sam_engine::validate_lag_hours(lag);
    }
    if i64::from(lag.minutes()).abs() > 87840 * 60 {
        return Err("Relationship lag must be within +/-87840 hours".into());
    }
    Ok(())
}
mod desktop_review;
pub use desktop_review::{ReviewLine, ReviewPreview, ReviewRoute, manual_status_activity};
mod command_stack;
pub use command_stack::on_command_stack;
pub use check_schedule::{CheckRow, ScheduleCheckReport, report_notes as check_schedule_notes, ScheduleViewCheck, check_schedule_report, check_schedule_view_activities, parse_check_duration, validate_check_schedule};
pub use baseline_compare::{BaselineComparison, BaselineComparisonRow, ComparisonValues};
mod leveling;
pub mod leveling_priorities;
mod closed_project;
pub use baselines::{BaselineRestore, BaselineSummary};
mod resource_usage;
mod shifts;
pub use leveling::preview_leveling;
pub use resource_usage::{require_capacity_edit, resource_usage};
/// Who this process is when it records a change on its own (the lock holder of a standalone workspace, the author of a
/// description or a mark): SAM_ACTOR when set, else the operating system user, else "local-user". The browser has no
/// process environment, so it answers "local-user" there.
pub(crate) fn local_actor() -> String {
    #[cfg(feature = "local-store")]
    {
        sam_storage::locks::local_actor()
    }
    #[cfg(not(feature = "local-store"))]
    {
        for key in ["SAM_ACTOR", "USERNAME", "USER"] {
            if let Ok(value) = std::env::var(key) {
                let value = value.trim();
                if !value.is_empty() {
                    return value.to_owned();
                }
            }
        }
        "local-user".to_owned()
    }
}
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn json(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(error)
}
/// Whether two values serialise to the same bytes (`json(a)? == json(b)?`), stopping at the first difference and holding
/// only one of the two serialisations (r30-speed).
pub(crate) fn json_same(a: &impl Serialize, b: &impl Serialize) -> Result<bool> {
    sam_domain::json_equal(a, b).map_err(error)
}

pub fn default_settings(project: &str) -> ScheduleSettings {
    ScheduleSettings {
        origin: "Sam Scheduler explicit initial profile".into(),
        ignore_external_relationships: false,
        make_open_ended_critical: false,
        use_expected_finish: true,
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        progress_mode: "retained_logic".into(),
        start_to_start_lag_from: "actual_start".into(),
        critical_method: "total_float".into(),
        critical_threshold_hours: 0,
        float_end_date: "each_project".into(),
        total_float_method: "smallest_of_start_and_finish".into(),
        lag_calendar: "predecessor".into(),
        multiple_float_paths: false,
        default_project: project.into(),
        admin_use_assigned_calendar_conversions: true,
        forecast_start_during_scheduling: false,
        calculation_rules: None,
        float_paths: None,
        progress_override_flag: false,
        float_type_code: None,
        compat_release: None,
    }
}
fn identity(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 40
        || !id
.chars()
.all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    {
        return Err("IDs must use 1 to 40 letters, numbers, dots, underscores or hyphens".into());
    }
    Ok(())
}
/// Project, WBS and Activity IDs as the standard behaviour keeps them (`sam_domain::workspace::check_compat_id`): 1 to 40 characters of any
/// kind but control characters, no outer spaces. Inner spaces (scheduled "NORTHSTAR GRID CONNECTION" in P03-P05)
/// and "/" (real-expressway's "BEW/1000") are the standard.
fn project_identity(id: &str) -> Result<()> {
    sam_domain::workspace::check_compat_id(id)
}
/// A NEW Project ID (`sam_domain::workspace::check_new_project_id`): `project_identity` and no path-like name.
fn new_project_identity(id: &str) -> Result<()> {
    sam_domain::workspace::check_new_project_id(id)
}
/// A Resource ID as the standard behaviour keeps it (`sam_domain::workspace::check_compat_resource_id`): 1 to 255 characters, as the standard
/// files hold parentheses, "&" and accented letters in them.
fn resource_identity(id: &str) -> Result<()> {
    sam_domain::workspace::check_compat_resource_id(id)
}
/// An ID already saved in a project (`sam_domain::workspace::check_saved_compat_id`): a project made by an earlier build that
/// let a hidden character into an ID still opens, schedules, exports and can be renamed.
fn saved_project_identity(id: &str) -> Result<()> {
    sam_domain::workspace::check_saved_compat_id(id)
}
/// A Resource ID already saved in a project (`sam_domain::workspace::check_saved_compat_resource_id`).
fn saved_resource_identity(id: &str) -> Result<()> {
    sam_domain::workspace::check_saved_compat_resource_id(id)
}
fn name(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.len() > 256 || sam_domain::safe_files::first_disguising(value).is_some() {
        return Err("Names must contain 1 to 256 bytes of text without control characters or hidden text-direction characters".into());
    }
    Ok(())
}
fn task(id: String, wbs: String, calendar: String, hours: Hours) -> Activity {
    Activity {
        id,
        wbs,
        calendar,
        duration_hours: hours,
        remaining_duration_hours: None,
        activity_type: "task_dependent".into(),
        status: "not_started".into(),
        duration_type: "fixed_duration_and_units".into(),
        percent_complete_type: "duration".into(),
        physical_percent_complete: None,
        auto_compute_actuals: false,
        leveling_priority: sam_domain::schedule::LevelingPriority::Normal,
        actual_start: None,
        actual_finish: None,
        constraints: vec![],
        resources: vec![],
        expected_finish: None,
        suspend_date: None,        resume_date: None,
        external_early_start: None,
        external_late_finish: None,
    }
}
pub fn new_document(id: &str, project_name: &str, start: &str) -> Result<ProjectDocument> {
    new_document_at_dates(id, project_name, start, start)
}

pub fn new_document_at_dates(id: &str, project_name: &str, start: &str, data_date: &str) -> Result<ProjectDocument> {
    let document = ProjectDocument {
        native_compat: Some(sam_domain::workspace::NativeCompat::Created),
        activity_planned_finishes: BTreeMap::new(),
        activity_numbering: None,
        activity_expenses: vec![],
        activity_steps: vec![],
        activity_notes: vec![],
        activity_details: vec![],
        finance: vec![],
        global_changes: vec![],
        thresholds: vec![],
        resource_cost_accounts: vec![],
        resource_details: vec![],
        project_issues: vec![],
        project_risks: vec![],
        top_down: vec![],
        project_record: None,
        expense_categories: vec![],
        cost_accounts: vec![],
        activity_udf_definitions: vec![],
        activity_udf_values: vec![],
        activity_code_directory: vec![],
        structure_codes: vec![],
        subject_udfs: vec![],
        activity_code_assignments: vec![],
        resource_directory: vec![],
        schema_version: 1,
        source_xer: None,
        original_source_xer: None,
        assignment_pricing: None,
        interproject_relationships: vec![],
        activity_source_codes: BTreeMap::new(),
        wbs_source_codes: Default::default(),
        adopted_families: Default::default(),
        source_project_ids: Default::default(),
        activity_guids: BTreeMap::new(),
        name: project_name.into(),
        input: ProjectSnapshot {
            additional_calendars: vec![],
            case_id: format!("LOCAL-{id}"),
            origin: "Sam Scheduler project input".into(),
            project: Project {
                id: id.into(),
                planned_start: start.into(),
                data_date: data_date.into(),
                must_finish_by: None,
            },
            calendar: Calendar {
                id: "STANDARD-5D".into(),
                working_weekdays: vec![1, 2, 3, 4, 5],
                work_intervals: vec![
                    ["08:00".into(), "12:00".into()],
                    ["13:00".into(), "17:00".into()],
                ],
                weekday_intervals: Default::default(),
                exceptions: vec![],
                hours_per_day: Hours::from_whole(8),
                hours_per_week: Hours::from_whole(40),
                hours_per_month: Hours::from_whole(160),
                hours_per_year: Hours::from_whole(1920),
                calendar_type: None,
                base_calendar_id: None,
                personal: false,
                mspdi_exceptions: vec![],
            },
            wbs: vec![Wbs {
                id: "ROOT".into(),
                parent: None,
            }],
            activities: vec![],
            relationships: vec![],
        },
        settings: compat_conversion::new_settings(id),
        activity_names: BTreeMap::new(),
        wbs_names: BTreeMap::from([("ROOT".into(), project_name.into())]),
        wbs_categories: BTreeMap::new(),
        wbs_details: None,
    };
    validate(&document)?;
    validation::validate_new_ids(&document)?;
    Ok(document)
}
mod validation;
pub use validation::validate;

pub fn default_relationship_type() -> String {
    "FS".into()
}

// Require the JSON field even for an explicit null (clear); omission is not consent to clear.
fn string_choice<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

fn money_choice<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<sam_domain::costs::Money>, D::Error> {
    Option::<sam_domain::costs::Money>::deserialize(d)
}

/// An explicit, stale-checked activity-name change for a local project.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalNameChange {
    pub activity_id: String,
    pub old_name: String,
    pub new_name: String,
}

/// Validate the same operation on a copy; no session state is modified.
pub fn preview_global_names(doc: &ProjectDocument, changes: &[GlobalNameChange]) -> Result<()> {
    let mut copy = doc.clone();
    change(&mut copy, Command::GlobalNames { changes: changes.to_vec() })?;
    Ok(())
}

/// A validated proposal tied to the exact in-memory project state and revision.
/// The private fields keep callers from changing rows after they were previewed.
#[derive(Debug)]
pub struct GlobalNamesPreview {
    revision: i64,
    state_bytes: Vec<u8>,
    pending_leveling_cleanup: bool,
    changes: Vec<GlobalNameChange>,
    removes_accepted_leveling: bool,
}

impl GlobalNamesPreview {
    pub fn rows(&self) -> &[GlobalNameChange] {
        &self.changes
    }
    pub fn removes_accepted_leveling(&self) -> bool {
        self.removes_accepted_leveling
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    SaveActivityIntegerField { id: String, name: String, replace: bool },
    RemoveActivityIntegerField { id: String },
    SetActivityFieldInteger { activity_id: String, field_id: String, integer: sam_domain::activity_udf::Integer, replace: bool },
    ClearActivityFieldInteger { activity_id: String, field_id: String },
    SaveActivityNumberField { id: String, name: String, replace: bool },
    RemoveActivityNumberField { id: String },
    SetActivityFieldNumber { activity_id: String, field_id: String, number: sam_domain::activity_udf::Number, replace: bool },
    ClearActivityFieldNumber { activity_id: String, field_id: String },
    /// Activity Cost, Start date and Finish date fields (UDF-1): `data_type` is cost, start_date or finish_date,
    /// values are one canonical string each (Cost two decimals, dates YYYY-MM-DD HH:MM).
    SaveActivityExactField { id: String, name: String, replace: bool, data_type: sam_domain::activity_udf::DataType },
    RemoveActivityExactField { id: String },
    SetActivityFieldExact { activity_id: String, field_id: String, value: String, replace: bool },
    ClearActivityFieldExact { activity_id: String, field_id: String },
    SaveActivityIndicatorField { id: String, name: String, replace: bool },
    RemoveActivityIndicatorField { id: String },
    SetActivityFieldIndicator { activity_id: String, field_id: String, color: sam_domain::activity_udf::IndicatorColor, replace: bool },
    ClearActivityFieldIndicator { activity_id: String, field_id: String },
    SaveActivityTextField { id: String, name: String, replace: bool },
    RemoveActivityTextField { id: String },
    SetActivityFieldText { activity_id: String, field_id: String, text: String, replace: bool },
    ClearActivityFieldText { activity_id: String, field_id: String },
    SaveActivityCodeDefinition { id: String, name: String, max_length: u16, replace: bool },
    SaveActivityCodeDirectoryEntry { code: sam_domain::activity_codes::ActivityCode, replace: bool },
    CopyCompanyActivityCode { source: activity_code_definitions::CompanySource },
    RemoveActivityCodeDefinition { id: String },
    AssignActivityCode { activity_id: String, code_id: String, value_id: String, replace: bool },
    ClearActivityCode { activity_id: String, code_id: String },
    /// Edit > Assign > Activity Codes, Assign: one value of a code type to every listed activity in one step
    /// (`activity_codes::assign_value`). `workspace_code` is a workspace Global or EPS type as the project then holds
    /// it (`activity_codes::assignment_command`); with it the project takes or refreshes its copy in the same step, an
    /// activity-code-definition change that Review Changes shows first.
    AssignActivityCodeValue {
        activity_ids: Vec<String>,
        code_id: String,
        value_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace_code: Option<sam_domain::activity_codes::ActivityCode>,
    },
    /// Edit > Assign > Activity Codes, Remove: the code type's value (only `value_id`, when given) taken off
    /// every listed activity that carries it (`activity_codes::clear_value`).
    ClearActivityCodeValue {
        activity_ids: Vec<String>,
        code_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value_id: Option<String>,
    },
    SaveActivityCodeValue { code_id: String, value: sam_domain::activity_codes::CodeValue, replace: bool },
    SetActivityCodeValueParent {
        code_id: String,
        id: String,
        #[serde(deserialize_with = "string_choice")]
        parent_id: Option<String>,
    },
    RemoveActivityCodeValue { code_id: String, id: String },
    MoveActivityCodeValue { code_id: String, id: String, direction: sam_domain::activity_codes::Direction },
    /// Mark an activity code type secure (needs the access item edit_secure_codes on the shared server) or lift the mark.
    SetActivityCodeSecure { id: String, secure: bool },
    SetActivityCodeValueColor {
        code_id: String,
        id: String,
        #[serde(deserialize_with = "string_choice")]
        color: Option<String>,
    },
    /// Reviewed project, resource and role code batch. Never read from command files or
    /// generic routes: it is staged only by `structure_codes::stage`.
    #[serde(skip_deserializing)]
    EditStructureCodes { changes: Vec<structure_codes::Change> },
    /// Reviewed project, WBS and resource field batch staged on `revision`. Never read from
    /// command files or generic routes: it is staged only by `subject_udf::stage`.
    #[serde(skip_deserializing)]
    EditSubjectUdfs { changes: Vec<subject_udf::Change>, revision: i64 },
    SaveIssue { issue: sam_domain::project_issues::ProjectIssue, replace: bool },
    RemoveIssue { id: String },
    SaveRisk { risk: sam_domain::risk::ProjectRisk, replace: bool },
    RemoveRisk { id: String },
    SaveRiskMatrix { matrix: sam_domain::risk::RiskMatrix },
    /// Top-down estimation (CONTROLS-015): estimation weights, saved estimates, apply to activities.
    TopDown { op: sam_domain::top_down::Op },
    GlobalNames { changes: Vec<GlobalNameChange> },
    SaveGlobalChange { rule: sam_domain::global_change::Rule, replace: bool },
    RemoveGlobalChange { id: String },
    ApplyGlobalChange {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        included_rows: Option<Vec<sam_domain::global_change::RowKey>>,
    },
    #[serde(skip)]
    ApplyGlobalChangeSpecification {
        rule: sam_domain::global_change::Rule,
        included_rows: Option<Vec<sam_domain::global_change::RowKey>>,
    },
    UndoGlobalChange { application: u64 },
    ClearGlobalChangeHistory,
    /// Threshold commands run only through the reviewed thresholds Request, never from a
    /// generic command file or route.
    #[serde(skip_deserializing)]
    SaveThreshold { threshold: sam_domain::thresholds::Threshold, replace: bool },
    #[serde(skip_deserializing)]
    RemoveThreshold { id: String },
    #[serde(skip_deserializing)]
    CheckThresholds { window: Option<sam_domain::thresholds::Window> },
    #[serde(skip_deserializing)]
    UndoThresholds,
    #[serde(skip)]
    ApplyThresholdCheck { plan: thresholds::CheckPlan },
    /// Summarization commands change only the stored summary beside the document and run
    /// only through the reviewed summarization Request, never a generic command file or route.
    #[serde(skip_deserializing)]
    Summarize { period: Option<String> },
    #[serde(skip_deserializing)]
    ClearSummary,
    EditActivityDetails { edit: sam_domain::activity_details::Edit },
    PasteActivities { ids: Vec<String>, cut: bool, wbs: String, rows: Vec<RenumberRow>, options: CopyOptions },
    RenumberActivities { rows: Vec<RenumberRow> },
    SaveNote { note: sam_domain::activity_notebook::ActivityNote, replace: bool },
    RemoveNote { activity_id: String, topic_id: String },
    SaveStep {
        step: sam_domain::activity_steps::ActivityStep,
        replace: bool,
    },
    RemoveStep {
        activity_id: String,
        id: String,
    },
    MoveStep {
        activity_id: String,
        id: String,
        up: bool,
    },
    SaveCostAccount {
        account: sam_domain::cost_accounts::CostAccount,
        replace: bool,
    },
    RemoveCostAccount {
        id: String,
    },
    /// UI-03 delete with replacement and merge (`replacement`): staged only through the reviewed resource route
    /// (`resource_network::Change`), the desktop's Review Changes or the server's Preview and Commit. `resource_ids`
    /// is the exact set of resources the change writes, as its plan listed them; a different set refuses.
    ReplaceCalendar { id: String, replacement: String, resource_ids: Vec<String> },
    /// `replacement: None` deletes without a replacement (UI-03): the references are cleared, as the Plan lists.
    ReplaceCostAccount { id: String, #[serde(default)] replacement: Option<String>, resource_ids: Vec<String> },
    ReplaceFundingSource { id: String, #[serde(default)] replacement: Option<String> },
    ReplaceRole { id: String, #[serde(default)] replacement: Option<String>, resource_ids: Vec<String> },
    ReplaceActivityRole { activity_id: String, role_id: String, replacement: String, resource_ids: Vec<String> },
    MergeResource { from_resource_id: String, to_resource_id: String },
    SaveExpenseCategory {
        category: sam_domain::expense_categories::ExpenseCategory,
        replace: bool,
    },
    RemoveExpenseCategory {
        id: String,
    },
    SaveExpense {
        expense: sam_domain::expenses::ActivityExpense,
        replace: bool,
    },
    RemoveExpense {
        id: String,
    },
    SetMspdiResourceRates {
        resource_id: String,
        sheet: sam_domain::mspdi::RateSheet,
    },
    SetDatedResourcePrices {
        resource_id: String,
        prices: Vec<sam_domain::dated_costs::DatedPrice>,
    },
    SetResourceCapacity {
        resource_id: String,
        #[serde(deserialize_with = "string_choice")]
        units_per_hour: Option<String>,
    },
    SetDatedResourceCapacities {
        resource_id: String,
        capacities: Vec<sam_domain::resource_usage::DatedCapacity>,
    },
    /// Set or clear the resource a resource sits under (resource hierarchy; B29).
    SetResourceParent {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        parent_id: Option<String>,
    },
    /// Set or clear a resource's notes: plain text with line breaks (X11; an MPX import keeps record 51 here).
    SetResourceNotes {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        notes: Option<String>,
    },
    /// The Resources window's General tab: the Active flag and the contact fields (Employee ID, Title, Email
    /// Address, Office Phone), replaced as a set.
    SetResourceGeneral {
        resource_id: String,
        active: bool,
        employee_id: String,
        title: String,
        email: String,
        office_phone: String,
    },
    /// Set or clear a resource's shift and its rate rows per shift period (STRUCTURE-013).
    SetResourceShift {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        shift: Option<sam_domain::shifts::ResourceShift>,
    },
    SetResourcePrice {
        resource_id: String,
        #[serde(deserialize_with = "money_choice")]
        price: Option<sam_domain::costs::Money>,
    },
    SetAssignmentActualCost {
        activity_id: String,
        resource_id: String,
        #[serde(deserialize_with = "money_choice")]
        cost: Option<sam_domain::costs::Money>,
    },
    /// Which price type (1 to 5) prices the assignment, and an optional price that overrides the resource's rates.
    SetAssignmentPricing {
        activity_id: String,
        resource_id: String,
        price_type: u8,
        #[serde(deserialize_with = "money_choice")]
        override_price_per_hour: Option<sam_domain::costs::Money>,
        /// Rate Source = Role: price the assignment from this role's dated prices (not with an override).
        #[serde(default)]
        rate_role: Option<String>,
    },
    /// RES-16: add, remove or replace an assignment as the user's Calculations preferences direct.
    EditAssignmentWithPreferences { edit: assignment_preferences::Edit },
    SetAssignmentFixedRate {
        activity_id: String,
        resource_id: String,
        #[serde(deserialize_with = "string_choice")]
        units_per_hour: Option<String>,
    },
    /// RES-13: whether this assignment drives its Resource Dependent activity's dates.
    SetAssignmentDriving {
        activity_id: String,
        resource_id: String,
        drives_activity: bool,
    },
    /// Set (or with null clear) an overtime factor: the resource's when `activity_id` is null, else that
    /// activity's assignment of the resource.
    SetOvertimeFactor {
        resource_id: String,
        #[serde(deserialize_with = "string_choice")]
        activity_id: Option<String>,
        #[serde(deserialize_with = "string_choice")]
        factor: Option<String>,
    },
    /// Tools > Recalculate Assignment Costs (SCHEDULE-007).
    RecalculateAssignmentCosts { synchronize_overtime_factor: bool },
    /// Set (or with null clear) an assignment's actual overtime hours (RESOURCES-008); priced by its overtime factor.
    SetAssignmentOvertimeHours {
        activity_id: String,
        resource_id: String,
        #[serde(deserialize_with = "string_choice")]
        hours: Option<String>,
    },
    AddResourceAssignment {
        activity_id: String,
        resource_id: String,
        planned_units_hours: String,
        remaining_units_hours: String,
    },
    /// Edit > Assign > Roles: hours by a role with no resource chosen (a role demand; TASKRSRC with a role and no resource).
    AssignRole {
        activity_id: String,
        role_id: String,
        planned_units_hours: String,
        remaining_units_hours: String,
    },
    EditResourceAssignment {
        activity_id: String,
        resource_id: String,
        planned_units_hours: String,
        remaining_units_hours: String,
    },
    RemoveResourceAssignment {
        activity_id: String,
        resource_id: String,
    },
    /// Designate (replacing any other), or with null clear, the activity's primary resource.
    SetPrimaryResource {
        activity_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        resource_id: Option<String>,
    },
    EditFinance {edit:sam_domain::finance::Edit},
    SetResourceCostAccount { activity_id:String, resource_id:String, #[serde(deserialize_with="Option::deserialize")]account_id:Option<String> },
    EditResourceDetails { edit: sam_domain::resource_details::Edit },
    EditResourceDistribution { edit: sam_domain::resource_distribution::Edit },
    AddResource {
        id: String,
        name: String,
        resource_type: ResourceType,
    },
    EditResource {
        id: String,
        name: String,
        resource_type: ResourceType,
    },
    DeleteResource {
        id: String,
    },
    /// Resource Details > General: a new Resource ID (the standard behaviour "You can type a new ID"), carried to every record that
    /// names the resource (renames.rs).
    RenameResource {
        id: String,
        new_id: String,
    },
    AssignResourceCalendar {
        resource_id: String,
        #[serde(deserialize_with = "string_choice")]
        calendar_id: Option<String>,
    },
    ProjectDetails {
        name: String,
        planned_start: String,
        data_date: String,
    },
    SetProjectMustFinishBy { date: Option<String> },
    /// The whole Project Details form: name, dates, status, priority, fiscal start and new-item defaults.
    EditProjectRecord { details: project_record::Details },
    /// Project Details > General: a new Project ID (the standard behaviour "You can type a new unique ID"), carried to every record that
    /// names the project (project_rename.rs). Saving it re-keys the stored project in one transaction.
    RenameProject { new_id: String },
    SetActivityNumbering { numbering: sam_domain::workspace::ActivityNumbering },
    /// Project Details > Settings > Define Critical Activities: these two of the schedule settings, the others as they are.
    SetCriticalActivities { method: String, threshold_hours: i32 },
    AddWbs {
        id: String,
        name: String,
        parent: String,
    },
    EditWbs {
        id: String,
        name: String,
        parent: Option<String>,
    },
    DeleteWbs {
        id: String,
    },
    /// WBS Details > General: a new WBS Code (the standard behaviour "You can type a new code"), carried to every record that names the
    /// element (renames.rs).
    RenameWbsCode {
        id: String,
        new_id: String,
    },
    /// Move a WBS node among its siblings (its sequence number).
    MoveWbs { id: String, direction: sam_domain::wbs::Move },
    /// Copy a WBS branch (optionally with its activities) under `parent` as `id`, one Undo step.
    PasteWbsBranch {
        source: String,
        parent: String,
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        activities: bool,
    },
    /// Merge or Delete WBS Element(s), merge choice (UI-02): child elements and activities move to
    /// the parent in the node's place, then the node is removed. One Undo step.
    MergeWbs { id: String },
    /// Merge or Delete WBS Element(s), delete choice (UI-02): remove a branch that holds no activities.
    DeleteWbsBranch { id: String },
    /// Select WBS Category Value (UI-02): Select (`Some`, an Admin Categories WBS category value) or Clear (`None`)
    /// the WBS element's WBS category value. Native SAM projects only: a project that keeps its file keeps the
    /// file's categories (its XER and XML write-backs do not carry a change).
    SetWbsCategory {
        id: String,
        #[serde(default)]
        value: Option<String>,
    },
    /// WBS Details > General: the element's Status and Anticipated Start / Finish (`sam_domain::wbs_details`).
    /// The standard new-element values (Active, no dates) remove the element's entry. The project's own element takes the
    /// project's Status, so its status stays Active here. A project that keeps its file writes the change into the
    /// file's PROJWBS row (XER) or WBS element (XML) on export.
    SetWbsDetails {
        id: String,
        details: sam_domain::wbs_details::WbsDetails,
    },
    UpsertActivity {
        previous_id: Option<String>,
        id: String,
        name: String,
        wbs: String,
        duration_hours: u32,
    },
    UpsertActivityPrecise {
        previous_id: Option<String>,
        id: String,
        name: String,
        wbs: String,
        duration_hours: Hours,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        activity_type: Option<String>,
    },
    DeleteActivity {
        id: String,
    },
    /// Edit > Dissolve (ACTIVITIES-018): delete the activity and reconnect each predecessor to each successor.
    /// `retain_lag` is the user's Dissolve preference: the new link carries the two lags' sum, else zero.
    DissolveActivity {
        id: String,
        retain_lag: bool,
    },
    ActivityProgress {
        id: String,
        status: String,
        actual_start: Option<String>,
        actual_finish: Option<String>,
        remaining_duration_hours: Hours,
    },
    /// Auto Compute Actuals of one activity (B09 follow-up).
    SetActivityAutoComputeActuals { id: String, enabled: bool },
    /// Activity Leveling Priority of one activity.
    SetActivityLevelingPriority { id: String, priority: sam_domain::schedule::LevelingPriority },
    /// Percent Complete Type and Physical % Complete of one activity (PCT-COMPLETE-TYPES, B34).
    SetActivityPercentComplete {
        id: String,
        percent_complete_type: String,
        #[serde(default)]
        physical_percent_complete: Option<String>,
    },
    AssignedActivityProgress {
        id: String,
        status: String,
        actual_start: Option<String>,
        actual_finish: Option<String>,
        remaining_duration_hours: Hours,
        assignments: Vec<sam_domain::assignments::AssignmentProgress>,
    },
    /// Suspend/Resume, Expected Finish and Actual Duration entry (PROGRESS-RESIDUAL); rules only.
    ActivityProgressDetails {
        id: String,
        #[serde(default)]
        suspend_date: Option<String>,
        #[serde(default)]
        resume_date: Option<String>,
        #[serde(default)]
        expected_finish: Option<String>,
        #[serde(default)]
        actual_duration_hours: Option<Hours>,
    },
    RepairActivityProgress {
        id: String,
        status: String,
        actual_start: Option<String>,
        actual_finish: Option<String>,
        remaining_duration_hours: Hours,
    },
    AsLateAsPossible {
        id: String,
        enabled: bool,
    },
    FinishOnOrBefore {
        id: String,
        date: Option<String>,
    },
    StartOnOrBefore {
        id: String,
        date: Option<String>,
    },
    FinishOn {
        id: String,
        date: Option<String>,
    },
    StartOn {
        id: String,
        date: Option<String>,
    },
    MandatoryFinish {
        id: String,
        date: Option<String>,
    },
    /// Primary and optional secondary constraint together on a project using the rules;
    /// a missing primary clears both.
    SetActivityConstraints {
        id: String,
        #[serde(default)]
        primary: Option<ConstraintInput>,
        #[serde(default)]
        secondary: Option<ConstraintInput>,
    },
    MandatoryStart {
        id: String,
        date: Option<String>,
    },
    FinishOnOrAfter {
        id: String,
        date: Option<String>,
    },
    StartOnOrAfter {
        id: String,
        date: Option<String>,
    },
    SetActivityWorkType {
        activity_id: String,
        activity_type: String,
        duration_type: String,
    },
    UpsertTypedActivity {
        previous_id: Option<String>,
        id: String,
        name: String,
        wbs: String,
        duration_hours: u32,
        activity_type: String,
    },
    Link {
        predecessor: String,
        successor: String,
    },
    AddRelationship {
        predecessor: String,
        successor: String,
        #[serde(default = "default_relationship_type")]
        relationship_type: String,
        lag_hours: i32,
    },
    /// Assign Predecessors or Assign Successors with several activities chosen at once (UI-02):
    /// every link is checked before any is added, one Undo step.
    AddRelationships { links: Vec<editing_batches::NewRelationship> },
    /// Rows pasted from a table: new activities with what comes before them, as one change (pasted_rows.rs).
    AddActivities { wbs: String, rows: Vec<editing_batches::NewActivity> },
    SetRelationship {
        predecessor: String,
        successor: String,
        relationship_type: String,
        lag_hours: i32,
    },
    AddRelationshipPrecise {
        predecessor: String,
        successor: String,
        #[serde(default = "default_relationship_type")]
        relationship_type: String,
        lag_hours: SignedHours,
    },
    SetRelationshipPrecise {
        predecessor: String,
        successor: String,
        relationship_type: String,
        lag_hours: SignedHours,
    },
    SetRelationshipLag {
        predecessor: String,
        successor: String,
        lag_hours: i32,
    },
    Unlink {
        predecessor: String,
        successor: String,
    },
    UnlinkActivities {
        activities: Vec<sam_domain::ActivityKey>,
    },
    Settings {
        settings: ScheduleSettings,
    },
    /// Save Schedule Options on their own: no calculation, the last results are kept.
    SaveScheduleOptions {
        settings: ScheduleSettings,
    },
    /// Move a native project to the rules. Reached only through its reviewed Preview and
    /// Commit (`Session::convert_to_compat_rules`); every other route refuses it.
    #[serde(rename = "convert_to_source_rules")]
    ConvertToCompatRules,
    /// Tools > Apply Actuals: bring the planned work up to a new Data Date as progress. Reached
    /// only through its reviewed Preview and Commit (`Session::apply_actuals`); every other
    /// route refuses it.
    ApplyActuals {
        data_date: String,
    },
    /// Tools > Update Progress: Apply Actuals' progress limited to the selected activities (or
    /// all of them when `activity_ids` is absent). Reviewed route only, like Apply Actuals.
    UpdateProgress {
        data_date: String,
        #[serde(default)]
        activity_ids: Option<Vec<String>>,
    },
    WeeklyCalendar {
        working_weekdays: Vec<u32>,
        work_intervals: Vec<[String; 2]>,
        hours_per_day: Hours,
        hours_per_week: Hours,
        hours_per_month: Hours,
        hours_per_year: Hours,
    },
    AddCalendar {
        calendar: Calendar,
    },
    DeleteCalendar {
        id: String,
    },
    AssignActivityCalendar {
        activity_id: String,
        calendar_id: String,
    },
    CalendarUpdate {
        calendar: Calendar,
    },
}
fn validate_editor_duration(kind: &str, duration: Hours) -> Result<()> {
    // The existing upper bound is in whole hours. Round up for the bounds check
    // only so any nonzero milestone still fails and minute durations stay exact.
    // Resource Dependent, Level of Effort and WBS Summary activities carry a duration within a task's bounds (the 25.12 release
    // changes Activity Type among them with the duration kept, row 92); only the milestones are held to zero.
    let kind = if matches!(kind, "resource_dependent" | "level_of_effort" | "wbs_summary") { "task_dependent" } else { kind };
    sam_engine::validate_activity_duration(kind, duration.minutes().div_ceil(60))
}

/// The activity type a typed duration asks for, when it is another than the activity has: 0 makes a task a milestone, as in
/// Microsoft Project, and a length of time makes a milestone a task again. SAM holds no task of 0 and no milestone with a
/// duration, so either was refused before. A milestone that something leads to is reached (a finish), another one begins.
pub fn type_for_duration(doc: &ProjectDocument, activity: &Activity, duration: Hours) -> Option<String> {
    match (activity.activity_type.as_str(), duration.minutes() == 0) {
        ("task_dependent", true) => Some(if doc.input.relationships.iter().any(|r| r.successor == activity.id) { "finish_milestone" } else { "start_milestone" }.to_owned()),
        ("start_milestone" | "finish_milestone", false) => Some("task_dependent".to_owned()),
        _ => None,
    }
}

fn prepare_activity_type(
    doc: &mut ProjectDocument,
    previous_id: Option<&str>,
    activity_type: &str,
    duration: Hours,
) -> Result<()> {
    validate_editor_duration(activity_type, duration)?;
    if let Some(old) = previous_id {
        let a = doc
.input
.activities
.iter()
.find(|a| a.id == old)
.ok_or("Unknown activity")?;
        // Row 92 (the 25.12 release behaviour): changes Activity Type among Task Dependent, Resource Dependent, Level of Effort,
        // WBS Summary and the milestones, so each is a valid original here.
        if !matches!(
            a.activity_type.as_str(),
            "task_dependent" | "resource_dependent" | "level_of_effort" | "wbs_summary" | "start_milestone" | "finish_milestone"
) {
            return Err(
                "Unsupported original activity type retained; conversion is not supported"
.into(),
);
        }
        let to_milestone = matches!(activity_type, "start_milestone" | "finish_milestone");
        let from_milestone = matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone");
        // The standard refusals of a change to a milestone (row 92, exact texts).
        if to_milestone && !from_milestone {
            if !a.resources.is_empty() {
                return Err("Cannot set to Milestone because activity has resources.".into());
            }
            if a.status != "not_started" || a.actual_start.is_some() || a.actual_finish.is_some() {
                return Err("Cannot set to Milestone because activity has actuals.".into());
            }
        }
        if a.activity_type != activity_type
            && a.remaining_duration_hours.is_some()
            && a.status == "not_started"
        {
            return Err(
                "Explicit remaining input retained; activity type changes require reset"
.into(),
);
        }
        // A constraint stays with the activity: The standard behaviour holds constrained milestones (1,188 in its 25.12 exports, e.g. CS_MSO on
        // milestone assignment, and how the standard behaviour carries a started task's actual dates onto a milestone is not captured.
        // expected finish still stops (the standard behaviour holds none on a milestone change: not captured).
        if a.activity_type != activity_type
            && (to_milestone || from_milestone)
            && (a.status != "not_started" || a.actual_start.is_some() || a.actual_finish.is_some() || a.expected_finish.is_some()
                || !a.resources.is_empty())
        {
            return Err("Type conversion requires an unprogressed activity without actual/expected dates or assignments; nothing was removed".into());
        }
        // Change type on the command's candidate document, so legacy milestone
        // duration validation sees the destination type during conversion back.
        let changing = a.activity_type != activity_type;
        let target = doc
.input
.activities
.iter_mut()
.find(|a| a.id == old)
.unwrap();
        target.activity_type = activity_type.to_owned();
        // The Duration Type is kept through every type change except to a milestone, which sets Fixed Duration and
        // Units/Time (SAM's `fixed_duration`) and keeps it when the type is changed back (row 92).
        if changing && to_milestone && !from_milestone {
            target.duration_type = "fixed_duration".into();
        }
    }
    Ok(())
}

/// Durable records kept for Undo (global change applications and threshold removals) and
/// threshold provenance name activities by ID. They follow every move of an activity to a
/// new ID: renumber, cut and paste, and a single ID edit.
pub(crate) fn carry_held_activity_records(doc: &mut ProjectDocument, moved: &BTreeMap<String, String>) -> Result<()> {
    sam_domain::global_change::remap_activity_ids(doc, moved)?;
    sam_domain::thresholds::remap_activity_ids(doc, moved)?;
    sam_domain::subject_udf::remap_activity_ids(doc, moved)?;
    Ok(())
}

/// A single Activity ID edit carries recognized records only: a record the application
/// cannot read may name the activity in a way it cannot follow, so it still refuses.
fn require_recognized_activity_records(doc: &ProjectDocument) -> Result<()> {
    if !doc.activity_notes.is_empty() {
        sam_domain::activity_notebook::edit_document(doc)?;
    }
    if !doc.activity_steps.is_empty() {
        sam_domain::activity_steps::edit_document(doc)?;
    }
    if !doc.activity_code_assignments.is_empty() {
        activity_codes::assignments(doc)?;
    }
    if !(doc.activity_udf_definitions.is_empty() && doc.activity_udf_values.is_empty()) {
        activity_udf::read(doc)?;
    }
    // Unconditional: an unreadable cost account or expense category may name the activity in a
    // way the carry cannot follow, even when no expense exists yet (before 9f20a9fe this ran
    // for every ID edit).
    expenses::require_known_references(doc)?;
    Ok(())
}

/// Deleting an activity does not refuse because Undo records name it. Each such record is
/// invalidated instead, so its Undo refuses as a whole and is never revived by a later
/// activity given the same ID.
pub(crate) fn forget_held_activity_records(doc: &mut ProjectDocument, activity: &str) -> Result<()> {
    sam_domain::global_change::forget_deleted_activity(doc, activity)?;
    sam_domain::thresholds::forget_deleted_activity(doc, activity)?;
    Ok(())
}

fn relationship_index(doc: &ProjectDocument, predecessor: &str, successor: &str) -> Result<Option<usize>> {
    let mut matches = doc.input.relationships.iter().enumerate().filter(|(_, row)| {
        row.predecessor == predecessor && row.successor == successor
    });
    let first = matches.next().map(|(index, _)| index);
    if matches.next().is_some() {
        return Err("Multiple relationships join these activities. The edit must identify one relationship.".into());
    }
    Ok(first)
}

/// An activity as the project's own defaults make it. The caller has checked its ID and, where it names one, its type.
fn new_activity(doc: &ProjectDocument, id: String, wbs: String, duration_hours: Hours, activity_type: Option<String>) -> Result<Activity> {
    let mut activity = task(id, wbs, doc.input.calendar.id.clone(), duration_hours);
    project_record::apply_new_activity_defaults(doc, &mut activity, activity_type.is_some());
    match activity_type {
        None => validate_editor_duration(&activity.activity_type, duration_hours)?,
        Some(kind) => activity.activity_type = kind,
    }
    Ok(activity)
}

fn change(doc: &mut ProjectDocument, command: Command) -> Result<()> {
    match command {
        Command::SaveGlobalChange { rule, replace } => global_change::save_rule(doc, rule, replace)?,
        Command::RemoveGlobalChange { id } => global_change::remove_rule(doc, &id)?,
        Command::ApplyGlobalChange { id, included_rows } => global_change::apply(doc, &id, included_rows.as_deref())?,
        Command::ApplyGlobalChangeSpecification { rule, included_rows } => {
            global_change::apply_specification(doc, rule, included_rows.as_deref())?;
        }
        Command::UndoGlobalChange { application } => global_change::undo(doc, application)?,
        Command::ClearGlobalChangeHistory => global_change::clear_history(doc)?,
        Command::SaveThreshold { threshold, replace } => thresholds::save(doc, threshold, replace)?,
        Command::RemoveThreshold { id } => thresholds::remove(doc, &id)?,
        Command::UndoThresholds => thresholds::undo(doc)?,
        Command::ApplyThresholdCheck { plan } => thresholds::apply_check(doc, plan)?,
        Command::CheckThresholds { .. } => return Err("Threshold checks require a Session".into()),
        Command::Summarize { .. } | Command::ClearSummary => return Err("Summarization requires a Session".into()),
        Command::GlobalNames { changes } => {
            if changes.is_empty() {
                return Err("Select at least one activity".into());
            }
            let mut seen = std::collections::BTreeSet::new();
            for row in &changes {
                if !seen.insert(&row.activity_id) {
                    return Err("An activity appears more than once".into());
                }
                let activity = doc.input.activities.iter().find(|a| a.id == row.activity_id)
.ok_or("Unknown activity")?;
                let old = doc.activity_names.get(&row.activity_id).ok_or("Activity name is unavailable")?;
                if old != &row.old_name {
                    return Err("Activity name changed since the Preview. Preview again".into());
                }
                if row.old_name == row.new_name {
                    return Err("Each selected activity must have a changed name".into());
                }
                let edit = Command::UpsertActivityPrecise {
                    previous_id: Some(row.activity_id.clone()), id: row.activity_id.clone(),
                    name: row.new_name.clone(), wbs: activity.wbs.clone(),
                    duration_hours: activity.duration_hours,
                    activity_type: None,
                };
                change(doc, edit)?;
            }
        }
        Command::SaveCostAccount { account, replace } => {
            cost_accounts::save(doc, account, replace)?
        }
        Command::RemoveCostAccount { id } => cost_accounts::remove(doc, &id)?,
        Command::ReplaceCalendar { id, replacement, resource_ids } => replacement::replace_calendar(doc, &id, &replacement, &resource_ids)?,
        Command::ReplaceCostAccount { id, replacement, resource_ids } => {
            replacement::replace_cost_account(doc, &id, replacement.as_deref(), &resource_ids)?
        }
        Command::ReplaceFundingSource { id, replacement } => replacement::replace_funding_source(doc, &id, replacement.as_deref())?,
        Command::ReplaceRole { id, replacement, resource_ids } => replacement::replace_role(doc, &id, replacement.as_deref(), &resource_ids)?,
        Command::ReplaceActivityRole { activity_id, role_id, replacement, resource_ids } => {
            replacement::replace_activity_role(doc, &activity_id, &role_id, &replacement, &resource_ids)?
        }
        Command::MergeResource { from_resource_id, to_resource_id } => replacement::merge_resource(doc, &from_resource_id, &to_resource_id)?,
        Command::SaveExpenseCategory { category, replace } => {
            expense_categories::save(doc, category, replace)?
        }
        Command::RemoveExpenseCategory { id } => expense_categories::remove(doc, &id)?,
        Command::SaveActivityIntegerField { id, name, replace } => activity_udf::save_definition(doc, id, name, replace, sam_domain::activity_udf::DataType::Integer)?,
        Command::RemoveActivityIntegerField { id } => activity_udf::remove_definition(doc, &id, sam_domain::activity_udf::DataType::Integer)?,
        Command::SetActivityFieldInteger { activity_id, field_id, integer, replace } => activity_udf::set_integer(doc, activity_id, field_id, integer, replace)?,
        Command::ClearActivityFieldInteger { activity_id, field_id } => activity_udf::clear(doc, &activity_id, &field_id, sam_domain::activity_udf::DataType::Integer)?,
        Command::SaveActivityNumberField { id, name, replace } => activity_udf::save_definition(doc, id, name, replace, sam_domain::activity_udf::DataType::Number)?,
        Command::RemoveActivityNumberField { id } => activity_udf::remove_definition(doc, &id, sam_domain::activity_udf::DataType::Number)?,
        Command::SetActivityFieldNumber { activity_id, field_id, number, replace } => activity_udf::set_number(doc, activity_id, field_id, number, replace)?,
        Command::ClearActivityFieldNumber { activity_id, field_id } => activity_udf::clear(doc, &activity_id, &field_id, sam_domain::activity_udf::DataType::Number)?,
        Command::SaveActivityExactField { id, name, replace, data_type } => activity_udf::save_exact_definition(doc, id, name, replace, data_type)?,
        Command::RemoveActivityExactField { id } => activity_udf::remove_exact_definition(doc, &id)?,
        Command::SetActivityFieldExact { activity_id, field_id, value, replace } => activity_udf::set_exact(doc, activity_id, field_id, value, replace)?,
        Command::ClearActivityFieldExact { activity_id, field_id } => activity_udf::clear_exact(doc, &activity_id, &field_id)?,
        Command::SaveActivityIndicatorField { id, name, replace } => activity_udf::save_definition(doc, id, name, replace, sam_domain::activity_udf::DataType::Indicator)?,
        Command::RemoveActivityIndicatorField { id } => activity_udf::remove_definition(doc, &id, sam_domain::activity_udf::DataType::Indicator)?,
        Command::SetActivityFieldIndicator { activity_id, field_id, color, replace } => activity_udf::set_indicator(doc, activity_id, field_id, color, replace)?,
        Command::ClearActivityFieldIndicator { activity_id, field_id } => activity_udf::clear(doc, &activity_id, &field_id, sam_domain::activity_udf::DataType::Indicator)?,
        Command::SaveActivityTextField { id, name, replace } => activity_udf::save_definition(doc, id, name, replace, sam_domain::activity_udf::DataType::Text)?,
        Command::RemoveActivityTextField { id } => activity_udf::remove_definition(doc, &id, sam_domain::activity_udf::DataType::Text)?,
        Command::SetActivityFieldText { activity_id, field_id, text, replace } => activity_udf::set_text(doc, activity_id, field_id, text, replace)?,
        Command::ClearActivityFieldText { activity_id, field_id } => activity_udf::clear(doc, &activity_id, &field_id, sam_domain::activity_udf::DataType::Text)?,
        Command::AssignActivityCode { activity_id, code_id, value_id, replace } => activity_codes::assign(doc, activity_id, code_id, value_id, replace)?,
        Command::ClearActivityCode { activity_id, code_id } => activity_codes::clear(doc, &activity_id, &code_id)?,
        Command::AssignActivityCodeValue { activity_ids, code_id, value_id, workspace_code } => {
            activity_codes::assign_value(doc, &activity_ids, &code_id, &value_id, workspace_code)?
        }
        Command::ClearActivityCodeValue { activity_ids, code_id, value_id } => {
            activity_codes::clear_value(doc, &activity_ids, &code_id, value_id.as_deref())?
        }
        Command::SaveActivityCodeDefinition { id, name, max_length, replace } => activity_codes::save_definition(doc, id, name, max_length, replace)?,
        Command::SaveActivityCodeDirectoryEntry { code, replace } => activity_codes::save_directory_entry(doc, code, replace)?,
        Command::CopyCompanyActivityCode { .. } => {
            return Err("Copy a company activity code through the shared activity-code review.".into());
        }
        Command::RemoveActivityCodeDefinition { id } => activity_codes::remove_definition(doc, &id)?,
        Command::SaveActivityCodeValue { code_id, value, replace } => activity_codes::save_value(doc, &code_id, value, replace)?,
        Command::SetActivityCodeValueParent { code_id, id, parent_id } => activity_codes::set_parent(doc, &code_id, &id, parent_id)?,
        Command::RemoveActivityCodeValue { code_id, id } => activity_codes::remove_value(doc, &code_id, &id)?,
        Command::MoveActivityCodeValue { code_id, id, direction } => activity_codes::move_value(doc, &code_id, &id, direction)?,
        Command::SetActivityCodeSecure { id, secure } => activity_codes::set_secure(doc, &id, secure)?,
        Command::SetActivityCodeValueColor { code_id, id, color } => activity_codes::set_color(doc, &code_id, &id, color)?,
        Command::EditStructureCodes { changes } => structure_codes::apply(doc, changes)?,
        Command::EditSubjectUdfs { changes, revision } => subject_udf::apply(doc, changes, revision)?,
        Command::EditActivityDetails { edit } => activity_details::apply(doc, edit)?,
        Command::PasteActivities { .. } | Command::RenumberActivities { .. } => return Err("Clipboard commands require a Session".into()),
        Command::SaveStep { step, replace } => activity_steps::save(doc, step, replace)?,
        Command::SaveNote { note, replace } => activity_notebook::save(doc, note, replace)?,
        Command::SaveIssue { issue, replace } => project_issues::save(doc, issue, replace)?,
        Command::RemoveIssue { id } => project_issues::remove(doc, &id)?,
        Command::SaveRisk { risk, replace } => risk::save(doc, risk, replace)?,
        Command::RemoveRisk { id } => risk::remove(doc, &id)?,
        Command::SaveRiskMatrix { matrix } => risk::save_matrix(doc, matrix)?,
        Command::TopDown { op } => top_down::apply(doc, op)?,
        Command::RemoveNote { activity_id, topic_id } => activity_notebook::remove(doc, &activity_id, &topic_id)?,
        Command::RemoveStep { activity_id, id } => activity_steps::remove(doc, &activity_id, &id)?,
        Command::MoveStep { activity_id, id, up } => activity_steps::move_step(doc, &activity_id, &id, up)?,
        Command::SaveExpense { expense, replace } => expenses::save(doc, expense, replace)?,
        Command::RemoveExpense { id } => expenses::remove(doc, &id)?,
        Command::SetActivityWorkType {
            activity_id,
            activity_type,
            duration_type,
        } => {
            activity_choices::set_work_type(doc, &activity_id, activity_type, duration_type)?;
        }
        Command::SetResourceCapacity {
            resource_id,
            units_per_hour,
        } => {
            resource_usage::set(doc, &resource_id, units_per_hour)?;
        }
        Command::SetDatedResourceCapacities { resource_id, capacities } => {
            resource_usage::set_dated(doc, &resource_id, capacities)?;
        }
        Command::SetResourceShift { resource_id, shift } => shifts::set(doc, &resource_id, shift)?,
        Command::SetResourceParent { resource_id, parent_id } => {
            require_resource_directory_edit(doc)?;
            let mut staged = doc.resource_directory.clone();
            let resource = staged.iter_mut().find(|r| r.id == resource_id).ok_or("Unknown Resource ID")?;
            resource.parent_id = parent_id;
            sam_domain::workspace::validate_resource_parents(&staged)?;
            doc.resource_directory = staged;
        }
        Command::SetResourceNotes { resource_id, notes } => {
            require_resource_directory_edit(doc)?;
            // An empty note is no note, as the MPX reader keeps it.
            let notes = notes.filter(|text| !text.trim().is_empty());
            if let Some(text) = &notes {
                sam_domain::workspace::check_resource_notes(text)?;
            }
            let resource = doc.resource_directory.iter_mut().find(|r| r.id == resource_id).ok_or("Unknown Resource ID")?;
            if resource.notes == notes {
                return Err("The resource already has these notes; nothing to change".into());
            }
            resource.notes = notes;
        }
        Command::SetResourceGeneral { resource_id, active, employee_id, title, email, office_phone } => {
            require_resource_directory_edit(doc)?;
            let contact = sam_domain::workspace::ResourceContact {
                employee_id: employee_id.trim().to_owned(), title: title.trim().to_owned(),
                email: email.trim().to_owned(), office_phone: office_phone.trim().to_owned(),
            };
            contact.validate()?;
            let resource = doc.resource_directory.iter_mut().find(|r| r.id == resource_id).ok_or("Unknown Resource ID")?;
            let contact = (!contact.is_empty()).then_some(contact);
            // None is an active resource that never stated the flag; keep it that way unless the flag changes.
            let flag = if active && resource.active.is_none() { None } else { Some(active) };
            if resource.contact == contact && resource.active == flag {
                return Err("The resource already has these General fields; nothing to change".into());
            }
            resource.contact = contact;
            resource.active = flag;
        }
        Command::SetResourcePrice { resource_id, price } => {
            costs::set_price(doc, &resource_id, price)?
        }
        Command::SetMspdiResourceRates { resource_id, sheet } =>
            costs::set_mspdi_rates(doc, &resource_id, sheet)?,
        Command::SetDatedResourcePrices {
            resource_id,
            prices,
        } => costs::set_dated_prices(doc, &resource_id, prices)?,
        Command::SetAssignmentActualCost {
            activity_id,
            resource_id,
            cost,
        } => costs::set_actual(doc, &activity_id, &resource_id, cost)?,
        Command::SetAssignmentPricing {
            activity_id,
            resource_id,
            price_type,
            override_price_per_hour,
            rate_role,
        } => costs::set_pricing(doc, &activity_id, &resource_id, price_type, override_price_per_hour, rate_role)?,
        Command::SetOvertimeFactor { resource_id, activity_id, factor } => {
            cost_recalc::set_overtime_factor(doc, &resource_id, activity_id.as_deref(), factor)?;
        }
        Command::SetAssignmentOvertimeHours { activity_id, resource_id, hours } => {
            cost_recalc::set_overtime_hours(doc, &activity_id, &resource_id, hours)?;
        }
        Command::RecalculateAssignmentCosts { synchronize_overtime_factor } => {
            // A retained file keeps its own overtime factors; its assignments are re-priced when it is exported.
            if doc.source_xer.is_none() {
                cost_recalc::recalculate(doc, synchronize_overtime_factor)?;
            }
            // A retained file's dated-rate assignments are priced on their scheduled and actual dates from now on, each
            // price the one in force at the start.
            doc.assignment_pricing = Some(sam_domain::workspace::AssignmentPricing { on_schedule: true, rates_written: true, frozen: std::collections::BTreeMap::new(), apply_actuals_date: doc.assignment_pricing.as_ref().and_then(|p| p.apply_actuals_date.clone()), progress_data_date: doc.assignment_pricing.as_ref().and_then(|p| p.progress_data_date.clone()), finished_expenses: doc.assignment_pricing.as_ref().map(|p| p.finished_expenses.clone()).unwrap_or_default() });
        }
        Command::EditAssignmentWithPreferences { edit } => {
            assignment_preferences::apply(doc, edit)?;
        }
        Command::SetAssignmentFixedRate {
            activity_id,
            resource_id,
            units_per_hour,
        } => {
            assignments::set_fixed_rate(doc, &activity_id, &resource_id, units_per_hour)?;
        }
        Command::SetAssignmentDriving { activity_id, resource_id, drives_activity } => {
            assignments::set_driving(doc, &activity_id, &resource_id, drives_activity)?;
        }
        Command::AddResourceAssignment {
            activity_id,
            resource_id,
            planned_units_hours,
            remaining_units_hours,
        } => {
            assignments::upsert(
                doc,
                &activity_id,
                resource_id,
                planned_units_hours,
                remaining_units_hours,
                false,
)?;
        }
        Command::AssignRole { activity_id, role_id, planned_units_hours, remaining_units_hours } => {
            resource_details::apply(doc, sam_domain::resource_details::Edit::Save {
                record: sam_domain::resource_details::Record::RoleDemand {
                    activity_id, role_id, planned_hours: planned_units_hours, remaining_hours: remaining_units_hours,
                    minimum_proficiency: None, actual_hours: None, actual_cost: None, actual_start: None, actual_finish: None,
                },
                replace: false,
            })?;
        }
        Command::EditResourceAssignment {
            activity_id,
            resource_id,
            planned_units_hours,
            remaining_units_hours,
        } => {
            assignments::upsert(
                doc,
                &activity_id,
                resource_id,
                planned_units_hours,
                remaining_units_hours,
                true,
)?;
        }
        Command::RemoveResourceAssignment {
            activity_id,
            resource_id,
        } => {
            require_assignment_edit(doc, &activity_id)?;
            let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
            let index = a
.resources
.iter()
.position(|v| {
                    sam_domain::assignments::ResourceAssignment::read(v)
.is_ok_and(|r| r.resource_id == resource_id)
                })
.ok_or("Resource is not assigned to this activity")?;
            a.resources.remove(index);
        }
        Command::SetPrimaryResource { activity_id, resource_id } => {
            primary_resource::set(doc, &activity_id, resource_id.as_deref())?;
        }
        Command::EditFinance {edit} => {
            // Financial calendars, periods and stored period performance are separate from the retained source's
            // own tables, so an imported project keeps them (the export adds FINTMPL, FINDATES, TASKFIN, TRSRCFIN).
            let period_edit = {
                use sam_domain::finance::{Edit, Record};
                match &edit {
                    Edit::StorePeriod { .. } => true,
                    Edit::Save { record, .. } => matches!(record, Record::Calendar { .. } | Record::Period { .. } | Record::PeriodPerformance { .. }),
                    Edit::Remove { key } => key.starts_with("calendar:") || key.starts_with("period:") || key.starts_with("performance:"),
                }
            };
            if !(period_edit && doc.source_xer.is_some()) {
                costs::require_edit(doc)?;
            }
            sam_domain::finance::validate(doc)?;
            let mut rows=sam_domain::finance::read(doc)?;
            finance_network::require_history_edit(&rows, &edit)?;
            match edit {
                sam_domain::finance::Edit::Save{mut record,replace}=>{if matches!(record,sam_domain::finance::Record::Calendar{default:true,..}){let own=record.key();for r in rows.iter_mut(){if r.key()!=own{if let sam_domain::finance::Record::Calendar{default,..}=r{*default=false;}}}}let index=rows.iter().position(|r|r.key()==record.key());if index.is_some()!=replace{return Err("Choose a new finance identity or explicitly replace an existing key".into());}if let Some(i)=index{rows[i]=record;}else{rows.push(record);}},
                sam_domain::finance::Edit::StorePeriod{period_id,replace,figures}=>{let record=sam_engine::store_period_performance(doc,&rows,&period_id,figures.as_ref())?;let index=rows.iter().position(|r|r.key()==record.key());if index.is_some()!=replace{return Err("Choose a new period to store or explicitly replace an already stored period".into());}if let Some(i)=index{rows[i]=record;}else{rows.push(record);}},
                sam_domain::finance::Edit::Remove{key}=>{let index=rows.iter().position(|r|r.key()==key).ok_or("Unknown finance record key")?;rows.remove(index);if let Some(period)=key.strip_prefix("period:"){let held=format!("performance:{period}");rows.retain(|r|r.key()!=held);}},
            }
            doc.finance=rows.iter().map(serde_json::to_value).collect::<std::result::Result<_,_>>().map_err(|e|e.to_string())?;
        },
        Command::SetResourceCostAccount { activity_id,resource_id,account_id } => {
            expenses::require_edit(doc)?;
            sam_domain::resource_cost_accounts::read(doc)?;
            let position=doc.resource_cost_accounts.iter().position(|v|v["activity_id"]==activity_id&&v["resource_id"]==resource_id);
            if let Some(index)=position {doc.resource_cost_accounts.remove(index);}
            if let Some(account_id)=account_id {doc.resource_cost_accounts.push(serde_json::json!({"kind":"sam_resource_cost_account_v1","activity_id":activity_id,"resource_id":resource_id,"account_id":account_id}));}
            else if position.is_none(){return Err("Resource assignment has no cost account to clear".into());}
        },
        Command::EditResourceDetails { edit } => resource_details::apply(doc, edit)?,
        Command::EditResourceDistribution { edit } => resource_distribution::apply(doc, edit)?,
        Command::AddResource {
            id,
            name,
            resource_type,
        } => {
            require_resource_directory_edit(doc)?;
            if doc.resource_directory.iter().any(|r| r.id == id) {
                return Err("Resource ID already exists".into());
            }
            doc.resource_directory.push(LocalResource {
                contact: None,
                active: None,
                dated_capacities: vec![],
                capacity_units_per_hour: None,
                flat_price_per_hour: None,
                dated_prices: vec![],
                mspdi_rates: None,
                overtime_factor: None,
                shift: None,
                parent_id: None,
                id,
                name,
                resource_type,
                calendar_id: None,
                notes: None,
            });
        }
        Command::EditResource {
            id,
            name,
            resource_type,
        } => {
            require_resource_directory_edit(doc)?;
            let row = doc
.resource_directory
.iter_mut()
.find(|r| r.id == id)
.ok_or("Unknown Resource ID")?;
            row.name = name;
            row.resource_type = resource_type;
        }
        Command::AssignResourceCalendar {
            resource_id,
            calendar_id,
        } => {
            require_resource_directory_edit(doc)?;
            let row = doc
.resource_directory
.iter_mut()
.find(|r| r.id == resource_id)
.ok_or("Unknown Resource ID")?;
            row.calendar_id = calendar_id;
            // Full document validation below checks type and reference atomically.
        }
        Command::DeleteResource { id } => {
            sam_domain::resource_details::require_resource_unreferenced(doc, &id)?;
            sam_domain::structure_codes::require_resource_unreferenced(doc, &id)?;
            sam_domain::subject_udf::require_resource_unreferenced(doc, &id)?;
            require_resource_directory_edit(doc)?;
            if assignments::referenced(doc, &id) {
                return Err(
                    "Remove this resource's activity assignments before deleting it".into(),
);
            }
            if let Some(child) = doc.resource_directory.iter().find(|r| r.parent_id.as_deref() == Some(id.as_str())) {
                return Err(format!("Resource {} sits under this resource; move it to another parent before deleting this one", child.id));
            }
            let index = doc
.resource_directory
.iter()
.position(|r| r.id == id)
.ok_or("Unknown Resource ID")?;
            doc.resource_directory.remove(index);
        }
        Command::ProjectDetails {
            name,
            planned_start,
            data_date,
        } => {
            if let Some(root) = doc.input.wbs.iter().find(|w| w.parent.is_none()) {
                doc.wbs_names.insert(root.id.clone(), name.clone());
            }
            // The standard behaviour does not take a blank Planned Start or Data Date from an edit (F37-1); a project imported with both blank
            // keeps them blank until the planner types real dates, and the edit may leave them as they are.
            let unchanged_blank = planned_start.trim().is_empty() && data_date.trim().is_empty()
                && doc.input.project.planned_start.trim().is_empty() && doc.input.project.data_date.trim().is_empty();
            if !unchanged_blank && (planned_start.trim().is_empty() || data_date.trim().is_empty()) {
                return Err("Planned Start and Data Date cannot be blank".into());
            }
            doc.name = name;
            doc.input.project.planned_start = planned_start;
            doc.input.project.data_date = data_date;
        }
        Command::EditProjectRecord { details } => project_record::apply(doc, details)?,
        Command::SetProjectMustFinishBy { date } => {
            doc.input.project.must_finish_by = date;
        }
        Command::SetActivityNumbering { numbering } => {
            numbering.validated_parts()?;
            doc.activity_numbering = Some(numbering);
        }
        Command::SetCriticalActivities { method, threshold_hours } => {
            let settings = ScheduleSettings { critical_method: method, critical_threshold_hours: threshold_hours, ..doc.settings.clone() };
            schedule_options::admit(&settings, &doc.settings, &doc.input.project.id)?;
            doc.settings = settings;
        }
        Command::AddWbs { id, name, parent } => {
            if doc.wbs_names.contains_key(&id) {
                return Err("WBS ID already exists".into());
            }
            doc.input.wbs.push(Wbs {
                id: id.clone(),
                parent: Some(parent),
            });
            doc.wbs_names.insert(id, name);
        }
        Command::EditWbs { id, name, parent } => {
            let w = doc
.input
.wbs
.iter_mut()
.find(|w| w.id == id)
.ok_or("Unknown WBS")?;
            if w.parent.is_none() != parent.is_none() {
                return Err("The project root cannot be changed".into());
            }
            if w.parent.is_none() {
                doc.name = name.clone();
            }
            w.parent = parent;
            doc.wbs_names.insert(id, name);
        }
        Command::MoveWbs { id, direction } => {
            sam_domain::wbs::move_node(&mut doc.input.wbs, &id, direction)?;
        }
        Command::PasteWbsBranch { .. } => return Err("Pasting a WBS branch requires a Session".into()),
        Command::DeleteWbs { id } => {
            let w = doc
.input
.wbs
.iter()
.find(|w| w.id == id)
.ok_or("Unknown WBS")?;
            if w.parent.is_none()
                || doc.input.wbs.iter().any(|w| w.parent.as_ref() == Some(&id))
                || doc.input.activities.iter().any(|a| a.wbs == id)
            {
                return Err("Only an empty, non-root WBS can be deleted".into());
            }
            sam_domain::subject_udf::require_wbs_unreferenced(doc, &id)?;
            doc.input.wbs.retain(|w| w.id != id);
            doc.wbs_names.remove(&id);
            // The element's WBS category value goes with it (UI-02), and its status and anticipated dates.
            doc.wbs_categories.remove(&id);
            sam_domain::wbs_details::remove(doc, &id);
            doc.wbs_source_codes.remove(&id);
        }
        Command::MergeWbs { id } => editing_batches::merge_wbs(doc, &id)?,
        Command::RenameWbsCode { id, new_id } => renames::rename_wbs(doc, &id, &new_id)?,
        Command::RenameResource { id, new_id } => renames::rename_resource(doc, &id, &new_id)?,
        // The Project ID keys baselines, saved results and Level settings beside the document: the Session runs it on
        // the whole state (Session::rename_project).
        Command::RenameProject { .. } => return Err("A new Project ID is applied to the whole project through the session.".into()),
        Command::DeleteWbsBranch { id } => editing_batches::delete_wbs_branch(doc, &id)?,
        Command::SetWbsCategory { id, value } => {
            sam_domain::wbs_category::set(doc, &id, value.as_deref())?;
        }
        Command::SetWbsDetails { id, details } => {
            // change does not name keep what the file has (`sam_domain::wbs_details` module note).
            if doc.wbs_details.is_none() && doc.source_xer.is_some() {
                doc.wbs_details = Some(sam_exchange::wbs_details_source::retained(doc)?);
            }
            sam_domain::wbs_details::set(doc, &id, details)?;
        }
        Command::UpsertActivity {
            previous_id, id, name, wbs, duration_hours,
        } => change(doc, Command::UpsertActivityPrecise {
            previous_id, id, name, wbs, duration_hours: Hours::from_whole(duration_hours),
            activity_type: None,
        })?,
        Command::UpsertTypedActivity {
            previous_id, id, name, wbs, duration_hours, activity_type,
        } => change(doc, Command::UpsertActivityPrecise {
            previous_id, id, name, wbs, duration_hours: Hours::from_whole(duration_hours),
            activity_type: Some(activity_type),
        })?,
        Command::UpsertActivityPrecise {
            previous_id,
            id,
            name,
            wbs,
            duration_hours,
            activity_type,
        } => {
            if let Some(kind) = activity_type.as_deref() {
                prepare_activity_type(doc, previous_id.as_deref(), kind, duration_hours)?;
            }
            if doc
.input
.activities
.iter()
.any(|a| a.id.eq_ignore_ascii_case(&id) && previous_id.as_ref() != Some(&a.id))
            {
                return Err("Activity ID already exists (ignoring ASCII letter case)".into());
            }
            if let Some(old) = previous_id {
                let current = doc
.input
.activities
.iter()
.find(|a| a.id == old)
.ok_or("Unknown activity")?;
                if current.activity_type == "resource_dependent" {
                    if id != old || duration_hours != current.duration_hours {
                        return Err("Resource Dependent editing supports name and WBS; ID and duration are retained".into());
                    }
                }
                let assignment_updates = assignments::duration_edit(doc, current, duration_hours)?;
                if old != id {
                    require_recognized_activity_records(doc)?;
                    activity_clipboard::carry_keyed_records(doc, &BTreeMap::from([(old.clone(), id.clone())]))?;
                }
                let original = if let Some(original) = doc.activity_source_codes.get(&old) {
                    Some(original.clone())
                } else if old != id
                    && doc.source_xer.is_some()
                    && !doc.activity_source_codes.values().any(|code| code == &old)
                    && source_report(doc)?.identity_maps["TASK"]
.values()
.any(|code| code == &old)
                {
                    Some(old.clone())
                } else {
                    None
                };
                let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == old)
.ok_or("Unknown activity")?;
                if matches!(
                    a.activity_type.as_str(),
                    "start_milestone" | "finish_milestone"
) {
                    validate_editor_duration(&a.activity_type, duration_hours)?;
                }
                if a.status != "not_started" && a.duration_hours != duration_hours {
                    return Err("Original duration is retained on progressed activities; edit Remaining in Status".into());
                }
                if a.remaining_duration_hours.is_some() && a.status == "not_started" {
                    // A name-only edit leaves all retained scheduling inputs alone.
                    if doc.source_xer.is_some() && (id != old || duration_hours != a.duration_hours || wbs != a.wbs || activity_type.is_some()) {
                        return Err("Explicit remaining input retained. Only the activity name can change here.".into());
                    }
                    if id != old || duration_hours != a.duration_hours {
                        return Err("Explicit remaining input retained; local name and WBS edits preserve it, but ID and duration changes require reset".into());
                    }
                }
                a.id = id.clone();
                a.wbs = wbs;
                a.duration_hours = duration_hours;
                if let Some(rows) = assignment_updates {
                    a.resources = rows;
                }
                doc.activity_names.remove(&old);
                if old != id {
                    if let Some(finish) = doc.activity_planned_finishes.remove(&old) {
                        doc.activity_planned_finishes.insert(id.clone(), finish);
                    }
                    doc.activity_source_codes.remove(&old);
                    if let Some(guid) = doc.activity_guids.remove(&old) {
                        doc.activity_guids.insert(id.clone(), guid);
                    }
                    if let Some(original) = original.filter(|original| original != &id) {
                        doc.activity_source_codes.insert(id.clone(), original);
                    }
                }
                for r in &mut doc.input.relationships {
                    if r.predecessor == old {
                        r.predecessor = id.clone();
                    }
                    if r.successor == old {
                        r.successor = id.clone();
                    }
                }
            } else {
                doc.input.activities.push(new_activity(doc, id.clone(), wbs, duration_hours, activity_type)?);
            }
            doc.activity_names.insert(id, name);
        }
        Command::AsLateAsPossible { id, enabled } => {
            let constraint = enabled.then(|| compat_constraints::ConstraintInput {
                kind: "as_late_as_possible".into(),
                date: None,
                description: None,
            });
            compat_constraints::set_activity_constraints(doc, &id, constraint.as_ref(), None)?;
        }
        Command::StartOnOrAfter { id, date } => {
            compat_constraints::set_primary(doc, &id, date, "sam_start_on_or_after_v1")?
        }
        Command::FinishOnOrBefore { id, date } => {
            compat_constraints::set_primary(doc, &id, date, "sam_finish_on_or_before_v1")?
        }
        Command::StartOnOrBefore { id, date } => {
            compat_constraints::set_primary(doc, &id, date, "sam_start_on_or_before_v1")?
        }
        Command::FinishOn { id, date } => compat_constraints::set_primary(doc, &id, date, "sam_finish_on_v1")?,
        Command::StartOn { id, date } => compat_constraints::set_primary(doc, &id, date, "sam_start_on_v1")?,
        Command::SetActivityConstraints { id, primary, secondary } => {
            compat_constraints::set_activity_constraints(doc, &id, primary.as_ref(), secondary.as_ref())?
        }
        Command::MandatoryFinish { id, date } => {
            compat_constraints::set_primary(doc, &id, date, "sam_mandatory_finish_v1")?
        }
        Command::MandatoryStart { id, date } => {
            compat_constraints::set_primary(doc, &id, date, "sam_mandatory_start_v1")?
        }
        Command::FinishOnOrAfter { id, date } => {
            compat_constraints::set_primary(doc, &id, date, "sam_finish_on_or_after_v1")?
        }
        Command::AssignedActivityProgress {
            id,
            status,
            actual_start,
            actual_finish,
            remaining_duration_hours,
            assignments,
        } => {
            let completed = status == "completed";
            // An activity whose only resources are Material is progressed on this reviewed route with no hour
            // assignments (RES-MATERIAL-2; the plain route cannot change resource-owned quantities).
            let material_only = assignments.is_empty()
                && doc.input.activities.iter().any(|a| a.id == id && a.resources.is_empty())
                && crate::resource_details::holds_material(doc, &id)?;
            if material_only {
                change(doc, Command::ActivityProgress { id: id.clone(), status, actual_start, actual_finish, remaining_duration_hours })?;
            } else {
                assignments::set_progress(
                    doc,
                    &id,
                    status,
                    actual_start,
                    actual_finish,
                    remaining_duration_hours,
                    assignments,
)?;
            }
            // RES-MATERIAL-2: on the reviewed route a finished activity's Material quantities become fully actual.
            // The plain Activity Progress route leaves them as entered and the report warns, as before.
            if completed {
                crate::resource_details::finish_material(doc, &id)?;
            }
        }
        Command::SetActivityAutoComputeActuals { id, enabled } => {
            let a = doc.input.activities.iter_mut().find(|a| a.id == id).ok_or_else(|| format!("Unknown activity {id}: this project has no activity with that Activity ID. Check the ID against the activity list."))?;
            a.auto_compute_actuals = enabled;
        }
        Command::SetActivityLevelingPriority { id, priority } => {
            let a = doc.input.activities.iter_mut().find(|a| a.id == id).ok_or_else(|| format!("Unknown activity {id}: this project has no activity with that Activity ID. Check the ID against the activity list."))?;
            a.leveling_priority = priority;
        }
        Command::SetActivityPercentComplete { id, percent_complete_type, physical_percent_complete } => {
            sam_domain::percent_complete::validate_type(&percent_complete_type)?;
            if let Some(value) = &physical_percent_complete {
                sam_domain::percent_complete::validate_physical(value)?;
            }
            let a = doc.input.activities.iter_mut().find(|a| a.id == id).ok_or_else(|| format!("Unknown activity {id}: this project has no activity with that Activity ID. Check the ID against the activity list."))?;
            a.percent_complete_type = percent_complete_type;
            a.physical_percent_complete = physical_percent_complete.filter(|v| !sam_domain::assignments::zero_hours(v));
        }
        Command::ActivityProgressDetails { id, suspend_date, resume_date, expected_finish, actual_duration_hours } => {
            progress_residual::apply(doc, &id, suspend_date.as_deref(), resume_date.as_deref(), expected_finish.as_deref(), actual_duration_hours)?;
        }
        Command::RepairActivityProgress {
            id,
            status,
            actual_start,
            actual_finish,
            remaining_duration_hours,
        } => {
            change(
                doc,
                Command::ActivityProgress {
                    id,
                    status,
                    actual_start,
                    actual_finish,
                    remaining_duration_hours,
                },
)?;
        }
        Command::ActivityProgress {
            id,
            status,
            actual_start,
            actual_finish,
            remaining_duration_hours,
        } => {
            // Auto Compute Actuals (B09 follow-up): an activity with assignments and the switch on takes the
            // progress entered for it, and its assignments' units follow its duration % complete.
            if let Some(rows) = assignments::auto_computed(doc, &id, &status, remaining_duration_hours)? {
                return assignments::set_progress(doc, &id, status, actual_start, actual_finish, remaining_duration_hours, rows);
            }
            let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == id)
.ok_or("Unknown activity")?;
            sam_engine::validate_progress_edit_for(a, true)?;
            let old_remaining = i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes());
            let (before_status, before_finish) = (a.status.clone(), a.actual_finish.clone());
            a.status = status;
            a.actual_start = actual_start;
            a.actual_finish = actual_finish;
            a.remaining_duration_hours = Some(remaining_duration_hours);
            sam_engine::validate_progress_for(a, &doc.input.project.data_date, true)?;
            // Reset hook (a Resume Date belongs to In Progress only) plus the Suspend/Expected checks.
            progress_residual::reconcile_status(a, &doc.input.project.data_date, true)?;
            // The assignments follow a Remaining Duration edit by the activity's duration type (rdalap2 fix round).
            assignments::remaining_duration_edit(a, old_remaining)?;
            // R25-RESPROG: the assignments' actual dates and remaining units follow the activity's progress.
            assignments::follow_activity_progress(a, &before_status, before_finish.as_deref(), true)?;
            // Canonical reset preserves the byte-compatible old input representation.
            if a.status == "not_started" {
                a.remaining_duration_hours = None;
            }
        }
        Command::DeleteActivity { id } => {
            sam_domain::project_issues::require_followable_links(doc, true)?;
            sam_domain::risk::require_followable_links(doc, true)?;
            sam_domain::thresholds::require_unreferenced(doc, &id)?;
            activity_steps::require_unreferenced(doc, &id)?;
            sam_domain::activity_details::require_unreferenced(doc, &id)?;
            // N19: the activity's constraint descriptions go with it (a reviewed delete holds their family).
            constraint_descriptions::forget(doc, &id);
            sam_domain::resource_details::require_activity_unreferenced(doc, &id)?;
            activity_notebook::require_unreferenced(doc, &id)?;
            activity_codes::require_unreferenced(doc, &id)?;
            activity_udf::require_unreferenced(doc, &id)?;
            sam_domain::project_issues::require_activity_unlinked(doc, &id)?;
            sam_domain::risk::require_activity_unlinked(doc, &id)?;
            expenses::require_activity_delete(doc, &id)?;
            if doc
.input
.activities
.iter()
.any(|a| a.id == id && !a.resources.is_empty())
            {
                return Err("Remove this activity's resource assignments before deleting it; retained unknown assignments cannot be discarded".into());
            }
            if doc.activity_names.remove(&id).is_none() {
                return Err("Unknown activity".into());
            }
            doc.input.activities.retain(|a| a.id != id);
            doc.activity_source_codes.remove(&id);
            doc.activity_guids.remove(&id);
            doc.activity_planned_finishes.remove(&id);
            doc.input
.relationships
.retain(|r| r.predecessor != id && r.successor != id);
            forget_held_activity_records(doc, &id)?;
        }
        Command::DissolveActivity { id, retain_lag } => {
            let made = dissolve::reconnections(doc, &id, retain_lag)?;
            change(doc, Command::DeleteActivity { id })?;
            doc.input.relationships.extend(made);
        }
        Command::Link {
            predecessor,
            successor,
        } => change(doc, Command::AddRelationshipPrecise {
            predecessor,
            successor,
            relationship_type: default_relationship_type(),
            lag_hours: SignedHours::ZERO,
        })?,
        Command::AddRelationship { predecessor, successor, relationship_type, lag_hours } => {
            sam_engine::validate_lag(lag_hours)?;
            change(doc, Command::AddRelationshipPrecise { predecessor, successor, relationship_type,
                lag_hours: SignedHours::from_whole(lag_hours) })?;
        }
        Command::AddRelationships { links } => editing_batches::add_relationships(doc, links)?,
        Command::AddActivities { wbs, rows } => editing_batches::add_activities(doc, &wbs, rows)?,
        Command::SetRelationship { predecessor, successor, relationship_type, lag_hours } => {
            sam_engine::validate_lag(lag_hours)?;
            change(doc, Command::SetRelationshipPrecise { predecessor, successor, relationship_type,
                lag_hours: SignedHours::from_whole(lag_hours) })?;
        }
        Command::AddRelationshipPrecise { predecessor, successor, relationship_type, lag_hours } => {
            validate_editor_lag(doc, lag_hours)?;
            sam_engine::validate_relationship_type(&relationship_type)?;
            if relationship_index(doc, &predecessor, &successor)?.is_some() {
                return Err("Duplicate relationship".into());
            }
            doc.input.relationships.push(Relationship { predecessor, successor, relationship_type, lag_hours });
        }
        Command::SetRelationshipPrecise { predecessor, successor, relationship_type, lag_hours } => {
            validate_editor_lag(doc, lag_hours)?;
            sam_engine::validate_relationship_type(&relationship_type)?;
            let index = relationship_index(doc, &predecessor, &successor)?.ok_or("Unknown relationship")?;
            let r = &mut doc.input.relationships[index];
            sam_engine::validate_relationship_type(&r.relationship_type)?;
            r.relationship_type = relationship_type;
            r.lag_hours = lag_hours;
        }
        Command::SetRelationshipLag { predecessor, successor, lag_hours } => {
            sam_engine::validate_lag(lag_hours)?;
            let index = relationship_index(doc, &predecessor, &successor)?.ok_or("Unknown relationship")?;
            let relationship_type = doc.input.relationships[index].relationship_type.clone();
            change(doc, Command::SetRelationshipPrecise { predecessor, successor, relationship_type,
                lag_hours: SignedHours::from_whole(lag_hours) })?;
        }
        Command::Unlink {
            predecessor,
            successor,
        } => {
            let index = relationship_index(doc, &predecessor, &successor)?.ok_or("Unknown relationship")?;
            doc.input.relationships.remove(index);
        }
        Command::UnlinkActivities { activities } => {
            let project = &doc.input.project.id;
            let selected: BTreeSet<_> = activities.iter().map(|key| key.activity.as_str()).collect();
            if activities.iter().any(|key| &key.project != project) {
                return Err("Unlink Activities across projects requires a reviewed group edit.".into());
            }
            let known: BTreeSet<_> = doc.input.activities.iter().map(|activity| activity.id.as_str()).collect();
            if let Some(id) = selected.difference(&known).next() {
                return Err(format!("Unknown activity {id} in project {project}."));
            }
            doc.input.relationships.retain(|link| {
                !(selected.contains(link.predecessor.as_str()) && selected.contains(link.successor.as_str()))
            });
        }
        Command::Settings { settings } => {
            schedule_options::admit(&settings, &doc.settings, &doc.input.project.id)?;
            doc.settings = settings;
        }
        Command::ApplyActuals { .. } => {
            return Err("Apply Actuals is its own reviewed change: use preview-network and commit-network with an apply_actuals change (or Tools > Apply Actuals). Nothing was changed.".into());
        }
        Command::UpdateProgress { .. } => {
            return Err("Update Progress is its own reviewed change: use preview-network and commit-network with an update_progress change (or Tools > Update Progress). Nothing was changed.".into());
        }
        Command::ConvertToCompatRules => {
            // Reached only with the reviewed route's authority (`Session::convert_to_compat_rules`);
            // a generic route holds none and is refused before this point.
            if doc.settings.calculation_rules.is_some() || doc.source_xer.is_some() || doc.original_source_xer.is_some() {
                return Err("Only a project made in SAM on its own rules moves to the source rules. Nothing was changed.".into());
            }
            doc.settings = compat_conversion::converted_settings(&doc.settings);
            doc.settings.default_project.clone_from(&doc.input.project.id);
            doc.native_compat = Some(sam_domain::workspace::NativeCompat::Converted);
        }
        Command::SaveScheduleOptions { settings } => {
            schedule_options::admit(&settings, &doc.settings, &doc.input.project.id)?;
            doc.settings = settings;
            validate(doc)?;
        }
        Command::AddCalendar { calendar } => {
            if calendar
.exceptions
.iter()
.any(|v| sam_domain::schedule::DatedCalendarOverride::read(v).is_err())
            {
                return Err("Cannot add calendar with unrecognized exception records. Copy only recognized dated overrides; keep the original calendar and source unchanged".into());
            }
            if doc.input.calendar_by_id(&calendar.id).is_some() {
                return Err("Duplicate Calendar ID".into());
            }
            validation::validate_calendar_edit(&calendar)?;
            doc.input.additional_calendars.push(calendar);
        }
        Command::DeleteCalendar { id } => {
            if id == doc.input.calendar.id {
                return Err("The default project calendar cannot be deleted".into());
            }
            if doc.input.activities.iter().any(|a| a.calendar == id) {
                return Err(
                    "Calendar is assigned to activities; reassign them before deletion".into(),
);
            }
            if doc
.resource_directory
.iter()
.any(|r| r.calendar_id.as_deref() == Some(&id))
            {
                return Err(
                    "Calendar is assigned to resources; clear or reassign them before deletion"
.into(),
);
            }
            let based = sam_domain::calendars::dependents(&doc.input, &id);
            if !based.is_empty() {
                return Err(format!(
                    "Calendar {id:?} is the base of {}; change or delete those calendars first",
                    based.join(", ")
));
            }
            let i = doc
.input
.additional_calendars
.iter()
.position(|c| c.id == id)
.ok_or("Unknown Calendar ID")?;
            if doc.input.additional_calendars[i]
.exceptions
.iter()
.any(|v| sam_domain::schedule::DatedCalendarOverride::read(v).is_err())
            {
                return Err("Unrecognized calendar exceptions cannot be deleted".into());
            }
            doc.input.additional_calendars.remove(i);
        }
        Command::AssignActivityCalendar {
            activity_id,
            calendar_id,
        } => {
            if doc.input.calendar_by_id(&calendar_id).is_none() {
                return Err("Unknown Calendar ID".into());
            }
            let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
            a.calendar = calendar_id;
        }
        Command::CalendarUpdate { calendar } => {
            use sam_domain::schedule::DatedCalendarOverride;
            let before = doc
.input
.calendar_by_id(&calendar.id)
.ok_or("Calendar identity cannot change; add a new calendar explicitly")?;
            let opaque = |cal: &Calendar| -> Vec<serde_json::Value> {
                cal.exceptions
.iter()
.filter(|v| DatedCalendarOverride::read(v).is_err())
.cloned()
.collect()
            };
            if opaque(before) != opaque(&calendar) {
                return Err("Unrecognized calendar exceptions must remain unchanged".into());
            }
            // Validate local overrides without interpreting or discarding retained opaque data.
            let mut known = calendar.clone();
            known
.exceptions
.retain(|v| DatedCalendarOverride::read(v).is_ok());
            validation::validate_calendar_edit(&known)?;
            if doc.input.calendar.id == calendar.id {
                doc.input.calendar = calendar;
            } else {
                let target = doc
.input
.additional_calendars
.iter_mut()
.find(|c| c.id == calendar.id)
.ok_or("Unknown Calendar ID")?;
                *target = calendar;
            }
        }
        Command::WeeklyCalendar {
            working_weekdays,
            work_intervals,
            hours_per_day,
            hours_per_week,
            hours_per_month,
            hours_per_year,
        } => {
            // The command cannot rename the calendar, reassign activities or
            // replace exception payloads. Imported source bytes stay attached.
            let cal = &mut doc.input.calendar;
            cal.working_weekdays = working_weekdays;
            cal.work_intervals = work_intervals;
            cal.hours_per_day = hours_per_day;
            cal.hours_per_week = hours_per_week;
            cal.hours_per_month = hours_per_month;
            cal.hours_per_year = hours_per_year;
            sam_engine::validate_weekly_calendar(cal)?;
        }
    }
    validate(doc)
}

/// One Undo or Redo step: the state, the notices, the pending leveling cleanup, and which retained files were left out
/// of the state because they are byte for byte the file of the neighbouring state (`ELIDED_*`; r30-speed). A retained
/// file of a large project is tens of megabytes; fifty whole copies of it made Undo's memory grow with every step.
/// `snapshot` leaves the file out, `restore_elided` puts it back from the state that is live next to the step.
type UndoState = (ProjectState, Vec<String>, bool, u8);
const ELIDED_SOURCE: u8 = 1;
const ELIDED_ORIGINAL: u8 = 2;
/// A step holding `state`, which sits next to `neighbour` in the history (the state that was made current in its place,
/// or the one Undo / Redo just made current).
pub(crate) fn snapshot(mut state: ProjectState, notices: Vec<String>, pending: bool, neighbour: &ProjectState) -> UndoState {
    let mut left_out = 0u8;
    if let (Some(own), Some(live)) = (state.document.source_xer.as_mut(), neighbour.document.source_xer.as_ref())
        && !own.bytes.is_empty() && own.bytes == live.bytes
    {
        own.bytes = Vec::new();
        left_out |= ELIDED_SOURCE;
    }
    if let (Some(own), Some(live)) = (state.document.original_source_xer.as_mut(), neighbour.document.original_source_xer.as_ref())
        && !own.bytes.is_empty() && own.bytes == live.bytes
    {
        own.bytes = Vec::new();
        left_out |= ELIDED_ORIGINAL;
    }
    (state, notices, pending, left_out)
}
/// The state of a step again, with the retained files it left out copied back from `neighbour`.
fn restore_elided(mut step: UndoState, neighbour: &ProjectState) -> (ProjectState, Vec<String>, bool) {
    if step.3 & ELIDED_SOURCE != 0
        && let (Some(own), Some(live)) = (step.0.document.source_xer.as_mut(), neighbour.document.source_xer.as_ref())
    {
        own.bytes = live.bytes.clone();
    }
    if step.3 & ELIDED_ORIGINAL != 0
        && let (Some(own), Some(live)) = (step.0.document.original_source_xer.as_mut(), neighbour.document.original_source_xer.as_ref())
    {
        own.bytes = live.bytes.clone();
    }
    (step.0, step.1, step.2)
}
pub struct Session {
    baseline_match_mode: sam_domain::baselines::MatchMode,
    resource_schedule_review: bool,
    local_resource_review: bool,
    /// Families whose reviewed-route authority the running command holds; never serialised.
    family_authority: reviewed_families::FamilySet,
    /// Accepted exception: a local working copy that edits families directly (desktop, unsaved new project).
    direct_family_editing: bool,
    /// Opened with `open_unverified` for a project whose saved calculation the caller still checks before it uses anything built from the session (the export builds the file meanwhile).
    calculation_check_deferred: bool,
    /// Opened with large text deferred (N32, `open_deferred`): notebook and feedback texts are placeholders, so every edit,
    /// calculation and save refuses until the project is read whole again. Never serialised.
    deferral: Option<project_payload::Deferral>,
    pending_leveling_cleanup: bool,
    /// The other projects' demand a workspace Schedule hands its Level resources during scheduling (set only while it runs; never serialised).
    schedule_peers: Option<leveling::SchedulePeers>,
    notices: Vec<String>,
    state: ProjectState,
    revision: i64,
    /// Shared, so a staging copy does not copy the whole saved project (r30-speed).
    saved_bytes: std::sync::Arc<Vec<u8>>,
    dirty: bool,
    undo: Vec<UndoState>,
    redo: Vec<UndoState>,
    /// Activity ID renames (old, new) made by the latest state change, so a reflection's
    /// identity ledger follows them; set only by single ID edits, renumber and cut-paste.
    last_renames: Vec<(String, String)>,
    /// The Project ID the workspace stores `revision` under. It differs from the state's own ID while a new
    /// Project ID waits to be saved; the save then re-keys the stored project.
    stored_id: String,
    /// Admin Preferences, ID Lengths of the workspace the project was opened from: each added record's
    /// ID and each changed ID must fit. None for a project held without a workspace (the standard absolute rule only).
    id_lengths: Option<sam_domain::admin_preferences::IdLengths>,
    /// The workspace's currency dictionary, when the project was opened from one: an XER export restates amounts in
    /// the other dictionary currencies in the base currency as expected.
    currency_dictionary: Option<sam_domain::currencies::Dictionary>,
    /// The workspace's Activity Step Templates, when the project was opened from a
    /// workspace: Apply Template finds a template here when the project holds none with that ID.
    workspace_step_templates: Vec<sam_domain::global_dictionaries::GlobalTemplate>,
    /// A number no other session state has had: set when the session is made and again on every state
    /// change (each passes `update_dirty`), so a view that shows the project can tell it must be read again.
    change_stamp: u64,
    /// The review identity of the state (`desktop_review::hash_state`) with the change stamp it was worked out at (r30-speed):
    /// the same state is serialised and hashed once, not once per check. A stamp that moved makes it stale.
    state_hash: std::sync::Mutex<Option<(u64, String)>>,
    /// Whether the saved calculation is current for the document (`current`), with the change stamp it was worked out at
    /// (r30-speed): the check serialises the whole input, and a report asks for it each time it is built.
    current_memo: std::sync::Mutex<Option<(u64, bool)>>,
}
/// The next change stamp: unique in this process, so a replaced session never repeats its predecessor's stamp.
pub(crate) fn next_change_stamp() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
impl Session {
    pub fn new(document: ProjectDocument) -> Result<Self> {
        validate(&document)?;
        let mut session = Self {
            stored_id: document.input.project.id.clone(),
            id_lengths: None,
            currency_dictionary: None,
            workspace_step_templates: vec![],
            baseline_match_mode: Default::default(),
            resource_schedule_review: false,
            local_resource_review: false,
            family_authority: reviewed_families::FamilySet::NONE,
            direct_family_editing: true,
            pending_leveling_cleanup: false,
            calculation_check_deferred: false,
            deferral: None,
            schedule_peers: None,
            notices: vec![],
            state: ProjectState {
                compat_conversion_v2: None,
                activity_planned_finishes: Default::default(),
                check_schedule: None,
                performance_inputs: None,
                activity_layouts: Default::default(),
                baselines: Default::default(),
                baseline_assignments: Default::default(),
                document,
                calculation: None,
                file_dates_v1: None,
                last_schedule_v1: None,
                prior_options_schedule_v1: None,
                accepted_leveling: None,
                leveling_options: None,
                requires_leveling_options_review: false,
                summaries: vec![],
                reflections: vec![],
            },
            revision: 0,
            saved_bytes: Default::default(),
            state_hash: Default::default(),
            current_memo: Default::default(),
            dirty: true,
            undo: vec![],
            redo: vec![],
            last_renames: vec![],
            change_stamp: next_change_stamp(),
        };
        session.state.file_dates_v1 = file_dates::derive(&session.state);
        provisional_dates::fill(&mut session.state);
        Ok(session)
    }
    /// Opens the project with notebook and feedback text deferred (N32 / N33, standalone). The session reads and shows
    /// the project, but every edit, calculation and save refuses (`require_whole`) until the planner reads it whole
    /// with `open`, so a placeholder can never be stored, exported from a command or scheduled over. Returns the
    /// session; `deferral` names what was left out.
    #[cfg(feature = "local-store")]
    pub fn open_deferred(store: &Workspace, id: &str) -> Result<Self> {
        let provider = project_provider::WorkspaceProvider(store);
        let opened = project_provider::DetailProvider::open(&provider, id, true)?;
        let (mut session, _) = Self::from_persisted_state_with(opened.state, opened.revision, true)?;
        session.set_baseline_match_mode(store.user_preferences()?.settings.baseline_match);
        session.id_lengths = Some(store.admin_preferences().map(|p| p.settings.id_lengths).unwrap_or_default());
        session.currency_dictionary = store.currency_dictionary().ok().map(|saved| saved.dictionary);
        session.workspace_step_templates = store.global_dictionaries().map(|lists| lists.step_templates).unwrap_or_default();
        // Nothing the planner did, so nothing to save: the placeholders are the only difference from the stored revision.
        session.dirty = false;
        session.deferral = opened.large_text.filter(|d| !d.objects.is_empty());
        Ok(session)
    }
    /// What the deferred open left out; None for a whole session.
    pub fn deferral(&self) -> Option<&project_payload::Deferral> {
        self.deferral.as_ref()
    }
    /// Refuses while large text is still deferred.
    pub fn require_whole(&self) -> Result<()> {
        if self.deferral.is_some() {
            return Err(project_payload::DEFERRED_REFUSAL.into());
        }
        Ok(())
    }
    #[cfg(feature = "local-store")]
    pub fn open(store: &Workspace, id: &str) -> Result<Self> {
        Self::open_with(store, id, false).map(|(session, _)| session)
    }
    /// `open` without the check of the saved calculation against a fresh one. The flag is true when the
    /// project has saved results whose check is still owed: the caller runs `check_pending_calculation` on the
    /// session's state, beside its own work, and uses nothing the work produced unless the check says `true`.
    #[cfg(feature = "local-store")]
    pub fn open_unverified(store: &Workspace, id: &str) -> Result<(Self, bool)> {
        Self::open_with(store, id, true)
    }
    #[cfg(feature = "local-store")]
    fn open_with(store: &Workspace, id: &str, defer: bool) -> Result<(Self, bool)> {
        // A deferred open leaves the workspace's integrity check to the caller (it runs beside the export's build).
        let record = if defer { store.load_deferred(id)? } else { store.load(id)? };
        let (mut session, pending) = Self::from_persisted_state_with(record.state, record.revision, defer)?;
        session.set_baseline_match_mode(store.user_preferences()?.settings.baseline_match);
        // The workspace's ID Lengths, the standard defaults when none were saved.
        session.id_lengths = Some(store.admin_preferences().map(|p| p.settings.id_lengths).unwrap_or_default());
        session.currency_dictionary = store.currency_dictionary().ok().map(|saved| saved.dictionary);
        session.workspace_step_templates = store.global_dictionaries().map(|lists| lists.step_templates).unwrap_or_default();
        Ok((session, pending))
    }
    /// The workspace's Activity Step Templates this session applies from. The desktop sets them again
    /// after the workspace's list is committed, and on a session it builds from a draft.
    pub fn set_workspace_step_templates(&mut self, templates: Vec<sam_domain::global_dictionaries::GlobalTemplate>) {
        self.workspace_step_templates = templates;
    }
    /// The step templates this project offers, as lists its enterprise templates: the workspace's, then any the
    /// project still holds itself whose ID no workspace template has (a shared project's, or one kept for its field
    /// values).
    pub fn step_templates(&self) -> Vec<sam_domain::global_dictionaries::GlobalTemplate> {
        use sam_domain::{activity_details::Record, global_dictionaries::GlobalTemplate};
        let own: Vec<GlobalTemplate> = sam_domain::activity_details::editable(self.document())
.unwrap_or_default()
.into_iter()
.filter_map(|r| match r {
                Record::Template { id, name, steps } => Some(GlobalTemplate { id, name, steps }),
                _ => None,
            })
.collect();
        sam_domain::global_dictionaries::listed(&self.workspace_step_templates, &own, |t| t.id.as_str())
.into_iter()
.map(|row| row.item.clone())
.collect()
    }
    /// The ID Lengths every added or changed ID must fit. A shared project takes the
    /// server's; None leaves the standard absolute rule (1-40 characters) only.
    pub fn set_id_lengths(&mut self, lengths: Option<sam_domain::admin_preferences::IdLengths>) {
        self.id_lengths = lengths;
    }
    pub fn id_lengths(&self) -> Option<&sam_domain::admin_preferences::IdLengths> {
        self.id_lengths.as_ref()
    }
    /// Each ID `next` adds or changes fits the ID Lengths (the standard behaviour: "only applies when you add new codes or edit existing
    /// codes").
    pub(crate) fn require_id_lengths(&self, next: &ProjectDocument) -> Result<()> {
        match &self.id_lengths {
            Some(lengths) => lengths.check_new_ids(Some(&self.state.document), next),
            None => Ok(()),
        }
    }
    pub fn from_persisted_state(state: ProjectState, revision: i64) -> Result<Self> {
        Self::from_persisted_state_with(state, revision, false).map(|(session, _)| session)
    }
    /// A project as a server answered it. The server compares saved dates with a fresh calculation whenever it reads a project,
    /// and its other answers hold what it just calculated, so an app does not work the whole schedule out again for each answer:
    /// in a live project one comes with every save of everybody. Dates of another version of the calculation are treated as
    /// `from_persisted_state` treats them.
    pub fn from_server(state: ProjectState, revision: i64) -> Result<Self> {
        Self::from_persisted_state_checked(state, revision, false, false).map(|(session, _)| session)
    }
    /// A project as the server gave it to somebody who does not see everything in it (reader_view.rs). Its dates were calculated
    /// from what is hidden too, so they are the server's word and are not worked out again here.
    pub fn from_server_view(state: ProjectState, revision: i64) -> Result<Self> {
        let mut session = Self::from_persisted_state_checked(state, revision, false, false).map(|(session, _)| session)?;
        // Whatever was set aside on opening is no change this person made.
        session.dirty = false;
        Ok(session)
    }
    fn from_persisted_state_with(state: ProjectState, revision: i64, defer: bool) -> Result<(Self, bool)> {
        Self::from_persisted_state_checked(state, revision, defer, true)
    }
    /// `recalculate`: compare the saved dates with a fresh calculation. A state that passed before, to the letter, in this same
    /// program is not calculated again: a server reads the same version for everybody who opens it (`already_checked`).
    fn from_persisted_state_checked(mut state: ProjectState, revision: i64, defer: bool, recalculate: bool) -> Result<(Self, bool)> {
        let globals = sam_exchange::project_import::current_global_data();
        let mut early = if recalculate && !defer && globals.is_none() && state.calculation.is_some() { Some(json(&state)?) } else { None };
        let digest = early.as_deref().map(sha256);
        let recalculate = recalculate && !digest.as_deref().is_some_and(already_checked);
        let verified = |doc: &ProjectDocument, calc: &CalculatedSchedule| if recalculate { verify_saved_calculation(doc, calc) } else { Ok(Some(true)) };
        state.validate_leveling_options()?;
        baselines::validate_saved(&state)?;
        // check against a fresh calculation (another) do not depend on each other; they run side by side and
        // their outcomes are read in the order the steps ran one after the other, so the same error comes first.
        // The check only counts when the saved results are current, as before.
        let (checked, calc_state) = if cfg!(target_arch = "wasm32") {
            // The browser cannot start a thread: the same two pieces of work, one after the other, give the same
            // outcomes in the same order (the checks' error first, then the saved bytes').
            let calc_state = state.calculation.as_ref().filter(|_| !defer).map(|calc| {
                let doc = &state.document;
                match current(doc, calc) {
                    Ok(true) => verified(doc, calc).map(|verdict| (true, verdict)),
                    Ok(false) => Ok((false, None)),
                    Err(e) => Err(e),
                }
            });
            let checked = (|| {
                validate(&state.document)?;
                sam_domain::summaries::validate_state(&state.summaries)?;
                reflections::validate_saved(&state)?;
                early.take().map_or_else(|| json(&state), Ok)
            })();
            (checked, calc_state)
        } else {
            std::thread::scope(|scope| {
            let calc_state = state.calculation.as_ref().filter(|_| !defer).and_then(|calc| {
                std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || {
                    let _scope = globals.as_ref().map(sam_exchange::project_import::enter_global_data);
                    let doc = &state.document;
                    match current(doc, calc) {
                        Ok(true) => verified(doc, calc).map(|verdict| (true, verdict)),
                        Ok(false) => Ok((false, None)),
                        Err(e) => Err(e),
                    }
                }).ok()
            });
            // The saved bytes are made while the checks run; their error (none in practice) follows the checks'.
            let early = early.take();
            let saved = if early.is_none() { std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || json(&state)).ok() } else { None };
            let checked = (|| {
                validate(&state.document)?;
                sam_domain::summaries::validate_state(&state.summaries)?;
                reflections::validate_saved(&state)?;
                match saved {
                    None if early.is_some() => Ok(early.unwrap_or_default()),
                    Some(handle) => handle.join().unwrap_or_else(|_| Err("Saving the project bytes failed".to_owned())),
                    None => json(&state),
                }
            })();
            let calc_state = match calc_state {
                Some(handle) => Some(handle.join().unwrap_or_else(|_| Err("Checking the saved calculation failed".to_owned()))),
                None => None,
            };
            (checked, calc_state)
        })
        };
        let saved_bytes = checked?;
        // Old builds never lend their saved dates to a new engine version.
        let mut changed = false;
        let pending_check = defer && state.calculation.is_some();
        if let Some(calc) = state.calculation.as_ref().filter(|_| !defer) {
            let (is_current, verdict) = match calc_state {
                Some(outcome) => outcome?,
                None => {
                    // No thread could be started: the same two steps here.
                    if current(&state.document, calc)? { (true, verified(&state.document, calc)?) } else { (false, None) }
                }
            };
            if !is_current {
                // r28 walk D1: an older build's results are never lent to this engine as its calculation, but the screens keep
                // showing them until the next Schedule, as after an edit (D2; display only, never saved or counted).
                state.last_schedule_v1 = state.calculation.take().map(std::sync::Arc::new);
                changed = true;
            } else {
                match verdict {
                    Some(false) => {
                        return Err("Stored calculated values do not match the project. Restore a known-good revision or export a recovery file.".into());
                    }
                    Some(true) => {}
                    // An intact document remains recoverable even if a future or
                    // externally supplied cache claims this build can calculate it.
                    None => {
                        state.calculation = None;
                        changed = true;
                    }
                }
            }
        }
        if let Some(prior) = &state.prior_options_schedule_v1 {
            let mut scheduled = state.document.clone();
            scheduled.settings = prior.settings.clone();
            validate(&scheduled)?;
            if !current(&scheduled, &prior.calculation)? {
                state.prior_options_schedule_v1 = None;
                changed = true;
            } else if state.calculation.is_some()
                || verified(&scheduled, &prior.calculation)? != Some(true)
            {
                return Err("Stored last schedule does not match its settings. Restore a known-good revision or export a recovery file.".into());
            }
        }
        // A leveling is checked the same way as the dates, by leveling the whole project again.
        let mut notices = if recalculate { leveling::reconcile_saved(&mut state, revision)? } else { Vec::new() };
        let pending_leveling_cleanup = !notices.is_empty();
        if let Some(digest) = digest.filter(|_| recalculate && !changed && !pending_leveling_cleanup) { remember_checked(digest); }
        notices.extend(baselines::notices(&state));
        // state is serialized again only then).
        let dirty = !compat_conversion::is_legacy(&state.document) && (changed || pending_leveling_cleanup) && json(&state)? != saved_bytes;
        state.file_dates_v1 = file_dates::derive(&state);
        provisional_dates::fill(&mut state);
        Ok((Self {
            stored_id: state.document.input.project.id.clone(),
            id_lengths: None,
            currency_dictionary: None,
            workspace_step_templates: vec![],
            baseline_match_mode: Default::default(),
            resource_schedule_review: false,
            local_resource_review: false,
            family_authority: reviewed_families::FamilySet::NONE,
            direct_family_editing: false,
            pending_leveling_cleanup,
            schedule_peers: None,
            calculation_check_deferred: pending_check,
            deferral: None,
            notices,
            state,
            revision,
            saved_bytes: std::sync::Arc::new(saved_bytes),
            state_hash: Default::default(),
            current_memo: Default::default(),
            dirty,
            undo: vec![],
            redo: vec![],
            last_renames: vec![],
            change_stamp: next_change_stamp(),
        }, pending_check))
    }
    /// The check `open` makes of the saved results, for a state opened with `open_unverified`: `true` when the
    /// results are current and equal a fresh calculation (the state is exactly what `open` returns), `false` when
    /// `open` would have set them aside (open the project again with `open`), and the error `open` would have raised
    /// when the stored values do not match the project.
    pub fn check_pending_calculation(state: &ProjectState) -> Result<bool> {
        let Some(calc) = &state.calculation else { return Ok(true) };
        sam_exchange::trace_phase("check start");
        if !current(&state.document, calc)? {
            return Ok(false);
        }
        sam_exchange::trace_phase("check current done");
        match verify_saved_calculation(&state.document, calc)? {
            Some(true) => Ok(true),
            Some(false) => Err("Stored calculated values do not match the project. Restore a known-good revision or export a recovery file.".into()),
            None => Ok(false),
        }
    }
    pub fn pending_leveling_cleanup(&self) -> bool {
        self.pending_leveling_cleanup
    }
    pub fn notices(&self) -> &[String] {
        &self.notices
    }
    pub fn state(&self) -> &ProjectState {
        &self.state
    }
    /// The state itself, for a caller that is done with the session (a copy of a large project takes a while).
    pub fn into_state(self) -> ProjectState {
        self.state
    }
    pub fn scheduled_finish(&self) -> Option<&str> {
        let calc = self.state.displayed_calculation()?;
        calc.scheduled_finish().or_else(|| {
            calc.activities.iter().filter_map(|activity| {
                activity.values.get("act_end_date").filter(|value| !value.is_empty())
.or_else(|| activity.values.get("early_end_date")).map(String::as_str)
            }).max()
        })
    }
    /// Recover even when the current payload cannot be decoded. The head revision
    /// comes from metadata, and the later save still uses compare-and-swap.
    #[cfg(feature = "local-store")]
    pub fn recover(store: &Workspace, id: &str, revision: i64) -> Result<Self> {
        let head = store
.list()?
.into_iter()
.find(|p| p.id == id)
.ok_or("Unknown project")?;
        // Inspect the verifiable head even when a legacy capsule prevents normal opening.
        // A checksum-invalid head retains the existing explicit corruption-recovery path.
        if let Ok(payload) = store.revision_payload(id, head.revision) {
            let raw: serde_json::Value = serde_json::from_str(&payload).map_err(error)?;
            let curves = raw.pointer("/document/resource_details").and_then(serde_json::Value::as_array)
.is_some_and(|rows| rows.iter().any(|v| v["kind"]=="sam_resource_curve_v1"));
            let plans = raw.pointer("/document/input/activities").and_then(serde_json::Value::as_array)
.is_some_and(|rows| rows.iter().any(|a| a.get("resources").and_then(serde_json::Value::as_array)
.is_some_and(|assignments| assignments.iter().any(|v|v.get("distribution").is_some_and(|v|!v.is_null())))));
            if curves || plans { return Err(resource_distribution::REVIEW_REQUIRED.into()); }
        }
        // A revision saved before the project's ID changed names its earlier ID: it is restored under the current one,
        // or the next save would change the Project ID back.
        let mut state = project_rename::reidentify(store.load_revision(id, revision)?, id)?;
        resource_distribution::require_unplanned_recovery(&state.document)?;
        compat_conversion::require_conversion_record(&state.document, "Nothing was restored.")?;
        if resource_schedule_review::contains_rd(&state.document) {
            let current = store.load(id).map_err(|_| "Resource Dependent recovery cannot confirm current resource identities; export the historical revision instead")?;
            for activity in state.document.input.activities.iter().filter(|a| a.activity_type == "resource_dependent") {
                for assignment in &activity.resources {
                    let id = assignment.get("resource_id").and_then(serde_json::Value::as_str).ok_or("Unrecognized Resource Dependent recovery assignment")?;
                    let historical = state.document.resource_directory.iter().find(|r| r.id == id);
                    let current = current.state.document.resource_directory.iter().find(|r| r.id == id);
                    if historical.is_none() || json(&historical)? != json(&current)? {
                        return Err("Resource Dependent recovery resource changed or was removed; export the historical revision instead".into());
                    }
                }
            }
        }
        // Code records change only through the reviewed workflow. Read the head even when
        // this build cannot open it; an unreadable head admits only a revision without codes.
        let head_codes: Option<Vec<serde_json::Value>> = store
.revision_payload(id, head.revision)
.ok()
.and_then(|payload| serde_json::from_str::<serde_json::Value>(&payload).ok())
.and_then(|raw| match raw.pointer("/document/structure_codes") {
                None => Some(vec![]),
                Some(serde_json::Value::Array(rows)) => Some(rows.clone()),
                Some(_) => None,
            });
        // Threshold records change only through the reviewed workflow. Read the verifiable
        // head even when this build cannot open it; an unverifiable head admits only a
        // revision without threshold records.
        let head_thresholds: Option<Vec<serde_json::Value>> = store
.revision_payload(id, head.revision)
.ok()
.and_then(|payload| serde_json::from_str::<serde_json::Value>(&payload).ok())
.and_then(|raw| match raw.pointer("/document/thresholds") {
                None => Some(vec![]),
                Some(serde_json::Value::Array(rows)) => Some(rows.clone()),
                Some(_) => None,
            });
        sam_domain::structure_codes::require_unchanged_by_recovery(head_codes.as_deref(), &state.document)?;
        sam_domain::thresholds::require_unchanged_by_recovery(head_thresholds.as_deref(), &state.document)?;
        // The stored summary changes only through the reviewed summarization workflow.
        let head_summaries: Option<Vec<serde_json::Value>> = store
.revision_payload(id, head.revision)
.ok()
.and_then(|payload| serde_json::from_str::<serde_json::Value>(&payload).ok())
.and_then(|raw| match raw.pointer("/summaries") {
                None => Some(vec![]),
                Some(serde_json::Value::Array(rows)) => Some(rows.clone()),
                Some(_) => None,
            });
        // Field records likewise change only through the reviewed fields workflow.
        let head_fields: Option<Vec<serde_json::Value>> = store
.revision_payload(id, head.revision)
.ok()
.and_then(|payload| serde_json::from_str::<serde_json::Value>(&payload).ok())
.and_then(|raw| match raw.pointer("/document/subject_udfs") {
                None => Some(vec![]),
                Some(serde_json::Value::Array(rows)) => Some(rows.clone()),
                Some(_) => None,
            });
        sam_domain::summaries::require_unchanged_by_recovery(head_summaries.as_deref(), &state.summaries)?;
        sam_domain::subject_udf::require_unchanged_by_recovery(head_fields.as_deref(), &state.document)?;
        // The reflection changes only through the reviewed reflection workflow.
        let head_reflections: Option<Vec<serde_json::Value>> = store
.revision_payload(id, head.revision)
.ok()
.and_then(|payload| serde_json::from_str::<serde_json::Value>(&payload).ok())
.and_then(|raw| match raw.pointer("/reflections") {
                None => Some(vec![]),
                Some(serde_json::Value::Array(rows)) => Some(rows.clone()),
                Some(_) => None,
            });
        sam_domain::reflections::require_unchanged_by_recovery(head_reflections.as_deref(), &state.reflections)?;
        baselines::validate_saved(&state)?;
        validate(&state.document)?;
        // Compare before discarding saved results. A damaged head must still be recoverable from history.
        if let Ok(current) = store.load(id)
            && current.revision == head.revision && json(&current.state)? == json(&state)?
            && let Ok(mut unchanged) = Self::from_persisted_state(current.state, current.revision)
        {
            unchanged.dirty = false;
            return Ok(unchanged);
        }
        state.calculation = None;
        state.prior_options_schedule_v1 = None;
        let mut notices = leveling::reconcile_saved(&mut state, revision)?;
        let pending_leveling_cleanup = !notices.is_empty();
        notices.extend(baselines::notices(&state));
        if let Ok(current) = store.load(id) {
            notices.extend(baselines::recovery_notices(
                &current.state,
                &state,
                Some(&current.state),
                head.revision,
));
        } else {
            notices.push(format!("Recovery replaces baseline list and assignments with revision {revision}; unreadable head revision {} remains available via export-revision.",head.revision));
        }
        Ok(Self {
            stored_id: id.to_owned(),
            baseline_match_mode: Default::default(),
            resource_schedule_review: false,
            local_resource_review: false,
            family_authority: reviewed_families::FamilySet::NONE,
            id_lengths: None,
            currency_dictionary: None,
            workspace_step_templates: vec![],
            direct_family_editing: false,
            pending_leveling_cleanup,
            schedule_peers: None,
            calculation_check_deferred: false,
            deferral: None,
            notices,
            state,
            revision: head.revision,
            saved_bytes: Default::default(),
            state_hash: Default::default(),
            current_memo: Default::default(),
            dirty: true,
            undo: vec![],
            redo: vec![],
            last_renames: vec![],
            change_stamp: next_change_stamp(),
        })
    }
    pub fn document(&self) -> &ProjectDocument {
        &self.state.document
    }
    /// The Project ID the workspace holds this session's revision under. It differs from `document.input.project.id`
    /// while a new Project ID waits for Commit.
    pub fn stored_project_id(&self) -> &str {
        &self.stored_id
    }
    /// Project Details > General: a new Project ID, as one Undo step. Every record of the project that names it
    /// follows (project_rename.rs); Commit then writes it to the workspace and every other project naming it.
    pub fn rename_project(&mut self, new_id: &str) -> Result<()> {
        self.require_whole()?;
        let (next, notes) = project_rename::rename_state(&self.state, new_id)?;
        self.require_id_lengths(&next.document)?;
        validation::validate_added_ids(&self.state.document, &next.document)?;
        if json(&next)? == json(&self.state)? {
            return Err(format!("The project's ID is already {new_id}."));
        }
        self.replace(next);
        self.notices.extend(notes);
        Ok(())
    }
    pub fn set_baseline_match_mode(&mut self, mode: sam_domain::baselines::MatchMode) {
        self.baseline_match_mode = mode;
    }
    pub fn baseline_match_mode(&self) -> sam_domain::baselines::MatchMode {
        self.baseline_match_mode
    }
    pub fn revision(&self) -> i64 {
        self.revision
    }
    pub fn dirty(&self) -> bool {
        self.dirty
    }
    /// Preview is read-only. Dropping the returned value cancels it.
    pub fn preview_global_names(&self, changes: Vec<GlobalNameChange>) -> Result<GlobalNamesPreview> {
        preview_global_names(self.document(), &changes)?;
        Ok(GlobalNamesPreview {
            revision: self.revision,
            state_bytes: json(&self.state)?,
            pending_leveling_cleanup: self.pending_leveling_cleanup,
            changes,
            removes_accepted_leveling: self.state.accepted_leveling.is_some() || self.pending_leveling_cleanup,
        })
    }
    /// Apply only the exact validated proposal to the state it was previewed on.
    /// Workspace persistence still requires the normal revision-checked save.
    pub fn apply_global_names_preview(&mut self, preview: GlobalNamesPreview) -> Result<()> {
        if self.revision != preview.revision || json(&self.state)? != preview.state_bytes || self.pending_leveling_cleanup != preview.pending_leveling_cleanup {
            return Err("Project changed since preview; preview the changes again.".into());
        }
        self.execute_reviewed(Command::GlobalNames { changes: preview.changes })
    }
    /// For the few places that write the state directly, without a state change: the remembered identity is not trusted after them.
    pub(crate) fn forget_state_hash(&self) {
        if let Ok(mut held) = self.state_hash.lock() {
            *held = None;
        }
        if let Ok(mut held) = self.current_memo.lock() {
            *held = None;
        }
    }
    /// `current(document, calculation)` for this session's own calculation, worked out once per change stamp (r30-speed).
    pub(crate) fn calculation_is_current(&self) -> Result<bool> {
        let Some(calc) = &self.state.calculation else { return Ok(false) };
        if let Ok(held) = self.current_memo.lock()
            && let Some((stamp, answer)) = *held
            && stamp == self.change_stamp
        {
            return Ok(answer);
        }
        let answer = current(&self.state.document, calc)?;
        if let Ok(mut held) = self.current_memo.lock() {
            *held = Some((self.change_stamp, answer));
        }
        Ok(answer)
    }
    fn update_dirty(&mut self) {
        self.dirty = self.pending_leveling_cleanup
            || json(&self.state).map_or(true, |b| b != *self.saved_bytes);
        self.change_stamp = next_change_stamp();
    }
    /// Changes whenever the project's state changes (an edit, a confirmed Preview, Undo, Redo, a restore, a save) and
    /// differs between sessions: the desktop reads its views again when it changes, whichever path made
    /// the change.
    pub fn change_stamp(&self) -> u64 {
        self.change_stamp
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    fn replace(&mut self, state: ProjectState) {
        self.replace_following(state, vec![])
    }
    /// Every state change passes here. A reflection's source ledger follows the source's
    /// own ID renames (named by the caller) and deletions in the same undoable step.
    fn replace_following(&mut self, mut state: ProjectState, renames: Vec<(String, String)>) {
        // The file's stored dates (file_dates) describe the project as imported: any change of its schedule inputs
        // sets them aside, and the first Schedule replaces them.
        if state.file_dates_v1.is_some()
            && (state.calculation.is_some() || json(&state.document.input).ok() != json(&self.state.document.input).ok())
        {
            state.file_dates_v1 = None;
        }
        // r28 walk D2: the last Schedule's results (or the file's dates set aside above) stay on the screens after an edit
        // clears them, until the next Schedule; display only (ProjectState::last_schedule_v1).
        if state.calculation.is_some() || state.document.input.project.id != self.state.document.input.project.id {
            state.last_schedule_v1 = None;
        } else if state.last_schedule_v1.is_none() {
            state.last_schedule_v1 = match &self.state.calculation {
                Some(calculation) => Some(std::sync::Arc::new(calculation.clone())),
                None => self.state.last_schedule_v1.clone().or_else(|| self.state.file_dates_v1.clone()),
            };
        }
        // r28 walk D1: activities no Schedule has placed yet show where the reference puts them (provisional_dates).
        provisional_dates::fill(&mut state);
        reflections::follow_source(&self.state, &mut state, &renames);
        self.last_renames = renames;
        if self.undo.len() == 50 {
            self.undo.remove(0);
        }
        let previous = std::mem::replace(&mut self.state, state);
        self.undo.push(snapshot(previous, self.notices.clone(), self.pending_leveling_cleanup, &self.state));
        self.redo.clear();
        self.update_dirty();
    }
    /// Capability held only while reviewed resource/network staging executes.
    pub(crate) fn execute_resource_review(&mut self, command: Command, distribution: bool) -> Result<()> {
        let previous = self.resource_schedule_review;
        let families = self.family_authority;
        self.family_authority = families.union(reviewed_families::families_of(&command));
        self.resource_schedule_review = true;
        let result = if distribution { self.execute_distribution_review(command) } else { self.execute(command) };
        self.resource_schedule_review = previous;
        self.family_authority = families;
        result
    }
    /// Reviewed routes only: runs the command holding exactly the family authority it edits.
    /// A generic route never calls this, so it holds none.
    pub(crate) fn execute_reviewed(&mut self, command: Command) -> Result<()> {
        let families = self.family_authority;
        self.family_authority = families.union(reviewed_families::families_of(&command));
        let result = self.execute(command);
        self.family_authority = families;
        result
    }
    /// Stage Schedule Options that travel with a reviewed Schedule (its Preview binds them and
    /// the calculation that follows). A plain options save uses `SaveScheduleOptions` instead.
    pub fn stage_schedule_options(&mut self, settings: ScheduleSettings) -> Result<()> {
        // A Schedule never changes how its project is calculated: that is the conversion's
        // own reviewed Preview.
        let saved = &self.state.document;
        if settings.calculation_rules != saved.settings.calculation_rules {
            return Err("Scheduling with options does not change how this project is calculated. Moving a project to the source rules is its own reviewed Preview. Nothing was saved.".into());
        }
        self.execute_resource_review(Command::Settings { settings }, false)
    }
    /// Stage conversion against the last saved result, including pre-build results
    /// that the ordinary Session deliberately hides from its current date columns.
    pub(crate) fn convert_to_compat_rules(&mut self) -> Result<()> {
        let project = self.document().input.project.id.clone();
        self.convert_to_compat_rules_with_group(&BTreeSet::from([project.as_str()]))
    }

    fn convert_to_compat_rules_with_group(&mut self, group: &BTreeSet<&str>) -> Result<()> {
        compat_conversion::eligible(&self.state)?;
        let historical: ProjectState = if self.revision == 0 {
            self.state.clone()
        } else {
            serde_json::from_slice(&self.saved_bytes).map_err(error)?
        };
        compat_conversion::require_group(&historical, group)?;
        let mut next = self.state.clone();
        let mut saved_inputs = historical.clone();
        saved_inputs.calculation = next.calculation.clone();
        saved_inputs.prior_options_schedule_v1 = next.prior_options_schedule_v1.clone();
        saved_inputs.accepted_leveling = next.accepted_leveling.clone();
        if json(&saved_inputs)? != json(&next)? {
            return Err("Commit outstanding edits before previewing conversion.".into());
        }
        change(&mut next.document, Command::ConvertToCompatRules)?;
        next.calculation = None;
        next.prior_options_schedule_v1 = None;
        next.accepted_leveling = None;
        let d = &next.document;
        let mut disposition = Vec::new();
        if !d.input.activities.is_empty() {
            let calculated = require_local_assignment_calculation(d).and_then(|()| {
                sam_engine::calculate_schedule_with_detail_assignments(&d.input, &d.settings, &d.resource_directory, None, has_detail_assignments(d))
            });
            match calculated {
                Ok(outcome) if outcome.updated_activities.is_empty() => {
                    let compatibility: BTreeSet<_> = outcome.activities.iter()
.filter_map(|row| row.values.get(sam_engine::SCHEDULE_COMPATIBILITY_FIELD)).cloned().collect();
                    disposition.extend(compatibility);
                    // Conversion may apply new date rules. Forecast, progress and
                    // leveling updates remain separate reviewed operations.
                    (next, _) = self.finish_schedule_state(next, outcome, None, None, None, true)?;
                    next.activity_planned_finishes.clone_from(&historical.activity_planned_finishes);
                }
                Ok(_) => disposition.push("Schedule requires a separate review of input and progress changes. No current calculation will be published.".into()),
                Err(why) if sam_domain::resource_distribution::manual_present(&d.input) => {
                    disposition.push(format!("The planning-only distribution remains intact. No current calculation will be published. {why}"));
                }
                Err(why) => {
                    // Preserve the E2 safeguard using the checksum-checked saved
                    // result, without running the retired engine during conversion.
                    if historical.calculation.is_some() || historical.prior_options_schedule_v1.is_some() {
                        return Err(format!("Conversion would remove a working calculation: {why}. Nothing was changed."));
                    }
                    disposition.push(format!("Inputs are kept. No current calculation will be published because Schedule requires review: {why}"));
                }
            }
        }
        next.compat_conversion_v2 = Some(compat_conversion::report(&historical, &next, self.revision, disposition)?);
        self.pending_leveling_cleanup = false;
        self.replace(next);
        Ok(())
    }
    /// Accepted exception: the desktop edits its own working copy directly. Resource and
    /// cost families, which are owned by their earlier authority, still require review.
    pub fn allow_direct_family_editing(&mut self) {
        self.direct_family_editing = true;
    }
    pub fn direct_family_editing(&self) -> bool {
        self.direct_family_editing
    }
    /// Narrow authority for existing report-bound workflows without RD authority.
    pub(crate) fn execute_local_resource_review(&mut self, command: Command) -> Result<()> {
        let previous=self.local_resource_review;self.local_resource_review=true;
        let families=self.family_authority;self.family_authority=families.union(reviewed_families::families_of(&command));
        let result=self.execute(command);self.local_resource_review=previous;self.family_authority=families;result
    }
    /// `adopted`: the document as the edit's own adoption left it, before the edit (typing what the file already holds is
    fn require_resource_review(&self, next: &ProjectDocument, cascade: reviewed_families::FamilySet, adopted: Option<&ProjectDocument>) -> Result<()> {
        if !self.resource_schedule_review {
            resource_schedule_review::require_review(self.document(), next)?;
            activity_choices::require_review(self.document(), next)?;
        }
        if !self.resource_schedule_review {
            // An imported project is compared as its file types its costs and accounts: typing them for an edit of another
            // family (a risk, an issue, a threshold) is not an edit of the resource-owned inputs.
            // The baseline is the document as the edit's own adoption left it, typed the way `next` is: an edit is only what
            // differs from it. A path that types nothing (a source-backed paste) compares untyped with untyped, never the
            // file's typing with an untyped result.
            let base = adopted.unwrap_or_else(|| self.document());
            let typed_before: std::borrow::Cow<'_, ProjectDocument> = if adopt::any_held(next) { adopt::typed_view(base) } else { std::borrow::Cow::Borrowed(base) };
            if self.local_resource_review {
                resource_local_review::require_local_scope(&typed_before, next)?;
            } else {
                resource_local_review::require_review(&typed_before, next)?;
            }
        }
        if !self.direct_family_editing {
            // Identity edits carry the records keyed by Activity ID only inside a reviewed stage.
            let keyed = if !cascade.is_empty() && (self.resource_schedule_review || self.local_resource_review) {
                reviewed_families::ACTIVITY_KEYED
            } else {
                reviewed_families::FamilySet::NONE
            };
            // An imported project is compared as its file types it: typing the file's notes, steps and fields on the first edit is not an edit of those families.
            reviewed_families::require(&resource_copy::view_document(self.document()), &resource_copy::view_document(next), self.family_authority.union(cascade).union(keyed))?;
        }
        Ok(())
    }
    /// Only the distribution staging path may execute plan or template edits.
    pub(crate) fn execute_distribution_review(&mut self, command: Command) -> Result<()> {
        if resource_distribution::requires_review(&command) {
            on_command_stack(|| self.execute_inner(command))
        } else { self.execute(command) }
    }
    /// Several commands made by one user action (a Fill Down, a pasted resource with its calendar and parent, a form's
    /// OK), executed in order as ONE Undo step, as undoes one action at a time. All or nothing: when
    /// one is refused, the state, Undo and Redo are exactly as they were and its refusal is returned.
    pub fn execute_all(&mut self, commands: Vec<Command>) -> Result<()> {
        if commands.len() == 1 {
            return self.execute(commands.into_iter().next().expect("one command"));
        }
        self.in_one_step(|session| commands.into_iter().try_for_each(|command| session.execute(command)))
    }
    /// Runs `action` (any of this Session's own edits, such as several Assign Baselines slots of one OK) as ONE Undo
    /// step. All or nothing: when it fails, the state, notices, Undo and Redo are exactly as they were.
    /// An action that changes nothing adds no step.
    pub fn in_one_step<T>(&mut self, action: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.require_whole()?;
        let before = (self.state.clone(), self.notices.clone(), self.pending_leveling_cleanup);
        let stamp = self.change_stamp;
        let undo = std::mem::take(&mut self.undo);
        let redo = std::mem::take(&mut self.redo);
        let renames = self.last_renames.clone();
        let outcome = action(self);
        // The steps the action pushed are dropped; the one step kept restores the state before it.
        match outcome {
            Err(error) => {
                let (state, notices, pending) = before;
                self.state = state;
                self.notices = notices;
                self.pending_leveling_cleanup = pending;
                self.undo = undo;
                self.redo = redo;
                self.last_renames = renames;
                self.update_dirty();
                Err(error)
            }
            Ok(value) if self.change_stamp == stamp => {
                self.undo = undo;
                self.redo = redo;
                Ok(value)
            }
            Ok(value) => {
                self.undo = undo;
                if self.undo.len() == 50 {
                    self.undo.remove(0);
                }
                self.undo.push(snapshot(before.0, before.1, before.2, &self.state));
                self.update_dirty();
                Ok(value)
            }
        }
    }
    pub fn execute(&mut self, command: Command) -> Result<()> {
        self.require_whole()?;
        if matches!(command, Command::UnlinkActivities { .. }) && !self.resource_schedule_review {
            return Err("Unlink Activities requires Preview and Commit.".into());
        }
        if resource_distribution::requires_review(&command) {
            return Err(resource_distribution::REVIEW_REQUIRED.into());
        }
        on_command_stack(|| match command {
            Command::PasteActivities { ids, cut, wbs, rows, options } => {
                let clip=self.copy_activities(ids,cut)?;
                self.paste_activities(&clip,&wbs,&rows,&options).map(|_|())
            },
            Command::RenumberActivities { rows } => self.renumber_activities(&rows),
            Command::PasteWbsBranch { source, parent, id, name, activities } => {
                self.paste_wbs_branch(&source, &parent, &id, name.as_deref(), activities)
            }
            // Evaluate against the saved calculation, then apply as one undoable step.
            Command::CheckThresholds { window } => {
                let plan = self.plan_threshold_check(window)?;
                self.execute_inner(Command::ApplyThresholdCheck { plan })
            }
            // A threshold's Tracking layout must be a saved Tracking layout (layouts sit beside the document).
            Command::SaveThreshold { threshold, replace } => {
                if let Some(layout) = &threshold.tracking_layout {
                    if !self.tracking_layout_names().contains(layout) {
                        return Err(format!("Threshold {} names Tracking layout {layout:?}, which is not a saved Tracking layout", threshold.id));
                    }
                }
                self.execute_inner(Command::SaveThreshold { threshold, replace })
            }
            // The stored summary sits beside the document: the document, calculation and
            // accepted leveling stay exactly as they are.
            Command::Summarize { period } => self.summarize(period.as_deref()),
            Command::ClearSummary => self.clear_summary(),
            Command::RenameProject { new_id } => self.rename_project(&new_id),
            // Store Period Performance reads the standard cumulative figures from the calculated project first.
            Command::EditFinance { edit: sam_domain::finance::Edit::StorePeriod { period_id, replace, figures: None } } => {
                let figures = self.period_figures()?;
                self.execute_inner(Command::EditFinance { edit: sam_domain::finance::Edit::StorePeriod { period_id, replace, figures } })
            }
            // Recalculate Assignment Costs prices every assignment on its dates now and keeps those prices.
            Command::RecalculateAssignmentCosts { synchronize_overtime_factor } => {
                self.execute_inner(Command::RecalculateAssignmentCosts { synchronize_overtime_factor })?;
                self.freeze_assignment_prices(false)
            }
            command => self.execute_inner(command),
        })
    }

    #[inline(never)]
    fn execute_inner(&mut self, command: Command) -> Result<()> {
        let planned_identity_change = match &command {
            Command::UpsertActivity {previous_id:Some(old),id,..} | Command::UpsertTypedActivity {previous_id:Some(old),id,..} | Command::UpsertActivityPrecise {previous_id:Some(old),id,..} if old != id => Some((old.clone(),Some(id.clone()))),
            Command::DeleteActivity {id} | Command::DissolveActivity {id,..} => Some((id.clone(),None)),
            _ => None,
        };
        let cascade = reviewed_families::cascades_of(&command);
        let options_only = matches!(&command, Command::SaveScheduleOptions { .. });
        let mut next = self.state.clone();
        let mut adopted_base: Option<ProjectDocument> = None;
        // The IDs the project holds before the command changes it (after the file's own records are typed in, which are
        // saved IDs); every ID the command adds passes the new-ID rule below, for every route.
        let known_ids: validation::IdSnapshot;
        match command {
            // Apply Template also reads the workspace's Activity Step Templates.
            Command::EditActivityDetails { edit } => {
                // The file's steps are typed first, so an edit of a step works on them.
                resource_copy::adopt_families(&mut next.document);
                adopted_base = adopt::eligible(&next.document).then(|| next.document.clone());
                known_ids = validation::id_snapshot(&next.document);
                activity_details::apply_with(&mut next.document, edit, &self.workspace_step_templates)?;
                validate(&next.document)?;
            }
            command => {
                // assignments into the document.
                // capacities, parent, calendar, overtime factor; a role and its rates; a new resource), which the export
                // writes into the file's own rows (resource_writeback).
                if matches!(&command, Command::AddResourceAssignment { .. } | Command::AssignRole { .. } | Command::EditResourceAssignment { .. } | Command::RemoveResourceAssignment { .. } | Command::SetResourceCostAccount { .. }
                    | Command::EditResource { .. } | Command::SetResourceGeneral { .. } | Command::SetResourcePrice { .. } | Command::SetDatedResourcePrices { .. }
                    | Command::SetResourceCapacity { .. } | Command::SetDatedResourceCapacities { .. } | Command::SetResourceParent { .. }
                    | Command::AssignResourceCalendar { .. } | Command::SetOvertimeFactor { .. } | Command::AddResource { .. } | Command::EditResourceDetails { .. })
                {
                    let wanted = match &command {
                        Command::AddResourceAssignment { resource_id, .. } | Command::SetResourceGeneral { resource_id, .. } | Command::SetResourcePrice { resource_id, .. }
                        | Command::SetDatedResourcePrices { resource_id, .. } | Command::SetResourceCapacity { resource_id, .. }
                        | Command::SetDatedResourceCapacities { resource_id, .. } | Command::SetResourceParent { resource_id, .. }
                        | Command::AssignResourceCalendar { resource_id, .. } | Command::SetOvertimeFactor { resource_id, .. } => Some(resource_id.clone()),
                        Command::EditResource { id, .. } => Some(id.clone()),
                        _ => None,
                    };
                    resource_copy::adopt(&mut next.document, wanted.as_deref())?;
                }
                // What an imported project's export writes back: the assignments (added, changed or removed, as the
                // rows of the file: units, costs, resource) and role demands added after the file was typed. A change to
                // the resource directory or to any other resource record is not written, so it is refused here by what
                // it changed, not by the command's name (review S-1), and the project stays as it was (E-3).
                // A note or an activity field of an imported project is edited on the file's own, typed first.
                if adopt::adopts_families(&command) {
                    adopt::adopt_named_resources(&mut next.document, &command);
                    resource_copy::adopt_families(&mut next.document);
                }
                adopt_flags::adopt_for(&mut next.document, &command);
                // A Global Change may edit assignments (units, planned cost, resource): the file is typed first, when it can be.
                if matches!(&command, Command::ApplyGlobalChange { .. } | Command::ApplyGlobalChangeSpecification { .. }) {
                    resource_copy::adopt(&mut next.document, None).ok();
                }
                adopted_base = adopt::eligible(&next.document).then(|| next.document.clone());
                let compat = next.document.has_compat_source() && !sam_exchange::msp_xml::is_xml_origin(&next.document);
                let held = compat.then(|| (next.document.resource_directory.clone(), next.document.resource_details.clone()));
                known_ids = validation::id_snapshot(&next.document);
                change(&mut next.document, command)?;
                if let Some((directory, details)) = held {
                    // else is refused by what it changed (review S-1), so no edit is silently lost and the project stays as
                    resource_writeback::require_written_back(&directory, &details, &next.document)?;
                }
            }
        }
        self.require_id_lengths(&next.document)?;
        validation::validate_added_since(&known_ids, &next.document)?;
        self.require_resource_review(&next.document, cascade, adopted_base.as_ref())?;
        if sam_domain::resource_distribution::manual_present(&self.state.document.input)
            && sam_domain::resource_distribution::manual_present(&next.document.input)
            && (self.state.document.name != next.document.name
                || self.state.document.activity_names != next.document.activity_names
                || self.state.document.wbs_names != next.document.wbs_names) {
            return Err("Clear assignment distributions before activity or WBS renames; the distribution report pins document metadata".into());
        }
        if let Some((old,new)) = &planned_identity_change {
            if let Some(finish) = next.activity_planned_finishes.remove(old) {
                if let Some(new) = new {next.activity_planned_finishes.insert(new.clone(),finish);}
            }
        }
        // A not started activity's Planned Finish follows its duration (the standard behaviour resets planned dates to the early dates): the
        // one the first Schedule kept would stay at the old length, the XER export would write it beside the new Planned
        // Duration and an import would read the date span as the duration (integration CONTROLS-006). Any command that changes
        // such an activity's duration (General edit, Global Change, assignment-driven) drops it; the next Schedule keeps the new one.
        let durations: std::collections::HashMap<&str, _> = self.state.document.input.activities.iter().map(|o| (o.id.as_str(), &o.duration_hours)).collect();
        for a in &next.document.input.activities {
            if a.status == "not_started" && durations.get(a.id.as_str()).is_some_and(|before| **before != a.duration_hours) {
                next.activity_planned_finishes.remove(&a.id);
                next.document.activity_planned_finishes.remove(&a.id);
            }
        }
        // A resource nothing is assigned to moves no date: adding, editing or removing one keeps the saved calculation
        // (the standard behaviour keeps its dates), re-stamped with the new input fingerprint. Any other input or settings change clears it.
        let directory_changed = !json_same(&self.state.document.resource_directory, &next.document.resource_directory)?;
        // Each pair is compared once (r30-speed): the input and the settings were compared up to twice each.
        let input_same = json_same(&self.state.document.input, &next.document.input)?;
        let settings_same = json_same(&self.state.document.settings, &next.document.settings)?;
        let unreferenced_directory_edit = directory_changed
            && input_same
            && settings_same
            && next.calculation.as_ref().is_some_and(|calc| calc.transition_v1.is_none())
            && directory_edit_is_unreferenced(&self.state.document, &next.document);
        let inputs_changed = !input_same
            || (directory_changed && !unreferenced_directory_edit);
        if inputs_changed || !settings_same {
            next.calculation = None;
        } else if unreferenced_directory_edit {
            let fingerprint = input_fingerprint(&next.document)?;
            if let Some(calc) = next.calculation.as_mut() {
                calc.input_sha256 = fingerprint;
            }
        }
        if inputs_changed {
            next.prior_options_schedule_v1 = None;
        }
        if options_only && !inputs_changed {
            schedule_options::carry_result(&self.state, &mut next)?;
        }
        if !json_same(&next.document, &self.state.document)? {
            next.accepted_leveling = None;
        }
        resource_local_review::require_payload(&self.state,&next)?;
        if !json_same(&next, &self.state)? {
            let removed =
                self.state.accepted_leveling.is_some() && next.accepted_leveling.is_none();
            let renames = match planned_identity_change {
                Some((old, Some(new))) => vec![(old, new)],
                _ => vec![],
            };
            self.replace_following(next, renames);
            if removed {
                self.notices
.push("Accepted leveling scenario removed; Undo restores it.".into());
            }
        }
        Ok(())
    }
    pub fn undo(&mut self) -> bool {
        if self.deferral.is_some() { return false; }
        if let Some(step) = self.undo.pop() {
            let (s, notices, cleanup) = restore_elided(step, &self.state);
            let previous = std::mem::replace(&mut self.state, s);
            self.redo.push(snapshot(
                previous,
                std::mem::replace(&mut self.notices, notices),
                std::mem::replace(&mut self.pending_leveling_cleanup, cleanup),
                &self.state,
));
            self.update_dirty();
            true
        } else {
            false
        }
    }
    pub fn redo(&mut self) -> bool {
        if self.deferral.is_some() { return false; }
        if let Some(step) = self.redo.pop() {
            let (s, notices, cleanup) = restore_elided(step, &self.state);
            let previous = std::mem::replace(&mut self.state, s);
            self.undo.push(snapshot(
                previous,
                std::mem::replace(&mut self.notices, notices),
                std::mem::replace(&mut self.pending_leveling_cleanup, cleanup),
                &self.state,
));
            self.update_dirty();
            true
        } else {
            false
        }
    }
    pub fn schedule(&mut self) -> Result<()> {
        self.schedule_at(&self.document().input.project.data_date.clone())
    }
    /// Data date and calculated state are committed together, or neither changes.
    pub fn schedule_at(&mut self, data_date: &str) -> Result<()> {
        // Trusted in-memory calculation used by reviewed resource/network staging.
        self.schedule_with_peer_events(Some(data_date), |document| closed_project::capture_standalone(document))
    }

    #[cfg(feature = "local-store")]
    pub fn schedule_in_workspace(&mut self, workspace: Option<&Workspace>, data_date: Option<&str>) -> Result<()> {
        self.require_whole()?;
        // The desktop Schedule dialog stages here before F10 saves. It has no
        // report-bound resource approval, so refuse before changing any state.
        if resource_schedule_review::contains_rd(self.document()) {
            return Err(resource_schedule_review::REVIEW_REQUIRED.into());
        }
        if resource_local_review::contains_hours(self.document()) {
            return Err(resource_local_review::REVIEW_REQUIRED.into());
        }
        // Level resources during scheduling with "Consider assignments in other projects" (the 25.12 release): the workspace's other
        // projects' demand, as Tools > Level Resources reads it.
        self.schedule_peers = match workspace {
            Some(store) if self.document().settings.level_during_scheduling => leveling::schedule_peers(store, &self.state)?,
            _ => None,
        };
        let result = self.schedule_with_peer_events(data_date, |document| closed_project::capture(document, workspace));
        self.schedule_peers = None;
        result
    }

    pub(crate) fn schedule_with_peer_events(
        &mut self,
        data_date: Option<&str>,
        capture: impl FnOnce(&ProjectDocument) -> Result<Vec<sam_domain::workspace::ClosedProjectLink>>,
) -> Result<()> {
        self.require_whole()?;
        let date = data_date.unwrap_or(&self.document().input.project.data_date);
        let (next, _) = if self.document().interproject_relationships.is_empty() {
            self.calculate_schedule_state(date, None, None, false)?
        } else {
            let next = self.prepare_schedule_state(date, None, true)?;
            let links = capture(&next.document)?;
            let outcome = closed_project::calculate(&next.document, &links)?;
            self.finish_schedule_state(next, outcome, None, None, Some(links), false)?
        };
        self.stage_schedule_state(next);
        Ok(())
    }
    fn calculate_schedule_state(
        &self,
        data_date: &str,
        options: Option<sam_domain::schedule::ScheduleSettings>,
        open_project_finishes: Option<&BTreeMap<String, String>>,
        in_group: bool,
) -> Result<(ProjectState, Option<String>)> {
        let next = self.prepare_schedule_state(data_date, options, false)?;
        let d = &next.document;
        let group_finish = open_project_finishes.and_then(|finishes| finishes.values().max()).map(String::as_str);
        let outcome = calculate_one(d, group_finish)?;
        if let Some(finishes) = open_project_finishes
            && outcome.forward_finish.as_ref() != finishes.get(&d.input.project.id)
        {
            return Err("The group's saved finish does not match this project's forward pass".into());
        }
        self.finish_schedule_state(next, outcome, open_project_finishes.cloned(), None, None, in_group)
    }

    fn prepare_schedule_state(
        &self,
        data_date: &str,
        options: Option<ScheduleSettings>,
        linked: bool,
) -> Result<ProjectState> {
        compat_conversion::require_scheduling(self.document())?;
        let mut next = self.state.clone();
        next.document.input.project.data_date = data_date.into();
        if let Some(options) = options {
            next.document.settings = options;
        }
        // Use forecast start during scheduling (SCH-23, B01): the Data Date becomes the project's
        // Forecast Start and clears it before running the rules.
        // `scheduling_options::forecast_start_during_scheduling` logs the change.
        if next.document.settings.forecast_start_during_scheduling {
            let mut record = sam_domain::project_record::effective(&next.document);
            if let Some(forecast) = record.forecast_start.take() {
                let applied = sam_engine::compat::data_date::apply_forecast_start(data_date, Some(&forecast))?;
                next.document.input.project.data_date = applied.data_date;
                next.document.project_record = (record != sam_domain::project_record::ProjectRecord::default()).then_some(record);
            }
        }
        validate(&next.document)?;
        if linked {
            require_retained_source_schedule_support(&next.document)?;
        } else {
            require_source_support(&next.document)?;
        }
        if linked && !assignments::retained_resource_dependent(&next.document) {
            require_local_assignment_calculation(&next.document)?;
        } else {
            // A linked group member with Resource Dependent activities imported from the standard behaviour is scheduled on the
            // assignments typed from its retained file, as its own Schedule is (fuzzfix2).
            assignments::require_schedule_calculation(&next.document)?;
        }
        Ok(next)
    }

    fn finish_schedule_state(
        &self,
        mut next: ProjectState,
        outcome: sam_engine::ScheduleOutcome,
        open_project_finishes: Option<BTreeMap<String, String>>,
        linked_schedule: Option<LinkedScheduleContext>,
        closed_links: Option<Vec<ClosedProjectLink>>,
        // True for a member of an open-project group Schedule: its Level resources during scheduling
        // option is applied to the whole group by `leveling_group::schedule_scenarios` once every
        // member is calculated, not to this project alone (LEV-3A).
        in_group: bool,
) -> Result<(ProjectState, Option<String>)> {
        let (open_project_finishes_present, linked_present, closed_present) =
            (open_project_finishes.is_some(), linked_schedule.is_some(), closed_links.is_some());
        let d = &mut next.document;
        let before_input_sha256 = input_fingerprint(d)?;
        let mut before_activities = BTreeMap::new();
        for activity in &mut d.input.activities {
            if let Some(updated) = outcome.updated_activities.get(&activity.id) {
                before_activities.insert(activity.id.clone(), std::mem::replace(activity, updated.clone()));
            }
        }
        if !before_activities.is_empty() {
            validate(d)?;
        }
        let calc = CalculatedSchedule {
            input_sha256: input_fingerprint(d)?,
            settings_sha256: sam_domain::sha256_of_json(&d.settings).map_err(error)?,
            engine_source_sha256: sam_engine::source_hash(),
            profile: sam_engine::profile(&d.settings).into(),
            activities: outcome.activities,
            transition_v1: (!before_activities.is_empty()).then_some(ScheduleTransition {
                before_input_sha256,
                before_activities,
            }),
            open_project_finishes_v1: open_project_finishes,
            linked_schedule_v1: linked_schedule,
            closed_links_v1: closed_links,
            compat_conversion_v1: None,
            // A project without activities has no Scheduled Finish: The 25.12 release leaves PROJECT.scd_end_date blank for
            // Hotel Project's DS and OP, scheduled with CR and HBTF-2. SAM wrote their Data Date.
            project_finish_v1: (!d.input.activities.is_empty()).then(|| outcome.forward_finish.clone()).flatten(),
            leveled_v1: false,
        };
        if next.document.source_xer.is_none() {
            for result in &calc.activities {
                if let Some(finish) = result.values.get("early_end_date").filter(|s| !s.is_empty()) {
                    next.activity_planned_finishes.entry(result.key.activity.clone()).or_insert_with(|| finish.clone());
                }
            }
        }
        next.calculation = Some(calc);
        next.prior_options_schedule_v1 = None;
        // Capturing a first planned finish is report metadata, not a change to
        // scheduling inputs and does not invalidate an accepted scenario.
        let changed_input = !json_same(&next.document.input, &self.document().input)?
            || !json_same(&next.document.settings, &self.document().settings)?;
        if changed_input {
            next.accepted_leveling = None;
        }
        if next.document.settings.level_during_scheduling && !in_group {
            // Level resources during scheduling (LEV-1): one independent project. A linked or
            // closed-peer Schedule runs only on the rules, which hold no assignments to level,
            // and the latest-finish-of-all-projects group Schedule is refused (LEV-3A).
            if open_project_finishes_present || linked_present || closed_present {
                return Err("Level resources during scheduling does not cover a linked, closed-peer or latest-finish-of-all-projects Schedule. Clear the option, or level the project group from Tools > Level Resources. Nothing was scheduled.".into());
            }
            next.accepted_leveling = Some(leveling::schedule_scenario(&next, self.revision(), self.schedule_peers.as_ref())?);
        }
        leveling::verify_saved(&next)?;
        use sam_domain::workspace::{MAX_PROJECT_DATA_BYTES, MAX_PROJECT_DATA_MIB};
        if sam_domain::json_len(&next).map_err(error)?.saturating_sub(next.document.xer_payload_allowance()) > MAX_PROJECT_DATA_BYTES {
            return Err(format!("Schedule result exceeds the {MAX_PROJECT_DATA_MIB} MiB project data limit; no changes staged"));
        }
        Ok((next, outcome.forward_finish))
    }
    fn stage_schedule_state(&mut self, next: ProjectState) {
        let notices = scheduling_options::post_schedule_notices(&self.state, &next);
        self.replace(next);
        self.notices.extend(notices);
    }
    #[cfg(feature = "local-store")]
    pub fn save(&mut self, store: &mut Workspace) -> Result<i64> {
        self.require_whole()?;
        if !self.dirty() {
            return Ok(self.revision);
        }
        let bytes = json(&self.state)?;
        if self.revision > 0 && self.state.document.input.project.id != self.stored_id {
            // A new Project ID: the stored project, its history, its workspace records and every other
            // project naming it move in one transaction, or nothing changes.
            let revision = project_rename::save_renamed(store, &self.stored_id, self.revision, &self.state)?;
            self.mark_saved(revision, bytes);
            return Ok(revision);
        }
        // field, a code type, a Global or EPS activity code) changes there too, in the same transaction, each at the
        // revision read here; a project changed meanwhile refuses the whole save.
        let followers = self.shared_followers(store)?;
        let revision = if !followers.is_empty() && self.state.calculation.as_ref().and_then(|c| c.closed_links_v1.as_ref()).is_none() {
            enterprise_sharing::save_group(store, &[(self.revision, &self.state, true)], &followers)?[0]
        } else if let Some(links) = self.state.calculation.as_ref().and_then(|c| c.closed_links_v1.as_ref()) {
            let project = self.document().input.project.id.as_str();
            let mut expected = BTreeMap::new();
            for link in links {
                if let Some(revision) = link.events.as_ref().and_then(|events| events.revision) {
                    let relationship = &link.relationship;
                    let peer = if relationship.predecessor.project == project {
                        &relationship.successor.project
                    } else {
                        &relationship.predecessor.project
                    };
                    if expected.insert(peer.as_str(), revision).is_some_and(|prior| prior != revision) {
                        return Err(format!("Closed peer {peer} has inconsistent approved revisions. Preview Schedule again."));
                    }
                }
            }
            if expected.is_empty() && followers.is_empty() {
                store.save(self.revision, &self.state)?
            } else {
                // A closed peer that also follows the enterprise change is saved once, as a follower, at the
                // revision the Schedule approved.
                for follower in &followers {
                    if expected.get(follower.project.as_str()).is_some_and(|approved| *approved != follower.revision) {
                        return Err(format!("Closed peer {} changed since its Schedule was approved. Preview Schedule again.", follower.project));
                    }
                }
                let peers = expected.into_iter()
.filter(|(id, _)| !followers.iter().any(|f| f.project == *id))
.map(|(id, revision)| Ok((revision, store.load(id)?.state)))
.collect::<Result<Vec<_>>>()?;
                let checked = peers.iter().map(|(revision, state)| (*revision, state, false));
                let shared = followers.iter().map(|f| (f.revision, &f.state, f.changed));
                store.save_project_group(std::iter::once((self.revision, &self.state, true)).chain(checked).chain(shared))?[0]
            }
        } else {
            // The bytes serialized above are the payload.
            match std::str::from_utf8(&bytes) {
                Ok(payload) => store.save_serialized(self.revision, &self.state, payload)?,
                Err(_) => store.save(self.revision, &self.state)?,
            }
        };
        self.mark_saved(revision, bytes);
        Ok(revision)
    }

    /// `save`, also storing the project's export base: the calculated XER file is built while the revision
    /// is written and goes into the same transaction. Only the plain single-project save does this; any other shape of
    /// save is `save`.
    #[cfg(feature = "local-store")]
    pub fn save_with_export_base(&mut self, store: &mut Workspace, obs: Option<&sam_domain::obs::Directory>) -> Result<i64> {
        self.require_whole()?;
        let simple = self.dirty() && self.state.calculation.as_ref().is_some_and(|c| c.closed_links_v1.is_none())
            && !(self.revision > 0 && self.state.document.input.project.id != self.stored_id)
            && self.shares_nothing_new();
        if !simple {
            return self.save(store);
        }
        let bytes = json(&self.state)?;
        let Ok(payload) = std::str::from_utf8(&bytes) else { return self.save(store) };
        let revision = {
            let session: &Session = self;
            std::thread::scope(|scope| {
                let maker = std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || session.new_export_base(obs)).ok();
                store.save_serialized_with_export_base(session.revision, &session.state, payload, || {
                    maker.and_then(|handle| handle.join().ok()).flatten()
                })
            })?
        };
        self.mark_saved(revision, bytes);
        Ok(revision)
    }

    /// No enterprise record another project can share changed since the project was read or last saved:
    /// a skim of the saved bytes, so an ordinary save of an imported project reads nothing more.
    fn shares_nothing_new(&self) -> bool {
        self.revision <= 0 || !adopt::eligible(&self.state.document)
            || (!self.saved_bytes.is_empty() && enterprise_sharing::unchanged_since(&self.saved_bytes, &self.state.document))
    }

    /// The other projects of the workspace that hold an enterprise object this save changes, each with the same change
    /// made. None for a native project, a new one, or a save that changes no shared record.
    #[cfg(feature = "local-store")]
    fn shared_followers(&self, store: &Workspace) -> Result<Vec<enterprise_sharing::Follower>> {
        if self.shares_nothing_new() {
            return Ok(Vec::new());
        }
        enterprise_sharing::followers_in(store, self.revision, &self.state)
    }

    fn mark_saved(&mut self, revision: i64, bytes: Vec<u8>) {
        self.revision = revision;
        // Whatever was saved is stored under the state's own Project ID.
        self.stored_id.clone_from(&self.state.document.input.project.id);
        self.saved_bytes = std::sync::Arc::new(bytes);
        self.dirty = false;
        self.notices.clear();
        self.pending_leveling_cleanup = false;
    }
    /// Stage a recovery as an ordinary undoable edit; the next save creates a new revision.
    #[cfg(feature = "local-store")]
    pub fn restore(&mut self, store: &Workspace, revision: i64) -> Result<()> {
        self.require_whole()?;
        resource_distribution::require_unplanned_recovery(self.document())?;
        // The workspace holds the history under the stored Project ID; a revision saved under an earlier ID is
        // restored under the project's current one.
        let historical = store.load_revision(&self.stored_id, revision)?;
        if !self.dirty() && revision == self.revision() { return Ok(()); }
        let Some((previous, mut notices)) = restored(&self.state, historical, revision)? else { return Ok(()) };
        let pending_leveling_cleanup = !notices.is_empty();
        notices.extend(baselines::notices(&previous));
        let saved = store
.load_revision(&self.stored_id, self.revision())
.ok()
.and_then(|state| project_rename::reidentify(state, &self.document().input.project.id).ok());
        notices.extend(baselines::recovery_notices(
            &self.state,
            &previous,
            saved.as_ref(),
            self.revision(),
));
        self.replace(previous);
        self.pending_leveling_cleanup = pending_leveling_cleanup;
        self.notices = notices;
        self.update_dirty();
        Ok(())
    }
    pub fn export_xer(
        &self,
        path: &Path,
        exported_on: &str,
        currency: &str,
) -> Result<sam_exchange::project_export::ExportReport> {
        self.export_xer_with_obs(path, exported_on, currency, None)
    }
    /// The same export; a SAM-native project also gets the OBS table and its responsible managers' obs_id when the
    /// enterprise OBS is given (STRUCTURE-004). An imported project keeps its retained source's obs_id.
    pub fn export_xer_with_obs(
        &self,
        path: &Path,
        exported_on: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
) -> Result<sam_exchange::project_export::ExportReport> {
        // Legacy in-process callers have no export review on which to accept
        // omitted snapshots or scenario results.
        // An imported project leveled on the standard rules exports its leveled dates.
        if self.compat_leveled_calculation()?.is_none() {
            }
        let mode = if self.state.displayed_calculation().is_some() {
            xer_export::Mode::Calculated
        } else {
            xer_export::Mode::Inputs
        };
        let (preview, bytes) = self.stage_xer_export(path, exported_on, currency, obs, mode)?;
        xer_export::publish(path, &bytes)?;
        Ok(preview.report)
    }
    pub fn export_project(&self, path: &Path) -> Result<()> {
        write_new(path, &self.export_project_bytes()?)
    }
    /// SAM's own project file as bytes: the inputs alone when that is all there is (every version of SAM reads it), else the whole
    /// project with its baselines, layouts, leveled result, saved earned value inputs and scheduled dates (`ProjectFile`). Nothing
    /// is written (the browser downloads it).
    pub fn export_project_bytes(&self) -> Result<Vec<u8>> {
        let state = &self.state;
        if state.performance_inputs.is_none() && state.activity_layouts.is_empty() && state.baselines.is_empty() && state.baseline_assignments.is_empty()
            && state.accepted_leveling.is_none() && state.leveling_options.is_none()
        {
            return self.export_document_only_bytes();
        }
        self.whole_project_bytes()
    }
    /// The whole project, its scheduled dates included, also when it has nothing else beyond its inputs (what a.schd holds).
    pub fn whole_project_bytes(&self) -> Result<Vec<u8>> {
        self.require_whole()?;
        let mut state = self.state.clone();
        // A reflection's working copy belongs to this workspace, and results of a linked project group name projects the file does
        // not hold: Schedule gives them again where the project is imported.
        state.reflections.clear();
        if state.calculation.as_ref().is_some_and(|c| c.linked_schedule_v1.is_some() || c.closed_links_v1.is_some() || c.open_project_finishes_v1.is_some()) {
            state.calculation = None;
        }
        let bytes = json(&ProjectFile { sam_project_file: PROJECT_FILE_VERSION, state })?;
        let limit = sam_domain::workspace::MAX_PROJECT_JSON_BYTES;
        if bytes.len() > limit {
            return Err(format!("With its baselines this project is larger than the {limit} bytes SAM reads back. Use Workspace > Backup instead. Nothing was written."));
        }
        Ok(bytes)
    }
    /// Explicit input-only export. Caller must disclose that workspace baselines,
    /// assignments and calculations are excluded; ordinary UI export uses the guard above.
    pub fn export_document_only(&self, path: &Path) -> Result<()> {
        write_new(path, &self.export_document_only_bytes()?)
    }
    /// The input-only export as bytes; nothing is written.
    pub fn export_document_only_bytes(&self) -> Result<Vec<u8>> {
        // Use the same compact representation bounded by validate/import. Pretty
        // printing a retained byte array can otherwise exceed our own read limit.
        json(self.document())
    }
    pub fn export_xer_names(
        &self,
        path: &Path,
) -> Result<sam_exchange::source_names::ExportReport> {
        let (bytes, report) = self.export_xer_names_bytes()?;
        write_new(path, &bytes)?;
        Ok(report)
    }
    /// The edited-names XER as bytes, with its report; nothing is written (the browser downloads the bytes).
    pub fn export_xer_names_bytes(&self) -> Result<(Vec<u8>, sam_exchange::source_names::ExportReport)> {
        validate(self.document())?;
        let export = sam_exchange::source_names::export(self.document())?;
        Ok((export.bytes, export.report))
    }
    pub fn export_original_xer(&self, path: &Path) -> Result<()> {
        validate(self.document())?;
        let source = self.document().original_source_xer.as_ref()
.or(self.document().source_xer.as_ref())
.ok_or("This project has no attached source schedule")?;
        sam_exchange::xml_import::xer_export_guard(source)?;
        // A project made from XML holds a typed XER-shaped projection, not an export: its XER form is written.
        match sam_exchange::xml_import::xer_form_of_source(source, &self.document().input.project.data_date)? {
            Some(form) => write_new(path, &form.bytes),
            None => write_new(path, &source.bytes),
        }
    }
    pub fn export_xer_source_edits(
        &self,
        path: &Path,
) -> Result<sam_exchange::source_names::ExportReport> {
        let (bytes, report) = self.export_xer_source_edits_bytes()?;
        write_new(path, &bytes)?;
        Ok(report)
    }
    /// The source-edits XER as bytes, with its report; nothing is written (the browser downloads the bytes).
    pub fn export_xer_source_edits_bytes(&self) -> Result<(Vec<u8>, sam_exchange::source_names::ExportReport)> {
        validate(self.document())?;
        let export = sam_exchange::source_codes::export(self.document())?;
        Ok((export.bytes, export.report))
    }
    pub fn export_csv(&self, path: &Path) -> Result<()> {
        write_new(path, &self.export_csv_bytes()?)
    }
    /// The dated-results CSV as bytes; nothing is written (the browser downloads the bytes).
    pub fn export_csv_bytes(&self) -> Result<Vec<u8>> {
        let scheduled = self
.state
.calculation
.as_ref()
.ok_or("Schedule this project before exporting dated results")?;
        if !current(self.document(), scheduled)? {
            return Err("Calculation is stale; schedule again".into());
        }
        let leveled = self.output_calculation()?;
        let calc = leveled.as_ref().unwrap_or(scheduled);
        fn cell(s: &str) -> String {
            let value = if s.starts_with(['=', '+', '-', '@']) {
                format!("'{s}")
            } else {
                s.into()
            };
            format!("\"{}\"", value.replace('"', "\"\""))
        }
        let mut rows: Vec<String>=vec!["Project ID,Activity ID,Activity Name,WBS,Original Duration (h),Remaining Early Start,Remaining Early Finish,Late Start,Late Finish,Total Float (h),Free Float (h),Status,Actual Start,Actual Finish,Remaining Duration (h)".into()];
        let has_conflicts = calc
.activities
.iter()
.any(|row| row.values.contains_key("relationship_conflicts_v1"));
        if has_conflicts {
            rows[0].push_str(",Relationship Conflicts");
        }
        let has_resources = calc
.activities
.iter()
.any(|r| r.values.contains_key(sam_domain::assignments::RESULT_FIELD));
        if has_resources {
            rows[0].push_str(",Resource Allocations (exact h per working h)");
        }
        let has_actual_units = self
.document()
.input
.activities
.iter()
.flat_map(|a| &a.resources)
.any(|v| v.get("actual_units_hours").is_some());
        if has_actual_units {
            rows[0].push_str(",Assignment Inputs (hours)");
        }
        let has_costs = calc
.activities
.iter()
.any(|r| r.values.contains_key(sam_domain::costs::RESULT_FIELD));
        if has_costs {
            rows[0].push_str(",Assignment Costs (exact local money JSON)");
        }
        for r in &calc.activities {
            let a = self
.document()
.input
.activities
.iter()
.find(|a| a.id == r.key.activity)
.ok_or("Missing calculated activity")?;
            let mut values = vec![
                r.key.project.clone(),
                a.id.clone(),
                self.document().activity_names[&a.id].clone(),
                a.wbs.clone(),
                a.duration_hours.to_string(),
            ];
            for key in [
                "early_start_date",
                "early_end_date",
                "late_start_date",
                "late_end_date",
                "total_float_hr_cnt",
                "free_float_hr_cnt",
            ] {
                values.push(
                    r.values
.get(key)
.ok_or("Incomplete calculated result")?
.clone(),
);
            }
            values.extend([
                a.status.clone(),
                a.actual_start.clone().unwrap_or_default(),
                a.actual_finish.clone().unwrap_or_default(),
                if a.activity_type == "resource_dependent" {
                    r.values
.get("remain_drtn_hr_cnt")
.ok_or("Missing Resource Dependent calculated duration")?
.clone()
                } else {
                    a.remaining_duration_hours
.unwrap_or(a.duration_hours)
.to_string()
                },
            ]);
            if has_conflicts {
                values.push(
                    r.relationship_conflicts()?
.iter()
.map(|c| c.message(str::to_owned))
.collect::<Vec<_>>()
.join("\n"),
);
            }
            if has_resources {
                let allocations: Vec<sam_domain::assignments::ResourceCalculation> = r
.values
.get(sam_domain::assignments::RESULT_FIELD)
.map(|v| serde_json::from_str(v).map_err(error))
.transpose()?
.unwrap_or_default();
                values.push(
                    allocations
.iter()
.map(|a| {
                            if a.start.is_empty() && a.finish.is_empty() {
                                return format!(
                                    "{}: planned {} h/h; remaining {} h/h; no remaining allocation",
                                    a.resource_id,
                                    a.planned_units_per_hour,
                                    a.remaining_units_per_hour
);
                            }
                            format!(
                                "{}: planned {} h/h; remaining {} h/h; {} to {}",
                                a.resource_id,
                                a.planned_units_per_hour,
                                a.remaining_units_per_hour,
                                a.start,
                                a.finish
)
                        })
.collect::<Vec<_>>()
.join("\n"),
);
            }
            if has_actual_units {
                values.push(
                    a.resources
.iter()
.map(sam_domain::assignments::ResourceAssignment::read)
.collect::<Result<Vec<_>>>()?
.iter()
.map(|r| {
                            format!(
                                "{}: planned {} h; actual {} h; remaining {} h",
                                r.resource_id,
                                r.planned_units_hours,
                                r.actual_units_hours.as_deref().unwrap_or("not entered"),
                                r.remaining_units_hours
)
                        })
.collect::<Vec<_>>()
.join("\n"),
);
            }
            if has_costs {
                values.push(
                    r.values
.get(sam_domain::costs::RESULT_FIELD)
.cloned()
.unwrap_or_default(),
);
            }
            rows.push(values.iter().map(|s| cell(s)).collect::<Vec<_>>().join(","));
        }
        Ok((rows.join("\r\n") + "\r\n").into_bytes())
    }
}
/// True when every resource the edit adds, removes or changes is named nowhere an assignment, a resource detail or the
/// activities could use it, so no calculated date can depend on it.
fn directory_edit_is_unreferenced(before: &ProjectDocument, after: &ProjectDocument) -> bool {
    let mut touched = std::collections::BTreeSet::new();
    for r in before.resource_directory.iter() {
        if !after.resource_directory.iter().any(|a| json(a).ok() == json(r).ok()) { touched.insert(r.id.clone()); }
    }
    for r in after.resource_directory.iter() {
        if !before.resource_directory.iter().any(|a| json(a).ok() == json(r).ok()) { touched.insert(r.id.clone()); }
    }
    let Ok(activities) = serde_json::to_string(&after.input.activities) else { return false };
    let Ok(details) = serde_json::to_string(&after.resource_details) else { return false };
    touched.iter().all(|id| {
        let quoted = serde_json::to_string(id).unwrap_or_default();
        !activities.contains(&quoted) && !details.contains(&quoted)
    })
}
fn input_fingerprint(doc: &ProjectDocument) -> Result<String> {
    sam_domain::sha256_of_json(&(&doc.input, &doc.resource_directory)).map_err(error)
}
/// A Material assignment lives in the resource details, not in an activity's
/// hour assignments. Longest Path membership is refused for it as for an hour
/// assignment. (A role assignment needs hour assignments on the activity first.)
fn has_detail_assignments(doc: &ProjectDocument) -> bool {
    doc.resource_details.iter().any(|v| {
        v["kind"].as_str() == Some("sam_material_quantity_v1")
    })
}

/// The inputs an imported project's own Schedule (and Level Resources) calculates on: the assignments and resources
/// typed from its retained file (`resource_copy::schedule_projection`) when it holds them. Task Dependent activities: a
/// project whose assignments cannot be typed from its file still schedules, as before (its TASKRSRC rows then keep the
/// file's values and the calculated export names each one); Resource Dependent dates need them, so that projection's
/// refusal stands.
pub(crate) fn schedule_projection_for(d: &ProjectDocument) -> Result<Option<resource_copy::ScheduleProjection>> {
    if !assignments::retained_assignments(d) {
        return Ok(None);
    }
    match resource_copy::schedule_projection(d) {
        Ok(projection) => Ok(Some(projection)),
        Err(_) if !assignments::retained_resource_dependent(d) => Ok(None),
        Err(error) => Err(error),
    }
}

/// A linked-group member's calculation inputs: an imported project with Resource Dependent activities is calculated on
/// the assignments and resources typed from its retained file (`schedule_projection_for`), as its own Schedule does
/// (fuzzfix2: a multi-project group refused such members); any other member on its own inputs.
pub(crate) fn linked_member_projection(d: &ProjectDocument) -> Result<Option<resource_copy::ScheduleProjection>> {
    if assignments::retained_resource_dependent(d) { schedule_projection_for(d) } else { Ok(None) }
}

/// What `calculate_one` does after the engine runs on a projection: the Material rows' results, and each updated
/// activity keeping the document's own (retained) assignments.
pub(crate) fn finish_projected_outcome(
    d: &ProjectDocument,
    projection: &resource_copy::ScheduleProjection,
    outcome: &mut sam_engine::ScheduleOutcome,
) -> Result<()> {
    sam_engine::attach_extra_assignments(&projection.input, &projection.extra, &mut outcome.activities)?;
    let mut own_activities = BTreeMap::new();
    if !outcome.updated_activities.is_empty() {
        for activity in &d.input.activities {
            own_activities.entry(activity.id.as_str()).or_insert(activity);
        }
    }
    for (id, updated) in outcome.updated_activities.iter_mut() {
        if let Some(own) = own_activities.get(id.as_str()) {
            updated.resources = own.resources.clone();
        }
    }
    Ok(())
}

/// One project's engine calculation: its own inputs, or, for an imported project with Resource Dependent
/// activities, the assignments and resources typed from its retained file (`resource_copy::schedule_projection`,
/// document's own (retained) assignments.
/// A date past what Schedule can calculate, said so a planner can act on it: the activity with the most remaining work
/// and how much, since a mistyped Remaining Duration is the usual cause (end test pass, 4 Dec 2026: a progress sheet
/// left one activity with about ten years remaining and Schedule only said "Calculated date is outside the calculation
/// horizon").
fn beyond_horizon_words(d: &ProjectDocument, error: String) -> String {
    if !error.contains("calculation horizon") {
        return error;
    }
    let longest = d.input.activities.iter()
.filter(|a| a.status != "completed")
.map(|a| (a.remaining_duration_hours.unwrap_or(a.duration_hours), a))
.max_by_key(|(h, _)| h.minutes());
    match longest {
        Some((hours, a)) => format!(
            "Schedule cannot place every date: the work runs past the dates SAM can calculate. The activity with the most \
             remaining work is {} ({} working hours left): check its Remaining Duration, then Schedule again. ({error})",
            a.id,
            hours.minutes() / 60
),
        None => error,
    }
}

pub(crate) fn calculate_one(d: &ProjectDocument, group_finish: Option<&str>) -> Result<sam_engine::ScheduleOutcome> {
    // An imported project may hold relationship loops (the standard behaviour imports them); Schedule stops on them as expected.
    if let Some(refusal) = schedule_log::loop_refusal(d) {
        return Err(refusal);
    }
    let projected = schedule_projection_for(d)?;
    let (input, directory) = match &projected {
        Some(projection) => (&projection.input, projection.directory.as_slice()),
        None => (&d.input, d.resource_directory.as_slice()),
    };
    let mut outcome = sam_engine::calculate_schedule_with_detail_assignments(input, &d.settings, directory, group_finish, has_detail_assignments(d))
.map_err(|e| beyond_horizon_words(d, e))?;
    if let Some(projection) = &projected {
        finish_projected_outcome(d, projection, &mut outcome)?;
    }
    carry_scheduled_remaining(d, &mut outcome);
    Ok(outcome)
}

/// A curved In Progress Task Dependent Fixed Units or Fixed Units/Time activity leaves Schedule with the Remaining Duration its remaining
/// units give over their Units/Time, as the reference's own Schedule leaves it.
/// The dates, float and every other result stay what the calculation gave. The updated activity is the document's own with that duration,
/// so the Activities table, the saved project and the calculated export agree (`sam_exchange::source_schedule::scheduled_remaining_durations`).
fn carry_scheduled_remaining(d: &ProjectDocument, outcome: &mut sam_engine::ScheduleOutcome) {
    for (id, hours) in sam_exchange::source_schedule::scheduled_remaining_durations(d) {
        let Some(own) = d.input.activities.iter().find(|a| a.id == id) else { continue };
        let mut updated = outcome.updated_activities.get(&id).cloned().unwrap_or_else(|| own.clone());
        updated.remaining_duration_hours = Some(hours);
        if let Some(result) = outcome.activities.iter_mut().find(|r| r.key.activity == id) {
            result.values.insert("remain_drtn_hr_cnt".into(), hours.to_string());
        }
        outcome.updated_activities.insert(id, updated);
    }
}
fn current(doc: &ProjectDocument, calc: &CalculatedSchedule) -> Result<bool> {
    if compat_conversion::is_legacy(doc) {
        return Ok(false);
    }
    let support = if calc.linked_schedule_v1.is_some() || calc.closed_links_v1.is_some() {
        require_retained_source_schedule_support(doc)
    } else {
        require_source_support(doc)
    };
    if support.is_err()
        || calc.input_sha256 != input_fingerprint(doc)?
        || calc.settings_sha256 != sha256(&json(&doc.settings)?)
        || calc.profile != sam_engine::profile(&doc.settings)
    {
        return Ok(false);
    }
    if calc.engine_source_sha256 == sam_engine::source_hash() {
        return Ok(true);
    }
    // The source stamp includes workspace.rs. Changes to ID validation changed it
    // even for identical schedules, and so does a correction that this schedule does
    // not meet. Only accept these builds after replaying the
    // entire calculation, including any transition, with today's rules.
    const PREVIOUS: [&str; 4] = [
        // The published 0.4.3 to 0.4.7: 0.4.8 corrects dates, float and units of uncommon setups, so a schedule it calculates
        // differently needs Schedule again and every other one stays as saved.
        "4eee024f772ee7227dab734eed593b8d190e98b30c91c2d3590980ed2fdb9a36",
        // The published 0.4.2 (public tree _pub042c): 0.4.3 changed only ID validation in workspace.rs and expenses.rs.
        "64431cabc143b10aa48be29c500980aee523c1b94df2a494e199d82dd96161bc",
        "8b6fcf169cbae02f23fefc8aea75257dfc47331696ab90f7f301e04fa21f89bc",
        "337749efae0fd64179cbec2cfadbce34d47b62e19153a09f89be6d20abd9f640",
    ];
    Ok(PREVIOUS.contains(&calc.engine_source_sha256.as_str())
        && verify_saved_calculation(doc, calc)? == Some(true))
}

/// The checksums of the states whose saved dates this program has compared with a fresh calculation, the latest last.
static CHECKED: std::sync::Mutex<std::collections::VecDeque<String>> = std::sync::Mutex::new(std::collections::VecDeque::new());
const MOST_CHECKED: usize = 512;

fn already_checked(digest: &str) -> bool {
    CHECKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|one| one == digest)
}

/// The bytes of a project as it is saved right after this program calculated it: whoever changes it next does not have the
/// same dates worked out a second time only to compare them. A leveling is still checked, so a project with one is not kept here.
pub fn remember_calculated(state: &ProjectState, saved: &[u8]) {
    if state.calculation.is_some() && state.accepted_leveling.is_none() && state.prior_options_schedule_v1.is_none() {
        let digest = sha256(saved);
        if !already_checked(&digest) { remember_checked(digest); }
    }
}

fn remember_checked(digest: String) {
    let mut checked = CHECKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if checked.len() >= MOST_CHECKED { checked.pop_front(); }
    checked.push_back(digest);
}

/// Somebody who may not see costs has the saved dates without what the assignments cost (reader_view.rs), so that is not
/// compared with a fresh calculation.
pub(crate) fn leave_out_unsaved_costs(fresh: &mut [sam_domain::ActivityResult], saved: &[sam_domain::ActivityResult]) {
    use sam_domain::costs::RESULT_FIELD;
    if saved.iter().any(|activity| activity.values.contains_key(RESULT_FIELD)) { return; }
    for activity in fresh { activity.values.remove(RESULT_FIELD); }
}

/// `historical`, saved as `revision` of this project, as it is put back over `current`: under the project's ID of today and
/// without its calculated dates, which the next Schedule gives again. What changes only through a review of its own (codes,
/// thresholds, summaries, fields of the structure, reflections) must be as it is now. None when nothing would change.
pub fn restored(current: &ProjectState, historical: ProjectState, revision: i64) -> Result<Option<(ProjectState, Vec<String>)>> {
    let mut previous = project_rename::reidentify(historical, &current.document.input.project.id)?;
    resource_distribution::require_unplanned_recovery(&previous.document)?;
    compat_conversion::require_conversion_record(&previous.document, "Nothing was restored.")?;
    sam_domain::structure_codes::require_unchanged_by_recovery(Some(&current.document.structure_codes), &previous.document)?;
    sam_domain::thresholds::require_unchanged_by_recovery(Some(&current.document.thresholds), &previous.document)?;
    sam_domain::summaries::require_unchanged_by_recovery(Some(&current.summaries), &previous.summaries)?;
    sam_domain::subject_udf::require_unchanged_by_recovery(Some(&current.document.subject_udfs), &previous.document)?;
    sam_domain::reflections::require_unchanged_by_recovery(Some(&current.reflections), &previous.reflections)?;
    baselines::validate_saved(&previous)?;
    validate(&previous.document)?;
    if json(&previous)? == json(current)? { return Ok(None); }
    previous.calculation = None;
    previous.prior_options_schedule_v1 = None;
    let notices = leveling::reconcile_saved(&mut previous, revision)?;
    Ok(Some((previous, notices)))
}

fn verify_saved_calculation(doc: &ProjectDocument, calc: &CalculatedSchedule) -> Result<Option<bool>> {
    // Closed-peer links stand alone for one project, or ride with a linked group's graph (B03).
    if calc.closed_links_v1.is_some() && calc.linked_schedule_v1.is_none() && calc.open_project_finishes_v1.is_some() {
        return Ok(Some(false));
    }
    if let Some(finishes) = &calc.open_project_finishes_v1
        && (doc.settings.float_end_date != "all_projects"
            || finishes.len() < 2
            || !finishes.contains_key(&doc.input.project.id)
            || finishes.iter().any(|(id, finish)| saved_project_identity(id).is_err() || validation::date(finish).is_err()))
    {
        return Ok(Some(false));
    }
    let mut before = doc.clone();
    let mut transition_count = 0;
    if let Some(transition) = &calc.transition_v1 {
        for activity in &mut before.input.activities {
            if let Some(prior) = transition.before_activities.get(&activity.id) {
                if prior.id != activity.id {
                    return Ok(Some(false));
                }
                *activity = prior.clone();
                transition_count += 1;
            }
        }
        if transition_count == 0 || transition_count != transition.before_activities.len()
            || input_fingerprint(&before)? != transition.before_input_sha256
            || validate(&before).is_err()
        {
            return Ok(Some(false));
        }
    }
    let required = if (calc.linked_schedule_v1.is_some() || calc.closed_links_v1.is_some()) && !assignments::retained_resource_dependent(&before) {
        require_local_assignment_calculation(&before)
    } else {
        assignments::require_schedule_calculation(&before)
    };
    let recomputed = required.and_then(|()| {
        if let Some(linked) = &calc.linked_schedule_v1 {
            project_group::replay_linked_schedule(&before, linked, calc.open_project_finishes_v1.as_ref(), calc.closed_links_v1.as_deref())
        } else if let Some(closed) = &calc.closed_links_v1 {
            closed_project::calculate(&before, closed)
        } else {
            calculate_one(&before, calc.group_finish())
        }
    });
    let Ok(mut outcome) = recomputed else {
        return Ok(if calc.transition_v1.is_some() || calc.open_project_finishes_v1.is_some()
            || calc.linked_schedule_v1.is_some() || calc.closed_links_v1.is_some() { Some(false) } else { None });
    };
    if let Some(finishes) = &calc.open_project_finishes_v1
        && outcome.forward_finish.as_ref() != finishes.get(&doc.input.project.id)
    {
        return Ok(Some(false));
    }
    if calc.project_finish_v1.is_some() && calc.project_finish_v1 != outcome.forward_finish {
        return Ok(Some(false));
    }
    leave_out_unsaved_costs(&mut outcome.activities, &calc.activities);
    if outcome.updated_activities.len() != transition_count
        || json(&outcome.activities)? != json(&calc.activities)?
    {
        return Ok(Some(false));
    }
    for (prior, saved) in before.input.activities.iter().zip(&doc.input.activities) {
        let expected = outcome.updated_activities.get(&saved.id).unwrap_or(prior);
        if json(expected)? != json(saved)? {
            return Ok(Some(false));
        }
    }
    Ok(Some(true))
}
pub fn source_report(doc: &ProjectDocument) -> Result<sam_exchange::project_import::ImportReport> {
    let mut report = report_retained_source(doc)?;
    report.include_calculation_check(&doc.input, &doc.settings);
    if let Some(source) = &doc.original_source_xer {
        sam_exchange::project_import::packet_metadata_for_document(doc)?
.for_document(&doc.interproject_relationships)
.annotate_report(&mut report);
        report.notes.push(format!(
            "Export Original Source returns the unchanged {}-byte input (SHA-256 {}).",
            source.bytes.len(), source.sha256,
));
    }
    Ok(report)
}

fn report_retained_source(doc: &ProjectDocument) -> Result<sam_exchange::project_import::ImportReport> {
    let source = doc
.source_xer
.as_ref()
.ok_or("This project has no attached source schedule")?;
    if source.bytes.len() > sam_exchange::project_import::MAX_SOURCE_BYTES
        || sha256(&source.bytes) != source.sha256
    {
        return Err("Attached source schedule failed its size/checksum check".into());
    }
    let context = sam_exchange::project_import::ImportContext::from_settings(&doc.settings);
    let read = || -> Result<sam_exchange::project_import::ImportReport> {
        let encoding = sam_exchange::TextEncoding::parse(&source.encoding)?;
        Ok(sam_exchange::project_import::preview_source_cached(&source.bytes, encoding, &context)?.report.clone())
    };
    // Kept beside the projection, which is large: every change of an imported project asks for the report alone. A project read
    // against a database's own records (`current_global_data`) is not kept, as there.
    static REPORTS: sam_domain::recent::Recent<std::sync::Arc<sam_exchange::project_import::ImportReport>> = sam_domain::recent::Recent::new();
    if sam_exchange::project_import::current_global_data().is_some() { return read(); }
    let (project, key) = (doc.input.project.id.as_str(), format!("{}|{}|{context:?}", source.sha256, source.encoding));
    if let Some(report) = REPORTS.get(project, &key) { return Ok((*report).clone()); }
    let report = read()?;
    REPORTS.put(project, key, source.bytes.len(), std::sync::Arc::new(report.clone()));
    Ok(report)
}
pub(crate) fn require_source_support(doc: &ProjectDocument) -> Result<()> {
    if !doc.interproject_relationships.is_empty() {
        return Err("Interproject relationships require linked-project scheduling. Open both endpoint projects, then schedule the group.".into());
    }
    require_retained_source_schedule_support(doc)
}

/// The status indicator uses the same retained-input check as Schedule. Source
/// Report also describes the original import and can have separate diagnostics.
pub fn source_blocks_schedule(doc: &ProjectDocument) -> bool {
    doc.source_xer.is_some() && require_retained_source_schedule_support(doc).is_err()
}

fn require_retained_source_schedule_support(doc: &ProjectDocument) -> Result<()> {
    if doc.source_xer.is_some() {
        let report = report_retained_source(doc)?;
        if !report.calculation_blockers.is_empty() {
            return Err(format!(
                "Calculation blocked by retained source schedule: {}. Original inputs remain available for recovery/export.",
                report.calculation_blockers.join("; ")
));
        }
    }
    Ok(())
}
pub fn preview_xer(
    path: &Path,
    encoding: sam_exchange::TextEncoding,
    context: sam_exchange::project_import::ImportContext,
) -> Result<sam_exchange::project_import::Preview> {
    let bytes = read_xer(path)?;
    sam_exchange::check_incoming_xer(&bytes, Some(encoding))?;
    let preview = sam_exchange::project_import::preview(bytes, encoding, context)?;
    sam_exchange::require_whole_file(&preview.report.notes)?;
    validate(&preview.document)?;
    validation::validate_new_ids(&preview.document)?;
    validation::validate_new_source_resources(&preview.document)?;
    Ok(preview)
}

pub fn preview_workspace_xer(
    path: &Path,
    encoding: sam_exchange::TextEncoding,
    context: sam_exchange::project_import::ImportContext,
) -> Result<Vec<sam_exchange::project_import::Preview>> {
    import_safety::note_source(path);
    preview_workspace_xer_bytes(read_xer_file(path)?, encoding, context)
}

/// The global records a workspace already holds, as the database an XER import goes into: its global
/// calendar catalog, each calendar found by its catalog ID. Resources and roles of a workspace are per project, so
/// none is listed. Actions are the standard wizard defaults (Keep Existing).
#[cfg(feature = "local-store")]
pub fn workspace_global_data(store: &Workspace) -> Result<sam_exchange::project_import::GlobalData> {
    let mut data = sam_exchange::project_import::GlobalData::default();
    for (id, entry) in store.global_calendars()? {
        if let Some(calendar) = entry.calendar {
            data.calendars.push(sam_exchange::project_import::ExistingCalendar { name: id, calendar });
        }
    }
    data.currencies = workspace_currencies(&store.currency_dictionary()?.dictionary);
    Ok(data)
}

/// The currencies of a workspace's saved dictionary as the database's CURRTYPE records (a new workspace holds the standard 17).
/// The built-in dictionary of an older workspace never saved (one currency) adds none: its imports and exports keep the
/// file's own currencies, as before (xerformat3).
pub(crate) fn workspace_currencies(dictionary: &sam_domain::currencies::Dictionary) -> Vec<sam_exchange::project_import::ExistingCurrency> {
    if dictionary.currencies.len() < 2 {
        return Vec::new();
    }
    sam_exchange::project_import::GlobalData::currencies_of_dictionary(dictionary)
}

/// Environment SAM_IMPORT_GLOBAL_DATA: `none` adds nothing, `new-database` adds the global records of a new database (the
/// capture runs' starting state), or a path to a GlobalData JSON file. Records the workspace already holds win
/// over the added ones. Used by scripted comparisons so SAM and start from the same database.
pub fn with_environment_global_data(mut data: sam_exchange::project_import::GlobalData) -> Result<sam_exchange::project_import::GlobalData> {
    let Ok(spec) = std::env::var("SAM_IMPORT_GLOBAL_DATA") else { return Ok(data) };
    let added = match spec.trim() {
        "" | "none" => return Ok(data),
        name if sam_domain::legacy_names::is_new_database_choice(name) => sam_exchange::project_import::GlobalData::compat_new_database(),
        path => sam_compare::read_json(Path::new(path))?,
    };
    for c in added.calendars {
        if !data.calendars.iter().any(|e| e.name == c.name) { data.calendars.push(c); }
    }
    for r in added.resources { if !data.resources.contains(&r) { data.resources.push(r); } }
    for r in added.roles { if !data.roles.contains(&r) { data.roles.push(r); } }
    for c in added.currencies {
        if !data.currencies.iter().any(|e| e.short_name == c.short_name) { data.currencies.push(c); }
    }
    Ok(data)
}

/// `preview_workspace_xer` into a database that already holds `globals` (same-name global calendars are reused, as
/// The standard import does).
pub fn preview_workspace_xer_into(
    path: &Path,
    encoding: sam_exchange::TextEncoding,
    context: sam_exchange::project_import::ImportContext,
    globals: &sam_exchange::project_import::GlobalData,
) -> Result<Vec<sam_exchange::project_import::Preview>> {
    sam_exchange::project_import::with_global_data(globals, || preview_workspace_xer(path, encoding, context))
}

/// As `preview_workspace_xer_into`, with the file's code page as a person says it (`sam_exchange::code_page::told`).
pub fn preview_workspace_xer_told(
    path: &Path,
    encoding: &str,
    context: sam_exchange::project_import::ImportContext,
    globals: &sam_exchange::project_import::GlobalData,
) -> Result<Vec<sam_exchange::project_import::Preview>> {
    if let Ok(encoding) = sam_exchange::TextEncoding::parse(encoding) { return preview_workspace_xer_into(path, encoding, context, globals); }
    let (bytes, encoding) = sam_exchange::code_page::told(read_xer_file(path)?, encoding)?;
    sam_exchange::project_import::with_global_data(globals, || preview_workspace_xer_bytes(bytes, encoding, context))
}

fn preview_workspace_xer_bytes(
    bytes: Vec<u8>,
    encoding: sam_exchange::TextEncoding,
    context: sam_exchange::project_import::ImportContext,
) -> Result<Vec<sam_exchange::project_import::Preview>> {
    let bytes = sam_exchange::xer_zip::unpack_if_zip(bytes)?;
    sam_exchange::check_incoming_xer(&bytes, Some(encoding))?;
    let previews = sam_exchange::project_import::preview_workspace(bytes, encoding, context)?;
    for preview in &previews {
        sam_exchange::require_whole_file(&preview.report.notes)?;
        validate(&preview.document)?;
        validation::validate_new_ids(&preview.document)?;
        validation::validate_new_source_resources(&preview.document)?;
    }
    Ok(previews)
}

#[cfg(feature = "local-store")]
pub fn import_workspace_projects(
    store: &mut Workspace,
    documents: Vec<ProjectDocument>,
) -> Result<Vec<i64>> {
    for document in &documents {
        compat_conversion::require_conversion_record(document, "Nothing was created.")?;
    }
    let sessions = documents.into_iter().map(Session::new).collect::<Result<Vec<_>>>()?;
    // r23-import (B7): a verified copy of the whole workspace first, and a record of what was added for Undo Last Import.
    let backup = import_safety::before_import(store)?;
    let revisions = store.create_projects(sessions.iter().map(Session::state))?;
    let items = sessions.iter().zip(&revisions).map(|(session, revision)| import_safety::ImportedItem {
        project_id: session.document().input.project.id.clone(),
        name: session.document().name.clone(),
        kind: import_safety::Kind::Added,
        revision_before: None,
        revision_after: *revision,
    }).collect();
    import_safety::record_import(store, &backup, items);
    Ok(revisions)
}

pub fn read_xer(path: &Path) -> Result<Vec<u8>> {
    sam_exchange::xer_zip::unpack_if_zip(read_xer_file(path)?)
}

fn read_xer_file(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    // A ZIP archive may be larger than the XER it holds, so read up to the archive limit and unpack it
    // (EXCHANGE-001 part 3, sam_exchange::xer_zip). Plain XER has a separate semantic limit.
    std::fs::File::open(path)
.map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?
.take(sam_exchange::xer_zip::MAX_ARCHIVE_BYTES as u64 + 1)
.read_to_end(&mut bytes)
.map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    Ok(bytes)
}

/// SAM's own project file with everything the project holds (from 0.4.8; earlier versions wrote the inputs alone, and refused a
/// project with baselines or layouts). The state is the one a workspace saves, so reading it back makes every check opening does.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile {
    sam_project_file: u32,
    state: ProjectState,
}
const PROJECT_FILE_VERSION: u32 = 2;

/// Whether the bytes are a `ProjectFile`, and of which version: its first member says so.
fn project_file_version(bytes: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(&bytes[..bytes.len().min(200)]).unwrap_or_else(|e| std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or(""));
    let rest = text.trim_start_matches('\u{feff}').trim_start().strip_prefix('{')?.trim_start().strip_prefix("\"sam_project_file\"")?.trim_start().strip_prefix(':')?.trim_start();
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// A SAM project file as an unsaved session: with its baselines, layouts, leveled result and dates when the file holds them.
pub fn import_session(path: &Path) -> Result<Session> { import_session_bytes(&project_file_bytes(path)?) }

/// The same from bytes that came another way: a project on its way to or from a server.
pub fn import_session_bytes(bytes: &[u8]) -> Result<Session> {
    match project_file_version(bytes) {
        None => Session::new(document_of(bytes)?),
        Some(version) if version > PROJECT_FILE_VERSION => {
            Err("This project file was made by a newer version of SAM Scheduler. Update SAM Scheduler to open it. Nothing was imported.".into())
        }
        Some(_) => {
            let file: ProjectFile = sam_domain::strict_json::parse_bounded(bytes, sam_domain::workspace::MAX_PROJECT_JSON_BYTES)?;
            admit(&file.state.document)?;
            let mut session = Session::from_persisted_state(file.state, 1)?;
            // New to this workspace: nothing of it is saved yet.
            session.revision = 0;
            session.saved_bytes = Default::default();
            session.dirty = true;
            session.direct_family_editing = true;
            Ok(session)
        }
    }
}

impl Session {
    /// This unsaved project under another Project ID, for one that is already in the workspace.
    pub fn as_new_project(&mut self, id: &str) -> Result<()> {
        if self.revision != 0 {
            return Err("Only a project that is not saved yet can be added under another ID this way.".into());
        }
        let (state, notes) = project_rename::rename_state(&self.state, id)?;
        self.stored_id = id.to_owned();
        self.state = state;
        self.notices.extend(notes);
        self.current_memo = Default::default();
        self.state_hash = Default::default();
        self.change_stamp = next_change_stamp();
        Ok(())
    }
}

pub fn import_project(path: &Path) -> Result<ProjectDocument> {
    let bytes = project_file_bytes(path)?;
    if project_file_version(&bytes).is_some() {
        return import_session(path).map(|session| session.state.document);
    }
    document_of(&bytes)
}

fn project_file_bytes(path: &Path) -> Result<Vec<u8>> {
    use sam_domain::workspace::MAX_PROJECT_JSON_BYTES;
    import_safety::note_source(path);
    let mut bytes = vec![];
    std::fs::File::open(path)
.map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?
.take(MAX_PROJECT_JSON_BYTES as u64 + 1)
.read_to_end(&mut bytes)
.map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    if bytes.len() > MAX_PROJECT_JSON_BYTES {
        return Err(format!("Project exceeds the {MAX_PROJECT_JSON_BYTES}-byte JSON import limit"));
    }
    Ok(bytes)
}

fn document_of(bytes: &[u8]) -> Result<ProjectDocument> {
    let doc = sam_domain::strict_json::parse_bounded(bytes, sam_domain::workspace::MAX_PROJECT_JSON_BYTES)?;
    admit(&doc)?;
    Ok(doc)
}

/// What a project from a file must meet to be added.
fn admit(doc: &ProjectDocument) -> Result<()> {
    resource_distribution::require_unplanned_recovery(doc)?;
    validate(doc)?;
    validation::validate_new_ids(doc)?;
    sam_domain::structure_codes::require_reviewed_admission(doc)?;
    sam_domain::thresholds::require_reviewed_admission(doc)?;
    sam_domain::subject_udf::require_reviewed_admission(doc)?;
    compat_conversion::require_conversion_record(doc, "Nothing was created.")
}
#[derive(Debug, Serialize)]
pub struct RecoveryExport {
    pub project: String,
    pub revision: i64,
    pub bytes: usize,
    pub sha256: String,
    pub note: &'static str,
}
/// Export without decoding or scheduling the document. Never alters the head,
/// revision, or destination if it exists. This is a recovery archive, not an
/// editable Sam project export and not evidence of calculated dates.
#[cfg(feature = "local-store")]
pub fn export_revision(
    store: &Workspace,
    id: &str,
    revision: i64,
    path: &Path,
) -> Result<RecoveryExport> {
    let payload = store.revision_payload(id, revision)?;
    write_new(path, payload.as_bytes())?;
    Ok(RecoveryExport {
        project: id.into(),
        revision,
        bytes: payload.len(),
        sha256: sha256(payload.as_bytes()),
        note: "Exact checksum-checked stored state. May require migration or repair before use; stored dates are not independently verified.",
    })
}
/// A new output file, through the one shared writer: the name is checked, the bytes are written under a temporary name and
/// the file is given its own only when complete, and an existing file is never replaced.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    sam_domain::safe_files::write_new(path, bytes)
}

/// Opaque assignment records cannot prove which resource IDs they reference.
pub fn require_resource_directory_edit(doc: &ProjectDocument) -> Result<()> {
    sam_domain::finance::read(doc)?;
    sam_domain::resource_cost_accounts::read(doc)?;
    sam_domain::resource_details::read(doc)?;
    require_source_support(doc).map_err(|error| {
        format!("Resource directory cannot resolve retained source references. {error}")
    })?;
    // An imported project's resource records are typed from its file when an assignment is edited (resource_copy::adopt)
    // and any other change to them is refused where it is made (execute_inner), so the file is never left inconsistent.
    if doc
.input
.activities
.iter()
.flat_map(|a| &a.resources)
.any(|v| sam_domain::assignments::ResourceAssignment::read(v).is_err())
    {
        return Err("Resource directory is read only while retained activity assignments have unresolved references. Records are kept unchanged; SAM project export carries them and edited XER export is refused.".into());
    }
    Ok(())
}

mod session_draft;
pub mod xer_export;
mod activity_choices;
mod adopt_flags;
pub use activity_choices::{supported_work_type, work_type_availability};
mod costs;
pub mod cost_recalc;
pub use costs::dated_costs;
pub use costs::{attach_with_dictionary as attach_costs_with_dictionary, dated_costs_with_dictionary, require_command_currencies, stored_currencies, unknown_currency_lines};
pub use resource_details::{apply_with_dictionary as apply_resource_detail_with_dictionary, dictionary_refusals as resource_detail_dictionary_refusals, role_demand_cost};
pub use costs::require_edit as require_cost_edit;
mod assignments;
mod dissolve;
mod resource_preview;
/// A project for a reader who does not see everything in it.
pub mod reader_view;
pub mod resource_copy;
pub mod adopt;
/// Enterprise data shared by the workspace's projects: an edit in one imported project changes it in every project
/// that holds the same object, in the same Commit.
pub mod enterprise_sharing;
/// What an imported project's export writes back of its resource and role records; the rest is refused.
mod resource_writeback;
pub mod file_dates;
pub mod provisional_dates;
pub mod dictionary_plan;
pub use assignments::require_assigned_progress;
pub use assignments::{require_assignment_edit, require_local_assignment_calculation, require_schedule_calculation};
pub use resource_preview::{
    preview_resource_deadline, preview_resource_dependent, preview_saved_resource_rates,
};

pub mod baseline_network;
pub mod baseline_conversion;
pub mod baseline_match;
pub mod baseline_update;
pub mod xer_import_actions;
pub mod privilege_checks;
pub mod privilege_templates;
pub mod xml_exchange;
#[cfg(feature = "local-store")]
pub mod xer_batch;
/// File > Send Project writes the XER through the batch exporter and hands a draft to the computer's mail program.
#[cfg(feature = "local-store")]
pub mod send_project;
pub mod activity_summary;
pub mod new_activity_wizard;
pub mod top_down;
pub mod top_down_network;
pub mod mail_review;
pub mod compat_constraints;
pub use compat_constraints::ConstraintInput;

/// The project's recognized activity expenses, refusing an unrecognized record (reflections, REFLECT-4).
pub(crate) fn expenses_rows(doc: &sam_domain::workspace::ProjectDocument) -> Result<Vec<sam_domain::expenses::ActivityExpense>> {
    sam_domain::expenses::recognized_rows(doc).map_err(|e| format!("Reflections need recognized expense records: {e}"))
}

#[cfg(test)]
mod remembered_calculation_tests {
    use super::*;

    #[test]
    fn dates_just_calculated_are_not_worked_out_again_and_changed_ones_are_still_found_out() {
        let mut session = Session::new(new_document("REMEMBERED", "Remembered", "2027-01-04 08:00").unwrap()).unwrap();
        let command = serde_json::json!({"command": "upsert_activity", "previous_id": null, "id": "A1000", "name": "Dig", "wbs": "ROOT", "duration_hours": 8});
        session.execute(serde_json::from_value(command).unwrap()).unwrap();
        session.schedule().unwrap();
        let saved = json(session.state()).unwrap();
        assert!(!already_checked(&sha256(&saved)));
        remember_calculated(session.state(), &saved);
        let read: ProjectState = serde_json::from_slice(&saved).unwrap();
        assert!(already_checked(&sha256(&json(&read).unwrap())), "read back, it is the same text");
        assert_eq!(json(Session::from_persisted_state(read.clone(), 1).unwrap().state()).unwrap(), saved);
        let mut wrong = read;
        wrong.calculation.as_mut().unwrap().activities[0].values.insert("early_start_date".into(), "2027-02-01 08:00".into());
        assert!(Session::from_persisted_state(wrong, 1).is_err_and(|why| why.contains("do not match")));
    }
}
