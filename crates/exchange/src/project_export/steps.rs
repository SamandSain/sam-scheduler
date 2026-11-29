//! Activity detail tables: today TASKPROC (activity steps).
//! Edited by: A8-DETAILS and the documents and memos bundle. A new table adds one line to `registry.rs`.
//!
//! Source of the mapping: The 22.12 release XER mapping for TASKPROC, not a
//! capture (the retained release exports hold no step columns beyond proc_id, task_id
//! and proc_name; reference cases is still needed). A legacy local step is
//! written with weight 1; a weighted step keeps its whole weight. `complete_pct`
//! is 100 for a completed step and 0 otherwise. Step templates, work products
//! and their links have no project-level XER table here and still refuse the
//! export (`source_names::require_no_local_data`), so nothing is dropped silently.
//!
//! `proc_descr` carries the step's description as the standard behaviour keeps a memo: SAM's
//! canonical HTML in the standard `<HTML><BODY>` wrapper, as TASKMEMO does (memo_tables.rs);
//! an empty description stays empty. proc_descr is in TASKPROC in every XER version
//! SAM writes (xer_compat_format.tsv: 8.2 to 26.1), so no version drops it.
//! `steps_exchange::steps_from_tables` reads the rows back.
use super::{field, Ctx, Record};
use sam_domain::{activity_details::Record as Detail, rich_text};

/// The standard step name column is 120 characters.
const STEP_NAME_MAX: usize = 120;

/// The local checklist steps: none on an imported project, whose steps are the weighted records typed from its file
///.
fn legacy_steps(doc: &sam_domain::workspace::ProjectDocument) -> Result<Vec<sam_domain::activity_steps::ActivityStep>, String> {
    if doc.source_xer.is_some() { Ok(Vec::new()) } else { sam_domain::activity_steps::edit_document(doc) }
}

/// One step ready to write: owner, name, weight, completion and description, in the
/// order the activity shows them (legacy steps first, then weighted steps).
fn steps(ctx: &Ctx) -> Result<Vec<(String, String, u32, bool, String)>, String> {
    let mut out = Vec::new();
    for s in legacy_steps(ctx.doc)? {
        out.push((s.activity_id, s.name, 1, s.completed, s.description));
    }
    if !ctx.doc.activity_details.is_empty() {
        for r in sam_domain::activity_details::editable(ctx.doc)? {
            if let Detail::Step { activity_id, name, weight, completed, description, .. } = r {
                out.push((activity_id, name, weight, completed, description));
            }
        }
    }
    for (activity, name, ..) in &out {
        field(name, STEP_NAME_MAX, &format!("XER Step name ({activity})"))?;
    }
    Ok(out)
}

/// TASKPROC.proc_descr for a stored description: The standard memo form, empty for none. A
/// value holding a tab or line break cannot be one XER field and is refused.
fn proc_descr(activity: &str, description: &str) -> Result<String, String> {
    if description.is_empty() {
        return Ok(String::new());
    }
    let value = rich_text::to_compat_memo(description);
    if value.contains(['\t', '\r', '\n']) {
        return Err(format!("XER Step description ({activity}): the value holds a tab or line break"));
    }
    Ok(value)
}

/// The TASKPROC ID of every written step, keyed `<activity ID>/<step ID>` (the step field subject
/// ID), in the same order `taskproc` numbers them.
pub(super) fn step_ids(ctx: &Ctx) -> Result<std::collections::BTreeMap<String, usize>, String> {
    let mut keys = Vec::new();
    for s in legacy_steps(ctx.doc)? {
        keys.push(format!("{}/{}", s.activity_id, s.id));
    }
    if !ctx.doc.activity_details.is_empty() {
        for r in sam_domain::activity_details::editable(ctx.doc)? {
            if let Detail::Step { activity_id, id, .. } = r {
                keys.push(format!("{activity_id}/{id}"));
            }
        }
    }
    Ok(keys.into_iter().enumerate().map(|(i, k)| (k, 5001 + i)).collect())
}

pub(super) fn taskproc(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let mut position = std::collections::BTreeMap::<String, usize>::new();
    let mut rows = Vec::new();
    for (i, (activity, name, weight, completed, description)) in steps(ctx)?.into_iter().enumerate() {
        let task = ctx.task_ids.get(activity.as_str()).ok_or("A step names an unknown activity")?;
        let descr = proc_descr(&activity, &description)?;
        let seq = position.entry(activity).or_default();
        rows.push(row![
            "proc_id"=>5001 + i,"task_id"=>task,"proj_id"=>1000,"seq_num"=>*seq,
            "proc_name"=>name,"complete_flag"=>if completed {"Y"} else {"N"},
            "proc_descr"=>descr,"proc_wt"=>weight,"complete_pct"=>if completed {100} else {0}
        ]);
        *seq += 1;
    }
    Ok(rows)
}
