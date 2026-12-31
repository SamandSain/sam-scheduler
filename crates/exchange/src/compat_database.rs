//! Shared XER table readers applied to an already scoped database snapshot.

use crate::{
    Table, XerDocument, enterprise_codes_xer,
    project_import::{ImportReport, interproject_links, preview_database_tables},
    resource_import::{self, ResourceProjection},
    source_activity_code_definitions::{self, ProjectActivityCodes, RetainedLinks},
    source_activity_fields::{self, RetainedActivityUdfs},
    structure_codes_xer,
};
use sam_domain::{
    schedule::ScheduleSettings,
    structure_codes::{Assignment, CodeType},
    workspace::ProjectDocument,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize)]
pub struct Catalog {
    pub projects: Vec<Project>,
    pub eps: Vec<EpsNode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_note: Option<&'static str>,
    /// The detected release of the database and the rules SAM applies for it, filled by the caller
    /// that holds the connection; shown in the connection's status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    /// Two projects, by their numbers, that relationships tie to each other.
    pub ties: Vec<(i64, i64)>,
}

#[derive(Serialize)]
pub struct Project {
    pub source_id: i64,
    pub code: String,
    pub name: Option<String>,
    pub root_wbs_id: Option<String>,
    pub parent_eps_wbs_id: Option<String>,
    pub baseline_of: Option<String>,
    /// How many activities it has, its finish and when its row was last changed; none where the database does not say.
    pub activities: Option<u64>,
    pub finish: Option<String>,
    pub changed: Option<String>,
}

#[derive(Serialize)]
pub struct EpsNode {
    pub source_project_id: i64,
    pub source_wbs_id: String,
    pub parent_wbs_id: Option<String>,
    pub code: String,
    pub name: String,
}

#[derive(Serialize)]
pub struct Preview {
    pub document: ProjectDocument,
    pub report: ImportReport,
    pub catalog: Catalog,
    pub resources: ResourceProjection,
    pub activity_code_definitions: Option<ProjectActivityCodes>,
    pub activity_code_links: Option<RetainedLinks>,
    pub enterprise_codes: Option<EnterpriseCodes>,
    pub activity_udfs: Option<RetainedActivityUdfs>,
    pub unavailable_relationship_ids: Vec<String>,
}

#[derive(Serialize)]
pub struct EnterpriseCodes {
    pub types: Vec<CodeType>,
    pub assignments: Vec<Assignment>,
}

pub fn catalog(tables: &[Table]) -> Result<Catalog, String> {
    let table = |name| {
        tables
.iter()
.find(|table| table.name == name)
.ok_or_else(|| format!("Enterprise database snapshot lacks {name}"))
    };
    let projects = table("PROJECT")?;
    let wbs = table("PROJWBS")?;
    let owner = wbs.field("proj_id")?;
    let root = wbs.field("proj_node_flag")?;
    let wbs_id = wbs.field("wbs_id")?;
    let wbs_name = wbs.field("wbs_name")?;
    let wbs_code = wbs.field("wbs_short_name")?;
    let parent = wbs.field("parent_wbs_id")?;
    let mut by_owner = BTreeMap::<_, Vec<_>>::new();
    for row in &wbs.rows {
        by_owner.entry(row[owner].as_str()).or_default().push(row);
    }
    let pid = projects.field("proj_id")?;
    let flag = projects.field("project_flag")?;
    let code = projects.field("proj_short_name")?;
    let original = projects.field("orig_proj_id")?;
    let present = |value: &String| (!value.is_empty()).then(|| value.clone());
    let pairs = |name: &str| -> Vec<(i64, i64)> { tables.iter().find(|t| t.name == name).map(|t| t.rows.iter().filter_map(|r| Some((r.first()?.parse().ok()?, r.get(1)?.parse().ok()?))).collect()).unwrap_or_default() };
    let counts: BTreeMap<i64, i64> = pairs("TASKCOUNT").into_iter().collect();
    let day = |row: &[String], field: &str| projects.field(field).ok().and_then(|at| present(&row[at])).map(|t| t.get(..16).unwrap_or(&t).to_owned());
    let mut catalog = Catalog {
        projects: vec![],
        eps: vec![],
        read_note: None,
        release: None,
        ties: pairs("TASKTIES"),
    };
    let mut seen = BTreeSet::new();
    for row in &projects.rows {
        let source_id = row[pid]
.parse::<i64>()
.map_err(|_| "PROJECT has a non-integer source ID")?;
        if !seen.insert(source_id) {
            return Err("PROJECT has a repeated source ID".into());
        }
        let nodes = by_owner
.get(row[pid].as_str())
.map_or(&[][..], Vec::as_slice);
        match row[flag].as_str() {
            "Y" => {
                let mut roots = nodes.iter().filter(|node| node[root] == "Y");
                let node = roots.next();
                if roots.next().is_some() {
                    return Err(format!("Project {source_id} has multiple root WBS records"));
                }
                catalog.projects.push(Project {
                    source_id,
                    code: row[code].clone(),
                    name: node.map(|node| node[wbs_name].clone()),
                    root_wbs_id: node.map(|node| node[wbs_id].clone()),
                    parent_eps_wbs_id: node.and_then(|node| present(&node[parent])),
                    baseline_of: present(&row[original]),
                    // A database that was asked for the counts has a line for every project with work in it.
                    activities: counts.get(&source_id).copied().or_else(|| tables.iter().any(|t| t.name == "TASKCOUNT").then_some(0)).and_then(|n| u64::try_from(n).ok()),
                    finish: day(row, "scd_end_date").or_else(|| day(row, "plan_end_date")),
                    changed: day(row, "update_date"),
                });
            }
            "N" => catalog.eps.extend(nodes.iter().map(|node| EpsNode {
                source_project_id: source_id,
                source_wbs_id: node[wbs_id].clone(),
                parent_wbs_id: present(&node[parent]),
                code: node[wbs_code].clone(),
                name: node[wbs_name].clone(),
            })),
            _ => {
                return Err(format!(
                    "Project {source_id} has an invalid PROJECT.project_flag"
));
            }
        }
    }
    Ok(catalog)
}

pub fn preview(
    mut tables: Vec<Table>,
    source_id: i64,
    settings: ScheduleSettings,
    fingerprint_input: Vec<u8>,
) -> Result<Preview, String> {
    let catalog = catalog(&tables)?;
    let project = catalog
.projects
.iter()
.find(|row| row.source_id == source_id)
.ok_or("No live project has that source ID")?;
    let id = source_id.to_string();
    let mut packet = XerDocument {
        // No XER encoding or parsing is involved. The hash identifies the database snapshot.
        raw: fingerprint_input,
        header: vec!["Enterprise database schema profile".into(), "22.12".into()],
        tables: std::mem::take(&mut tables),
        unloaded_assignments: None,
    };
    normalize_binary_hours(&mut packet);
    let mut link_notes = Vec::new();
    let (links, unavailable_relationship_ids) = project_links(&mut packet, &id, &mut link_notes)?;
    for table in &mut packet.tables {
        if matches!(table.name.as_str(), "PROJECT" | "PROJWBS" | "TASK") {
            let owner = table.field("proj_id")?;
            table.rows.retain(|row| row[owner] == id);
        }
    }
    let activity_types = packet.table("ACTVTYPE")?;
    let owner = activity_types.field("proj_id")?;
    let scope = activity_types.field("actv_code_type_scope")?;
    let type_id = activity_types.field("actv_code_type_id")?;
    let visible_types: BTreeSet<_> = activity_types
.rows
.iter()
.filter(|row| row[scope] != "AS_Project" || row[owner] == id)
.map(|row| row[type_id].clone())
.collect();
    for table in &mut packet.tables {
        if matches!(table.name.as_str(), "ACTVTYPE" | "ACTVCODE") {
            let owner = table.field("actv_code_type_id")?;
            table.rows.retain(|row| visible_types.contains(&row[owner]));
        }
    }
    let mut projection = preview_database_tables(&packet, settings)?;
    projection.document.interproject_relationships = links.clone();
    projection.report.interproject_relationships = links;
    let mut resources = resource_import::project(&packet);
    resources.warning = "Read-only resource and assignment projection. Floating-point values reflect the stored precision. Resource costs and leveling have not been calculated.";
    let notes = &mut projection.report.notes;
    notes.extend(link_notes);
    if !unavailable_relationship_ids.is_empty() {
        notes.push(format!("{} linked relationship(s) have an unavailable project or activity endpoint. Their source rows remain in the Preview.", unavailable_relationship_ids.len()));
    }
    let activity_code_definitions = disclose(
        source_activity_code_definitions::definitions_from_tables(&packet, id.clone()),
        notes,
);
    let activity_code_links = disclose(
        source_activity_code_definitions::links_from_tables(&packet, id.clone()),
        notes,
);
    let activity_udfs = disclose(
        source_activity_fields::activity_udfs_from_tables(&packet, id),
        notes,
);
    let enterprise_codes = disclose(enterprise(&packet, &project.code, notes), notes);
    Ok(Preview {
        document: projection.document,
        report: projection.report,
        catalog,
        resources,
        activity_code_definitions,
        activity_code_links,
        enterprise_codes,
        activity_udfs,
        unavailable_relationship_ids,
    })
}

// Database floating-point values can store binary fractions of an hour. Decode a value that represents
// a whole minute at that precision into the text expected by the shared projector.
// The provider's source rows still carry their original precision.
fn normalize_binary_hours(packet: &mut XerDocument) {
    for table in &mut packet.tables {
        let fields: &[&str] = match table.name.as_str() {
            "CALENDAR" => &["day_hr_cnt", "week_hr_cnt", "month_hr_cnt", "year_hr_cnt"],
            "TASK" => &["target_drtn_hr_cnt", "remain_drtn_hr_cnt"],
            "TASKPRED" => &["lag_hr_cnt"],
            _ => continue,
        };
        for name in fields {
            let Ok(index) = table.field(name) else {
                continue;
            };
            for row in &mut table.rows {
                let Ok(hours) = row[index].parse::<f64>() else {
                    continue;
                };
                let minutes = hours * 60.0;
                let whole = minutes.round();
                if whole.abs() <= f64::from(u32::MAX)
                    && (whole - minutes).abs() <= minutes.abs() * f64::EPSILON
                {
                    row[index] = sam_domain::work_time::format_minutes(whole as i64);
                }
            }
        }
    }
}

fn disclose<T>(result: Result<T, String>, notes: &mut Vec<String>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            notes.push(format!("Source rows remain available in Preview. {error}"));
            None
        }
    }
}

fn enterprise(
    packet: &XerDocument,
    project: &str,
    notes: &mut Vec<String>,
) -> Result<EnterpriseCodes, String> {
    let imported = enterprise_codes_xer::read(packet)?;
    let resources = packet.table("RSRC")?;
    let short = resources.field("rsrc_short_name")?;
    let names = resources
.rows
.iter()
.map(|row| row[short].clone())
.collect();
    let roles = if let Ok(table) = packet.table("ROLES") {
        let short = table.field("role_short_name")?;
        table.rows.iter().map(|row| row[short].clone()).collect()
    } else {
        BTreeSet::new()
    };
    let (assignments, warnings) =
        structure_codes_xer::assignments(packet, &imported, project, &names, &roles)?;
    notes.extend(imported.warnings);
    notes.extend(warnings);
    Ok(EnterpriseCodes {
        types: imported.types,
        assignments,
    })
}

fn project_links(
    packet: &mut XerDocument,
    id: &str,
    notes: &mut Vec<String>,
) -> Result<
    (
        Vec<sam_domain::workspace::InterprojectRelationship>,
        Vec<String>,
),
    String,
> {
    let projects = packet.table("PROJECT")?;
    let pid = projects.field("proj_id")?;
    let code = projects.field("proj_short_name")?;
    let tasks = packet.table("TASK")?;
    let task_id = tasks.field("task_id")?;
    let owner = tasks.field("proj_id")?;
    let project_ids: BTreeSet<_> = projects.rows.iter().map(|row| &row[pid]).collect();
    let task_ids: BTreeSet<_> = tasks
.rows
.iter()
.map(|row| (&row[owner], &row[task_id]))
.collect();
    let links = packet.table("TASKPRED")?;
    let proj = links.field("proj_id")?;
    let pred_proj = links.field("pred_proj_id")?;
    let succ = links.field("task_id")?;
    let pred = links.field("pred_task_id")?;
    let link_id = links.field("task_pred_id")?;
    let mut unavailable = vec![];
    let mut readable = vec![];
    for row in &links.rows {
        let from_project = if row[pred_proj].is_empty() {
            &row[proj]
        } else {
            &row[pred_proj]
        };
        if project_ids.contains(&row[proj])
            && project_ids.contains(from_project)
            && task_ids.contains(&(&row[proj], &row[succ]))
            && task_ids.contains(&(from_project, &row[pred]))
        {
            let mut row = row.clone();
            row[pred_proj] = from_project.clone();
            readable.push(row);
        } else {
            unavailable.push(row[link_id].clone());
        }
    }
    let mut working = Table {
        name: links.name.clone(),
        fields: links.fields.clone(),
        rows: readable,
    };
    let index = packet
.tables
.iter()
.position(|table| table.name == "TASKPRED")
.ok_or("Missing TASKPRED")?;
    std::mem::swap(&mut packet.tables[index], &mut working);
    let (projected, link_notes) = interproject_links(packet, packet.table("PROJECT")?, pid, code)?;
    notes.extend(link_notes);
    packet.tables[index]
.rows
.retain(|row| row[proj] == id && row[pred_proj] == id);
    Ok((projected, unavailable))
}
