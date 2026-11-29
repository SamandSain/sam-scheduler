//! Project-owned leveling selection from a verified retained single-project XER.
use crate::{XerDocument, retained_project};
use sam_domain::workspace::XerSource;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const ACTIVITY_PRIORITY_ASCENDING: &str = "priority_type,ASC_BY_FIELD/ASC\u{7f}\u{7f}";

pub struct ClosedSourceAssignment {
    pub id: String,
    /// The mapped target resource.
    pub resource_id: String,
    /// The file's own RSRC rsrc_id (its calendar is a Resource Dependent assignment's).
    pub source_resource_id: String,
    pub activity_id: String,
    pub start: String,
    pub finish: String,
    pub units_per_hour: String,
    pub remaining_units: String,
}

pub struct ClosedSourceDemand {
    pub priority: u8,
    pub assignments: Vec<ClosedSourceAssignment>,
}

pub fn read_closed_demand(
    source: &XerSource,
    project_code: &str,
    resource_ids: &BTreeMap<String, String>,
    cutoff: u8,
) -> Result<ClosedSourceDemand, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    let project = xer.table("PROJECT")?;
    let priority = project.rows[0][project.field("priority_num")?]
.parse::<u8>().ok().filter(|v| (1..=100).contains(v))
.ok_or("Retained project leveling priority must be between 1 and 100.")?;
    let resources = xer.table("RSRC")?;
    let resource = resources.field("rsrc_id")?;
    let mut known = BTreeSet::new();
    if resources.rows.iter().any(|row| row[resource].is_empty() || !known.insert(row[resource].as_str()))
        || resource_ids.keys().any(|id| !known.contains(id.as_str()))
    {
        return Err("Closed-project mapping requires distinct known source Resource IDs.".into());
    }
    let mut assignments = Vec::new();
    if priority > cutoff {
        return Ok(ClosedSourceDemand { priority, assignments });
    }
    let tasks = xer.table("TASK")?;
    let task = tasks.field("task_id")?;
    let code = tasks.field("task_code")?;
    let owner = tasks.field("proj_id")?;
    let status = tasks.field("status_code")?;
    let mut task_by_id = BTreeMap::new();
    for row in &tasks.rows {
        if row[owner] != project_id || row[task].is_empty()
            || task_by_id.insert(row[task].as_str(), row).is_some()
        {
            return Err("Closed-project activities require unique IDs owned by the project.".into());
        }
    }
    let table = xer.table("TASKRSRC")?;
    let resource = table.field("rsrc_id")?;
    let id = table.field("taskrsrc_id")?;
    let task_id = table.field("task_id")?;
    let owner = table.field("proj_id")?;
    let kind = table.field("rsrc_type")?;
    let start = table.field("restart_date")?;
    let finish = table.field("reend_date")?;
    let rate = table.field("remain_qty_per_hr")?;
    let remaining = table.field("remain_qty")?;
    let mut assignment_ids = BTreeSet::new();
    // considers every assignment of a closed project at or above the cutoff (25.x help, Level Resources dialog box:
    // "Assignments in closed projects are considered"): an unstarted one and a started one alike, each with its remaining
    // work over its remaining dates (restart_date, reend_date, remain_qty_per_hr). An assignment with no remaining work
    // (a completed activity's, or a finished assignment of a started one) holds no demand and is left out. Curves are
    // not read ("Resource curves are not used when leveling", Level resources); an assignment lag is already in its
    // remaining dates.
    for row in &table.rows {
        let Some(target) = resource_ids.get(&row[resource]) else { continue; };
        let activity = task_by_id.get(row[task_id].as_str()).ok_or("Closed allocation has an unknown activity.")?;
        if row[owner] != project_id || row[id].is_empty() || !assignment_ids.insert(&row[id]) || row[kind] != "RT_Labor" {
            return Err("Closed demand requires distinct hourly Labor assignments owned by the project.".into());
        }
        let no_work = sam_domain::costs::decimal(&row[remaining]).is_ok_and(|(value, _)| value == 0);
        if activity[status] == "TK_Complete" || no_work {
            continue;
        }
        if !matches!(activity[status].as_str(), "TK_NotStart" | "TK_Active") {
            return Err(format!("Closed project activity {} has an activity status that XER does not write.", activity[code]));
        }
        assignments.push(ClosedSourceAssignment {
            id: row[id].clone(),
            resource_id: target.clone(),
            source_resource_id: row[resource].clone(),
            activity_id: activity[code].clone(),
            start: row[start].clone(),
            finish: row[finish].clone(),
            units_per_hour: row[rate].clone(),
            remaining_units: row[remaining].clone(),
        });
    }
    Ok(ClosedSourceDemand { priority, assignments })
}

#[derive(Serialize)]
pub struct SourceLevelingSelection {
    pub source_project_id: String,
    pub source_schedule_options_id: String,
    pub all_resources: bool,
    pub resource_ids: Vec<String>,
    pub within_total_float: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_float_hours: Option<String>,
    pub include_other_projects: String,
    /// SCHEDOPTIONS level_outer_assign_priority: "Consider assignments in other projects with priority equal/higher
    /// than". None when the file has no such column.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_projects_priority: Option<String>,
    pub preserve_schedule_dates: String,
    pub overallocation_percent: String,
    pub priority_order: String,
}

pub fn read(source: &XerSource, project_code: &str) -> Result<SourceLevelingSelection, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    selection(&xer, &project_id)
}

/// Each Labor or Nonlabor assignment of a not-completed activity of the retained project, as the standard Level demands it:
/// (Activity ID, resource short name, the file's remaining Units/Time). Rows without a resource (role only),
/// Material rows and rows without a remaining Units/Time are left out.
pub fn remaining_rates(source: &XerSource, project_code: &str) -> Result<Vec<(String, String, String)>, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    let tasks = xer.table("TASK")?;
    let (task, code, owner, status) = (tasks.field("task_id")?, tasks.field("task_code")?, tasks.field("proj_id")?, tasks.field("status_code")?);
    let codes: BTreeMap<&str, &str> = tasks.rows.iter()
.filter(|row| row[owner] == project_id && row[status] != "TK_Complete")
.map(|row| (row[task].as_str(), row[code].as_str()))
.collect();
    let resources = xer.table("RSRC")?;
    let (resource, short) = (resources.field("rsrc_id")?, resources.field("rsrc_short_name")?);
    let names: BTreeMap<&str, &str> = resources.rows.iter().map(|row| (row[resource].as_str(), row[short].as_str())).collect();
    let Ok(table) = xer.table("TASKRSRC") else { return Ok(Vec::new()) };
    let (assigned_task, assigned_resource, rate) = (table.field("task_id")?, table.field("rsrc_id")?, table.field("remain_qty_per_hr")?);
    let kind = table.field("rsrc_type").ok();
    let mut out = Vec::new();
    for row in &table.rows {
        let (Some(activity), Some(name)) = (codes.get(row[assigned_task].as_str()), names.get(row[assigned_resource].as_str())) else { continue };
        if kind.is_some_and(|k| row[k] == "RT_Mat") || row[rate].trim().is_empty() {
            continue;
        }
        out.push(((*activity).to_owned(), (*name).to_owned(), row[rate].clone()));
    }
    Ok(out)
}

#[derive(Serialize)]
pub struct SourceLevelingPriorities {
    pub source_project_id: String,
    pub source_schedule_options_id: String,
    pub priority_order: String,
    pub activities: Vec<SourceLevelingPriority>,
}

#[derive(Serialize)]
pub struct SourceLevelingPriority {
    pub source_task_id: String,
    pub activity_id: String,
    pub source_priority_type: String,
    pub priority: i32,
}

pub fn read_priorities(source: &XerSource, project_code: &str) -> Result<SourceLevelingPriorities, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    let scope = selection(&xer, &project_id)?;
    if scope.priority_order != ACTIVITY_PRIORITY_ASCENDING {
        return Err("Retained priority projection requires Activity Leveling Priority ascending as the only sort field.".into());
    }
    let tasks = xer.table("TASK")?;
    let task_id = tasks.field("task_id")?;
    let owner = tasks.field("proj_id")?;
    let activity_id = tasks.field("task_code")?;
    let priority_type = tasks.field("priority_type")?;
    let mut task_ids = BTreeSet::new();
    let mut activity_ids = BTreeSet::new();
    let mut activities = Vec::new();
    for row in &tasks.rows {
        let id = &row[task_id];
        let code = &row[activity_id];
        if row[owner] != project_id || id.trim().is_empty() || !task_ids.insert(id)
            || code.trim().is_empty() || !activity_ids.insert(code)
        {
            return Err("Retained priorities require distinct task IDs and Activity IDs owned by this project.".into());
        }
        let source_priority_type = &row[priority_type];
        let priority = match source_priority_type.as_str() {
            "PT_Top" => 0,
            "PT_High" => 1,
            "PT_Normal" => 2,
            "PT_Low" => 3,
            "PT_Lowest" => 4,
            _ => return Err(format!("Activity {code} has unsupported leveling priority {source_priority_type:?}.")),
        };
        activities.push(SourceLevelingPriority {
            source_task_id: id.clone(),
            activity_id: code.clone(),
            source_priority_type: source_priority_type.clone(),
            priority,
        });
    }
    if activities.is_empty() {
        return Err("Retained priorities require at least one activity.".into());
    }
    activities.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
    Ok(SourceLevelingPriorities {
        source_project_id: project_id,
        source_schedule_options_id: scope.source_schedule_options_id,
        priority_order: scope.priority_order,
        activities,
    })
}

pub fn selection(xer: &XerDocument, project_id: &str) -> Result<SourceLevelingSelection, String> {
    let table = xer.table("SCHEDOPTIONS")?;
    let [options] = table.rows.as_slice() else {
        return Err("Leveling selection requires one schedule options row.".into());
    };
    let source_id = &options[table.field("schedoptions_id")?];
    if project_id.is_empty() || options[table.field("proj_id")?] != project_id || source_id.is_empty() {
        return Err("Leveling schedule options do not own the reviewed project.".into());
    }
    let all_resources = match options[table.field("level_all_rsrc_flag")?].as_str() {
        "Y" => true,
        "N" => false,
        _ => return Err("Leveling requires an explicit all-resources or selected-resources flag.".into()),
    };
    let mut resource_ids = Vec::new();
    if let Ok(list) = xer.table("RSRCLEVELLIST") && !list.rows.is_empty() {
        if all_resources {
            return Err("All-resource selection also has a retained selected-resource list.".into());
        }
        let resource = xer.table("RSRC")?;
        let resource_key = resource.field("rsrc_id")?;
        let known: BTreeSet<_> = resource.rows.iter().map(|r| r[resource_key].as_str()).collect();
        if known.len() != resource.rows.len() || known.contains("") {
            return Err("Leveling selection requires distinct nonempty source Resource IDs.".into());
        }
        let row_id = list.field("rsrc_level_list_id")?;
        let owner = list.field("schedoptions_id")?;
        let resource = list.field("rsrc_id")?;
        let mut row_keys = BTreeSet::new();
        let mut selected = BTreeSet::new();
        for row in &list.rows {
            let id = row[resource].as_str();
            if row[owner] != *source_id || row[row_id].is_empty() || !row_keys.insert(row[row_id].as_str())
                || !known.contains(id) || !selected.insert(id)
            {
                return Err("Selected resources must be unique known IDs owned by these schedule options.".into());
            }
            resource_ids.push(id.into());
        }
    }
    if !all_resources && resource_ids.is_empty() {
        return Err("Selected-resource leveling requires a project-owned list.".into());
    }
    let option = |key| table.field(key).map(|column| options[column].clone());
    let within_total_float = option("level_within_float_flag")?;
    let minimum_float_hours = (within_total_float == "Y")
.then(|| option("level_float_thrs_cnt"))
.transpose()?;
    Ok(SourceLevelingSelection {
        source_project_id: project_id.into(),
        source_schedule_options_id: source_id.clone(),
        all_resources,
        resource_ids,
        within_total_float,
        minimum_float_hours,
        include_other_projects: option("level_outer_assign_flag")?,
        other_projects_priority: option("level_outer_assign_priority").ok(),
        preserve_schedule_dates: option("level_keep_sched_date_flag")?,
        overallocation_percent: option("level_over_alloc_pct")?,
        priority_order: option("LevelPriorityList")?,
    })
}
