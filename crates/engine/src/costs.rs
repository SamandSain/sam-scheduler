use sam_domain::{
    ActivityResult,
    assignments::ResourceAssignment,
    costs::{self, AssignmentCosts, Money},
    currencies::Dictionary,
    schedule::ProjectSnapshot,
    workspace::{LocalResource, ResourceType},
};
pub fn validate(p: &ProjectSnapshot, directory: &[LocalResource]) -> Result<(), String> {
    for r in directory {
        crate::dated_costs::validate_prices(r)?;
        if let Some(price) = &r.flat_price_per_hour {
            price.validate()?;
            if r.resource_type == ResourceType::Material {
                return Err("Flat hourly prices require Labor or Nonlabor; clear the price before changing type".into());
            }
        }
    }
    for a in &p.activities {
        for v in &a.resources {
            if !ResourceAssignment::recognized(v) {
                continue;
            }
            let row = ResourceAssignment::read(v)?;
            if let Some(m) = &row.actual_cost {
                m.validate()?;
                if a.status == "not_started" && costs::decimal(&m.amount)?.0 != 0 {
                    return Err(format!(
                        "Activity {}: Not Started requires zero or absent Actual cost; clear historical cost explicitly before resetting progress",
                        a.id
));
                }
            }
        }
    }
    Ok(())
}
/// Every stored money amount (flat price, dated prices, actual cost) must name a currency in the dictionary.
pub fn validate_currencies(
    p: &ProjectSnapshot,
    directory: &[LocalResource],
    dictionary: &Dictionary,
) -> Result<(), String> {
    for r in directory {
        if let Some(price) = &r.flat_price_per_hour {
            price.validate_in(dictionary)?;
        }
        for row in &r.dated_prices {
            row.price_per_hour.validate_in(dictionary)?;
            for other in row.other_prices.iter().flatten() {
                other.validate_in(dictionary)?;
            }
        }
        // SHIFTS-2: a shifted resource's rate rows name dictionary currencies too.
        for row in r.shift.iter().flat_map(|s| &s.rates) {
            row.price_per_hour.validate_in(dictionary)?;
            for other in row.other_prices.iter().flatten() {
                other.validate_in(dictionary)?;
            }
        }
    }
    for a in &p.activities {
        for v in &a.resources {
            if !ResourceAssignment::recognized(v) {
                continue;
            }
            let row = ResourceAssignment::read(v)?;
            if let Some(m) = &row.actual_cost {
                m.validate_in(dictionary)?;
            }
            if let Some(m) = row.pricing.as_ref().and_then(|p| p.override_price_per_hour.as_ref()) {
                m.validate_in(dictionary)?;
            }
        }
    }
    Ok(())
}
/// Decimal places of the base-currency amount when a report combines two currencies (finer than any display).
pub const COMBINED_PLACES: u32 = 6;
pub fn attach(
    p: &ProjectSnapshot,
    directory: &[LocalResource],
    results: &mut [ActivityResult],
) -> Result<(), String> {
    attach_in(p, directory, results, None)
}
/// Costs read against the currency dictionary: unknown currencies are refused, and an actual and a remaining
/// estimate in different currencies are combined in the base currency at the dictionary's rates.
pub fn attach_with_dictionary(
    p: &ProjectSnapshot,
    directory: &[LocalResource],
    results: &mut [ActivityResult],
    dictionary: &Dictionary,
) -> Result<(), String> {
    validate_currencies(p, directory, dictionary)?;
    attach_in(p, directory, results, Some(dictionary))
}
fn attach_in(
    p: &ProjectSnapshot,
    directory: &[LocalResource],
    results: &mut [ActivityResult],
    dictionary: Option<&Dictionary>,
) -> Result<(), String> {
    validate(p, directory)?;
    let activities: std::collections::BTreeMap<_, _> =
        p.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    for result in results {
        let a = activities.get(result.key.activity.as_str()).ok_or("Unknown cost activity")?;
        if a.resources.is_empty() {
            continue;
        }
        let mut rows = Vec::new();
        for v in &a.resources {
            let row = ResourceAssignment::read(v)?;
            let r = directory
.iter()
.find(|r| r.id == row.resource_id)
.ok_or("Unknown cost resource")?;
            // An override price replaces the flat price; a price type other than 1 has no flat price to read.
            // SHIFTS-3: a shifted resource whose rate rows all state one price of the assignment's type is priced
            // flat at it; otherwise its estimate needs the hours placed in time (the dated-costs report).
            let pricing = row.pricing.clone().filter(|p| !p.is_default());
            let shift_price = |price_type: u8| r.shift.as_ref().and_then(|s| sam_domain::shifts::uniform_price(s, price_type));
            let flat_price = match &pricing {
                Some(p) if p.override_price_per_hour.is_some() => p.override_price_per_hour.as_ref(),
                Some(p) if p.price_type != 1 => shift_price(p.price_type),
                _ => r.flat_price_per_hour.as_ref().or_else(|| shift_price(1)),
            };
            let shift_varies = r.shift.is_some() && flat_price.is_none();
            let estimate = |hours: &str| -> Result<Option<Money>, String> {
                flat_price
.map(|price| {
                        Ok(Money {
                            currency: price.currency.clone(),
                            amount: costs::product(hours, &price.amount)?,
                        })
                    })
.transpose()
            };
            let (mut planned, mut remaining) = (estimate(&row.planned_units_hours)?, estimate(&row.remaining_units_hours)?);
            // A Planned Cost held apart from the units (Global Change, cost_qty_link_flag N) is the estimate.
            if let Some((held_planned, held_remaining)) = row.held_costs() {
                planned = Some(held_planned);
                remaining = held_remaining;
            }
            let actual = row.actual_cost;
            let (at_completion, note) = match (&actual, &remaining) {
                (Some(a), Some(r)) if a.currency == r.currency => (
                    Some(Money {
                        currency: a.currency.clone(),
                        amount: costs::sum(&a.amount, &r.amount)?,
                    }),
                    "Explicit actual plus flat remaining estimate",
),
                (Some(a), Some(r)) if dictionary.is_some() => {
                    let d = dictionary.expect("checked");
                    let to_base = |m: &Money| d.convert_places(&m.amount, &m.currency, &d.base, Some(COMBINED_PLACES));
                    (
                        Some(Money {
                            currency: d.base.clone(),
                            amount: costs::sum(&to_base(a)?, &to_base(r)?)?,
                        }),
                        "Actual and remaining are in different currencies: each was converted to the base currency at the dictionary's exchange rates (rounded to 6 decimal places) and added; stored amounts are unchanged",
)
                }
                (Some(_), Some(_)) => (
                    None,
                    "At completion unknown: actual and remaining currencies differ; no conversion",
),
                (None, None) => (
                    None,
                    "Price and actual cost not entered; estimates and at completion unknown",
),
                (None, Some(_)) => (None, "Actual cost not entered; at completion unknown"),
                (Some(_), None) => (
                    None,
                    "Price not entered; remaining and at completion unknown",
),
            };
            rows.push(AssignmentCosts {
                resource_id: row.resource_id,
                planned,
                remaining,
                actual,
                at_completion,
                note: if shift_varies {
                    "Shift pricing: this resource's prices differ by shift period or effective date, so a flat estimate does not hold. Use the dated-costs report, which prices each working hour at its shift period. Historical actual preserved.".into()
                } else if r.shift.is_some() {
                    note.into()
                } else if pricing.as_ref().is_some_and(|p| p.override_price_per_hour.is_none() && p.price_type != 1 && r.dated_prices.is_empty()) {
                    "Price type 2 to 5 reads a dated rate row; this resource has only a flat price (type 1), so estimates are unknown. Use an override price or dated prices.".into()
                } else if r.dated_prices.is_empty() || pricing.as_ref().is_some_and(|p| p.override_price_per_hour.is_some()) { note.into() } else {
                    "Dated pricing: use the separate dated-costs report for remaining/at-completion costs. Planned cost unavailable; historical actual preserved.".into()
                },
            });
        }
        rows.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
        result.values.insert(
            costs::RESULT_FIELD.into(),
            serde_json::to_string(&rows).map_err(|e| e.to_string())?,
);
    }
    Ok(())
}
