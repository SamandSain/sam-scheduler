//! The Notebook, Settings, Resources and Calculations settings of the PROJECT row: The standard columns
//! (domain `project_options`) and the project notebook (MEMOTYPE topics, WBSMEMO rows of the project's root WBS element).
//! A column the file lacks keeps the standard new-project value; a value other than Y or N keeps it too.
use super::{Reader, Result};
use crate::{Table, XerDocument};
use sam_domain::project_options::{NotebookTopic, ProjectOptions};

pub(super) fn read(
    r: &Reader<'_>, xer: &XerDocument, pt: &Table, p: &[String], root_wbs: &str,
    wbs_map: &std::collections::BTreeMap<String, String>, notes: &mut Vec<String>,
) -> Result<ProjectOptions> {
    let mut o = ProjectOptions::default();
    let flag = |column: &str, default: bool| -> Result<bool> {
        Ok(match r.optional(pt, p, column)? {
            Some("Y") => true,
            Some("N") => false,
            _ => default,
        })
    };
    o.use_project_baseline = flag("use_project_baseline_flag", o.use_project_baseline)?;
    o.drive_dates_by_default = flag("def_rollup_dates_flag", o.drive_dates_by_default)?;
    o.multi_assign = flag("rsrc_multi_assign_flag", o.multi_assign)?;
    o.resources_self_assign = flag("rsrc_self_add_flag", o.resources_self_assign)?;
    o.primary_can_complete = flag("allow_complete_flag", o.primary_can_complete)?;
    o.allow_negative_actuals = flag("allow_neg_act_flag", o.allow_negative_actuals)?;
    o.percent_from_steps = flag("step_complete_flag", o.percent_from_steps)?;
    o.link_budget_at_completion = flag("rem_target_link_flag", o.link_budget_at_completion)?;
    o.recalc_actuals_on_percent = flag("act_pct_link_flag", o.recalc_actuals_on_percent)?;
    o.update_units_on_cost = flag("cost_qty_recalc_flag", o.update_units_on_cost)?;
    o.reset_original_to_remaining = flag("reset_planned_flag", o.reset_original_to_remaining)?;
    o.link_actual_this_period = flag("act_this_per_link_flag", o.link_actual_this_period)?;
    o.id_from_selected = flag("task_code_prefix_flag", o.id_from_selected)?;
    if let Some(level) = r.optional(pt, p, "wbs_max_sum_level")?.and_then(|v| v.trim().parse::<u32>().ok()).filter(|v| *v >= 1) {
        o.summarize_to_level = level;
    }
    if let Some(separator) = r.optional(pt, p, "name_sep_char")?.filter(|v| v.chars().count() == 1) {
        o.code_separator = separator.into();
    }
    if let Some(price) = r.optional(pt, p, "def_cost_per_qty")?.filter(|v| !v.is_empty()) {
        // The standard behaviour writes 0.0000; the stored value is the same number without trailing zeros.
        if let Ok(value) = sam_domain::costs::sum(price.trim(), "0") {
            o.default_price_per_unit = value;
        }
    }
    if let Some(unit) = r.optional(pt, p, "def_qty_type")?.and_then(ProjectOptions::time_unit_of) {
        o.default_price_time_unit = unit.into();
    }
    o.notebook = notebook(r, xer, root_wbs, notes)?;
    for (compat_id, code) in wbs_map {
        if compat_id == root_wbs {
            continue;
        }
        let topics = notebook(r, xer, compat_id, notes)?;
        if !topics.is_empty() {
            o.wbs_notebook.insert(sam_domain::project_options::wbs_notebook_key(code), topics);
        }
    }
    Ok(o)
}

/// The project's notebook: the WBSMEMO rows of the root WBS element, one topic each, in file order. An empty memo is
/// skipped. A memo whose type MEMOTYPE does not define, a repeated topic or text the sanitizer refuses stays in the
/// this each was a refusal of the whole file).
fn notebook(r: &Reader<'_>, xer: &XerDocument, root_wbs: &str, notes: &mut Vec<String>) -> Result<Vec<NotebookTopic>> {
    let Ok(memos) = xer.table("WBSMEMO") else { return Ok(Vec::new()) };
    let (Some(wbs), Some(kind), Some(text)) = (memos.field("wbs_id").ok(), memos.field("memo_type_id").ok(), memos.field("wbs_memo").ok()) else {
        return Ok(Vec::new());
    };
    let mut names = std::collections::BTreeMap::new();
    if let Ok(types) = xer.table("MEMOTYPE") {
        let (id, name) = (types.field("memo_type_id")?, types.field("memo_type")?);
        for row in &types.rows {
            names.insert(row[id].clone(), row[name].trim().to_owned());
        }
    }
    let mut out: Vec<NotebookTopic> = Vec::new();
    for row in &memos.rows {
        if row[wbs] != root_wbs {
            continue;
        }
        let Some(topic) = names.get(&row[kind]) else {
            notes.push(format!("WBSMEMO: a project notebook topic uses memo type {}, which MEMOTYPE does not define; it stays in the original file only.", row[kind]));
            continue;
        };
        let html = match sam_domain::rich_text::from_compat_memo(&row[text]) {
            Ok(html) => html,
            Err(reason) => {
                notes.push(format!("WBSMEMO: the project notebook topic {topic:?} stays in the original file only: {reason}"));
                continue;
            }
        };
        if html.is_empty() {
            continue;
        }
        if out.iter().any(|t| t.topic.eq_ignore_ascii_case(topic)) {
            notes.push(format!("WBSMEMO: the project notebook repeats topic {topic:?} (memo type {}); the first is read and the others stay in the original file only.", row[kind]));
            continue;
        }
        out.push(NotebookTopic { topic: topic.clone(), html });
    }
    for column in ["wbs_id", "memo_type_id", "wbs_memo", "proj_id", "wbs_memo_id"] {
        r.used.borrow_mut().entry("WBSMEMO".into()).or_default().insert(column.into());
    }
    Ok(out)
}
