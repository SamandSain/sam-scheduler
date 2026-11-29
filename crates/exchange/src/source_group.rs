//! Write a coherent open-project schedule into one retained packet.
use crate::{Table, TextEncoding, XerDocument, project_import, source_names, source_schedule};
use sam_domain::{
    schedule::{Calendar, SignedHours},
    sha256,
    workspace::{CalculatedSchedule, ProjectDocument},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;
type TaskKey<'a> = (&'a str, &'a str);
type CellEdits = BTreeMap<(usize, usize, usize), Vec<u8>>;

pub struct Member<'a> {
    pub document: &'a ProjectDocument,
    pub calculation: &'a CalculatedSchedule,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub projects: usize,
    pub activities: usize,
    pub relationships: usize,
    pub modified_cells: usize,
    pub source_sha256: String,
    pub sha256: String,
    pub warnings: Vec<String>,
}

pub struct Export {
    pub bytes: Vec<u8>,
    pub report: Report,
}

struct TaskDates<'a> {
    calendar: &'a Calendar,
    start: String,
    finish: String,
    late_start: String,
}

fn table<'a>(packet: &'a XerDocument, name: &str) -> Result<(usize, &'a Table)> {
    packet.tables.iter().enumerate().find(|(_, table)| table.name == name)
.ok_or_else(|| format!("Missing {name}"))
}

fn edit(cells: &mut CellEdits, ti: usize, ri: usize, row: &[String], column: usize, value: &str) {
    if row[column] != value {
        cells.insert((ti, ri, column), value.as_bytes().to_vec());
    }
}

fn write_member(
    member: &Member<'_>,
    original: &ProjectDocument,
    encoding: TextEncoding,
) -> Result<XerDocument> {
    let document = member.document;
    if document.source_xer.as_ref().zip(original.source_xer.as_ref())
.is_none_or(|(saved, projected)| saved.encoding != projected.encoding || saved.bytes != projected.bytes)
        || document.interproject_relationships != original.interproject_relationships
    {
        return Err("Working project source does not match its retained packet".into());
    }
    if document.input.project.must_finish_by.is_some()
        || member.calculation.transition_v1.is_some()
        || document.input.activities.iter().chain(&original.input.activities).any(|activity| {
            !source_schedule::unstarted_task(activity)
                || !activity.constraints.is_empty()
                || activity.expected_finish.is_some()
                || !activity.resources.is_empty()
        })
    {
        return Err("Group schedule export needs unlocked, unstarted tasks without constraints or resource assignments".into());
    }
    if serde_json::to_vec(&document.input.relationships).map_err(|e| e.to_string())?
        != serde_json::to_vec(&original.input.relationships).map_err(|e| e.to_string())?
    {
        return Err("Group schedule export requires the original relationship endpoints, types and lags".into());
    }
    if document.input.wbs.iter().map(|wbs| (&wbs.id, &wbs.parent))
.ne(original.input.wbs.iter().map(|wbs| (&wbs.id, &wbs.parent)))
    {
        return Err("Group schedule export requires the original WBS hierarchy".into());
    }

    // The group writer carries these fields from the real document below. The
    // existing member writer still checks other inputs before producing TASK cells.
    let mut projection = document.clone();
    projection.interproject_relationships.clear();
    projection.original_source_xer = None;
    projection.input.project.data_date.clone_from(&original.input.project.data_date);
    projection.settings.float_end_date.clone_from(&original.settings.float_end_date);
    let mut comparison = projection.clone();
    comparison.source_xer = original.source_xer.clone();
    comparison.original_source_xer = original.original_source_xer.clone();
    comparison.interproject_relationships.clone_from(&original.interproject_relationships);
    for (a, original) in comparison.input.activities.iter_mut().zip(&original.input.activities) {
        a.duration_hours = original.duration_hours;
        a.remaining_duration_hours = original.remaining_duration_hours;
    }
    if serde_json::to_vec(&comparison).map_err(|e| e.to_string())?
        != serde_json::to_vec(original).map_err(|e| e.to_string())?
    {
        return Err("The group contains other project edits".into());
    }
    let mut calculation = member.calculation.clone();
    calculation.open_project_finishes_v1 = None;
    calculation.linked_schedule_v1 = None;
    let exported = source_schedule::export(&projection, Some(&calculation))?;
    XerDocument::parse_as_compat_loads(exported.bytes, encoding).map(|(packet, _)| packet)
}

pub fn export(members: &[Member<'_>]) -> Result<Export> {
    if let Ok(export) = export_qualified_fs_group(members) {
        return Ok(export);
    }
    if members.len() < 2 {
        return Err("Open at least two projects before exporting".into());
    }
    let first = members.first().unwrap();
    let source = first.document.original_source_xer.as_ref().ok_or("Missing original group XER")?;
    let selected: Vec<_> = members.iter().map(|m| (m.document, Some(m.calculation))).collect();
    let export = source_schedule::export_members(&selected, None)?;
    let encoding = TextEncoding::parse(&source.encoding)?;
    let before = XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding)?.0;
    let after = XerDocument::parse_as_compat_loads(export.bytes.clone(), encoding)?.0;
    let mut modified_cells = 0;
    for table in &after.tables {
        let original = before.table(&table.name).ok();
        for (i, row) in table.rows.iter().enumerate() {
            let old = original.and_then(|t| t.rows.get(i));
            modified_cells += row.iter().enumerate().filter(|(j, value)| {
                old.and_then(|r| r.get(*j)) != Some(*value)
            }).count();
        }
        modified_cells += original.map_or(0, |t| t.rows.iter().skip(table.rows.len()).map(Vec::len).sum());
    }
    let mut warnings = export.report.warnings;
    warnings.push("TASKPRED.aref, arls: auxiliary cross-project dates are preserved outside the qualified zero-lag FS group shape.".into());
    let report = Report {
        projects: members.len(), activities: export.report.activities,
        relationships: after.table("TASKPRED").map_or(0, |t| t.rows.len()), modified_cells,
        source_sha256: source.sha256.clone(), sha256: export.report.sha256, warnings,
    };
    Ok(Export { bytes: export.bytes, report })
}

fn export_qualified_fs_group(members: &[Member<'_>]) -> Result<Export> {
    let first = members.first().ok_or("Open at least two projects before exporting")?;
    let source = first.document.original_source_xer.as_ref().ok_or("Missing original group XER")?;
    if members.len() < 2 || source.bytes.len() > project_import::MAX_SOURCE_BYTES
        || sha256(&source.bytes) != source.sha256
    {
        return Err("A valid original XER packet and at least two projects are required".into());
    }
    for member in members {
        if member.document.original_source_xer.as_ref().is_none_or(|other| {
            other.encoding != source.encoding || other.sha256 != source.sha256 || other.bytes != source.bytes
        }) {
            return Err("All group members must come from the same original source packet".into());
        }
    }

    let encoding = TextEncoding::parse(&source.encoding)?;
    let (packet, _) = XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding)?;
    let (project_ti, project) = table(&packet, "PROJECT")?;
    let (task_ti, task) = table(&packet, "TASK")?;
    let (pred_ti, pred) = table(&packet, "TASKPRED")?;
    let (options_ti, options) = table(&packet, "SCHEDOPTIONS")?;
    if project.rows.len() != members.len() || options.rows.len() != members.len()
        || ["TASKRSRC", "PROJCOST"].iter().any(|name| packet.table(name).is_ok_and(|table| !table.rows.is_empty()))
    {
        return Err("Export requires every full project in the original packet without source assignments or costs".into());
    }
    let project_id = project.field("proj_id")?;
    let project_code = project.field("proj_short_name")?;
    let project_rows: BTreeMap<_, _> = project.rows.iter().enumerate()
.map(|(ri, row)| (row[project_code].as_str(), (ri, row))).collect();
    let option_id = options.field("proj_id")?;
    let finish_scope = options.field("sched_use_project_end_date_for_float")?;
    let option_rows: BTreeMap<_, _> = options.rows.iter().enumerate()
.map(|(ri, row)| (row[option_id].as_str(), (ri, row))).collect();
    if project_rows.len() != members.len() || option_rows.len() != members.len() {
        return Err("Source project identities must be unique".into());
    }
    let task_owner = task.field("proj_id")?;
    let task_id = task.field("task_id")?;
    let task_code = task.field("task_code")?;
    let task_rows: BTreeMap<_, _> = task.rows.iter().enumerate()
.map(|(ri, row)| ((row[task_owner].as_str(), row[task_id].as_str()), (ri, row))).collect();
    if task_rows.len() != task.rows.len() {
        return Err("Source activity identities must be unique within each project".into());
    }
    let originals = project_import::preview_workspace(
        source.bytes.clone(), encoding, project_import::ImportContext::from_settings(&first.document.settings),
)?;
    if originals.len() != members.len() {
        return Err("A group export requires complete source projects and both endpoints of every relationship".into());
    }
    let originals: BTreeMap<_, _> = originals.iter()
.map(|item| (item.document.input.project.id.as_str(), &item.document)).collect();

    let mut cells = CellEdits::new();
    let mut dates = BTreeMap::new();
    let mut group_finishes = BTreeMap::new();
    for member in members {
        let doc = member.document;
        let code = doc.input.project.id.as_str();
        let original = originals.get(code).ok_or("Project is outside the original packet")?;
        let &(project_ri, project_row) = project_rows.get(code).ok_or("Missing source project row")?;
        let pid = project_row[project_id].as_str();
        let patched = write_member(member, original, encoding)?;
        let patched_tasks = patched.table("TASK")?;
        let (local_owner, local_id) = (patched_tasks.field("proj_id")?, patched_tasks.field("task_id")?);
        let activities: BTreeMap<_, _> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
        let finish = patched_tasks.field("early_end_date")?;
        let project_finish = patched_tasks.rows.iter().map(|row| row[finish].as_str())
.max().ok_or("Missing calculated project finish")?;
        let scheduled_finish = member.calculation.scheduled_finish().unwrap_or(project_finish);
        group_finishes.insert(pid, scheduled_finish.to_owned());
        edit(&mut cells, project_ti, project_ri, project_row, project.field("scd_end_date")?, scheduled_finish);
        edit(&mut cells, project_ti, project_ri, project_row, project.field("last_recalc_date")?, &doc.input.project.data_date);
        let &(options_ri, options_row) = option_rows.get(pid).ok_or("Missing project schedule options")?;
        let scope = match doc.settings.float_end_date.as_str() {
            "each_project" => "Y",
            "all_projects" => "N",
            _ => return Err("Unsupported finish scope for group XER".into()),
        };
        edit(&mut cells, options_ti, options_ri, options_row, finish_scope, scope);

        // Scheduling an unlocked Not Started group resets Planned and
        // Remaining windows, even when the source Planned Finish diverged.
        let columns = [
            ("target_drtn_hr_cnt", "target_drtn_hr_cnt"),
            ("remain_drtn_hr_cnt", "remain_drtn_hr_cnt"),
            ("early_start_date", "early_start_date"),
            ("early_end_date", "early_end_date"),
            ("late_start_date", "late_start_date"),
            ("late_end_date", "late_end_date"),
            ("restart_date", "early_start_date"),
            ("reend_date", "early_end_date"),
            ("target_start_date", "early_start_date"),
            ("target_end_date", "early_end_date"),
            ("rem_late_start_date", "late_start_date"),
            ("rem_late_end_date", "late_end_date"),
            ("total_float_hr_cnt", "total_float_hr_cnt"),
            ("free_float_hr_cnt", "free_float_hr_cnt"),
        ].into_iter().map(|(target, result)| Ok((task.field(target)?, patched_tasks.field(result)?)))
.collect::<Result<Vec<_>>>()?;
        let start = patched_tasks.field("early_start_date")?;
        let late = patched_tasks.field("late_start_date")?;
        for patched_row in &patched_tasks.rows {
            let &(ri, original_row) = task_rows
.get(&(patched_row[local_owner].as_str(), patched_row[local_id].as_str()))
.ok_or("Missing original TASK identity")?;
            let owner = original_row[task_owner].as_str();
            let source_id = original_row[task_id].as_str();
            if owner != pid || !source_schedule::has_unlocked_zero_work_plan(task, original_row) {
                return Err("Group TASK rows need an unlocked source plan without work quantities".into());
            }
            let activity = activities.get(original_row[task_code].as_str()).ok_or("Missing saved TASK identity")?;
            let calendar = doc.input.calendar_by_id(&activity.calendar).ok_or("Missing saved activity calendar")?;
            let prior = dates.insert((owner, source_id), TaskDates {
                calendar, start: patched_row[start].clone(), finish: patched_row[finish].clone(), late_start: patched_row[late].clone(),
            });
            if prior.is_some() {
                return Err("Duplicate project or activity in group calculation".into());
            }
            for &(target, written) in &columns {
                edit(&mut cells, task_ti, ri, original_row, target, &patched_row[written]);
            }
        }
    }
    if dates.len() != task_rows.len() {
        return Err("The saved group does not cover all source activities".into());
    }

    let predecessor = pred.field("pred_task_id")?;
    let predecessor_project = pred.field("pred_proj_id")?;
    let successor = pred.field("task_id")?;
    let successor_project = pred.field("proj_id")?;
    let kind = pred.field("pred_type")?;
    let lag = pred.field("lag_hr_cnt")?;
    let early_finish = pred.field("aref")?;
    let late_start = pred.field("arls")?;
    let mut edges = BTreeMap::<(_, _), Vec<(TaskKey<'_>, TaskKey<'_>)>>::new();
    for (ri, row) in pred.rows.iter().enumerate() {
        if row[kind] != "PR_FS" || SignedHours::parse(&row[lag])?.minutes() != 0 {
            return Err("Group schedule export covers zero-lag Finish-to-Start relationships".into());
        }
        let p = if row[predecessor_project].is_empty() { &row[successor_project] } else { &row[predecessor_project] };
        let from = (p.as_str(), row[predecessor].as_str());
        let to = (row[successor_project].as_str(), row[successor].as_str());
        let pred_dates = dates.get(&from).ok_or("Missing saved relationship predecessor")?;
        let succ_dates = dates.get(&to).ok_or("Missing saved relationship successor")?;
        edit(&mut cells, pred_ti, ri, row, early_finish, &pred_dates.finish);
        edit(&mut cells, pred_ti, ri, row, late_start, &succ_dates.late_start);
        edges.entry((to.0, succ_dates.calendar.id.as_str())).or_default().push((from, to));
    }

    // Finish scope selects terminal seeds. An edge drives only if its early
    // finish reaches the successor's start on the successor's calendar.
    let mut driving = BTreeMap::<TaskKey<'_>, Vec<TaskKey<'_>>>::new();
    for links in edges.values() {
        let bounds: Vec<_> = links.iter().map(|&(from, to)| (dates[&from].finish.as_str(), dates[&to].start.as_str())).collect();
        let matches = sam_engine::compat::driving_fs_starts(dates[&links[0].1].calendar, &bounds)?;
        for (&(from, to), drives) in links.iter().zip(matches) {
            if drives {
                driving.entry(to).or_default().push(from);
            }
        }
    }
    let mut visit: Vec<_> = dates.iter().filter_map(|(&key, value)| {
        (value.finish == group_finishes[key.0]).then_some(key)
    }).collect();
    let mut longest = BTreeSet::new();
    while let Some(activity) = visit.pop() {
        if longest.insert(activity) {
            visit.extend(driving.get(&activity).into_iter().flatten().copied());
        }
    }
    let flag = task.field("driving_path_flag")?;
    for (key, (ri, row)) in task_rows {
        edit(&mut cells, task_ti, ri, row, flag, if longest.contains(&key) { "Y" } else { "N" });
    }

    let bytes = source_names::patch_cells(&source.bytes, &cells)?;
    if bytes.len() > project_import::MAX_SOURCE_BYTES {
        return Err("Edited group XER exceeds the import limit".into());
    }
    let report = Report { projects: members.len(), activities: task.rows.len(), relationships: pred.rows.len(),
        modified_cells: cells.len(), source_sha256: source.sha256.clone(), sha256: sha256(&bytes), warnings: vec![] };
    Ok(Export { bytes, report })
}
