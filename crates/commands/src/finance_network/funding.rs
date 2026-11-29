//! Funding topic of the reviewed finance report: funding sources, their parent chain and the
//! project's funding allocations. Edited by the funding bundles only; budget, period and earned
//! value rules live in their own modules beside this one.
use super::{MoneyTotal, money_total};
use sam_domain::finance::Record;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
pub struct FundingRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub direct: MoneyTotal,
    pub subtree: MoneyTotal,
    /// The source's own allocation share in percent, when one is set (RESOURCES-012).
    #[serde(default)]
    pub share_percent: Option<String>,
}

/// One row per funding source, in record order: its own allocation and the allocations of the
/// source and every source below it.
pub(super) fn rows(rows: &[Record]) -> Result<Vec<FundingRow>, String> {
    let parents: BTreeMap<_, _> = rows
.iter()
.filter_map(|r| {
            if let Record::Source { id, parent_id, .. } = r {
                Some((id.as_str(), parent_id.as_deref()))
            } else {
                None
            }
        })
.collect();
    let mut funding = vec![];
    for row in rows {
        if let Record::Source { id, parent_id, .. } = row {
            let direct = rows
.iter()
.filter_map(|r| {
                    if let Record::Funding { source_id, amount, .. } = r {
                        (source_id == id).then(|| amount.clone())
                    } else {
                        None
                    }
                })
.collect();
            let subtree = rows
.iter()
.filter_map(|r| {
                    if let Record::Funding { source_id, amount, .. } = r {
                        let mut at = Some(source_id.as_str());
                        while let Some(cursor) = at {
                            if cursor == id {
                                return Some(amount.clone());
                            }
                            at = parents.get(cursor).copied().flatten();
                        }
                        None
                    } else {
                        None
                    }
                })
.collect();
            let share_percent = rows.iter().find_map(|r| match r {
                Record::Funding { source_id, share_percent, .. } if source_id == id => share_percent.clone(),
                _ => None,
            });
            funding.push(FundingRow {
                id: id.clone(),
                parent_id: parent_id.clone(),
                direct: money_total(direct)?,
                subtree: money_total(subtree)?,
                share_percent,
            });
        }
    }
    Ok(funding)
}

/// Every allocation of the project, summed by currency.
pub(super) fn project_total(rows: &[Record]) -> Result<MoneyTotal, String> {
    money_total(
        rows.iter()
.filter_map(|r| {
                if let Record::Funding { amount, .. } = r {
                    Some(amount.clone())
                } else {
                    None
                }
            })
.collect(),
)
}
