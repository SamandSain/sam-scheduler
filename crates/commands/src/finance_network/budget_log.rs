//! Budget log and budget spread topic of the reviewed finance report (RESOURCES-013): per scope,
//! what the approved and pending log entries total to and what the current budget would be from
//! the log, and the current budget spread over financial periods. Derived output only; the entered
//! original and current budgets are never changed by it. Edited by the budget bundle only.
use sam_domain::{
    costs::Money,
    dated_costs::ExactMoney,
    finance::{Record, Scope},
    finance_budget::{self, LogStatus},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
pub struct LogCurrency {
    pub currency: String,
    /// Signed exact sum of the approved entries.
    pub approved: String,
    /// Signed exact sum of the pending entries; rejected entries are never summed.
    pub pending: String,
}

#[derive(Serialize, Deserialize)]
pub struct LogRow {
    pub scope: Scope,
    pub approved_entries: usize,
    pub pending_entries: usize,
    pub rejected_entries: usize,
    pub by_currency: Vec<LogCurrency>,
    pub original: Option<Money>,
    pub entered_current: Option<Money>,
    /// Original plus the approved entries, when they share the original's currency.
    pub current_from_log: Option<ExactMoney>,
    /// Whether `current_from_log` equals the entered current budget (None when either is unknown).
    pub matches_entered_current: Option<bool>,
    pub notice: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct SpreadPart {
    pub period_id: String,
    pub start: String,
    pub end: String,
    pub days: i64,
    pub amount: Money,
}

#[derive(Serialize, Deserialize)]
pub struct SpreadRow {
    pub scope: Scope,
    pub calendar_id: String,
    pub first_period: String,
    pub last_period: String,
    pub basis: Option<Money>,
    pub parts: Vec<SpreadPart>,
    pub notice: Option<String>,
}

/// One row per scope that has log entries, in first-entry order.
pub(super) fn log_rows(rows: &[Record]) -> Result<Vec<LogRow>, String> {
    let mut scopes: Vec<&Scope> = vec![];
    for r in rows {
        if let Record::BudgetLog { scope, .. } = r {
            if !scopes.contains(&scope) {
                scopes.push(scope);
            }
        }
    }
    let mut out = vec![];
    for scope in scopes {
        let (mut approved_entries, mut pending_entries, mut rejected_entries) = (0, 0, 0);
        let mut sums: BTreeMap<&str, (i128, i128)> = BTreeMap::new();
        for r in rows {
            let Record::BudgetLog { scope: s, currency, amount, status, .. } = r else { continue };
            if s != scope {
                continue;
            }
            let e = sums.entry(currency.as_str()).or_default();
            let v = finance_budget::scaled(amount)?;
            match status {
                LogStatus::Approved => {
                    approved_entries += 1;
                    e.0 = e.0.checked_add(v).ok_or("Budget arithmetic range exceeded")?;
                }
                LogStatus::Pending => {
                    pending_entries += 1;
                    e.1 = e.1.checked_add(v).ok_or("Budget arithmetic range exceeded")?;
                }
                LogStatus::Rejected => rejected_entries += 1,
            }
        }
        let (original, entered_current) = rows
.iter()
.find_map(|r| match r {
                Record::Budget { scope: s, original, current } if s == scope => Some((original.clone(), current.clone())),
                _ => None,
            })
.unwrap_or((None, None));
        let approved_currencies = sums.iter().filter(|(_, v)| v.0 != 0).count();
        let current_from_log = match (&original, approved_currencies) {
            (Some(o), 0) => Some(ExactMoney { currency: o.currency.clone(), amount: finance_budget::text(finance_budget::scaled(&o.amount)?) }),
            (Some(o), 1) if sums.get(o.currency.as_str()).is_some_and(|v| v.0 != 0) => {
                let a = sums[o.currency.as_str()].0;
                let total = finance_budget::scaled(&o.amount)?.checked_add(a).ok_or("Budget arithmetic range exceeded")?;
                Some(ExactMoney { currency: o.currency.clone(), amount: finance_budget::text(total) })
            }
            _ => None,
        };
        let matches_entered_current = match (&current_from_log, &entered_current) {
            (Some(l), Some(c)) if l.currency == c.currency => Some(finance_budget::scaled(&l.amount)? == finance_budget::scaled(&c.amount)?),
            _ => None,
        };
        let notice = current_from_log.is_none().then(|| {
            "No original budget in the approved entries' currency: no current budget from the log; no FX".to_string()
        });
        out.push(LogRow {
            scope: scope.clone(),
            approved_entries,
            pending_entries,
            rejected_entries,
            by_currency: sums
.into_iter()
.map(|(c, (a, p))| LogCurrency { currency: c.to_string(), approved: finance_budget::text(a), pending: finance_budget::text(p) })
.collect(),
            original,
            entered_current,
            current_from_log,
            matches_entered_current,
            notice,
        });
    }
    Ok(out)
}

/// One row per budget spread record, in record order.
pub(super) fn spread_rows(rows: &[Record]) -> Result<Vec<SpreadRow>, String> {
    let periods: Vec<(&str, &str, &str, &str)> = rows
.iter()
.filter_map(|r| match r {
            Record::Period { id, calendar_id, start, end, .. } => Some((id.as_str(), calendar_id.as_str(), start.as_str(), end.as_str())),
            _ => None,
        })
.collect();
    let mut out = vec![];
    for r in rows {
        let Record::BudgetSpread { scope, calendar_id, first_period, last_period } = r else { continue };
        let basis = rows.iter().find_map(|b| match b {
            Record::Budget { scope: s, current, .. } if s == scope => current.clone(),
            _ => None,
        });
        let range = finance_budget::spread_range(calendar_id, first_period, last_period, &periods)?;
        let (parts, notice) = match &basis {
            None => (vec![], Some("The scope has no current budget to spread".to_string())),
            Some(b) => {
                let spread = finance_budget::interpolate(&b.amount, &range)?;
                let parts = range
.iter()
.zip(spread)
.map(|(p, (id, days, amount))| SpreadPart {
                        period_id: id,
                        start: p.1.clone(),
                        end: p.2.clone(),
                        days,
                        amount: Money { currency: b.currency.clone(), amount },
                    })
.collect();
                (parts, None)
            }
        };
        out.push(SpreadRow {
            scope: scope.clone(),
            calendar_id: calendar_id.clone(),
            first_period: first_period.clone(),
            last_period: last_period.clone(),
            basis,
            parts,
            notice,
        });
    }
    Ok(out)
}
