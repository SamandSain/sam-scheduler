use super::{Ctx, table};
use crate::{TextEncoding, document_xer::{WriteContext, allocate}};
use sam_domain::activity_details::{self, Record};
use std::collections::{BTreeMap, BTreeSet};

/// The DOCUMENT doc_id of every work product, keyed by its ID, as `write` allocates them.
pub(super) fn document_ids(ctx: &Ctx) -> Result<BTreeMap<String, usize>, String> {
    let mut occupied = BTreeSet::new();
    let mut ids = BTreeMap::new();
    for r in &activity_details::editable(ctx.doc)? {
        if let Record::Document { id, .. } = r {
            let numeric = allocate(Some(id), &mut occupied)?;
            ids.insert(id.clone(), numeric.parse::<usize>().map_err(|_| format!("Document {id} has no numeric XER ID"))?);
        }
    }
    Ok(ids)
}

pub(super) fn write(ctx: &Ctx, lines: &mut Vec<String>) -> Result<(), String> {
    let records = activity_details::editable(ctx.doc)?;
    let tasks = ctx.task_ids.iter().map(|(&code, id)| (code.to_owned(), id.to_string())).collect();
    let wbs = ctx.wbs_ids.iter().map(|(&code, id)| (code.to_owned(), id.to_string())).collect();
    let context = WriteContext { project: "1000", version: "22.12", encoding: TextEncoding::Windows1252, tasks: &tasks, wbs: &wbs };
    let mut occupied = BTreeSet::new();
    let mut ids = BTreeMap::new();
    for r in &records {
        if let Record::Document { id, .. } = r {
            ids.insert(id.clone(), allocate(Some(id), &mut occupied)?);
        }
    }
    let mut documents = Vec::new();
    let mut assignments = Vec::new();
    occupied.clear();
    for r in &records {
        match r {
            Record::Document { .. } => documents.push(context.document(r, &ids)?),
            Record::Link { source_id, .. } => assignments.push(context.assignment(r, &ids, allocate(source_id.as_deref(), &mut occupied)?)?),
            _ => {}
        }
    }
    // The 25.12 release's columns, in its order, with what it writes for a document made in the project (capops3 capture, a document
    // assigned to A1010: doc_seq_num 0, deliv_flag N, version 1, DM_Local, today's date, a TASKDOC that names the activity's
    let date = format!("{} 00:00", ctx.exported_on);
    let wbs_of_task: BTreeMap<String, String> = ctx
.tasks
.iter()
.filter_map(|a| Some((ctx.task_ids.get(a.id.as_str())?.to_string(), ctx.wbs_ids.get(a.wbs.as_str())?.to_string())))
.collect();
    let documents = documents
.into_iter()
.map(|row| {
            let given = |key: &str| row.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()).unwrap_or_default();
            DOCUMENT_COLUMNS
.iter()
.map(|&column| {
                    let value = match column {
                        "doc_seq_num" => "0".to_owned(),
                        "deliv_flag" => "N".to_owned(),
                        "doc_date" => date.clone(),
                        "version_name" => "1".to_owned(),
                        "doc_mgmt_type" => "DM_Local".to_owned(),
                        other => given(other),
                    };
                    (column, value)
                })
.collect::<Vec<_>>()
        })
.collect();
    let assignments = assignments
.into_iter()
.map(|row| {
            let given = |key: &str| row.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()).unwrap_or_default();
            TASKDOC_COLUMNS
.iter()
.map(|&column| {
                    let value = match column {
                        "wbs_id" if given("wbs_id").is_empty() => wbs_of_task.get(&given("task_id")).cloned().unwrap_or_default(),
                        "wp_flag" if given("wp_flag").is_empty() => "N".to_owned(),
                        other => given(other),
                    };
                    (column, value)
                })
.collect::<Vec<_>>()
        })
.collect();
    table(lines, "DOCUMENT", documents);
    table(lines, "TASKDOC", assignments);
    Ok(())
}

/// DOCUMENT and TASKDOC as the 25.12 release writes them (column order of its own export).
const DOCUMENT_COLUMNS: [&str; 19] = [
    "doc_id", "doc_seq_num", "deliv_flag", "doc_name", "parent_doc_id", "proj_id", "doc_status_id", "doc_catg_id", "doc_date",
    "version_name", "guid", "tmpl_guid", "doc_short_name", "author_name", "private_loc", "public_loc", "doc_mgmt_type",
    "cr_external_doc_key", "doc_content",
];
const TASKDOC_COLUMNS: [&str; 6] = ["taskdoc_id", "doc_id", "proj_id", "wbs_id", "wp_flag", "task_id"];
