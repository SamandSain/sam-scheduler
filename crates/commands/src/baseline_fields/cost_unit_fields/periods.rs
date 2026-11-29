use super::super::{
    Cell,
    Metric::*,
    Values,
    amounts::{self, Kind},
};
use super::{exact_money, quantity};
use sam_domain::{
    costs,
    dated_costs::ExactMoney,
    finance::Record,
    finance_periods::{PeriodRow, data_date_day},
    resource_details::MaterialResult,
    workspace::ProjectDocument,
};
use std::collections::{BTreeMap, BTreeSet};

/// Eligible prior postings on the financial calendar of the current Data Date.
pub(in crate::baseline_fields) struct History {
    rows: BTreeMap<String, Vec<PeriodRow>>,
    has_prior: bool,
}

impl History {
    /// None for a project whose retained source is the standard file: The standard behaviour ignores FINTMPL, FINDATES and the project's
    /// Store Period Performance said "There are no financial periods"), so the standard This Period fields have no period to
    /// read there and SAM gives none either. The file's TRSRCFIN rows are admitted only by the reviewed copy
    /// (finance_network/period_admission.rs), which gives the copy its periods.
    pub(in crate::baseline_fields) fn new(doc: &ProjectDocument) -> Option<Self> {
        if doc.source_xer.is_some() || doc.original_source_xer.is_some() {
            return None;
        }
        let records = sam_domain::finance::read(doc).ok()?;
        let day = data_date_day(&doc.input.project.data_date).ok()?;
        let periods = records
.iter()
.filter_map(|record| match record {
                Record::Period {
                    id,
                    calendar_id,
                    start,
                    end,
..
                } => Some((
                    id.clone(),
                    (calendar_id.clone(), start.clone(), end.clone()),
)),
                _ => None,
            })
.collect::<BTreeMap<_, _>>();
        let calendars = periods
.values()
.map(|(calendar, _, _)| calendar)
.collect::<BTreeSet<_>>();
        let covering = periods
.values()
.filter_map(|(calendar, start, end)| (start <= &day && &day <= end).then_some(calendar))
.collect::<BTreeSet<_>>();
        let mut history = Self {
            rows: BTreeMap::new(),
            has_prior: false,
        };
        for record in records {
            let Record::PeriodPerformance {
                period_id,
                data_date,
                rows,
..
            } = record
            else {
                continue;
            };
            let (calendar, _, end) = periods.get(&period_id)?;
            if end >= &day {
                continue;
            }
            let current_calendar = match (covering.len(), calendars.len()) {
                (1, _) => covering.first()?,
                (0, 1) => calendars.first()?,
                _ => return None,
            };
            if calendar != *current_calendar {
                continue;
            }
            if data_date > doc.input.project.data_date {
                return None;
            }
            history.has_prior = true;
            for row in rows {
                history
.rows
.entry(row.activity_id.clone())
.or_default()
.push(row);
            }
        }
        Some(history)
    }

    pub(in crate::baseline_fields) fn add<'a>(
        &self,
        out: &mut Values,
        activities: &BTreeSet<&str>,
        assignment: Option<(&str, Kind)>,
        actuals: impl Fn(
            &str,
            &str,
)
            -> Option<(Kind, Option<&'a str>, Option<&'a sam_domain::costs::Money>)>,
        has_hourly: Option<bool>,
        material: &[&MaterialResult],
        cost_kinds: &BTreeSet<Kind>,
) {
        let mut by_assignment = BTreeMap::<(&str, &str), Vec<&PeriodRow>>::new();
        for (&activity, row) in activities.iter().flat_map(|activity| {
            self.rows
.get(*activity)
.into_iter()
.flatten()
.map(move |row| (activity, row))
        }) {
            if assignment.is_some_and(|(id, _)| id != row.resource_id) {
                continue;
            }
            by_assignment
.entry((activity, &row.resource_id))
.or_default()
.push(row);
        }
        let mut history = BTreeMap::<Kind, Vec<&PeriodRow>>::new();
        let mut unavailable_units = BTreeSet::new();
        let mut unavailable_costs = BTreeSet::new();
        for ((activity, resource), rows) in by_assignment {
            let Some((kind, units, money)) = actuals(activity, resource) else {
                return;
            };
            if units
.and_then(|units| subtract_units(units, &rows))
.is_none()
            {
                unavailable_units.insert(kind);
            }
            if money
.and_then(|money| subtract_cost(&exact_money(money), &rows))
.is_none()
            {
                unavailable_costs.insert(kind);
            }
            history.entry(kind).or_default().extend(rows);
        }
        for (kind, actual_cost, actual_units, period_cost, period_units) in [
            (
                Kind::Labor,
                LaborActualCost,
                LaborActualUnits,
                PeriodLaborCost,
                PeriodLaborUnits,
),
            (
                Kind::Nonlabor,
                NonlaborActualCost,
                NonlaborActualUnits,
                PeriodNonlaborCost,
                PeriodNonlaborUnits,
),
        ] {
            let past = history.get(&kind).map(Vec::as_slice).unwrap_or_default();
            let cost = out
.money(actual_cost)
.filter(|_| !unavailable_costs.contains(&kind))
.and_then(|current| subtract_cost(current, past));
            let units = out
.exact(actual_units)
.filter(|_| !unavailable_units.contains(&kind))
.and_then(|actual| subtract_units(actual, past));
            out.put(period_cost, cost.map(Cell::Money));
            out.put(period_units, units.map(Cell::Exact));
        }
        if !self.has_prior || material.is_empty() && has_hourly.is_some() {
            out.put(PeriodMaterialCost, out.get(MaterialActualCost).cloned());
        }
        let eligible_costs = [
            (Kind::Labor, PeriodLaborCost),
            (Kind::Nonlabor, PeriodNonlaborCost),
            (Kind::Material, PeriodMaterialCost),
        ];
        let cost = amounts::sum_money(
            eligible_costs
.into_iter()
.filter(|(kind, _)| cost_kinds.contains(kind))
.map(|(_, metric)| out.money(metric)),
            // A known empty resource-cost scope can be zero in the expense currency.
            out.money(ExpenseActualCost)
.filter(|_| cost_kinds.iter().all(|kind| *kind == Kind::Expense))
.map(|money| money.currency.as_str()),
);
        out.put(PeriodCost, cost.map(Cell::Money));
        if let Some(has_hourly) = has_hourly {
            let hours = match assignment {
                Some((_, Kind::Labor)) => out.exact(PeriodLaborUnits).map(str::to_owned),
                Some((_, Kind::Nonlabor)) => out.exact(PeriodNonlaborUnits).map(str::to_owned),
                _ => out
.exact(PeriodLaborUnits)
.zip(out.exact(PeriodNonlaborUnits))
.and_then(|(labor, nonlabor)| costs::sum(labor, nonlabor).ok()),
            };
            let material_units = |row: &MaterialResult| Some(row.actual_base_quantity.clone());
            if !self.has_prior || material.is_empty() {
                out.put(
                    PeriodUnits,
                    quantity(hours, has_hourly, material, material_units),
);
            }
        }
    }
}

fn subtract_units(actual: &str, past: &[&PeriodRow]) -> Option<String> {
    let posted = past.iter().try_fold("0".to_owned(), |total, row| {
        costs::sum(&total, row.actual_units_hours.as_deref()?).ok()
    })?;
    let delta = costs::difference(actual, &posted).ok()?;
    (!delta.starts_with('-')).then_some(delta)
}

fn subtract_cost(actual: &ExactMoney, past: &[&PeriodRow]) -> Option<ExactMoney> {
    let posted = past
.iter()
.map(|row| row.actual_cost.as_ref().map(exact_money))
.collect::<Vec<_>>();
    let posted = amounts::sum_money(posted.iter().map(Option::as_ref), Some(&actual.currency))?;
    let delta = amounts::money_difference(actual, &posted)?;
    (!delta.amount.starts_with('-')).then_some(delta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::costs::Money;

    #[test]
    fn period_subtraction_preserves_precision_and_withholds_unavailable_inputs() {
        let mut posting = PeriodRow {
            activity_id: "A".into(),
            resource_id: "L".into(),
            actual_units_hours: Some("0.25".into()),
            actual_cost: Some(Money {
                currency: "USD".into(),
                amount: "0.25".into(),
            }),
        };
        let actual = ExactMoney {
            currency: "USD".into(),
            amount: "0.375".into(),
        };
        assert_eq!(
            subtract_units("0.375", &[&posting]).as_deref(),
            Some("0.125")
);
        assert_eq!(subtract_cost(&actual, &[&posting]).unwrap().amount, "1/8");
        assert!(subtract_units("0.2", &[&posting]).is_none());
        posting.actual_cost.as_mut().unwrap().currency = "CAD".into();
        assert!(subtract_cost(&actual, &[&posting]).is_none());
        posting.actual_units_hours = None;
        assert!(subtract_units("0.375", &[&posting]).is_none());
    }
}
