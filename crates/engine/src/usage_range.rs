//! Turn reviewed calendar-bucket edits into exact, complete hourly distribution plans.
use crate::{resource_distribution::usage_hours, resource_usage::Ratio};
use sam_domain::{
    assignments::ResourceAssignment,
    resource_distribution::{AssignmentDistribution, Edit, ManualBucket},
    usage_grid::{Bucket, Request},
    workspace::ProjectDocument,
};

const ZERO: Ratio = Ratio(0, 1);

/// Proposed cell values in chronological order. Blank cells retain their saved spread.
pub struct AssignmentEdit {
    pub activity: String,
    pub resource: String,
    pub planned: bool,
    pub cells: Vec<Option<String>>,
}

fn value(text: &str) -> Result<Ratio, String> {
    let text = text.trim();
    let (number, multiplier) = if let Some(minutes) = text.strip_suffix(" min") {
        (minutes, Ratio::new(1, 60)?)
    } else {
        (text.strip_suffix(" h").unwrap_or(text), Ratio(1, 1))
    };
    let exact = if let Some((mantissa, exponent)) = number.split_once(['e', 'E']) {
        let exponent: i32 = exponent.parse().map_err(|_| "Invalid Excel exponent.")?;
        let scale = 10_u128
.checked_pow(exponent.unsigned_abs())
.ok_or("Excel exponent exceeds exact range.")?;
        let factor = if exponent < 0 {
            Ratio(1, scale)
        } else {
            Ratio(scale, 1)
        };
        Ratio::parse(mantissa)?.multiply(factor)?
    } else {
        Ratio::parse(number)?
    };
    exact.multiply(multiplier)
}

/// A manual hourly bucket holds exact decimal text (`AssignmentDistribution::validate` reads it with
/// `costs::decimal`, at most 9 places), not a fraction: 13/16 h is written 0.8125. A share with no exact decimal
/// within 9 places is refused in words, never rounded.
fn bucket_hours(value: Ratio, label: &str) -> Result<String, String> {
    for places in 0..=9u32 {
        let scale = 10_u128.pow(places);
        if scale % value.1 != 0 {
            continue;
        }
        let digits = value
.0
.checked_mul(scale / value.1)
.ok_or("Range paste exceeds exact decimal range.")?
.to_string();
        if places == 0 {
            return Ok(digits);
        }
        let digits = format!("{digits:0>width$}", width = places as usize + 1);
        let (whole, fraction) = digits.split_at(digits.len() - places as usize);
        return Ok(format!("{whole}.{fraction}"));
    }
    Err(format!(
        "{label}: the pasted hours do not spread into exact hourly values of at most 9 decimal places. Nothing was staged."
))
}

/// Use Excel numbers when their decimal expansion fits its 15-digit precision.
/// Other exact values are text with an hours suffix, which keeps Excel from treating ratios as dates.
pub fn clipboard_hours(text: &str) -> Result<String, String> {
    let value = Ratio::parse(text)?;
    let whole = (value.0 / value.1).to_string();
    let mut decimal = whole.clone();
    let mut remainder = value.0 % value.1;
    if remainder > 0 {
        decimal.push('.');
    }
    let decimal_places = 15usize
.saturating_sub(if whole == "0" { 0 } else { whole.len() })
.min(9);
    for _ in 0..decimal_places {
        if remainder == 0 {
            break;
        }
        let Some(tens) = remainder.checked_mul(10) else {
            break;
        };
        decimal.push(char::from(b'0' + (tens / value.1) as u8));
        remainder = tens % value.1;
    }
    if remainder == 0 && whole.len() <= 15 {
        Ok(decimal)
    } else {
        Ok(format!("{} h", value.text()))
    }
}

pub fn edits(
    doc: &ProjectDocument,
    request: &Request,
    buckets: &[Bucket],
    rows: &[AssignmentEdit],
) -> Result<Vec<Edit>, String> {
    if request.cumulative {
        return Err("Cumulative spread cells are read-only.".into());
    }
    let hours = usage_hours(doc, false)?;
    let mut edits = Vec::new();
    let mut grouped = std::collections::BTreeMap::<(&str, &str), Vec<&AssignmentEdit>>::new();
    for row in rows {
        if row.cells.len() != buckets.len() {
            return Err("Paste width does not match the selected buckets.".into());
        }
        grouped
.entry((&row.resource, &row.activity))
.or_default()
.push(row);
    }
    for ((resource, activity), rows) in grouped {
        let label = format!("Activity {activity}, resource {resource}");
        let activity_record = doc
.input
.activities
.iter()
.find(|entry| entry.id == activity)
.ok_or_else(|| format!("{label} is missing."))?;
        let assignment = activity_record
.resources
.iter()
.find(|entry| entry["resource_id"] == resource)
.ok_or_else(|| format!("{label} is missing."))
.and_then(ResourceAssignment::read)?;
        if activity_record.status != "not_started"
            || activity_record.activity_type != "task_dependent"
            || activity_record.actual_start.is_some()
            || activity_record.actual_finish.is_some()
            || activity_record.remaining_duration_hours.is_some()
            || assignment
.distribution
.as_ref()
.is_some_and(|plan| matches!(plan, AssignmentDistribution::Curve { .. }))
        {
            return Err(format!(
                "{label} is read-only for range paste. Select an unstarted Task Dependent assignment without a curve."
));
        }
        let saved = hours
.get(&(resource.to_owned(), activity.to_owned()))
.ok_or_else(|| format!("{label} has no editable working hours."))?;
        let mut hour_rows: Vec<_> = saved
.iter()
.map(|(&at, &values)| (at, (values.0, values.1)))
.collect();
        let day = |text: &str| {
            chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
.map_err(|_| format!("Invalid bucket date {text}."))
        };
        let from = request.from.as_deref().map(day).transpose()?;
        let to = request.to.as_deref().map(day).transpose()?;
        let mut changed = false;
        for row in rows {
            for (bucket, cell) in buckets.iter().zip(&row.cells) {
                let Some(text) = cell else {
                    continue;
                };
                let start = day(&bucket.start)?;
                let finish = day(&bucket.finish)?;
                let target =
                    value(text).map_err(|error| format!("{label}, {}: {error}", bucket.label))?;
                let first = hour_rows.partition_point(|(at, _)| {
                    at.date() < start || from.is_some_and(|day| at.date() < day)
                });
                let past = hour_rows.partition_point(|(at, _)| {
                    at.date() < finish && to.is_none_or(|day| at.date() <= day)
                });
                if past <= first {
                    return Err(format!(
                        "{label}, {} has no editable working hours.",
                        bucket.label
));
                }
                let values = &mut hour_rows[first..past];
                let total = values
.iter()
.try_fold(ZERO, |total, (_, (planned, remaining))| {
                        total.add(if row.planned { *planned } else { *remaining })
                    })?;
                if total == target {
                    continue;
                }
                changed = true;
                let ratio = if total == ZERO {
                    target.multiply(Ratio::new(1, values.len() as u128)?)?
                } else {
                    target.multiply(Ratio::new(total.1, total.0)?)?
                };
                for (_, (planned, remaining)) in values {
                    let value = if row.planned { planned } else { remaining };
                    *value = if total == ZERO {
                        ratio
                    } else {
                        value.multiply(ratio)?
                    };
                }
            }
        }
        if !changed {
            continue;
        }
        let (planned, remaining) = hour_rows
.iter()
.try_fold((ZERO, ZERO), |(p, r), (_, (hours_p, hours_r))| {
                Ok::<_, String>((p.add(*hours_p)?, r.add(*hours_r)?))
            })?;
        if planned != Ratio::parse(&assignment.planned_units_hours)?
            || remaining != Ratio::parse(&assignment.remaining_units_hours)?
        {
            return Err(format!(
                "{label}: the paste must preserve planned and remaining assignment totals."
));
        }
        let buckets = hour_rows
.into_iter()
.map(|(at, (planned, remaining))| {
                Ok(ManualBucket {
                    start: at.format("%Y-%m-%d %H:%M").to_string(),
                    finish: (at + chrono::TimeDelta::hours(1))
.format("%Y-%m-%d %H:%M")
.to_string(),
                    planned_units_hours: bucket_hours(planned, &label)?,
                    remaining_units_hours: bucket_hours(remaining, &label)?,
                })
            })
.collect::<Result<_, String>>()?;
        edits.push(Edit::SetManual {
            activity_id: activity.into(),
            resource_id: resource.into(),
            buckets,
            replace: assignment.distribution.is_some(),
        });
    }
    Ok(edits)
}
