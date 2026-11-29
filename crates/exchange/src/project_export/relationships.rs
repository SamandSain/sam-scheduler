//! Relationship table (TASKPRED).
//! Edited by: bundles that change relationship columns.
use super::{Ctx, Record};

/// Relationships ordered by predecessor then successor.
fn ordered<'a>(ctx: &'a Ctx<'a>) -> Vec<&'a sam_domain::schedule::Relationship> {
    let mut relationships: Vec<_> = ctx.doc.input.relationships.iter().collect();
    relationships.sort_by_key(|r| (&r.predecessor, &r.successor));
    relationships
}

pub(super) fn count(ctx: &Ctx) -> usize {
    ctx.doc.input.relationships.len()
}

pub(super) fn taskpred(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ordered(ctx).iter().enumerate().map(|(i,r)|row![
        "task_pred_id"=>10001+i,"task_id"=>ctx.task_ids[r.successor.as_str()],"pred_task_id"=>ctx.task_ids[r.predecessor.as_str()],
        "proj_id"=>1000,"pred_proj_id"=>1000,"pred_type"=>format!("PR_{}", r.relationship_type),"lag_hr_cnt"=>r.lag_hours
    ]).collect())
}
