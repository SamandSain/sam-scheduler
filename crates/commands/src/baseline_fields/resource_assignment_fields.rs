//! DD-05 values from the project resource directory, assignment and usage models.

use super::catalog::{Selection, field};
use super::{Cell, Field, Metric::*, Rule::Current as now, Subject, Subject::*, Unit, Values};

const PROJECT_ASSIGNMENT: &[Subject] = &[ProjectAssignment];
const ASSIGNMENT: &[Subject] = &[Assignment];
const USER: &[Subject] = &[User];
const ACTIVITY: &[Subject] = &[Activity];
const RESOURCE: &[Subject] = &[Resource];
const PROJECT: &[Subject] = &[Project];
const WORKFLOW_TASK: &[Subject] = &[WorkflowTask];
const ROLE: &[Subject] = &[Role];

pub(super) const DD05_FIELDS: [Field; 18] = [
    field!(
        "dd05.allocation_percent",
        "% Allocation",
        PROJECT_ASSIGNMENT,
        Percent,
        Current,
        now(AllocationPercent),
        unverified_description
),
    field!(
        "dd05.assigned_by",
        "Assigned By",
        ASSIGNMENT,
        Text,
        Current,
        now(AssignedBy),
        unverified_description
),
    field!(
        "dd05.assignment_percent_complete",
        "Assignment % Complete",
        ASSIGNMENT,
        Percent,
        Current,
        now(AssignmentPercentComplete),
        vendor_formula
),
    field!(
        "dd05.associated_resource",
        "Associated Resource",
        USER,
        Text,
        Current,
        now(AssociatedResource),
        unverified_description
),
    field!(
        "dd05.code_assignment",
        "Code Assignment",
        ACTIVITY,
        TextList,
        Current,
        now(CodeAssignment),
        unverified_description
),
    field!(
        "dd05.integrated_resource",
        "Integrated Resource",
        RESOURCE,
        Text,
        Current,
        now(IntegratedResource),
        unverified_description
),
    field!(
        "dd05.max_overallocation_percent",
        "Maximum Percent to Over Allocate Resources",
        PROJECT,
        Percent,
        Current,
        now(MaxOverallocationPercent),
        unverified_description
),
    field!(
        "dd05.original_assignee",
        "Original Assignee",
        WORKFLOW_TASK,
        Text,
        Current,
        now(OriginalAssignee),
        unverified_description
),
    field!(
        "dd05.overallocated_resource",
        "Overallocated Resource",
        RESOURCE,
        Text,
        Current,
        now(OverallocatedResource),
        unverified_description
),
    field!(
        "dd05.resource_curve",
        "Resource Curve",
        ASSIGNMENT,
        Text,
        Current,
        now(ResourceCurve),
        unverified_description
),
    field!(
        "dd05.resource_id_name",
        "Resource ID Name",
        RESOURCE,
        Text,
        Current,
        now(ResourceIdName),
        unverified_description
),
    field!(
        "dd05.resource_teams",
        "Resource Teams",
        RESOURCE,
        TextList,
        Current,
        now(ResourceTeams),
        unverified_description
),
    field!(
        "dd05.resource_ids",
        "Resources IDs",
        ACTIVITY,
        TextList,
        Current,
        now(ActivityResourceIds),
        unverified_description
),
    field!(
        "dd05.responsible_resource",
        "Responsible Resource",
        ACTIVITY,
        Text,
        Current,
        now(ResponsibleResource),
        unverified_description
),
    field!(
        "dd05.role_id_name",
        "Role ID Name",
        ROLE,
        Text,
        Current,
        now(RoleIdName),
        unverified_description
),
    field!(
        "dd05.role_on_project",
        "Role on Project",
        RESOURCE,
        TextList,
        Current,
        now(RoleOnProject),
        unverified_description
),
    field!(
        "dd05.role_teams",
        "Role Teams",
        ROLE,
        TextList,
        Current,
        now(RoleTeams),
        unverified_description
),
    field!(
        "dd05.resource_unit_of_measure",
        "Unit of Measure (Resources)",
        RESOURCE,
        Text,
        Current,
        now(ResourceUnitOfMeasure),
        unverified_description
),
];

use sam_domain::{
    activity_codes,
    assignments::ResourceAssignment,
    costs,
    resource_details::Record,
    resource_distribution::AssignmentDistribution,
    schedule::Activity,
    workspace::{LocalResource, ProjectDocument},
};
use std::collections::{BTreeMap, BTreeSet};

/// Read the local activity code dictionary and its reviewed assignments together.
pub(super) fn activity_codes(doc: &ProjectDocument) -> Option<BTreeMap<String, Vec<String>>> {
    let codes = activity_codes::edit_document(doc).ok()?;
    let names = codes
.iter()
.flat_map(|code| {
            code.values
.iter()
.map(|value| ((code.id.as_str(), value.id.as_str()), value.name.as_str()))
        })
.collect::<BTreeMap<_, _>>();
    let mut result: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for record in &doc.activity_code_assignments {
        let row = activity_codes::CodeAssignment::read(record).ok()?;
        let name = names.get(&(row.code_id.as_str(), row.value_id.as_str()))?;
        result
.entry(row.activity_id)
.or_default()
.push((*name).into());
    }
    for values in result.values_mut() {
        values.sort();
    }
    Some(result)
}

pub(super) fn assignment_percent(
    activity: &Activity,
    units: Option<(&str, &str)>,
    durations: Option<(&str, &str)>,
) -> Option<Cell> {
    let percent = match activity.percent_complete_type.as_str() {
        "physical" => sam_domain::percent_complete::activity_percent(activity)
.ok()
.flatten()?,
        "units" => {
            let (actual, remaining) = units?;
            if costs::decimal(actual).ok()?.0 == 0
                && matches!(activity.status.as_str(), "not_started" | "completed")
            {
                "0".into()
            } else {
                super::amounts::ratio(actual, &costs::sum(actual, remaining).ok()?, 100)?
            }
        }
        "duration" => {
            let (planned, remaining) = durations?;
            let elapsed = costs::difference(planned, remaining).ok()?;
            super::amounts::ratio(&elapsed, planned, 100)?
        }
        _ => return None,
    };
    Some(Cell::Exact(percent))
}

pub(super) fn add_assignment(
    values: &mut Values,
    activity: &Activity,
    assignment: &ResourceAssignment,
) {
    let curve = match &assignment.distribution {
        Some(AssignmentDistribution::Curve { curve_name, .. }) => {
            Some(Cell::Text(curve_name.clone()))
        }
        _ => None,
    };
    values.put(ResourceCurve, curve);
    let units = assignment
.actual_units_hours
.as_deref()
.map(|actual| (actual, assignment.remaining_units_hours.as_str()));
    // The local engine spans task-dependent hourly assignments over the activity's
    // duration inputs. Resource-dependent assignments use separate calendars and dates.
    let durations = (activity.activity_type == "task_dependent").then(|| {
        let planned = activity.duration_hours;
        let remaining = if activity.status == "completed" {
            0
        } else {
            activity
.remaining_duration_hours
.unwrap_or(planned)
.minutes()
        };
        (planned.minutes().to_string(), remaining.to_string())
    });
    values.put(
        AssignmentPercentComplete,
        assignment_percent(
            activity,
            units,
            durations.as_ref().map(|(p, r)| (p.as_str(), r.as_str())),
),
);
}

/// Index the resource-side fields once, using links for this project. A qualification or
/// a role-only demand does not mean a resource is staffed on that role.
#[derive(Default)]
pub(super) struct ResourceFields<'a> {
    units: BTreeMap<&'a str, &'a str>,
    roles: BTreeMap<&'a str, BTreeSet<&'a str>>,
    known_details: bool,
    overloaded: BTreeSet<String>,
}

impl<'a> ResourceFields<'a> {
    pub(super) fn new(
        doc: &ProjectDocument,
        details: Option<&'a [Record]>,
        has_schedule: bool,
) -> Self {
        let mut fields = Self {
            known_details: details.is_some(),
..Self::default()
        };
        for record in details.into_iter().flatten() {
            match record {
                Record::Material {
                    resource_id,
                    base_unit,
..
                } => {
                    fields.units.insert(resource_id, base_unit);
                }
                Record::RoleAssignment {
                    resource_id,
                    role_id,
..
                } => {
                    fields.roles.entry(resource_id).or_default().insert(role_id);
                }
                _ => {}
            }
        }
        if has_schedule
            && doc.resource_directory.iter().any(|resource| {
                resource.capacity_units_per_hour.is_some()
                    || !resource.dated_capacities.is_empty()
                    || resource
.dated_prices
.iter()
.any(|rate| rate.max_units_per_hour.is_some())
            })
            && let Ok(usage) = crate::resource_usage(doc)
        {
            fields.overloaded = usage
.resources
.into_iter()
.filter(|resource| {
                    resource.intervals.iter().any(|interval| {
                        // Usage rates can be exact rational strings as well as decimals.
                        interval
.overload_units_per_hour
.as_deref()
.is_some_and(|overload| {
                                let numerator =
                                    overload.split_once('/').map_or(overload, |(n, _)| n);
                                costs::decimal(numerator).is_ok_and(|(n, _)| n > 0)
                            })
                    })
                })
.map(|resource| resource.resource_id)
.collect();
        }
        fields
    }

    pub(super) fn add(&self, values: &mut Values, resource: &LocalResource) {
        values.put(ResourceIdName, Some(identity(&resource.id, &resource.name)));
        values.put(
            ResourceUnitOfMeasure,
            self.units
.get(resource.id.as_str())
.map(|unit| Cell::Text((*unit).into())),
);
        values.put(
            RoleOnProject,
            self.known_details.then(|| {
                Cell::TextList(
                    self.roles
.get(resource.id.as_str())
.into_iter()
.flatten()
.map(|id| (*id).into())
.collect(),
)
            }),
);
        values.put(
            OverallocatedResource,
            self.overloaded
.contains(&resource.id)
.then(|| Cell::Text(resource.name.clone())),
);
    }
}

pub(super) fn identity(id: &str, name: &str) -> Cell {
    Cell::Text(format!("{id} - {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_percent_uses_its_own_units_and_required_operands() {
        let mut activity: Activity = serde_json::from_value(serde_json::json!({
            "id": "A", "wbs": "ROOT", "type": "task_dependent",
            "calendar": "STANDARD", "duration_hours": 8, "remaining_duration_hours": 2,
            "percent_complete_type": "units", "status": "in_progress", "duration_type": "fixed_duration",
            "actual_start": "2025-01-06 08:00", "actual_finish": null,
            "constraints": [], "resources": []
        })).unwrap();
        assert!(
            matches!(assignment_percent(&activity, Some(("2.5", "7.5")), None),
            Some(Cell::Exact(value)) if value == "25")
);
        assert!(assignment_percent(&activity, None, None).is_none());
        assert!(assignment_percent(&activity, Some(("0", "0")), None).is_none());
        activity.status = "completed".into();
        assert!(
            matches!(assignment_percent(&activity, Some(("0", "0")), None),
            Some(Cell::Exact(value)) if value == "0")
);
        activity.percent_complete_type = "physical".into();
        assert!(matches!(assignment_percent(&activity, None, None),
            Some(Cell::Exact(value)) if value == "0"));
        activity.physical_percent_complete = Some("42".into());
        assert!(matches!(assignment_percent(&activity, None, None),
            Some(Cell::Exact(value)) if value == "42"));
        activity.percent_complete_type = "duration".into();
        assert!(assignment_percent(&activity, None, Some(("0", "0"))).is_none());
        assert!(
            matches!(assignment_percent(&activity, None, Some(("8", "2"))),
            Some(Cell::Exact(value)) if value == "75")
);
    }
}
