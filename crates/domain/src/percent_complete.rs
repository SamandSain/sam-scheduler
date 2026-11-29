//! percent complete types (PCT-COMPLETE-TYPES, B34, ACTIVITIES-011): Duration, Physical and Units.
//!
//! Source: The 22.12 release help, "Percent complete types". The activity's % Complete is:
//! - Duration: (Original Duration - Remaining Duration) / Original Duration; 0 when not started, 100 when finished;
//! - Physical: the Physical % Complete the planner enters (kept whatever the type);
//! - Units: actual units / at-completion units over the activity's labor and nonlabor hour assignments.
//! The type drives the activity % Complete shown and, through it, earned value when no manual performance percent
//! is entered (the standard "Activity percent complete" technique). It does not move any date: the schedule uses the
//! remaining duration under every type. Results are exact decimals rounded half up to 6 places (the standard behaviour keeps doubles).
use crate::assignments::{AssignmentKind, ResourceAssignment};
use crate::schedule::Activity;

pub const TYPES: [&str; 3] = ["duration", "physical", "units"];

pub fn validate_type(value: &str) -> Result<(), String> {
    if TYPES.contains(&value) {
        Ok(())
    } else {
        Err(format!("Percent Complete Type {value:?}: use Duration, Physical or Units"))
    }
}

/// A Physical % Complete: a decimal from 0 to 100.
pub fn validate_physical(text: &str) -> Result<(), String> {
    crate::earned_value::validate_percentage(text).map_err(|_| "Physical % Complete must be a number from 0 to 100".to_string())
}

const PLACES: u32 = 6;

fn ratio_percent(numerator: u128, denominator: u128) -> Result<String, String> {
    if denominator == 0 {
        return Ok("0".into());
    }
    let scale = 10u128.pow(PLACES);
    let scaled = numerator.checked_mul(100 * scale).ok_or("Percent complete exceeds the arithmetic range")?;
    let q = (scaled + denominator / 2) / denominator;
    let q = q.min(100 * scale);
    let fraction = format!("{:06}", q % scale);
    let fraction = fraction.trim_end_matches('0');
    Ok(if fraction.is_empty() { (q / scale).to_string() } else { format!("{}.{fraction}", q / scale) })
}

/// The activity's % Complete by its type; None when the type has nothing to measure (Units with no hour assignment).
pub fn activity_percent(a: &Activity) -> Result<Option<String>, String> {
    validate_type(&a.percent_complete_type)?;
    match a.percent_complete_type.as_str() {
        "physical" => Ok(Some(a.physical_percent_complete.clone().unwrap_or_else(|| "0".into()))),
        "duration" => Ok(Some(match a.status.as_str() {
            "completed" => "100".into(),
            "not_started" => "0".into(),
            _ => {
                let original = u128::from(a.duration_hours.minutes());
                let remaining = u128::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes());
                ratio_percent(original.saturating_sub(remaining), original)?
            }
        })),
        _ => {
            let (mut actual, mut total, mut scale, mut any) = (0u128, 0u128, 0u32, false);
            let mut rows = vec![];
            for value in &a.resources {
                if !ResourceAssignment::recognized(value) {
                    continue;
                }
                let row = ResourceAssignment::read(value)?;
                if row.kind != AssignmentKind::LocalHours {
                    continue;
                }
                let done = row.actual_units_hours.clone().unwrap_or_else(|| "0".into());
                let left = row.remaining_units_hours.clone();
                for text in [&done, &left] {
                    scale = scale.max(crate::costs::decimal(text)?.1);
                }
                rows.push((done, left));
                any = true;
            }
            if !any {
                return Ok(None);
            }
            for (done, left) in rows {
                let lift = |text: &str| -> Result<u128, String> {
                    let (n, s) = crate::costs::decimal(text)?;
                    n.checked_mul(10u128.pow(scale - s)).ok_or_else(|| "Units exceed the arithmetic range".to_string())
                };
                let (d, l) = (lift(&done)?, lift(&left)?);
                actual = actual.checked_add(d).ok_or("Units exceed the arithmetic range")?;
                total = total.checked_add(d).and_then(|t| t.checked_add(l)).ok_or("Units exceed the arithmetic range")?;
            }
            Ok(Some(ratio_percent(actual, total)?))
        }
    }
}
