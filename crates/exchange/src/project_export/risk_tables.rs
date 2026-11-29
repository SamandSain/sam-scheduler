//! Project risk tables (X6): PRORISK and RISKTYPE, written from SAM's risk register. The mapping and its unverified
//! rules are in `crate::risk_compat`. A project with no risks writes neither table. SAM's own cost exposure and activity
//! links have no PRORISK column; `risk_xer` carries them in its SAMRISK companion table.
use super::{Ctx, Record};
use sam_domain::risk;

fn written(ctx: &Ctx) -> Result<Option<crate::risk_compat::Written>, String> {
    if ctx.doc.project_risks.is_empty() {
        return Ok(None);
    }
    let risks = risk::edit_document(ctx.doc).map_err(|e| format!("XER export cannot carry the project risks: {e}. Use SAM project (.sam.json) to keep them"))?;
    let matrix = risk::matrix_of(ctx.doc)?;
    let owner = |id: &str| {
        ctx.resources
.resources
.iter()
.find(|r| r.iter().any(|(k, v)| *k == "rsrc_short_name" && v == id))
.and_then(|r| r.iter().find(|(k, _)| *k == "rsrc_id").map(|(_, v)| v.clone()))
    };
    crate::risk_compat::write(&risks, &matrix, &owner).map(Some)
}

pub(super) fn prorisk(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(written(ctx)?.map(|w| w.risks).unwrap_or_default())
}

pub(super) fn risktype(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(written(ctx)?.map(|w| w.types).unwrap_or_default())
}

/// The export report's note on the risk tables, when the project has risks.
pub(super) fn note(ctx: &Ctx) -> Option<String> {
    let w = written(ctx).ok()??;
    let mut text = format!(
        "Project risks are written as PRORISK ({} rows) and RISKTYPE ({} rows). The status, threat/opportunity, response and probability spellings, the IDs SAM allocates and the owner, category and date columns are unverified against a captured export (CAP-RISK). SAM's cost exposure and activity links have no PRORISK column and travel in SAMRISK.",
        w.risks.len(),
        w.types.len()
);
    for n in &w.notes {
        text.push(' ');
        text.push_str(n);
    }
    Some(text)
}

/// The PRORISK risk_id of every written risk, keyed by the risk's SAM ID (the risk_code SAM wrote).
pub(super) fn risk_ids(ctx: &Ctx) -> Result<std::collections::BTreeMap<String, usize>, String> {
    let cell = |row: &Record, name: &str| row.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()).unwrap_or_default();
    Ok(prorisk(ctx)?
.iter()
.filter_map(|row| Some((cell(row, "risk_code"), cell(row, "risk_id").parse::<usize>().ok()?)))
.collect())
}

/// TASKRISK (the standard activity-to-risk link: task_id, risk_id), one row per activity a risk names, beside the SAMRISK companion that
/// also carries them. A risk's activity outside the project is left out here, as SAMRISK names it by ID.
pub(super) fn taskrisk(ctx: &Ctx) -> Result<Vec<Record>, String> {
    if ctx.doc.project_risks.is_empty() {
        return Ok(Vec::new());
    }
    let ids = risk_ids(ctx)?;
    let risks = risk::edit_document(ctx.doc).map_err(|e| format!("XER export cannot carry the project risks: {e}. Use SAM project (.sam.json) to keep them"))?;
    let mut rows = Vec::new();
    for risk in &risks {
        let (Some(risk_id), mut activities) = (ids.get(&risk.id), risk.activity_ids.clone()) else { continue };
        activities.sort();
        activities.dedup();
        for activity in activities {
            if let Some(task) = ctx.task_ids.get(activity.as_str()) {
                rows.push(row!["task_id"=>task, "risk_id"=>risk_id, "proj_id"=>1000]);
            }
        }
    }
    Ok(rows)
}
