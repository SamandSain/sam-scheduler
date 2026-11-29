//! N32 source-backed detail reads: an imported project's notebook, notes to resources, resource
//! feedback and resource notes come from its retained XER, one object at a time, so a planner can open each
//! when needed. Pure reads of the verified retained bytes; nothing here enters an editable project.
//!
//! Tables (the standard 22.12 schema, ssppm_tables.sql): TASKMEMO (task_id, memo_type_id, proj_id, task_memo) with
//! MEMOTYPE topics, TASKNOTE (task_id, proj_id, task_notes: notes to resources), TASKFDBK (task_id, proj_id,
//! task_fdbk: feedback from resources) and RSRC.rsrc_notes keyed by rsrc_short_name. The standard behaviour stores these as memo
//! (HTML) text; every value goes through the rich-text sanitizer. Unverified against a receipt: that an XER
//! export carries TASKNOTE, TASKFDBK and RSRC.rsrc_notes at all, and the standard read-state ("new") of feedback,
//! which XER does not carry, so source feedback is never shown as new.
use crate::{Table, XerDocument, retained_packet, retained_project, xer_memo};
use sam_domain::{
    activity_details::{FeedbackKind, Record},
    activity_notebook::ActivityNote,
    rich_text,
    workspace::XerSource,
};
use std::collections::BTreeMap;

/// Stable record IDs for the two retained feedback texts of an activity (one row each per task in the standard behaviour).
pub const NOTES_TO_RESOURCES_ID: &str = "source-notes-to-resources";
pub const RESOURCE_FEEDBACK_ID: &str = "source-resource-feedback";

/// The retained task_id of `activity` (TASK.task_code) in this single-project packet.
fn task_of(xer: &XerDocument, project_id: &str, activity: &str) -> Result<String, String> {
    let tasks = xer.table("TASK")?;
    let (id, code, owner) = (tasks.field("task_id")?, tasks.field("task_code")?, tasks.field("proj_id")?);
    let mut found = tasks.rows.iter().filter(|row| row[owner] == project_id && row[code] == activity);
    match (found.next(), found.next()) {
        (Some(row), None) if !row[id].is_empty() => Ok(row[id].clone()),
        (None, _) => Err("Activity not found in the retained source schedule".into()),
        _ => Err("The retained source schedule has no single task for this Activity ID".into()),
    }
}

/// The rows of a task table that belong to `task` in this project (a table without proj_id is task-keyed only).
fn task_rows<'a>(table: &'a Table, task: &str, project_id: &str) -> Result<Vec<&'a Vec<String>>, String> {
    let column = table.field("task_id")?;
    let owner = table.field("proj_id").ok();
    Ok(table.rows.iter()
.filter(|row| row[column] == task && owner.is_none_or(|owner| row[owner] == project_id))
.collect())
}

/// The activity's notebook topics from TASKMEMO, in file order, as safe formatted notes.
pub fn notebook(source: &XerSource, project_code: &str, activity: &str) -> Result<Vec<ActivityNote>, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    let task = task_of(&xer, &project_id, activity)?;
    let Ok(memos) = xer.table("TASKMEMO") else { return Ok(Vec::new()) };
    let selected = Table {
        name: memos.name.clone(),
        fields: memos.fields.clone(),
        rows: task_rows(memos, &task, &project_id)?.into_iter().cloned().collect(),
    };
    let tasks = BTreeMap::from([(task, activity.to_owned())]);
    xer_memo::notes_from_tables(xer.table("MEMOTYPE").ok(), &selected, &tasks)
}

/// Every activity's notebook topics of the project from TASKMEMO, as safe formatted notes, for the project's current
/// an edit adopts the file.
pub fn notebook_all(source: &XerSource, project_code: &str, current_of: &BTreeMap<String, String>) -> Result<Vec<ActivityNote>, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    let Ok(memos) = xer.table("TASKMEMO") else { return Ok(Vec::new()) };
    let tasks = xer.table("TASK")?;
    let (id, code, owner) = (tasks.field("task_id")?, tasks.field("task_code")?, tasks.field("proj_id")?);
    let mut by_task = BTreeMap::new();
    for row in tasks.rows.iter().filter(|row| row[owner] == project_id) {
        if let Some(current) = current_of.get(&row[code]) {
            by_task.insert(row[id].clone(), current.clone());
        }
    }
    let task_at = memos.field("task_id")?;
    let owner_at = memos.field("proj_id").ok();
    let selected = Table {
        name: memos.name.clone(),
        fields: memos.fields.clone(),
        rows: memos.rows.iter()
.filter(|row| by_task.contains_key(&row[task_at]) && owner_at.is_none_or(|at| row[at] == project_id))
.cloned()
.collect(),
    };
    xer_memo::notes_from_tables(xer.table("MEMOTYPE").ok(), &selected, &by_task)
}

/// Every step of the project from TASKPROC (`steps_exchange::XerStep`), for the project's current Activity IDs.
pub fn steps_all(source: &XerSource, project_code: &str, current_of: &BTreeMap<String, String>) -> Result<Vec<crate::steps_exchange::XerStep>, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    let Ok(procs) = xer.table("TASKPROC") else { return Ok(Vec::new()) };
    let tasks = xer.table("TASK")?;
    let (id, code, owner) = (tasks.field("task_id")?, tasks.field("task_code")?, tasks.field("proj_id")?);
    let mut by_task = BTreeMap::new();
    for row in tasks.rows.iter().filter(|row| row[owner] == project_id) {
        if let Some(current) = current_of.get(&row[code]) {
            by_task.insert(row[id].clone(), current.clone());
        }
    }
    let task_at = procs.field("task_id")?;
    let owner_at = procs.field("proj_id").ok();
    let selected = Table {
        name: procs.name.clone(),
        fields: procs.fields.clone(),
        rows: procs.rows.iter()
.filter(|row| by_task.contains_key(&row[task_at]) && owner_at.is_none_or(|at| row[at] == project_id))
.cloned()
.collect(),
    };
    crate::steps_exchange::steps_from_tables(&selected, &by_task)
}

/// The activity's notes to resources (TASKNOTE) and feedback from resources (TASKFDBK) as feedback records.
/// An empty memo is skipped. A task with two rows in either table is refused rather than merged.
pub fn feedback(source: &XerSource, project_code: &str, activity: &str) -> Result<Vec<Record>, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    let task = task_of(&xer, &project_id, activity)?;
    let mut records = Vec::new();
    for (name, column, id, direction) in [
        ("TASKNOTE", "task_notes", NOTES_TO_RESOURCES_ID, FeedbackKind::NoteToResource),
        ("TASKFDBK", "task_fdbk", RESOURCE_FEEDBACK_ID, FeedbackKind::ResourceFeedback),
    ] {
        let Ok(table) = xer.table(name) else { continue };
        let value = table.field(column)?;
        let rows = task_rows(table, &task, &project_id)?;
        if rows.len() > 1 {
            return Err(format!("{name} has more than one row for activity {activity}"));
        }
        for row in rows {
            let text = rich_text::to_plain(&rich_text::from_compat_memo(&row[value])?);
            if text.trim().is_empty() {
                continue;
            }
            if text.len() > 65_536 {
                return Err(format!("{name} text for activity {activity} exceeds 65536 bytes"));
            }
            records.push(Record::Feedback {
                activity_id: activity.into(),
                id: id.into(),
                direction,
                resource_id: String::new(),
                text,
                unread: false,
            });
        }
    }
    Ok(records)
}

/// A resource's notes from RSRC.rsrc_notes, as safe HTML (empty when the resource has none). RSRC is the
/// packet's resource dictionary, so the resource is matched by its Resource ID (rsrc_short_name).
pub fn resource_notes(source: &XerSource, resource: &str) -> Result<String, String> {
    let xer = retained_packet(source)?;
    let table = xer.table("RSRC").map_err(|_| "The retained source schedule has no resources".to_owned())?;
    let code = table.field("rsrc_short_name")?;
    let notes = table.field("rsrc_notes").map_err(|_| "The retained source schedule does not carry resource notes".to_owned())?;
    let mut found = table.rows.iter().filter(|row| row[code] == resource);
    match (found.next(), found.next()) {
        (Some(row), None) => rich_text::from_compat_memo(&row[notes]),
        (None, _) => Err("Resource not found in the retained source schedule".into()),
        _ => Err("The retained source schedule repeats this Resource ID".into()),
    }
}

/// True when the retained packet holds resource records (RSRC rows). A source without them has no retained resource
/// notes, so a resource's notes are the ones SAM keeps on its own directory row.
pub fn retains_resources(source: &XerSource) -> Result<bool, String> {
    let xer = retained_packet(source)?;
    Ok(xer.table("RSRC").is_ok_and(|t| !t.rows.is_empty()))
}

/// UI-03 Link to Default Global Calendar: The standard default calendar in a retained XER, the one CALENDAR row marked
/// default_flag Y that is a Global calendar (clndr_type CA_Base). None when the source marks none or several.
/// Unverified: that the standard choice links to exactly this row.
pub fn default_global_calendar(source: &XerSource) -> Result<Option<String>, String> {
    let xer = retained_packet(source)?;
    let Ok(table) = xer.table("CALENDAR") else { return Ok(None) };
    let (Ok(id), Ok(flag), Ok(kind)) = (table.field("clndr_id"), table.field("default_flag"), table.field("clndr_type")) else {
        return Ok(None);
    };
    let mut marked = table.rows.iter().filter(|row| row[flag] == "Y" && row[kind] == "CA_Base");
    Ok(match (marked.next(), marked.next()) {
        (Some(row), None) if !row[id].is_empty() => Some(row[id].clone()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::{sha256, workspace::XerSource};

    fn source(text: &str) -> XerSource {
        let bytes = text.as_bytes().to_vec();
        XerSource { sha256: sha256(&bytes), encoding: "utf8".into(), bytes }
    }

    fn packet() -> XerSource {
        source(concat!(
            "ERMHDR\t22.12\n",
            "%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t7\tP1\n",
            "%T\tRSRC\n%F\trsrc_id\trsrc_short_name\trsrc_notes\n%R\t1\tCRANE\t<HTML><BODY><P>Book <B>early</B></P></BODY></HTML>\n%R\t2\tLAB\t\n",
            "%T\tTASK\n%F\ttask_id\tproj_id\ttask_code\n%R\t10\t7\tA1000\n%R\t11\t7\tA1010\n",
            "%T\tMEMOTYPE\n%F\tmemo_type_id\tmemo_type\n%R\t9\tNote\n",
            "%T\tTASKMEMO\n%F\tmemo_id\ttask_id\tmemo_type_id\tproj_id\ttask_memo\n%R\t1\t10\t9\t7\tPour <B>slab</B>\n%R\t2\t11\t9\t7\tOther\n",
            "%T\tTASKNOTE\n%F\ttask_id\tproj_id\ttask_notes\n%R\t10\t7\tCheck the forms\n",
            "%T\tTASKFDBK\n%F\ttask_id\tproj_id\ttask_fdbk\n%R\t10\t7\t<HTML><BODY>Forms ready</BODY></HTML>\n%R\t11\t7\t\n",
            "%E\n",
))
    }

    #[test]
    fn one_activity_notebook_is_read_from_taskmemo() {
        let notes = notebook(&packet(), "P1", "A1000").unwrap();
        assert_eq!(notes.len(), 1, "only the requested activity's memo");
        assert_eq!(notes[0].activity_id, "A1000");
        assert_eq!(notes[0].topic, "Note");
        assert_eq!(notes[0].text, "Pour slab");
        assert!(notebook(&packet(), "P1", "MISSING").is_err());
        assert!(notebook(&packet(), "OTHER", "A1000").is_err(), "a different project's packet is refused");
    }

    #[test]
    fn notes_to_resources_and_feedback_are_read_without_marking_them_new() {
        let records = feedback(&packet(), "P1", "A1000").unwrap();
        assert_eq!(records.len(), 2);
        assert!(matches!(&records[0], Record::Feedback { id, direction: FeedbackKind::NoteToResource, text, unread: false, .. }
            if id == NOTES_TO_RESOURCES_ID && text == "Check the forms"));
        assert!(matches!(&records[1], Record::Feedback { id, direction: FeedbackKind::ResourceFeedback, text, unread: false, .. }
            if id == RESOURCE_FEEDBACK_ID && text == "Forms ready"));
        assert!(feedback(&packet(), "P1", "A1010").unwrap().is_empty(), "an empty memo is skipped");
    }

    /// Not run yet.
    #[test]
    fn a_packet_retains_resources_only_with_rsrc_rows() {
        assert!(retains_resources(&packet()).unwrap());
        assert!(!retains_resources(&source("ERMHDR\t22.12\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t7\tP1\n%E\n")).unwrap());
        assert!(!retains_resources(&source("ERMHDR\t22.12\n%T\tRSRC\n%F\trsrc_id\trsrc_short_name\n%E\n")).unwrap(), "a header without rows");
    }

    /// Not run yet.
    #[test]
    fn the_default_global_calendar_is_the_one_marked_global_default() {
        let with = |rows: &str| source(&format!("ERMHDR\t22.12\n%T\tCALENDAR\n%F\tclndr_id\tdefault_flag\tclndr_type\n{rows}%E\n"));
        assert_eq!(default_global_calendar(&with("%R\t5\tY\tCA_Base\n%R\t6\tN\tCA_Base\n%R\t7\tY\tCA_Project\n")).unwrap(), Some("5".into()));
        assert_eq!(default_global_calendar(&with("%R\t5\tY\tCA_Base\n%R\t6\tY\tCA_Base\n")).unwrap(), None, "two defaults: none is chosen");
        assert_eq!(default_global_calendar(&with("%R\t7\tY\tCA_Project\n")).unwrap(), None, "a project calendar is not global");
    }

    #[test]
    fn resource_notes_come_from_rsrc_by_resource_id() {
        assert_eq!(resource_notes(&packet(), "CRANE").unwrap(), "<p>Book <strong>early</strong></p>");
        assert_eq!(resource_notes(&packet(), "LAB").unwrap(), "");
        assert!(resource_notes(&packet(), "NOBODY").is_err());
        let without = source("ERMHDR\t22.12\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t7\tP1\n%T\tRSRC\n%F\trsrc_id\trsrc_short_name\n%R\t1\tCRANE\n%E\n");
        assert!(resource_notes(&without, "CRANE").unwrap_err().contains("does not carry"), "an absent column is said, not read as empty");
    }
}
