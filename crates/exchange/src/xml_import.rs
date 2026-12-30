//! Semantic import of a bounded profile of 22.12 release XML (EXCHANGE-004-XML-TASK-PROFILE).
//!
//! The XML is read into the same typed project an XER import gives. To keep one set
//! of rules (WBS identities, calendars, exact hour text, refusals), the profile is
//! written as an in-memory XER-shaped source with only the cells SAM models, and
//! `project_import` projects it. That source also holds the whole original XML (one
//! `SAMXML` row, base64), so an unchanged export returns the original bytes and an
//! edited export patches only the edited elements (`xml_export`). Anything the
//! profile does not name is refused, naming the element; nothing is imported.
use crate::project_import::{self, ImportContext};
/// The XML kept beside a project is held as an XER-shaped source, so it has the XER source limit (256 MiB, the size a
/// workspace stores a retained source at); a real XML export of tens of MB imports.
pub const MAX_XML_SOURCE_BYTES: usize = project_import::MAX_SOURCE_BYTES;
use crate::xml::CompatXmlDocument;
use crate::{TextEncoding, XerDocument};
use sam_domain::{sha256, workspace::ProjectDocument};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

mod accounts;
mod activity_parts;
mod codes;
mod compat_schema;
pub mod packet;
mod resources;
mod roles;
mod structure_codes;

pub const PROFILE: &str = "xml-single-project-v1";
/// The XER-shaped table that keeps the original XML beside the typed project.
pub const XML_TABLE: &str = "SAMXML";
/// The XER-shaped table naming elements of the XML that no release's schema names and that hold a value (schemacov
pub const UNKNOWN_TABLE: &str = "SAMXMLUNKNOWN";
type Result<T> = std::result::Result<T, String>;

const ROOT_RETAINED: &[&str] = &[
    "DisplayCurrency", "Currency", "FinancialPeriodTemplate",
    // xchgacct: The 25.12 release writes RoleRateNew beside RoleRate (the same prices; RoleRate is read) and ExpenseCategory for
    // its expenses (kept with the expenses in the original bytes).
    "RoleRateNew",
];
const PROJECT: &[&str] = &[
    "ActivityDefaultActivityType", "ActivityDefaultCalendarObjectId", "ActivityDefaultCostAccountObjectId", "ActivityDefaultDurationType",
    "ActivityDefaultPercentCompleteType", "ActivityDefaultPricePerUnit", "ActivityIdBasedOnSelectedActivity", "ActivityIdIncrement",
    "ActivityIdPrefix", "ActivityIdSuffix", "ActivityPercentCompleteBasedOnActivitySteps", "AddActualToRemaining", "AddedBy",
    "AllowNegativeActualUnitsFlag", "AllowStatusReview", "AnnualDiscountRate", "AnticipatedFinishDate", "AnticipatedStartDate",
    "AssignmentDefaultDrivingFlag", "AssignmentDefaultRateType", "CheckOutStatus", "CostQuantityRecalculateFlag", "CriticalActivityFloatLimit",
    "CriticalActivityPathType", "CurrentBaselineProjectObjectId", "DataDate", "DateAdded", "DefaultPriceTimeUnits", "DiscountApplicationPeriod",
    "EarnedValueComputeType", "EarnedValueETCComputeType", "EarnedValueETCUserValue", "EarnedValueUserPercent", "EnableSummarization",
    "FinancialPeriodTemplateId", "FiscalYearStartMonth", "GUID", "Id", "IndependentETCLaborUnits", "IndependentETCTotalCost",
    "LastFinancialPeriodObjectId", "LevelingPriority", "LinkActualToActualThisPeriod", "LinkPercentCompleteWithActual",
    "LinkPlannedAndAtCompletionFlag", "MustFinishByDate", "Name", "OBSObjectId", "ObjectId", "OriginalBudget", "ParentEPSObjectId",
    "PlannedStartDate", "PrimaryResourcesCanMarkActivitiesAsCompleted", "ProjectForecastStartDate", "ResetPlannedToRemainingFlag",
    "ResourceCanBeAssignedToSameActivityMoreThanOnce", "ResourcesCanAssignThemselvesToActivities", "ScheduledFinishDate", "Status",
    "StrategicPriority", "SummarizeToWBSLevel", "SummaryLevel", "UseProjectBaselineForEarnedValue", "WBSCodeSeparator", "WBSObjectId",
    "WebSiteRootDirectory", "WebSiteURL",
];
/// BaselineProject's elements (refapibo.xsd BaselineProjectType; B30 follow-up (k)). A baseline is read with the
/// same rules as the Project; elements SAM does not read stay in the original bytes.
const BASELINE_PROJECT: &[&str] = &[
    "ActivityDefaultActivityType", "ActivityDefaultCalendarObjectId", "ActivityDefaultCostAccountObjectId", "ActivityDefaultDurationType",
    "ActivityDefaultPercentCompleteType", "ActivityDefaultPricePerUnit", "ActivityIdBasedOnSelectedActivity", "ActivityIdIncrement",
    "ActivityIdPrefix", "ActivityIdSuffix", "ActivityPercentCompleteBasedOnActivitySteps", "AddActualToRemaining", "AddedBy",
    "AnnualDiscountRate", "AnticipatedFinishDate", "AnticipatedStartDate", "AssignmentDefaultDrivingFlag", "AssignmentDefaultRateType",
    "BaselineTypeName", "BaselineTypeObjectId", "CheckOutDate", "CheckOutStatus", "CheckOutUserObjectId", "ContainsSummaryData",
    "CostQuantityRecalculateFlag", "CreateDate", "CreateUser", "CriticalActivityFloatLimit", "CriticalActivityPathType", "CurrentBudget",
    "CurrentVariance", "DataDate", "DateAdded", "DefaultPriceTimeUnits", "Description", "DiscountApplicationPeriod",
    "DistributedCurrentBudget", "EnableSummarization", "FinishDate", "FiscalYearStartMonth", "ForecastFinishDate", "ForecastStartDate",
    "GUID", "HasFutureBucketData", "Id", "IndependentETCLaborUnits", "IndependentETCTotalCost", "LastBaselineUpdateDate",
    "LastFinancialPeriodObjectId", "LastSummarizedDate", "LastUpdateDate", "LastUpdateUser", "LevelingPriority",
    "LinkActualToActualThisPeriod", "LinkPercentCompleteWithActual", "LinkPlannedAndAtCompletionFlag", "MustFinishByDate", "Name",
    "OBSName", "OBSObjectId", "ObjectId", "OriginalBudget", "OriginalProjectObjectId", "OwnerResourceObjectId", "ParentEPSObjectId",
    "PlannedStartDate", "PrimaryResourcesCanMarkActivitiesAsCompleted", "ProjectForecastStartDate", "ProposedBudget",
    "ResetPlannedToRemainingFlag", "ResourceCanBeAssignedToSameActivityMoreThanOnce", "ResourcesCanAssignThemselvesToActivities",
    "ResourcesCanEditAssignmentPercentComplete", "RiskLevel", "ScheduledFinishDate", "StartDate", "Status", "StrategicPriority",
    "SummarizeToWBSLevel", "SummarizedDataDate", "SummaryAccountingVarianceByCost", "SummaryAccountingVarianceByLaborUnits",
    "SummaryActivityCount", "SummaryActualDuration", "SummaryActualExpenseCost", "SummaryActualFinishDate", "SummaryActualLaborCost",
    "SummaryActualLaborUnits", "SummaryActualMaterialCost", "SummaryActualNonLaborCost", "SummaryActualNonLaborUnits",
    "SummaryActualStartDate", "SummaryActualThisPeriodCost", "SummaryActualThisPeriodLaborCost", "SummaryActualThisPeriodLaborUnits",
    "SummaryActualThisPeriodMaterialCost", "SummaryActualThisPeriodNonLaborCost", "SummaryActualThisPeriodNonLaborUnits",
    "SummaryActualTotalCost", "SummaryActualValueByCost", "SummaryActualValueByLaborUnits", "SummaryAtCompletionDuration",
    "SummaryAtCompletionExpenseCost", "SummaryAtCompletionLaborCost", "SummaryAtCompletionLaborUnits", "SummaryAtCompletionMaterialCost",
    "SummaryAtCompletionNonLaborCost", "SummaryAtCompletionNonLaborUnits", "SummaryAtCompletionTotalCost",
    "SummaryAtCompletionTotalCostVariance", "SummaryBaselineCompletedActivityCount", "SummaryBaselineDuration",
    "SummaryBaselineExpenseCost", "SummaryBaselineFinishDate", "SummaryBaselineInProgressActivityCount", "SummaryBaselineLaborCost",
    "SummaryBaselineLaborUnits", "SummaryBaselineMaterialCost", "SummaryBaselineNonLaborCost", "SummaryBaselineNonLaborUnits",
    "SummaryBaselineNotStartedActivityCount", "SummaryBaselineStartDate", "SummaryBaselineTotalCost", "SummaryBudgetAtCompletionByCost",
    "SummaryBudgetAtCompletionByLaborUnits", "SummaryCompletedActivityCount", "SummaryCostPercentComplete", "SummaryCostPercentOfPlanned",
    "SummaryCostPerformanceIndexByCost", "SummaryCostPerformanceIndexByLaborUnits", "SummaryCostVarianceByCost",
    "SummaryCostVarianceByLaborUnits", "SummaryCostVarianceIndex", "SummaryCostVarianceIndexByCost",
    "SummaryCostVarianceIndexByLaborUnits", "SummaryDurationPercentComplete", "SummaryDurationPercentOfPlanned", "SummaryDurationVariance",
    "SummaryEarnedValueByCost", "SummaryEarnedValueByLaborUnits", "SummaryEstimateAtCompletionByCost",
    "SummaryEstimateAtCompletionByLaborUnits", "SummaryEstimateAtCompletionHighPercentByLaborUnits",
    "SummaryEstimateAtCompletionLowPercentByLaborUnits", "SummaryEstimateToCompleteByCost", "SummaryEstimateToCompleteByLaborUnits",
    "SummaryExpenseCostPercentComplete", "SummaryExpenseCostVariance", "SummaryFinishDateVariance", "SummaryInProgressActivityCount",
    "SummaryLaborCostPercentComplete", "SummaryLaborCostVariance", "SummaryLaborUnitsPercentComplete", "SummaryLaborUnitsVariance",
    "SummaryMaterialCostPercentComplete", "SummaryMaterialCostVariance", "SummaryNonLaborCostPercentComplete",
    "SummaryNonLaborCostVariance", "SummaryNonLaborUnitsPercentComplete", "SummaryNonLaborUnitsVariance", "SummaryNotStartedActivityCount",
    "SummaryPerformancePercentCompleteByLaborUnits", "SummaryPlannedCost", "SummaryPlannedDuration", "SummaryPlannedExpenseCost",
    "SummaryPlannedFinishDate", "SummaryPlannedLaborCost", "SummaryPlannedLaborUnits", "SummaryPlannedMaterialCost",
    "SummaryPlannedNonLaborCost", "SummaryPlannedNonLaborUnits", "SummaryPlannedStartDate", "SummaryPlannedValueByCost",
    "SummaryPlannedValueByLaborUnits", "SummaryProgressFinishDate", "SummaryRemainingDuration", "SummaryRemainingExpenseCost",
    "SummaryRemainingFinishDate", "SummaryRemainingLaborCost", "SummaryRemainingLaborUnits", "SummaryRemainingMaterialCost",
    "SummaryRemainingNonLaborCost", "SummaryRemainingNonLaborUnits", "SummaryRemainingStartDate", "SummaryRemainingTotalCost",
    "SummarySchedulePercentComplete", "SummarySchedulePercentCompleteByCost", "SummarySchedulePercentCompleteByLaborUnits",
    "SummarySchedulePerformanceIndexByCost", "SummarySchedulePerformanceIndexByLaborUnits", "SummaryScheduleVarianceByCost",
    "SummaryScheduleVarianceByLaborUnits", "SummaryScheduleVarianceIndex", "SummaryScheduleVarianceIndexByCost",
    "SummaryScheduleVarianceIndexByLaborUnits", "SummaryStartDateVariance", "SummaryToCompletePerformanceIndexByCost",
    "SummaryTotalCostVariance", "SummaryTotalFloat", "SummaryUnitsPercentComplete", "SummaryVarianceAtCompletionByLaborUnits",
    "TotalBenefitPlan", "TotalBenefitPlanTally", "TotalSpendingPlan", "TotalSpendingPlanTally", "UnallocatedBudget",
    "UndistributedCurrentVariance", "WBSCodeSeparator", "WBSObjectId", "WebSiteRootDirectory", "WebSiteURL", "Code", "UDF", "Spread",
    "ProjectResourceSpread", "ProjectRoleSpread", "Calendar", "WBS", "ProjectResource", "ProjectResourceQuantity",
    "ProjectBudgetChangeLog", "WBSMilestone", "ProjectNote", "ProjectThreshold", "ProjectSpendingPlan", "ProjectFunding",
    "ActivityCodeType", "ActivityCode", "Activity", "ResourceAssignment", "ActivityExpense", "ActivityNote", "ActivityStep",
    "Relationship", "ActivityPeriodActual", "ProjectIssue", "ResourceAssignmentPeriodActual", "Document", "ProjectDocument", "Risk",
    "ActivityRisk",
];
const PROJECT_PARTS: &[&str] = &[
    "Calendar", "WBS", "Activity", "Relationship", "ScheduleOptions", "ResourceAssignment", "ActivityCodeType", "ActivityCode", "UDF", "Code",
    // retained bytes (steps_exchange::steps_from_xml reads them).
    "ActivityStep",
    // and pub-xer-checker-expressway-project); ProjectNote is read into WBSMEMO, the rest stay in the original bytes.
    "ProjectNote", "ActivityExpense", "ActivityNote", "WBSMilestone", "ProjectThreshold", "ProjectSpendingPlan", "ProjectFunding",
    "ProjectBudgetChangeLog", "ActivityPeriodActual", "ResourceAssignmentPeriodActual", "ProjectIssue", "Document", "ProjectDocument",
    "Risk", "ActivityRisk", "ProjectResource", "ProjectResourceQuantity",
];
/// The Project collections kept in the original bytes only (counted in the report).
const PROJECT_KEPT_PARTS: &[&str] = &[
    "ActivityExpense", "ActivityNote", "WBSMilestone", "ProjectThreshold", "ProjectSpendingPlan", "ProjectFunding", "ProjectBudgetChangeLog",
    "ActivityPeriodActual", "ResourceAssignmentPeriodActual", "ProjectIssue", "Document", "ProjectDocument", "Risk", "ActivityRisk",
    "ProjectResource", "ProjectResourceQuantity",
];
const CALENDAR: &[&str] = &[
    "BaseCalendarObjectId", "HoursPerDay", "HoursPerMonth", "HoursPerWeek", "HoursPerYear", "IsDefault", "IsPersonal", "Name", "ObjectId",
    "ProjectObjectId", "Type", "StandardWorkWeek", "HolidayOrExceptions",
];
const WBS: &[&str] = &[
    "AnticipatedFinishDate", "AnticipatedStartDate", "Code", "EarnedValueComputeType", "EarnedValueETCComputeType", "EarnedValueETCUserValue",
    "EarnedValueUserPercent", "GUID", "IndependentETCLaborUnits", "IndependentETCTotalCost", "Name", "OBSObjectId", "ObjectId", "OriginalBudget",
    "ParentObjectId", "ProjectObjectId", "SequenceNumber", "Status", "WBSCategoryObjectId",
];
/// WBSCategory, the standard WBS category dictionary at the top of the file (UI-02; fields as the standard EPPM 26 web services
/// list them for WBSCategory, unverified against an XML export).
const WBS_CATEGORY: &[&str] = &["CreateDate", "CreateUser", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId", "SequenceNumber"];
const ACTIVITY: &[&str] = &[
    "ActualDuration", "ActualFinishDate", "ActualLaborCost", "ActualLaborUnits", "ActualNonLaborCost", "ActualNonLaborUnits", "ActualStartDate",
    "ActualThisPeriodLaborCost", "ActualThisPeriodLaborUnits", "ActualThisPeriodNonLaborCost", "ActualThisPeriodNonLaborUnits",
    "AtCompletionDuration", "AtCompletionExpenseCost", "AtCompletionLaborCost", "AtCompletionLaborUnits", "AtCompletionNonLaborCost",
    "AtCompletionNonLaborUnits", "AutoComputeActuals", "CalendarObjectId", "DurationPercentComplete", "DurationType", "EstimatedWeight",
    "ExpectedFinishDate", "ExternalEarlyStartDate", "ExternalLateFinishDate", "Feedback", "FinishDate", "GUID", "Id", "IsNewFeedback",
    "LevelingPriority", "Name", "NonLaborUnitsPercentComplete", "NotesToResources", "ObjectId", "PercentComplete", "PercentCompleteType",
    "PhysicalPercentComplete", "PlannedDuration", "PlannedFinishDate", "PlannedLaborCost", "PlannedLaborUnits", "PlannedNonLaborCost",
    "PlannedNonLaborUnits", "PlannedStartDate", "PrimaryConstraintDate", "PrimaryConstraintType", "PrimaryResourceObjectId", "ProjectObjectId",
    "RemainingDuration", "RemainingEarlyFinishDate", "RemainingEarlyStartDate", "RemainingLaborCost", "RemainingLaborUnits",
    "RemainingLateFinishDate", "RemainingLateStartDate", "RemainingNonLaborCost", "RemainingNonLaborUnits", "ResumeDate", "ReviewRequired",
    "ScopePercentComplete", "SecondaryConstraintDate", "SecondaryConstraintType", "StartDate", "Status", "SuspendDate", "Type",
    "UnitsPercentComplete", "WBSObjectId",
];
/// Activity elements that carry cost, units or resource data: they must be zero (or nil),
/// because SAM does not model them and a nonzero value would be silently carried.
const ACTIVITY_ZERO: &[&str] = &[
    "ActualLaborCost", "ActualLaborUnits", "ActualNonLaborCost", "ActualNonLaborUnits", "ActualThisPeriodLaborCost",
    "ActualThisPeriodLaborUnits", "ActualThisPeriodNonLaborCost", "ActualThisPeriodNonLaborUnits", "AtCompletionExpenseCost",
    "AtCompletionLaborCost", "AtCompletionLaborUnits", "AtCompletionNonLaborCost", "AtCompletionNonLaborUnits",
    "NonLaborUnitsPercentComplete", "PlannedLaborCost", "PlannedLaborUnits",
    "PlannedNonLaborCost", "PlannedNonLaborUnits", "RemainingLaborCost", "RemainingLaborUnits", "RemainingNonLaborCost", "RemainingNonLaborUnits",
    "ScopePercentComplete", "UnitsPercentComplete",
];
/// Progress elements the standard behaviour computes from the actual dates and the durations. SAM does not read them: they are
/// zero on an activity that is Not Started, and a non-negative number on a started or completed one,
/// and stay in the original bytes.
const ACTIVITY_PROGRESS: &[&str] = &["ActualDuration", "DurationPercentComplete", "PercentComplete"];
/// Activity Type, Duration Type, Status, constraint and relationship spellings, as the 22.12 release names the values.
/// Only "Task Dependent", "Fixed Duration and Units", "Not Started", "Duration" and "Finish to Start" are seen
/// in a retained 22.12 release XML export; the rest are the 22.12 release's own value labels (its database report views,
/// with "&" written "and" as the retained export writes it) and are confirmed by the XML behaviour.
const ACTIVITY_TYPES: &[(&str, &str)] = &[
    ("Task Dependent", "TT_Task"), ("Start Milestone", "TT_Mile"), ("Finish Milestone", "TT_FinMile"),
    ("Level of Effort", "TT_LOE"), ("Level Of Effort", "TT_LOE"), ("WBS Summary", "TT_WBS"),
    // it opens for inspection and Schedule names the reviewed resource copy, as from an XER.
    ("Resource Dependent", "TT_Rsrc"),
];
const DURATION_TYPES: &[(&str, &str)] = &[
    ("Fixed Duration and Units", "DT_FixedDUR2"), ("Fixed Duration & Units", "DT_FixedDUR2"),
    ("Fixed Duration and Units/Time", "DT_FixedDrtn"), ("Fixed Duration & Units/Time", "DT_FixedDrtn"),
    ("Fixed Units", "DT_FixedQty"), ("Fixed Units/Time", "DT_FixedRate"),
];
const STATUSES: &[(&str, &str)] = &[("Not Started", "TK_NotStart"), ("In Progress", "TK_Active"), ("Completed", "TK_Complete")];
const CONSTRAINTS: &[(&str, &str)] = &[
    ("Start On", "CS_MSO"), ("Start On or Before", "CS_MSOB"), ("Start On or After", "CS_MSOA"),
    ("Finish On", "CS_MEO"), ("Finish On or Before", "CS_MEOB"), ("Finish On or After", "CS_MEOA"),
    ("As Late As Possible", "CS_ALAP"), ("Mandatory Start", "CS_MANDSTART"), ("Mandatory Finish", "CS_MANDFIN"),
];
pub(crate) const RELATIONSHIP_TYPES: &[(&str, &str)] = &[
    ("Finish to Start", "PR_FS"), ("Finish to Finish", "PR_FF"), ("Start to Start", "PR_SS"), ("Start to Finish", "PR_SF"),
];
const CRITICAL_PATH_TYPES: &[(&str, &str)] = &[("Critical Float", "CT_TotFloat"), ("Longest Path", "CT_DrivPath")];
const OUT_OF_SEQUENCE: &[(&str, &str)] =
    &[("Retained Logic", "retained_logic"), ("Progress Override", "progress_override"), ("Actual Dates", "actual_dates")];
const TOTAL_FLOAT_TYPES: &[(&str, &str)] = &[
    ("Smallest of Start Float and Finish Float", "FT_Min"),
    ("Start Float = Late Start - Early Start", "FT_SS"),
    ("Finish Float = Late Finish - Early Finish", "FT_FF"),
];
const LAG_CALENDARS: &[(&str, &str)] = &[
    ("Predecessor Activity Calendar", "rcal_Predecessor"),
    ("Successor Activity Calendar", "rcal_Successor"),
    ("24 Hour Calendar", "rcal_24Hour"),
    ("Project Default Calendar", "rcal_ProjDefault"),
];
const RELATIONSHIP: &[&str] = &[
    "Comments", "Lag", "ObjectId", "PredecessorActivityObjectId", "PredecessorProjectObjectId", "SuccessorActivityObjectId",
    "SuccessorProjectObjectId", "Type",
];
const OPTIONS: &[&str] = &[
    "CalculateFloatBasedOnFinishDate", "ComputeTotalFloatType", "CriticalActivityFloatThreshold", "CriticalActivityPathType",
    "ExternalProjectPriorityLimit", "IgnoreOtherProjectRelationships", "IncludeExternalResAss", "LevelAllResources", "LevelWithinFloat",
    "MakeOpenEndedActivitiesCritical", "MaximumMultipleFloatPaths", "MinFloatToPreserve", "MultipleFloatPathsEnabled",
    "MultipleFloatPathsEndingActivityObjectId", "MultipleFloatPathsUseTotalFloat", "OutOfSequenceScheduleType", "OverAllocationPercentage",
    "PreserveScheduledEarlyAndLateDates", "PriorityList", "ProjectObjectId", "RelationshipLagCalendar", "ResourceList",
    "StartToStartLagCalculationType", "UseExpectedFinishDates",
];
/// standard-named elements SAM does not read that can change calculated dates. The 25.12 release writes the
/// schedule options only inside ScheduleOptions, which SAM reads; a file that holds one of these on the Project itself (older
/// releases) carries a value SAM calculates without, so a populated one blocks Schedule like an unknown element.
/// Everything else names on an Activity, Relationship, Calendar or WBS that SAM does not read is a calculated result
/// (dates, floats, summaries, variances, baselines) or descriptive, and cannot move a date.
const DATE_DRIVING: &[&str] = &[
    "Project/CalculateFloatBasedOnFinishDate", "Project/ComputeTotalFloatType", "Project/CriticalActivityFloatThreshold",
    "Project/CriticalFloatThreshold", "Project/IgnoreOtherProjectRelationships", "Project/LevelAllResources", "Project/LevelDateFlag",
    "Project/LevelWithinFloat", "Project/LimitMultipleFloatPaths", "Project/MakeOpenEndedActivitiesCritical", "Project/MaximumMultipleFloatPaths",
    "Project/MultipleFloatPathsEnabled", "Project/MultipleFloatPathsUseTotalFloat", "Project/OutOfSequenceScheduleType",
    "Project/RelationshipLagCalendar", "Project/ScheduleWBSHierarchyType", "Project/StartToStartLagCalculationType",
    "Project/UseExpectedFinishDates", "Project/ProjectScheduleType",
];

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[derive(Debug, Serialize)]
pub struct XmlImportReport {
    pub profile: &'static str,
    pub source_sha256: String,
    pub source_bytes: usize,
    pub project_id: String,
    pub activities: usize,
    pub relationships: usize,
    pub calendars: usize,
    pub wbs_nodes: usize,
    pub resources: usize,
    pub resource_rates: usize,
    pub assignments: usize,
    /// Elements SAM reads, by element path.
    pub interpreted_elements: Vec<String>,
    /// Elements kept only in the original bytes, with how many of each.
    pub retained_elements: BTreeMap<String, usize>,
    pub calculation_blockers: Vec<String>,
    pub notes: Vec<String>,
}
pub struct XmlPreview {
    pub document: ProjectDocument,
    pub report: XmlImportReport,
    pub(crate) wbs_identities: BTreeMap<String, String>,
}

fn at(doc: &CompatXmlDocument, i: usize, message: &str) -> String {
    format!("{message} [byte {}]. The XML was not imported.", doc.start_of(i))
}

/// An Activity GUID in the text form the standard behaviour writes to XER TASK.guid, so XML and XER imports of one
/// project store the same value. XML writes `{C421F4C1-7162-447F-...}`;
/// XER writes the GUID's 16 bytes in Windows order (first three groups little-endian) as
/// XML/XER pair). Text that is not a GUID is kept as written.
pub(crate) fn xer_guid(text: &str) -> String {
    let inner = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(text);
    let groups: Vec<&str> = inner.split('-').collect();
    let lengths: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    if lengths != [8, 4, 4, 4, 12] || !groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_hexdigit())) {
        return text.to_owned();
    }
    let hex = groups.concat();
    let mut bytes: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or(0)).collect();
    bytes[0..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(22);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// The direct children of one element: those in the profile's list at most once, and any other element kept unread.
struct Scope<'a> {
    doc: &'a CompatXmlDocument,
    at: usize,
    what: String,
    map: BTreeMap<&'a str, usize>,
    used: BTreeSet<&'static str>,
    /// elements outside the profile's list, each occurrence: kept in the original bytes, never read.
    unlisted: Vec<&'a str>,
}
impl<'a> Scope<'a> {
    fn new(doc: &'a CompatXmlDocument, at: usize, what: &str, known: &[&str], parts: &[&str]) -> Result<Self> {
        let mut map = BTreeMap::new();
        let mut unlisted = vec![];
        let record = compat_schema::record_of(what);
        for &k in doc.kids(at) {
            let name = doc.compat_name(k).ok_or_else(|| self::at(doc, k, &format!("{what}: element {} is not in the source namespace", doc.local_name(k))))?;
            if parts.contains(&name) {
                continue;
            }
            // Primary/Secondary/TertiaryBaselineObjectId, so every 25.12 release XML export was refused): an element SAM does not
            // read is never a reason to refuse a file the standard behaviour imports. It stays in the original bytes (an export gives it back),
            // the import names it, and one no release's schema names that holds a value blocks Schedule (`finish_select`).
            if !known.contains(&name) {
                doc.note_unlisted(format!("{record}/{name}"), compat_schema::names(record, name), doc.holds_value(k));
                unlisted.push(name);
                continue;
            }
            if map.insert(name, k).is_some() {
                return Err(self::at(doc, k, &format!("{what}: element {name} appears twice")));
            }
        }
        Ok(Self { doc, at, what: what.to_owned(), map, used: BTreeSet::new(), unlisted })
    }
    fn node(&mut self, name: &'static str) -> Option<usize> {
        self.used.insert(name);
        self.map.get(name).copied()
    }
    /// Required scalar text; nil, empty and nested content are refused.
    fn req(&mut self, name: &'static str) -> Result<String> {
        let Some(i) = self.node(name) else {
            return Err(at(self.doc, self.at, &format!("{}: element {name} is missing", self.what)));
        };
        if !self.doc.plain_leaf(i) || self.doc.is_nil(i) || self.doc.text_of(i).is_empty() {
            return Err(at(self.doc, i, &format!("{}: element {name} must hold text", self.what)));
        }
        cell(self.doc.text_of(i), &format!("{} {name}", self.what)).map(str::to_owned)
    }
    /// Scalar text, or None when the element is absent, nil or empty.
    fn opt(&mut self, name: &'static str) -> Result<Option<String>> {
        let Some(i) = self.node(name) else { return Ok(None) };
        if !self.doc.plain_leaf(i) {
            return Err(at(self.doc, i, &format!("{}: element {name} must be plain text or nil", self.what)));
        }
        if self.doc.is_nil(i) || self.doc.text_of(i).is_empty() {
            return Ok(None);
        }
        cell(self.doc.text_of(i), &format!("{} {name}", self.what)).map(|t| Some(t.to_owned()))
    }
    fn nil(&mut self, name: &'static str, why: &str) -> Result<()> {
        if let Some(value) = self.opt(name)? {
            let i = self.map[name];
            return Err(at(self.doc, i, &format!("{}: element {name} holds {value:?}; {why}", self.what)));
        }
        Ok(())
    }
    fn number(&mut self, name: &'static str) -> Result<String> {
        let v = self.req(name)?;
        if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
            return Err(at(self.doc, self.map[name], &format!("{}: element {name} {v:?} is not a whole number", self.what)));
        }
        Ok(v)
    }
    fn pick(&mut self, name: &'static str, table: &[(&str, &str)]) -> Result<String> {
        let v = self.req(name)?;
        table.iter().find(|(k, _)| *k == v).map(|(_, x)| (*x).to_owned()).ok_or_else(|| {
            let admitted: Vec<String> = table.iter().map(|(k, _)| format!("{k:?}")).collect();
            at(self.doc, self.map[name], &format!("{}: element {name} {v:?} has not been observed from source XML and is not imported (admitted: {})", self.what, admitted.join(", ")))
        })
    }
    /// Like `pick`, but an absent, nil or empty element gives None.
    fn pick_opt(&mut self, name: &'static str, table: &[(&str, &str)]) -> Result<Option<String>> {
        let Some(v) = self.opt(name)? else { return Ok(None) };
        table.iter().find(|(k, _)| *k == v).map(|(_, x)| Some((*x).to_owned())).ok_or_else(|| {
            let admitted: Vec<String> = table.iter().map(|(k, _)| format!("{k:?}")).collect();
            at(self.doc, self.map[name], &format!("{}: element {name} {v:?} has not been observed from source XML and is not imported (admitted: {})", self.what, admitted.join(", ")))
        })
    }
    /// A non-negative decimal number as the standard behaviour writes progress values (digits, optionally a fraction).
    fn nonnegative(&mut self, name: &'static str) -> Result<Option<String>> {
        let Some(v) = self.opt(name)? else { return Ok(None) };
        let (w, f) = v.split_once('.').unwrap_or((&v, ""));
        if w.is_empty() || !w.bytes().all(|b| b.is_ascii_digit()) || !f.bytes().all(|b| b.is_ascii_digit()) || (v.contains('.') && f.is_empty()) {
            return Err(at(self.doc, self.map[name], &format!("{}: element {name} {v:?} is not a non-negative number", self.what)));
        }
        Ok(Some(v))
    }
    /// A constraint's type and date as the XER's two cells. A date needs a type; every type but
    /// As Late As Possible needs a date.
    fn constraint(&mut self, type_name: &'static str, date_name: &'static str) -> Result<(String, String)> {
        let kind = self.pick_opt(type_name, CONSTRAINTS)?;
        let date = self.opt_date(date_name)?;
        match kind {
            None if date.is_empty() => Ok((String::new(), String::new())),
            None => Err(at(self.doc, self.map[date_name], &format!("{}: element {date_name} has a date but {type_name} names no constraint", self.what))),
            Some(k) if k == "CS_ALAP" => Ok((k, String::new())),
            Some(_) if date.is_empty() => Err(at(self.doc, self.map[type_name], &format!("{}: element {type_name} needs a date in {date_name}", self.what))),
            Some(k) => Ok((k, date)),
        }
    }
    fn flag(&mut self, name: &'static str) -> Result<String> {
        self.pick(name, &[("0", "N"), ("1", "Y")])
    }
    fn hours(&mut self, name: &'static str) -> Result<String> {
        let v = self.req(name)?;
        crate::precision::exact_minutes(&v, &format!("{} {name}", self.what)).map_err(|e| {
            let e = e.replace("; nothing was imported.", ".");
            let e = if e.contains(name) { e } else { format!("{} {name} {v:?}: {e}", self.what) };
            at(self.doc, self.map[name], &e)
        })?;
        Ok(v)
    }
    fn date(&mut self, name: &'static str) -> Result<String> {
        let v = self.req(name)?;
        date_cell(&v).map_err(|e| at(self.doc, self.map[name], &format!("{}: element {name} {e}", self.what)))
    }
    fn opt_date(&mut self, name: &'static str) -> Result<String> {
        match self.opt(name)? {
            None => Ok(String::new()),
            Some(v) => date_cell(&v).map_err(|e| at(self.doc, self.map[name], &format!("{}: element {name} {e}", self.what))),
        }
    }
    /// Names of present elements this scope did not read, the profile's and (each occurrence) the ones outside it.
    fn retained(&self) -> Vec<&'a str> {
        self.map.keys().copied().filter(|k| !self.used.contains(k)).chain(self.unlisted.iter().copied()).collect()
    }
}

/// An XER cell cannot hold a tab or a line break.
fn cell<'t>(text: &'t str, what: &str) -> Result<&'t str> {
    if text.contains(['\t', '\r', '\n', '\0']) {
        return Err(format!("{what} holds a tab or line break, which SAM cannot keep in a project. The XML was not imported."));
    }
    Ok(text)
}
/// "YYYY-MM-DDTHH:MM:00" as the standard behaviour writes XML dates, read to the minute like an XER date.
fn date_cell(text: &str) -> std::result::Result<String, String> {
    let bad = || format!("{text:?} is not a date in the XML form (YYYY-MM-DDTHH:MM:00); SAM does not read it");
    if text.len() != 19 || text.as_bytes()[10] != b'T' || !text.ends_with(":00") {
        return Err(bad());
    }
    let parsed = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S").map_err(|_| bad())?;
    if parsed.format("%Y-%m-%dT%H:%M:%S").to_string() != text {
        return Err(bad());
    }
    Ok(format!("{} {}", &text[..10], &text[11..16]))
}
fn zero(text: &str) -> bool {
    let (w, f) = text.split_once('.').unwrap_or((text, ""));
    !w.is_empty() && w.bytes().all(|b| b == b'0') && f.bytes().all(|b| b == b'0')
}
/// "HH:MM:00" start, or an "HH:59:00" finish, as a CalendarData time.
fn clock(text: &str, finish: bool) -> std::result::Result<String, String> {
    let b = text.as_bytes();
    let ok = text.len() == 8 && b[2] == b':' && b[5] == b':' && &text[6..] == "00"
        && text[..2].bytes().all(|c| c.is_ascii_digit()) && text[3..5].bytes().all(|c| c.is_ascii_digit());
    let (h, m) = (text.get(..2).and_then(|v| v.parse::<u32>().ok()), text.get(3..5).and_then(|v| v.parse::<u32>().ok()));
    match (ok, h, m) {
        (true, Some(h), Some(m)) if h < 24 && m < 60 => {
            if !finish {
                return Ok(format!("{h:02}:{m:02}"));
            }
            // The finish is the last working minute of a half-hour grid, so the shift ends one minute after it: 17:59:00 is
            // 18:00 and 17:29:00 is 17:30 (SAM's own export writes both). Any other minute (17:00:00 would mean 17:01) is refused.
            if m % 30 != 29 {
                return Err(format!("shift finish {text:?} is not the last minute of a half hour (HH:29:00 or HH:59:00)"));
            }
            // A finish of 23:59:00 is the end of the day: an XER CalendarData writes midnight as 00:00 (a literal 24:00 is not read).
            let end = (h * 60 + m + 1) % 1440;
            Ok(format!("{:02}:{:02}", end / 60, end % 60))
        }
        _ => Err(format!("time {text:?} is not HH:MM:00")),
    }
}

/// One Calendar: a project calendar inside the Project, or a global or resource calendar at the top of the file
/// (`root`). B30 follow-up (g): Type Global, Project and Resource, IsPersonal and BaseCalendarObjectId are the standard behaviour
/// 22.12 XML schema's (refapibo.xsd CalendarType) and fill the XER cells the XER import reads (clndr_type CA_Base,
/// CA_Project or CA_Rsrc, rsrc_private, base_clndr_id), so one set of calendar rules applies to both formats.
fn calendar_row(doc: &CompatXmlDocument, i: usize, pid: &str, root: bool, notes: &mut Vec<String>, used: &mut Vec<String>, kept: &mut BTreeMap<String, usize>) -> Result<(Vec<String>, String)> {
    let path = if root { "Calendar" } else { "Project/Calendar" };
    let mut s = Scope::new(doc, i, "Calendar", CALENDAR, &[])?;
    let id = s.number("ObjectId")?;
    s.what = format!("Calendar {id}");
    let name = s.req("Name")?;
    let base = if s.opt("BaseCalendarObjectId")?.is_some() { s.number("BaseCalendarObjectId")? } else { String::new() };
    if base == id {
        return Err(at(doc, i, &format!("Calendar {id}: it is based on itself")));
    }
    // A calendar whose XER names no type is written by SAM's own export as a nil element; it reads back with the same blank type.
    let kind = s.pick_opt("Type", &[("Global", "CA_Base"), ("Project", "CA_Project"), ("Resource", "CA_Rsrc")])?.unwrap_or_default();
    // SAM's own export writes a nil element for each setting a calendar's XER row leaves blank; it reads back blank.
    let personal = s.pick_opt("IsPersonal", &[("0", "N"), ("1", "Y")])?.unwrap_or_default();
    if personal == "Y" && kind != "CA_Rsrc" {
        return Err(at(doc, i, &format!("Calendar {id}: only a Resource calendar can be personal")));
    }
    let default_flag = s.pick_opt("IsDefault", &[("0", "N"), ("1", "Y")])?.unwrap_or_default();
    let owner = if kind == "CA_Project" {
        if s.number("ProjectObjectId")? != pid {
            return Err(at(doc, i, &format!("Calendar {id}: it belongs to another project")));
        }
        pid.to_owned()
    } else {
        s.nil("ProjectObjectId", "a global or resource calendar belongs to no project")?;
        String::new()
    };
    if root == (kind == "CA_Project") {
        let place = if root { "at the top of the file" } else { "inside the Project" };
        return Err(at(doc, i, &format!("Calendar {id}: a {} calendar {place} is outside the XML layout", if root { "Project" } else { "global or resource" })));
    }
    let mut hours_or_blank = |name: &'static str| -> Result<String> { if s.opt(name)?.is_some() { s.hours(name) } else { Ok(String::new()) } };
    let (day, week, month, year) = (hours_or_blank("HoursPerDay")?, hours_or_blank("HoursPerWeek")?, hours_or_blank("HoursPerMonth")?, hours_or_blank("HoursPerYear")?);
    let week_node = s.node("StandardWorkWeek").ok_or_else(|| at(doc, i, &format!("Calendar {id}: StandardWorkWeek is missing")))?;
    let mut by_day: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for &d in doc.kids(week_node) {
        if doc.compat_name(d) != Some("StandardWorkHours") {
            return Err(at(doc, d, &format!("Calendar {id}: element {} inside StandardWorkWeek is outside the supported profile", doc.local_name(d))));
        }
        let mut name_of_day = None;
        let mut shifts = vec![];
        for &c in doc.kids(d) {
            match doc.compat_name(c) {
                Some("DayOfWeek") if doc.plain_leaf(c) => name_of_day = DAYS.iter().find(|x| **x == doc.text_of(c)).copied(),
                Some("WorkTime") if doc.is_nil(c) => {}
                Some("WorkTime") => {
                    let (mut start, mut finish) = (None, None);
                    for &t in doc.kids(c) {
                        match (doc.compat_name(t), doc.plain_leaf(t)) {
                            (Some("Start"), true) if start.is_none() => start = Some(clock(doc.text_of(t), false).map_err(|e| at(doc, t, &format!("Calendar {id}: {e}")))?),
                            (Some("Finish"), true) if finish.is_none() => finish = Some(clock(doc.text_of(t), true).map_err(|e| at(doc, t, &format!("Calendar {id}: {e}")))?),
                            _ => return Err(at(doc, t, &format!("Calendar {id}: element {} inside WorkTime is outside the supported profile", doc.local_name(t)))),
                        }
                    }
                    let (Some(start), Some(finish)) = (start, finish) else { return Err(at(doc, c, &format!("Calendar {id}: a WorkTime needs a Start and a Finish"))) };
                    shifts.push((start, finish));
                }
                _ => return Err(at(doc, c, &format!("Calendar {id}: element {} inside StandardWorkHours is outside the supported profile (dated exceptions are not imported)", doc.local_name(c)))),
            }
        }
        let day_name = name_of_day.ok_or_else(|| at(doc, d, &format!("Calendar {id}: StandardWorkHours needs a DayOfWeek among Sunday to Saturday")))?;
        if by_day.insert(day_name, shifts).is_some() {
            return Err(at(doc, d, &format!("Calendar {id}: {day_name} appears twice")));
        }
    }
    if by_day.len() != 7 {
        return Err(at(doc, week_node, &format!("Calendar {id}: StandardWorkWeek must list all seven days")));
    }
    let mut data = String::from("(0||CalendarData()((0||DaysOfWeek()(");
    for (n, day_name) in DAYS.iter().enumerate() {
        let shifts = &by_day[day_name];
        if shifts.is_empty() {
            data.push_str(&format!("(0||{}()())", n + 1));
        } else {
            data.push_str(&format!("(0||{}()(", n + 1));
            for (k, (s, f)) in shifts.iter().enumerate() {
                data.push_str(&format!("(0||{k}(s|{s}|f|{f})())"));
            }
            data.push_str("))");
        }
    }
    // Calendar exceptions (XML-2, B30): HolidayOrExceptions/HolidayOrException, each a Date and its WorkTime
    // periods (none: a nonworking day), become the XER calendar's dated exceptions. Element names are the standard 22.12
    // XML mapping (reference cases confirms them).
    data.push_str("))(0||Exceptions()(");
    if let Some(list) = s.node("HolidayOrExceptions") {
        let mut seen = BTreeSet::new();
        for (k, &e) in doc.kids(list).iter().enumerate() {
            if doc.compat_name(e) != Some("HolidayOrException") {
                return Err(at(doc, e, &format!("Calendar {id}: element {} inside HolidayOrExceptions is outside the supported profile", doc.local_name(e))));
            }
            let (mut day, mut shifts) = (None, vec![]);
            for &c in doc.kids(e) {
                match doc.compat_name(c) {
                    Some("Date") if doc.plain_leaf(c) && day.is_none() => {
                        let text = doc.text_of(c);
                        let date = chrono::NaiveDate::parse_from_str(text.get(..10).unwrap_or(""), "%Y-%m-%d")
.ok()
.filter(|_| text.len() == 10 || text.get(10..) == Some("T00:00:00"))
.ok_or_else(|| at(doc, c, &format!("Calendar {id}: exception date {text:?} is not YYYY-MM-DDT00:00:00")))?;
                        day = Some(date);
                    }
                    Some("WorkTime") if doc.is_nil(c) => {}
                    Some("WorkTime") => {
                        let (mut start, mut finish) = (None, None);
                        for &t in doc.kids(c) {
                            match (doc.compat_name(t), doc.plain_leaf(t)) {
                                (Some("Start"), true) if start.is_none() => start = Some(clock(doc.text_of(t), false).map_err(|e| at(doc, t, &format!("Calendar {id}: {e}")))?),
                                (Some("Finish"), true) if finish.is_none() => finish = Some(clock(doc.text_of(t), true).map_err(|e| at(doc, t, &format!("Calendar {id}: {e}")))?),
                                _ => return Err(at(doc, t, &format!("Calendar {id}: element {} inside an exception's WorkTime is outside the supported profile", doc.local_name(t)))),
                            }
                        }
                        let (Some(start), Some(finish)) = (start, finish) else { return Err(at(doc, c, &format!("Calendar {id}: an exception's WorkTime needs a Start and a Finish"))) };
                        shifts.push((start, finish));
                    }
                    _ => return Err(at(doc, c, &format!("Calendar {id}: element {} inside HolidayOrException is outside the supported profile", doc.local_name(c)))),
                }
            }
            let day = day.ok_or_else(|| at(doc, e, &format!("Calendar {id}: a HolidayOrException needs a Date")))?;
            if !seen.insert(day) {
                return Err(at(doc, e, &format!("Calendar {id}: the exception on {day} appears twice")));
            }
            let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).ok_or("Calendar epoch")?;
            let serial = day.signed_duration_since(base).num_days();
            data.push_str(&format!("(0||{k}(d|{serial})("));
            for (j, (s0, f0)) in shifts.iter().enumerate() {
                data.push_str(&format!("(0||{j}(s|{s0}|f|{f0})())"));
            }
            data.push_str("))");
        }
    }
    data.push_str("))))");
    for r in s.retained() {
        *kept.entry(format!("{path}/{r}")).or_default() += 1;
    }
    used.extend(s.used.iter().map(|u| format!("{path}/{u}")));
    if default_flag == "Y" {
        notes.push(format!("Calendar {id} is marked default in the XML; SAM uses the project's default activity calendar"));
    }
    Ok((vec![id.clone(), default_flag, name, owner, base, kind, day, week, month, year, personal, data], id))
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
pub(crate) fn unbase64(text: &str) -> Result<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let b = text.as_bytes();
    if b.len() % 4 != 0 {
        return Err("The retained XML is damaged (length)".into());
    }
    let mut out = Vec::with_capacity(b.len() / 4 * 3);
    for (n, q) in b.chunks(4).enumerate() {
        let pad = q.iter().rev().take_while(|c| **c == b'=').count();
        if pad > 2 || (pad > 0 && (n + 1) * 4 != b.len()) {
            return Err("The retained XML is damaged (padding)".into());
        }
        let mut v = 0u32;
        for c in &q[..4 - pad] {
            v = (v << 6) | value(*c).ok_or("The retained XML is damaged (character)")?;
        }
        v <<= 6 * pad as u32;
        out.extend_from_slice(&v.to_be_bytes()[1..4 - pad]);
    }
    Ok(out)
}

struct Built {
    xer: String,
    report: XmlImportReport,
    /// under its WBSObjectId), only where they differ from the standard new-element values. They go into the document after the
    /// projection (`finish_select`), so the XER-shaped source of a file stays as earlier SAM builds made it.
    wbs_details: Vec<(String, sam_domain::wbs_details::WbsDetails)>,
    /// element's ObjectId (the record's wbs_id holds it until `finish_select` gives the SAM WBS ID); the standard new-element
    /// values give none.
    wbs_techniques: Vec<(String, sam_domain::finance::Record)>,
    /// notes. They go into the top-down weights after the projection, as above. XML carries no WBS weight (the 15.2 release
    /// and 25.12 exports: EstimatedWeight on every Activity, on no WBS element).
    activity_weights: Vec<(String, String, String)>,
}

/// EarnedValueETCUserValue as SAM's WBS technique record (`sam_domain::finance::record_from_compat`; the element texts are
/// the XML writer's, compat_xml.rs EV_COMPUTE / EV_ETC). A value SAM cannot read stays in the original file and is named
/// in the notes; it never refuses the import.
fn read_wbs_technique(s: &mut Scope<'_>, object: &str, notes: &mut Vec<String>) -> Result<Option<sam_domain::finance::Record>> {
    let code = |map: &[(&str, &str)], text: Option<String>| -> String {
        let text = text.unwrap_or_default();
        map.iter().find(|(_, label)| *label == text.trim()).map_or(text.clone(), |(code, _)| (*code).to_owned())
    };
    let compute = code(crate::compat_xml::EV_COMPUTE, s.opt("EarnedValueComputeType")?);
    let user_percent = s.opt("EarnedValueUserPercent")?.unwrap_or_default();
    let etc = code(crate::compat_xml::EV_ETC, s.opt("EarnedValueETCComputeType")?);
    let etc_value = s.opt("EarnedValueETCUserValue")?.unwrap_or_default();
    let what = s.what.clone();
    let mut note = |reason: String| notes.push(format!("{what}: its earned value setting {reason}; it stays in the original file only."));
    Ok(sam_domain::finance::record_from_compat(object, &compute, &user_percent, &etc, &etc_value, &mut note))
}

/// AnticipatedStartDate / AnticipatedFinishDate. A value SAM cannot read stays in the original file and is named in the
/// notes; it never refuses the import.
fn read_wbs_details(s: &mut Scope<'_>, with_status: bool, notes: &mut Vec<String>) -> Result<sam_domain::wbs_details::WbsDetails> {
    use sam_domain::wbs_details::{WbsDetails, WbsStatus};
    let mut details = WbsDetails::default();
    if with_status && let Some(text) = s.opt("Status")? {
        match WbsStatus::from_label(&text) {
            Some(status) => details.status = status,
            None => notes.push(format!("{}: Status {text:?} is not one of the valid WBS statuses; it stays in the original file only.", s.what)),
        }
    }
    for (name, slot) in [("AnticipatedStartDate", &mut details.anticipated_start), ("AnticipatedFinishDate", &mut details.anticipated_finish)] {
        if let Some(text) = s.opt(name)? {
            match date_cell(&text) {
                Ok(date) => *slot = Some(date),
                Err(e) => notes.push(format!("{}: element {name} {e}; it stays in the original file only.", s.what)),
            }
        }
    }
    Ok(details)
}
fn tab(rows: &mut String, name: &str, fields: &[&str], data: &[Vec<String>]) {
    rows.push_str(&format!("%T\t{name}\r\n%F\t{}\r\n", fields.join("\t")));
    for r in data {
        rows.push_str(&format!("%R\t{}\r\n", r.join("\t")));
    }
}

/// `select`: the ObjectId of a BaselineProject to read in place of the Project (B30 follow-up (k)). The baseline
/// takes the Project's ScheduleOptions, which a BaselineProject does not carry.
/// `external` (X9): the file is one Project's part of a multi-project packet (`packet::split`), so a Relationship to
/// another project is kept in the XML for the packet's interproject links instead of being refused.
fn build_select(bytes: Vec<u8>, embed: bool, select: Option<&str>, external: bool) -> Result<Built> {
    let source_sha = sha256(&bytes);
    let source_bytes = bytes.len();
    let doc = CompatXmlDocument::parse(bytes.clone())?;
    let root = 0usize;
    let mut project = None;
    let (mut resource_nodes, mut rate_nodes, mut unit_nodes, mut currency_nodes) = (vec![], vec![], vec![], vec![]);
    let mut calendar_nodes = vec![];
    // UI-02: WBS category values.
    let mut category_nodes = vec![];
    let mut role_nodes = roles::Nodes::new();
    // B30 follow-up (i): project and resource codes.
    let mut project_codes = structure_codes::Codes::new(&structure_codes::PROJECT);
    let mut resource_codes = structure_codes::Codes::new(&structure_codes::RESOURCE);
    let mut kept: BTreeMap<String, usize> = BTreeMap::new();
    let mut main_project = None;
    let (mut code_type_nodes, mut code_nodes, mut field_type_nodes) = (vec![], vec![], vec![]);
    // xchgacct: cost accounts, resource curves and notebook topics.
    let (mut account_nodes, mut curve_nodes, mut topic_nodes) = (vec![], vec![], vec![]);
    let mut category_type_nodes = vec![];
    let (mut doc_category_nodes, mut doc_status_nodes) = (vec![], vec![]);
    let (mut threshold_parameter_nodes, mut overhead_nodes) = (vec![], vec![]);
    let mut obs_nodes = vec![];
    for &k in doc.kids(root) {
        match doc.compat_name(k) {
            // X9: The standard reference to another project that a relationship reaches, kept in the bytes, not imported.
            Some("Project") if packet::is_stub(&doc, k) => {
                *kept.entry("Project (reference to another project)".to_owned()).or_default() += 1;
            }
            Some("Project") if select.is_some() => main_project = Some(k),
            Some("Project") => {
                if project.replace(k).is_some() {
                    return Err(at(&doc, k, "The file holds more than one Project; multi-project XML is not imported"));
                }
            }
            // B30 follow-up (k): baselines stay in the original bytes on import; the reviewed baseline import reads them.
            Some("BaselineProject") if select.is_some_and(|id| codes::object_id(&doc, k) == id) => {
                if project.replace(k).is_some() {
                    return Err(at(&doc, k, "The baseline ObjectId appears twice"));
                }
            }
            Some("BaselineProject") => *kept.entry("BaselineProject".to_owned()).or_default() += 1,
            Some(n) if ROOT_RETAINED.contains(&n) => {
                *kept.entry(n.to_owned()).or_default() += 1;
                if n == "Currency" {
                    currency_nodes.push(k);
                }
            }
            Some("Resource") => resource_nodes.push(k),
            Some("ResourceRate") => rate_nodes.push(k),
            Some("UnitOfMeasure") => unit_nodes.push(k),
            // B30 follow-up (g): global and resource calendars.
            Some("Calendar") => calendar_nodes.push(k),
            // B30 follow-up (h): roles, their rates and limits, and resource-role links.
            Some("Role") => role_nodes.roles.push(k),
            Some("RoleRate") => role_nodes.rates.push(k),
            Some("RoleLimit") => role_nodes.limits.push(k),
            Some("ResourceRole") => role_nodes.links.push(k),
            Some(n) if project_codes.take(n, k) || resource_codes.take(n, k) => {}
            // B30 follow-up (e): global and EPS activity code types and values, and user field definitions.
            Some("ActivityCodeType") => code_type_nodes.push(k),
            Some("ActivityCode") => code_nodes.push(k),
            Some("UDFType") => field_type_nodes.push(k),
            Some("WBSCategory") => category_nodes.push(k),
            Some("CostAccount") => account_nodes.push(k),
            // schemacov4: the root OBS elements are the OBS table, as an XER holds them.
            Some("OBS") => obs_nodes.push(k),
            Some("ResourceCurve") => curve_nodes.push(k),
            Some("NotebookTopic") => topic_nodes.push(k),
            // schemacov5: expense categories are the COSTTYPE table.
            Some("ExpenseCategory") => category_type_nodes.push(k),
            Some("DocumentCategory") => doc_category_nodes.push(k),
            Some("ThresholdParameter") => threshold_parameter_nodes.push(k),
            Some("OverheadCode") => overhead_nodes.push(k),
            Some("DocumentStatusCode") => doc_status_nodes.push(k),
            // EPS, Location, FundingSource, Shift,... when the project has them) stays in the original bytes and is named
            // in the notes, never refused; one no release's schema names that holds a value blocks Schedule.
            Some(n) => {
                *kept.entry(n.to_owned()).or_default() += 1;
                doc.note_unlisted(n.to_owned(), compat_schema::ROOT.contains(&n), doc.holds_value(k));
            }
            None => return Err(at(&doc, k, &format!("Element {} at the top of the file is not in the source namespace", doc.local_name(k)))),
        }
    }
    let project = project.ok_or_else(|| at(&doc, root, "The file holds no Project"))?;
    let mut notes = vec![
        "The original XML bytes stay attached to the SAM project, including every element SAM does not read.".to_owned(),
        "Imported dates and float are kept in the original file only. Schedule explicitly to calculate independently.".to_owned(),
        "The XML does not carry the XER's \"set planned dates to forecast\" scheduling choice; SAM reads it as off.".to_owned(),
    ];
    let mut used: Vec<String> = vec![];
    let mut p = Scope::new(&doc, project, "Project", if select.is_some() { BASELINE_PROJECT } else { PROJECT }, PROJECT_PARTS)?;
    let pid = p.number("ObjectId")?;
    if select.is_none() && p.node("CurrentBaselineProjectObjectId").is_some() {
        project_baseline_reference(&doc, project, &pid)?;
    }
    let short = p.req("Id")?;
    let pname = p.req("Name")?;
    let wbs_root = p.number("WBSObjectId")?;
    let mut wbs_details = vec![];
    let mut wbs_techniques = vec![];
    let mut activity_weights: Vec<(String, String, String)> = vec![];
    if let Some(record) = read_wbs_technique(&mut p, &wbs_root, &mut notes)? {
        wbs_techniques.push((wbs_root.clone(), record));
    }
    let root_details = read_wbs_details(&mut p, false, &mut notes)?;
    if !root_details.is_default() {
        wbs_details.push((wbs_root.clone(), root_details));
    }
    // A project outside every EPS node is written by SAM's own export as a nil ParentEPSObjectId (the root WBS holds no parent);
    // an explicit nil or empty element reads back as the same blank. An absent element stays refused.
    let eps = match p.opt("ParentEPSObjectId")? {
        None if p.map.contains_key("ParentEPSObjectId") => String::new(),
        _ => p.number("ParentEPSObjectId")?,
    };
    // SAM's own export writes a nil ActivityDefaultCalendarObjectId for a project that names no default calendar; it reads back as none.
    let calendar_id = if p.opt("ActivityDefaultCalendarObjectId")?.is_some() { p.number("ActivityDefaultCalendarObjectId")? } else { String::new() };
    // Longest Path), read as the XER's critical_path_type (compat_xml.rs writes CT_DrivPath as Longest Path).
    // A project whose XER names none is written by SAM's own export as a nil element; it reads back as blank.
    let critical_type = p.pick_opt("CriticalActivityPathType", CRITICAL_PATH_TYPES)?.unwrap_or_default();
    // A project whose XER holds no float limit is written as a nil element; it reads back as blank.
    let critical_hours = p.opt("CriticalActivityFloatLimit")?.unwrap_or_default();
    // SAM's own export writes a nil ActivityIdPrefix, ActivityIdSuffix or ActivityIdIncrement for a project whose numbering leaves
    // it blank; each reads back as blank.
    let prefix = p.opt("ActivityIdPrefix")?.unwrap_or_default();
    let base = if p.opt("ActivityIdSuffix")?.is_some() { p.number("ActivityIdSuffix")? } else { String::new() };
    let step = if p.opt("ActivityIdIncrement")?.is_some() { p.number("ActivityIdIncrement")? } else { String::new() };
    let (plan_start, data_date) = (p.date("PlannedStartDate")?, p.date("DataDate")?);
    let must_finish = p.opt_date("MustFinishByDate")?;
    // schemacov4: DefaultPriceTimeUnits is PROJECT.def_qty_type (Hour in every 25.12 release export pair held). A value outside the
    // five units SAM's XER carries ("Days Hours", "Hours Minutes") stays in the original bytes with a note.
    let quantity_type = match p.opt("DefaultPriceTimeUnits")?.as_deref() {
        None | Some("") => String::new(),
        Some(v) => match [("Hour", "QT_Hour"), ("Day", "QT_Day"), ("Week", "QT_Week"), ("Month", "QT_Month"), ("Year", "QT_Year")].iter().find(|(k, _)| *k == v) {
            Some((_, code)) => (*code).to_owned(),
            None => {
                notes.push(format!("Project: DefaultPriceTimeUnits {v:?} has no XER def_qty_type; it stays in the original file only."));
                String::new()
            }
        },
    };
    // The project record the XER reads from the same PROJECT row (options, forecast start, add actual to remaining):
    // XML names each as an element (the reverse of compat_xml.rs's PROJECT part), so a file imported from XML holds the same record.
    let mut record_cells: Vec<String> = Vec::new();
    for element in PROJECT_RECORD_FLAGS {
        if element.is_empty() {
            record_cells.push(String::new()); // def_rollup_dates_flag: XML carries no element for it
            continue;
        }
        record_cells.push(match p.opt(element)?.as_deref() {
            Some("1" | "true") => "Y".to_owned(),
            Some("0" | "false") => "N".to_owned(),
            _ => String::new(),
        });
    }
    for element in ["SummarizeToWBSLevel", "WBSCodeSeparator", "ActivityDefaultPricePerUnit"] {
        record_cells.push(p.opt(element)?.unwrap_or_default());
    }
    record_cells.push(p.opt_date("ProjectForecastStartDate")?);
    for r in p.retained() {
        *kept.entry(format!("Project/{r}")).or_default() += 1;
    }
    used.extend(p.used.iter().map(|u| format!("Project/{u}")));
    let mut project_row = vec![pid.clone(), short.clone(), "Y".into(), calendar_id, critical_type, critical_hours, plan_start, data_date, must_finish, prefix, base, step, quantity_type];
    project_row.extend(record_cells);

    // xchgacct: cost accounts and curves first, so assignments can name them.
    let account_rows = accounts::cost_accounts(&doc, &account_nodes, &mut kept, &mut used, &mut notes)?;
    let obs_rows = accounts::obs(&doc, &obs_nodes, &mut kept, &mut used, &mut notes)?;
    let curve_rows = accounts::curves(&doc, &curve_nodes, &mut kept, &mut used, &mut notes)?;
    let topic_rows = accounts::topics(&doc, &topic_nodes, &mut kept, &mut used, &mut notes)?;
    let cost_type_rows = activity_parts::categories(&doc, &category_type_nodes, &mut kept, &mut used, &mut notes)?;
    let doc_category_rows = activity_parts::named(&doc, "DocumentCategory", &doc_category_nodes, &mut kept, &mut used, &mut notes)?;
    let threshold_parameter_rows = activity_parts::threshold_parameters(&doc, &threshold_parameter_nodes, &mut kept, &mut used, &mut notes)?;
    let overhead_rows = activity_parts::overhead_codes(&doc, &overhead_nodes, &mut kept, &mut used, &mut notes)?;
    let doc_status_rows = activity_parts::named(&doc, "DocumentStatusCode", &doc_status_nodes, &mut kept, &mut used, &mut notes)?;
    let links = resources::Links {
        accounts: account_rows.iter().map(|r| r[0].clone()).collect(),
        curves: curve_rows.iter().map(|r| r[0].clone()).collect(),
    };
    let mut res = resources::read(&doc, project, &pid, &resource_nodes, &rate_nodes, &unit_nodes, &currency_nodes, &links, &mut notes, &mut kept, &mut used)?;
    let role_tables = roles::read(&doc, &role_nodes, &currency_nodes, &res.resources, &project_row[6], &mut kept, &mut used)?;
    let role_ids: BTreeSet<&str> = role_tables.roles.iter().map(|r| r[0].as_str()).collect();
    for r in &res.resources {
        if !r[3].is_empty() && !role_ids.contains(r[3].as_str()) {
            return Err(at(&doc, project, &format!("Resource {}: PrimaryRoleObjectId {} names no Role in the file", r[7], r[3])));
        }
    }
    for a in &mut res.assignments {
        if !a[4].is_empty() && !role_ids.contains(a[4].as_str()) {
            return Err(at(&doc, project, &format!("ResourceAssignment {}: RoleObjectId {} names no Role in the file", a[0], a[4])));
        }
        if a[18].is_empty() && a[30] == "ST_Role" {
            a[18] = role_tables.price.get(&a[4]).cloned().unwrap_or_else(|| "0".into());
        }
    }
    drop(role_ids);
    // B30 follow-up (e): activity codes and user fields (xml_import/codes.rs), from the 22.12 release XML schema.
    let mut codes = codes::Tables::default();
    for &n in &field_type_nodes {
        codes.field_type(&doc, n, &mut kept, &mut used)?;
    }
    for &n in &code_type_nodes {
        codes.code_type(&doc, n, &pid, "ActivityCodeType", &mut kept, &mut used)?;
    }
    for &n in &code_nodes {
        codes.code_value(&doc, n, "ActivityCode", &mut kept, &mut used)?;
    }
    for &n in &resource_nodes {
        let id = codes::object_id(&doc, n);
        for &k in doc.kids(n) {
            if doc.compat_name(k) == Some("UDF") {
                codes.field(k, "RSRC", &id, &format!("Resource {id}"), "Resource/UDF");
            } else if doc.compat_name(k) == Some("Code") {
                resource_codes.children.push((k, id.clone()));
            }
        }
    }
    let mut calendars = vec![];
    for &n in &calendar_nodes {
        let (row, _) = calendar_row(&doc, n, &pid, true, &mut notes, &mut used, &mut kept)?;
        calendars.push(row);
    }
    // The seventh cell is PROJWBS.phase_id (UI-02); the project node has none.
    let mut wbs_rows = vec![vec![wbs_root.clone(), pid.clone(), short.clone(), pname.clone(), "Y".into(), eps, String::new()]];
    // UI-02: the WBSCategory elements as PHASE rows (phase_id, seq_num, phase_name). A WBS element's
    // WBSCategoryObjectId must name one of them; the project reads the value through PROJWBS.phase_id, as from an XER.
    let mut phase_rows: Vec<Vec<String>> = vec![];
    for &k in &category_nodes {
        let mut s = Scope::new(&doc, k, "WBSCategory", WBS_CATEGORY, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("WBSCategory {id}");
        let name = s.req("Name")?;
        let seq = if s.opt("SequenceNumber")?.is_some() { s.number("SequenceNumber")? } else { String::new() };
        if phase_rows.iter().any(|r| r[0] == id) {
            return Err(at(&doc, k, &format!("WBSCategory {id}: the ObjectId appears twice")));
        }
        phase_rows.push(vec![id, seq, name]);
        for r in s.retained() {
            *kept.entry(format!("WBSCategory/{r}")).or_default() += 1;
        }
        used.extend(s.used.iter().map(|u| format!("WBSCategory/{u}")));
    }
    let mut tasks = vec![];
    // activity elements kept unread because they hold cost, units or progress SAM does not read (element, activities).
    let mut suspends: Vec<String> = vec![];
    let mut unrolled: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut preds = vec![];
    let mut options = None;
    let mut note_nodes = vec![];
    // schemacov5: the Project's steps, expenses and activity notes (TASKPROC, PROJCOST, TASKMEMO).
    let (mut step_nodes, mut expense_nodes, mut memo_nodes) = (vec![], vec![], vec![]);
    let (mut document_nodes, mut link_nodes, mut milestone_nodes) = (vec![], vec![], vec![]);
    let (mut issue_nodes, mut risk_nodes, mut risk_link_nodes) = (vec![], vec![], vec![]);
    let mut threshold_nodes = vec![];
    // A baseline reads the Project's ScheduleOptions (owned by the Project's ObjectId).
    let options_owner = main_project.map_or_else(|| pid.clone(), |m| codes::object_id(&doc, m));
    let parts: Vec<usize> = doc
.kids(project)
.iter()
.copied()
.chain(main_project.into_iter().flat_map(|m| doc.kids(m).iter().copied().filter(|&k| doc.compat_name(k) == Some("ScheduleOptions"))))
.collect();
    for &part in &parts {
        match doc.compat_name(part) {
            Some("ActivityCodeType") => codes.code_type(&doc, part, &pid, "Project/ActivityCodeType", &mut kept, &mut used)?,
            Some("ActivityCode") => codes.code_value(&doc, part, "Project/ActivityCode", &mut kept, &mut used)?,
            Some("UDF") => codes.field(part, "PROJECT", &pid, "Project", "Project/UDF"),
            Some("Code") => project_codes.children.push((part, pid.clone())),
            Some("ActivityStep") => step_nodes.push(part),
            Some("ActivityNote") => memo_nodes.push(part),
            Some("Document") => document_nodes.push(part),
            Some("ProjectDocument") => link_nodes.push(part),
            Some("ProjectIssue") => issue_nodes.push(part),
            Some("Risk") => risk_nodes.push(part),
            Some("ActivityRisk") => risk_link_nodes.push(part),
            Some("WBSMilestone") => milestone_nodes.push(part),
            Some("ProjectThreshold") => threshold_nodes.push(part),
            Some("ProjectNote") => note_nodes.push(part),
            Some("ActivityExpense") => {
                // xchgacct: an expense's cost account must be one of the file's (a note otherwise, never a refusal).
                let account = doc.kids(part).iter().copied().find(|&k| doc.compat_name(k) == Some("CostAccountObjectId") && !doc.is_nil(k))
.map(|k| doc.text_of(k).trim().to_owned()).filter(|v| !v.is_empty());
                if let Some(account) = account.filter(|a| !links.accounts.contains(a)) {
                    notes.push(format!("ActivityExpense {}: CostAccountObjectId {account} names no CostAccount in the file; the expense is imported without it.", codes::object_id(&doc, part)));
                }
                expense_nodes.push(part);
            }
            Some(n) if PROJECT_KEPT_PARTS.contains(&n) => *kept.entry(format!("Project/{n}")).or_default() += 1,
            Some("ResourceAssignment") => {
                let id = codes::object_id(&doc, part);
                for &k in doc.kids(part) {
                    if doc.compat_name(k) == Some("UDF") {
                        codes.field(k, "TASKRSRC", &id, &format!("ResourceAssignment {id}"), "Project/ResourceAssignment/UDF");
                    }
                }
            }
            Some("Calendar") => {
                let (row, _) = calendar_row(&doc, part, &pid, false, &mut notes, &mut used, &mut kept)?;
                calendars.push(row);
            }
            Some("WBS") => {
                let mut s = Scope::new(&doc, part, "WBS", WBS, &["UDF"])?;
                let id = s.number("ObjectId")?;
                s.what = format!("WBS {id}");
                if s.number("ProjectObjectId")? != pid {
                    return Err(at(&doc, part, &format!("WBS {id}: it belongs to another project")));
                }
                let parent = if s.opt("ParentObjectId")?.is_some() { s.number("ParentObjectId")? } else { wbs_root.clone() };
                let category = if s.opt("WBSCategoryObjectId")?.is_some() { s.number("WBSCategoryObjectId")? } else { String::new() };
                if !category.is_empty() && !phase_rows.iter().any(|r| r[0] == category) {
                    return Err(at(&doc, part, &format!("WBS {id}: WBSCategoryObjectId {category} names no WBSCategory in the file")));
                }
                for &k in doc.kids(part) {
                    if doc.compat_name(k) == Some("UDF") {
                        codes.field(k, "PROJWBS", &id, &format!("WBS {id}"), "Project/WBS/UDF");
                    }
                }
                let details = read_wbs_details(&mut s, true, &mut notes)?;
                if !details.is_default() {
                    wbs_details.push((id.clone(), details));
                }
                if let Some(record) = read_wbs_technique(&mut s, &id, &mut notes)? {
                    wbs_techniques.push((id.clone(), record));
                }
                wbs_rows.push(vec![id, pid.clone(), s.req("Code")?, s.req("Name")?, "N".into(), parent, category]);
                for r in s.retained() {
                    *kept.entry(format!("Project/WBS/{r}")).or_default() += 1;
                }
                used.extend(s.used.iter().map(|u| format!("Project/WBS/{u}")));
            }
            Some("Activity") => {
                let mut s = Scope::new(&doc, part, "Activity", ACTIVITY, &["Code", "UDF"])?;
                let code = s.req("Id")?;
                let ctx = format!("Activity {code}");
                s.what = ctx.clone();
                let id = s.number("ObjectId")?;
                if s.number("ProjectObjectId")? != pid {
                    return Err(at(&doc, part, &format!("{ctx}: it belongs to another project")));
                }
                if let Some(weight) = s.opt("EstimatedWeight")? {
                    activity_weights.push((id.clone(), weight, ctx.clone()));
                }
                for &k in doc.kids(part) {
                    match doc.compat_name(k) {
                        Some("Code") => codes.link(k, &id, &ctx),
                        Some("UDF") => codes.field(k, "TASK", &id, &ctx, "Project/Activity/UDF"),
                        _ => {}
                    }
                }
                for &name in ACTIVITY_ZERO {
                    if let Some(v) = s.opt(name)? {
                        // With assignments in the file these are the standard roll-ups of them (kept in the bytes only).
                        let rolled_up = res.assigned.contains(&id) && s.nonnegative(name).is_ok_and(|n| n.is_some());
                        // period actuals), so a value without an assignment in the file is kept in the original bytes and
                        // named in the notes rather than refused. SAM does not read it.
                        if !zero(&v) && !rolled_up {
                            *unrolled.entry(name).or_default() += 1;
                        }
                    }
                }
                // PrimaryResourceObjectId must name an assigned resource; suspend, resume and the external dates are read
                // import reads them, so the projection applies the XER's rules).
                if let Some(r) = s.opt("PrimaryResourceObjectId")? {
                    let held = res.assignments.iter().any(|a| a[1] == id && a[6] == r);
                    if !held {
                        return Err(at(&doc, s.map["PrimaryResourceObjectId"], &format!("{ctx}: PrimaryResourceObjectId {r} is not a resource assigned to this activity")));
                    }
                }
                let external_start = s.opt_date("ExternalEarlyStartDate")?;
                let external_finish = s.opt_date("ExternalLateFinishDate")?;
                let resume = s.opt_date("ResumeDate")?;
                let suspend = s.opt_date("SuspendDate")?;
                let status = s.pick("Status", STATUSES)?;
                let (actual_start, actual_finish) = (s.opt_date("ActualStartDate")?, s.opt_date("ActualFinishDate")?);
                for &name in ACTIVITY_PROGRESS {
                    if let Some(v) = s.nonnegative(name)? {
                        // and named in the notes rather than refused (SAM calculates progress itself).
                        if status == "TK_NotStart" && !zero(&v) {
                            *unrolled.entry(name).or_default() += 1;
                        }
                    }
                }
                match status.as_str() {
                    "TK_NotStart" if !actual_start.is_empty() || !actual_finish.is_empty() => {
                        return Err(at(&doc, part, &format!("{ctx}: it is Not Started but holds an actual date")));
                    }
                    "TK_Active" if actual_start.is_empty() || !actual_finish.is_empty() => {
                        return Err(at(&doc, part, &format!("{ctx}: an In Progress activity needs an ActualStartDate and no ActualFinishDate")));
                    }
                    // The standard behaviour keeps a completed Start Milestone with its Actual Start only and a Finish Milestone with its Actual Finish
                    // only, and the XML SAM writes from it carries the same.
                    "TK_Complete" if matches!(s.pick("Type", ACTIVITY_TYPES)?.as_str(), "TT_Mile" | "TT_FinMile")
                        && (!actual_start.is_empty() || !actual_finish.is_empty())
                        && (actual_start.is_empty() || actual_finish.is_empty() || actual_finish >= actual_start) => {}
                    "TK_Complete" if actual_start.is_empty() || actual_finish.is_empty() || actual_finish < actual_start => {
                        return Err(at(&doc, part, &format!("{ctx}: a Completed activity needs an ActualStartDate and an ActualFinishDate that is not earlier")));
                    }
                    _ => {}
                }
                let target = s.hours("PlannedDuration")?;
                let remain = s.hours("RemainingDuration")?;
                if status == "TK_Complete" && !zero(&remain) {
                    return Err(at(&doc, s.map["RemainingDuration"], &format!("{ctx}: element RemainingDuration holds {remain:?} on a Completed activity")));
                }
                let planned_finish = s.opt_date("PlannedFinishDate")?;
                let (cstr_type, cstr_date) = s.constraint("PrimaryConstraintType", "PrimaryConstraintDate")?;
                let (cstr_type2, cstr_date2) = s.constraint("SecondaryConstraintType", "SecondaryConstraintDate")?;
                let expected_finish = s.opt_date("ExpectedFinishDate")?;
                // Auto Compute Actuals (B09 follow-up): 0 or 1, as XML writes its flags.
                let auto_compute = match s.opt("AutoComputeActuals")? {
                    Some(_) => s.flag("AutoComputeActuals")?,
                    None => "N".into(),
                };
                // Physical % Complete (B30): XML, and the XML SAM writes, holds it as a fraction of complete (1 for 100 %, 0.7143
                // for 71.43 %); kept as a percent from 0 to 100 in TASK.phys_complete_pct. A value above 1 can only be a percent
                // already (a file from another tool) and is kept as it is.
                let physical = match s.nonnegative("PhysicalPercentComplete")?.map(|v| physical_from_fraction(&v)) {
                    Some(v) if !zero(&v) => {
                        sam_domain::percent_complete::validate_physical(&v).map_err(|e| at(&doc, s.map["PhysicalPercentComplete"], &format!("{ctx}: {e}")))?;
                        v
                    }
                    // A not-started activity's 0 is the 0 its XER holds (SAM's own XML writes it so), not a blank.
                    Some(_) if status == "TK_NotStart" => "0".to_owned(),
                    _ => String::new(),
                };
                tasks.push(vec![
                    pid.clone(), id, code.clone(), s.number("CalendarObjectId")?,
                    s.pick_opt("DurationType", DURATION_TYPES)?.unwrap_or_default(),
                    s.pick_opt("Type", ACTIVITY_TYPES)?.unwrap_or_default(),
                    status,
                    // Every percent complete type (B30, with B34's model).
                    s.pick_opt("PercentCompleteType", &[("Duration", "CP_Drtn"), ("Physical", "CP_Phys"), ("Units", "CP_Units")])?.unwrap_or_default(),
                    cstr_type, cstr_date, cstr_type2, cstr_date2, target, remain, actual_start, actual_finish,
                    s.req("Name")?, match s.opt("WBSObjectId")? {
                        // The 25.12 release and SAM's own XML write a nil WBSObjectId for an activity on the project's root WBS (tfR2).
                        None if s.map.contains_key("WBSObjectId") => wbs_root.clone(),
                        _ => s.number("WBSObjectId")?,
                    }, expected_finish, external_start, external_finish, resume, planned_finish,
                    physical, auto_compute, s.opt("GUID")?.map(|g| xer_guid(&g)).unwrap_or_default(),
                    // Activity Leveling Priority; the TASK column is written only when a file has one that is not Normal.
                    match s.pick_opt("LevelingPriority", &[("Top", "PT_Top"), ("High", "PT_High"), ("Normal", "PT_Normal"), ("Low", "PT_Low"), ("Lowest", "PT_Lowest")])? {
                        Some(code) if code != "PT_Normal" => code,
                        _ => String::new(),
                    },
                ]);
                suspends.push(suspend);
                for r in s.retained() {
                    *kept.entry(format!("Project/Activity/{r}")).or_default() += 1;
                }
                used.extend(s.used.iter().map(|u| format!("Project/Activity/{u}")));
            }
            Some("Relationship") => {
                let mut s = Scope::new(&doc, part, "Relationship", RELATIONSHIP, &[])?;
                let id = s.number("ObjectId")?;
                s.what = format!("Relationship {id}");
                let (from, to) = (s.number("PredecessorProjectObjectId")?, s.number("SuccessorProjectObjectId")?);
                if from != pid || to != pid {
                    if external && select.is_none() && (from == pid || to == pid) {
                        // Kept in the XML; `packet::split` made it an interproject link of the document.
                        *kept.entry("Project/Relationship (to another project)".to_owned()).or_default() += 1;
                        continue;
                    }
                    return Err(at(&doc, part, &format!("Relationship {id}: relationships to other projects are not imported")));
                }
                preds.push(vec![
                    id, s.number("SuccessorActivityObjectId")?, s.number("PredecessorActivityObjectId")?, pid.clone(), pid.clone(),
                    s.pick("Type", RELATIONSHIP_TYPES)?, s.hours("Lag")?,
                ]);
                for r in s.retained() {
                    *kept.entry(format!("Project/Relationship/{r}")).or_default() += 1;
                }
                used.extend(s.used.iter().map(|u| format!("Project/Relationship/{u}")));
            }
            Some("ScheduleOptions") => {
                if options.is_some() {
                    return Err(at(&doc, part, "The Project holds two ScheduleOptions"));
                }
                let mut s = Scope::new(&doc, part, "ScheduleOptions", OPTIONS, &[])?;
                if s.number("ProjectObjectId")? != options_owner {
                    return Err(at(&doc, part, "ScheduleOptions belong to another project"));
                }
                // out-of-sequence modes, all three total float types and all four lag calendars), read into the XER cells
                // compat_xml.rs writes them from, so the projection applies the XER's rules to them.
                let (retained_logic, progress_override) = match s.pick("OutOfSequenceScheduleType", OUT_OF_SEQUENCE)?.as_str() {
                    "retained_logic" => ("Y", "N"),
                    "progress_override" => ("N", "Y"),
                    _ => ("N", "N"),
                };
                // The multiple float path method and number of paths SAM's own export writes (a blank or non-positive maximum is the default).
                let float_total = s.pick_opt("MultipleFloatPathsUseTotalFloat", &[("0", "N"), ("1", "Y")])?.unwrap_or_default();
                let float_max = s.opt("MaximumMultipleFloatPaths")?.filter(|v| v.parse::<i64>().is_ok_and(|n| n >= 1)).unwrap_or_default();
                options = Some(vec![
                    pid.clone(),
                    s.pick("IgnoreOtherProjectRelationships", &[("0", "SD_Both"), ("1", "SD_None")])?,
                    s.flag("MakeOpenEndedActivitiesCritical")?,
                    s.flag("UseExpectedFinishDates")?,
                    retained_logic.into(),
                    progress_override.into(),
                    s.pick("StartToStartLagCalculationType", &[("0", "N"), ("1", "Y")])?,
                    s.flag("CalculateFloatBasedOnFinishDate")?,
                    s.pick("ComputeTotalFloatType", TOTAL_FLOAT_TYPES)?,
                    s.pick("RelationshipLagCalendar", LAG_CALENDARS)?,
                    s.flag("MultipleFloatPathsEnabled")?,
                    "N".into(),
                    float_max,
                    float_total,
                ]);
                for r in s.retained() {
                    *kept.entry(format!("Project/ScheduleOptions/{r}")).or_default() += 1;
                }
                used.extend(s.used.iter().map(|u| format!("Project/ScheduleOptions/{u}")));
            }
            _ => {}
        }
    }
    // SAM's own export of a project whose XER holds no schedule options writes none; it reads back as a project with none (its
    // XER read takes SAM's defaults), with a note.
    if options.is_none() {
        notes.push("Project: the XML holds no ScheduleOptions, so the project is read with SAM's default schedule options.".into());
    }
    // xchgacct: the project's and its WBS elements' notebooks (ProjectNote) as WBSMEMO rows.
    let note_rows = {
        let wbs_ids: BTreeSet<&str> = wbs_rows.iter().map(|w| w[0].as_str()).collect();
        let topic_ids: BTreeSet<&str> = topic_rows.iter().map(|t| t[0].as_str()).collect();
        accounts::notes_of_project(&doc, &note_nodes, &pid, &wbs_root, &wbs_ids, &topic_ids, &mut kept, &mut used, &mut notes)?
    };
    if calendars.is_empty() {
        return Err(at(&doc, project, "The file holds no Calendar"));
    }
    // schemacov5: the Project's steps, expenses and activity notes as TASKPROC, PROJCOST and TASKMEMO rows.
    let part_rows = {
        let known = activity_parts::Known {
            pid: &pid,
            activities: tasks.iter().map(|t| t[1].as_str()).collect(),
            categories: cost_type_rows.iter().map(|c| c[0].as_str()).collect(),
            accounts: account_rows.iter().map(|a| a[0].as_str()).collect(),
            topics: topic_rows.iter().map(|t| t[0].as_str()).collect(),
        };
        let mut rows = activity_parts::read(&doc, &step_nodes, &expense_nodes, &memo_nodes, &known, &mut kept, &mut used, &mut notes)?;
        // The user fields of a project issue: ProjectIssue elements as PROJISSU rows, each with its UDF children.
        let wbs_ids: BTreeSet<&str> = wbs_rows.iter().map(|w| w[0].as_str()).collect();
        let (issues, issue_udfs) = activity_parts::read_issues(&doc, &issue_nodes, &known, &wbs_ids, &mut kept, &mut used, &mut notes)?;
        rows.issues = issues;
        rows.udfs.extend(issue_udfs);
        let risk_rows = activity_parts::read_risks(&doc, &risk_nodes, &risk_link_nodes, &known, &mut kept, &mut used, &mut notes)?;
        rows.risks = risk_rows.risks;
        rows.risk_types = risk_rows.types;
        rows.risk_links = risk_rows.links;
        rows.udfs.extend(risk_rows.udfs);
        rows
    };
    // schemacov5: ProjectThreshold as PROJTHRS rows.
    let threshold_rows = {
        let wbs_ids: BTreeSet<&str> = wbs_rows.iter().map(|w| w[0].as_str()).collect();
        let parameters: BTreeSet<&str> = threshold_parameter_rows.iter().map(|p| p[0].as_str()).collect();
        let obs_ids: BTreeSet<&str> = obs_rows.iter().map(|o| o[0].as_str()).collect();
        activity_parts::project_thresholds(&doc, &threshold_nodes, &pid, &wbs_ids, &parameters, &obs_ids, &mut kept, &mut used, &mut notes)?
    };
    // schemacov5: Document, ProjectDocument and WBSMilestone as DOCUMENT, TASKDOC and WBSSTEP rows.
    let document_rows = {
        let known = activity_parts::DocKnown {
            pid: &pid,
            wbs_root: &wbs_root,
            wbs_ids: wbs_rows.iter().map(|w| w[0].as_str()).collect(),
            activities: tasks.iter().map(|t| t[1].as_str()).collect(),
            categories: doc_category_rows.iter().map(|c| c[0].as_str()).collect(),
            statuses: doc_status_rows.iter().map(|c| c[0].as_str()).collect(),
        };
        activity_parts::read_documents(&doc, &document_nodes, &link_nodes, &milestone_nodes, &known, &mut kept, &mut used, &mut notes)?
    };
    for (node, table, owner, what, path) in part_rows.udfs.iter().chain(&document_rows.udfs).cloned() {
        codes.field(node, table, &owner, &what, path);
    }
    // References must exist: the XER rules read an unknown activity calendar as the project's, which
    // nothing shows the standard behaviour does for XML, so an unknown calendar, WBS node or activity is refused here.
    let calendar_ids: BTreeSet<&str> = calendars.iter().map(|c| c[0].as_str()).collect();
    let wbs_ids: BTreeSet<&str> = wbs_rows.iter().map(|w| w[0].as_str()).collect();
    let task_ids: BTreeSet<&str> = tasks.iter().map(|t| t[1].as_str()).collect();
    let mut seen_calendars = BTreeSet::new();
    for c in &calendars {
        if !seen_calendars.insert(c[0].as_str()) {
            return Err(at(&doc, project, &format!("Calendar {}: the ObjectId appears twice", c[0])));
        }
        if !c[4].is_empty() && !calendar_ids.contains(c[4].as_str()) {
            return Err(at(&doc, project, &format!("Calendar {}: BaseCalendarObjectId {} names no Calendar in the file", c[0], c[4])));
        }
    }
    if !project_row[3].is_empty() && !calendar_ids.contains(project_row[3].as_str()) {
        return Err(at(&doc, project, &format!("Project: ActivityDefaultCalendarObjectId {} names no Calendar in the file", project_row[3])));
    }
    for t in &tasks {
        if !calendar_ids.contains(t[3].as_str()) {
            return Err(at(&doc, project, &format!("Activity {}: CalendarObjectId {} names no Calendar in the file", t[2], t[3])));
        }
        if !wbs_ids.contains(t[17].as_str()) {
            return Err(at(&doc, project, &format!("Activity {}: WBSObjectId {} names no WBS in the file", t[2], t[17])));
        }
    }
    for w in &wbs_rows[1..] {
        if !wbs_ids.contains(w[5].as_str()) {
            return Err(at(&doc, project, &format!("WBS {}: ParentObjectId {} names no WBS in the file", w[0], w[5])));
        }
    }
    for a in &res.assignments {
        if !task_ids.contains(a[1].as_str()) {
            return Err(at(&doc, project, &format!("ResourceAssignment {}: ActivityObjectId {} is not an activity of this project", a[0], a[1])));
        }
    }
    for r in &res.resources {
        if !r[2].is_empty() && !calendar_ids.contains(r[2].as_str()) {
            return Err(at(&doc, project, &format!("Resource {}: CalendarObjectId {} names no Calendar in the file", r[7], r[2])));
        }
    }
    for r in &preds {
        for end in [&r[1], &r[2]] {
            if !task_ids.contains(end.as_str()) {
                return Err(at(&doc, project, &format!("Relationship {}: activity ObjectId {end} is not an activity of this project", r[0])));
            }
        }
    }
    codes.finish(&doc, &pid, &mut kept, &mut used)?;
    let project_owner: BTreeSet<String> = [pid.clone()].into();
    let resource_owners: BTreeSet<String> = res.resources.iter().map(|r| r[0].clone()).collect();
    let project_code_rows = structure_codes::read(&doc, &project_codes, &project_owner, &mut kept, &mut used)?;
    let resource_code_rows = structure_codes::read(&doc, &resource_codes, &resource_owners, &mut kept, &mut used)?;
    if codes.any() {
        notes.push("Activity codes and user fields are read into the project's source tables (ACTVTYPE, ACTVCODE, TASKACTV, UDFTYPE, UDFVALUE) as an XER import keeps them. Code colours become the ACTVCODE colour cell; Indicator and Code type fields stay in the original bytes only.".to_owned());
    }
    // export gives it back); an element no release's schema names that holds a value also becomes a row of the
    // projection's UNKNOWN_TABLE, which blocks Schedule as an unknown populated XER table does.
    let mut outside: BTreeMap<String, usize> = BTreeMap::new();
    let mut unknown: BTreeMap<String, usize> = BTreeMap::new();
    for u in doc.unlisted() {
        if u.populated && (!u.compat_schema || DATE_DRIVING.contains(&u.path.as_str())) {
            *unknown.entry(u.path.clone()).or_default() += 1;
        }
        *outside.entry(u.path).or_default() += 1;
    }
    let counted = |m: &BTreeMap<String, usize>| m.iter().map(|(k, n)| format!("{k} ({n})")).collect::<Vec<_>>().join(", ");
    if !outside.is_empty() {
        notes.push(format!(
            "Kept in the original XML only (SAM does not read them; the XML export gives them back unchanged): {}.",
            counted(&outside)
));
    }
    if !unrolled.is_empty() {
        let list: BTreeMap<String, usize> = unrolled.iter().map(|(k, n)| (format!("Activity/{k}"), *n)).collect();
        notes.push(format!(
            "Activity cost, units or progress values without a resource assignment in the file to roll them up (or progress on a Not Started activity) stay in the original XML only; SAM schedules from the durations and does not read them: {}.",
            counted(&list)
));
    }
    if !unknown.is_empty() {
        notes.push(format!(
            "Elements no source release's XML schema names, or schedule options source names that SAM reads only inside ScheduleOptions, hold values (the schedule may depend on them), so Schedule is blocked until SAM classifies them: {}.",
            counted(&unknown)
));
    }
    // Role admission reads the base currency from the header's ninth field (as the standard behaviour writes it in an XER); it is filled
    // only when the file has role rates, so other projections are unchanged.
    let mut xer = format!(
        "ERMHDR\t22.12\t\tProject\tsam-xml\tsam-xml\tsam-xml\tProject Management\t{}\r\n",
        role_tables.currency.as_deref().unwrap_or_default()
);
    // UI-02: PHASE and PROJWBS.phase_id only when a WBS element has a WBS category, so other projections keep their
    // exact tables and columns. PHASE comes before PROJECT as expected.
    let categorized = wbs_rows.iter().any(|w| !w[6].is_empty());
    if categorized {
        tab(&mut xer, "PHASE", &["phase_id", "seq_num", "phase_name"], &phase_rows);
    }
    tab(&mut xer, "PROJECT", &["proj_id", "proj_short_name", "project_flag", "clndr_id", "critical_path_type", "critical_drtn_hr_cnt", "plan_start_date", "last_recalc_date", "plan_end_date", "task_code_prefix", "task_code_base", "task_code_step", "def_qty_type", "add_act_remain_flag", "use_project_baseline_flag", "def_rollup_dates_flag", "rsrc_multi_assign_flag", "rsrc_self_add_flag", "allow_complete_flag", "allow_neg_act_flag", "step_complete_flag", "rem_target_link_flag", "act_pct_link_flag", "cost_qty_recalc_flag", "reset_planned_flag", "act_this_per_link_flag", "task_code_prefix_flag", "wbs_max_sum_level", "name_sep_char", "def_cost_per_qty", "fcst_start_date"], &[project_row]);
    tab(&mut xer, "CALENDAR", &["clndr_id", "default_flag", "clndr_name", "proj_id", "base_clndr_id", "clndr_type", "day_hr_cnt", "week_hr_cnt", "month_hr_cnt", "year_hr_cnt", "rsrc_private", "clndr_data"], &calendars);
    if let Some(options) = options {
        tab(&mut xer, "SCHEDOPTIONS", &["proj_id", "sched_outer_depend_type", "sched_open_critical_flag", "sched_use_expect_end_flag", "sched_retained_logic", "sched_progress_override", "sched_lag_early_start_flag", "sched_use_project_end_date_for_float", "sched_float_type", "sched_calendar_on_relationship_lag", "enable_multiple_longest_path_calc", "sched_setplantoforecast", "max_multiple_longest_path", "use_total_float_multiple_longest_paths"], &[options]);
    }
    if categorized {
        tab(&mut xer, "PROJWBS", &["wbs_id", "proj_id", "wbs_short_name", "wbs_name", "proj_node_flag", "parent_wbs_id", "phase_id"], &wbs_rows);
    } else {
        let plain: Vec<Vec<String>> = wbs_rows.iter().map(|w| w[..6].to_vec()).collect();
        tab(&mut xer, "PROJWBS", &["wbs_id", "proj_id", "wbs_short_name", "wbs_name", "proj_node_flag", "parent_wbs_id"], &plain);
    }
    let has_priority = tasks.iter().any(|t| t.last().is_some_and(|cell| !cell.is_empty()));
    if !has_priority {
        for t in &mut tasks {
            t.pop();
        }
    }
    let mut task_fields = vec!["proj_id", "task_id", "task_code", "clndr_id", "duration_type", "task_type", "status_code", "complete_pct_type", "cstr_type", "cstr_date", "cstr_type2", "cstr_date2", "target_drtn_hr_cnt", "remain_drtn_hr_cnt", "act_start_date", "act_end_date", "task_name", "wbs_id", "expect_end_date", "external_early_start_date", "external_late_end_date", "resume_date", "target_end_date", "phys_complete_pct", "auto_compute_act_flag", "guid"];
    if has_priority {
        task_fields.push("priority_type");
    }
    if suspends.iter().any(|d| !d.is_empty()) {
        task_fields.push("suspend_date");
        for (t, d) in tasks.iter_mut().zip(suspends) {
            t.push(d);
        }
    }
    tab(&mut xer, "TASK", &task_fields, &tasks);
    tab(&mut xer, "TASKPRED", &["task_pred_id", "task_id", "pred_task_id", "proj_id", "pred_proj_id", "pred_type", "lag_hr_cnt"], &preds);
    if !obs_rows.is_empty() {
        tab(&mut xer, "OBS", accounts::OBS_FIELDS, &obs_rows);
    }
    // xchgacct: ACCOUNT before the resource tables as expected.
    if !account_rows.is_empty() {
        tab(&mut xer, "ACCOUNT", accounts::ACCOUNT_FIELDS, &account_rows);
    }
    if !curve_rows.is_empty() {
        let fields = accounts::curve_fields();
        let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
        tab(&mut xer, "RSRCCURVDATA", &fields, &curve_rows);
    }
    if !topic_rows.is_empty() {
        tab(&mut xer, "MEMOTYPE", accounts::MEMOTYPE_FIELDS, &topic_rows);
    }
    if !note_rows.is_empty() {
        tab(&mut xer, "WBSMEMO", accounts::WBSMEMO_FIELDS, &note_rows);
    }
    for (name, fields, rows) in [
        ("COSTTYPE", activity_parts::COSTTYPE_FIELDS, &cost_type_rows),
        ("NONWORK", activity_parts::NONWORK_FIELDS, &overhead_rows),
        ("THRSPARM", activity_parts::THRSPARM_FIELDS, &threshold_parameter_rows),
        ("PROJTHRS", activity_parts::PROJTHRS_FIELDS, &threshold_rows),
        ("DOCCATG", activity_parts::DOCCATG_FIELDS, &doc_category_rows),
        ("DOCSTAT", activity_parts::DOCSTAT_FIELDS, &doc_status_rows),
        ("DOCUMENT", activity_parts::DOCUMENT_FIELDS, &document_rows.documents),
        ("TASKDOC", activity_parts::TASKDOC_FIELDS, &document_rows.links),
        ("WBSSTEP", activity_parts::WBSSTEP_FIELDS, &document_rows.milestones),
        ("TASKMEMO", activity_parts::TASKMEMO_FIELDS, &part_rows.memos),
        ("PROJCOST", activity_parts::PROJCOST_FIELDS, &part_rows.expenses),
        ("TASKPROC", activity_parts::TASKPROC_FIELDS, &part_rows.steps),
        ("PROJISSU", activity_parts::PROJISSU_FIELDS, &part_rows.issues),
        ("PROJRISK", activity_parts::PRORISK_FIELDS, &part_rows.risks),
        ("RISKTYPE", activity_parts::RISKTYPE_FIELDS, &part_rows.risk_types),
        ("TASKRISK", activity_parts::TASKRISK_FIELDS, &part_rows.risk_links),
    ] {
        if !rows.is_empty() {
            tab(&mut xer, name, fields, rows);
        }
    }
    if res.any() {
        tab(&mut xer, "CURRTYPE", resources::CURRTYPE_FIELDS, &res.currencies);
        tab(&mut xer, "UMEASURE", resources::UMEASURE_FIELDS, &res.units);
        // schemacov5: the contact columns (employee code, e-mail, phones, title, GUID, notes) only when a resource has one.
        if res.contacts.iter().any(|c| c.iter().any(|v| !v.is_empty())) {
            let fields: Vec<&str> = resources::RSRC_FIELDS.iter().chain(resources::CONTACT_FIELDS).copied().collect();
            let rows: Vec<Vec<String>> = res.resources.iter().zip(&res.contacts).map(|(r, c)| r.iter().chain(c).cloned().collect()).collect();
            tab(&mut xer, "RSRC", &fields, &rows);
        } else {
            tab(&mut xer, "RSRC", resources::RSRC_FIELDS, &res.resources);
        }
        tab(&mut xer, "RSRCRATE", resources::RSRCRATE_FIELDS, &res.rates);
        tab(&mut xer, "TASKRSRC", resources::TASKRSRC_FIELDS, &res.assignments);
    }
    for (name, fields, rows) in [
        ("ACTVTYPE", codes::ACTVTYPE_FIELDS, &codes.types),
        ("ACTVCODE", codes::ACTVCODE_FIELDS, &codes.values),
        ("TASKACTV", codes::TASKACTV_FIELDS, &codes.links),
        ("UDFTYPE", codes::UDFTYPE_FIELDS, &codes.udf_types),
        ("UDFVALUE", codes::UDFVALUE_FIELDS, &codes.udf_values),
    ] {
        if !rows.is_empty() {
            tab(&mut xer, name, fields, rows);
        }
    }
    for (name, fields, rows) in [
        ("ROLES", roles::ROLES_FIELDS, &role_tables.roles),
        ("ROLERATE", roles::ROLERATE_FIELDS, &role_tables.rates),
        ("RSRCROLE", roles::RSRCROLE_FIELDS, &role_tables.links),
    ] {
        if !rows.is_empty() {
            tab(&mut xer, name, fields, rows);
        }
    }
    for (codes, rows) in [(&project_codes, &project_code_rows), (&resource_codes, &resource_code_rows)] {
        let s = codes.spec;
        for (name, fields, data) in [(s.type_table, s.type_fields, &rows.types), (s.value_table, s.value_fields, &rows.values), (s.link_table, s.link_fields, &rows.links)] {
            if !data.is_empty() {
                tab(&mut xer, name, fields, data);
            }
        }
    }
    if !unknown.is_empty() {
        let rows: Vec<Vec<String>> = unknown.iter().map(|(k, n)| vec![k.clone(), n.to_string()]).collect();
        tab(&mut xer, UNKNOWN_TABLE, &["element", "records"], &rows);
    }
    if embed {
        tab(&mut xer, XML_TABLE, &["xml_sha256", "xml_bytes", "xml_base64"], &[vec![source_sha.clone(), source_bytes.to_string(), base64(&bytes)]]);
    }
    xer.push_str("%E\r\n");
    used.sort();
    used.dedup();
    let report = XmlImportReport {
        profile: PROFILE,
        source_sha256: source_sha,
        source_bytes,
        project_id: short,
        activities: tasks.len(),
        relationships: preds.len(),
        calendars: calendars.len(),
        wbs_nodes: wbs_rows.len(),
        resources: res.resources.len(),
        resource_rates: res.rates.len(),
        assignments: res.assignments.len(),
        interpreted_elements: used,
        retained_elements: kept,
        calculation_blockers: vec![],
        notes,
    };
    Ok(Built { xer, report, wbs_details, wbs_techniques, activity_weights })
}

fn finish(bytes: Vec<u8>, context: ImportContext, check: bool, embed: bool, external: bool) -> Result<XmlPreview> {
    finish_select(bytes, context, check, embed, None, external)
}

/// X9: preview every Project of an XML packet, each from its own part (`packet::split`) with the BaselineProjects it
/// owns and its relationships to the other Projects as interproject links. A file with one Project is previewed
/// exactly as `preview` does. No file writes or workspace mutation.
pub fn preview_packet(bytes: Vec<u8>, context: ImportContext) -> Result<Vec<XmlPreview>> {
    let packet = packet::split(bytes)?;
    // One Project with no external-project stubs is an ordinary single-project file.
    if let [member] = packet.members.as_slice()
        && packet.external.is_empty()
    {
        return Ok(vec![preview(member.bytes.clone(), context)?]);
    }
    let count = packet.members.len();
    let mut out = Vec::with_capacity(count);
    for member in &packet.members {
        let mut preview = finish(member.bytes.clone(), context.clone(), true, true, true)
.map_err(|e| format!("Project {}: {e}", member.project_code))?;
        let links = packet::links_of(&packet, &member.project_code);
        preview.report.notes.push(format!(
            "Project {} of an XML holding {count} projects (SHA-256 {}). SAM keeps this project's part of the file: the shared definitions, the Project and its {} baseline(s). The set export joins the parts again.",
            member.project_code, packet.source_sha256, member.baseline_object_ids.len(),
));
        if !links.is_empty() {
            preview.report.notes.push(format!(
                "{} relationship(s) with the file's other projects are links between projects; each stays in the XML of the project that holds it.",
                links.len(),
));
        }
        preview.document.interproject_relationships = links;
        out.push(preview);
    }
    Ok(out)
}

/// The baselines of an XML-origin project (B30 follow-up (k)): each BaselineProject whose OriginalProjectObjectId
/// (refapibo.xsd) is the file's Project, read as that baseline's own project, with its name.
pub fn baselines(bytes: Vec<u8>, context: ImportContext) -> Result<Vec<(String, ProjectDocument, sam_domain::baselines::BaselineMeta)>> {
    Ok(baseline_packet(bytes, context)?.baselines.into_iter()
.map(|baseline| (baseline.name, baseline.document, baseline.meta)).collect())
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProjectBaselineReference {
    Omitted,
    Nil,
    Current,
    ObjectId(String),
}

pub struct XmlBaseline {
    pub object_id: String,
    pub name: String,
    pub document: ProjectDocument,
    /// The standard Baseline Type (BaselineTypeName, else the BaselineType its BaselineTypeObjectId names), DateAdded and
    /// LastBaselineUpdateDate.
    pub meta: sam_domain::baselines::BaselineMeta,
}

pub struct XmlBaselinePacket {
    pub project_object_id: String,
    pub project_baseline: ProjectBaselineReference,
    pub baselines: Vec<XmlBaseline>,
}

fn project_baseline_reference(doc: &CompatXmlDocument, project: usize, project_id: &str) -> Result<ProjectBaselineReference> {
    use ProjectBaselineReference::*;
    let mut fields = doc.kids(project).iter().copied()
.filter(|&n| doc.compat_name(n) == Some("CurrentBaselineProjectObjectId"));
    let Some(field) = fields.next() else { return Ok(Omitted) };
    if fields.next().is_some() || !doc.plain_leaf(field) {
        return Err(at(doc, field, "Ambiguous Project baseline reference"));
    }
    let value = doc.text_of(field).trim();
    if doc.is_nil(field) && value.is_empty() {
        return Ok(Nil);
    }
    if doc.is_nil(field) || value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(at(doc, field, "Invalid Project baseline ObjectId"));
    }
    Ok(if value == project_id { Current } else { ObjectId(value.to_owned()) })
}

/// Object IDs are file-local. Only the evidenced Project reference is interpreted.
pub fn baseline_packet(bytes: Vec<u8>, context: ImportContext) -> Result<XmlBaselinePacket> {
    let doc = CompatXmlDocument::parse(bytes.clone())?;
    let text = |n: usize, name: &str| {
        doc.kids(n).iter().find(|&&k| doc.compat_name(k) == Some(name)).map(|&k| doc.text_of(k).trim().to_owned()).unwrap_or_default()
    };
    let main = packet::main_project(&doc).ok_or("The retained XML holds no Project")?;
    let main_id = codes::object_id(&doc, main);
    let project_baseline = project_baseline_reference(&doc, main, &main_id)?;
    let mut out = vec![];
    for &k in doc.kids(0).iter().filter(|&&k| doc.compat_name(k) == Some("BaselineProject")) {
        if text(k, "OriginalProjectObjectId") != main_id {
            continue;
        }
        let id = codes::object_id(&doc, k);
        if id.is_empty() || id == main_id || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(at(&doc, k, "Invalid or conflicting BaselineProject ObjectId"));
        }
        let name = Some(text(k, "Name")).filter(|n| !n.is_empty()).unwrap_or_else(|| text(k, "Id"));
        let baseline = finish_select(bytes.clone(), context.clone(), true, false, Some(&id), false).map_err(|e| format!("Baseline {name}: {e}"))?;
        let type_id = text(k, "BaselineTypeObjectId");
        let type_name = Some(text(k, "BaselineTypeName")).filter(|n| !n.is_empty()).or_else(|| {
            (!type_id.is_empty()).then(|| {
                doc.kids(0).iter().copied()
.filter(|&t| doc.compat_name(t) == Some("BaselineType") && codes::object_id(&doc, t).trim() == type_id)
.map(|t| text(t, "Name"))
.find(|n| !n.is_empty())
            }).flatten()
        });
        let meta = sam_domain::baselines::BaselineMeta {
            baseline_type: type_name,
            date_added: sam_domain::baselines::compat_minute(&text(k, "DateAdded")),
            last_update: sam_domain::baselines::compat_minute(&text(k, "LastBaselineUpdateDate")),
        };
        out.push(XmlBaseline { object_id: id, name, document: baseline.document, meta });
    }
    Ok(XmlBaselinePacket { project_object_id: main_id, project_baseline, baselines: out })
}

fn finish_select(bytes: Vec<u8>, context: ImportContext, check: bool, embed: bool, select: Option<&str>, external: bool) -> Result<XmlPreview> {
    let xml_release = crate::xml::release_in_bytes(&bytes);
    let Built { xer, mut report, wbs_details, wbs_techniques, activity_weights } = build_select(bytes, embed, select, external)?;
    if xer.len() > MAX_XML_SOURCE_BYTES {
        return Err(format!(
            "This XML is too large to keep beside an editable project: SAM keeps the whole file (as text, one third larger) and the typed project in one {} MiB slot, and this one needs {} bytes. The XML was not imported.",
            MAX_XML_SOURCE_BYTES >> 20,
            xer.len()
));
    }
    let preview = if check {
        project_import::preview(xer.into_bytes(), TextEncoding::Utf8, context)
    } else {
        project_import::preview_source(xer.into_bytes(), TextEncoding::Utf8, context)
    }
.map_err(|e| format!("XML: {e}. The XML was not imported."))?;
    let mut document = preview.document;
    document.input.case_id = format!("XML-{}", &report.source_sha256[..16]);
    document.input.origin = "Independent input projection from retained XML source".into();
    document.settings.origin = "XML fields plus explicitly supplied local calculation context".into();
    // The projection's own header says 22.12; the release is the one the XML's schema namespace names.
    document.settings.compat_release = xml_release.map(|r| r.label());
    report.calculation_blockers = preview.report.calculation_blockers;
    report.notes.extend(preview.report.notes.into_iter().filter(|n| !n.contains("XER") && !n.contains("EPS link")));
    let wbs_identities = preview.report.identity_maps.get("PROJWBS").cloned().unwrap_or_default();
    let details: BTreeMap<String, sam_domain::wbs_details::WbsDetails> = wbs_details
.into_iter()
.filter_map(|(object, details)| wbs_identities.get(&object).map(|sam| (sam.clone(), details)))
.collect();
    if !details.is_empty() {
        document.wbs_details = Some(details);
    }
    // projection gave them. 1 is the default and stores nothing (as from an XER's TASK.est_wt); a weight SAM cannot hold
    // exactly stays in the original file and is named in the notes.
    if !activity_weights.is_empty() {
        let tasks = preview.report.identity_maps.get("TASK").cloned().unwrap_or_default();
        let mut store = sam_domain::top_down::read(&document)?;
        for (object, text, what) in activity_weights {
            let Some(activity) = tasks.get(&object) else { continue };
            match sam_domain::top_down::weight_from_compat(&text) {
                Ok(None) => {}
                Ok(Some(weight)) => {
                    store.activity_weights.insert(activity.clone(), weight);
                }
                Err(e) => report.notes.push(format!("{what}: element EstimatedWeight {text:?}: {e}; it stays in the original file only.")),
            }
        }
        sam_domain::top_down::write(&mut document, &store)?;
    }
    // PROJWBS earned value columns, so the projection read none).
    for (object, mut record) in wbs_techniques {
        let Some(sam) = wbs_identities.get(&object) else { continue };
        if let sam_domain::finance::Record::WbsTechnique { wbs_id, .. } = &mut record {
            wbs_id.clone_from(sam);
        }
        document.finance.push(serde_json::to_value(record).map_err(|e| e.to_string())?);
    }
    Ok(XmlPreview { document, report, wbs_identities })
}

/// Project the XML and report; no file writes or workspace mutation.
pub fn preview(bytes: Vec<u8>, context: ImportContext) -> Result<XmlPreview> {
    finish(bytes, context, true, true, false)
}
/// The same projection without the calculation check, for export. The retained slot holds the XML
/// as imported (`embed`); the read-back of an edited file leaves it out, so a file that grew past
/// the slot is still written (SAM would refuse to import it again, and says so in XML-EXCHANGE.md).
/// The retained XML was admitted already, possibly as one part of a packet with relationships to its other
/// projects (X9); `xml_export` checks those against the document's interproject links.
pub(crate) fn project_only(bytes: Vec<u8>, context: ImportContext, embed: bool) -> Result<XmlPreview> {
    finish(bytes, context, false, embed, true)
}

pub(crate) fn has_remaining_dates(bytes: Vec<u8>) -> bool {
    let Ok(doc) = CompatXmlDocument::parse(bytes) else { return false };
    let Some(project) = packet::main_project(&doc) else { return false };
    doc.kids(project).iter().copied().any(|k| {
        doc.local_name(k) == "Activity" && doc.kids(k).iter().copied().any(|field| {
            doc.local_name(field) == "RemainingEarlyFinishDate"
                && date_cell(doc.text_of(field).trim()).is_ok()
        })
    })
}

/// The original XML bytes kept in an XML-origin project's source, checked against their hash.
pub fn retained_xml(source: &sam_domain::workspace::XerSource) -> Result<Option<Vec<u8>>> {
    if !source.bytes.windows(XML_TABLE.len() + 3).any(|w| w.starts_with(b"%T\t") && &w[3..] == XML_TABLE.as_bytes()) {
        return Ok(None);
    }
    let xer = XerDocument::parse(source.bytes.clone(), TextEncoding::Utf8)?;
    let Ok(table) = xer.table(XML_TABLE) else { return Ok(None) };
    let [row] = table.rows.as_slice() else { return Err("The retained XML row is damaged".into()) };
    let (sha, size, text) = (&row[table.field("xml_sha256")?], &row[table.field("xml_bytes")?], &row[table.field("xml_base64")?]);
    let xml = unbase64(text)?;
    if &sha256(&xml) != sha || size != &xml.len().to_string() {
        return Err("The retained XML failed its size or checksum check".into());
    }
    Ok(Some(xml))
}

pub(crate) fn project_creation(bytes: Vec<u8>, project: &str) -> Result<sam_domain::planner_profiles::ProjectCreation> {
    let doc = CompatXmlDocument::parse(bytes)?;
    let child = |node, name| doc.kids(node).iter().copied().find(|&k| doc.compat_name(k) == Some(name));
    let mut projects = doc.kids(0).iter().copied().filter(|&node| {
        doc.compat_name(node) == Some("Project") && child(node, "Id").is_some_and(|id| doc.text_of(id).trim() == project)
    });
    let Some(node) = projects.next().filter(|_| projects.next().is_none()) else {
        return Ok(Default::default());
    };
    let value = |name| child(node, name).map(|k| doc.text_of(k)).filter(|text| !text.trim().is_empty());
    let user = value("AddedBy").or_else(|| value("CreateUser"));
    let date = value("DateAdded").or_else(|| value("CreateDate"));
    Ok(sam_domain::planner_profiles::ProjectCreation::from_source(user.as_deref(), date.as_deref()))
}
/// An XML-origin project keeps a typed XER-shaped projection, not an XER file. This is the predicate for "came from the standard behaviour
/// XML" (it errs for such a project); the XER exports no longer refuse it, they write its XER form (`as_xer_origin`).
pub fn refuse_xer_export(source: &sam_domain::workspace::XerSource) -> Result<()> {
    crate::msp_xml::refuse_xer_export(source)?;
    if retained_xml(source)?.is_some() {
        return Err("This project came from XML, so it has no original XER. Use the XML export (workspace export-xml).".into());
    }
    Ok(())
}

/// The guard every XER export keeps: a project from a Microsoft Project or SDEF file is refused; one from XML is not
/// (schemacov3: The standard behaviour exports any project as XER, and SAM never refuses what the standard behaviour accepts).
pub fn xer_export_guard(source: &sam_domain::workspace::XerSource) -> Result<()> {
    crate::msp_xml::refuse_xer_export(source)
}

/// The projection's tables that are not the standard: the retained XML and the list of elements no schema names.
const PRIVATE_TABLES: &[&str] = &[XML_TABLE, UNKNOWN_TABLE];

/// The XER form of an XML-origin project's source (schemacov3): the typed XER-shaped projection without SAM's private
/// tables, under the header an XER from SAM carries (the 22.12 release layout, the project's Data Date, the base currency). The
/// bytes are Windows-1252 when every character fits, as the standard behaviour writes XER, and UTF-8 otherwise. None for any other source.
pub fn xer_form_of_source(source: &sam_domain::workspace::XerSource, data_date: &str) -> Result<Option<sam_domain::workspace::XerSource>> {
    if retained_xml(source)?.is_none() {
        return Ok(None);
    }
    let text = std::str::from_utf8(&source.bytes).map_err(|_| "The retained projection is not UTF-8".to_owned())?;
    let mut kept: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in text.split("
") {
        // End round: the projection's lines end in CR LF; compare without the CR or the private tables were never skipped
        // (the retained XML stayed in the "XER form", so every XER export of an XML project recursed without end).
        let bare = line.trim_end_matches('\r');
        if let Some(name) = bare.strip_prefix("%T	") {
            skipping = PRIVATE_TABLES.contains(&name);
        }
        if bare == "%E" {
            skipping = false;
        }
        if !skipping && !bare.is_empty() {
            kept.push(line);
        }
    }
    let currency = {
        let probe = XerDocument::parse(format!("{}
", kept.join("
")).into_bytes(), TextEncoding::Utf8)?;
        let header = probe.header.get(8).cloned().filter(|c| !c.is_empty());
        header
.or_else(|| {
                let table = probe.table("CURRTYPE").ok()?;
                let field = table.field("curr_short_name").ok()?;
                table.rows.first().map(|row| row[field].clone()).filter(|c| !c.is_empty())
            })
.unwrap_or_else(|| "USD".to_owned())
    };
    let _ = data_date;
    let date = crate::source_schedule::today();
    let mut lines = vec![format!("ERMHDR	22.12	{date}	Project	Sam Scheduler	Sam Scheduler	dbxDatabaseNoName	Project Management	{currency}\r")];
    lines.extend(kept.into_iter().filter(|l| !l.starts_with("ERMHDR")).map(str::to_owned));
    let joined = lines.join("
") + "
";
    // The XER form of the project is what the standard behaviour would export: Windows-1252, "?" for what that lacks.
    // Windows-1252, or UTF-8 for a project with a letter that encoding lacks (no letter becomes "?").
    let (bytes, written_as) = crate::TextEncoding::encode_written(&joined);
    let encoding = if matches!(written_as, crate::TextEncoding::Utf8) { "utf8" } else { "windows1252" };
    Ok(Some(sam_domain::workspace::XerSource { encoding: encoding.into(), sha256: sha256(&bytes), bytes }))
}

/// exports any project as XER): its source (and first imported source) become the XER form, and what a re-read of
/// that XER gives for the record fields the XML import set differently (case and origin text, the release label) is
/// taken from that re-read, so the XER exports' own comparisons with the retained source hold. `keep_wbs_details`: the
/// complete XER export writes the WBS status, dates and earned value the XML gave; the names-only routes do not.
/// None for a project that did not come from XML.
pub fn as_xer_origin(doc: &ProjectDocument, keep_wbs_details: bool) -> Result<Option<ProjectDocument>> {
    let Some(source) = doc.source_xer.as_ref() else { return Ok(None) };
    let Some(form) = xer_form_of_source(source, &doc.input.project.data_date)? else { return Ok(None) };
    rebuilt_from_form(doc, form, keep_wbs_details).map(Some)
}

/// A project read from a Microsoft Project file as the project of its XER form (the retained typed projection without SAM's private
/// tables), for the one export the standard behaviour writes from a Microsoft Project import in every format: the Microsoft Project XML export is written
/// from the calculated XER. None for a project that did not come from a Microsoft Project XML or MPX file (an SDEF project keeps
/// its refusal).
pub fn as_msp_xer_origin(doc: &ProjectDocument, currency: &str) -> Result<Option<ProjectDocument>> {
    let Some(source) = doc.source_xer.as_ref() else { return Ok(None) };
    let Some(mut form) = crate::msp_xml::xer_form_of_source(source)? else { return Ok(None) };
    // The form names no currency, and an XER without one is read as US dollars: it takes the one of the project's own prices.
    let unnamed = b"\tProject Management\t\r\n";
    if let Some(at) = form.bytes.windows(unnamed.len()).take(400).position(|w| w == unnamed) {
        let end = at + unnamed.len() - 2;
        form.bytes.splice(end..end, currency.bytes().filter(|b| b.is_ascii_graphic()));
        form.sha256 = sam_domain::sha256(&form.bytes);
    }
    rebuilt_from_form(doc, form, true).map(Some)
}

/// The project of its XER form, wherever it was read from (XML, Microsoft Project, SDEF), for SAM's own SDEF export. None for a
/// project that has an XER of its own, or was made here.
pub fn as_any_xer_origin(doc: &ProjectDocument) -> Result<Option<ProjectDocument>> {
    let Some(source) = doc.source_xer.as_ref() else { return Ok(None) };
    match crate::msp_xml::xer_form_of_any_source(source)? {
        Some(form) => rebuilt_from_form(doc, form, true).map(Some),
        None => as_xer_origin(doc, true),
    }
}

fn rebuilt_from_form(doc: &ProjectDocument, form: sam_domain::workspace::XerSource, keep_wbs_details: bool) -> Result<ProjectDocument> {
    let encoding = TextEncoding::parse(&form.encoding)?;
    let reread = project_import::preview(form.bytes.clone(), encoding, ImportContext::from_settings(&doc.settings))
.map_err(|e| format!("The XER form of this XML project cannot be read back: {e}"))?;
    let mut out = doc.clone();
    out.input.case_id.clone_from(&reread.document.input.case_id);
    out.input.origin.clone_from(&reread.document.input.origin);
    out.settings.compat_release.clone_from(&reread.document.settings.compat_release);
    if !keep_wbs_details {
        out.wbs_details.clone_from(&reread.document.wbs_details);
    }
    out.original_source_xer = out.original_source_xer.as_ref().map(|_| form.clone());
    out.source_xer = Some(form);
    Ok(out)
}

/// The project record's Y/N columns and the XML element that carries each, in the order of the PROJECT columns
/// `add_act_remain_flag` onward (see the PROJECT table of `build_select`).
const PROJECT_RECORD_FLAGS: [&str; 14] = [
    "AddActualToRemaining", "UseProjectBaselineForEarnedValue", "", "ResourceCanBeAssignedToSameActivityMoreThanOnce",
    "ResourcesCanAssignThemselvesToActivities", "PrimaryResourcesCanMarkActivitiesAsCompleted", "AllowNegativeActualUnitsFlag",
    "ActivityPercentCompleteBasedOnActivitySteps", "LinkPlannedAndAtCompletionFlag", "LinkPercentCompleteWithActual",
    "CostQuantityRecalculateFlag", "ResetPlannedToRemainingFlag", "LinkActualToActualThisPeriod", "ActivityIdBasedOnSelectedActivity",
];

/// A PhysicalPercentComplete element's fraction (0 to 1) as the percent TASK.phys_complete_pct holds (1 -> 100, 0.7143 -> 71.43);
/// a number above 1, or one that does not read, stays as written.
fn physical_from_fraction(text: &str) -> String {
    match text.trim().parse::<f64>() {
        Ok(f) if f.is_finite() && (0.0..=1.0).contains(&f) => {
            let p = (f * 100.0 * 1e6).round() / 1e6;
            if p.fract() == 0.0 { format!("{}", p as i64) } else { format!("{p}") }
        }
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod physical_fraction_tests {
    use super::{clock, physical_from_fraction};

    /// F-B (r38 L2 F4): XML holds Physical % Complete as a fraction; 1 is 100 %, 0.7143 is 71.43 %, a percent above 1 stays.
    #[test]
    fn physical_percent_reads_as_a_fraction() {
        for (text, want) in [("1", "100"), ("0.7143", "71.43"), ("0.5", "50"), ("0", "0"), ("1.0", "100"), ("45", "45"), ("100", "100")] {
            assert_eq!(physical_from_fraction(text), want, "{text}");
        }
    }

    /// SAM's own export writes a shift's finish as the minute before it ends (calendars with 29-minute shifts too), so the
    /// import reads every such finish, not only the ones before a whole hour.
    #[test]
    fn a_shift_finish_is_read_as_the_minute_after_it() {
        for (text, want) in [("17:59:00", "18:00"), ("17:29:00", "17:30"), ("12:29:00", "12:30"), ("23:59:00", "00:00"), ("00:29:00", "00:30")] {
            assert_eq!(clock(text, true).unwrap(), want, "{text}");
        }
        assert_eq!(clock("08:30:00", false).unwrap(), "08:30");
        assert!(clock("17:60:00", true).is_err() && clock("17:29:30", true).is_err() && clock("17:00:00", true).is_err());
    }
    /// A shift that ends at 23:59:00 ends at midnight, which a calendar writes as 00:00 (a literal 24:00 is not read, so the
    /// 7-day 24-hour calendar of SAM's own XML came back as Monday to Friday 08:00 to 16:00).
    #[test]
    fn a_shift_to_the_last_minute_of_the_day_ends_at_midnight() {
        assert_eq!(clock("23:59:00", true).unwrap(), "00:00");
        assert_eq!(clock("00:00:00", false).unwrap(), "00:00");
    }

}
