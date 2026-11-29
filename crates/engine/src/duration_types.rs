//! Duration-type edit arithmetic (ACTIVITIES-010). The table of what recalculates
//! lives in `sam_domain::duration_types`; this is the exact arithmetic for the one
//! edit that changes an activity's Duration: Units on a Fixed Units activity, and
//! for a Remaining Duration edit on an activity whose assignments carry the work.

use crate::resource_preview::decimal_pair;
use sam_domain::duration_types::{DurationType, Quantity};

/// One assignment's remaining quantities after its activity's Remaining Duration is entered (rdalap2 fix round,;
/// follows the new remaining duration and the other stays: Fixed Units and Fixed Duration & Units keep the remaining units
/// and take Units/Time = units over the new duration (the standard behaviour writes it to 15 significant digits); Fixed Units/Time and Fixed
/// Duration & Units/Time keep the Units/Time and take units = Units/Time x duration (the standard 6 places, `compat_units`).
/// `rate` is the remaining Units/Time the assignment holds (None: the units over `old_minutes`). Returns (remaining units,
/// remaining Units/Time); a remaining duration of 0 leaves the Units/Time as it was and, where units follow, no units.
/// Remaining Duration edit per type on a Resource Dependent activity.
pub fn remaining_after_duration_edit(
    kind: DurationType,
    units: &str,
    rate: Option<&str>,
    old_minutes: i64,
    new_minutes: i64,
) -> Result<(String, Option<String>), String> {
    let current_rate = match rate {
        Some(r) => Some(r.to_owned()),
        None => compat_rate(units, old_minutes)?,
    };
    match kind.recalculates(Quantity::Duration) {
        Quantity::UnitsPerTime => {
            let rate = if new_minutes > 0 { compat_rate(units, new_minutes)? } else { current_rate };
            Ok((units.to_owned(), rate))
        }
        Quantity::Units => {
            let Some(rate) = current_rate else { return Ok((units.to_owned(), None)) };
            let hours = sam_domain::work_time::format_minutes(new_minutes.max(0));
            let units = if new_minutes > 0 { sam_domain::assignments::compat_units(&rate, &hours)? } else { "0".to_owned() };
            Ok((units, Some(rate)))
        }
        Quantity::Duration => Ok((units.to_owned(), current_rate)),
    }
}

/// Units over working minutes as an hourly rate, as the standard behaviour prints the double quotient of units over hours
/// (`sam_domain::compat_version::compat_number`: 14 units over 81 h is 0.172839506172839, where the exact quotient rounded half up
/// gives 0.17283950617284; nightcov F2). None for no minutes.
pub fn compat_rate(units: &str, minutes: i64) -> Result<Option<String>, String> {
    if minutes <= 0 {
        return Ok(None);
    }
    let (n, _) = crate::resources::wide_decimal(units)?;
    if n == 0 {
        return Ok(Some("0".into()));
    }
    let units: f64 = units.parse().map_err(|_| format!("{units:?} is not an unsigned decimal"))?;
    Ok(Some(sam_domain::compat_version::compat_number(units / (minutes as f64 / 60.0))))
}

/// Fixed Units: editing an assignment's Units keeps its units/time, so the activity
/// Duration becomes `duration * new_units / old_units`. The result must be a whole
/// number of working hours; SAM never rounds it.
pub fn duration_after_units_edit(
    duration_hours: u32,
    old_units: &str,
    new_units: &str,
) -> Result<u32, String> {
    let (old_n, old_s) = decimal_pair(old_units)?;
    let (new_n, new_s) = decimal_pair(new_units)?;
    let numerator = u128::from(duration_hours)
.checked_mul(new_n)
.and_then(|v| v.checked_mul(old_s))
.ok_or("Units exceed exact arithmetic range")?;
    let denominator = new_s
.checked_mul(old_n)
.ok_or("Units exceed exact arithmetic range")?;
    if numerator % denominator != 0 {
        return Err("Fixed Units: the new Units divided by the current Units/Time must give a whole-hour Duration; SAM never rounds it".into());
    }
    let hours = numerator / denominator;
    u32::try_from(hours)
.ok()
.filter(|h| crate::validate_duration("task_dependent", sam_domain::schedule::Hours::from_whole(*h)).is_ok())
.ok_or_else(|| "Fixed Units: the recalculated Duration is outside the supported range".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_change_scales_duration_exactly_or_refuses() {
        assert_eq!(duration_after_units_edit(8, "8", "16"), Ok(16));
        assert_eq!(duration_after_units_edit(10, "5.0", "2.5"), Ok(5));
        assert_eq!(duration_after_units_edit(3, "3", "2"), Ok(2));
        // 3 h * 3 / 2 = 4.5 h: a fraction of an hour, which SAM refuses rather than rounds.
        assert!(duration_after_units_edit(3, "2", "3").is_err());
        assert!(duration_after_units_edit(8, "8", "0").is_err());
    }

    #[test]
    fn a_remaining_duration_edit_follows_the_duration_type_table() {
        assert_eq!(compat_rate("20", 19 * 60).unwrap().as_deref(), Some("1.05263157894737"));
        assert_eq!(compat_rate("241", 24 * 60).unwrap().as_deref(), Some("10.0416666666667"));
        assert_eq!(compat_rate("96", 24 * 60).unwrap().as_deref(), Some("4"));
        assert_eq!(compat_rate("14", 81 * 60).unwrap().as_deref(), Some("0.172839506172839"));
        assert_eq!(compat_rate("8", 0).unwrap(), None);
        // 24 remaining units over 16 h, the remaining duration entered as 12 h.
        let edit = |kind| remaining_after_duration_edit(kind, "24", None, 16 * 60, 12 * 60).unwrap();
        assert_eq!(edit(DurationType::FixedUnits), ("24".into(), Some("2".into())));
        assert_eq!(edit(DurationType::FixedDurationAndUnits), ("24".into(), Some("2".into())));
        assert_eq!(edit(DurationType::FixedUnitsPerTime), ("18".into(), Some("1.5".into())));
        assert_eq!(edit(DurationType::FixedDurationAndUnitsPerTime), ("18".into(), Some("1.5".into())));
        // A held remaining Units/Time is the one kept; half an hour of duration.
        assert_eq!(remaining_after_duration_edit(DurationType::FixedUnitsPerTime, "24", Some("3"), 480, 450).unwrap(),
            ("22.5".into(), Some("3".into())));
        // No remaining duration: units follow to 0 where they recalculate, the Units/Time stays.
        assert_eq!(remaining_after_duration_edit(DurationType::FixedUnits, "24", None, 960, 0).unwrap(), ("24".into(), Some("1.5".into())));
        assert_eq!(remaining_after_duration_edit(DurationType::FixedUnitsPerTime, "24", None, 960, 0).unwrap(), ("0".into(), Some("1.5".into())));
    }
}

/// A rate the file gave stays as the file wrote it (the standard 15 digits) where SAM's exact quotient of the units over the working time
/// (kept as a fraction, "20/19") is the same rate to the standard precision: The 25.12 release keeps a Units/Time it was given on a Fixed Units/Time
/// or started assignment, and the work is rounded to the minute (e5_receipts a_file_rate_that_leaves_part_of_a_minute). Rates
pub(crate) fn keep_file_rates(allocations: &mut [sam_domain::assignments::ResourceCalculation], files: &[(&str, Option<&str>)]) {
    use crate::resource_usage::Ratio;
    for a in allocations {
        if !a.remaining_units_per_hour.contains('/') {
            continue;
        }
        let Some(file) = files.iter().find(|(id, _)| *id == a.resource_id).and_then(|(_, rate)| *rate) else { continue };
        let (Ok(exact), Ok(given)) = (Ratio::parse(&a.remaining_units_per_hour), Ratio::parse(file)) else { continue };
        // The very same rate keeps the exact fraction's text ("1/2"), as every contract expects; only a rate rounded is kept as written.
        if given != exact && crate::resources::within_compat_precision(given, exact).unwrap_or(false) {
            a.remaining_units_per_hour = file.to_owned();
        }
    }
}
