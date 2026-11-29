use crate::schedule_indicators::Fraction;
use chrono::NaiveDate;
use sam_domain::{
    resource_details::Record,
    schedule::Calendar,
    usage_grid::{Bucket, Request},
    user_preferences::RoleLimitSource,
    workspace::{LocalResource, ProjectDocument, ResourceType},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Serialize, Deserialize)]
pub struct Line {
    pub role_id: String,
    pub name: String,
    /// Exact hours per bucket. Unavailable capacity is null.
    pub limit_hours: Vec<Option<String>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RoleLimits {
    pub source: RoleLimitSource,
    pub buckets: Vec<Bucket>,
    pub lines: Vec<Line>,
}

pub fn report(
    doc: &ProjectDocument,
    request: &Request,
    source: RoleLimitSource,
) -> Result<RoleLimits, String> {
    let grid = super::report(doc, request)?;
    from_buckets(doc, &grid.buckets, request, source)
}

fn resource_hours(
    resource: &LocalResource,
    calendar: Option<&Calendar>,
    from: &str,
    to: &str,
) -> Option<String> {
    let calendar = calendar?;
    if resource.shift.is_some() {
        return None;
    }
    let rates = &resource.dated_capacities;
    if rates.is_empty() {
        let minutes = sam_engine::compat::actual_duration_minutes(calendar, from, to).ok()?;
        return if minutes == 0 {
            Some("0".into())
        } else {
            capacity(resource.capacity_units_per_hour.as_deref()?, minutes)
        };
    }
    dated_hours(
        calendar,
        from,
        to,
        rates,
        |r| &r.effective,
        |r| Some(&r.units_per_hour),
)
}

fn dated_hours<T>(
    calendar: &Calendar,
    from: &str,
    to: &str,
    rates: &[T],
    effective: impl Fn(&T) -> &str,
    capacity_rate: impl Fn(&T) -> Option<&str>,
) -> Option<String> {
    let mut at = from;
    let mut next = rates.partition_point(|rate| effective(rate) <= at);
    let mut amounts = Vec::new();
    while at < to {
        let end = rates.get(next).map_or(to, |rate| to.min(effective(rate)));
        let minutes = sam_engine::compat::actual_duration_minutes(calendar, at, end).ok()?;
        if minutes > 0 {
            amounts.push(capacity(
                capacity_rate(rates.get(next.checked_sub(1)?)?)?,
                minutes,
)?);
        }
        at = end;
        next += 1;
    }
    sum(&amounts)
}

fn capacity(rate: &str, minutes: i64) -> Option<String> {
    Fraction::from_amount(rate)
.ok()?
.multiply(Fraction::new(minutes.try_into().ok()?, 60).ok()?)
.ok()
.map(Fraction::text)
}

fn sum(values: &[String]) -> Option<String> {
    if values.is_empty() {
        Some("0".into())
    } else {
        sam_engine::sum_exact_cost_amounts(values).ok()
    }
}

pub fn from_buckets(
    doc: &ProjectDocument,
    buckets: &[Bucket],
    request: &Request,
    source: RoleLimitSource,
) -> Result<RoleLimits, String> {
    let records = sam_domain::resource_details::read(doc)?;
    let resources: BTreeMap<_, _> = doc
.resource_directory
.iter()
.map(|r| (r.id.as_str(), r))
.collect();
    let mut members = BTreeMap::<_, Vec<_>>::new();
    let mut dictionary = BTreeMap::new();
    let mut roles = BTreeMap::new();
    for record in &records {
        match record {
            Record::Role { id, name, .. } => {
                roles.insert(id, name);
            }
            Record::RoleRates { role_id, rates } => {
                dictionary.insert(role_id, rates);
            }
            Record::PrimaryRole {
                resource_id,
                role_id,
            } if source.calculated() => {
                let Some(&r) = resources.get(resource_id.as_str()) else {
                    return Err(
                        "Primary role refers to a resource outside the supplied directory".into(),
);
                };
                // The standard "Exclude inactive resources": on, only
                // active primary resources count; off, inactive ones count too.
                let counted = r.active != Some(false) || source == RoleLimitSource::AllPrimaryResources;
                if counted && r.resource_type != ResourceType::Material {
                    members.entry(role_id).or_default().push(r);
                }
            }
            _ => {}
        }
    }
    if roles
.len()
.max(resources.len())
.saturating_mul(buckets.len())
        > 2_000_000
    {
        return Err("Role limits exceed 2000000 cells; narrow the usage window".into());
    }
    let project = &doc.input;
    let mut calendars = BTreeMap::new();
    let resolve = |id| {
        project
.calendar_by_id(id)
.and_then(|c| project.resolved(c).ok())
    };
    let project_cal = resolve(&project.calendar.id);
    for resource in members.values().flatten() {
        if let Some(id) = &resource.calendar_id {
            calendars.entry(id.as_str()).or_insert_with(|| resolve(id));
        }
    }
    let end = request
.to
.as_deref()
.map(|date| {
            NaiveDate::parse_from_str(date, "%Y-%m-%d")
.ok()
.and_then(|d| d.succ_opt())
.map(|d| d.to_string())
.ok_or("Invalid usage window end")
        })
.transpose()?;
    let lines = roles
.into_iter()
.map(|(id, name)| {
            let mut running = Some("0".to_owned());
            let limit_hours = buckets
.iter()
.map(|bucket| {
                    let from = format!(
                        "{} 00:00",
                        request
.from
.as_deref()
.map_or(bucket.start.as_str(), |d| d.max(&bucket.start))
);
                    let to = format!(
                        "{} 00:00",
                        end.as_deref()
.map_or(bucket.finish.as_str(), |d| d.min(&bucket.finish))
);
                    let value = match source {
                        RoleLimitSource::Dictionary => dictionary
.get(id)
.zip(project_cal.as_ref())
.and_then(|(rates, calendar)| {
                                dated_hours(
                                    calendar,
                                    &from,
                                    &to,
                                    rates,
                                    |r| &r.effective,
                                    |r| r.max_units_per_hour.as_deref(),
)
                            }),
                        RoleLimitSource::ActivePrimaryResources | RoleLimitSource::AllPrimaryResources => members
.get(id)
.into_iter()
.flatten()
.map(|r| {
                                let calendar = calendars.get(r.calendar_id.as_deref()?)?.as_ref();
                                resource_hours(r, calendar, &from, &to)
                            })
.collect::<Option<Vec<_>>>()
.and_then(|amounts| sum(&amounts)),
                    };
                    if request.cumulative {
                        running = running.take().zip(value).and_then(|(a, b)| sum(&[a, b]));
                        running.clone()
                    } else {
                        value
                    }
                })
.collect();
            Line {
                role_id: id.clone(),
                name: name.clone(),
                limit_hours,
            }
        })
.collect();
    Ok(RoleLimits {
        source,
        buckets: buckets.to_vec(),
        lines,
    })
}
