//! Financial-period topic of the reviewed finance report: spending grouped by its date and by the
//! financial period it is linked to. Financial calendars are date dictionaries, not working
//! calendars. Edited by the financial-period bundles only.
use super::{MoneyTotal, money_total};
use sam_domain::{costs::Money, finance::{Edit, Record}};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
pub struct DatedTotal {
    pub date: String,
    pub amount: MoneyTotal,
}
#[derive(Serialize, Deserialize)]
pub struct PeriodTotal {
    pub period_id: Option<String>,
    pub amount: MoneyTotal,
}

/// Spending entries summed per calendar date, in date order.
pub(super) fn spending_by_date(rows: &[Record]) -> Result<Vec<DatedTotal>, String> {
    let mut by_date: BTreeMap<String, Vec<Money>> = BTreeMap::new();
    for row in rows {
        if let Record::Spending { date, amount, .. } = row {
            by_date.entry(date.clone()).or_default().push(amount.clone());
        }
    }
    by_date
.into_iter()
.map(|(date, v)| {
            Ok(DatedTotal {
                date,
                amount: money_total(v)?,
            })
        })
.collect()
}

/// Spending entries summed per linked financial period (entries with no period form one group,
/// listed first), in key order.
pub(super) fn spending_by_period(rows: &[Record]) -> Result<Vec<PeriodTotal>, String> {
    let mut by_period: BTreeMap<Option<String>, Vec<Money>> = BTreeMap::new();
    for row in rows {
        if let Record::Spending {
            amount, period_id, ..
        } = row
        {
            by_period
.entry(period_id.clone())
.or_default()
.push(amount.clone());
        }
    }
    by_period
.into_iter()
.map(|(period_id, v)| {
            Ok(PeriodTotal {
                period_id,
                amount: money_total(v)?,
            })
        })
.collect()
}

/// What one stored period holds: its Data Date, how many assignment rows, the exact actual cost
/// by currency (no combined total across currencies) and the exact actual hours.
#[derive(Serialize, Deserialize)]
pub struct StoredPeriod {
    pub period_id: String,
    pub data_date: String,
    pub row_count: usize,
    pub actual_cost: MoneyTotal,
    pub actual_units_hours: String,
}

/// Preserve period boundaries and the order of cumulative postings.
pub(crate) fn require_history_edit(rows: &[Record], edit: &Edit) -> Result<(), String> {
    let is_stored = |id: &str| rows.iter().any(|r| matches!(r, Record::PeriodPerformance { period_id, .. } if period_id == id));
    match edit {
        Edit::Save { record: Record::PeriodPerformance { .. }, .. } => {
            return Err("Use Store Period Performance to post or replace actuals".into());
        }
        Edit::Save { record: Record::Period { id, calendar_id, start, end, .. }, .. } if is_stored(id) => {
            if rows.iter().any(|r| matches!(r, Record::Period {
                id: old_id, calendar_id: old_calendar, start: old_start, end: old_end, ..
            } if old_id == id && (old_calendar != calendar_id || old_start != start || old_end != end))) {
                return Err("Remove the stored performance before changing the period dates or calendar".into());
            }
        }
        Edit::Remove { key } => {
            if let Some(id) = key.strip_prefix("period:")
                && rows.iter().any(|r| matches!(r, Record::PeriodPerformance { period_id, rows, activities, .. }
                    if period_id == id && (!rows.is_empty() || !activities.is_empty())))
            {
                return Err(sam_domain::finance_periods::DELETE_STORED_REFUSAL.into());
            }
            if let Some(id) = key.strip_prefix("performance:")
                && let Some((calendar, end)) = rows.iter().find_map(|row| match row {
                    Record::Period { id: period_id, calendar_id, end, .. } if period_id == id => Some((calendar_id, end)),
                    _ => None,
                })
                && rows.iter().any(|row| matches!(row, Record::Period {
                    id, calendar_id, end: later_end, ..
                } if calendar_id == calendar && later_end > end && is_stored(id)))
            {
                return Err("Remove later stored periods in this calendar before removing this posting".into());
            }
        }
        _ => {}
    }
    Ok(())
}

/// One summary per stored period, in period order (start date, then ID).
pub(super) fn stored_periods(rows: &[Record]) -> Result<Vec<StoredPeriod>, String> {
    let mut stored = vec![];
    for row in rows {
        let Record::PeriodPerformance { period_id, data_date, rows: held, .. } = row else {
            continue;
        };
        let start = rows
.iter()
.find_map(|r| match r {
                Record::Period { id, start, .. } if id == period_id => Some(start.clone()),
                _ => None,
            })
.unwrap_or_default();
        let mut hours = "0".to_string();
        for h in held.iter().filter_map(|r| r.actual_units_hours.as_deref()) {
            hours = sam_domain::costs::sum(&hours, h)?;
        }
        let costs = held.iter().filter_map(|r| r.actual_cost.clone()).collect();
        stored.push((
            start,
            StoredPeriod {
                period_id: period_id.clone(),
                data_date: data_date.clone(),
                row_count: held.len(),
                actual_cost: money_total(costs)?,
                actual_units_hours: hours,
            },
));
    }
    stored.sort_by(|a, b| (&a.0, &a.1.period_id).cmp(&(&b.0, &b.1.period_id)));
    Ok(stored.into_iter().map(|s| s.1).collect())
}

#[derive(Serialize, Deserialize)]
pub struct ExpensePeriod {
    pub calendar_id: String,
    pub period_id: Option<String>,
    pub currency: String,
    pub planned: String,
}

pub(super) fn expense_period_plan(s: &crate::Session, rows: &[Record]) -> Result<(Vec<ExpensePeriod>, Vec<String>), String> {
    if s.document().activity_expenses.is_empty() || !rows.iter().any(|r| matches!(r, Record::Period { .. })) {
        return Ok((vec![], vec![]));
    }
    let mut calendars = BTreeMap::<&str, Vec<(&str, &str, &str)>>::new();
    for row in rows {
        if let Record::Period { calendar_id, id, start, end, .. } = row {
            calendars.entry(calendar_id).or_default().push((id, start, end));
        }
    }
    let report = s.expense_report_for_review()?;
    let unavailable = report.rows.iter().filter_map(|expense| expense.planned_accrual.unavailable.as_ref()
.map(|reason| format!("{}: {reason}", expense.input.id))).collect();
    let mut plan = Vec::new();
    for (calendar_id, periods) in calendars {
        let mut buckets = BTreeMap::<(Option<&str>, String), Vec<String>>::new();
        for expense in &report.rows {
            for (period, amount) in sam_engine::planned_expense_periods(&expense.planned_accrual, &periods)? {
                buckets.entry((period, amount.currency)).or_default().push(amount.amount);
            }
        }
        for ((period, currency), amounts) in buckets {
            plan.push(ExpensePeriod {
                calendar_id: calendar_id.into(),
                period_id: period.map(str::to_owned),
                currency,
                planned: sam_engine::sum_exact_cost_amounts(&amounts)?,
            });
        }
    }
    Ok((plan, unavailable))
}
