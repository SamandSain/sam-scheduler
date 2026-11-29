//! Store Period Performance: derive one financial period's actual units and actual cost per
//! resource assignment from the assignments' current explicit actuals minus what the earlier
//! stored periods of the same financial calendar already hold. Exact decimal arithmetic, no
//! rounding, no FX, no inference. A decrease since the last stored period is refused, never
//! stored as a negative.
use std::collections::BTreeMap;
use sam_domain::{
    assignments::ResourceAssignment,
    costs::{self, Money},
    finance::Record,
    finance_periods::{ActivityRow, Figures, PeriodRow, data_date_day},
    workspace::ProjectDocument,
};

fn is_zero(text: &str) -> bool {
    text.bytes().all(|b| b == b'0' || b == b'.')
}
/// Current cumulative minus the sum of earlier stored values; refuses a decrease.
fn this_period(cumulative: &str, earlier: &[&str], what: &str) -> Result<String, String> {
    let mut before = "0".to_string();
    for e in earlier {
        before = costs::sum(&before, e)?;
    }
    let delta = costs::difference(cumulative, &before)?;
    if delta.starts_with('-') {
        return Err(format!(
            "Actual {what} is lower than the earlier stored periods hold; correct the assignment or remove the later stored periods first"
));
    }
    Ok(if is_zero(&delta) { "0".into() } else { delta })
}

/// Build the record that stores `period_id` from the document's current assignments. Pure; the
/// caller decides whether it saves a new key or explicitly replaces one.
pub fn store_period_performance(
    doc: &ProjectDocument,
    records: &[Record],
    period_id: &str,
    figures: Option<&Figures>,
) -> Result<Record, String> {
    let (calendar, end) = records
.iter()
.find_map(|r| match r {
            Record::Period { id, calendar_id, end, .. } if id == period_id => {
                Some((calendar_id.as_str(), end.as_str()))
            }
            _ => None,
        })
.ok_or("Unknown financial period")?;
    let data_date = doc.input.project.data_date.clone();
    data_date_day(&data_date)?;
    // Earlier stored periods of the same financial calendar (by period end).
    let mut earlier: BTreeMap<(&str, &str), Vec<&PeriodRow>> = BTreeMap::new();
    let mut earlier_activities: BTreeMap<&str, Vec<&ActivityRow>> = BTreeMap::new();
    for r in records {
        let Record::PeriodPerformance { period_id: stored, rows, activities, .. } = r else {
            continue;
        };
        if stored == period_id {
            continue;
        }
        let Some((c, e)) = records.iter().find_map(|p| match p {
            Record::Period { id, calendar_id, end, .. } if id == stored => {
                Some((calendar_id.as_str(), end.as_str()))
            }
            _ => None,
        }) else {
            continue;
        };
        if c != calendar {
            continue;
        }
        if e >= end {
            return Err("A later financial period of this calendar is already stored; remove it before storing this one".into());
        }
        for row in rows {
            earlier.entry((&row.activity_id, &row.resource_id)).or_default().push(row);
        }
        for a in activities {
            earlier_activities.entry(&a.activity_id).or_default().push(a);
        }
    }
    if let Some(figures) = figures {
        return from_figures(figures, &earlier, &earlier_activities, period_id, data_date);
    }
    let mut rows = vec![];
    for activity in &doc.input.activities {
        for value in &activity.resources {
            if !ResourceAssignment::recognized(value) {
                continue; // opaque future assignment kinds are retained, never read
            }
            let a = ResourceAssignment::read(value)?;
            let prior = earlier.get(&(activity.id.as_str(), a.resource_id.as_str())).map(Vec::as_slice).unwrap_or_default();
            let actual_units_hours = match &a.actual_units_hours {
                Some(u) => {
                    let p: Vec<&str> = prior.iter().filter_map(|r| r.actual_units_hours.as_deref()).collect();
                    Some(this_period(u, &p, "units")?)
                }
                None if prior.iter().any(|r| r.actual_units_hours.is_some()) => {
                    return Err(format!("{} / {} has no cumulative actual units, but earlier periods hold units", activity.id, a.resource_id));
                }
                None => None,
            };
            let actual_cost = match &a.actual_cost {
                Some(Money { currency, amount }) => {
                    if prior.iter().filter_map(|r| r.actual_cost.as_ref()).any(|m| m.currency != *currency) {
                        return Err("Actual cost currency differs from an earlier stored period; no FX is performed".into());
                    }
                    let p: Vec<&str> = prior.iter().filter_map(|r| r.actual_cost.as_ref().map(|m| m.amount.as_str())).collect();
                    Some(Money { currency: currency.clone(), amount: this_period(amount, &p, "cost")? })
                }
                None if prior.iter().any(|r| r.actual_cost.is_some()) => {
                    return Err(format!("{} / {} has no cumulative actual cost, but earlier periods hold cost", activity.id, a.resource_id));
                }
                None => None,
            };
            if actual_units_hours.is_some() || actual_cost.is_some() {
                rows.push(PeriodRow {
                    activity_id: activity.id.clone(),
                    resource_id: a.resource_id.clone(),
                    actual_units_hours,
                    actual_cost,
                });
            }
        }
    }
    Ok(Record::PeriodPerformance { period_id: period_id.into(), data_date, rows, activities: vec![] })
}

/// The standard rule on the calculated project's figures: this period = current cumulative minus the earlier
/// stored periods of the calendar, per assignment and per activity; a zero value stores nothing.
fn from_figures(
    figures: &Figures,
    earlier: &BTreeMap<(&str, &str), Vec<&PeriodRow>>,
    earlier_activities: &BTreeMap<&str, Vec<&ActivityRow>>,
    period_id: &str,
    data_date: String,
) -> Result<Record, String> {
    let mut rows = vec![];
    for cum in &figures.rows {
        let prior = earlier.get(&(cum.activity_id.as_str(), cum.resource_id.as_str())).map(Vec::as_slice).unwrap_or_default();
        let units = match &cum.actual_units_hours {
            Some(u) => {
                let p: Vec<&str> = prior.iter().filter_map(|r| r.actual_units_hours.as_deref()).collect();
                Some(this_period(u, &p, "units")?).filter(|v| v != "0")
            }
            None => None,
        };
        let cost = match &cum.actual_cost {
            Some(Money { currency, amount }) => {
                let p: Vec<&str> = prior.iter().filter_map(|r| r.actual_cost.as_ref().map(|m| m.amount.as_str())).collect();
                let v = this_period(amount, &p, "cost")?;
                (v != "0").then(|| Money { currency: currency.clone(), amount: v })
            }
            None => None,
        };
        if units.is_some() || cost.is_some() {
            rows.push(PeriodRow { activity_id: cum.activity_id.clone(), resource_id: cum.resource_id.clone(), actual_units_hours: units, actual_cost: cost });
        }
    }
    let mut activities = vec![];
    for cum in &figures.activities {
        let prior = earlier_activities.get(cum.activity_id.as_str()).map(Vec::as_slice).unwrap_or_default();
        let mut row = ActivityRow { activity_id: cum.activity_id.clone(), ..ActivityRow::default() };
        for (i, (slot, value)) in row.values_mut().into_iter().zip(cum.values()).enumerate() {
            let p: Vec<&str> = prior.iter().map(|r| r.values()[i].as_str()).collect();
            // Earned and planned value may fall back (a lower percent complete); a real stored value is never negative,
            // but a decrease of those two is stored as the signed difference, as the cumulative simply moved.
            let signed = matches!(ActivityRow::FIELDS[i], "bcwp" | "perfm_work_qty" | "bcws" | "sched_work_qty");
            let mut before = "0".to_string();
            for e in &p {
                before = costs::sum(&before, e)?;
            }
            let delta = costs::difference(value, &before)?;
            *slot = if is_zero(&delta) { "0".into() } else if delta.starts_with('-') && !signed {
                return Err(format!("Actual {} of {} is lower than the earlier stored periods hold", ActivityRow::FIELDS[i], cum.activity_id));
            } else { delta };
        }
        if row.values().iter().any(|v| v.as_str() != "0") {
            activities.push(row);
        }
    }
    Ok(Record::PeriodPerformance { period_id: period_id.into(), data_date, rows, activities })
}
