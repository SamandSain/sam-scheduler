//! comes from, for the fields XER does not carry.
//!
//! Every catalogue field gets one source per subject it applies to:
//! - `stored_column`: a column SAM's read-only D1 providers read from the standard database after the standard
//!   Schedule and Summarize (TASK, TASKRSRC, PROJECT, or the SUMTASK WBS summaries);
//! - `compat_output`: a column of a spreadsheet export or Report Wizard output,
//!   found by its column title at capture time;
//! - `evidence_pending`: no source is identified. Never compared, never assumed.
//!
//! The binding of a field to a column or a column title is SAM's reading of the names, not a standard behaviour
//! `tools/testing_round/h3_field_capture.py` reads the JSON written by `source_map`.
use super::catalog::{FIELDS, Field, Selection, Subject, Unit};
use serde::Serialize;
use std::collections::BTreeMap;

pub const SOURCES_SCHEMA: &str = "sam-h3-field-sources/1";

pub const UNVERIFIED: &[&str] = &[
    "each stored-column binding (field to TABLE.column) is read from the column names, not a captured receipt",
    "SUMTASK holds the WBS summaries after Summarize; the project row is the project's root WBS node and EPS rows are EPS nodes",
    "SUMTASK base_* columns summarize the project baseline, so only Project-slot baseline fields are bound to them",
    "*_hr_cnt durations and *_qty labor and nonlabor units in hours",
    "The spreadsheet export subjects and Report Wizard subject areas named here, and their column titles",
    "column titles match the catalogue labels unless the capture's header map says otherwise (USERCOL can rename them)",
    "row identity: Activity ID is task_code, Resource ID is rsrc_short_name, WBS Code is wbs_short_name or its dotted path, Project ID is proj_short_name",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatUnit {
    /// Hours; converted to minutes only when the catalogue unit is working minutes.
    Hours,
    Cost,
    Count,
    DateTime,
    Text,
}

/// How a stored row is identified, so it can be paired with SAM's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowKey {
    /// SUMTASK by wbs_id: the project's root node, a WBS node or an EPS node.
    WbsNode,
    /// TASK by task_id, paired by task_code.
    Activity,
    /// TASKRSRC by taskrsrc_id, paired by task_code and rsrc_short_name.
    Assignment,
    /// PROJECT by proj_id, paired by proj_short_name.
    Project,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatOutput {
    ActivitiesSpreadsheet,
    ResourceAssignmentsSpreadsheet,
    ResourcesSpreadsheet,
    ExpensesSpreadsheet,
    ProjectsReport,
    WbsReport,
    EpsReport,
}

impl CompatOutput {
    /// Column titles that identify a row of this output.
    pub const fn key_headers(self) -> &'static [&'static str] {
        match self {
            Self::ActivitiesSpreadsheet => &["Activity ID"],
            Self::ResourceAssignmentsSpreadsheet => &["Activity ID", "Resource ID"],
            Self::ResourcesSpreadsheet => &["Resource ID"],
            Self::ExpensesSpreadsheet => &["Activity ID", "Expense Item"],
            Self::ProjectsReport => &["Project ID"],
            Self::WbsReport => &["WBS Code"],
            Self::EpsReport => &["EPS ID"],
        }
    }

    const fn for_subject(subject: Subject) -> Option<Self> {
        Some(match subject {
            Subject::Activity => Self::ActivitiesSpreadsheet,
            Subject::Assignment => Self::ResourceAssignmentsSpreadsheet,
            Subject::Resource => Self::ResourcesSpreadsheet,
            Subject::Expense => Self::ExpensesSpreadsheet,
            Subject::Project => Self::ProjectsReport,
            Subject::Wbs => Self::WbsReport,
            Subject::Eps => Self::EpsReport,
            _ => return None,
        })
    }

    pub const fn reference_source(self) -> &'static str {
        match self {
            Self::ProjectsReport | Self::WbsReport | Self::EpsReport => "compat-report",
            _ => "compat-spreadsheet",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReferenceSource {
    StoredColumn { table: &'static str, column: &'static str, compat_unit: CompatUnit, row_key: RowKey },
    CompatOutput { output: CompatOutput, header: &'static str, key_headers: &'static [&'static str] },
    EvidencePending { reason: &'static str },
}

impl ReferenceSource {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::StoredColumn { .. } => "stored_column",
            Self::CompatOutput { .. } => "compat_output",
            Self::EvidencePending { .. } => "evidence_pending",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SubjectSource {
    pub subject: Subject,
    #[serde(flatten)]
    pub source: ReferenceSource,
}

#[derive(Clone, Debug, Serialize)]
pub struct FieldSources {
    pub id: &'static str,
    pub label: &'static str,
    pub unit: Unit,
    pub selection: Selection,
    pub subjects: Vec<SubjectSource>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SourceMap {
    pub schema: &'static str,
    /// Every catalogue field (FIELDS).
    pub catalogue_fields: usize,
    /// The DD-01 to DD-12 fields (ids starting with "dd"): the plan's DD catalogue.
    pub dd_catalogue_fields: usize,
    /// Field and subject pairs by source kind.
    pub counts: BTreeMap<&'static str, usize>,
    pub unverified: &'static [&'static str],
    pub fields: Vec<FieldSources>,
}

/// Stored columns, by field id, for the subjects listed. Every column must be one the D1
/// providers read (`sam_storage::compat_source::d1_columns`); otherwise the source is pending.
struct Stored {
    field: &'static str,
    subjects: &'static [Subject],
    table: &'static str,
    column: &'static str,
    unit: CompatUnit,
}

const SUMMARY: &[Subject] = &[Subject::Project, Subject::Wbs, Subject::Eps];

const fn sum(field: &'static str, column: &'static str, unit: CompatUnit) -> Stored {
    Stored { field, subjects: SUMMARY, table: "SUMTASK", column, unit }
}

const fn row(field: &'static str, subject: Subject, table: &'static str, column: &'static str, unit: CompatUnit) -> Stored {
    let subjects: &'static [Subject] = match subject {
        Subject::Activity => &[Subject::Activity],
        Subject::Assignment => &[Subject::Assignment],
        _ => &[Subject::Project],
    };
    Stored { field, subjects, table, column, unit }
}

use CompatUnit::{Cost, Count, DateTime, Hours};

const STORED: &[Stored] = &[
    // Baseline (project baseline) summaries.
    sum("dd01.bl_completed_activities", "base_complete_cnt", Count),
    sum("dd01.bl_in_progress_activities", "base_active_cnt", Count),
    sum("dd01.bl_not_started_activities", "base_notstarted_cnt", Count),
    sum("dd01.bl_start", "base_start_date", DateTime),
    sum("dd01.bl_finish", "base_end_date", DateTime),
    sum("dd01.bl_project_start", "base_start_date", DateTime),
    sum("dd01.bl_project_finish", "base_end_date", DateTime),
    sum("dd01.bl_project_duration", "base_drtn_hr_cnt", Hours),
    sum("dd01.bl_project_labor_cost", "base_work_cost", Cost),
    sum("dd01.bl_project_labor_units", "base_work_qty", Hours),
    sum("dd01.bl_project_nonlabor_cost", "base_equip_cost", Cost),
    sum("dd01.bl_project_nonlabor_units", "base_equip_qty", Hours),
    sum("dd01.bl_project_material_cost", "base_mat_cost", Cost),
    sum("dd01.bl_project_expense_cost", "base_expense_cost", Cost),
    sum("dd01.bl_project_total_cost", "base_cost", Cost),
    // Current at-completion, earned value and planned summaries.
    sum("dd02.at_completion_labor_cost", "total_work_cost", Cost),
    sum("dd02.at_completion_labor_units", "total_work_qty", Hours),
    sum("dd02.at_completion_material_cost", "total_mat_cost", Cost),
    sum("dd02.at_completion_nonlabor_cost", "total_equip_cost", Cost),
    sum("dd02.at_completion_nonlabor_units", "total_equip_qty", Hours),
    sum("dd02.at_completion_total_cost", "total_cost", Cost),
    sum("dd02.earned_value_cost", "bcwp", Cost),
    sum("dd02.earned_value_labor_units", "perfm_work_qty", Hours),
    sum("dd02.estimate_at_completion_cost", "eac", Cost),
    sum("dd02.estimate_at_completion_labor_units", "eac_work_qty", Hours),
    sum("dd02.estimate_to_complete", "etc", Cost),
    sum("dd02.estimate_to_complete_labor_units", "etc_work_qty", Hours),
    sum("dd02.planned_value_cost", "bcws", Cost),
    sum("dd02.planned_value_cost_eps", "bcws", Cost),
    sum("dd02.planned_value_labor_units_eps", "sched_work_qty", Hours),
    sum("current.planned_start", "target_start_date", DateTime),
    sum("current.planned_finish", "target_end_date", DateTime),
    sum("current.planned_duration", "target_drtn_hr_cnt", Hours),
    // Actual, planned and remaining cost and unit summaries.
    sum("dd03.actual_expense_cost", "act_expense_cost", Cost),
    sum("dd03.actual_labor_cost", "act_work_cost", Cost),
    sum("dd03.actual_labor_units", "act_work_qty", Hours),
    sum("dd03.actual_material_cost", "act_mat_cost", Cost),
    sum("dd03.actual_nonlabor_cost", "act_equip_cost", Cost),
    sum("dd03.actual_nonlabor_units", "act_equip_qty", Hours),
    sum("dd03.actual_total_cost_eps", "act_cost", Cost),
    sum("dd03.actual_this_period_labor_cost", "act_this_per_work_cost", Cost),
    sum("dd03.actual_this_period_labor_units", "act_this_per_work_qty", Hours),
    sum("dd03.actual_this_period_nonlabor_cost", "act_this_per_equip_cost", Cost),
    sum("dd03.actual_this_period_nonlabor_units", "act_this_per_equip_qty", Hours),
    sum("dd03.actual_this_period_material_cost", "act_this_per_mat_cost", Cost),
    sum("dd03.planned_expense_cost", "target_expense_cost", Cost),
    sum("dd03.planned_material_cost", "target_mat_cost", Cost),
    sum("dd03.planned_non_labor_cost", "target_equip_cost", Cost),
    sum("dd03.planned_non_labor_units", "target_equip_qty", Hours),
    sum("dd03.planned_nonlabor_units", "target_equip_qty", Hours),
    sum("dd03.planned_total_cost", "target_cost", Cost),
    sum("dd03.remaining_expense_cost_eps", "remain_expense_cost", Cost),
    sum("dd03.remaining_labor_cost_eps", "remain_work_cost", Cost),
    sum("dd03.remaining_labor_units_eps", "remain_work_qty", Hours),
    sum("dd03.remaining_material_cost_eps", "remain_mat_cost", Cost),
    sum("dd03.remaining_nonlabor_cost_eps", "remain_equip_cost", Cost),
    sum("dd03.remaining_nonlabor_units_eps", "remain_equip_qty", Hours),
    sum("dd03.remaining_total_cost", "remain_cost", Cost),
    // Activity counts.
    sum("dd06.actual_completed_activities", "complete_cnt", Count),
    sum("dd06.actual_in_progress_activities", "active_cnt", Count),
    sum("dd06.actual_not_started_activities", "notstarted_cnt", Count),
    sum("dd06.actual_not_started_activities_eps", "notstarted_cnt", Count),
    // Rows SAM's fixed D1 mapping reads.
    row("dd03.actual_regular_cost", Subject::Assignment, "TASKRSRC", "act_reg_cost", Cost),
    row("dd04.remaining_late_start_assignments", Subject::Assignment, "TASKRSRC", "rem_late_start_date", DateTime),
    row("dd04.remaining_late_finish_assignments", Subject::Assignment, "TASKRSRC", "rem_late_end_date", DateTime),
    row("dd09.planned_lag", Subject::Assignment, "TASKRSRC", "target_lag_drtn_hr_cnt", Hours),
    row("dd04.project_planned_start", Subject::Project, "PROJECT", "plan_start_date", DateTime),
    row("dd04.project_forecast_start", Subject::Project, "PROJECT", "fcst_start_date", DateTime),
];

fn row_key(table: &str) -> RowKey {
    match table {
        "TASKRSRC" => RowKey::Assignment,
        "TASK" => RowKey::Activity,
        "PROJECT" => RowKey::Project,
        _ => RowKey::WbsNode,
    }
}

/// Subjects that exist only in EPPM's web application, or have no output.
fn pending_reason(subject: Subject) -> &'static str {
    match subject {
        Subject::WorkflowTask
        | Subject::Workflow
        | Subject::Dashboard
        | Subject::View
        | Subject::DocumentReview
        | Subject::Exchange
        | Subject::Timesheet
        | Subject::User
        | Subject::ProjectAssignment
        | Subject::Module
        | Subject::IntegrationSettings
        | Subject::ReportSchedule
        | Subject::ServiceDefinition
        | Subject::ServiceRun
        | Subject::DirectoryUser
        | Subject::UserConnection
        | Subject::DataUsageItem
        | Subject::SystemPreferences
        | Subject::ProjectMembership => "Enterprise web subject: no such value is shown",
        _ => "no enterprise database column or export route is identified for this subject",
    }
}

/// The reference source of one field for one subject.
pub fn reference_source(field: &Field, subject: Subject) -> ReferenceSource {
    if let Some(stored) = STORED.iter().find(|s| s.field == field.id && s.subjects.contains(&subject)) {
        // Which columns SAM's database readers read is storage's list; a build without the local store has no readers.
        #[cfg(feature = "local-store")]
        let read = sam_storage::compat_source::d1_columns(stored.table)
.is_some_and(|columns| columns.contains(&stored.column));
        #[cfg(not(feature = "local-store"))]
        let read = false;
        if !read {
            return ReferenceSource::EvidencePending { reason: "the bound column is not read by SAM's D1 providers" };
        }
        return ReferenceSource::StoredColumn {
            table: stored.table,
            column: stored.column,
            compat_unit: stored.unit,
            row_key: row_key(stored.table),
        };
    }
    match CompatOutput::for_subject(subject) {
        Some(output) => ReferenceSource::CompatOutput { output, header: field.label, key_headers: output.key_headers() },
        None => ReferenceSource::EvidencePending { reason: pending_reason(subject) },
    }
}

pub fn source_map() -> SourceMap {
    let mut counts = BTreeMap::new();
    let fields = FIELDS
.iter()
.map(|field| FieldSources {
            id: field.id,
            label: field.label,
            unit: field.unit,
            selection: field.selection,
            subjects: field
.subjects
.iter()
.map(|&subject| {
                    let source = reference_source(field, subject);
                    *counts.entry(source.kind()).or_insert(0) += 1;
                    SubjectSource { subject, source }
                })
.collect(),
        })
.collect();
    SourceMap {
        schema: SOURCES_SCHEMA,
        catalogue_fields: FIELDS.len(),
        dd_catalogue_fields: FIELDS.iter().filter(|field| field.id.starts_with("dd")).count(),
        counts,
        unverified: UNVERIFIED,
        fields,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stored_binding_names_a_catalogue_field_and_a_read_column() {
        for stored in STORED {
            let field = super::super::catalog::field_by_id(stored.field)
.unwrap_or_else(|| panic!("{} is not in the catalogue", stored.field));
            assert!(
                stored.subjects.iter().any(|subject| field.subjects.contains(subject)),
                "{} applies to none of its bound subjects",
                stored.field
);
            let columns = sam_storage::compat_source::d1_columns(stored.table).unwrap();
            assert!(columns.contains(&stored.column), "{}.{} is not read", stored.table, stored.column);
        }
    }
}
