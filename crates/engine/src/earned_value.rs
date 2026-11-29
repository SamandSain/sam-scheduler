//! Pure resource-only earned cost, independent of scheduling and imported dates.
use crate::resource_usage::Ratio;
use sam_domain::{
    assignments::ResourceAssignment,
    costs,
    dated_costs::ExactMoney,
    earned_value::{EarnedValueRow, PerformanceInput},
    schedule::Activity,
    workspace::{LocalResource, ProjectDocument, ResourceType},
};
use std::collections::{BTreeMap, BTreeSet};

// Keep derived amounts typed. Input decimal bounds must never apply to totals.
pub(crate) struct Amount {
    pub(crate) currency: String,
    pub(crate) value: Ratio,
}
impl Amount {
    pub(crate) fn output(self) -> ExactMoney {
        ExactMoney {
            currency: self.currency,
            amount: self.value.text(),
        }
    }
}

fn percentage(text: &str) -> Result<Ratio, String> {
    // Only bounded decimal input, never Ratio's derived fraction grammar.
    sam_domain::earned_value::validate_percentage(text)?;
    Ratio::parse(text)?.multiply(Ratio(1, 100))
}
fn sum_costs(
    a: Option<&Activity>,
    directory: &BTreeMap<&str, &LocalResource>,
    budget: bool,
    notes: &mut Vec<String>,
) -> Result<Option<Amount>, String> {
    let label = if budget { "Budget" } else { "Actual" };
    let Some(a) = a else {
        notes.push(format!("{label} unknown: activity absent on this side"));
        return Ok(None);
    };
    if a.resources.is_empty() {
        notes.push(format!(
            "{label} unknown: no local assignments; absence is not an explicit zero cost"
));
        return Ok(None);
    }
    let mut total = Ratio(0, 1);
    let mut currency: Option<String> = None;
    let mut known = true;
    for v in &a.resources {
        let assignment = ResourceAssignment::read(v)?;
        let resource = directory
.get(assignment.resource_id.as_str())
.ok_or("Unknown earned-value resource")?;
        if resource.resource_type == ResourceType::Material {
            return Err("Earned cost supports Labor/Nonlabor hour assignments only".into());
        }
        // SHIFTS-3: a shifted resource whose rate rows all state one price type 1 is budgeted at it.
        let shift_price = resource.shift.as_ref().and_then(|s| sam_domain::shifts::uniform_price(s, 1));
        if budget && resource.shift.is_some() && shift_price.is_none() {
            notes.push(format!(
                "Budget unknown: {} prices by shift period or effective date; planned allocation in time is unsupported",
                resource.id
));
            known = false;
            continue;
        }
        let price = if budget {
            resource.flat_price_per_hour.as_ref().or(shift_price)
        } else {
            assignment.actual_cost.as_ref()
        };
        if budget && !resource.dated_prices.is_empty() {
            notes.push(format!(
                "Budget unknown: {} has dated baseline prices; planned allocation is unsupported",
                resource.id
));
            known = false;
            continue;
        }
        let Some(price) = price else {
            notes.push(format!(
                "{label} unknown: {} has no explicit {}",
                resource.id,
                if budget {
                    "baseline flat price"
                } else {
                    "actual cost"
                }
));
            known = false;
            continue;
        };
        price.validate()?;
        let mut amount = Ratio::parse(&price.amount)?;
        if budget {
            costs::decimal(&assignment.planned_units_hours)?;
            amount = amount.multiply(Ratio::parse(&assignment.planned_units_hours)?)?;
        }
        if currency.as_ref().is_some_and(|c| c != &price.currency) {
            notes.push(format!(
                "{label} unknown: assignment currencies differ; no conversion"
));
            known = false;
        }
        currency = Some(price.currency.clone());
        total = total.add(amount)?;
    }
    Ok(if known {
        Some(Amount {
            currency: currency.ok_or("Missing cost currency")?,
            value: total,
        })
    } else {
        None
    })
}

pub(crate) fn resource_budget(
    activity: &Activity,
    directory: &BTreeMap<&str, &LocalResource>,
    notices: &mut Vec<String>,
) -> Result<Option<Amount>, String> {
    sum_costs(Some(activity), directory, true, notices)
}

pub fn calculate(
    baseline: &ProjectDocument,
    current: &ProjectDocument,
    performance: &[PerformanceInput],
) -> Result<Vec<EarnedValueRow>, String> {
    let old: BTreeMap<_, _> = baseline
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a))
.collect();
    let live: BTreeMap<_, _> = current
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a))
.collect();
    let ids: BTreeSet<_> = old.keys().chain(live.keys()).copied().collect();
    let mut inputs = BTreeMap::new();
    for p in performance {
        if !ids.contains(p.activity_id.as_str())
            || inputs.insert(p.activity_id.as_str(), p).is_some()
        {
            return Err("Performance inputs require unique known activity IDs".into());
        }
        if let Some(text) = &p.percent {
            percentage(text)?;
        }
    }
    let old_dir = baseline
.resource_directory
.iter()
.map(|r| (r.id.as_str(), r))
.collect();
    let live_dir = current
.resource_directory
.iter()
.map(|r| (r.id.as_str(), r))
.collect();
    let mut rows = vec![];
    for id in ids {
        let before = old.get(id).copied();
        let after = live.get(id).copied();
        let mut notices = vec![];
        let presence = match (before, after) {
            (Some(_), Some(_)) => "matched",
            (None, _) => "added",
            _ => "removed",
        };
        let budget = sum_costs(before, &old_dir, true, &mut notices)?;
        let actual = sum_costs(after, &live_dir, false, &mut notices)?;
        // The standard "Activity percent complete" technique (B34): with no manual performance percent, the activity's own
        // % Complete by its percent complete type (sam_domain::percent_complete).
        let derived = match (inputs.get(id).and_then(|p| p.percent.as_ref()), after) {
            (None, Some(a)) => sam_domain::percent_complete::activity_percent(a)?,
            _ => None,
        };
        let percent = inputs.get(id).and_then(|p| p.percent.as_ref()).or(derived.as_ref());
        if let (Some(_), Some(a)) = (&derived, after) {
            notices.push(format!("Performance percent is the activity's {} % Complete", a.percent_complete_type));
        }
        if percent.is_none() {
            notices.push("Earned cost unknown: manual performance percent not entered and the activity's % Complete has nothing to measure".into());
        }
        if presence != "matched" {
            notices.push("Earned comparison unavailable: activity exists on one side only; IDs have no inferred lineage".into());
        }
        let earned = if presence == "matched" {
            budget
.as_ref()
.zip(percent)
.map(|(b, p)| {
                    Ok::<_, String>(Amount {
                        currency: b.currency.clone(),
                        value: b.value.multiply(percentage(p)?)?,
                    })
                })
.transpose()?
        } else {
            None
        };
        let (mut variance, mut index) = (None, None);
        if let Some((e, a)) = earned.as_ref().zip(actual.as_ref()) {
            if e.currency != a.currency {
                notices.push("Cost comparison unavailable: earned and actual currencies differ; no conversion".into());
            } else {
                let e_value = e.value;
                let a_value = a.value;
                let positive = e_value.excess(a_value)?;
                let negative = a_value.excess(e_value)?;
                variance = Some(ExactMoney {
                    currency: e.currency.clone(),
                    amount: if negative.0 == 0 {
                        positive.text()
                    } else {
                        format!("-{}", negative.text())
                    },
                });
                if a_value.0 == 0 {
                    notices.push("Cost performance index undefined: actual cost is zero".into());
                } else {
                    index = Some(e_value.multiply(Ratio(a_value.1, a_value.0))?.text());
                }
            }
        }
        rows.push(EarnedValueRow {
            activity_id: id.into(),
            baseline_name: before.and_then(|_| baseline.activity_names.get(id).cloned()),
            current_name: after.and_then(|_| current.activity_names.get(id).cloned()),
            presence: presence.into(),
            performance_percent: percent.cloned(),
            budget: budget.map(Amount::output),
            earned: earned.map(Amount::output),
            actual: actual.map(Amount::output),
            cost_variance: variance,
            cost_performance_index: index,
            notices,
        });
    }
    Ok(rows)
}
