//! DD-09 project detail fields.

use super::catalog::{Selection, field};
use super::{Field, Metric::*, Rule::Current as now, Subject::*, Unit};

pub(super) const DD09_FIELDS: [Field; 26] = [
    field!(
        "dd09.detail_added_by",
        "Added By",
        &[Activity, Project, Resource, Risk],
        Text,
        Current,
        now(DetailAddedBy),
        unverified_description
),
    field!(
        "dd09.issue_applies_to_wbs",
        "Applies To (WBS)",
        &[Issue],
        Text,
        Current,
        now(IssueAppliesToWbs),
        unverified_description
),
    field!(
        "dd09.cbs",
        "CBS field",
        &[Activity, Assignment, Expense],
        Text,
        Current,
        now(Cbs),
        unverified_description
),
    field!(
        "dd09.change_number",
        "Change Number",
        &[BudgetChange],
        Text,
        Current,
        now(ChangeNumber),
        unverified_description
),
    field!(
        "dd09.contractor_name",
        "Contractor Name field",
        &[Project],
        Text,
        Current,
        now(ContractorName),
        unverified_description
),
    field!(
        "dd09.due",
        "Due",
        &[Activity],
        DateTime,
        Current,
        now(MilestoneDue),
        unverified_description
),
    field!(
        "dd09.last_leveled",
        "Last Leveled",
        &[Project],
        DateTime,
        Current,
        now(LastLeveled),
        unverified_description
),
    field!(
        "dd09.detail_last_modified_by",
        "Last Modified By",
        &[Activity, Project, Resource, Risk],
        Text,
        Current,
        now(DetailLastModifiedBy),
        unverified_description
),
    field!(
        "dd09.last_scheduled",
        "Last Scheduled",
        &[Project],
        DateTime,
        Current,
        now(LastScheduled),
        unverified_description
),
    field!(
        "dd09.milestones_with_invalid_relationships",
        "Milestones with Invalid Relationships",
        &[Project],
        TextList,
        Current,
        now(MilestonesWithInvalidRelationships),
        unverified_description
),
    field!(
        "dd09.on_driving_path",
        "On Driving Path",
        &[Activity],
        Boolean,
        Current,
        now(OnDrivingPath),
        unverified_description
),
    field!(
        "dd09.pending_percent_complete",
        "Pending % Complete",
        &[Assignment],
        Percent,
        Current,
        now(PendingPercentComplete),
        unverified_description
),
    field!(
        "dd09.planned_lag",
        "Planned Lag",
        &[Assignment],
        WorkingMinutes,
        Current,
        now(PlannedLag),
        unverified_description
),
    field!(
        "dd09.project_leveling_priority",
        "Project Leveling Priority",
        &[Project],
        Count,
        Current,
        now(ProjectLevelingPriority),
        unverified_description
),
    field!(
        "dd09.project_owner",
        "Project Owner",
        &[Project],
        Text,
        Current,
        now(ProjectOwner),
        unverified_description
),
    field!(
        "dd09.schedule_id",
        "Schedule ID",
        &[ReportSchedule],
        Text,
        Current,
        now(ScheduleId),
        unverified_description
),
    field!(
        "dd09.scope_percent_complete",
        "Scope % Complete",
        &[Activity],
        Percent,
        Current,
        now(ScopePercentComplete),
        vendor_formula
),
    field!(
        "dd09.step_percent_complete",
        "Step % Complete",
        &[Step],
        Percent,
        Current,
        now(StepPercentComplete),
        unverified_description
),
    field!(
        "dd09.step_weight",
        "Step Weight",
        &[Step],
        Number,
        Current,
        now(StepWeight),
        unverified_description
),
    field!(
        "dd09.step_weight_percent",
        "Step Weight Percent",
        &[Step],
        Percent,
        Current,
        now(StepWeightPercent),
        vendor_formula
),
    field!(
        "dd09.steps_in_progress",
        "Steps In Progress",
        &[Activity],
        Count,
        Current,
        now(StepsInProgress),
        unverified_description
),
    field!(
        "dd09.task_status_completion",
        "Task Status - Completion",
        &[Activity],
        Text,
        Current,
        now(TaskStatusCompletion),
        unverified_description
),
    field!(
        "dd09.task_status_indicator",
        "Task Status - Indicator",
        &[Activity],
        Boolean,
        Current,
        now(TaskStatusIndicator),
        unverified_description
),
    field!(
        "dd09.total_links",
        "Total Links",
        &[Project],
        Count,
        Current,
        now(TotalLinks),
        unverified_description
),
    field!(
        "dd09.wbs_path",
        "WBS Path",
        &[Wbs],
        Text,
        Current,
        now(WbsPath),
        unverified_description
),
    field!(
        "dd09.work_package_name",
        "Work Package Name",
        &[Activity],
        Text,
        Current,
        now(WorkPackageName),
        unverified_description
),
];

use super::{Cell, Row, Subject, Values, amounts, date_duration_fields::date_time, row};
use sam_domain::{
    activity_details::Record,
    activity_steps,
    baselines::BaselineSlot,
    schedule::{Activity, Wbs},
    workspace::ProjectDocument,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn add_project(values: &mut Values, doc: &ProjectDocument, scoped: bool) {
    values.put(
        ProjectLevelingPriority,
        Some(Cell::Integer(i64::from(
            sam_domain::project_record::effective(doc).leveling_priority,
))),
);
    if !scoped {
        let id = &doc.input.project.id;
        let external = doc
.interproject_relationships
.iter()
.filter(|link| &link.predecessor.project == id || &link.successor.project == id)
.count();
        values.put(
            TotalLinks,
            i64::try_from(doc.input.relationships.len() + external)
.ok()
.map(Cell::Integer),
);
    }
}

pub(super) fn wbs_path(id: &str, nodes: &BTreeMap<&str, &Wbs>) -> Option<Cell> {
    let mut parts = Vec::new();
    let mut next = Some(id);
    while let Some(id) = next {
        let node = nodes.get(id)?;
        if parts.len() == nodes.len() {
            return None;
        }
        next = node.parent.as_deref();
        parts.push(next.and_then(|above| sam_domain::wbs::own_part(&node.id, above)).unwrap_or(&node.id));
    }
    parts.reverse();
    Some(Cell::Text(parts.join(".")))
}

/// Use qualified baseline dates when a Project baseline is assigned.
pub(super) fn milestone_due<'a>(
    activity: &Activity,
    plan_date: impl FnOnce(&str, &str) -> Option<&'a str>,
    use_project_baseline: bool,
) -> Option<Cell> {
    let (key, actual) = match activity.activity_type.as_str() {
        "start_milestone" => ("early_start_date", &activity.actual_start),
        "finish_milestone" => ("early_end_date", &activity.actual_finish),
        _ => return None,
    };
    if use_project_baseline || activity.status != "completed" {
        plan_date(&activity.id, key).map(|stamp| Cell::DateTime(stamp.into()))
    } else {
        actual
.as_deref()
.and_then(date_time)
.map(|stamp| Cell::DateTime(stamp.into()))
    }
}

pub(super) struct DrivingPaths<'a> {
    predecessors: BTreeMap<&'a str, Vec<&'a str>>,
    external_successors: BTreeSet<&'a str>,
}

impl<'a> DrivingPaths<'a> {
    pub(super) fn new(doc: &'a ProjectDocument) -> Self {
        let mut predecessors = BTreeMap::<_, Vec<_>>::new();
        for link in &doc.input.relationships {
            predecessors
.entry(link.successor.as_str())
.or_default()
.push(link.predecessor.as_str());
        }
        let id = &doc.input.project.id;
        let external_successors = doc
.interproject_relationships
.iter()
.filter(|link| &link.successor.project == id)
.map(|link| link.successor.activity.as_str())
.collect();
        Self {
            predecessors,
            external_successors,
        }
    }

    pub(super) fn cell(&self, id: &str, result: Option<&str>, scoped: bool) -> Option<Cell> {
        // Saved flag identities are per predecessor, so parallel relationships cannot
        // establish whether every individual relationship drives the successor.
        if scoped || self.external_successors.contains(id) {
            return None;
        }
        let driving = sam_engine::compat::driving_flag::driving_predecessors(result?);
        let predecessors = self.predecessors.get(id).map_or(&[][..], Vec::as_slice);
        let unique: BTreeSet<_> = predecessors.iter().copied().collect();
        (unique.len() == predecessors.len()).then(|| {
            Cell::Boolean(!unique.is_empty() && unique.iter().all(|p| driving.contains(p)))
        })
    }
}

struct Step {
    id: String,
    weight: u32,
    percent: String,
    in_progress: bool,
}

pub(super) struct Steps(BTreeMap<String, Vec<Step>>);

impl Steps {
    pub(super) fn read(doc: &ProjectDocument, details: &[Record]) -> Option<Self> {
        let mut grouped = BTreeMap::<_, Vec<_>>::new();
        // The existing SAM weighted checklist assigns each legacy step weight one.
        for step in activity_steps::edit_document(doc).ok()? {
            grouped.entry(step.activity_id).or_default().push(Step {
                id: step.id,
                weight: 1,
                percent: if step.completed { "100" } else { "0" }.into(),
                in_progress: false,
            });
        }
        for record in details {
            if let Record::Step {
                activity_id,
                id,
                weight,
                completed,
                percent_complete,
..
            } = record
            {
                let percent = percent_complete
.clone()
.unwrap_or_else(|| if *completed { "100" } else { "0" }.into());
                let in_progress = !completed
                    && sam_domain::costs::decimal(&percent).is_ok_and(|(amount, _)| amount > 0);
                grouped.entry(activity_id.clone()).or_default().push(Step {
                    id: id.clone(),
                    weight: *weight,
                    percent,
                    in_progress,
                });
            }
        }
        Some(Self(grouped))
    }

    pub(super) fn add_for_activity(
        &self,
        values: &mut Values,
        rows: &mut Vec<Row>,
        activity: &str,
        slot: BaselineSlot,
) {
        let steps = self.0.get(activity).map_or(&[][..], Vec::as_slice);
        let total_weight = steps
.iter()
.map(|step| u64::from(step.weight))
.sum::<u64>()
.to_string();
        let in_progress = steps.iter().filter(|step| step.in_progress).count();
        values.put(
            StepsInProgress,
            i64::try_from(in_progress).ok().map(Cell::Integer),
);
        for step in steps {
            let mut details = Values::default();
            let weight = step.weight.to_string();
            details.put(StepPercentComplete, Some(Cell::Exact(step.percent.clone())));
            details.put(
                StepWeightPercent,
                amounts::ratio(&weight, &total_weight, 100).map(Cell::Exact),
);
            details.put(StepWeight, Some(Cell::Exact(weight)));
            let mut row = row(Subject::Step, &step.id, Some(activity), None, Some(details));
            row.resolve_fields(slot, None, false);
            rows.push(row);
        }
    }
}
