//! N12/N15 estimate inputs: frozen-baseline planned and earned values for Estimate Time to Complete
//! and ETC Labor Units (formerly the labor variance module, which DD-02 replaced with earned_value.rs).
use super::{Cell, Metric, Values};
use crate::{Session, schedule_indicators::Fraction};
use sam_domain::planned_value::PlannedValueRequest;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Performance {
    planned_value: Option<String>,
    earned_value: Option<String>,
    planned_cost: Option<sam_domain::dated_costs::ExactMoney>,
    earned_cost: Option<sam_domain::dated_costs::ExactMoney>,
    planned_fraction: Option<Fraction>,
    earned_fraction: Option<Fraction>,
}

#[derive(Default)]
pub(super) struct TimeEstimates(BTreeMap<String, Performance>);

impl TimeEstimates {
    pub(super) fn new(
        session: &Session,
        baseline_id: Option<&str>,
        planned_labor_by_id: impl Iterator<Item = (String, String)>,
) -> Self {
        let Some(baseline_id) = baseline_id else {
            return Self::default();
        };
        let planned = session
.planned_value_of_state(&PlannedValueRequest {
                baseline_id: baseline_id.into(),
                expected_revision: session.revision(),
                data_date: session.document().input.project.data_date.clone(),
            })
.ok();
        let earned = session
.saved_earned_value_of_state()
.ok()
.filter(|r| r.baseline_id == baseline_id);
        let planned = planned
.as_ref()
.into_iter()
.flat_map(|r| &r.rows)
.map(|r| (r.activity_id.as_str(), r))
.collect::<BTreeMap<_, _>>();
        let earned = earned
.as_ref()
.into_iter()
.flat_map(|r| &r.rows)
.filter(|r| r.presence == "matched")
.map(|r| (r.activity_id.as_str(), r))
.collect::<BTreeMap<_, _>>();
        Self(
            planned_labor_by_id
.map(|(id, value)| {
                    let budget = Fraction::from_amount(&value).ok();
                    let planned_row = planned.get(id.as_str());
                    let earned_row = earned.get(id.as_str());
                    let planned_fraction = planned_row.and_then(|r| Fraction::new(
                            u128::from(r.elapsed_working_hours?),
                            u128::from(r.working_hours?),
).ok());
                    let earned_fraction = earned_row.and_then(|r| {
                        Fraction::from_amount(r.performance_percent.as_deref()?).ok()?
.divide(Fraction::new(100, 1).ok()?).ok()
                    });
                    let units = |fraction| {
                        budget?.multiply(fraction?).ok().map(Fraction::text)
                    };
                    (
                        id,
                        Performance {
                            planned_value: units(planned_fraction),
                            earned_value: units(earned_fraction),
                            planned_cost: planned_row.and_then(|r| r.planned_value.clone()),
                            earned_cost: earned_row.and_then(|r| r.earned.clone()),
                            planned_fraction,
                            earned_fraction,
                        },
)
                })
.collect(),
)
    }

    pub(super) fn estimate_time(&self, ids: &BTreeSet<&str>, minutes: Option<i64>) -> Option<Cell> {
        if ids.is_empty() {
            return None;
        }
        let mut currency = None;
        let mut earned = Vec::with_capacity(ids.len());
        let mut planned = Vec::with_capacity(ids.len());
        for id in ids {
            let row = self.0.get(*id)?;
            let (e, p) = (row.earned_cost.as_ref()?, row.planned_cost.as_ref()?);
            if e.currency != p.currency || currency.is_some_and(|c| c != e.currency.as_str()) {
                return None;
            }
            currency = Some(e.currency.as_str());
            earned.push(e.amount.clone());
            planned.push(p.amount.clone());
        }
        let earned = Fraction::from_amount(&sam_engine::sum_exact_cost_amounts(&earned).ok()?).ok()?;
        let planned = Fraction::from_amount(&sam_engine::sum_exact_cost_amounts(&planned).ok()?).ok()?;
        estimate(duration_hours(minutes?)?, earned, planned)
    }

    pub(super) fn assignment(
        &self,
        id: &str,
        duration_minutes: i64,
        baseline_hours: Option<&str>,
        priced: bool,
        labor: bool,
        out: &mut Values,
) {
        let Some(row) = self.0.get(id) else { return };
        let result = |amount: Fraction| {
            let frozen = Fraction::from_amount(baseline_hours?).ok()?;
            estimate(amount, frozen.multiply(row.earned_fraction?).ok()?, frozen.multiply(row.planned_fraction?).ok()?)
        };
        if priced {
            out.put(Metric::EstimateTimeToComplete, duration_hours(duration_minutes).and_then(result));
        }
        // An assignment's units sums write a labor total of 0 for a Nonlabor or Material resource; ETC Labor Units
        // belongs to Labor assignments only and stays blank on the others.
        if !labor {
            return;
        }
        if let Some(hours) = out.exact(Metric::LaborPlannedUnits).and_then(|text| Fraction::from_amount(text).ok()) {
            out.put(Metric::EtcLaborUnits, result(hours));
        }
    }

    /// ETC Labor Units for one activity: planned labor units over the labor SPI from the saved
    /// performance inputs. DD-02 (`earned_value.rs`) owns the labor variance fields.
    pub(super) fn add(&self, ids: &BTreeSet<&str>, out: &mut Values) {
        if ids.len() != 1 {
            return;
        }
        let sum = |value: fn(&Performance) -> Option<&String>| {
            let values = ids
.iter()
.map(|id| value(self.0.get(*id)?).cloned())
.collect::<Option<Vec<_>>>()?;
            sam_engine::sum_exact_cost_amounts(&values).ok()
        };
        let planned = sum(|row| row.planned_value.as_ref());
        let earned = sum(|row| row.earned_value.as_ref());
        let etc = (|| {
            estimate(
                Fraction::from_amount(out.exact(Metric::LaborPlannedUnits)?).ok()?,
                Fraction::from_amount(earned.as_deref()?).ok()?,
                Fraction::from_amount(planned.as_deref()?).ok()?,
)
        })();
        out.put(Metric::EtcLaborUnits, etc);
    }
}

fn duration_hours(minutes: i64) -> Option<Fraction> {
    Fraction::new(minutes.try_into().ok()?, 60).ok()
}

fn estimate(amount: Fraction, earned: Fraction, planned: Fraction) -> Option<Cell> {
    let spi = earned.divide(planned).ok()?;
    amount.divide(spi).ok().map(|value| Cell::Exact(value.text()))
}
