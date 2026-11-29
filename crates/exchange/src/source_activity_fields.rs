//! Read Activity UDF definitions and values from a retained project slice.
use crate::{Table, XerDocument, retained_project};
use sam_domain::workspace::XerSource;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityTextFields {
    pub source_project_id: String,
    pub definitions: Vec<TextDefinition>,
    pub values: Vec<TextValue>,
    pub other_definitions: usize,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TextDefinition {
    pub source_field_id: String,
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TextValue {
    pub source_task_id: String,
    pub source_activity_id: String,
    pub source_field_id: String,
    pub text: String,
}

#[derive(Serialize)]
pub struct RetainedActivityUdfs {
    source_project_id: String,
    definitions: Vec<UdfDefinition>,
    values: Vec<UdfValue>,
    other_definitions: usize,
}

#[derive(Serialize)]
struct UdfDefinition {
    source_field_id: String,
    name: String,
    source_data_type: String,
    source_attributes: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct UdfValue {
    source_task_id: String,
    source_activity_id: String,
    source_field_id: String,
    source_cells: BTreeMap<String, String>,
}

struct DefinedField<'a> {
    id: &'a str,
    subject: &'a str,
    data_type: &'a str,
    name: &'a str,
    row: &'a [String],
}

struct ActivityValue<'a> {
    field: &'a str,
    task: &'a str,
    activity: &'a str,
    cells: &'a [String],
}

pub fn read(source: &XerSource) -> Result<ActivityTextFields, String> {
    read_source(source, None)
}

pub fn read_for_project(source: &XerSource, project_code: &str) -> Result<ActivityTextFields, String> {
    read_source(source, Some(project_code))
}

fn read_source(source: &XerSource, project_code: Option<&str>) -> Result<ActivityTextFields, String> {
    let (xer, project_id) = retained_project(source, project_code)?;
    let defined = defined_fields(&xer)?;
    let mut report = ActivityTextFields {
        source_project_id: project_id.clone(),
..Default::default()
    };
    let mut text_ids = BTreeSet::new();
    for field in &defined {
        if field.subject == "TASK" && field.data_type == "FT_TEXT" {
            text_ids.insert(field.id);
            report.definitions.push(TextDefinition {
                source_field_id: field.id.into(),
                name: field.name.into(),
            });
        } else {
            report.other_definitions += 1;
        }
    }
    let values = value_table(&xer, &defined)?;
    let Some(values) = values.filter(|_| !text_ids.is_empty()) else {
        return Ok(report);
    };
    let text = values.field("udf_text")?;
    let other_columns: Vec<_> = ["udf_date", "udf_number", "udf_code_id"]
.into_iter()
.filter_map(|name| values.field(name).ok().map(|index| (name, index)))
.collect();
    for value in activity_values(&xer, &project_id, values, &text_ids)? {
        for &(column, index) in &other_columns {
            if !value.cells[index].is_empty() {
                return Err(format!(
                    "Activity Text UDFVALUE has data in {column} for {:?}/{:?}",
                    value.field, value.task,
));
            }
        }
        report.values.push(TextValue {
            source_task_id: value.task.into(),
            source_activity_id: value.activity.into(),
            source_field_id: value.field.into(),
            text: value.cells[text].clone(),
        });
    }
    Ok(report)
}

/// Report source cells as decoded text for review before mapping any UDF type.
pub fn read_activity_udfs(source: &XerSource, project_code: &str) -> Result<RetainedActivityUdfs, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    activity_udfs_from_tables(&xer, project_id)
}

pub(crate) fn activity_udfs_from_tables(xer: &XerDocument, project_id: String) -> Result<RetainedActivityUdfs, String> {
    if project_id.is_empty() {
        return Err("PROJECT lacks a source identity".into());
    }
    let defined = defined_fields(xer)?;
    let activity_ids: BTreeSet<_> = defined.iter().filter(|field| field.subject == "TASK")
.map(|field| field.id).collect();
    let mut report = RetainedActivityUdfs {
        source_project_id: project_id.clone(),
        definitions: Vec::new(),
        values: Vec::new(),
        other_definitions: defined.len() - activity_ids.len(),
    };
    if !activity_ids.is_empty() {
        let types = xer.table("UDFTYPE")?;
        for field in defined.iter().filter(|field| field.subject == "TASK") {
            if field.data_type.is_empty() {
                return Err(format!("Activity UDFTYPE {:?} lacks a source data type", field.id));
            }
            report.definitions.push(UdfDefinition {
                source_field_id: field.id.into(),
                name: field.name.into(),
                source_data_type: field.data_type.into(),
                source_attributes: populated_cells(types, field.row, &[
                    "udf_type_id", "table_name", "logical_data_type", "udf_type_label",
                ]),
            });
        }
    }
    if let Some(values) = value_table(xer, &defined)?.filter(|_| !activity_ids.is_empty()) {
        for value in activity_values(xer, &project_id, values, &activity_ids)? {
            report.values.push(UdfValue {
                source_task_id: value.task.into(),
                source_activity_id: value.activity.into(),
                source_field_id: value.field.into(),
                source_cells: populated_cells(values, value.cells, &["udf_type_id", "fk_id", "proj_id"]),
            });
        }
    }
    Ok(report)
}

fn populated_cells(table: &Table, row: &[String], excluded: &[&str]) -> BTreeMap<String, String> {
    table.fields.iter().zip(row)
.filter(|(name, value)| !value.is_empty() && !excluded.contains(&name.as_str()))
.map(|(name, value)| (name.clone(), value.clone()))
.collect()
}

fn defined_fields(xer: &XerDocument) -> Result<Vec<DefinedField<'_>>, String> {
    let Ok(table) = xer.table("UDFTYPE") else {
        return Ok(Vec::new());
    };
    if table.rows.is_empty() {
        return Ok(Vec::new());
    }
    let id = table.field("udf_type_id")?;
    let subject = table.field("table_name")?;
    let data_type = table.field("logical_data_type")?;
    let name = table.field("udf_type_label")?;
    let mut ids = BTreeSet::new();
    table.rows.iter().map(|row| {
        let key = row[id].as_str();
        if key.is_empty() || !ids.insert(key) {
            return Err("UDFTYPE has an empty or duplicate field ID".into());
        }
        Ok(DefinedField { id: key, subject: &row[subject], data_type: &row[data_type], name: &row[name], row })
    }).collect()
}

fn value_table<'a>(xer: &'a XerDocument, defined: &[DefinedField<'_>]) -> Result<Option<&'a Table>, String> {
    let Ok(values) = xer.table("UDFVALUE") else {
        return Ok(None);
    };
    if values.rows.is_empty() {
        return Ok(None);
    }
    let value_type = values.field("udf_type_id")?;
    let field_ids: BTreeSet<_> = defined.iter().map(|field| field.id).collect();
    for row in &values.rows {
        if !field_ids.contains(row[value_type].as_str()) {
            return Err(format!("UDFVALUE references unknown field {:?}", row[value_type]));
        }
    }
    Ok(Some(values))
}

fn activity_values<'a>(
    xer: &'a XerDocument, project_id: &str, values: &'a Table, selected: &BTreeSet<&str>,
) -> Result<Vec<ActivityValue<'a>>, String> {
    let value_type = values.field("udf_type_id")?;
    let foreign_key = values.field("fk_id")?;
    let value_owner = values.field("proj_id")?;
    let tasks = xer.table("TASK")?;
    let [task_id, task_code, task_owner] = [
        tasks.field("task_id")?,
        tasks.field("task_code")?,
        tasks.field("proj_id")?,
    ];
    let mut activities = BTreeMap::new();
    for row in &tasks.rows {
        if row[task_owner] != project_id
            || row[task_id].is_empty()
            || activities.insert(row[task_id].as_str(), &row[task_code]).is_some()
        {
            return Err("TASK has an invalid project or task identity".into());
        }
    }
    let mut assigned = BTreeSet::new();
    let mut rows = Vec::new();
    for row in &values.rows {
        let field = row[value_type].as_str();
        if !selected.contains(field) {
            continue;
        }
        let task = row[foreign_key].as_str();
        let Some(activity) = activities.get(task) else {
            return Err(format!("UDFVALUE references unknown activity {task:?}"));
        };
        if row[value_owner] != project_id || !assigned.insert((field, task)) {
            return Err(format!("UDFVALUE has a wrong project or duplicate value for {field:?}/{task:?}"));
        }
        rows.push(ActivityValue { field, task, activity, cells: row });
    }
    Ok(rows)
}
