//! Activity-code definitions and links retained in an XER slice.
use crate::{XerDocument, retained_project};
use sam_domain::workspace::XerSource;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize)]
pub struct ProjectActivityCodes {
    pub source_project_id: String,
    pub definitions: Vec<Definition>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub eps_definitions: Vec<EpsDefinition>,
    /// Global code types (AS_Global): shared by every project; typed by the adoptD activity-code family.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub global_definitions: Vec<EpsDefinition>,
    pub unprojected_definitions: usize,
    pub unprojected_value_rows: usize,
    pub unprojected_assignment_rows: usize,
}

#[derive(Serialize)]
pub struct Definition {
    pub source_code_type_id: String,
    pub name: String,
    pub source_short_length: Option<String>,
    pub source_sequence: Option<String>,
}

#[derive(Serialize)]
pub struct EpsDefinition {
    #[serde(flatten)]
    pub definition: Definition,
    pub source_scope: &'static str,
    pub source_eps_node: Option<String>,
    pub source_wbs_id: Option<String>,
    pub source_security_flag: Option<String>,
}

pub fn read(source: &XerSource, project_code: &str) -> Result<ProjectActivityCodes, String> {
    let (xer, source_project_id) = retained_project(source, Some(project_code))?;
    definitions_from_tables(&xer, source_project_id)
}

pub(crate) fn definitions_from_tables(xer: &XerDocument, source_project_id: String) -> Result<ProjectActivityCodes, String> {
    if source_project_id.is_empty() {
        return Err("PROJECT lacks a source identity".into());
    }
    let mut definitions = Vec::new();
    let mut eps_definitions = Vec::new();
    let mut global_definitions = Vec::new();
    let mut unprojected_definitions = 0;
    let mut type_ids = BTreeSet::new();
    if let Ok(table) = xer.table("ACTVTYPE")
        && !table.rows.is_empty()
    {
        let id = table.field("actv_code_type_id")?;
        let scope = table.field("actv_code_type_scope")?;
        let owner = table.field("proj_id").ok();
        let length = table.field("actv_short_len").ok();
        let sequence = table.field("seq_num").ok();
        let wbs = table.field("wbs_id").ok();
        let security = table.field("super_flag").ok();
        let name = table.field("actv_code_type")?;
        for row in &table.rows {
            if row[id].is_empty() || !type_ids.insert(row[id].as_str()) {
                return Err("ACTVTYPE has an empty or duplicate code type ID".into());
            }
            let nonempty = |field: Option<usize>| {
                field.map(|column| &row[column]).filter(|value| !value.is_empty()).cloned()
            };
            let definition = || Definition {
                source_code_type_id: row[id].clone(),
                name: row[name].clone(),
                source_short_length: nonempty(length),
                source_sequence: nonempty(sequence),
            };
            match row[scope].as_str() {
                "AS_Project" => {
                    if owner.is_none_or(|column| row[column] != source_project_id) {
                        return Err("ACTVTYPE project code type belongs to a different or missing project".into());
                    }
                    definitions.push(definition());
                }
                "AS_EPS" => {
                    eps_definitions.push(EpsDefinition {
                        definition: definition(),
                        source_scope: "AS_EPS",
                        source_eps_node: nonempty(owner),
                        source_wbs_id: nonempty(wbs),
                        source_security_flag: nonempty(security),
                    });
                    unprojected_definitions += 1;
                }
                "AS_Global" => {
                    global_definitions.push(EpsDefinition {
                        definition: definition(),
                        source_scope: "AS_Global",
                        source_eps_node: None,
                        source_wbs_id: None,
                        source_security_flag: nonempty(security),
                    });
                    unprojected_definitions += 1;
                }
                _ => unprojected_definitions += 1,
            }
        }
    }
    let unprojected_value_rows = xer.table("ACTVCODE").map_or(0, |table| table.rows.len());
    let unprojected_assignment_rows = xer.table("TASKACTV").map_or(0, |table| table.rows.len());
    Ok(ProjectActivityCodes { source_project_id, definitions, eps_definitions, global_definitions, unprojected_definitions,
                              unprojected_value_rows, unprojected_assignment_rows })
}

#[derive(Serialize)]
pub struct RetainedLinks {
    pub source_project_id: String,
    pub values: Vec<RetainedValue>,
    pub assignments: Vec<RetainedAssignment>,
}

#[derive(Serialize)]
pub struct RetainedValue {
    pub source_value_id: String,
    pub source_code_type_id: String,
    pub source_scope: String,
    pub parent_source_value_id: Option<String>,
    pub short_name: String,
    pub description: String,
    pub source_sequence: Option<String>,
    pub source_color: Option<String>,
}

#[derive(Serialize)]
pub struct RetainedAssignment {
    pub source_task_id: String,
    pub source_activity_id: String,
    pub source_code_type_id: String,
    pub source_value_id: String,
}

pub fn read_links(source: &XerSource, project_code: &str) -> Result<RetainedLinks, String> {
    let (xer, source_project_id) = retained_project(source, Some(project_code))?;
    links_from_tables(&xer, source_project_id)
}

pub(crate) fn links_from_tables(xer: &XerDocument, source_project_id: String) -> Result<RetainedLinks, String> {
    if source_project_id.is_empty() {
        return Err("PROJECT lacks a source identity".into());
    }
    let values = retained_values(xer, &source_project_id)?;
    let assignments = retained_assignments(xer, &source_project_id, &values)?;
    Ok(RetainedLinks { source_project_id, values, assignments })
}

fn retained_values(xer: &XerDocument, project: &str) -> Result<Vec<RetainedValue>, String> {
    let Ok(values) = xer.table("ACTVCODE") else { return Ok(Vec::new()) };
    if values.rows.is_empty() {
        return Ok(Vec::new());
    }
    let types = xer.table("ACTVTYPE")?;
    let type_id = types.field("actv_code_type_id")?;
    let scope = types.field("actv_code_type_scope")?;
    let owner = types.field("proj_id").ok();
    let mut scopes = BTreeMap::new();
    for row in &types.rows {
        if row[type_id].is_empty() || scopes.insert(row[type_id].as_str(), &row[scope]).is_some() {
            return Err("ACTVTYPE has an empty or duplicate code type ID".into());
        }
        if row[scope] == "AS_Project" && owner.is_none_or(|column| row[column] != project) {
            return Err("ACTVTYPE project code type belongs to a different or missing project".into());
        }
    }

    let id = values.field("actv_code_id")?;
    let code_type = values.field("actv_code_type_id")?;
    let parent = values.field("parent_actv_code_id").ok();
    let description = values.field("actv_code_name")?;
    let short_name = values.field("short_name")?;
    let sequence = values.field("seq_num").ok();
    let color = values.field("color").ok();
    let mut retained = Vec::with_capacity(values.rows.len());
    for row in &values.rows {
        let scope = scopes.get(row[code_type].as_str())
.ok_or_else(|| format!("ACTVCODE references unknown code type {:?}", row[code_type]))?;
        let optional = |column: Option<usize>| column.map(|i| &row[i]).filter(|s| !s.is_empty()).cloned();
        retained.push(RetainedValue {
            source_value_id: row[id].clone(),
            source_code_type_id: row[code_type].clone(),
            source_scope: (*scope).clone(),
            parent_source_value_id: optional(parent),
            short_name: row[short_name].clone(),
            description: row[description].clone(),
            source_sequence: optional(sequence),
            source_color: optional(color),
        });
    }
    validate_hierarchy(&retained)?;
    Ok(retained)
}

fn validate_hierarchy(values: &[RetainedValue]) -> Result<(), String> {
    let mut by_id = BTreeMap::new();
    for value in values {
        let id = value.source_value_id.as_str();
        if id.is_empty() || by_id.insert(id, value).is_some() {
            return Err("ACTVCODE has an empty or duplicate value ID".into());
        }
    }
    let mut verified = BTreeSet::new();
    for value in values {
        let mut path = BTreeSet::new();
        let mut cursor = value;
        while !verified.contains(cursor.source_value_id.as_str()) {
            let id = cursor.source_value_id.as_str();
            if !path.insert(id) {
                return Err(format!("ACTVCODE value hierarchy has a cycle at {id:?}"));
            }
            let Some(parent) = cursor.parent_source_value_id.as_deref() else { break };
            cursor = by_id.get(parent).copied().filter(|node| node.source_code_type_id == value.source_code_type_id)
.ok_or_else(|| format!("ACTVCODE parent {parent:?} is missing from its code type"))?;
        }
        verified.extend(path);
    }
    Ok(())
}

fn retained_assignments(
    xer: &XerDocument, project: &str, values: &[RetainedValue],
) -> Result<Vec<RetainedAssignment>, String> {
    let Ok(assignments) = xer.table("TASKACTV") else { return Ok(Vec::new()) };
    if assignments.rows.is_empty() {
        return Ok(Vec::new());
    }
    let values: BTreeMap<_, _> = values.iter().map(|value| (
        value.source_value_id.as_str(), value.source_code_type_id.as_str(),
)).collect();
    let tasks = xer.table("TASK")?;
    let task_id = tasks.field("task_id")?;
    let task_code = tasks.field("task_code")?;
    let task_owner = tasks.field("proj_id")?;
    let mut activities = BTreeMap::new();
    for row in &tasks.rows {
        if row[task_owner] != project || row[task_id].is_empty()
            || activities.insert(row[task_id].as_str(), &row[task_code]).is_some()
        {
            return Err("TASK has an invalid project or task identity".into());
        }
    }
    let owner = assignments.field("proj_id")?;
    let task = assignments.field("task_id")?;
    let code = assignments.field("actv_code_type_id")?;
    let value = assignments.field("actv_code_id")?;
    let mut seen = BTreeSet::new();
    let mut retained = Vec::with_capacity(assignments.rows.len());
    for row in &assignments.rows {
        let activity = activities.get(row[task].as_str())
.ok_or_else(|| format!("TASKACTV references unknown activity {:?}", row[task]))?;
        if row[owner] != project {
            return Err("TASKACTV belongs to a different project".into());
        }
        if values.get(row[value].as_str()).copied() != Some(row[code].as_str()) {
            return Err("TASKACTV value is missing from its code type".into());
        }
        if !seen.insert((row[task].as_str(), row[code].as_str())) {
            return Err("TASKACTV has duplicate assignments for an activity and code type".into());
        }
        retained.push(RetainedAssignment {
            source_task_id: row[task].clone(),
            source_activity_id: (*activity).clone(),
            source_code_type_id: row[code].clone(),
            source_value_id: row[value].clone(),
        });
    }
    Ok(retained)
}
