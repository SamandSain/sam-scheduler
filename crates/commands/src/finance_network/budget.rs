//! Budget topic of the reviewed finance report: original and current budgets by scope, the
//! spending entered against each scope and the whole-project spending total. Edited by the budget
//! bundle only.
use super::{MoneyTotal, money_total};
use sam_domain::{
    costs::Money,
    finance::{Record, Scope},
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct BudgetRow {
    pub scope: Scope,
    pub original: Option<Money>,
    pub current: Option<Money>,
    pub direct_spending: MoneyTotal,
    pub unplanned_budget: Option<sam_domain::dated_costs::ExactMoney>,
    pub notice: Option<String>,
}

/// One row per budget record, in record order.
pub(super) fn rows(rows: &[Record]) -> Result<Vec<BudgetRow>, String> {
    let mut budgets = vec![];
    for row in rows {
        if let Record::Budget {
            scope,
            original,
            current,
        } = row
        {
            let direct_spending = money_total(
                rows.iter()
.filter_map(|r| {
                        if let Record::Spending {
                            scope: owner,
                            amount,
..
                        } = r
                        {
                            (scope == owner).then(|| amount.clone())
                        } else {
                            None
                        }
                    })
.collect(),
)?;
            let unplanned_budget = match (current, &direct_spending.total) {
                (Some(current), Some(spend)) if current.currency == spend.currency => {
                    Some(sam_domain::dated_costs::ExactMoney {
                        currency: current.currency.clone(),
                        amount: sam_domain::costs::difference(&current.amount, &spend.amount)?,
                    })
                }
                (Some(current), None) if direct_spending.item_count == 0 => {
                    Some(sam_domain::dated_costs::ExactMoney {
                        currency: current.currency.clone(),
                        amount: current.amount.clone(),
                    })
                }
                _ => None,
            };
            let notice=unplanned_budget.is_none().then(||"Current budget missing or spending currencies differ; no FX or combined balance".into());
            budgets.push(BudgetRow {
                scope: scope.clone(),
                original: original.clone(),
                current: current.clone(),
                direct_spending,
                unplanned_budget,
                notice,
            });
        }
    }
    Ok(budgets)
}

/// Every spending entry of the project, summed by currency.
pub(super) fn spending_total(rows: &[Record]) -> Result<MoneyTotal, String> {
    money_total(
        rows.iter()
.filter_map(|r| {
                if let Record::Spending { amount, .. } = r {
                    Some(amount.clone())
                } else {
                    None
                }
            })
.collect(),
)
}
