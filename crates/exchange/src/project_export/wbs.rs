//! WBS table (PROJWBS), the WBS refusals and the WBS ID order.
//! Edited by: WBS-ORDER-COPY (seq_num) and any later WBS bundle.
use super::{field, Ctx, Record};
use sam_domain::{schedule::Wbs, workspace::ProjectDocument};
use std::collections::BTreeMap;

/// A WBS node's own code. Sam names a node whose code repeats under other
/// parents after its parent ("P2.A"); the standard behaviour stores only the last part.
pub(super) fn own_code(w: &Wbs) -> &str {
    w.parent
.as_deref()
.and_then(|p| w.id.strip_prefix(p)?.strip_prefix('.'))
.unwrap_or(&w.id)
}

/// Refusal: exactly one root. (The root WBS name is the Project Name in the standard behaviour; SAM keeps both and writes the root's own name.)
/// Returns the root WBS ID.
pub(super) fn check_root(doc: &ProjectDocument) -> Result<String, String> {
    let roots: Vec<_> = doc.input.wbs.iter().filter(|w| w.parent.is_none()).collect();
    if roots.len() != 1 {
        return Err("XER export needs exactly one root WBS".into());
    }
    let root = roots[0];
    // The standard behaviour keeps one name for the project and its root WBS and writes it as the root WBS row's name; a SAM project whose
    // two names differ exports the root WBS Name as it stands.
    let _ = root;
    Ok(root.id.clone())
}

/// Refusals: every WBS code and name fits its field. The root row's code is written as the Project ID
/// (`projwbs`, checked with the Project ID in project.rs), so the root's own code is not checked here.
pub(super) fn check_names(doc: &ProjectDocument) -> Result<(), String> {
    for w in &doc.input.wbs {
        if w.parent.is_some() {
            field(own_code(w), 20, "XER WBS Code")?;
        }
        field(&doc.wbs_names[&w.id], crate::MAX_WBS_NAME, "XER WBS Name")?;
    }
    Ok(())
}

/// WBS nodes ordered by depth then ID, with the 128-level refusal.
pub(super) fn ordered(doc: &ProjectDocument) -> Result<Vec<(usize, &Wbs)>, String> {
    let p = &doc.input;
    let parents: BTreeMap<_, _> = p
.wbs
.iter()
.map(|w| (w.id.as_str(), w.parent.as_deref()))
.collect();
    let mut ordered_wbs = Vec::new();
    for w in &p.wbs {
        let mut depth = 0;
        let mut cursor = w.parent.as_deref();
        while let Some(id) = cursor {
            depth += 1;
            if depth > 127 {
                return Err("XER WBS hierarchy exceeds 128 levels".into());
            }
            cursor = parents[id];
        }
        ordered_wbs.push((depth, w));
    }
    ordered_wbs.sort_by_key(|(depth, w)| (*depth, &w.id));
    Ok(ordered_wbs)
}

/// WBS IDs in `ordered` order, starting at 1001.
pub(super) fn ids<'a>(ordered_wbs: &[(usize, &'a Wbs)]) -> BTreeMap<&'a str, usize> {
    ordered_wbs
.iter()
.enumerate()
.map(|(i, (_, w))| (w.id.as_str(), 1001 + i))
.collect()
}

/// UI-02: the PHASE number of each WBS category value the document's WBS elements use, by name, starting at 1
/// in name order. Empty for a retained-source projection (`retained_rows`): a file keeps its own PHASE records
/// and phase_id, and SAM does not change categories on such a project.
pub(super) fn phase_ids(doc: &ProjectDocument) -> BTreeMap<String, usize> {
    sam_domain::wbs_category::categories_in_use(doc).into_iter().enumerate().map(|(i, name)| (name, i + 1)).collect()
}

/// PHASE (the standard WBS category dictionary) with the values this project uses, columns in the order the 22.12 release writes
/// them (public sample xer-parser/test.xer). The numbers and seq_num are SAM's (unverified against an export;
/// renumbers dictionary records on import).
pub(super) fn phase(ctx: &Ctx) -> Result<Vec<Record>, String> {
    ctx.phase_ids.iter().map(|(name, id)| {
        field(name, crate::MAX_PHASE_NAME, "XER WBS category value")?;
        Ok(row!["phase_id"=>id, "seq_num"=>id, "phase_name"=>name])
    }).collect()
}

/// First PROJEST.proj_est_id SAM writes (numbers its own rows on import).
const FIRST_PROJEST_ID: usize = 8001;

/// estimate, in the 22.12 release / 25.12's column order (`sam_domain::top_down::PROJEST_COLUMNS`). An estimate whose WBS element
/// or resource is no longer exported is left out (it can no longer be applied). The standard behaviour keeps the function point counts,
/// TDI and adjustment as whole numbers, so those cells are rounded half up. A line break or tab in Assumptions and Notes
/// is written as a space: an XER cell holds neither, and the standard encoding is not captured yet.
pub(super) fn projest(ctx: &Ctx) -> Result<Vec<Record>, String> {
    use sam_domain::top_down::{Method, whole_for_compat};
    let resource_ids: BTreeMap<&str, &str> = ctx.resources.resources.iter().filter_map(|row| {
        let get = |k: &str| row.iter().find(|(key, _)| *key == k).map(|(_, v)| v.as_str());
        Some((get("rsrc_short_name")?, get("rsrc_id")?))
    }).collect();
    let mut out = Vec::new();
    for (index, h) in ctx.estimate_history.iter().enumerate() {
        let i = &h.input;
        let Some(wbs) = ctx.wbs_ids.get(i.scope_wbs.as_str()) else { continue };
        let rsrc = match &i.resource_id {
            Some(r) => match resource_ids.get(r.as_str()) {
                Some(id) => (*id).to_owned(),
                None => continue,
            },
            None => String::new(),
        };
        let points = i.function_points.as_ref().filter(|_| i.method == Method::FunctionPoint);
        let units = i.method_units().map(|c| format!("{}.{:02}", c / 100, c % 100)).unwrap_or_default();
        let units = whole_trim(&units);
        let notes: String = h.notes.chars().map(|c| if matches!(c, '\t' | '\r' | '\n') { ' ' } else { c }).collect();
        out.push(row![
            "proj_est_id" => FIRST_PROJEST_ID + index,
            "proj_id" => 1000,
            "wbs_id" => wbs,
            "applied_flag" => if h.applied { "Y" } else { "N" },
            "rsrc_type" => i.kind.compat_code(),
            "est_type" => i.method.compat_code(),
            "est_name" => h.name,
            "rsrc_id" => rsrc,
            "bu_cmplx_value" => "",
            "adj_mult_pct" => i.adjustment_percent.as_deref().map(whole_for_compat).unwrap_or_default(),
            "fp_cnt" => points.and_then(|p| p.final_count().ok()).map(|c| whole_for_compat(&format!("{}.{:02}", c / 100, c % 100))).unwrap_or_default(),
            "fp_cmplx_value" => points.map(|p| whole_for_compat(&p.total_degree_of_influence)).unwrap_or_default(),
            "fp_unadj_cnt" => points.map(|p| whole_for_compat(&p.unadjusted_count)).unwrap_or_default(),
            "est_task_cnt" => h.total_activities,
            "fp_prod_avg_value" => points.map(|p| p.average_productivity.clone()).unwrap_or_default(),
            "est_qty" => units,
            "est_date" => h.date,
            "est_notes" => notes,
        ]);
    }
    Ok(out)
}

/// "400.00" as "400", "400.50" as "400.5".
fn whole_trim(text: &str) -> String {
    match text.split_once('.') {
        Some((whole, part)) => {
            let part = part.trim_end_matches('0');
            if part.is_empty() { whole.to_owned() } else { format!("{whole}.{part}") }
        }
        None => text.to_owned(),
    }
}

pub(super) fn projwbs(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let (doc, p) = (ctx.doc, &ctx.doc.input);
    // seq_num is the node's place among its siblings, so a reordered WBS exports in that order.
    let seq = sam_domain::wbs::sibling_positions(&p.wbs);
    // The top-down estimation weight (CONTROLS-015); 1 where none was set.
    let weights = sam_domain::top_down::read(doc)?.wbs_weights;
    // an element has one, so earlier exports keep their exact columns (the standard column place: after parent_wbs_id).
    let details = |id: &str| ctx.wbs_details.and_then(|m| m.get(id)).cloned().unwrap_or_default();
    let anticipated = ctx.wbs_details.is_some_and(|m| m.values().any(|d| d.anticipated_start.is_some() || d.anticipated_finish.is_some()));
    Ok(ctx.ordered_wbs.iter().map(|(_,w)| {
        let own = details(&w.id);
        let mut record = row![
            "wbs_id"=>ctx.wbs_ids[w.id.as_str()],"proj_id"=>1000,"obs_id"=>super::obs_table::of(ctx, &if w.parent.is_none() { "project".to_string() } else { format!("wbs:{}", w.id) }),"seq_num"=>seq[w.id.as_str()],
            "est_wt"=>weights.get(w.id.as_str()).map_or(sam_domain::top_down::DEFAULT_WEIGHT,String::as_str),"proj_node_flag"=>if w.parent.is_none(){"Y"}else{"N"},"sum_data_flag"=>"N","status_code"=>if w.parent.is_none(){super::project::status_code(doc)}else{own.status.xer_code()},
            "wbs_short_name"=>if w.parent.is_none(){p.project.id.as_str()}else{own_code(w)},"wbs_name"=>doc.wbs_names[&w.id],
            "parent_wbs_id"=>w.parent.as_deref().map(|id|ctx.wbs_ids[id].to_string()).unwrap_or_default()
        ];
        // UI-02: the WBS category value as its PHASE number, in the standard column place (after wbs_name). Written only
        // when the project uses categories, so earlier exports keep their exact columns.
        if !ctx.phase_ids.is_empty() {
            let phase = doc.wbs_categories.get(&w.id).map(|name| ctx.phase_ids[name].to_string()).unwrap_or_default();
            let at = record.iter().position(|(k, _)| *k == "parent_wbs_id").unwrap_or(record.len());
            record.insert(at, ("phase_id", phase));
        }
        if anticipated {
            record.push(("anticip_start_date", own.anticipated_start.unwrap_or_default()));
            record.push(("anticip_end_date", own.anticipated_finish.unwrap_or_default()));
        }
        // only when the project saves a technique for some element, so earlier exports keep their exact columns (the
        // calculated export fills the standard EC_Cmp_pct / EE_Rem_hr then and orders every column to the standard layout). An element
        // with no record has the standard new-element values.
        if !ctx.techniques.is_empty() {
            let (technique, etc) = ctx.techniques.get(w.id.as_str()).cloned().unwrap_or((sam_domain::finance::Technique::Manual, sam_domain::finance::EtcPolicy::Remaining));
            record.extend(sam_domain::finance::compat_cells(&technique, etc));
        }
        record
    }).collect())
}
