use super::{Cell, Metric, Values};
use crate::{
    baseline_controls::exact_difference, cost_network::CostLine, schedule_indicators::Fraction,
};
use sam_domain::{
    assignments::ResourceAssignment, costs, dated_costs::ExactMoney, workspace::ResourceType,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Labor,
    Nonlabor,
    Material,
    Expense,
}

impl Kind {
    pub(super) fn resource(kind: ResourceType) -> Self {
        match kind {
            ResourceType::Labor => Self::Labor,
            ResourceType::Nonlabor => Self::Nonlabor,
            ResourceType::Material => Self::Material,
        }
    }
}

pub(super) fn add_units(out: &mut Values, rows: &[(Kind, &ResourceAssignment)]) {
    use Metric::*;
    for (kind, planned, actual, remaining, total) in [
        (
            Kind::Labor,
            LaborPlannedUnits,
            LaborActualUnits,
            LaborRemainingUnits,
            LaborUnits,
),
        (
            Kind::Nonlabor,
            NonlaborPlannedUnits,
            NonlaborActualUnits,
            NonlaborRemainingUnits,
            NonlaborUnits,
),
    ] {
        let rows = rows.iter().filter(|(k, _)| *k == kind).map(|(_, row)| *row);
        let sum = |which: fn(&ResourceAssignment) -> Option<&str>| {
            rows.clone().try_fold("0".to_owned(), |total, row| {
                costs::sum(&total, which(row)?).ok()
            })
        };
        let planned_units = sum(|r| Some(&r.planned_units_hours));
        let actual_units = sum(|r| r.actual_units_hours.as_deref());
        let remaining_units = sum(|r| Some(&r.remaining_units_hours));
        let at_completion = actual_units
.as_ref()
.zip(remaining_units.as_ref())
.and_then(|(a, r)| costs::sum(a, r).ok());
        for (metric, value) in [
            (planned, planned_units),
            (actual, actual_units),
            (remaining, remaining_units),
            (total, at_completion),
        ] {
            out.put(metric, value.map(Cell::Exact));
        }
    }
    let total = |labor, nonlabor| costs::sum(out.exact(labor)?, out.exact(nonlabor)?).ok();
    let remaining = total(LaborRemainingUnits, NonlaborRemainingUnits);
    let percent = total(LaborActualUnits, NonlaborActualUnits)
.zip(total(LaborUnits, NonlaborUnits))
.and_then(|(actual, total)| ratio(&actual, &total, 100));
    out.put(UnitsPercent, percent.map(Cell::Exact));
    out.put(RemainingTimeUnits, remaining.map(Cell::Exact));
}

pub(super) fn ratio(numerator: &str, denominator: &str, scale: u128) -> Option<String> {
    let (negative, magnitude) = numerator
.strip_prefix('-')
.map_or((false, numerator), |n| (true, n));
    let value = Fraction::from_amount(magnitude)
.ok()?
.divide(Fraction::from_amount(denominator).ok()?)
.ok()?
.multiply(Fraction::new(scale, 1).ok()?)
.ok()?
.text();
    Some(if negative && value != "0" {
        format!("-{value}")
    } else {
        value
    })
}

pub(super) fn money_difference(left: &ExactMoney, right: &ExactMoney) -> Option<ExactMoney> {
    (left.currency == right.currency).then_some(())?;
    Some(ExactMoney {
        currency: left.currency.clone(),
        amount: exact_difference(&left.amount, &right.amount).ok()?,
    })
}

pub(super) fn sum_money<'a>(
    rows: impl Iterator<Item = Option<&'a ExactMoney>>,
    currency: Option<&str>,
) -> Option<ExactMoney> {
    let mut currency = currency;
    let mut values = Vec::new();
    for row in rows {
        let row = row?;
        if currency.is_some_and(|currency| currency != row.currency) {
            return None;
        }
        currency = Some(&row.currency);
        values.push(row.amount.clone());
    }
    Some(ExactMoney {
        currency: currency?.to_owned(),
        amount: sam_engine::sum_exact_cost_amounts(&values).ok()?,
    })
}

pub(super) fn add_costs(out: &mut Values, rows: &[(Kind, &CostLine)], expected: &[Kind]) {
    use Metric::*;
    let currency = rows
.iter()
.flat_map(|(_, row)| [&row.planned, &row.actual, &row.at_completion])
.flatten()
.map(|money| money.currency.as_str());
    let one_currency = currency
.clone()
.next()
.filter(|first| currency.clone().all(|other| other == *first));
    let sum = |kind: Option<Kind>, which: fn(Kind, &CostLine) -> Option<&ExactMoney>| {
        sum_money(
            rows.iter()
.filter(|(k, _)| kind.is_none_or(|kind| kind == *k))
.map(|(k, row)| which(*k, row)),
            // A known, complete empty component is zero when the scope identifies its currency.
            if rows.iter().any(|(k, _)| kind.is_none_or(|kind| kind == *k)) {
                None
            } else {
                one_currency
            },
)
    };
    for (kind, planned, actual, remaining, total) in [
        (
            Kind::Labor,
            LaborPlannedCost,
            LaborActualCost,
            LaborRemainingCost,
            LaborCost,
),
        (
            Kind::Nonlabor,
            NonlaborPlannedCost,
            NonlaborActualCost,
            NonlaborRemainingCost,
            NonlaborCost,
),
        (
            Kind::Material,
            MaterialPlannedCost,
            MaterialActualCost,
            MaterialRemainingCost,
            MaterialCost,
),
        (
            Kind::Expense,
            ExpensePlannedCost,
            ExpenseActualCost,
            ExpenseRemainingCost,
            ExpenseCost,
),
    ] {
        if expected.contains(&kind) {
            out.put(
                planned,
                sum(Some(kind), |_, r| r.planned.as_ref()).map(Cell::Money),
);
            out.put(
                actual,
                sum(Some(kind), |_, r| r.actual.as_ref()).map(Cell::Money),
);
            out.put(
                remaining,
                sum(Some(kind), |_, r| r.remaining.as_ref()).map(Cell::Money),
);
            out.put(
                total,
                sum(Some(kind), |_, r| r.at_completion.as_ref()).map(Cell::Money),
);
        }
    }
    out.put(
        PlannedTotalCost,
        sum(None, |_, r| r.planned.as_ref()).map(Cell::Money),
);
    out.put(
        ActualTotalCost,
        sum(None, |_, r| r.actual.as_ref()).map(Cell::Money),
);
    out.put(
        RemainingTotalCost,
        sum(None, |_, r| r.remaining.as_ref()).map(Cell::Money),
);
    out.put(
        TotalCost,
        sum(None, |_, r| r.at_completion.as_ref()).map(Cell::Money),
);
    out.put(
        BaselineTotalCost,
        sum(None, |kind, line| match kind {
            Kind::Material | Kind::Expense => line.planned.as_ref(),
            Kind::Labor | Kind::Nonlabor => line.at_completion.as_ref(),
        })
.map(Cell::Money),
);
    let percent = out
.money(ActualTotalCost)
.zip(out.money(TotalCost))
.filter(|(actual, total)| actual.currency == total.currency)
.and_then(|(actual, total)| ratio(&actual.amount, &total.amount, 100));
    out.put(CostPercent, percent.map(Cell::Exact));
}

pub(super) fn all_kinds() -> &'static [Kind] {
    &[Kind::Expense, Kind::Labor, Kind::Nonlabor, Kind::Material]
}
