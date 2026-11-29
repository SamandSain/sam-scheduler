use sam_domain::baselines::BaselineSlot;
use sam_domain::layouts::ActivityColumn;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    Project,
    Wbs,
    Activity,
    Assignment,
    CostAccount,
    Eps,
    Expense,
    Resource,
    Role,
    Funding,
    Risk,
    RiskResponse,
    Issue,
    WorkflowTask,
    Workflow,
    Dashboard,
    View,
    DocumentReview,
    Document,
    Exchange,
    Timesheet,
    User,
    ProjectAssignment,
    Obs,
    Module,
    RiskMatrix,
    RiskThreshold,
    BudgetChange,
    CalendarDay,
    CurrencyDefinition,
    DataUsageItem,
    DirectoryUser,
    GanttBar,
    IntegrationSettings,
    Location,
    ProjectCodeType,
    ProjectLock,
    ProjectMembership,
    ReportDefinition,
    ReportSchedule,
    ResourcePeriod,
    ServiceDefinition,
    ServiceRun,
    Step,
    SystemPreferences,
    UserConnection,
    UserFieldDefinition,
    UserFieldValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Text,
    TextList,
    DateTime,
    Date,
    Count,
    Score,
    CalendarDays,
    WorkingDays,
    ClockHour,
    WorkingMinutes,
    Hours,
    AssignmentUnits,
    ExactWorkingMinutes,
    UnitsPerHour,
    Currency,
    Percent,
    Ratio,
    Boolean,
    Degrees,
    Number,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    Text,
    TextList,
    DateTime,
    Date,
    Integer,
    ExactNumber,
    Money,
    Quantity,
    Boolean,
}

impl Unit {
    pub(super) const fn value_type(self) -> ValueType {
        match self {
            Self::Text => ValueType::Text,
            Self::Boolean => ValueType::Boolean,
            Self::TextList => ValueType::TextList,
            Self::DateTime => ValueType::DateTime,
            Self::Date => ValueType::Date,
            Self::Count
            | Self::Score
            | Self::WorkingMinutes
            | Self::CalendarDays
            | Self::ClockHour => ValueType::Integer,
            Self::Hours
            | Self::Degrees
            | Self::Number
            | Self::WorkingDays
            | Self::ExactWorkingMinutes
            | Self::Percent
            | Self::Ratio
            | Self::UnitsPerHour => ValueType::ExactNumber,
            Self::Currency => ValueType::Money,
            Self::AssignmentUnits => ValueType::Quantity,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    DataDate,
    BaselineName,
    BaselineMatch,
    Completed,
    InProgress,
    NotStarted,
    ExpectedCompleted,
    ExpectedInProgress,
    ExpectedNotStarted,
    Status,
    PercentType,
    ActivityPercent,
    DurationPercent,
    UnitsPercent,
    CostPercent,
    Start,
    PlannedStart,
    PlannedFinish,
    Finish,
    ActualStart,
    ActualFinish,
    EarlyStart,
    EarlyFinish,
    LateStart,
    LateFinish,
    FreeFloat,
    TotalFloat,
    Duration,
    PlannedDuration,
    ActualDuration,
    RemainingDuration,
    LaborUnits,
    NonlaborUnits,
    LaborActualUnits,
    NonlaborActualUnits,
    LaborPlannedUnits,
    NonlaborPlannedUnits,
    LaborRemainingUnits,
    NonlaborRemainingUnits,
    LaborCost,
    NonlaborCost,
    MaterialCost,
    ExpenseCost,
    TotalCost,
    BaselineTotalCost,
    LaborActualCost,
    NonlaborActualCost,
    MaterialActualCost,
    ExpenseActualCost,
    ActualTotalCost,
    LaborPlannedCost,
    NonlaborPlannedCost,
    MaterialPlannedCost,
    ExpensePlannedCost,
    PlannedTotalCost,
    MaterialUnit,
    MaterialPlannedQuantity,
    MaterialActualQuantity,
    MaterialRemainingQuantity,
    RolePlannedHours,
    RoleRemainingHours,
    AccountingVariance,
    CostVariance,
    CostVarianceIndex,
    ScheduleVariance,
    ScheduleVarianceIndex,
    CurrentVariance,
    VarianceAtCompletion,
    EstimateAtCompletionLaborUnits,
    RemainingTotalCost,
    RemainingTimeUnits,
    AtCompletionDuration,
    AtCompletionAssignmentUnits,
    BudgetAtCompletion,
    BudgetAtCompletionLaborUnits,
    EarnedValueCost,
    EarnedValueLaborUnits,
    PlannedValueCost,
    PlannedValueLaborUnits,
    PerformancePercent,
    PerformanceLaborPercent,
    SchedulePercent,
    ScheduleCostPercent,
    CostPerformanceIndex,
    LaborCostPerformanceIndex,
    SchedulePerformanceIndex,
    LaborSchedulePerformanceIndex,
    CostScheduleVariance,
    EstimateToComplete,
    EstimateToCompleteLaborUnits,
    EstimateAtCompletionCost,
    EarnedValueCostPercent,
    ExpenseCostPercent,
    LaborCostPercent,
    NonlaborCostPercent,
    MaterialCostPercent,
    ForecastCostEarned,
    ForecastCostSchedule,
    ForecastLaborEarned,
    ForecastLaborSchedule,
    ForecastScheduleEarned,
    ForecastScheduleEarnedLabor,
    ForecastScheduleDates,
    IndependentEtcLaborUnits,
    IndependentEtcCost,
    ToCompleteEarnedIndex,
    ToCompleteEarnedLaborIndex,
    ToCompleteIndexPerformance,
    ToCompleteIndexLaborPerformance,
    ToDateScheduleEarned,
    ToDateScheduleEarnedLabor,
    ToDateScheduleDates,
    ActualRegularCost,
    PeriodCost,
    PeriodLaborCost,
    PeriodLaborUnits,
    PeriodMaterialCost,
    PeriodNonlaborCost,
    PeriodNonlaborUnits,
    PeriodUnits,
    AnnualDiscountRate,
    ActivityCostAccountIds,
    CostImpactThreshold,
    DefaultUnitsTime,
    DistributedCurrentBudget,
    ExpenseItem,
    FundShare,
    LaborUnitsPercent,
    MaxResourceUnitsTime,
    MaxRoleUnitsTime,
    NonlaborUnitsPercent,
    PendRemainingUnits,
    ProposedBudget,
    RateSource,
    ExpenseRemainingCost,
    LaborRemainingCost,
    MaterialRemainingCost,
    NonlaborRemainingCost,
    RequestedUnits,
    RequestedUnitsTime,
    ResponseTotalCost,
    StaffedRemainingCost,
    StaffedRemainingUnits,
    StaffedUnits,
    ToDateCost,
    ToDateLaborUnits,
    TotalBenefitPlan,
    TotalFunding,
    PresentValueBenefit,
    PresentValueSpending,
    TotalRequestedUnits,
    TotalSpendingPlan,
    TotalUnits,
    EpsUnallocatedBudget,
    WbsUnallocatedBudget,
    ExpenseUnit,
    AssignmentUnitsPercent,
    UnstaffedRemainingCost,
    UnstaffedRemainingUnits,
    UnstaffedUnits,
    AssignmentActivityFinish,
    AddedDate,
    AnticipatedFinish,
    AnticipatedStart,
    AssignedDate,
    DateCheckedOut,
    DateCreated,
    DateInitiated,
    DaysLate,
    DaysPending,
    CurrentDurationPercent,
    DurationPercentOfPlanned,
    EffectiveEndDate,
    EffectiveStartDate,
    ExpiredDate,
    ExposureFinish,
    ExposureStart,
    ForecastFinishDate,
    EpsForecastFinishDate,
    ForecastStartDate,
    EpsForecastStartDate,
    IssueIdentifiedDate,
    RiskIdentifiedDate,
    InitiatedDate,
    LastActiveDuration,
    LastActiveTime,
    LastApplyActualsDate,
    LastDateStatusChanged,
    LastModifiedDate,
    MaximumDuration,
    MinimumDuration,
    MinimumPreservedFloat,
    MostLikelyDuration,
    EpsPlannedFinishDate,
    EpsPlannedStartDate,
    PostResponsePessimisticFinish,
    PostResponsePessimisticStart,
    PreResponsePessimisticFinish,
    PreResponsePessimisticStart,
    ProjectPlannedStart,
    RemainingFloat,
    AssignmentRemainingLateFinish,
    AssignmentRemainingLateStart,
    ReportingEndDate,
    ReportingStartDate,
    IssueResolutionDate,
    DocumentRevisionDate,
    ShiftStartHour,
    StepsNotStarted,
    TaskStatusDates,
    TotalActivityDuration,
    MeasuredActualDuration,
    AllocationPercent,
    AssignedBy,
    AssignmentPercentComplete,
    AssociatedResource,
    CodeAssignment,
    IntegratedResource,
    MaxOverallocationPercent,
    OriginalAssignee,
    OverallocatedResource,
    ResourceCurve,
    ResourceIdName,
    ResourceTeams,
    ActivityResourceIds,
    ResponsibleResource,
    RoleIdName,
    RoleOnProject,
    RoleTeams,
    ResourceUnitOfMeasure,
    ActiveProjectCount,
    ActiveProjects,
    ActualCompletedActivities,
    ActualInProgressActivities,
    ActualNotStartedActivities,
    InactiveProjectCount,
    ActivityRemainingLateFinish,
    ActivityRemainingLateStart,
    ShowActivities,
    StepsCompleted,
    TotalActivities,
    UserCount,
    IssueAppliesTo,
    IssueCode,
    ProbabilityThreshold,
    ProjectRiskExposure,
    ProjectRiskScore,
    RiskThresholdRange,
    RiskScoringMatrix,
    ScheduleImpactThreshold,
    PostMitigatedScoreText,
    PreResponseScoreText,
    ToleranceThreshold,
    UserImpactThreshold,
    DetailAddedBy,
    IssueAppliesToWbs,
    Cbs,
    ChangeNumber,
    ContractorName,
    MilestoneDue,
    LastLeveled,
    DetailLastModifiedBy,
    LastScheduled,
    MilestonesWithInvalidRelationships,
    OnDrivingPath,
    PendingPercentComplete,
    PlannedLag,
    ProjectLevelingPriority,
    ProjectOwner,
    ScheduleId,
    ScopePercentComplete,
    StepPercentComplete,
    StepWeight,
    StepWeightPercent,
    StepsInProgress,
    TaskStatusCompletion,
    TaskStatusIndicator,
    TotalLinks,
    WbsPath,
    WorkPackageName,
    DecimalDigits,
    ReportDefaultFormat,
    Latitude,
    LocationName,
    Longitude,
    MatrixSize,
    MaximumCodeValueWeight,
    NetPresentValue,
    OverheadRegularOvertime,
    PaybackPeriod,
    ProjectScore,
    ReturnOnInvestment,
    StrategicPriority,
    StandardWorkWeekDayHours,
    ProjectUdfType,
    UnderOverallocated,
    UserDefinedFieldValue,
    WeightPercent,
    ActualName,
    CheckedOutBy,
    CompanyShortName,
    Deployment,
    ExportObs,
    ImportTo,
    GlobalSecurityProfile,
    IntegrationApiServerUrl,
    IpAddress,
    ModuleAccess,
    OfficePhone,
    OtherPhone,
    PendingUser,
    PersonalName,
    ProjectSecurityProfile,
    SourceDestinationDeployment,
    UserInterfaceView,
    UserInterfaceViewForNewUsers,
    UserStatus,
    DocumentAuthor,
    AvailableTo,
    BarType,
    ClaimedBy,
    DeliveryType,
    DetailInitiator,
    IntegratedProject,
    LastPublishedOn,
    LastRun,
    PendingTasks,
    PrivateLocation,
    PublicationPriority,
    DocumentReferenceNumber,
    ReportLocation,
    ReportRecipients,
    ScheduleSheet,
    SelectColumn,
    ServiceType,
    ThresholdSeverity,
    WorkflowStage,
    ExchangeSubmitted,
    ServiceSubmitted,
    EstimateTimeToComplete,
    EtcLaborUnits,
    // DD-08 EPPM web and Team Member fields (values from the EPPM adapters, eppm::web_fields).
    DocumentAccessLevel,
    DocumentAccessTime,
    ExchangeActionName,
    StatusUpdateApprovalDate,
    StatusUpdateApprovedBy,
    WorkflowApprovers,
    AssignedPrivileges,
    UnifierAuthenticationCode,
    ReportAvailableTemplate,
    WorkflowCategory,
    DashboardCreatedBy,
    DashboardTitle,
    UnifierDataMapping,
    ReportDefaultTemplate,
    TimesheetDelegateLogin,
    ExpenseDocumentNumber,
    DocumentReviewDueDate,
    WorkflowDueDate,
    TimesheetLastReviewer,
    LoginName,
    PendingReviewers,
    UnifierUrl,
    ProjectTemplateId,
    ProjectWebsiteUrl,
    ReviewFinishDate,
    DocumentReviewStatus,
    TimesheetReviewedDate,
    DocumentReviewers,
    WorkflowReviewers,
    StatusUpdateSubmittedBy,
    StatusUpdateSubmittedDate,
    TimesheetSubmittedDate,
    TimesheetApprovalManager,
    TimesheetNotesHistory,
    TimesheetTotalHours,
    TimesheetActivityTotalHours,
    TimesheetUserLogin,
    WebsiteRootDirectory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Selection {
    Selected,
    Project,
    Primary,
    Secondary,
    Tertiary,
    Current,
}

impl Selection {
    pub(crate) const fn fixed_slot(self) -> Option<BaselineSlot> {
        Some(match self {
            Self::Project => BaselineSlot::Project,
            Self::Primary => BaselineSlot::Primary,
            Self::Secondary => BaselineSlot::Secondary,
            Self::Tertiary => BaselineSlot::Tertiary,
            Self::Selected | Self::Current => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Baseline(Metric),
    Current(Metric),
    Variance { baseline: Metric, current: Metric },
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Field {
    pub id: &'static str,
    pub label: &'static str,
    pub subjects: &'static [Subject],
    pub value_type: ValueType,
    pub unit: Unit,
    pub selection: Selection,
    pub rule: Rule,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labor_variant: Option<LaborVariant>,
    pub provenance: &'static str,
    pub definition_basis: &'static str,
    pub access: &'static str,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct LaborVariant {
    pub metric: Metric,
    pub unit: Unit,
}

pub(super) const fn labor_variant(rule: Rule) -> Option<LaborVariant> {
    let (metric, unit) = match rule {
        Rule::Current(Metric::ForecastScheduleEarned) => {
            (Metric::ForecastScheduleEarnedLabor, Unit::Hours)
        }
        Rule::Current(Metric::ToDateScheduleEarned) => {
            (Metric::ToDateScheduleEarnedLabor, Unit::Hours)
        }
        Rule::Current(Metric::ToCompleteEarnedIndex) => {
            (Metric::ToCompleteEarnedLaborIndex, Unit::Ratio)
        }
        Rule::Current(Metric::ToCompleteIndexPerformance) => {
            (Metric::ToCompleteIndexLaborPerformance, Unit::Ratio)
        }
        _ => return None,
    };
    Some(LaborVariant { metric, unit })
}

impl Field {
    pub fn applies(self, subject: Subject, slot: BaselineSlot) -> bool {
        self.subjects.contains(&subject)
            && self.selection.fixed_slot().is_none_or(|fixed| slot == fixed)
    }
}

use Metric::*;
use Subject::*;
const PROJECT: &[Subject] = &[Project];
const ACTIVITY: &[Subject] = &[Activity];
const PROJECT_WBS: &[Subject] = &[Project, Wbs];
const ROLLUP_ACTIVITY: &[Subject] = &[Project, Wbs, Activity];
const ACTIVITY_ASSIGNMENT: &[Subject] = &[Activity, Assignment];
const ALL: &[Subject] = &[Project, Wbs, Activity, Assignment];
const ASSIGNMENT: &[Subject] = &[Assignment];
const COST_ACCOUNT: &[Subject] = &[CostAccount];
const EPS: &[Subject] = &[Eps];
const ACTIVITY_PROJECT: &[Subject] = &[Activity, Project];
const COST_PERCENT_SCOPES: &[Subject] = &[Activity, Wbs, Project, Eps];

macro_rules! field {
    ($id:literal, $label:literal, $subjects:expr, $unit:ident, $selection:ident, $rule:expr, $basis:ident) => {
        Field {
            id: $id,
            label: $label,
            subjects: $subjects,
            value_type: $crate::baseline_fields::catalog::Unit::$unit.value_type(),
            unit: Unit::$unit,
            selection: Selection::$selection,
            rule: $rule,
            labor_variant: $crate::baseline_fields::catalog::labor_variant($rule),
            provenance: "Enterprise 22 Data Dictionary",
            definition_basis: stringify!($basis),
            access: "read_only",
        }
    };
}

pub(super) use field;

const fn variance(baseline: Metric, current: Metric) -> Rule {
    Rule::Variance { baseline, current }
}

use Rule::{Baseline as bl, Current as now};

const fn match_field(id: &'static str, column: ActivityColumn) -> Field {
    let selection = match column.baseline_match_slot() {
        Some(BaselineSlot::Project) => Selection::Project,
        Some(BaselineSlot::Primary) => Selection::Primary,
        Some(BaselineSlot::Secondary) => Selection::Secondary,
        Some(BaselineSlot::Tertiary) => Selection::Tertiary,
        None => panic!("Expected a baseline match column"),
    };
    Field {
        id,
        label: column.label(),
        subjects: ACTIVITY,
        value_type: ValueType::Text,
        unit: Unit::Text,
        selection,
        rule: now(BaselineMatch),
        labor_variant: None,
        provenance: "The release summary",
        definition_basis: "unverified_description",
        access: "read_only",
    }
}

/// the database EPPM 22 dictionary labels, with stable SAM report IDs.
const BASELINE_AND_EARNED_VALUE_FIELDS: &[Field] = &[
    field!(
        "dd01.accounting_variance_labor_units",
        "Accounting Variance - Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Project,
        now(AccountingVariance),
        vendor_formula
),
    field!(
        "dd01.baseline_data_date",
        "Baseline Data Date",
        PROJECT,
        DateTime,
        Selected,
        bl(DataDate),
        vendor_description
),
    field!(
        "dd01.bl_completed_activities",
        "BL Completed Activities",
        PROJECT_WBS,
        Count,
        Project,
        bl(Completed),
        vendor_description
),
    field!(
        "dd01.bl_duration",
        "BL Duration",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Primary,
        bl(Duration),
        vendor_formula
),
    field!(
        "dd01.bl_finish",
        "BL Finish",
        PROJECT_WBS,
        DateTime,
        Project,
        bl(Finish),
        vendor_description
),
    field!(
        "dd01.bl_in_progress_activities",
        "BL In-Progress Activities",
        PROJECT_WBS,
        Count,
        Project,
        bl(InProgress),
        vendor_description
),
    field!(
        "dd01.bl_not_started_activities",
        "BL Not-Started Activities",
        PROJECT_WBS,
        Count,
        Project,
        bl(NotStarted),
        vendor_description
),
    field!(
        "dd01.bl_project_percent_complete_type",
        "BL Project % Complete Type",
        ACTIVITY,
        Text,
        Project,
        bl(PercentType),
        vendor_description
),
    field!(
        "dd01.bl_project_activity_percent_complete",
        "BL Project Activity % Complete",
        ACTIVITY,
        Percent,
        Project,
        bl(ActivityPercent),
        vendor_description
),
    field!(
        "dd01.bl_project_activity_status",
        "BL Project Activity Status",
        ACTIVITY,
        Text,
        Project,
        bl(Status),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_duration",
        "BL Project Actual Duration",
        ACTIVITY,
        WorkingMinutes,
        Project,
        bl(ActualDuration),
        vendor_formula
),
    field!(
        "dd01.bl_project_actual_expense_cost_activities",
        "BL Project Actual Expense Cost (Activities)",
        ACTIVITY,
        Currency,
        Project,
        bl(ExpenseActualCost),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_finish",
        "BL Project Actual Finish",
        ACTIVITY,
        DateTime,
        Project,
        bl(ActualFinish),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_labor_cost_activities",
        "BL Project Actual Labor Cost (Activities)",
        ACTIVITY,
        Currency,
        Project,
        bl(LaborActualCost),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_labor_units_activities",
        "BL Project Actual Labor Units (Activities)",
        ACTIVITY,
        Hours,
        Project,
        bl(LaborActualUnits),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_material_cost_activities",
        "BL Project Actual Material Cost (Activities)",
        ACTIVITY,
        Currency,
        Project,
        bl(MaterialActualCost),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_nonlabor_cost_activities",
        "BL Project Actual Nonlabor Cost (Activities)",
        ACTIVITY,
        Currency,
        Project,
        bl(NonlaborActualCost),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_nonlabor_units_activities",
        "BL Project Actual Nonlabor Units (Activities)",
        ACTIVITY,
        Hours,
        Project,
        bl(NonlaborActualUnits),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_start",
        "BL Project Actual Start",
        ACTIVITY,
        DateTime,
        Project,
        bl(ActualStart),
        vendor_description
),
    field!(
        "dd01.bl_project_actual_total_cost_activities",
        "BL Project Actual Total Cost (Activities)",
        ACTIVITY,
        Currency,
        Project,
        bl(ActualTotalCost),
        vendor_description
),
    field!(
        "dd01.bl_project_completed_activities",
        "BL Project Completed Activities",
        PROJECT_WBS,
        Count,
        Project,
        bl(ExpectedCompleted),
        vendor_description
),
    field!(
        "dd01.bl_project_cost_percent_complete",
        "BL Project Cost % Complete",
        ACTIVITY,
        Percent,
        Project,
        bl(CostPercent),
        vendor_description
),
    field!(
        "dd01.bl_project_duration",
        "BL Project Duration",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Project,
        bl(Duration),
        vendor_formula
),
    field!(
        "dd01.bl_project_duration_percent_complete",
        "BL Project Duration % Complete",
        ACTIVITY,
        Percent,
        Project,
        bl(DurationPercent),
        vendor_description
),
    field!(
        "dd01.bl_project_early_finish",
        "BL Project Early Finish",
        ACTIVITY,
        DateTime,
        Project,
        bl(EarlyFinish),
        vendor_description
),
    field!(
        "dd01.bl_project_early_start",
        "BL Project Early Start",
        ACTIVITY,
        DateTime,
        Project,
        bl(EarlyStart),
        vendor_description
),
    field!(
        "dd01.bl_project_expense_cost",
        "BL Project Expense Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Project,
        bl(ExpensePlannedCost),
        vendor_description
),
    field!(
        "dd01.bl_project_finish",
        "BL Project Finish",
        ROLLUP_ACTIVITY,
        DateTime,
        Project,
        bl(Finish),
        vendor_description
),
    field!(
        "dd01.bl_project_free_float",
        "BL Project Free Float",
        ACTIVITY,
        Hours,
        Project,
        bl(FreeFloat),
        vendor_description
),
    field!(
        "dd01.bl_project_in_progress_activities",
        "BL Project In-Progress Activities",
        PROJECT_WBS,
        Count,
        Project,
        bl(InProgress),
        vendor_description
),
    field!(
        "dd01.bl_project_labor_cost",
        "BL Project Labor Cost",
        ALL,
        Currency,
        Project,
        bl(LaborCost),
        vendor_description
),
    field!(
        "dd01.bl_project_labor_units",
        "BL Project Labor Units",
        ALL,
        Hours,
        Project,
        bl(LaborUnits),
        vendor_description
),
    field!(
        "dd01.bl_project_late_finish",
        "BL Project Late Finish",
        ACTIVITY,
        DateTime,
        Project,
        bl(LateFinish),
        vendor_description
),
    field!(
        "dd01.bl_project_late_start",
        "BL Project Late Start",
        ACTIVITY,
        DateTime,
        Project,
        bl(LateStart),
        vendor_description
),
    field!(
        "dd01.bl_project_material_cost",
        "BL Project Material Cost",
        ALL,
        Currency,
        Project,
        bl(MaterialPlannedCost),
        vendor_description
),
    field!(
        "dd01.bl_project_nonlabor_cost",
        "BL Project Nonlabor Cost",
        ALL,
        Currency,
        Project,
        bl(NonlaborCost),
        vendor_description
),
    field!(
        "dd01.bl_project_nonlabor_units",
        "BL Project Nonlabor Units",
        ALL,
        Hours,
        Project,
        bl(NonlaborUnits),
        vendor_description
),
    match_field("dd01.bl_project_match", ActivityColumn::BlProjectMatch),
    field!(
        "dd01.bl_project_not_started_activities",
        "BL Project Not Started Activities",
        PROJECT_WBS,
        Count,
        Project,
        bl(NotStarted),
        vendor_description
),
    field!(
        "dd01.bl_project_remaining_duration",
        "BL Project Remaining Duration",
        ACTIVITY,
        WorkingMinutes,
        Project,
        bl(RemainingDuration),
        vendor_description
),
    field!(
        "dd01.bl_project_start",
        "BL Project Start",
        ROLLUP_ACTIVITY,
        DateTime,
        Project,
        bl(Start),
        vendor_description
),
    field!(
        "dd01.bl_project_total_cost",
        "BL Project Total Cost",
        ALL,
        Currency,
        Project,
        bl(BaselineTotalCost),
        vendor_formula
),
    field!(
        "dd01.bl_project_total_float",
        "BL Project Total Float",
        ACTIVITY,
        Hours,
        Project,
        bl(TotalFloat),
        vendor_description
),
    field!(
        "dd01.bl_project_units_percent_complete",
        "BL Project Units % Complete",
        ACTIVITY,
        Percent,
        Project,
        bl(UnitsPercent),
        vendor_description
),
    field!(
        "dd01.bl_start",
        "BL Start",
        PROJECT_WBS,
        DateTime,
        Project,
        bl(Start),
        vendor_description
),
    match_field("dd01.bl1_match", ActivityColumn::Bl1Match),
    match_field("dd01.bl2_match", ActivityColumn::Bl2Match),
    match_field("dd01.bl3_match", ActivityColumn::Bl3Match),
    field!(
        "dd01.bl1_percent_complete_type",
        "BL1 % Complete Type",
        ACTIVITY,
        Text,
        Primary,
        bl(PercentType),
        vendor_description
),
    field!(
        "dd01.bl1_activity_percent_complete",
        "BL1 Activity % Complete",
        ACTIVITY,
        Percent,
        Primary,
        bl(ActivityPercent),
        vendor_description
),
    field!(
        "dd01.bl1_activity_status",
        "BL1 Activity Status",
        ACTIVITY,
        Text,
        Primary,
        bl(Status),
        vendor_description
),
    field!(
        "dd01.bl1_actual_duration",
        "BL1 Actual Duration",
        ACTIVITY,
        WorkingMinutes,
        Primary,
        bl(ActualDuration),
        vendor_formula
),
    field!(
        "dd01.bl1_actual_finish",
        "BL1 Actual Finish",
        ACTIVITY,
        DateTime,
        Primary,
        bl(ActualFinish),
        vendor_description
),
    field!(
        "dd01.bl1_actual_labor_units",
        "BL1 Actual Labor Units",
        ALL,
        Hours,
        Primary,
        bl(LaborActualUnits),
        vendor_description
),
    field!(
        "dd01.bl1_actual_nonlabor_units",
        "BL1 Actual Nonlabor Units",
        ALL,
        Hours,
        Primary,
        bl(NonlaborActualUnits),
        vendor_description
),
    field!(
        "dd01.bl1_actual_start",
        "BL1 Actual Start",
        ACTIVITY,
        DateTime,
        Primary,
        bl(ActualStart),
        vendor_description
),
    field!(
        "dd01.bl1_completed_activities",
        "BL1 Completed Activities",
        PROJECT_WBS,
        Count,
        Primary,
        bl(ExpectedCompleted),
        vendor_description
),
    field!(
        "dd01.bl1_cost_percent_complete",
        "BL1 Cost % Complete",
        ACTIVITY,
        Percent,
        Primary,
        bl(CostPercent),
        vendor_description
),
    field!(
        "dd01.bl1_duration",
        "BL1 Duration",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Primary,
        bl(Duration),
        vendor_formula
),
    field!(
        "dd01.bl1_duration_percent_complete",
        "BL1 Duration % Complete",
        ACTIVITY,
        Percent,
        Primary,
        bl(DurationPercent),
        vendor_description
),
    field!(
        "dd01.bl1_early_finish",
        "BL1 Early Finish",
        ACTIVITY,
        DateTime,
        Primary,
        bl(EarlyFinish),
        vendor_description
),
    field!(
        "dd01.bl1_early_start",
        "BL1 Early Start",
        ACTIVITY,
        DateTime,
        Primary,
        bl(EarlyStart),
        vendor_description
),
    field!(
        "dd01.bl1_expense_cost",
        "BL1 Expense Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Primary,
        bl(ExpensePlannedCost),
        vendor_description
),
    field!(
        "dd01.bl1_finish",
        "BL1 Finish",
        ROLLUP_ACTIVITY,
        DateTime,
        Primary,
        bl(Finish),
        vendor_description
),
    field!(
        "dd01.bl1_free_float",
        "BL1 Free Float",
        ACTIVITY,
        Hours,
        Primary,
        bl(FreeFloat),
        vendor_description
),
    field!(
        "dd01.bl1_in_progress_activities",
        "BL1 In-Progress Activities",
        PROJECT_WBS,
        Count,
        Primary,
        bl(ExpectedInProgress),
        vendor_description
),
    field!(
        "dd01.bl1_labor_cost",
        "BL1 Labor Cost",
        ALL,
        Currency,
        Primary,
        bl(LaborCost),
        vendor_description
),
    field!(
        "dd01.bl1_labor_units",
        "BL1 Labor Units",
        ALL,
        Hours,
        Primary,
        bl(LaborUnits),
        vendor_formula
),
    field!(
        "dd01.bl1_late_finish",
        "BL1 Late Finish",
        ACTIVITY,
        DateTime,
        Primary,
        bl(LateFinish),
        vendor_description
),
    field!(
        "dd01.bl1_late_start",
        "BL1 Late Start",
        ACTIVITY,
        DateTime,
        Primary,
        bl(LateStart),
        vendor_description
),
    field!(
        "dd01.bl1_material_cost",
        "BL1 Material Cost",
        ALL,
        Currency,
        Primary,
        bl(MaterialPlannedCost),
        vendor_description
),
    field!(
        "dd01.bl1_nonlabor_cost",
        "BL1 Nonlabor Cost",
        ALL,
        Currency,
        Primary,
        bl(NonlaborCost),
        vendor_description
),
    field!(
        "dd01.bl1_nonlabor_units",
        "BL1 Nonlabor Units",
        ALL,
        Hours,
        Primary,
        bl(NonlaborUnits),
        vendor_description
),
    field!(
        "dd01.bl1_not_started_activities",
        "BL1 Not Started Activities",
        PROJECT_WBS,
        Count,
        Primary,
        bl(ExpectedNotStarted),
        vendor_description
),
    field!(
        "dd01.bl1_remaining_duration",
        "BL1 Remaining Duration",
        ACTIVITY,
        WorkingMinutes,
        Primary,
        bl(RemainingDuration),
        vendor_description
),
    field!(
        "dd01.bl1_start",
        "BL1 Start",
        ROLLUP_ACTIVITY,
        DateTime,
        Primary,
        bl(PlannedStart),
        vendor_description
),
    field!(
        "dd01.bl1_total_cost",
        "BL1 Total Cost",
        ALL,
        Currency,
        Primary,
        bl(BaselineTotalCost),
        vendor_description
),
    field!(
        "dd01.bl1_total_float",
        "BL1 Total Float",
        ACTIVITY,
        Hours,
        Primary,
        bl(TotalFloat),
        vendor_description
),
    field!(
        "dd01.bl1_units_percent_complete",
        "BL1 Units % Complete",
        ACTIVITY,
        Percent,
        Primary,
        bl(UnitsPercent),
        vendor_description
),
    field!(
        "dd01.cost_variance_labor_units",
        "Cost Variance - Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Project,
        now(CostVariance),
        vendor_formula
),
    field!(
        "dd01.cost_variance_index_labor_units",
        "Cost Variance Index - Labor Units",
        ROLLUP_ACTIVITY,
        Ratio,
        Project,
        now(CostVarianceIndex),
        vendor_formula
),
    field!(
        "dd01.current_variance",
        "Current Variance",
        PROJECT_WBS,
        Currency,
        Current,
        now(CurrentVariance),
        vendor_formula
),
    field!(
        "dd01.schedule_variance_labor_units",
        "Schedule Variance - Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Project,
        now(ScheduleVariance),
        vendor_formula
),
    field!(
        "dd01.schedule_variance_index_labor_units",
        "Schedule Variance Index - Labor Units",
        ROLLUP_ACTIVITY,
        Ratio,
        Project,
        now(ScheduleVarianceIndex),
        vendor_formula
),
    field!(
        "dd01.users_primary_baseline",
        "User's Primary Baseline",
        PROJECT,
        Text,
        Primary,
        bl(BaselineName),
        vendor_description
),
    field!(
        "dd01.variance_duration",
        "Variance - Duration",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Selected,
        variance(Duration, Duration),
        vendor_formula
),
    field!(
        "dd01.variance_expense_cost",
        "Variance - Expense Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Selected,
        variance(ExpensePlannedCost, ExpenseCost),
        vendor_formula
),
    field!(
        "dd01.variance_finish_date",
        "Variance - Finish Date",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Selected,
        variance(Finish, Finish),
        vendor_formula
),
    field!(
        "dd01.variance_labor_cost",
        "Variance - Labor Cost",
        ALL,
        Currency,
        Selected,
        variance(LaborCost, LaborCost),
        vendor_formula
),
    field!(
        "dd01.variance_labor_units",
        "Variance - Labor Units",
        ALL,
        Hours,
        Selected,
        variance(LaborUnits, LaborUnits),
        vendor_formula
),
    field!(
        "dd01.variance_material_cost",
        "Variance - Material Cost",
        ALL,
        Currency,
        Selected,
        variance(MaterialPlannedCost, MaterialCost),
        vendor_formula
),
    field!(
        "dd01.variance_nonlabor_cost",
        "Variance - Nonlabor Cost",
        ALL,
        Currency,
        Selected,
        variance(NonlaborCost, NonlaborCost),
        vendor_formula
),
    field!(
        "dd01.variance_nonlabor_units",
        "Variance - Nonlabor Units",
        ALL,
        Hours,
        Selected,
        variance(NonlaborUnits, NonlaborUnits),
        vendor_formula
),
    field!(
        "dd01.variance_start_date",
        "Variance - Start Date",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Selected,
        variance(Start, Start),
        vendor_formula
),
    field!(
        "dd01.variance_total_cost",
        "Variance - Total Cost",
        ALL,
        Currency,
        Selected,
        variance(BaselineTotalCost, TotalCost),
        vendor_formula
),
    field!(
        "dd01.variance_at_completion_labor_units",
        "Variance At Completion - Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Project,
        now(VarianceAtCompletion),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_duration",
        "Variance BL Project - Duration",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Project,
        variance(PlannedDuration, Duration),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_expense_cost",
        "Variance BL Project - Expense Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Project,
        variance(ExpensePlannedCost, ExpenseCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_finish_date",
        "Variance BL Project - Finish Date",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Project,
        variance(Finish, Finish),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_labor_cost",
        "Variance BL Project - Labor Cost",
        ALL,
        Currency,
        Project,
        variance(LaborPlannedCost, LaborCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_labor_units",
        "Variance BL Project - Labor Units",
        ALL,
        Hours,
        Project,
        variance(LaborUnits, LaborUnits),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_material_cost",
        "Variance BL Project - Material Cost",
        ALL,
        Currency,
        Project,
        variance(MaterialPlannedCost, MaterialCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_nonlabor_cost",
        "Variance BL Project - Nonlabor Cost",
        ALL,
        Currency,
        Project,
        variance(NonlaborPlannedCost, NonlaborCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_nonlabor_units",
        "Variance BL Project - Nonlabor Units",
        ALL,
        Hours,
        Project,
        variance(NonlaborUnits, NonlaborUnits),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_start_date",
        "Variance BL Project - Start Date",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Project,
        variance(Start, Start),
        vendor_formula
),
    field!(
        "dd01.variance_bl_project_total_cost",
        "Variance BL Project - Total Cost",
        ALL,
        Currency,
        Project,
        variance(PlannedTotalCost, TotalCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_duration",
        "Variance BL1 - Duration",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Primary,
        variance(Duration, Duration),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_expense_cost",
        "Variance BL1 - Expense Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Primary,
        variance(ExpensePlannedCost, ExpenseCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_finish_date",
        "Variance BL1 - Finish Date",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Primary,
        variance(Finish, Finish),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_labor_cost",
        "Variance BL1 - Labor Cost",
        ALL,
        Currency,
        Primary,
        variance(LaborCost, LaborCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_labor_units",
        "Variance BL1 - Labor Units",
        ALL,
        Hours,
        Primary,
        variance(LaborUnits, LaborUnits),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_material_cost",
        "Variance BL1 - Material Cost",
        ALL,
        Currency,
        Primary,
        variance(MaterialPlannedCost, MaterialCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_nonlabor_cost",
        "Variance BL1 - Nonlabor Cost",
        ALL,
        Currency,
        Primary,
        variance(NonlaborCost, NonlaborCost),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_nonlabor_units",
        "Variance BL1 - Nonlabor Units",
        ALL,
        Hours,
        Primary,
        variance(NonlaborUnits, NonlaborUnits),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_start_date",
        "Variance BL1 - Start Date",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Primary,
        variance(PlannedStart, Start),
        vendor_formula
),
    field!(
        "dd01.variance_bl1_total_cost",
        "Variance BL1 - Total Cost",
        ALL,
        Currency,
        Primary,
        variance(BaselineTotalCost, TotalCost),
        vendor_formula
),
    field!(
        "dd02.at_completion_cost",
        "At Completion Cost",
        ASSIGNMENT,
        Currency,
        Current,
        now(TotalCost),
        vendor_formula
),
    field!(
        "dd02.at_completion_duration",
        "At Completion Duration",
        ACTIVITY,
        WorkingMinutes,
        Current,
        now(AtCompletionDuration),
        vendor_formula
),
    field!(
        "dd02.at_completion_expense_cost",
        "At Completion Expense Cost",
        COST_ACCOUNT,
        Currency,
        Current,
        now(ExpenseCost),
        vendor_formula
),
    field!(
        "dd02.at_completion_labor_cost",
        "At Completion Labor Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Current,
        now(LaborCost),
        vendor_formula
),
    field!(
        "dd02.at_completion_labor_units",
        "At Completion Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Current,
        now(LaborUnits),
        vendor_formula
),
    field!(
        "dd02.at_completion_material_cost",
        "At Completion Material Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Current,
        now(MaterialCost),
        vendor_formula
),
    field!(
        "dd02.at_completion_nonlabor_cost",
        "At Completion Nonlabor Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Current,
        now(NonlaborCost),
        vendor_formula
),
    field!(
        "dd02.at_completion_nonlabor_units",
        "At Completion Nonlabor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Current,
        now(NonlaborUnits),
        vendor_formula
),
    field!(
        "dd02.at_completion_total_cost",
        "At Completion Total Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Current,
        now(EstimateAtCompletionCost),
        vendor_formula
),
    field!(
        "dd02.at_completion_units",
        "At Completion Units",
        ASSIGNMENT,
        AssignmentUnits,
        Current,
        now(AtCompletionAssignmentUnits),
        vendor_formula
),
    field!(
        "dd02.budget_at_completion",
        "Budget At Completion",
        ROLLUP_ACTIVITY,
        Currency,
        Current,
        now(BudgetAtCompletion),
        vendor_formula
),
    field!(
        "dd02.budget_at_completion_labor_units",
        "Budget At Completion - Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Current,
        now(BudgetAtCompletionLaborUnits),
        unverified_description
),
    field!(
        "dd02.cost_percent_complete",
        "Cost % Complete",
        ROLLUP_ACTIVITY,
        Percent,
        Current,
        now(EarnedValueCostPercent),
        vendor_formula
),
    field!(
        "dd02.cost_performance_index_labor_units",
        "Cost Performance Index - Labor Units",
        ROLLUP_ACTIVITY,
        Ratio,
        Current,
        now(LaborCostPerformanceIndex),
        vendor_formula
),
    field!(
        "dd02.earned_value_cost",
        "Earned Value Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Current,
        now(EarnedValueCost),
        vendor_formula
),
    field!(
        "dd02.earned_value_labor_units",
        "Earned Value Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Current,
        now(EarnedValueLaborUnits),
        vendor_formula
),
    field!(
        "dd02.estimate_at_completion_labor_units",
        "Estimate At Completion - Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Current,
        now(EstimateAtCompletionLaborUnits),
        vendor_formula
),
    field!(
        "dd02.estimate_at_completion_cost",
        "Estimate At Completion Cost",
        ROLLUP_ACTIVITY,
        Currency,
        Current,
        now(EstimateAtCompletionCost),
        vendor_formula
),
    field!(
        "dd02.estimate_to_complete",
        "Estimate To Complete",
        ROLLUP_ACTIVITY,
        Currency,
        Current,
        now(EstimateToComplete),
        vendor_formula
),
    field!(
        "dd02.estimate_to_complete_labor_units",
        "Estimate To Complete Labor Units",
        ROLLUP_ACTIVITY,
        Hours,
        Current,
        now(EstimateToCompleteLaborUnits),
        vendor_formula
),
    field!(
        "dd02.expense_cost_percent_complete",
        "Expense Cost % Complete",
        ROLLUP_ACTIVITY,
        Percent,
        Current,
        now(ExpenseCostPercent),
        vendor_formula
),
    field!(
        "dd02.forecast_at_completion_cost_earned_value_performance",
        "Forecast at Completion: Cost (Earned Value Performance)",
        PROJECT_WBS,
        Currency,
        Current,
        now(ForecastCostEarned),
        vendor_formula
),
    field!(
        "dd02.forecast_at_completion_cost_schedule_performance",
        "Forecast at Completion: Cost (Schedule Performance)",
        PROJECT_WBS,
        Currency,
        Current,
        now(ForecastCostSchedule),
        vendor_formula
),
    field!(
        "dd02.forecast_at_completion_labor_units_earned_value_performance",
        "Forecast at Completion: Labor Units (Earned Value Performance)",
        PROJECT_WBS,
        Hours,
        Current,
        now(ForecastLaborEarned),
        vendor_formula
),
    field!(
        "dd02.forecast_at_completion_labor_units_schedule_performance",
        "Forecast at Completion: Labor Units (Schedule Performance)",
        PROJECT_WBS,
        Hours,
        Current,
        now(ForecastLaborSchedule),
        vendor_formula
),
    field!(
        "dd02.forecast_at_completion_schedule_earned_value_performance",
        "Forecast at Completion: Schedule (Earned Value Performance)",
        PROJECT_WBS,
        Currency,
        Current,
        now(ForecastScheduleEarned),
        vendor_formula
),
    field!(
        "dd02.forecast_at_completion_schedule_schedule_performance",
        "Forecast at Completion: Schedule (Schedule Performance)",
        ROLLUP_ACTIVITY,
        WorkingMinutes,
        Current,
        now(ForecastScheduleDates),
        vendor_formula
),
    field!(
        "dd02.independent_etc_labor_units",
        "Independent ETC Labor Units",
        PROJECT_WBS,
        Hours,
        Current,
        now(IndependentEtcLaborUnits),
        unverified_description
),
    field!(
        "dd02.independent_etc_total_cost",
        "Independent ETC Total Cost",
        PROJECT_WBS,
        Currency,
        Current,
        now(IndependentEtcCost),
        unverified_description
),
    field!(
        "dd02.labor_cost_percent_complete",
        "Labor Cost % Complete",
        COST_PERCENT_SCOPES,
        Percent,
        Current,
        now(LaborCostPercent),
        vendor_formula
),
    field!(
        "dd02.material_cost_percent_complete",
        "Material Cost % Complete",
        ROLLUP_ACTIVITY,
        Percent,
        Current,
        now(MaterialCostPercent),
        vendor_formula
),
    field!(
        "dd02.nonlabor_cost_percent_complete",
        "Nonlabor Cost % Complete",
        COST_PERCENT_SCOPES,
        Percent,
        Current,
        now(NonlaborCostPercent),
        vendor_formula
),
    field!(
        "dd02.performance_percent_complete",
        "Performance % Complete",
        ACTIVITY_PROJECT,
        Percent,
        Current,
        now(PerformancePercent),
        unverified_description
),
    field!(
        "dd02.performance_percent_complete_labor_units",
        "Performance % Complete - Labor Units",
        ROLLUP_ACTIVITY,
        Percent,
        Current,
        now(PerformanceLaborPercent),
        vendor_formula
),
    field!(
        "dd02.planned_value_cost",
        "Planned Value Cost",
        ACTIVITY_PROJECT,
        Currency,
        Current,
        now(PlannedValueCost),
        unverified_description
),
    field!(
        "dd02.planned_value_cost_activities",
        "Planned Value Cost (Activities)",
        ACTIVITY,
        Currency,
        Current,
        now(PlannedValueCost),
        vendor_formula
),
    field!(
        "dd02.planned_value_cost_eps",
        "Planned Value Cost (EPS)",
        EPS,
        Currency,
        Current,
        now(PlannedValueCost),
        unverified_description
),
    field!(
        "dd02.planned_value_labor_units_activities",
        "Planned Value Labor Units (Activities)",
        ACTIVITY,
        Hours,
        Current,
        now(PlannedValueLaborUnits),
        vendor_formula
),
    field!(
        "dd02.planned_value_labor_units_eps",
        "Planned Value Labor Units (EPS)",
        EPS,
        Hours,
        Current,
        now(PlannedValueLaborUnits),
        vendor_formula
),
    field!(
        "dd02.schedule_percent_complete_activities",
        "Schedule % Complete (Activities)",
        ACTIVITY,
        Percent,
        Current,
        now(SchedulePercent),
        vendor_formula
),
    field!(
        "dd02.schedule_percent_complete_eps",
        "Schedule % Complete (EPS)",
        EPS,
        Percent,
        Current,
        now(ScheduleCostPercent),
        vendor_formula
),
    field!(
        "dd02.schedule_performance_index_labor_units",
        "Schedule Performance Index - Labor Units",
        ROLLUP_ACTIVITY,
        Ratio,
        Current,
        now(LaborSchedulePerformanceIndex),
        vendor_formula
),
    field!(
        "dd02.to_complete_performance_index_earned_value",
        "To Complete Performance Index (Earned Value)",
        PROJECT_WBS,
        Ratio,
        Current,
        now(ToCompleteEarnedIndex),
        vendor_formula
),
    field!(
        "dd02.to_complete_performance_index_index_performance",
        "To Complete Performance Index (Index Performance)",
        PROJECT_WBS,
        Ratio,
        Current,
        now(ToCompleteIndexPerformance),
        vendor_formula
),
    field!(
        "dd02.to_date_schedule_earned_value",
        "To Date: Schedule (Earned Value)",
        PROJECT_WBS,
        Currency,
        Current,
        now(ToDateScheduleEarned),
        vendor_formula
),
    field!(
        "dd02.to_date_schedule_schedule_performance",
        "To Date: Schedule (Schedule Performance)",
        PROJECT_WBS,
        ExactWorkingMinutes,
        Current,
        now(ToDateScheduleDates),
        vendor_formula
),
    Field {
        provenance: "The 26.4 release summary",
..field!("current.estimate_time_to_complete", "Estimate Time to Complete", ALL, Hours, Current, now(EstimateTimeToComplete), vendor_formula)
    },
    Field {
        provenance: "The release summary",
..field!("current.etc_labor_units", "ETC Labor Units", ACTIVITY_ASSIGNMENT, Hours, Current, now(EtcLaborUnits), vendor_formula)
    },
    Field {
        provenance: "The release summary",
..field!("current.planned_start", "Planned Start", PROJECT_WBS, DateTime, Current, now(PlannedStart), vendor_description)
    },
    Field {
        provenance: "The release summary",
..field!("current.planned_finish", "Planned Finish", PROJECT_WBS, DateTime, Current, now(PlannedFinish), vendor_description)
    },
    Field {
        provenance: "The release summary",
..field!("current.planned_duration", "Planned Duration", PROJECT_WBS, WorkingMinutes, Current, now(PlannedDuration), vendor_description)
    },
    // Labels are unique in the catalogue: DD-04's activity field already carries "Duration % Complete", so the
    // project and WBS field is scope-qualified like DD-04's "Planned Start Date (EPS)".
    Field {
        provenance: "The release summary",
..field!("current.duration_percent_complete", "Duration % Complete (Project/WBS)", PROJECT_WBS, Percent, Current, now(DurationPercent), vendor_formula)
    },
];

use super::{
    account_detail_fields::DD11_FIELDS, cost_unit_fields::DD03_FIELDS,
    count_summary_fields::DD06_FIELDS, date_duration_fields::DD04_FIELDS, eppm_web_fields::DD08_FIELDS,
    finance_detail_fields::DD10_FIELDS, project_detail_fields::DD09_FIELDS,
    report_service_detail_fields::DD12_FIELDS, resource_assignment_fields::DD05_FIELDS,
    risk_issue_fields::DD07_FIELDS,
};

const FIELD_GROUPS: &[&[Field]] = &[
    BASELINE_AND_EARNED_VALUE_FIELDS,
    &DD03_FIELDS,
    &DD04_FIELDS,
    &DD05_FIELDS,
    &DD06_FIELDS,
    &DD07_FIELDS,
    &DD08_FIELDS,
    &DD09_FIELDS,
    &DD10_FIELDS,
    &DD11_FIELDS,
    &DD12_FIELDS,
];
const FIELD_COUNT: usize = BASELINE_AND_EARNED_VALUE_FIELDS.len()
    + DD03_FIELDS.len()
    + DD04_FIELDS.len()
    + DD05_FIELDS.len()
    + DD06_FIELDS.len()
    + DD07_FIELDS.len()
    + DD08_FIELDS.len()
    + DD09_FIELDS.len()
    + DD10_FIELDS.len()
    + DD11_FIELDS.len()
    + DD12_FIELDS.len();

const fn all_fields() -> [Field; FIELD_COUNT] {
    let mut fields = [BASELINE_AND_EARNED_VALUE_FIELDS[0]; FIELD_COUNT];
    let mut group = 0;
    let mut index = 0;
    while group < FIELD_GROUPS.len() {
        let source = FIELD_GROUPS[group];
        let mut field = 0;
        while field < source.len() {
            fields[index] = source[field];
            index += 1;
            field += 1;
        }
        group += 1;
    }
    fields
}

pub const FIELDS: &[Field] = &all_fields();

pub fn field_by_id(id: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|field| field.id == id)
}

pub(crate) fn match_field_for_column(column: ActivityColumn) -> Option<&'static Field> {
    let slot = column.baseline_match_slot()?;
    FIELDS.iter().find(|field| {
        matches!(field.rule, Rule::Current(Metric::BaselineMatch))
            && field.applies(Subject::Activity, slot)
    })
}
