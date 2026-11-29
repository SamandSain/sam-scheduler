//! Local planned expense projection, not inferred financial-period accounting.
use crate::{
    calendar::{HORIZON_DAYS, WorkCalendar, date},
    resource_usage::Ratio,
};
use chrono::TimeDelta;
use sam_domain::{
    dated_costs::ExactMoney,
    expenses::{ActivityExpense, PlannedAccrual, PlannedExpenseDistribution, PlannedExpenseInterval},
    schedule::Calendar,
};

pub fn uniform_planned_expense(
    expense: &ActivityExpense,
    calendar: &Calendar,
    duration: u32,
    start: &str,
    finish: &str,
) -> Result<PlannedExpenseDistribution, String> {
    expense.validate()?;
    let (units, price) = expense
.planned_units
.as_ref()
.zip(expense.price_per_unit.as_ref())
.ok_or("Planned cost is unknown; no distribution inferred")?;
    let (start, finish) = (date(start)?, date(finish)?);
    if duration == 0 || finish <= start || finish - start > TimeDelta::days(HORIZON_DAYS) {
        return Err("Uniform projection requires positive whole-hour work within the 3660-day calculation horizon".into());
    }
    let cal = WorkCalendar::new(calendar)?;
    if !cal.working_at(start)
        || cal.add(start, i64::from(duration))? != finish
        || cal.hours_between(start, finish)? != i64::from(duration)
    {
        return Err(
            "Uniform projection dates must match the activity calendar and original duration"
.into(),
);
    }
    // Keep original operands typed: a valid derived product may exceed input decimal precision.
    let total = Ratio::parse(units)?.multiply(Ratio::parse(&price.amount)?)?;
    let rate = total.multiply(Ratio(1, u128::from(duration)))?;
    let money = |value: Ratio| ExactMoney {
        currency: price.currency.clone(),
        amount: value.text(),
    };
    let mut spans: Vec<(chrono::NaiveDateTime, chrono::NaiveDateTime, u32)> = vec![];
    let mut at = start;
    while at < finish {
        let next = at + TimeDelta::hours(1);
        if cal.working_at(at) {
            if let Some(last) = spans.last_mut().filter(|s| s.1 == at) {
                last.1 = next;
                last.2 += 1;
            } else {
                spans.push((at, next, 1));
            }
        }
        at = next;
    }
    let mut sum = Ratio(0, 1);
    let mut hours = 0u32;
    let mut intervals = vec![];
    for (start, finish, count) in spans {
        let amount = rate.multiply(Ratio(u128::from(count), 1))?;
        sum = sum.add(amount)?;
        hours = hours.checked_add(count).ok_or("Uniform hours overflow")?;
        intervals.push(PlannedExpenseInterval {
            start: start.format("%Y-%m-%d %H:%M").to_string(),
            finish: finish.format("%Y-%m-%d %H:%M").to_string(),
            working_hours: count,
            amount: money(amount),
        });
    }
    if sum != total || hours != duration {
        return Err("Uniform projection failed exact conservation; no partial distribution".into());
    }
    Ok(PlannedExpenseDistribution {
        basis: "Local ordinary CPM, equal amount per activity-calendar working hour; half-open intervals, exact fractions, no currency rounding; not reference-verified".into(),
        calendar_id: calendar.id.clone(), working_hours: duration,
        amount_per_hour: money(rate), total: money(total), intervals,
    })
}

/// Allocate one projected expense over inclusive financial periods, retaining the amount outside them.
pub fn planned_expense_periods<'a>(
    accrual: &PlannedAccrual,
    periods: &[(&'a str, &str, &str)],
) -> Result<Vec<(Option<&'a str>, ExactMoney)>, String> {
    use std::collections::BTreeMap;
    if let Some(event) = &accrual.event {
        let day = chrono::NaiveDateTime::parse_from_str(&event.date, "%Y-%m-%d %H:%M")
.map_err(|_| "Planned expense event has an invalid date")?.date().format("%Y-%m-%d").to_string();
        let period = periods.iter().find(|(_, start, end)| *start <= day.as_str() && day.as_str() <= *end);
        return Ok(vec![(period.map(|p| p.0), ExactMoney {
            currency: event.amount.currency.clone(),
            amount: event.amount.amount.clone(),
        })]);
    }
    let Some(distribution) = &accrual.distribution else { return Ok(vec![]) };
    let periods = periods.iter().map(|(id, start, end)| {
        let start = date(&format!("{start} 00:00"))?;
        let end = date(&format!("{end} 00:00"))? + TimeDelta::days(1);
        Ok((*id, start, end))
    }).collect::<Result<Vec<_>, String>>()?;
    let mut minutes = BTreeMap::<Option<&str>, u128>::new();
    for interval in &distribution.intervals {
        let start = date(&interval.start)?;
        let end = date(&interval.finish)?;
        let mut outside = (end - start).num_minutes();
        for &(period, from, until) in &periods {
            let covered = (end.min(until) - start.max(from)).num_minutes();
            if covered > 0 {
                *minutes.entry(Some(period)).or_default() += covered as u128;
                outside -= covered;
            }
        }
        if outside < 0 {
            return Err("Overlapping financial periods in planned expense projection".into());
        }
        if outside > 0 {
            *minutes.entry(None).or_default() += outside as u128;
        }
    }
    let price = &distribution.amount_per_hour;
    minutes.into_iter().map(|(period_id, minute_count)| {
        let amount = Ratio::parse(&price.amount)?.multiply(Ratio::new(minute_count, 60)?)?;
        Ok((period_id, ExactMoney { currency: price.currency.clone(), amount: amount.text() }))
    }).collect()
}


#[cfg(test)]
#[test]
fn planned_expenses_split_at_midnight_and_preserve_outside_cost() {
    let exact = |amount: &str| ExactMoney { currency: "USD".into(), amount: amount.into() };
    let accrual = PlannedAccrual {
        event: None, unavailable: None,
        distribution: Some(PlannedExpenseDistribution {
            basis: String::new(), calendar_id: "W".into(), working_hours: 3,
            amount_per_hour: exact("2/3"), total: exact("2"),
            intervals: vec![PlannedExpenseInterval {
                start: "2027-01-30 23:00".into(), finish: "2027-01-31 02:00".into(),
                working_hours: 3, amount: exact("2"),
            }],
        }),
    };
    let plan = planned_expense_periods(&accrual, &[("JAN", "2027-01-01", "2027-01-30")]).unwrap();
    assert_eq!(plan[0].0, None);
    assert_eq!(plan[0].1.amount, "4/3");
    assert_eq!(plan[1].0, Some("JAN"));
    assert_eq!(plan[1].1.amount, "2/3");
}
