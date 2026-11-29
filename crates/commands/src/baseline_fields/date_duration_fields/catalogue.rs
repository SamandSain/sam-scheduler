use super::super::catalog::{Selection, field};
use super::super::{Field, Metric::*, Rule::Current as now, Subject, Subject::*, Unit};

const ACTIVITY: &[Subject] = &[Activity];
const ASSIGNMENT: &[Subject] = &[Assignment];
const CREATED_SUBJECTS: &[Subject] = &[Activity, Resource, Risk, Project];
const PLANNING_SUBJECTS: &[Subject] = &[Project, Wbs, Eps];
const WORKFLOW_TASK: &[Subject] = &[WorkflowTask];
const PROJECT: &[Subject] = &[Project];
const DASHBOARD_VIEW: &[Subject] = &[Dashboard, View];
const DOCUMENT_REVIEW: &[Subject] = &[DocumentReview];
const PROJECT_ACTIVITY: &[Subject] = &[Project, Activity];
const EXCHANGE: &[Subject] = &[Exchange];
const RISK: &[Subject] = &[Risk];
const PROJECT_WBS: &[Subject] = &[Project, Wbs];
const EPS: &[Subject] = &[Eps];
const ISSUE: &[Subject] = &[Issue];
const WORKFLOW: &[Subject] = &[Workflow];
const USER: &[Subject] = &[User];
const TIMESHEET: &[Subject] = &[Timesheet];
const MODIFIED_SUBJECTS: &[Subject] = &[
    Activity, Project, Wbs, Resource, Risk, Issue, Dashboard, View, Document,
];
const DOCUMENT: &[Subject] = &[Document];
const RESOURCE: &[Subject] = &[Resource];

pub(in crate::baseline_fields) const DD04_FIELDS: [Field; 54] = [
    field!(
        "dd04.activity_finish",
        "Activity Finish",
        ASSIGNMENT,
        DateTime,
        Current,
        now(AssignmentActivityFinish),
        vendor_formula
),
    field!(
        "dd04.added_date",
        "Added Date",
        CREATED_SUBJECTS,
        DateTime,
        Current,
        now(AddedDate),
        unverified_description
),
    field!(
        "dd04.anticipated_finish",
        "Anticipated Finish",
        PLANNING_SUBJECTS,
        DateTime,
        Current,
        now(AnticipatedFinish),
        unverified_description
),
    field!(
        "dd04.anticipated_start",
        "Anticipated Start",
        PLANNING_SUBJECTS,
        DateTime,
        Current,
        now(AnticipatedStart),
        unverified_description
),
    field!(
        "dd04.assigned_date",
        "Assigned Date",
        WORKFLOW_TASK,
        DateTime,
        Current,
        now(AssignedDate),
        unverified_description
),
    field!(
        "dd04.date_checked_out",
        "Date Checked Out",
        PROJECT,
        DateTime,
        Current,
        now(DateCheckedOut),
        unverified_description
),
    field!(
        "dd04.date_created",
        "Date Created",
        DASHBOARD_VIEW,
        DateTime,
        Current,
        now(DateCreated),
        unverified_description
),
    field!(
        "dd04.date_initiated",
        "Date Initiated",
        DOCUMENT_REVIEW,
        DateTime,
        Current,
        now(DateInitiated),
        unverified_description
),
    field!(
        "dd04.days_late",
        "Days Late",
        ACTIVITY,
        WorkingDays,
        Current,
        now(DaysLate),
        unverified_description
),
    field!(
        "dd04.days_pending",
        "Days Pending",
        WORKFLOW_TASK,
        CalendarDays,
        Current,
        now(DaysPending),
        vendor_formula
),
    field!(
        "dd04.duration_percent_complete",
        "Duration % Complete",
        ACTIVITY,
        Percent,
        Current,
        now(CurrentDurationPercent),
        vendor_formula
),
    field!(
        "dd04.duration_percent_of_planned",
        "Duration % of Planned",
        PROJECT_ACTIVITY,
        Percent,
        Current,
        now(DurationPercentOfPlanned),
        vendor_formula
),
    field!(
        "dd04.duration_percent",
        "Duration Percent",
        ACTIVITY,
        Percent,
        Current,
        now(CurrentDurationPercent),
        vendor_formula
),
    field!(
        "dd04.effective_end_date_field",
        "Effective End Date field",
        EXCHANGE,
        DateTime,
        Current,
        now(EffectiveEndDate),
        unverified_description
),
    field!(
        "dd04.effective_start_date_field",
        "Effective Start date field",
        EXCHANGE,
        DateTime,
        Current,
        now(EffectiveStartDate),
        unverified_description
),
    field!(
        "dd04.expired_date",
        "Expired Date",
        WORKFLOW_TASK,
        DateTime,
        Current,
        now(ExpiredDate),
        unverified_description
),
    field!(
        "dd04.exposure_finish",
        "Exposure Finish",
        RISK,
        DateTime,
        Current,
        now(ExposureFinish),
        vendor_formula
),
    field!(
        "dd04.exposure_start",
        "Exposure Start",
        RISK,
        DateTime,
        Current,
        now(ExposureStart),
        vendor_formula
),
    field!(
        "dd04.forecast_finish_date",
        "Forecast Finish Date",
        PROJECT_WBS,
        DateTime,
        Current,
        now(ForecastFinishDate),
        unverified_description
),
    field!(
        "dd04.forecast_finish_date_eps",
        "Forecast Finish Date (EPS)",
        EPS,
        DateTime,
        Current,
        now(EpsForecastFinishDate),
        unverified_description
),
    field!(
        "dd04.forecast_start_date",
        "Forecast Start Date",
        PROJECT_WBS,
        DateTime,
        Current,
        now(ForecastStartDate),
        unverified_description
),
    field!(
        "dd04.forecast_start_date_eps",
        "Forecast Start Date (EPS)",
        EPS,
        DateTime,
        Current,
        now(EpsForecastStartDate),
        unverified_description
),
    field!(
        "dd04.identified_date_issue",
        "Identified Date (issue)",
        ISSUE,
        Date,
        Current,
        now(IssueIdentifiedDate),
        unverified_description
),
    field!(
        "dd04.identified_date_risk",
        "Identified Date (risk)",
        RISK,
        Date,
        Current,
        now(RiskIdentifiedDate),
        unverified_description
),
    field!(
        "dd04.initiated_date",
        "Initiated Date",
        WORKFLOW,
        DateTime,
        Current,
        now(InitiatedDate),
        unverified_description
),
    field!(
        "dd04.last_active_duration",
        "Last Active Duration",
        USER,
        CalendarDays,
        Current,
        now(LastActiveDuration),
        vendor_formula
),
    field!(
        "dd04.last_active_time",
        "Last Active Time",
        USER,
        DateTime,
        Current,
        now(LastActiveTime),
        unverified_description
),
    field!(
        "dd04.last_apply_actuals_date",
        "Last Apply Actuals Date",
        PROJECT,
        DateTime,
        Current,
        now(LastApplyActualsDate),
        unverified_description
),
    field!(
        "dd04.last_date_status_changed",
        "Last Date Status Changed",
        TIMESHEET,
        DateTime,
        Current,
        now(LastDateStatusChanged),
        unverified_description
),
    field!(
        "dd04.last_modified_date",
        "Last Modified Date",
        MODIFIED_SUBJECTS,
        DateTime,
        Current,
        now(LastModifiedDate),
        unverified_description
),
    field!(
        "dd04.maximum_duration",
        "Maximum Duration",
        ACTIVITY,
        WorkingMinutes,
        Current,
        now(MaximumDuration),
        unverified_description
),
    field!(
        "dd04.minimum_duration",
        "Minimum Duration",
        ACTIVITY,
        WorkingMinutes,
        Current,
        now(MinimumDuration),
        unverified_description
),
    field!(
        "dd04.minimum_preserved_float",
        "Minimum Preserved Float",
        PROJECT,
        WorkingMinutes,
        Current,
        now(MinimumPreservedFloat),
        unverified_description
),
    field!(
        "dd04.most_likely_duration",
        "Most Likely Duration",
        ACTIVITY,
        WorkingMinutes,
        Current,
        now(MostLikelyDuration),
        unverified_description
),
    field!(
        "dd04.planned_finish_date",
        "Planned Finish Date",
        EPS,
        DateTime,
        Current,
        now(EpsPlannedFinishDate),
        vendor_formula
),
    field!(
        "dd04.planned_start_date_eps",
        "Planned Start Date (EPS)",
        EPS,
        DateTime,
        Current,
        now(EpsPlannedStartDate),
        unverified_description
),
    field!(
        "dd04.post_response_pessimistic_finish",
        "Post Response Pessimistic Finish",
        RISK,
        DateTime,
        Current,
        now(PostResponsePessimisticFinish),
        vendor_formula
),
    field!(
        "dd04.post_response_pessimistic_start",
        "Post Response Pessimistic Start",
        RISK,
        DateTime,
        Current,
        now(PostResponsePessimisticStart),
        vendor_formula
),
    field!(
        "dd04.pre_response_pessimistic_finish",
        "Pre Response Pessimistic Finish",
        RISK,
        DateTime,
        Current,
        now(PreResponsePessimisticFinish),
        vendor_formula
),
    field!(
        "dd04.pre_response_pessimistic_start",
        "Pre Response Pessimistic Start",
        RISK,
        DateTime,
        Current,
        now(PreResponsePessimisticStart),
        vendor_formula
),
    field!(
        "dd04.preserve_minimum_activity_float",
        "Preserve Minimum Activity Float",
        PROJECT,
        WorkingMinutes,
        Current,
        now(MinimumPreservedFloat),
        unverified_description
),
    field!(
        "dd04.project_forecast_start",
        "Project Forecast Start",
        PROJECT,
        DateTime,
        Current,
        now(ForecastStartDate),
        unverified_description
),
    field!(
        "dd04.project_planned_start",
        "Project Planned Start",
        PROJECT,
        DateTime,
        Current,
        now(ProjectPlannedStart),
        unverified_description
),
    field!(
        "dd04.remaining_float",
        "Remaining Float",
        ACTIVITY,
        WorkingMinutes,
        Current,
        now(RemainingFloat),
        vendor_formula
),
    field!(
        "dd04.remaining_late_finish_assignments",
        "Remaining Late Finish (Assignments)",
        ASSIGNMENT,
        DateTime,
        Current,
        now(AssignmentRemainingLateFinish),
        vendor_formula
),
    field!(
        "dd04.remaining_late_start_assignments",
        "Remaining Late Start (Assignments)",
        ASSIGNMENT,
        DateTime,
        Current,
        now(AssignmentRemainingLateStart),
        vendor_formula
),
    field!(
        "dd04.reporting_end_date_field",
        "Reporting End Date field",
        EXCHANGE,
        DateTime,
        Current,
        now(ReportingEndDate),
        unverified_description
),
    field!(
        "dd04.reporting_start_date_field",
        "Reporting Start Date field",
        EXCHANGE,
        DateTime,
        Current,
        now(ReportingStartDate),
        unverified_description
),
    field!(
        "dd04.resolution_date",
        "Resolution Date",
        ISSUE,
        Date,
        Current,
        now(IssueResolutionDate),
        unverified_description
),
    field!(
        "dd04.revision_date",
        "Revision Date",
        DOCUMENT,
        DateTime,
        Current,
        now(DocumentRevisionDate),
        unverified_description
),
    field!(
        "dd04.shift_start_hour",
        "Shift Start Hour",
        RESOURCE,
        ClockHour,
        Current,
        now(ShiftStartHour),
        unverified_description
),
    field!(
        "dd04.steps_not_started",
        "Steps Not Started",
        ACTIVITY,
        Count,
        Current,
        now(StepsNotStarted),
        unverified_description
),
    field!(
        "dd04.task_status_dates",
        "Task Status - Dates",
        ACTIVITY,
        Text,
        Current,
        now(TaskStatusDates),
        unverified_description
),
    field!(
        "dd04.total_duration",
        "Total Duration",
        ACTIVITY,
        WorkingMinutes,
        Current,
        now(TotalActivityDuration),
        vendor_formula
),
];
