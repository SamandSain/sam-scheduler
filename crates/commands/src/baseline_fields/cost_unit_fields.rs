//! Current-project cost, unit and financial-period fields for the shared catalogue.
mod catalogue;
mod periods;

pub(super) use catalogue::DD03_FIELDS;
pub(super) use periods::History;

use super::{Cell, Metric::*, Row, Subject, Values, amounts, row};
use crate::{cost_network::CostLine, schedule_indicators::Fraction};
use sam_domain::{
    assignments::ResourceAssignment,
    baselines::BaselineSlot,
    costs::{self, Money},
    dated_costs::ExactMoney,
    finance::{Record, Scope},
    finance_budget::{self, LogStatus},
    resource_details::{self, MaterialResult},
    workspace::{LocalResource, ProjectDocument},
};
use std::collections::BTreeSet;

pub(super) fn exact_money(money: &Money) -> ExactMoney {
    ExactMoney {
        amount: money.amount.clone(),
        currency: money.currency.clone(),
    }
}

pub(super) fn sum_exact<'a>(amounts: impl Iterator<Item = Option<&'a str>>) -> Option<String> {
    let amounts = amounts
.map(|amount| amount.map(str::to_owned))
.collect::<Option<Vec<_>>>()?;
    if amounts.is_empty() {
        return None;
    }
    sam_engine::sum_exact_cost_amounts(&amounts).ok()
}

pub(super) fn add_activity_accounts(out: &mut Values, lines: &[&CostLine]) {
    let ids = lines
.iter()
.filter_map(|line| line.account_id.as_deref())
.collect::<BTreeSet<_>>();
    if !ids.is_empty() {
        out.put(
            ActivityCostAccountIds,
            Some(Cell::Text(ids.into_iter().collect::<Vec<_>>().join(", "))),
);
    }
}

pub(super) fn add_unit_percents(out: &mut Values) {
    for (metric, actual, at_completion) in [
        (LaborUnitsPercent, LaborActualUnits, LaborUnits),
        (NonlaborUnitsPercent, NonlaborActualUnits, NonlaborUnits),
    ] {
        let value = out
.exact(actual)
.zip(out.exact(at_completion))
.and_then(|(actual, total)| amounts::ratio(actual, total, 100));
        out.put(metric, value.map(Cell::Exact));
    }
}

/// A single quantity can describe hours or one common material base unit.
pub(super) fn quantity(
    hours: Option<String>,
    has_hourly: bool,
    material: &[&MaterialResult],
    which: fn(&MaterialResult) -> Option<String>,
) -> Option<Cell> {
    if material.is_empty() {
        return hours.filter(|_| has_hourly).map(|amount| Cell::Quantity {
            amount,
            unit: "h".into(),
        });
    }
    let unit = &material[0].base_unit;
    if has_hourly || material.iter().any(|m| m.base_unit != *unit) {
        return None;
    }
    let total = material.iter().try_fold("0".to_owned(), |total, m| {
        costs::sum(&total, &which(m)?).ok()
    })?;
    Some(Cell::Quantity {
        amount: total,
        unit: unit.clone(),
    })
}

pub(super) fn add_assignment(
    out: &mut Values,
    assignment: &ResourceAssignment,
    resource: &LocalResource,
    may_read_costs: bool,
) {
    let actual = assignment.actual_units_hours.as_deref();
    let percent = actual
.and_then(|actual| costs::sum(actual, &assignment.remaining_units_hours).ok())
.and_then(|total| amounts::ratio(actual?, &total, 100));
    out.put(AssignmentUnitsPercent, percent.map(Cell::Exact));
    if !may_read_costs {
        return;
    }
    let pricing = assignment.pricing.as_ref();
    let override_price = pricing.and_then(|pricing| pricing.override_price_per_hour.as_ref());
    let source = if override_price.is_some() {
        "Override"
    } else {
        "Resource"
    };
    out.put(RateSource, Some(Cell::Text(source.into())));
    let flat = resource
.flat_price_per_hour
.as_ref()
.filter(|_| resource.shift.is_none() && pricing.is_none_or(|p| p.price_type == 1));
    let regular_cost = || {
        let price = override_price.or(flat)?;
        let overtime = assignment
.actual_overtime_units_hours
.as_deref()
.unwrap_or("0");
        let regular = costs::difference(actual?, overtime).ok()?;
        let amount = Fraction::from_amount(&regular)
.ok()?
.multiply(Fraction::from_amount(&price.amount).ok()?)
.ok()?
.text();
        Some(Cell::Money(ExactMoney {
            currency: price.currency.clone(),
            amount,
        }))
    };
    out.put(ActualRegularCost, regular_cost());
}

pub(super) fn add_to_date(out: &mut Values) {
    let cost = out
.money(EarnedValueCost)
.zip(out.money(ActualTotalCost))
.and_then(|(ev, actual)| amounts::money_difference(ev, actual));
    let hours = out
.exact(EarnedValueLaborUnits)
.zip(out.exact(LaborActualUnits))
.and_then(|(ev, actual)| crate::baseline_controls::exact_difference(ev, actual).ok());
    out.put(ToDateCost, cost.map(Cell::Money));
    out.put(ToDateLaborUnits, hours.map(Cell::Exact));
}

pub(super) fn proposed_budget(
    records: &[Record],
    scope: &Scope,
    original: &Money,
) -> Option<ExactMoney> {
    let initial = finance_budget::scaled(&original.amount).ok()?;
    let changes = records.iter().filter_map(|record| match record {
        Record::BudgetLog {
            scope: owner,
            currency,
            amount,
            status,
..
        } if owner == scope && *status != LogStatus::Rejected => Some((currency, amount)),
        _ => None,
    });
    let total = changes
.into_iter()
.try_fold(initial, |total, (currency, amount)| {
            (currency == &original.currency).then_some(())?;
            total.checked_add(finance_budget::scaled(amount).ok()?)
        })?;
    Some(ExactMoney {
        currency: original.currency.clone(),
        amount: finance_budget::text(total),
    })
}

pub(super) fn distribute_budget<'a>(
    out: &mut Values,
    current: &Money,
    children: impl Iterator<Item = Option<&'a ExactMoney>>,
    unallocated: super::Metric,
) {
    let current = exact_money(current);
    let distributed = amounts::sum_money(children, Some(&current.currency));
    let remainder = distributed
.as_ref()
.and_then(|amount| amounts::money_difference(&current, amount));
    out.put(DistributedCurrentBudget, distributed.map(Cell::Money));
    out.put(unallocated, remainder.map(Cell::Money));
}

pub(super) fn add_finance(
    out: &mut Values,
    finance: &crate::finance_network::FinanceReport,
    scope: &Scope,
    children: &[Scope],
) {
    let records = &finance.records;
    let budget = finance.budgets.iter().find(|budget| &budget.scope == scope);
    let original = budget.and_then(|budget| budget.original.as_ref());
    let current = budget.and_then(|budget| budget.current.as_ref());
    out.put(
        ProposedBudget,
        original
.and_then(|money| proposed_budget(records, scope, money))
.map(Cell::Money),
);
    if let Some(current) = current {
        let children = children
.iter()
.map(|scope| {
                finance
.budgets
.iter()
.find(|budget| &budget.scope == scope)
.and_then(|budget| budget.current.as_ref())
.map(exact_money)
            })
.collect::<Vec<_>>();
        distribute_budget(
            out,
            current,
            children.iter().map(Option::as_ref),
            WbsUnallocatedBudget,
);
    }
    let plan_total = |benefit: bool| {
        let entries = records
.iter()
.filter_map(|record| match record {
                Record::Spending {
                    scope: owner,
                    amount,
..
                } if !benefit && (scope == &Scope::Project || owner == scope) => {
                    Some(exact_money(amount))
                }
                Record::Benefit {
                    scope: owner,
                    amount,
..
                } if benefit && (scope == &Scope::Project || owner == scope) => {
                    Some(exact_money(amount))
                }
                _ => None,
            })
.collect::<Vec<_>>();
        amounts::sum_money(entries.iter().map(Some), None).map(Cell::Money)
    };
    out.put(TotalBenefitPlan, plan_total(true));
    out.put(TotalSpendingPlan, plan_total(false));
    if *scope == Scope::Project {
        out.put(
            TotalFunding,
            finance
.project_funding
.total
.as_ref()
.map(exact_money)
.map(Cell::Money),
);
    }
}

pub(super) fn add_eps_finance(out: &mut Values, projects: &[&Values]) {
    for metric in [TotalSpendingPlan, TotalBenefitPlan, TotalFunding] {
        let total = amounts::sum_money(projects.iter().map(|values| values.money(metric)), None);
        out.put(metric, total.map(Cell::Money));
    }
}

pub(super) fn add_detail_rows(
    rows: &mut Vec<Row>,
    doc: &ProjectDocument,
    activities: &BTreeSet<&str>,
    slot: BaselineSlot,
    may_read_costs: bool,
    full_project: bool,
    has_schedule: bool,
) {
    let mut push = |subject, id: &str, activity: Option<&str>, values| {
        let mut row = row(subject, id, activity, None, Some(values));
        row.resolve_fields(slot, None, false);
        row.mark_dates("stored_resource_shift", &[ShiftStartHour]);
        rows.push(row);
    };
    if may_read_costs {
        for expense in sam_domain::expenses::recognized_rows(doc).unwrap_or_default() {
            if activities.contains(expense.activity_id.as_str()) {
                let mut values = Values::default();
                values.put(ExpenseItem, Some(Cell::Text(expense.name)));
                push(
                    Subject::Expense,
                    &expense.id,
                    Some(expense.activity_id.as_str()),
                    values,
);
            }
        }
    }
    if !full_project || doc.original_source_xer.is_some() {
        return;
    }
    // An imported project's resources, roles and rates are the ones its file holds (resource_copy::view_detached).
    let viewed;
    let doc = if doc.source_xer.is_some() {
        viewed = crate::resource_copy::view_detached(doc);
        &viewed
    } else {
        doc
    };
    let as_of = &doc.input.project.data_date;
    let shifts = sam_domain::shifts::catalog(doc);
    let details = resource_details::read(doc).ok();
    let resource_fields = super::resource_assignment_fields::ResourceFields::new(
        doc,
        details.as_deref(),
        has_schedule,
);
    for resource in &doc.resource_directory {
        let capacity = resource
.dated_capacities
.iter()
.rev()
.find(|row| &row.effective <= as_of)
.map(|row| &row.units_per_hour)
.or(resource.capacity_units_per_hour.as_ref());
        let mut values = Values::default();
        values.put(MaxResourceUnitsTime, capacity.cloned().map(Cell::Exact));
        resource_fields.add(&mut values, resource);
        values.put(
            ShiftStartHour,
            super::date_duration_fields::sole_shift_hour(resource, &shifts),
);
        push(Subject::Resource, &resource.id, None, values);
    }
    let Some(details) = details else {
        return;
    };
    let rates = details
.iter()
.filter_map(|record| match record {
            resource_details::Record::RoleRates { role_id, rates } => Some((role_id, rates)),
            _ => None,
        })
.collect::<std::collections::BTreeMap<_, _>>();
    for record in &details {
        if let resource_details::Record::Role { id, name, .. } = record {
            let mut values = Values::default();
            let capacity = rates
.get(id)
.and_then(|rates| rates.iter().rev().find(|row| &row.effective <= as_of))
.and_then(|row| row.max_units_per_hour.clone());
            values.put(
                RoleIdName,
                Some(super::resource_assignment_fields::identity(id, name)),
);
            values.put(MaxRoleUnitsTime, capacity.map(Cell::Exact));
            push(Subject::Role, id, None, values);
        }
    }
    if may_read_costs {
        for record in sam_domain::finance::read(doc).unwrap_or_default() {
            if let Record::Funding {
                source_id,
                share_percent,
..
            } = record
            {
                let mut values = Values::default();
                values.put(FundShare, share_percent.map(Cell::Exact));
                push(Subject::Funding, &source_id, None, values);
            }
        }
    }
}
