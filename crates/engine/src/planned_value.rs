//! Frozen assignment windows only. Never schedules or mutates a baseline.
use crate::WholeHours;
use crate::{
    calendar::{HORIZON_DAYS, WorkCalendar, date},
    resource_usage::Ratio,
};
use chrono::TimeDelta;
use sam_domain::{
    assignments::{RESULT_FIELD, ResourceAssignment, ResourceCalculation},
    baselines::BaselineContent,
    dated_costs::ExactMoney,
    planned_value::PlannedValueRow,
    schedule::Activity,
    workspace::CalculatedSchedule,
};
use std::collections::BTreeSet;

fn window<'a>(
    b: &'a BaselineContent,
    calc: &'a CalculatedSchedule,
    a: &Activity,
    cutoff: &str,
) -> Result<(&'a str, &'a str, u32), String> {
    if b.document
.input
.activities
.iter()
.any(|a| a.status != "not_started")
    {
        return Err(
            "Baseline project has progress; remaining dates are not planned assignment dates"
.into(),
);
    }
    // Every duration type (B05): the planned dates are the activity's own.
    if a.activity_type != "task_dependent"
        || !matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration" | "fixed_units" | "fixed_units_per_time")
        || a.duration_hours.whole().unwrap_or(0) == 0
    {
        return Err(
            "Planned dates require an unstarted Task Dependent activity with a duration".into(),
);
    }
    let mut matches = calc
.activities
.iter()
.filter(|r| r.key.project == b.document.input.project.id && r.key.activity == a.id);
    let result = matches.next().ok_or("Missing frozen activity dates")?;
    if matches.next().is_some() {
        return Err("Ambiguous frozen activity dates".into());
    }
    let start = result
.values
.get("early_start_date")
.ok_or("Missing frozen start")?;
    let finish = result
.values
.get("early_end_date")
.ok_or("Missing frozen finish")?;
    let raw = result
.values
.get(RESULT_FIELD)
.ok_or("Missing frozen assignment windows")?;
    let windows: Vec<ResourceCalculation> = sam_domain::strict_json::parse(raw.as_bytes())?;
    let expected: BTreeSet<_> = a
.resources
.iter()
.map(ResourceAssignment::read)
.collect::<Result<Vec<_>, _>>()?
.into_iter()
.map(|r| r.resource_id)
.collect();
    let mut seen = BTreeSet::new();
    for w in windows {
        if !expected.contains(&w.resource_id)
            || !seen.insert(w.resource_id)
            || w.start != *start
            || w.finish != *finish
        {
            return Err(
                "Frozen assignment windows are ambiguous or differ from the activity window".into(),
);
        }
    }
    if expected.is_empty() || expected != seen {
        return Err("Missing frozen assignment windows".into());
    }
    let cal = WorkCalendar::new(
        b.document
.input
.calendar_by_id(&a.calendar)
.ok_or("Missing frozen activity calendar")?,
)?;
    let (s, f, c) = (date(start)?, date(finish)?, date(cutoff)?);
    if f <= s
        || f - s > TimeDelta::days(HORIZON_DAYS)
        || !cal.working_at(s)
        || cal.add(s, a.duration_hours.whole_hours())? != f
        || cal.hours_between(s, f)? != a.duration_hours.whole_hours()
    {
        return Err("Frozen dates do not match original duration and activity calendar".into());
    }
    let elapsed = cal.hours_between(s, c.clamp(s, f))?;
    Ok((
        start,
        finish,
        u32::try_from(elapsed).map_err(|_| "Invalid elapsed hours")?,
))
}

pub fn calculate(
    b: &BaselineContent,
    cutoff: &str,
    calculation_unavailable: Option<&str>,
) -> Result<Vec<PlannedValueRow>, String> {
    date(cutoff)?;
    let profile_error =
        crate::validate_resource_calculation(&b.document.input, &b.document.resource_directory)
.err();
    let own_guard = match b.calculation.as_ref() {
        Some(c)
            if c.engine_source_sha256 != crate::source_hash() || c.profile != crate::PROFILE =>
        {
            Some("Historical calculation source or profile differs")
        }
        _ => profile_error.as_deref(),
    };
    let calculation_unavailable = calculation_unavailable.or(own_guard);
    let directory = b
.document
.resource_directory
.iter()
.map(|r| (r.id.as_str(), r))
.collect();
    let mut rows = vec![];
    for a in &b.document.input.activities {
        let mut notices = vec![];
        let budget = crate::earned_value::resource_budget(a, &directory, &mut notices)?;
        let mut row = PlannedValueRow {
            activity_id: a.id.clone(),
            baseline_name: b.document.activity_names.get(&a.id).cloned(),
            budget: None,
            planned_value: None,
            baseline_start: None,
            baseline_finish: None,
            calendar_id: a.calendar.clone(),
            working_hours: None,
            elapsed_working_hours: None,
            notices,
        };
        let result = if let Some(reason) = calculation_unavailable {
            Err(reason.to_owned())
        } else {
            b.calculation
.as_ref()
.ok_or("Baseline has no independent calculation".to_owned())
.and_then(|c| window(b, c, a, cutoff))
        };
        match result {
            Ok((start, finish, elapsed)) => {
                row.baseline_start = Some(start.into());
                row.baseline_finish = Some(finish.into());
                row.working_hours = Some(a.duration_hours.whole_int());
                row.elapsed_working_hours = Some(elapsed);
                row.planned_value = budget
.as_ref()
.map(|m| {
                        Ok::<_, String>(ExactMoney {
                            currency: m.currency.clone(),
                            amount: m
.value
                                // Normalize within the time fraction before cross-cancelling
                                // with money; e.g. 1000/1000 must multiply by 1, not 1000.
.multiply(Ratio::new(
                                    u128::from(elapsed),
                                    u128::from(a.duration_hours.whole_int()),
)?)?
.text(),
                        })
                    })
.transpose()?;
            }
            Err(reason) => row
.notices
.push(format!("Planned value unavailable: {reason}")),
        }
        row.budget = budget.map(crate::earned_value::Amount::output);
        rows.push(row);
    }
    rows.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
    Ok(rows)
}

use sam_domain::{
    planned_value::{WbsAmounts, WbsMoney, WbsPlannedValueRow},
    workspace::ProjectDocument,
};
use std::collections::BTreeMap;

#[derive(Default)]
struct Tally {
    known: BTreeMap<String, Ratio>,
    unknown: Vec<String>,
}
impl Tally {
    fn add(&mut self, id: &str, value: Option<&ExactMoney>) -> Result<(), String> {
        let Some(value) = value else {
            self.unknown.push(id.into());
            return Ok(());
        };
        // Derived amounts are reduced unsigned integers/fractions. Do not apply
        // user-input decimal bounds to a product or an aggregate.
        let (n, d) = value.amount.split_once('/').unwrap_or((&value.amount, "1"));
        let amount = Ratio::new(
            n.parse().map_err(|_| "Invalid derived money numerator")?,
            d.parse().map_err(|_| "Invalid derived money denominator")?,
)?;
        let slot = self
.known
.entry(value.currency.clone())
.or_insert(Ratio(0, 1));
        *slot = slot.add(amount)?;
        Ok(())
    }
    fn output(mut self, count: usize) -> WbsMoney {
        self.unknown.sort();
        let known_by_currency: Vec<_> = self
.known
.into_iter()
.map(|(currency, value)| ExactMoney {
                currency,
                amount: value.text(),
            })
.collect();
        let mut notices = vec![];
        if count == 0 {
            notices.push("Empty scope: no activities, amount or currency".into());
        }
        if !self.unknown.is_empty() {
            notices.push("Total unavailable: unknown activity values; known currency subtotals are partial. See activity notices".into());
        }
        if known_by_currency.len() > 1 {
            notices.push("Total unavailable: mixed currencies; no conversion".into());
        }
        let total = if count > 0 && self.unknown.is_empty() && known_by_currency.len() == 1 {
            Some(known_by_currency[0].clone())
        } else {
            None
        };
        WbsMoney {
            total,
            known_by_currency,
            unknown_activity_ids: self.unknown,
            notices,
        }
    }
}
#[derive(Default)]
struct Group {
    count: usize,
    budget: Tally,
    planned: Tally,
}
impl Group {
    fn add(&mut self, row: &PlannedValueRow) -> Result<(), String> {
        self.count += 1;
        self.budget.add(&row.activity_id, row.budget.as_ref())?;
        self.planned
.add(&row.activity_id, row.planned_value.as_ref())
    }
    fn output(self) -> WbsAmounts {
        WbsAmounts {
            activity_count: self.count,
            budget: self.budget.output(self.count),
            planned_value: self.planned.output(self.count),
        }
    }
}

/// Aggregate an exact activity-report projection using only its frozen tree.
/// Session validates the baseline/profile; this pure helper also rejects tree or
/// projection mismatch, so a missing row cannot silently become a zero total.
pub fn wbs_rollup(
    doc: &ProjectDocument,
    rows: &[PlannedValueRow],
) -> Result<Vec<WbsPlannedValueRow>, String> {
    let parents: BTreeMap<_, _> = doc
.input
.wbs
.iter()
.map(|w| (w.id.as_str(), w.parent.as_deref()))
.collect();
    if parents.len() != doc.input.wbs.len() || parents.values().filter(|p| p.is_none()).count() != 1
    {
        return Err("Frozen WBS must have unique IDs and exactly one root".into());
    }
    // Cache bounded paths once, retaining the existing 128-level document guard.
    let mut paths = BTreeMap::new();
    for id in parents.keys() {
        let mut path = vec![];
        let mut seen = BTreeSet::new();
        let mut cursor = Some(*id);
        while let Some(at) = cursor {
            if !seen.insert(at) || path.len() >= 128 {
                return Err("Frozen WBS cycle or hierarchy exceeds 128 levels".into());
            }
            path.push(at);
            cursor = *parents.get(at).ok_or("Unknown frozen WBS parent")?;
        }
        paths.insert(*id, path);
    }
    let memberships: BTreeMap<_, _> = doc
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a.wbs.as_str()))
.collect();
    let actual: BTreeSet<_> = rows.iter().map(|r| r.activity_id.as_str()).collect();
    if memberships.len() != doc.input.activities.len()
        || actual.len() != rows.len()
        || actual != memberships.keys().copied().collect()
    {
        return Err("Frozen activities and planned-value rows must match exactly once".into());
    }
    let mut groups: BTreeMap<_, _> = parents
.keys()
.map(|id| {
            (
                *id,
                (Vec::<String>::new(), Group::default(), Group::default()),
)
        })
.collect();
    for row in rows {
        let id = memberships[row.activity_id.as_str()];
        let direct = groups
.get_mut(id)
.ok_or("Activity references unknown frozen WBS")?;
        direct.0.push(row.activity_id.clone());
        direct.1.add(row)?;
        for at in &paths[id] {
            groups
.get_mut(at)
.ok_or("Unknown frozen ancestor")?
.2
.add(row)?;
        }
    }
    groups
.into_iter()
.map(|(id, (mut members, direct, subtree))| {
            members.sort();
            Ok(WbsPlannedValueRow {
                wbs_id: id.into(),
                parent_id: parents[id].map(str::to_owned),
                baseline_name: doc
.wbs_names
.get(id)
.ok_or("Missing frozen WBS name")?
.clone(),
                direct_activity_ids: members,
                direct: direct.output(),
                subtree: subtree.output(),
            })
        })
.collect()
}
