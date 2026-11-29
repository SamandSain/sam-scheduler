use super::{Cell, Metric, Values, amounts};
use crate::{baseline_controls::exact_difference, schedule_indicators::Fraction};
use sam_domain::{dated_costs::ExactMoney, finance::EtcPolicy};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct BasisRow {
    budget_cost: Option<ExactMoney>,
    budget_labor: Option<String>,
    earned_cost: Option<ExactMoney>,
    earned_labor: Option<String>,
    planned_cost: Option<ExactMoney>,
    planned_labor: Option<String>,
    pub(super) schedule_percent: Option<String>,
    performance_percent: Option<String>,
    pub(super) dates: Option<(String, String)>,
}

impl BasisRow {
    pub(super) fn new(
        frozen: &Values,
        schedule: Option<Fraction>,
        performance_percent: Option<&str>,
        dates: Option<(&str, &str)>,
) -> Self {
        use Metric::*;
        let budget_cost = frozen.money(PlannedTotalCost);
        let budget_labor = frozen.exact(LaborPlannedUnits);
        let earned = performance_percent.and_then(|p| {
            Fraction::from_amount(p)
.ok()?
.divide(Fraction::new(100, 1).ok()?)
.ok()
        });
        Self {
            budget_cost: budget_cost.cloned(),
            budget_labor: budget_labor.map(str::to_owned),
            earned_cost: scale_money(budget_cost, earned),
            earned_labor: scale_units(budget_labor, earned),
            planned_cost: scale_money(budget_cost, schedule),
            planned_labor: scale_units(budget_labor, schedule),
            schedule_percent: scale_units(Some("100"), schedule),
            performance_percent: performance_percent.map(str::to_owned),
            dates: dates.map(|(start, finish)| (start.into(), finish.into())),
        }
    }
}

pub(super) type Basis = BTreeMap<String, BasisRow>;

#[derive(Default)]
struct Estimate {
    cost: Option<ExactMoney>,
    project_labor: Option<String>,
    activity_labor: Option<String>,
}

pub(super) struct Performance<'a> {
    project: &'a Basis,
    activity_labor: &'a Basis,
    estimates: BTreeMap<&'a str, Estimate>,
}

impl<'a> Performance<'a> {
    pub(super) fn new<'values>(
        project: &'a Basis,
        primary: &'a Basis,
        use_primary_labor: bool,
        activities: impl Iterator<Item = (&'a str, Option<EtcPolicy>, &'values Values)>,
) -> Self {
        let activity_labor = if use_primary_labor { primary } else { project };
        let estimates = activities
.map(|(id, policy, values)| {
                let p = project.get(id);
                let primary = primary.get(id);
                let cost = policy.and_then(|method| cost_etc(method, values, p, primary));
                let project_labor = policy.and_then(|method| labor_etc(method, values, p));
                let activity_labor = if use_primary_labor {
                    policy.and_then(|method| labor_etc(method, values, primary))
                } else {
                    project_labor.clone()
                };
                (
                    id,
                    Estimate {
                        cost,
                        project_labor,
                        activity_labor,
                    },
)
            })
.collect();
        Self {
            project,
            activity_labor,
            estimates,
        }
    }

    pub(super) fn add(
        &self,
        ids: &BTreeSet<&str>,
        activity: bool,
        baseline_duration: Option<i64>,
        finish_variance: Option<i64>,
        out: &mut Values,
) {
        use Metric::*;
        // Completion of current cost lines can be read without earned-value inputs.
        for (metric, actual, total) in [
            (ExpenseCostPercent, ExpenseActualCost, ExpenseCost),
            (LaborCostPercent, LaborActualCost, LaborCost),
            (NonlaborCostPercent, NonlaborActualCost, NonlaborCost),
            (MaterialCostPercent, MaterialActualCost, MaterialCost),
        ] {
            out.put(
                metric,
                money_ratio(out.money(actual), out.money(total), 100).map(Cell::Exact),
);
        }
        if ids.is_empty() {
            return;
        }

        let money = |get: fn(&BasisRow) -> Option<&ExactMoney>| {
            amounts::sum_money(ids.iter().map(|id| get(self.project.get(*id)?)), None)
        };
        let labor_basis = if activity {
            self.activity_labor
        } else {
            self.project
        };
        let units = |get: fn(&BasisRow) -> Option<&str>| {
            sum_units(ids.iter().map(|id| get(labor_basis.get(*id)?)))
        };
        let budget = money(|r| r.budget_cost.as_ref());
        let earned = money(|r| r.earned_cost.as_ref());
        let planned = money(|r| r.planned_cost.as_ref());
        let etc = amounts::sum_money(
            ids.iter().map(|id| self.estimates.get(id)?.cost.as_ref()),
            None,
);
        let labor_budget = units(|r| r.budget_labor.as_deref());
        let labor_earned = units(|r| r.earned_labor.as_deref());
        let labor_planned = units(|r| r.planned_labor.as_deref());
        let labor_etc = sum_units(ids.iter().map(|id| {
            let estimate = self.estimates.get(id)?;
            if activity {
                estimate.activity_labor.as_deref()
            } else {
                estimate.project_labor.as_deref()
            }
        }));
        let actual = out.money(ActualTotalCost);
        let labor_actual = out.exact(LaborActualUnits);

        let eac = sum_money_pair(actual, etc.as_ref());
        let labor_eac = sum_units([labor_actual, labor_etc.as_deref()].into_iter());
        let budget_remaining = money_difference(budget.as_ref(), earned.as_ref());
        let labor_budget_remaining = subtract(labor_budget.as_deref(), labor_earned.as_deref());
        let cost_variance = money_difference(earned.as_ref(), actual);
        let labor_variance = subtract(labor_earned.as_deref(), labor_actual);
        let schedule_variance = money_difference(earned.as_ref(), planned.as_ref());
        let labor_schedule_variance = subtract(labor_earned.as_deref(), labor_planned.as_deref());
        let cost_index = money_ratio(cost_variance.as_ref(), earned.as_ref(), 1);
        let labor_cost_index = ratio(labor_variance.as_deref(), labor_earned.as_deref(), 1);
        let schedule_index = money_ratio(schedule_variance.as_ref(), planned.as_ref(), 1);
        let labor_schedule_index = ratio(
            labor_schedule_variance.as_deref(),
            labor_planned.as_deref(),
            1,
);
        let to_date_duration = baseline_duration.and_then(|minutes| {
            if budget.as_ref()?.currency != schedule_variance.as_ref()?.currency {
                return None;
            }
            let elapsed = ratio(
                Some(&schedule_variance.as_ref()?.amount),
                Some(&budget.as_ref()?.amount),
                1,
)?;
            scale_signed(Some(&minutes.to_string()), Some(&elapsed))
        });
        let activity_id = activity.then(|| ids.first().copied()).flatten();
        let activity_inputs = activity_id.and_then(|id| self.project.get(id));
        let performance_percent = if activity {
            activity_inputs
.and_then(|r| r.performance_percent.clone())
.or_else(|| {
                    self.activity_labor
.get(activity_id?)?
.performance_percent
.clone()
                })
        } else {
            money_ratio(earned.as_ref(), budget.as_ref(), 100)
        };

        let money_values = [
            (CostScheduleVariance, schedule_variance.clone()),
            (ToDateScheduleEarned, schedule_variance),
            (
                ForecastCostEarned,
                scale_signed_money(budget.as_ref(), cost_index.as_deref()),
),
            (
                ForecastCostSchedule,
                money_difference(budget.as_ref(), eac.as_ref()),
),
            (
                ForecastScheduleEarned,
                scale_signed_money(budget.as_ref(), schedule_index.as_deref()),
),
            (BudgetAtCompletion, budget.clone()),
            (EarnedValueCost, earned.clone()),
            (PlannedValueCost, planned.clone()),
            (EstimateToComplete, etc.clone()),
            (EstimateAtCompletionCost, eac.clone()),
        ];
        let exact_values = [
            (
                AccountingVariance,
                subtract(labor_planned.as_deref(), labor_actual),
),
            (CostVariance, labor_variance),
            (CostVarianceIndex, labor_cost_index.clone()),
            (ScheduleVariance, labor_schedule_variance.clone()),
            (ScheduleVarianceIndex, labor_schedule_index.clone()),
            (
                VarianceAtCompletion,
                subtract(labor_budget.as_deref(), labor_eac.as_deref()),
),
            (BudgetAtCompletionLaborUnits, labor_budget.clone()),
            (EarnedValueLaborUnits, labor_earned.clone()),
            (PlannedValueLaborUnits, labor_planned.clone()),
            (EstimateToCompleteLaborUnits, labor_etc.clone()),
            (EstimateAtCompletionLaborUnits, labor_eac.clone()),
            (
                CostPerformanceIndex,
                money_ratio(earned.as_ref(), actual, 1),
),
            (
                SchedulePerformanceIndex,
                money_ratio(earned.as_ref(), planned.as_ref(), 1),
),
            (
                LaborCostPerformanceIndex,
                ratio(labor_earned.as_deref(), labor_actual, 1),
),
            (
                LaborSchedulePerformanceIndex,
                ratio(labor_earned.as_deref(), labor_planned.as_deref(), 1),
),
            (PerformancePercent, performance_percent),
            (
                PerformanceLaborPercent,
                ratio(labor_earned.as_deref(), labor_budget.as_deref(), 100),
),
            (
                SchedulePercent,
                activity_inputs.and_then(|r| r.schedule_percent.clone()),
),
            (
                ScheduleCostPercent,
                money_ratio(planned.as_ref(), budget.as_ref(), 100),
),
            (
                EarnedValueCostPercent,
                money_ratio(actual, eac.as_ref(), 100),
),
            (
                ForecastLaborEarned,
                scale_signed(labor_budget.as_deref(), labor_cost_index.as_deref()),
),
            (
                ForecastLaborSchedule,
                subtract(labor_budget.as_deref(), labor_eac.as_deref()),
),
            (
                ForecastScheduleEarnedLabor,
                scale_signed(labor_budget.as_deref(), labor_schedule_index.as_deref()),
),
            (
                ToCompleteEarnedIndex,
                money_ratio(budget_remaining.as_ref(), etc.as_ref(), 1),
),
            (
                ToCompleteEarnedLaborIndex,
                ratio(labor_budget_remaining.as_deref(), labor_etc.as_deref(), 1),
),
            (
                ToCompleteIndexPerformance,
                money_ratio(budget_remaining.as_ref(), out.money(RemainingTotalCost), 1),
),
            (
                ToCompleteIndexLaborPerformance,
                ratio(
                    labor_budget_remaining.as_deref(),
                    out.exact(RemainingTimeUnits),
                    1,
),
),
            (ToDateScheduleEarnedLabor, labor_schedule_variance),
            (ToDateScheduleDates, to_date_duration),
        ];
        for (metric, value) in money_values {
            out.put(metric, value.map(Cell::Money));
        }
        for (metric, value) in exact_values {
            out.put(metric, value.map(Cell::Exact));
        }
        out.put(ForecastScheduleDates, finish_variance.map(Cell::Integer));
    }
}

fn cost_etc(
    method: EtcPolicy,
    live: &Values,
    project: Option<&BasisRow>,
    primary: Option<&BasisRow>,
) -> Option<ExactMoney> {
    if method == EtcPolicy::Remaining {
        return live.money(Metric::RemainingTotalCost).cloned();
    }
    let budget = project?.budget_cost.as_ref()?;
    let primary = primary?;
    let earned = primary.earned_cost.as_ref()?;
    let actual = live.money(Metric::ActualTotalCost);
    let fraction = |money: Option<&ExactMoney>| {
        let money = money.filter(|m| m.currency == budget.currency)?;
        Fraction::from_amount(&money.amount).ok()
    };
    let result = performance_etc(
        method,
        &budget.amount,
        &earned.amount,
        fraction(Some(earned))?,
        fraction(actual),
        fraction(primary.planned_cost.as_ref()),
)?;
    Some(ExactMoney {
        currency: budget.currency.clone(),
        amount: result,
    })
}

fn labor_etc(method: EtcPolicy, live: &Values, baseline: Option<&BasisRow>) -> Option<String> {
    if method == EtcPolicy::Remaining {
        return live.exact(Metric::RemainingTimeUnits).map(str::to_owned);
    }
    let baseline = baseline?;
    let earned = baseline.earned_labor.as_deref()?;
    performance_etc(
        method,
        baseline.budget_labor.as_deref()?,
        earned,
        Fraction::from_amount(earned).ok()?,
        live.exact(Metric::LaborActualUnits)
.and_then(|v| Fraction::from_amount(v).ok()),
        baseline
.planned_labor
.as_deref()
.and_then(|v| Fraction::from_amount(v).ok()),
)
}

fn performance_etc(
    method: EtcPolicy,
    budget: &str,
    earned: &str,
    ev: Fraction,
    actual: Option<Fraction>,
    planned: Option<Fraction>,
) -> Option<String> {
    let factor = match method {
        EtcPolicy::Remaining => return None,
        EtcPolicy::BudgetRate => Fraction::new(1, 1).ok()?,
        EtcPolicy::Fixed { hundredths } => Fraction::new(u128::from(hundredths), 100).ok()?,
        EtcPolicy::InverseCpi => inverse_performance(ev, actual?)?,
        EtcPolicy::InverseCpiSpi => inverse_performance(ev, actual?)?
.multiply(inverse_performance(ev, planned?)?)
.ok()?,
    };
    let remaining = exact_difference(budget, earned).ok()?;
    Fraction::from_amount(&remaining)
.ok()?
.multiply(factor)
.ok()
.map(Fraction::text)
}

fn inverse_performance(earned: Fraction, denominator: Fraction) -> Option<Fraction> {
    let index = earned.divide(denominator).ok()?;
    Fraction::new(1, 1).ok()?.divide(index).ok()
}

fn scale_units(units: Option<&str>, factor: Option<Fraction>) -> Option<String> {
    Fraction::from_amount(units?)
.ok()?
.multiply(factor?)
.ok()
.map(Fraction::text)
}

fn scale_money(money: Option<&ExactMoney>, factor: Option<Fraction>) -> Option<ExactMoney> {
    let money = money?;
    Some(ExactMoney {
        currency: money.currency.clone(),
        amount: scale_units(Some(&money.amount), factor)?,
    })
}

fn scale_signed(units: Option<&str>, factor: Option<&str>) -> Option<String> {
    let factor = factor?;
    let magnitude = factor.strip_prefix('-').unwrap_or(factor);
    let amount = scale_units(units, Fraction::from_amount(magnitude).ok())?;
    Some(if magnitude != factor && amount != "0" {
        format!("-{amount}")
    } else {
        amount
    })
}

fn scale_signed_money(money: Option<&ExactMoney>, factor: Option<&str>) -> Option<ExactMoney> {
    let money = money?;
    Some(ExactMoney {
        currency: money.currency.clone(),
        amount: scale_signed(Some(&money.amount), factor)?,
    })
}

fn sum_units<'a>(values: impl Iterator<Item = Option<&'a str>>) -> Option<String> {
    let values = values
.map(|v| v.map(str::to_owned))
.collect::<Option<Vec<_>>>()?;
    sam_engine::sum_exact_cost_amounts(&values).ok()
}

fn sum_money_pair(a: Option<&ExactMoney>, b: Option<&ExactMoney>) -> Option<ExactMoney> {
    amounts::sum_money([a, b].into_iter(), None)
}

fn money_difference(a: Option<&ExactMoney>, b: Option<&ExactMoney>) -> Option<ExactMoney> {
    amounts::money_difference(a?, b?)
}

fn subtract(a: Option<&str>, b: Option<&str>) -> Option<String> {
    exact_difference(a?, b?).ok()
}

fn ratio(numerator: Option<&str>, denominator: Option<&str>, scale: u128) -> Option<String> {
    amounts::ratio(numerator?, denominator?, scale)
}

fn money_ratio(n: Option<&ExactMoney>, d: Option<&ExactMoney>, scale: u128) -> Option<String> {
    let (n, d) = (n?, d?);
    (n.currency == d.currency).then_some(())?;
    amounts::ratio(&n.amount, &d.amount, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money(currency: &str, amount: &str) -> Cell {
        Cell::Money(ExactMoney {
            currency: currency.into(),
            amount: amount.into(),
        })
    }

    #[test]
    fn zero_planned_value_is_distinct_from_missing_and_money_does_not_cross_currencies() {
        use Metric::*;
        let mut frozen = Values::default();
        frozen.put(PlannedTotalCost, Some(money("CAD", "30")));
        frozen.put(LaborPlannedUnits, Some(Cell::Exact("12".into())));
        let mut live = Values::default();
        live.put(ActualTotalCost, Some(money("USD", "10")));
        live.put(LaborActualUnits, Some(Cell::Exact("4".into())));
        for (schedule, planned) in [(Fraction::new(0, 1).ok(), Some("0")), (None, None)] {
            let basis = BTreeMap::from([(
                "A".into(),
                BasisRow::new(&frozen, schedule, Some("50"), None),
)]);
            let performance = Performance::new(
                &basis,
                &basis,
                false,
                std::iter::once(("A", Some(EtcPolicy::InverseCpiSpi), &live)),
);
            let mut out = Values::default();
            out.put(ActualTotalCost, live.get(ActualTotalCost).cloned());
            out.put(LaborActualUnits, live.get(LaborActualUnits).cloned());
            performance.add(&BTreeSet::from(["A"]), true, None, None, &mut out);

            assert_eq!(
                out.money(PlannedValueCost).map(|m| m.amount.as_str()),
                planned
);
            assert_eq!(out.exact(PlannedValueLaborUnits), planned);
            assert_eq!(out.exact(LaborCostPerformanceIndex), Some("3/2"));
            assert!(out.exact(LaborSchedulePerformanceIndex).is_none());
            assert!(out.exact(CostPerformanceIndex).is_none());
            assert!(out.money(EstimateAtCompletionCost).is_none());
            assert!(out.exact(EstimateAtCompletionLaborUnits).is_none());
        }
    }
}
