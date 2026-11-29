//! Recalculate Assignment Costs (SCHEDULE-007): every local assignment priced at its current dates.
//!
//! The 22.12 release re-prices an assignment day by day from the price row in
//! effect on each day, in the assignment's price type, and stores the price in effect at the assignment's start.
//! Sam computes that price on demand from the same inputs (`dated_costs`), so this report is what Recalculate
//! would store. Explicit actual costs are shown as entered and never derived or changed.
use sam_domain::{
    assignments::ResourceAssignment,
    cost_recalc::RecalculatedAssignment,
    costs::{self, Money},
    currencies::Dictionary,
    dated_costs::ExactMoney,
    schedule::{ProjectSnapshot, ScheduleSettings},
    workspace::LocalResource,
};

pub fn recalculate(
    p: &ProjectSnapshot,
    settings: &ScheduleSettings,
    directory: &[LocalResource],
    dictionary: Option<&Dictionary>,
) -> Result<Vec<RecalculatedAssignment>, String> {
    let dated = match dictionary {
        Some(d) => crate::dated_costs::calculate_with_dictionary(p, settings, directory, d)?,
        None => crate::dated_costs::calculate(p, settings, directory)?,
    };
    let mut out = Vec::with_capacity(dated.len());
    for row in dated {
        let activity = p.activities.iter().find(|a| a.id == row.activity_id).ok_or("Unknown activity")?;
        let assignment = activity
.resources
.iter()
.filter(|v| ResourceAssignment::recognized(v))
.map(ResourceAssignment::read)
.collect::<Result<Vec<_>, _>>()?
.into_iter()
.find(|a| a.resource_id == row.resource_id)
.ok_or("Missing assignment")?;
        let resource = directory.iter().find(|r| r.id == row.resource_id).ok_or("Unknown resource")?;
        let override_price = row.pricing.as_ref().and_then(|p| p.override_price_per_hour.as_ref());
        let price_type = row.pricing.as_ref().map_or(1, |p| p.price_type);
        // A flat-priced resource at price type 1 has one price on every date (the dated report leaves it unknown).
        let role_priced = row.pricing.as_ref().is_some_and(|p| p.rate_role.is_some());
        let flat = resource
.flat_price_per_hour
.as_ref()
.filter(|_| override_price.is_none() && !role_priced && resource.dated_prices.is_empty() && price_type == 1);
        let (price_at_start, price_changes, remaining, at_completion, note) = if let Some(price) = flat {
            let amount = costs::product(&assignment.remaining_units_hours, &price.amount)?;
            let remaining = ExactMoney { currency: price.currency.clone(), amount };
            let at_completion = match &assignment.actual_cost {
                Some(a) if a.currency == price.currency => {
                    Some(ExactMoney { currency: a.currency.clone(), amount: costs::sum(&a.amount, &remaining.amount)? })
                }
                _ => None,
            };
            (Some(price.clone()), false, Some(remaining), at_completion, "Flat price on every date".to_string())
        } else {
            let mut prices = row.intervals.iter().map(|i| i.price_per_hour.clone());
            let first: Option<Option<Money>> = prices.next();
            let changes = first.as_ref().is_some_and(|f| prices.any(|p| &p != f));
            (first.flatten(), changes, row.remaining.clone(), row.at_completion.clone(), row.note.clone())
        };
        out.push(RecalculatedAssignment {
            activity_id: row.activity_id,
            resource_id: row.resource_id,
            price_type,
            rate_source: if override_price.is_some() {
                "override"
            } else if row.pricing.as_ref().is_some_and(|p| p.rate_role.is_some()) {
                "role"
            } else {
                "resource"
            }
.into(),
            price_at_start,
            price_changes,
            remaining,
            actual: assignment.actual_cost,
            at_completion,
            overtime_factor: assignment.overtime_factor,
            note,
        });
    }
    Ok(out)
}
