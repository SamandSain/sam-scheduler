//! Per-relationship driving flag (INTERFACE-008, Gantt driving and non-driving lines). A link drives
//! its successor when the date it holds the successor to is the date the successor takes (the same
//! test the Longest Path trace uses). It is saved on the successor as `sam_driving_preds_v1`, the
//! IDs of its driving predecessors joined by a tab, and only where Longest Path membership is
//! calculated (the same admitted networks); elsewhere no flag is saved and the Gantt draws every
//! line alike.
use super::*;

/// Value key written on each activity of an admitted network.
pub const DRIVING_PREDS_KEY: &str = "sam_driving_preds_v1";
/// Separator between predecessor IDs in the saved value.
pub const DRIVING_SEPARATOR: char = '\t';

/// Fill `plan.driving` (one entry per activity) from the calculated dates.
pub(super) fn trace(m: &Model<'_>, plan: &mut longest_path::Plan) {
    let n = m.n();
    plan.driving = vec![String::new(); n];
    if !plan.requested || plan.outside_profile {
        return;
    }
    for i in 0..n {
        let mut ids: Vec<&str> = Vec::new();
        for &e in &m.preds[i] {
            let edge = &m.edges[e];
            if plan.driving_edges[e] && !ids.contains(&&*m.acts[edge.pred].id) {
                ids.push(&*m.acts[edge.pred].id);
            }
        }
        plan.driving[i] = ids.join(&DRIVING_SEPARATOR.to_string());
    }
}

/// Mark the endpoints of the edges that drove the computed dates.
pub(super) fn endpoints(m: &Model<'_>, d: &Dates) -> Result<Vec<u8>> {
    use sam_domain::check_schedule::{FINISH_DRIVES, START_DRIVEN};
    let mut flags = vec![0; m.n()];
    for edge in &m.edges {
        if m.acts[edge.succ].status == Status::Completed || !m.drives(edge, &d.es, &d.ef)? {
            continue;
        }
        if edge.link.to_start() { flags[edge.succ] |= START_DRIVEN; }
        if !edge.link.from_start() { flags[edge.pred] |= FINISH_DRIVES; }
    }
    Ok(flags)
}

/// Save the flag on activity `i` when the network is admitted.
pub(super) fn annotate(plan: &longest_path::Plan, i: usize, values: &mut BTreeMap<String, String>) {
    if plan.requested && !plan.outside_profile {
        if let Some(ids) = plan.driving.get(i) {
            values.insert(DRIVING_PREDS_KEY.into(), ids.clone());
        }
    }
}

/// The IDs of the predecessors that drive an activity, from its saved value.
pub fn driving_predecessors(value: &str) -> Vec<&str> {
    value.split(DRIVING_SEPARATOR).filter(|s| !s.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_value_splits_into_ids_and_empty_means_none() {
        assert_eq!(driving_predecessors("A100\tA110"), ["A100", "A110"]);
        assert!(driving_predecessors("").is_empty());
    }
}
