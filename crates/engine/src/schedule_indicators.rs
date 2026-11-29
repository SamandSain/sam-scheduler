use crate::resource_usage::Ratio;
use sam_domain::{
    dated_costs::ExactMoney, earned_value::EarnedValueReport, planned_value::PlannedValueReport,
    schedule_indicators::ScheduleIndicatorRow,
};
use std::collections::{BTreeMap, BTreeSet};

// These are engine-produced exact amounts, not user decimal inputs. In particular,
// an integer product may legitimately exceed the input decimal length bound.
fn derived(text: &str) -> Result<Ratio, String> {
    let (n, d) = text.split_once('/').unwrap_or((text, "1"));
    Ratio::new(
        n.parse().map_err(|_| "Invalid derived schedule amount")?,
        d.parse()
.map_err(|_| "Invalid derived schedule denominator")?,
)
}

pub fn calculate(
    earned: &EarnedValueReport,
    planned: &PlannedValueReport,
) -> Result<Vec<ScheduleIndicatorRow>, String> {
    if earned.project_id != planned.project_id
        || earned.baseline_id != planned.request.baseline_id
        || earned.request.baseline_id != planned.request.baseline_id
        || earned.baseline_name != planned.baseline_name
        || earned.baseline_revision != planned.baseline_revision
        || earned.current_revision != planned.current_revision
        || earned.request.expected_revision != earned.current_revision
        || planned.request.expected_revision != planned.current_revision
        || earned.request.data_date != planned.request.data_date
        || earned.document_sha256 != planned.document_sha256
        || earned.state_sha256 != planned.state_sha256
        || earned.engine_source_sha256 != planned.engine_source_sha256
    {
        return Err("Schedule indicators require the same baseline, revision, Data Date and document/state/source pins".into());
    }
    let mut pv = BTreeMap::new();
    for row in &planned.rows {
        if pv.insert(row.activity_id.as_str(), row).is_some() {
            return Err("Duplicate planned-value activity ID".into());
        }
    }
    let mut seen = BTreeSet::new();
    let mut rows = vec![];
    for e in &earned.rows {
        if !seen.insert(e.activity_id.as_str()) {
            return Err("Duplicate earned-cost activity ID".into());
        }
        let p = pv.remove(e.activity_id.as_str());
        match e.presence.as_str() {
            "matched" | "removed" if p.is_some() => (),
            "added" if p.is_none() => (),
            _ => {
                return Err(
                    "Schedule indicator activity membership differs between reports".into(),
);
            }
        }
        let mut notices = vec![];
        let mut variance = None;
        let mut index = None;
        let planned_value = p.and_then(|p| p.planned_value.clone());
        if e.presence != "matched" {
            notices.push("Schedule comparison unavailable: activity exists on one side only; IDs have no inferred lineage".into());
        } else if let Some((ev, pv)) = e.earned.as_ref().zip(planned_value.as_ref()) {
            if ev.currency != pv.currency {
                notices.push("Schedule comparison unavailable: earned and planned currencies differ; no conversion".into());
            } else {
                let ev = derived(&ev.amount)?;
                let value = derived(&pv.amount)?;
                let positive = ev.excess(value)?;
                let negative = value.excess(ev)?;
                variance = Some(ExactMoney {
                    currency: pv.currency.clone(),
                    amount: if negative.0 == 0 {
                        positive.text()
                    } else {
                        format!("-{}", negative.text())
                    },
                });
                if value.0 == 0 {
                    notices
.push("Schedule performance index undefined: planned value is zero".into());
                } else {
                    index = Some(ev.multiply(Ratio(value.1, value.0))?.text());
                }
            }
        } else {
            if e.earned.is_none() {
                notices.push("Schedule comparison unavailable: earned cost is unknown; see earned-cost row evidence".into());
            }
            if planned_value.is_none() {
                notices.push("Schedule comparison unavailable: planned value is unknown; see planned-value row evidence".into());
            }
        }
        rows.push(ScheduleIndicatorRow {
            activity_id: e.activity_id.clone(),
            presence: e.presence.clone(),
            earned: e.earned.clone(),
            planned_value,
            schedule_variance: variance,
            schedule_performance_index: index,
            notices,
        });
    }
    if !pv.is_empty() {
        return Err("Planned-value activities absent from earned-cost union".into());
    }
    Ok(rows)
}
