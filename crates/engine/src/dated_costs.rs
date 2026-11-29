use crate::{
    calendar::{HORIZON_DAYS, WorkCalendar, date},
    resource_usage::Ratio,
};
use chrono::TimeDelta;
use sam_domain::{
    assignments::{RESULT_FIELD, ResourceAssignment, ResourceCalculation},
    currencies::Dictionary,
    dated_costs::{CostInterval, DatedAssignmentCost, ExactMoney},
    schedule::{ProjectSnapshot, ScheduleSettings},
    workspace::{LocalResource, ResourceType},
};
use std::collections::BTreeMap;
const ZERO: Ratio = Ratio(0, 1);

pub(crate) fn validate_prices(r: &LocalResource) -> Result<(), String> {
    if r.dated_prices.is_empty() {
        return Ok(());
    }
    if r.resource_type == ResourceType::Material || r.flat_price_per_hour.is_some() {
        return Err("Dated prices require Labor/Nonlabor and no flat price; explicitly clear the old pricing mode first".into());
    }
    let mut previous = None;
    let currency = &r.dated_prices[0].price_per_hour.currency;
    for row in &r.dated_prices {
        let effective = crate::calendar::effective_instant(&row.effective)?;
        row.price_per_hour.validate()?;
        if previous.is_some_and(|p| p >= effective) {
            return Err("Dated prices must have strictly increasing unique effective dates".into());
        }
        if &row.price_per_hour.currency != currency {
            return Err(
                "One dated price table must use one currency; no conversion is performed".into(),
);
        }
        if row.other_prices.len() > usize::from(sam_domain::dated_costs::PRICE_TYPES) - 1 {
            return Err("A rate row holds price types 1 to 5: price 1 and at most four more".into());
        }
        for other in row.other_prices.iter().flatten() {
            other.validate()?;
            if &other.currency != currency {
                return Err("Every price type of one dated price table must use one currency; no conversion is performed".into());
            }
        }
        previous = Some(effective);
    }
    // Max Units/Time: every row states it or none does (rows always carry one).
    let stated = r.dated_prices.iter().filter(|row| row.max_units_per_hour.is_some()).count();
    if stated != 0 && stated != r.dated_prices.len() {
        return Err("Max Units/Time must be stated on every rate row of a table or on none".into());
    }
    for row in &r.dated_prices {
        if let Some(max) = &row.max_units_per_hour {
            sam_domain::resource_usage::validate_capacity(max)?;
        }
    }
    Ok(())
}

/// The overtime cost of an assignment's actual overtime hours, from the 22.12 release behaviour: hours x the
/// average daily price over the actual period x the assignment's overtime factor; a blank factor gives zero.
/// The actual period is each working day from the activity's actual start up to the Data Date; the price of a day
/// is the override, else the assignment's price type at the rate row in effect that day. Unknown (None) when the
/// activity has no actual start, no working day falls in the period, or a day is unpriced.
#[allow(clippy::too_many_arguments)]
fn overtime_cost(
    cal: &WorkCalendar,
    actual_start: Option<&str>,
    data_date: chrono::NaiveDateTime,
    r: &LocalResource,
    override_price: Option<&sam_domain::costs::Money>,
    price_type: u8,
    hours: Ratio,
    factor: Option<&str>,
    currency: Option<&str>,
) -> Result<Option<ExactMoney>, String> {
    let Some(currency) = currency else { return Ok(None) };
    let amount = match factor {
        None => ZERO,
        Some(f) => {
            let Some(start) = actual_start else { return Ok(None) };
            let start = chrono::NaiveDateTime::parse_from_str(start, "%Y-%m-%d %H:%M")
.map_err(|_| "Invalid actual start".to_string())?
.date();
            let (mut day, end) = (start, data_date.date());
            let (mut sum, mut days) = (ZERO, 0u128);
            while day < end {
                let midnight = day.and_hms_opt(0, 0, 0).ok_or("Invalid overtime day")?;
                if (0..24).any(|h| cal.working_at(midnight + TimeDelta::hours(h))) {
                    let stamp = midnight.format("%Y-%m-%d %H:%M").to_string();
                    let index = r.dated_prices.partition_point(|p| p.effective <= stamp);
                    let price = match (override_price, &r.shift) {
                        (Some(o), _) => Some(Ratio::parse(&o.amount)?),
                        // SHIFTS-3: a shifted resource's price on a day is the average over that day's working hours
                        // of the shift period covering each hour (SAM's rule; the standard overtime price for a shifted
                        // resource is not captured). Unknown when any working hour is unpriced.
                        (None, Some(shift)) => shift_day_price(cal, shift, midnight, price_type)?,
                        (None, None) => index
.checked_sub(1)
.and_then(|i| r.dated_prices[i].price_of_type(price_type))
.map(|p| Ratio::parse(&p.amount))
.transpose()?,
                    };
                    let Some(price) = price else { return Ok(None) };
                    sum = sum.add(price)?;
                    days += 1;
                }
                day += TimeDelta::days(1);
            }
            if days == 0 {
                return Ok(None);
            }
            hours
.multiply(sum.multiply(Ratio::new(1, days)?)?)?
.multiply(Ratio::parse(f)?)?
        }
    };
    Ok(Some(ExactMoney { currency: currency.into(), amount: amount.text() }))
}

/// SHIFTS-3: the average price of `price_type` over the working hours of the day starting at `midnight`, each hour
/// priced at the shift rate row in effect then for the period covering it. None when the day has no working hour or
/// any working hour is unpriced.
fn shift_day_price(
    cal: &WorkCalendar,
    shift: &sam_domain::shifts::ResourceShift,
    midnight: chrono::NaiveDateTime,
    price_type: u8,
) -> Result<Option<Ratio>, String> {
    let (mut sum, mut hours) = (ZERO, 0u128);
    for h in 0..24u32 {
        let at = midnight + TimeDelta::hours(i64::from(h));
        if !cal.working_at(at) {
            continue;
        }
        let stamp = at.format("%Y-%m-%d %H:%M").to_string();
        let Some(price) = sam_domain::shifts::rate_at(shift, &stamp, h).and_then(|row| row.price_of_type(price_type)) else {
            return Ok(None);
        };
        sum = sum.add(Ratio::parse(&price.amount)?)?;
        hours += 1;
    }
    if hours == 0 {
        return Ok(None);
    }
    Ok(Some(sum.multiply(Ratio::new(1, hours)?)?))
}

pub fn calculate(
    p: &ProjectSnapshot,
    settings: &ScheduleSettings,
    directory: &[LocalResource],
) -> Result<Vec<DatedAssignmentCost>, String> {
    calculate_in(p, settings, directory, None)
}

/// Dated costs read against the currency dictionary: unknown currencies are refused, and an actual and a dated
/// remaining estimate in different currencies are added in the base currency, exactly (no rounding).
pub fn calculate_with_dictionary(
    p: &ProjectSnapshot,
    settings: &ScheduleSettings,
    directory: &[LocalResource],
    dictionary: &Dictionary,
) -> Result<Vec<DatedAssignmentCost>, String> {
    crate::costs::validate_currencies(p, directory, dictionary)?;
    calculate_in(p, settings, directory, Some(dictionary))
}

/// An amount of `currency` as an exact amount of the base currency: amount divided by the exchange rate.
fn in_base(dictionary: &Dictionary, currency: &str, amount: Ratio) -> Result<Ratio, String> {
    let (coefficient, scale) = dictionary.rate(currency)?;
    let rate = Ratio::new(coefficient, 10u128.checked_pow(scale).ok_or("Exchange rate out of range")?)?;
    amount.multiply(Ratio::new(rate.1, rate.0)?)
}

fn calculate_in(
    p: &ProjectSnapshot,
    settings: &ScheduleSettings,
    directory: &[LocalResource],
    dictionary: Option<&Dictionary>,
) -> Result<Vec<DatedAssignmentCost>, String> {
    let results = crate::calculate_with_resources(p, settings, directory)?;
    let data_date = date(&p.project.data_date)?;
    let horizon = data_date
.checked_add_signed(TimeDelta::days(HORIZON_DAYS))
.ok_or("Dated cost horizon overflow")?;
    let mut visits = 0i64;
    let mut out = vec![];
    for result in results {
        let a = p
.activities
.iter()
.find(|a| a.id == result.key.activity)
.ok_or("Unknown dated-cost activity")?;
        let Some(text) = result.values.get(RESULT_FIELD) else {
            continue;
        };
        let allocations: Vec<ResourceCalculation> =
            serde_json::from_str(text).map_err(|e| e.to_string())?;
        let assignments = a
.resources
.iter()
.map(|v| ResourceAssignment::read(v).map(|a| (a.resource_id.clone(), a)))
.collect::<Result<BTreeMap<_, _>, _>>()?;
        for row in allocations {
            let r = directory
.iter()
.find(|r| r.id == row.resource_id)
.ok_or("Unknown dated-cost resource")?;
            let assignment = assignments
.get(&row.resource_id)
.ok_or("Missing dated-cost assignment")?;
            let calendar_id = if a.activity_type == "resource_dependent" {
                r.calendar_id
.as_deref()
.ok_or("Missing resource calendar")?
            } else {
                &a.calendar
            };
            let calendar = p.calendar_by_id(calendar_id).ok_or("Unknown allocation calendar")?;
            let cal = WorkCalendar::new(&p.resolved(calendar)?)?;
            let rate = Ratio::parse(&row.remaining_units_per_hour)?;
            let pricing = assignment.pricing.clone().filter(|p| !p.is_default());
            let price_type = pricing.as_ref().map_or(1, |p| p.price_type);
            let override_price = pricing.as_ref().and_then(|p| p.override_price_per_hour.clone());
            // Rate Source = Role: the role's dated rows price the assignment in place of the resource's own prices.
            let role_table: Option<&[sam_domain::dated_costs::DatedPrice]> =
                pricing.as_ref().filter(|p| p.rate_role.is_some() && override_price.is_none()).map(|p| p.role_prices.as_slice());
            let mspdi = r.mspdi_rates.as_ref().filter(|_| r.resource_type == ResourceType::Labor && role_table.is_none());
            let currency = override_price.as_ref().map(|m| m.currency.clone()).or_else(|| {
                role_table.and_then(|t| t.first()).map(|row| row.price_per_hour.currency.clone())
            }).or_else(|| {
                mspdi.map(|sheet| sheet.currency.clone())
            }).or_else(|| {
                r.dated_prices
.first()
.map(|r| r.price_per_hour.currency.clone())
            }).or_else(|| {
                // SHIFTS-2: a shifted resource prices from its shift rate rows (one currency, validated).
                r.shift.as_ref().and_then(|s| s.rates.first()).map(|row| row.price_per_hour.currency.clone())
            });
            let mut known = currency.is_some();
            let (mut units, mut total) = (ZERO, ZERO);
            let mut intervals: Vec<CostInterval> = vec![];
            if rate != ZERO {
                let (mut at, end) = (date(&row.start)?, date(&row.finish)?);
                if at < data_date || end < at || end > horizon {
                    return Err("Dated costs require remaining windows within Data Date + 3660 elapsed days".into());
                }
                visits = visits
.checked_add((end - at).num_hours())
.ok_or("Dated cost range exceeded")?;
                if visits > 2_000_000 {
                    return Err("Dated costs exceed 2000000 assignment civil-hour visits; no partial report".into());
                }
                // CURVES-3 (B17): an unstarted assignment with a curve takes, at the j-th of the window's n working
                // hours, its remaining units times the curve's share of that hour (the standard rule, reference cases); others are flat.
                let curve = match &assignment.distribution {
                    Some(sam_domain::resource_distribution::AssignmentDistribution::Curve { weights, .. }) if a.status == "not_started" => {
                        let mut slots = vec![];
                        let mut t = at;
                        while t < end {
                            if cal.working_at(t) {
                                slots.push(t);
                            }
                            t += TimeDelta::hours(1);
                        }
                        Some((weights.clone(), slots.len(), crate::resource_distribution::first_day_hours(&slots), Ratio::parse(&assignment.remaining_units_hours)?))
                    }
                    _ => None,
                };
                let mut slot = 0usize;
                while at < end {
                    let next = at + TimeDelta::hours(1);
                    if cal.working_at(at) {
                        let rate = match &curve {
                            Some((weights, n, first_day, total)) => total.multiply(crate::resource_distribution::fraction(weights, slot, *n, *first_day)?)?,
                            None => rate,
                        };
                        slot += 1;
                        let stamp = at.format("%Y-%m-%d %H:%M").to_string();
                        // An override price replaces the rates on every date; otherwise the assignment's price type
                        // at the rate row in effect (unpriced when that type is empty at that date). A shifted
                        // resource (SHIFTS-2) takes the row of the shift period covering this hour of the day.
                        let (row_effective, price) = match (&override_price, &r.shift, mspdi) {
                            (Some(o), _, _) => (None, Some(o.clone())),
                            (None, _, _) if role_table.is_some() => {
                                let rows = role_table.unwrap_or_default();
                                let row_index = rows.partition_point(|p| p.effective <= stamp).checked_sub(1);
                                (
                                    row_index.map(|i| rows[i].effective.clone()),
                                    row_index.and_then(|i| rows[i].price_of_type(price_type).cloned()),
)
                            }
                            (None, Some(shift), _) => {
                                match sam_domain::shifts::rate_at(shift, &stamp, chrono::Timelike::hour(&at)) {
                                    Some(row) => (Some(row.effective.clone()), row.price_of_type(price_type).cloned()),
                                    None => (None, None),
                                }
                            }
                            (None, None, Some(sheet)) => sheet.hourly_for_interval(price_type, at, next)?,
                            (None, None, None) => {
                                let row_index = r.dated_prices.partition_point(|p| p.effective <= stamp).checked_sub(1);
                                (
                                    row_index.map(|i| r.dated_prices[i].effective.clone()),
                                    row_index.and_then(|i| r.dated_prices[i].price_of_type(price_type).cloned()),
)
                            }
                        };
                        let cost = price
.as_ref()
.map(|p| rate.multiply(Ratio::parse(&p.amount)?))
.transpose()?;
                        units = units.add(rate)?;
                        if let Some(cost) = cost {
                            total = total.add(cost)?;
                        } else {
                            known = false;
                        }
                        // One row per working hour retains exact allocation and date-boundary evidence.
                        intervals.push(CostInterval {
                            effective: row_effective,
                            start: stamp,
                            finish: next.format("%Y-%m-%d %H:%M").to_string(),
                            units_hours: rate.text(),
                            cost: cost.zip(price.as_ref()).map(|(v, p)| ExactMoney {
                                currency: p.currency.clone(),
                                amount: v.text(),
                            }),
                            price_per_hour: price,
                        });
                    }
                    at = next;
                }
            }
            let overtime_hours = match assignment.actual_overtime_units_hours.as_deref() {
                Some(h) if Ratio::parse(h)? != ZERO => Some(Ratio::parse(h)?),
                _ => None,
            };
            let actual_overtime_cost = match overtime_hours {
                Some(hours) => overtime_cost(
                    &cal,
                    a.actual_start.as_deref(),
                    data_date,
                    r,
                    override_price.as_ref(),
                    price_type,
                    hours,
                    assignment.overtime_factor.as_deref(),
                    currency.as_deref(),
)?,
                None => None,
            };
            if units != Ratio::parse(&assignment.remaining_units_hours)? {
                return Err(
                    "Dated allocation does not equal explicit remaining units; no partial report"
.into(),
);
            }
            // A Planned Cost held apart from the units (Global Change) is the remaining cost the dated report states.
            let (mut currency, mut total, mut known) = (currency, total, known);
            if let Some((_, Some(held))) = assignment.held_costs() {
                total = Ratio::parse(&held.amount)?;
                currency = Some(held.currency);
                known = true;
            }
            let remaining = currency.filter(|_| known).map(|currency| ExactMoney {
                currency,
                amount: total.text(),
            });
            let actual = assignment.actual_cost.clone();
            let at_completion = match (&actual, &remaining) {
                (Some(a), Some(r)) if a.currency == r.currency => Some(ExactMoney {
                    currency: r.currency.clone(),
                    amount: total.add(Ratio::parse(&a.amount)?)?.text(),
                }),
                (Some(a), Some(r)) if dictionary.is_some() => {
                    let d = dictionary.expect("checked");
                    let sum = in_base(d, &a.currency, Ratio::parse(&a.amount)?)?
.add(in_base(d, &r.currency, Ratio::parse(&r.amount)?)?)?;
                    Some(ExactMoney { currency: d.base.clone(), amount: sum.text() })
                }
                _ => None,
            };
            let note = if mspdi.is_some() && known {
                "Microsoft Project standard hourly rate from the selected table. Overtime and per-use charges are excluded."
            } else if mspdi.is_some() {
                "The selected Microsoft Project rate table has missing or unsupported prices, units or change times in the working window."
            } else if !known {
                "Remaining unknown: no override price or dated table, positive work before its first effective date, or the assignment's price type is empty at a date; flat pricing is separate"
            } else if actual.is_none() {
                "Remaining is known; historical actual and at completion are unknown"
            } else if at_completion.as_ref().is_some_and(|c| Some(&c.currency) != remaining.as_ref().map(|r| &r.currency)) {
                "Actual and dated remaining are in different currencies: each was converted exactly to the base currency at the dictionary's exchange rates and added; stored amounts are unchanged"
            } else if at_completion.is_none() {
                "At completion unknown: actual and dated-price currencies differ"
            } else {
                "Explicit historical actual plus exact dated remaining estimate"
            };
            out.push(DatedAssignmentCost {
                activity_id: a.id.clone(),
                resource_id: row.resource_id,
                calendar_id: calendar_id.into(),
                remaining,
                actual,
                at_completion,
                note: note.into(),
                actual_overtime_cost,
                overtime_factor: assignment.overtime_factor.clone(),
                pricing,
                intervals,
            });
        }
    }
    out.sort_by(|a, b| (&a.activity_id, &a.resource_id).cmp(&(&b.activity_id, &b.resource_id)));
    Ok(out)
}
