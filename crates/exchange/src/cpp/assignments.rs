use super::{Input, Row, day, mapping, number};
use sam_domain::{
    assignments::{self, ResourceAssignment, ResourceCalculation},
    costs::{self, AssignmentCosts, Money},
    cpp::{Field, Mapping, Template, element_of_cost},
    resource_details::{self, Record},
    subject_udf::Subject,
    workspace::{ProjectDocument, ResourceType},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

#[derive(Clone)]
pub(super) struct Assignment {
    pub(super) task: String,
    pub(super) resource: Option<String>,
    resource_name: Option<String>,
    role: Option<String>,
    role_name: Option<String>,
    pub(super) resource_type: String,
    pub(super) calendar: String,
    unit: String,
    eoc: String,
    start: String,
    finish: String,
    // Planned, actual, remaining cost, then planned, actual, remaining units.
    pub(super) amounts: [Option<String>; 6],
    pub(super) lags: [Option<i64>; 2],
}

impl Assignment {
    pub(super) fn encode(&self) -> Result<Row, String> {
        let mut row = Row::from_iter([
            ("resource_ID".into(), json!(self.resource)),
            ("resource_name".into(), json!(self.resource_name)),
            ("role_ID".into(), json!(self.role)),
            ("role_Name".into(), json!(self.role_name)),
            ("type".into(), json!(self.resource_type)),
            ("calendar_name".into(), json!(self.calendar)),
            ("UOM".into(), json!(self.unit)),
            ("EOC".into(), json!(self.eoc)),
            ("start_date".into(), json!(day(&self.start)?)),
            ("finish_date".into(), json!(day(&self.finish)?)),
        ]);
        for (key, value) in [
            "budget_dollars",
            "actual_dollars",
            "remaining_dollars",
            "budget_units",
            "actual_units",
            "remaining_units",
        ]
.into_iter()
.zip(&self.amounts)
        {
            row.insert(
                key.into(),
                value
.as_deref()
.map(number)
.transpose()?
.unwrap_or(Value::Null),
);
        }
        Ok(row)
    }
}

pub(super) struct Group {
    pub(super) assignment: Assignment,
    pub(super) count: usize,
}

pub(super) fn group(rows: Vec<Assignment>) -> Result<Vec<Group>, String> {
    let mut groups = BTreeMap::new();
    for mut row in rows {
        if row.resource.is_none() && row.role.is_none() {
            return Err(format!(
                "CPP assignment on {} lacks both a resource and a role",
                row.task
));
        }
        element_of_cost(&row.eoc)?;
        if row.finish < row.start {
            return Err(format!(
                "CPP assignment on {} finishes before its start",
                row.task
));
        }
        let key = (row.task.clone(), row.resource.clone(), row.role.clone());
        if row.resource.is_none() {
            row.amounts = std::array::from_fn(|_| Some("0".into()));
        }
        match groups.entry(key) {
            Entry::Vacant(entry) => {
                entry.insert(Group {
                    assignment: row,
                    count: 1,
                });
            }
            Entry::Occupied(mut entry) => {
                let group = entry.get_mut();
                let to = &mut group.assignment;
                if row.eoc != to.eoc {
                    return Err(format!(
                        "Invalid CPP Element of Cost mapping for duplicate assignments on {} ({:?}/{:?})",
                        row.task, row.resource, row.role
));
                }
                if row.unit != to.unit
                    || row.calendar != to.calendar
                    || row.resource_type != to.resource_type
                {
                    return Err(format!(
                        "CPP duplicate assignments on {} disagree on units, calendar or resource type",
                        row.task
));
                }
                to.start = row.start.min(std::mem::take(&mut to.start));
                to.finish = row.finish.max(std::mem::take(&mut to.finish));
                for (sum, amount) in to.amounts.iter_mut().zip(row.amounts) {
                    *sum = match (sum.as_deref(), amount.as_deref()) {
                        (Some(a), Some(b)) => Some(add(a, b)?),
                        _ => None,
                    };
                }
                for (max, lag) in to.lags.iter_mut().zip(row.lags) {
                    *max = (*max).max(lag);
                }
                group.count += 1;
            }
        }
    }
    Ok(groups.into_values().collect())
}

fn add(a: &str, b: &str) -> Result<String, String> {
    let a = a.strip_prefix('+').unwrap_or(a);
    let b = b.strip_prefix('+').unwrap_or(b);
    match (a.strip_prefix('-'), b.strip_prefix('-')) {
        (Some(a), Some(b)) => Ok(format!("-{}", costs::sum(a, b)?)),
        (Some(a), None) => costs::difference(b, a),
        (None, Some(b)) => costs::difference(a, b),
        (None, None) => costs::sum(a, b),
    }
}

struct Eoc<'a> {
    mapping: Option<&'a Mapping>,
    values: BTreeMap<String, String>,
}
impl<'a> Eoc<'a> {
    fn new(doc: &ProjectDocument, template: &'a Template) -> Result<Self, String> {
        let mapping = template.fields.get(&Field::Eoc);
        let values = match mapping {
            Some(Mapping::ResourceCode { id }) => mapping::resource_codes(doc, id, false)?,
            Some(Mapping::AssignmentCode { id }) => mapping::resource_codes(doc, id, true)?,
            Some(Mapping::ResourceUdf { id }) => {
                mapping::subject_values(doc, Subject::Resource, id)?
            }
            Some(Mapping::AssignmentUdf { id }) => {
                mapping::subject_values(doc, Subject::Assignment, id)?
            }
            _ => BTreeMap::new(),
        };
        Ok(Self { mapping, values })
    }

    fn value(&self, task: &str, resource: Option<&str>) -> Result<String, String> {
        let value = match self.mapping {
            Some(Mapping::Constant { value }) => Some(value),
            Some(Mapping::ResourceCode { .. } | Mapping::ResourceUdf { .. }) => {
                resource.and_then(|id| self.values.get(id))
            }
            Some(Mapping::AssignmentCode { .. } | Mapping::AssignmentUdf { .. }) => resource
.and_then(|id| {
                    self.values
.get(&sam_domain::assignment_codes::key(task, id))
                }),
            _ => None,
        }
.ok_or_else(|| format!("CPP assignment on {task} requires a mapped Element of Cost"))?;
        element_of_cost(value)?;
        Ok(value.clone())
    }
}

pub(super) fn project(input: &Input<'_>, template: &Template) -> Result<Vec<Assignment>, String> {
    let doc = input.document;
    if let Some(source) = &doc.source_xer {
        let (xer, project) = crate::retained_project(source, Some(&doc.input.project.id))?;
        if let Some(table) = xer
.table("TASKRSRC")
.ok()
.filter(|table| !table.rows.is_empty())
        {
            if doc.input.activities.iter().any(|a| !a.resources.is_empty())
                || !doc.resource_details.is_empty()
            {
                return Err("CPP cannot reconcile retained and local resource assignments".into());
            }
            return source_assignments(doc, &xer, table, &project, template, input.calculation);
        }
    }
    local_assignments(input, template)
}

fn local_assignments(input: &Input<'_>, template: &Template) -> Result<Vec<Assignment>, String> {
    let doc = input.document;
    let details = resource_details::read(doc)?;
    let eoc = Eoc::new(doc, template)?;
    let directory: BTreeMap<_, _> = doc
.resource_directory
.iter()
.map(|r| (r.id.as_str(), r))
.collect();
    let roles: BTreeMap<_, _> = details
.iter()
.filter_map(|record| match record {
            Record::Role { id, name, .. } => Some((id.as_str(), name.as_str())),
            _ => None,
        })
.collect();
    let role_links: BTreeMap<_, _> = details
.iter()
.filter_map(|record| match record {
            Record::RoleAssignment {
                activity_id,
                role_id,
                resource_id,
..
            } => Some((
                (activity_id.as_str(), resource_id.as_str()),
                role_id.as_str(),
)),
            _ => None,
        })
.collect();
    let calculation: BTreeMap<_, _> = input
.calculation
.activities
.iter()
.filter(|r| r.key.project == doc.input.project.id)
.map(|r| (r.key.activity.as_str(), r))
.collect();
    let material: BTreeMap<_, _> = details
.iter()
.filter_map(|r| match r {
            Record::Material {
                resource_id,
                base_unit,
                price_per_base_unit,
..
            } => Some((
                resource_id.as_str(),
                (base_unit.as_str(), price_per_base_unit.as_ref()),
)),
            _ => None,
        })
.collect();
    let mut rows = Vec::new();
    for activity in &doc.input.activities {
        let result = calculation
.get(activity.id.as_str())
.ok_or("Missing CPP activity calculation")?;
        let results: Vec<ResourceCalculation> = result
.values
.get(assignments::RESULT_FIELD)
.map(|v| serde_json::from_str(v).map_err(|e| e.to_string()))
.transpose()?
.unwrap_or_default();
        let cost_rows: Vec<AssignmentCosts> = result
.values
.get(costs::RESULT_FIELD)
.map(|v| serde_json::from_str(v).map_err(|e| e.to_string()))
.transpose()?
.unwrap_or_default();
        for value in &activity.resources {
            let a = ResourceAssignment::read(value)?;
            let resource = directory
.get(a.resource_id.as_str())
.ok_or("Missing CPP assignment resource")?;
            let window = results
.iter()
.find(|record| record.resource_id == a.resource_id)
.ok_or_else(|| {
                    format!(
                        "CPP assignment {}/{} has no saved assignment dates",
                        activity.id, resource.id
)
                })?;
            let role = role_links
.get(&(activity.id.as_str(), resource.id.as_str()))
.copied();
            let costs = cost_rows.iter().find(|r| r.resource_id == a.resource_id);
            rows.push(Assignment {
                task: activity.id.clone(),
                resource: Some(resource.id.clone()),
                resource_name: Some(resource.name.clone()),
                role: role.map(str::to_owned),
                role_name: role.map(|id| roles[id].to_owned()),
                resource_type: resource.resource_type.label().to_lowercase(),
                calendar: resource
.calendar_id
.clone()
.unwrap_or_else(|| activity.calendar.clone()),
                unit: "h".into(),
                eoc: eoc.value(&activity.id, Some(&resource.id))?,
                start: window.start.clone(),
                finish: window.finish.clone(),
                amounts: [
                    dollars(costs.and_then(|c| c.planned.as_ref()))?,
                    dollars(
                        costs
.and_then(|c| c.actual.as_ref())
.or(a.actual_cost.as_ref()),
)?,
                    dollars(costs.and_then(|c| c.remaining.as_ref()))?,
                    Some(a.planned_units_hours),
                    a.actual_units_hours,
                    Some(a.remaining_units_hours),
                ],
                lags: [None, None],
            });
        }
    }
    for record in &details {
        match record {
            Record::RoleDemand {
                activity_id,
                role_id,
..
            } => {
                let activity = doc
.input
.activities
.iter()
.find(|a| a.id == *activity_id)
.ok_or("Missing CPP role activity")?;
                let (start, finish) = activity_window(calculation[activity_id.as_str()])?;
                rows.push(Assignment {
                    task: activity_id.clone(),
                    resource: None,
                    resource_name: None,
                    role: Some(role_id.clone()),
                    role_name: Some(roles[role_id.as_str()].into()),
                    resource_type: "labor".into(),
                    calendar: activity.calendar.clone(),
                    unit: "h".into(),
                    eoc: eoc.value(activity_id, None)?,
                    start,
                    finish,
                    amounts: Default::default(),
                    lags: [None, None],
                });
            }
            Record::MaterialAssignment {
                activity_id,
                resource_id,
                unit,
                planned,
                actual,
                remaining,
            } => {
                let activity = doc
.input
.activities
.iter()
.find(|a| a.id == *activity_id)
.ok_or("Missing CPP material activity")?;
                let resource = directory
.get(resource_id.as_str())
.ok_or("Missing CPP material resource")?;
                let (start, finish) = activity_window(calculation[activity_id.as_str()])?;
                let (base, price) = material
.get(resource_id.as_str())
.copied()
.ok_or("Missing CPP material definition")?;
                let price = if base == unit
                    && !details.iter().any(|row| {
                        matches!(row,
                            Record::MaterialPrices { resource_id: id, .. } if id == resource_id
)
                    }) {
                    dollars(price)?
                } else {
                    None
                };
                let amount = |units: &str| {
                    price
.as_deref()
.map(|price| costs::product(units, price))
.transpose()
                };
                rows.push(Assignment {
                    task: activity_id.clone(),
                    resource: Some(resource_id.clone()),
                    resource_name: Some(resource.name.clone()),
                    role: None,
                    role_name: None,
                    resource_type: ResourceType::Material.label().to_lowercase(),
                    calendar: resource
.calendar_id
.clone()
.unwrap_or_else(|| activity.calendar.clone()),
                    unit: unit.clone(),
                    eoc: eoc.value(activity_id, Some(resource_id))?,
                    start,
                    finish,
                    amounts: [
                        amount(planned)?,
                        amount(actual)?,
                        amount(remaining)?,
                        Some(planned.clone()),
                        Some(actual.clone()),
                        Some(remaining.clone()),
                    ],
                    lags: [None, None],
                });
            }
            _ => {}
        }
    }
    Ok(rows)
}

fn dollars(amount: Option<&Money>) -> Result<Option<String>, String> {
    amount
.map(|a| {
            if a.currency != "USD" {
                return Err(format!(
                    "CPP dollar columns require USD amounts, found {}",
                    a.currency
));
            }
            Ok(a.amount.clone())
        })
.transpose()
}

fn activity_window(row: &sam_domain::ActivityResult) -> Result<(String, String), String> {
    let get = |k| {
        row.values
.get(k)
.filter(|v| !v.is_empty())
.cloned()
.ok_or("Missing CPP activity dates")
    };
    Ok((get("early_start_date")?, get("early_end_date")?))
}

fn value<'a>(table: &crate::Table, row: &'a [String], key: &str) -> Option<&'a str> {
    table
.field(key)
.ok()
.map(|i| row[i].as_str())
.filter(|s| !s.is_empty())
}

fn index<'a>(
    table: &'a crate::Table,
    field: &str,
) -> Result<BTreeMap<&'a str, &'a [String]>, String> {
    let field = table.field(field)?;
    let mut result = BTreeMap::new();
    for row in &table.rows {
        if row[field].is_empty() || result.insert(row[field].as_str(), row.as_slice()).is_some() {
            return Err(format!(
                "CPP source {} has a missing or repeated key",
                table.name
));
        }
    }
    Ok(result)
}

fn source_assignments(
    doc: &ProjectDocument,
    xer: &crate::XerDocument,
    table: &crate::Table,
    project: &str,
    template: &Template,
    calculation: &sam_domain::workspace::CalculatedSchedule,
) -> Result<Vec<Assignment>, String> {
    let calculated: BTreeMap<&str, &sam_domain::ActivityResult> = calculation.activities.iter()
.filter(|r| r.key.project == doc.input.project.id).map(|r| (r.key.activity.as_str(), r)).collect();
    let task_table = xer.table("TASK")?;
    let tasks = index(task_table, "task_id")?;
    let resource_table = xer.table("RSRC").ok();
    let resources = resource_table
.map(|t| index(t, "rsrc_id"))
.transpose()?
.unwrap_or_default();
    let role_table = xer.table("ROLES").ok();
    let roles = role_table
.map(|t| index(t, "role_id"))
.transpose()?
.unwrap_or_default();
    let units_table = xer.table("UMEASURE").ok();
    let units = units_table
.map(|t| index(t, "unit_id"))
.transpose()?
.unwrap_or_default();
    let mapping = template.fields.get(&Field::Eoc);
    let raw_udf = match mapping {
        Some(Mapping::ResourceUdf { id }) => id.strip_prefix("xer:").map(|id| (id, "RSRC")),
        Some(Mapping::AssignmentUdf { id }) => id.strip_prefix("xer:").map(|id| (id, "TASKRSRC")),
        _ => None,
    };
    let eoc = raw_udf
.is_none()
.then(|| Eoc::new(doc, template))
.transpose()?;
    let values = raw_udf
.map(|(id, table)| source_eoc_values(xer, project, id, table))
.transpose()?;
    let mut seen = BTreeSet::new();
    let mut resource_ids = BTreeMap::new();
    let mut role_ids = BTreeMap::new();
    let mut activity_codes = BTreeMap::new();
    for activity in &doc.input.activities {
        let code = doc
.activity_source_codes
.get(&activity.id)
.unwrap_or(&activity.id);
        if activity_codes.insert(code.as_str(), activity).is_some() {
            return Err("CPP source activity IDs are ambiguous".into());
        }
    }
    let mut output = vec![];
    for row in &table.rows {
        let get = |key| value(table, row, key);
        if get("proj_id") != Some(project) {
            return Err("CPP source assignment belongs to a different or missing project".into());
        }
        let assignment = get("taskrsrc_id").ok_or("Missing retained CPP assignment identity")?;
        if !seen.insert(assignment) {
            return Err("Repeated retained CPP assignment identity".into());
        }
        let task = get("task_id")
.and_then(|id| tasks.get(id))
.and_then(|row| value(task_table, row, "task_code"))
.ok_or("CPP assignment references a missing source task")?;
        let activity = activity_codes
.get(task)
.ok_or_else(|| format!("CPP assignment cannot resolve source activity {task}"))?;
        let resolve = |id: &str,
                       rows: &BTreeMap<&str, &[String]>,
                       table: Option<&crate::Table>,
                       short,
                       long| {
            let row = rows
.get(id)
.ok_or_else(|| format!("CPP assignment references a missing identity {id}"))?;
            let table = table.ok_or("CPP assignment lacks its source dictionary")?;
            let code =
                value(table, row, short).ok_or("CPP source identity lacks a user-facing ID")?;
            let name = value(table, row, long).ok_or("CPP source identity lacks a name")?;
            Ok::<_, String>((code.to_owned(), name.to_owned()))
        };
        let resource = get("rsrc_id")
.map(|id| {
                resolve(
                    id,
                    &resources,
                    resource_table,
                    "rsrc_short_name",
                    "rsrc_name",
)
            })
.transpose()?;
        let role = get("role_id")
.map(|id| resolve(id, &roles, role_table, "role_short_name", "role_name"))
.transpose()?;
        for (record, id, identities) in [
            (&resource, get("rsrc_id"), &mut resource_ids),
            (&role, get("role_id"), &mut role_ids),
        ] {
            if let (Some((code, _)), Some(id)) = (record, id) {
                if identities
.insert(code.clone(), id)
.is_some_and(|prior| prior != id)
                {
                    return Err(format!(
                        "CPP source has an ambiguous resource or role ID {code}"
));
                }
            }
        }
        let raw_resource = get("rsrc_id")
.and_then(|id| resources.get(id))
.zip(resource_table);
        let resource_type = match get("rsrc_type")
.or_else(|| raw_resource.and_then(|(r, t)| value(t, r, "rsrc_type")))
        {
            Some("RT_Labor") | None if resource.is_none() => "labor",
            Some("RT_Labor") => "labor",
            Some("RT_Nonlabor" | "RT_Equip") => "nonlabor",
            Some("RT_Mat") => "material",
            other => return Err(format!("Unknown CPP resource type {other:?}")),
        };
        let raw_cal = raw_resource.and_then(|(r, t)| value(t, r, "clndr_id"));
        let calendar = match raw_cal {
            Some(id) => {
                // r19: an imported calendar is "Calendar <ID>: <name>" (bc297007c); the wording sweep left this prefix as "Source calendar".
                let prefix = format!("Calendar {id}: ");
                doc.input
.calendars()
.find(|c| c.id.starts_with(&prefix))
.ok_or_else(|| format!("Missing CPP resource calendar {id}"))?
.id
.clone()
            }
            None => activity.calendar.clone(),
        };
        let unit = if resource_type == "material" {
            match raw_resource.and_then(|(r, t)| value(t, r, "unit_id")) {
                Some(id) => units
.get(id)
.zip(units_table)
.and_then(|(r, t)| value(t, r, "unit_abbrev"))
.ok_or_else(|| format!("Unknown CPP material unit {id}"))?,
                None => "units",
            }
        } else {
            "h"
        };
        // An assignment the file gives no dates takes its activity's.
        let task_row = get("task_id").and_then(|id| tasks.get(id));
        let task_get = |key| task_row.and_then(|row| value(task_table, row, key));
        let start = get("act_start_date")
.or_else(|| get("restart_date"))
.or_else(|| get("target_start_date"))
.or_else(|| task_get("act_start_date"))
.or_else(|| task_get("restart_date"))
.or_else(|| task_get("target_start_date"))
.or_else(|| task_get("early_start_date"))
.map(str::to_owned)
.or_else(|| calculated.get(activity.id.as_str()).and_then(|r| r.values.get("early_start_date")).filter(|v| !v.is_empty()).cloned());
        let finish = get("act_end_date")
.or_else(|| get("reend_date"))
.or_else(|| get("target_end_date"))
.or_else(|| task_get("act_end_date"))
.or_else(|| task_get("reend_date"))
.or_else(|| task_get("target_end_date"))
.or_else(|| task_get("early_end_date"))
.map(str::to_owned)
            // Last, the activity's calculated finish (an In Progress activity the file gave no remaining dates).
.or_else(|| calculated.get(activity.id.as_str()).and_then(|r| r.values.get("early_end_date")).filter(|v| !v.is_empty()).cloned());
        let start =
            start.ok_or_else(|| format!("CPP source assignment {assignment} lacks a start"))?;
        let finish =
            finish.ok_or_else(|| format!("CPP source assignment {assignment} lacks a finish"))?;
        let amount = |key| get(key).map(str::to_owned);
        let lag = |key| {
            get(key)
.map(sam_domain::work_time::parse_minutes)
.transpose()
        };
        let actual = |regular, overtime| match (get(regular), get(overtime)) {
            (Some(a), Some(b)) => add(a, b).map(Some),
            (Some(v), None) | (None, Some(v)) => Ok(Some(v.into())),
            _ => Ok(None),
        };
        let element = if let Some(eoc) = &eoc {
            eoc.value(&activity.id, resource.as_ref().map(|r| r.0.as_str()))?
        } else {
            let identity = match raw_udf {
                Some((_, "RSRC")) => get("rsrc_id"),
                _ => Some(assignment),
            };
            identity
.and_then(|id| values.as_ref()?.get(id))
.cloned()
.ok_or_else(|| {
                    format!("CPP source assignment {assignment} lacks a mapped Element of Cost")
                })?
        };
        output.push(Assignment {
            task: activity.id.clone(),
            eoc: element,
            resource: resource.as_ref().map(|r| r.0.clone()),
            resource_name: resource.map(|r| r.1),
            role: role.as_ref().map(|r| r.0.clone()),
            role_name: role.map(|r| r.1),
            resource_type: resource_type.into(),
            calendar,
            unit: unit.into(),
            start: start.replace('T', " "),
            finish: finish.replace('T', " "),
            amounts: [
                amount("target_cost"),
                actual("act_reg_cost", "act_ot_cost")?,
                amount("remain_cost"),
                amount("target_qty"),
                actual("act_reg_qty", "act_ot_qty")?,
                amount("remain_qty"),
            ],
            lags: [lag("target_lag_drtn_hr_cnt")?, lag("relag_drtn_hr_cnt")?],
        });
    }
    Ok(output)
}

fn source_eoc_values(
    xer: &crate::XerDocument,
    project: &str,
    field: &str,
    subject: &str,
) -> Result<BTreeMap<String, String>, String> {
    let definitions = xer.table("UDFTYPE")?;
    let types = index(definitions, "udf_type_id")?;
    let definition = types.get(field).ok_or("Unknown retained CPP EOC field")?;
    if value(definitions, definition, "table_name") != Some(subject)
        || value(definitions, definition, "logical_data_type") != Some("FT_TEXT")
    {
        return Err(
            "The retained CPP EOC field must be a Text field on the selected subject".into(),
);
    }
    let table = xer.table("UDFVALUE")?;
    let mut values = BTreeMap::new();
    for row in &table.rows {
        if value(table, row, "udf_type_id") != Some(field) {
            continue;
        }
        if value(table, row, "proj_id").is_some_and(|owner| owner != project) {
            return Err("The retained CPP EOC value belongs to another project".into());
        }
        let key = value(table, row, "fk_id").ok_or("Missing retained CPP EOC subject ID")?;
        let text = value(table, row, "udf_text").unwrap_or_default();
        if values.insert(key.into(), text.into()).is_some() {
            return Err("Repeated retained CPP EOC field value".into());
        }
    }
    Ok(values)
}
