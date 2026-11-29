//! Exact independent remaining-demand aggregation over whole-hour calendar slots.
use crate::calendar::{HORIZON_DAYS, WorkCalendar, date};
use chrono::{NaiveDateTime, TimeDelta};
use sam_domain::{
    assignments::{RESULT_FIELD, ResourceCalculation},
    resource_usage::{ResourceUsage, UsageInterval},
    schedule::{ProjectSnapshot, ScheduleSettings},
    workspace::{LocalResource, ResourceType},
};
use std::collections::BTreeMap;
const RANGE: &str = "Resource usage exceeds checked exact rational arithmetic range";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ratio(pub(crate) u128, pub(crate) u128);
impl Ratio {
    pub(crate) fn multiply(self, b: Self) -> Result<Self, String> {
        // Cross-cancel before multiplication to retain the existing checked range.
        let a = Self::new(self.0, b.1)?;
        let b = Self::new(b.0, self.1)?;
        Self::new(
            a.0.checked_mul(b.0).ok_or(RANGE)?,
            a.1.checked_mul(b.1).ok_or(RANGE)?,
)
    }
    pub(crate) fn new(n: u128, d: u128) -> Result<Self, String> {
        if d == 0 {
            return Err(RANGE.into());
        }
        let (mut a, mut b) = (n, d);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Ok(Self(n / a, d / a))
    }
    pub(crate) fn parse(s: &str) -> Result<Self, String> {
        if let Some((n, d)) = s.split_once('/') {
            Self::new(n.parse().map_err(|_| RANGE)?, d.parse().map_err(|_| RANGE)?)
        } else {
            let (n, s) = sam_domain::costs::decimal(s)?;
            Self::new(n, 10u128.checked_pow(s).ok_or(RANGE)?)
        }
    }
    fn aligned(self, b: Self) -> Result<(u128, u128, u128), String> {
        let g = Self::new(self.1, b.1)?;
        Ok((
            self.0.checked_mul(g.1).ok_or(RANGE)?,
            b.0.checked_mul(g.0).ok_or(RANGE)?,
            self.1.checked_mul(g.1).ok_or(RANGE)?,
))
    }
    pub(crate) fn add(self, b: Self) -> Result<Self, String> {
        let (a, b, d) = self.aligned(b)?;
        Self::new(a.checked_add(b).ok_or(RANGE)?, d)
    }
    pub(crate) fn excess(self, b: Self) -> Result<Self, String> {
        let (a, b, d) = self.aligned(b)?;
        Self::new(a.saturating_sub(b), d)
    }
    pub(crate) fn text(self) -> String {
        if self.1 == 1 {
            self.0.to_string()
        } else {
            format!("{}/{}", self.0, self.1)
        }
    }
}
const ZERO: Ratio = Ratio(0, 1);
type Slots = BTreeMap<NaiveDateTime, (Ratio, Vec<String>)>;
pub fn resource_usage(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    dir: &[LocalResource],
) -> Result<Vec<ResourceUsage>, String> {
    for r in dir { sam_domain::resource_usage::validate_dated_capacities(r)?; }
    let results = crate::calculate_with_resources(p, s, dir)?;
    let start = date(&p.project.data_date)?;
    let horizon = start
.checked_add_signed(TimeDelta::days(HORIZON_DAYS))
.ok_or(RANGE)?;
    let activities: BTreeMap<_, _> = p.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let directory: BTreeMap<_, _> = dir.iter().map(|r| (r.id.as_str(), r)).collect();
    let calendars = p
.calendars()
.map(|c| Ok((c.id.as_str(), WorkCalendar::new(&p.resolved(c)?)?)))
.collect::<Result<BTreeMap<_, _>, String>>()?;
    let mut slots: BTreeMap<String, Slots> = BTreeMap::new();
    let mut visits = 0i64;
    for result in results {
        let a = activities[result.key.activity.as_str()];
        let Some(text) = result.values.get(RESULT_FIELD) else {
            continue;
        };
        let rows: Vec<ResourceCalculation> =
            serde_json::from_str(text).map_err(|e| e.to_string())?;
        for row in rows {
            let rate = Ratio::parse(&row.remaining_units_per_hour)?;
            if rate == ZERO {
                continue;
            }
            let r = directory
.get(row.resource_id.as_str())
.ok_or("Unknown resource in usage")?;
            let calendar_id = if a.activity_type == "resource_dependent" {
                r.calendar_id
.as_deref()
.ok_or("Resource calendar is missing")?
            } else {
                &a.calendar
            };
            let cal = calendars
.get(calendar_id)
.ok_or("Unknown demand calendar")?;
            let (mut at, end) = (date(&row.start)?, date(&row.finish)?);
            if at < start || end < at || end > horizon {
                return Err(
                    "Resource usage requires future windows within Data Date + 3660 elapsed days"
.into(),
);
            }
            visits = visits.checked_add((end - at).num_hours()).ok_or(RANGE)?;
            if visits > 2_000_000 {
                return Err("Resource usage exceeds 2000000 assignment civil-hour visits; no partial report produced".into());
            }
            // CURVES-3 follow-up (d): an unstarted assignment with a curve books, at the j-th of its window's n
            // working hours, its remaining units times the curve's share of that hour (the standard rule, reference cases), as the
            // dated-costs report prices it; other assignments book their flat rate.
            let curve = a.resources.iter()
.filter(|v| sam_domain::assignments::ResourceAssignment::recognized(v))
.filter_map(|v| sam_domain::assignments::ResourceAssignment::read(v).ok())
.find(|x| x.resource_id == row.resource_id)
.and_then(|x| match x.distribution {
                    Some(sam_domain::resource_distribution::AssignmentDistribution::Curve { weights, .. }) if a.status == "not_started" =>
                        Some((weights, x.remaining_units_hours)),
                    _ => None,
                });
            let curve = match curve {
                Some((weights, remaining)) => {
                    let mut hours = vec![];
                    let mut t = at;
                    while t < end {
                        if cal.working_at(t) {
                            hours.push(t);
                        }
                        t += TimeDelta::hours(1);
                    }
                    Some((weights, hours.len(), crate::resource_distribution::first_day_hours(&hours), Ratio::parse(&remaining)?))
                }
                None => None,
            };
            let target = slots.entry(row.resource_id).or_default();
            let mut slot = 0usize;
            while at < end {
                if cal.working_at(at) {
                    let demand = match &curve {
                        Some((weights, n, first_day, total)) => total.multiply(crate::resource_distribution::fraction(weights, slot, *n, *first_day)?)?,
                        None => rate,
                    };
                    slot += 1;
                    let cell = target.entry(at).or_insert_with(|| (ZERO, vec![]));
                    cell.0 = cell.0.add(demand)?;
                    cell.1.push(a.id.clone());
                }
                at += TimeDelta::hours(1);
            }
        }
    }
    let mut out = Vec::new();
    for r in dir {
        if r.resource_type == ResourceType::Material {
            continue;
        }
        let capacity = r
.capacity_units_per_hour
.as_deref()
.map(Ratio::parse)
.transpose()?;
        let cal = r
.calendar_id
.as_deref()
.map(|id| calendars.get(id).ok_or("Unknown capacity calendar"))
.transpose()?;
        let mut known = (capacity.is_some() || !r.dated_capacities.is_empty() || r.shift.is_some()) && cal.is_some();
        let (mut total, mut excess) = (ZERO, ZERO);
        let mut intervals: Vec<UsageInterval> = Vec::new();
        for (at, (demand, mut ids)) in slots.remove(&r.id).unwrap_or_default() {
            ids.sort();
            let stamp=at.format("%Y-%m-%d %H:%M").to_string();
            // SHIFTS-2: a shifted resource's limit is the Max Units/Time of the shift period covering this hour.
            let (limit, limit_effective) = if let Some(shift) = &r.shift {
                let row = sam_domain::shifts::rate_at(shift, &stamp, chrono::Timelike::hour(&at));
                (
                    row.and_then(|x| x.max_units_per_hour.as_deref()).map(Ratio::parse).transpose()?,
                    row.map(|x| x.effective.clone()),
)
            } else if r.dated_capacities.is_empty() {
                (capacity, None)
            } else {
                let chosen = r.dated_capacities.partition_point(|row| row.effective <= stamp).checked_sub(1);
                (
                    chosen.map(|i| Ratio::parse(&r.dated_capacities[i].units_per_hour)).transpose()?,
                    chosen.map(|i| r.dated_capacities[i].effective.clone()),
)
            };
            let available = limit
.zip(cal)
.map(|(c, cal)| if cal.working_at(at) { c } else { ZERO });
            known &= available.is_some();
            let overload = available.map(|c| demand.excess(c)).transpose()?;
            total = total.add(demand)?;
            if let Some(v) = overload {
                excess = excess.add(v)?;
            }
            let row = UsageInterval {
                capacity_effective: limit_effective,
                start: at.format("%Y-%m-%d %H:%M").to_string(),
                finish: (at + TimeDelta::hours(1))
.format("%Y-%m-%d %H:%M")
.to_string(),
                activity_ids: ids,
                demand_units_per_hour: demand.text(),
                capacity_units_per_hour: available.map(Ratio::text),
                overload_units_per_hour: overload.map(Ratio::text),
            };
            if let Some(last) = intervals.last_mut()
                && last.finish == row.start
                && last.activity_ids == row.activity_ids
                && last.demand_units_per_hour == row.demand_units_per_hour
                && last.capacity_units_per_hour == row.capacity_units_per_hour
                && last.overload_units_per_hour == row.overload_units_per_hour
                && last.capacity_effective == row.capacity_effective
            {
                last.finish = row.finish;
            } else {
                intervals.push(row);
            }
        }
        out.push(ResourceUsage {
            dated_capacities: r.dated_capacities.clone(),
            resource_id: r.id.clone(),
            capacity_units_per_hour: r.capacity_units_per_hour.clone(),
            calendar_id: r.calendar_id.clone(),
            note: if known {
                "Explicit flat or effective-dated capacity on resource calendar; idle intervals omitted."
            } else {
                "Unknown overload: capacity/calendar missing or demand precedes first dated limit; known interval subtotals are not a complete overload total."
            }
.into(),
            remaining_units_hours: total.text(),
            overload_units_hours: known.then(|| excess.text()),
            intervals,
        });
    }
    out.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
    Ok(out)
}
