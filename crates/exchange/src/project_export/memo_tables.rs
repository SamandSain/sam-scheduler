//! Notebook tables: MEMOTYPE (the topics the activity notes use) and TASKMEMO (one
//! The standard the database map has no PROJMEMO table, the project notebook is WBSMEMO with proj_flag Y on the topic; and one row per
//! Edited by: I-RICH-1 and a later notebook bundle.
//!
//! Source of the mapping: the retained release exports (a TASKMEMO row is task_id,
//! memo_type_id, task_memo, and a memo value is wrapped in `<HTML><BODY>` and
//! `</BODY></HTML>`) and the 22.12 release help for the HTML editor. NOT confirmed
//! against an export of a note SAM wrote: reference cases must confirm the extra
//! columns (memo_id, proj_id, seq_num and the per-level flags), the 32-character
//! topic limit and how encodes a line break inside a memo (SAM's value never
//! holds one: the sanitizer writes line breaks as `<br>`).
//!
//! Each note is written as its canonical safe HTML (a plain note is converted to a
//! paragraph), so formatted text, links, tables and images survive an export.
//! Refusals (before any byte is written): an unrecognized note record, a topic name
//! over 32 characters, and a value holding a tab or line break.
use super::{field, Ctx, Record};
use sam_domain::{activity_notebook, rich_text};
use std::collections::BTreeMap;

/// MEMOTYPE.memo_type; the standard notebook topic names are short.
const TOPIC_MAX: usize = 32;
const FIRST_TYPE_ID: usize = 7001;
const FIRST_MEMO_ID: usize = 8001;
const FIRST_WBS_MEMO_ID: usize = 9001;

/// The notes in file order (activity, then topic ID) and the topic names in first-use order.
fn notes(ctx: &Ctx) -> Result<(Vec<activity_notebook::ActivityNote>, Vec<String>), String> {
    let (notes, mut names) = activity_notes(ctx)?;
    for topic in project_topics(ctx) {
        field(&topic.topic, TOPIC_MAX, "XER Project notebook topic")?;
        if !names.iter().any(|t| t.eq_ignore_ascii_case(&topic.topic)) {
            names.push(topic.topic.clone());
        }
    }
    for (_, topics) in wbs_topics(ctx) {
        for topic in topics {
            field(&topic.topic, TOPIC_MAX, "XER WBS notebook topic")?;
            if !names.iter().any(|t| t.eq_ignore_ascii_case(&topic.topic)) {
                names.push(topic.topic.clone());
            }
        }
    }
    Ok((notes, names))
}

/// The notebooks of the WBS elements other than the project's own, in the WBS table's order, with each element's
/// PROJWBS number (an element no longer in the project is not written).
fn wbs_topics<'a>(ctx: &Ctx<'a>) -> Vec<(usize, &'a [sam_domain::project_options::NotebookTopic])> {
    let Some(record) = ctx.doc.project_record.as_ref() else { return Vec::new() };
    ctx.ordered_wbs
.iter()
.filter(|(_, w)| w.parent.is_some())
.filter_map(|(_, w)| {
            // The element's PROJWBS wbs_id (the first tuple field of `ordered_wbs` is its depth, not its number: tfR2).
            record.options.wbs_notebook.get(&sam_domain::project_options::wbs_notebook_key(&w.id))
.filter(|topics| !topics.is_empty())
.map(|topics| (ctx.wbs_ids[w.id.as_str()], topics.as_slice()))
        })
.collect()
}

/// The project's own notebook topics (Project Details > Notebook).
fn project_topics<'a>(ctx: &Ctx<'a>) -> &'a [sam_domain::project_options::NotebookTopic] {
    ctx.doc.project_record.as_ref().map_or(&[][..], |r| r.options.notebook.as_slice())
}

fn activity_notes(ctx: &Ctx) -> Result<(Vec<activity_notebook::ActivityNote>, Vec<String>), String> {
    if ctx.doc.activity_notes.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut notes = activity_notebook::edit_document(ctx.doc).map_err(|e| {
        format!("XER export cannot carry the notebook: {e}. Use SAM project (.sam.json) to keep it")
    })?;
    notes.sort_by_key(|n| (n.activity_id.to_ascii_lowercase(), n.topic_id.to_ascii_lowercase()));
    let mut names: Vec<String> = Vec::new();
    for n in &notes {
        field(&n.topic, TOPIC_MAX, &format!("XER Notebook topic ({})", n.activity_id))?;
        if !names.iter().any(|t| t.eq_ignore_ascii_case(&n.topic)) {
            names.push(n.topic.clone());
        }
    }
    Ok((notes, names))
}

pub(super) fn memotype(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let (notes, names) = notes(ctx)?;
    let used_by_activity = |name: &str| notes.iter().any(|n| n.topic.eq_ignore_ascii_case(name));
    let used_by_project = |name: &str| project_topics(ctx).iter().any(|t| t.topic.eq_ignore_ascii_case(name));
    let wbs = wbs_topics(ctx);
    let used_by_wbs = |name: &str| wbs.iter().any(|(_, topics)| topics.iter().any(|t| t.topic.eq_ignore_ascii_case(name)));
    Ok(names
.iter()
.enumerate()
.map(|(i, name)| {
            row![
                "memo_type_id"=>FIRST_TYPE_ID + i,"seq_num"=>i,"memo_type"=>name,
                "eps_flag"=>"N","proj_flag"=>if used_by_project(name) { "Y" } else { "N" },
                "wbs_flag"=>if used_by_wbs(name) { "Y" } else { "N" },
                "task_flag"=>if used_by_activity(name) { "Y" } else { "N" }
            ]
        })
.collect())
}

pub(super) fn taskmemo(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let (notes, names) = notes(ctx)?;
    let type_id: BTreeMap<String, usize> =
        names.iter().enumerate().map(|(i, n)| (n.to_ascii_lowercase(), FIRST_TYPE_ID + i)).collect();
    let mut rows = Vec::with_capacity(notes.len());
    for (i, n) in notes.iter().enumerate() {
        let task = ctx.task_ids.get(n.activity_id.as_str()).ok_or("A note names an unknown activity")?;
        let html = n.html.clone().unwrap_or_else(|| rich_text::from_plain(&n.text));
        let value = rich_text::to_compat_memo(&html);
        if value.contains(['\t', '\r', '\n']) {
            return Err(format!("XER Note ({}): the value holds a tab or line break", n.activity_id));
        }
        rows.push(row![
            "memo_id"=>FIRST_MEMO_ID + i,"proj_id"=>1000,"task_id"=>task,
            "memo_type_id"=>type_id[&n.topic.to_ascii_lowercase()],"task_memo"=>value
        ]);
    }
    Ok(rows)
}

/// WBSMEMO: the project notebook, on the root WBS element, then each other WBS element's notebook.
pub(super) fn wbsmemo(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let topics = project_topics(ctx);
    let wbs = wbs_topics(ctx);
    if topics.is_empty() && wbs.is_empty() {
        return Ok(Vec::new());
    }
    let (_, names) = notes(ctx)?;
    let root = ctx
.ordered_wbs
.iter()
.find(|(_, w)| w.parent.is_none())
.map(|(_, w)| ctx.wbs_ids[w.id.as_str()])
.ok_or("The project has no root WBS element for its notebook")?;
    let mut rows = Vec::new();
    let elements = std::iter::once((root, topics)).chain(wbs);
    for (element, topics) in elements {
        for topic in topics {
            let position = names.iter().position(|n| n.eq_ignore_ascii_case(&topic.topic)).ok_or("A notebook topic is not in MEMOTYPE")?;
            let value = rich_text::to_compat_memo(&topic.html);
            if value.contains(['\t', '\r', '\n']) {
                return Err(format!("XER WBS notebook ({}): the value holds a tab or line break", topic.topic));
            }
            rows.push(row![
                "wbs_memo_id"=>FIRST_WBS_MEMO_ID + rows.len(),"proj_id"=>1000,"memo_type_id"=>FIRST_TYPE_ID + position,
                "wbs_id"=>element,"wbs_memo"=>value
            ]);
        }
    }
    Ok(rows)
}
