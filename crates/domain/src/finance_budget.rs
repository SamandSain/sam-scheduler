//! Budget log and budget spread (RESOURCES-013). SAM's own specification, taken from the standard behaviour
//! 22.12 help on budget change logs and spending plans (documented, not an observed capture).
//!
//! * A budget log entry is one explicit, signed change to a project or WBS budget with a date, a
//!   status (pending, approved, rejected), and optional responsible and reason text. The entered
//!   original and current budgets stay what the user typed; the log only reports what the
//!   approved entries would make the current budget (original plus approved), never overwriting it.
//! * A budget spread distributes a scope's current budget across the financial periods of one
//!   calendar from a first to a last period, in proportion to each period's inclusive civil days.
//!   The arithmetic is exact in the smallest unit (nine fractional places) and the remainder goes
//!   to the last period, so the parts always add up to the budget. A spread is derived output; it
//!   is never written as spending entries.
//!
//! Neither feature posts to a global ledger, converts currencies or derives budgets across WBS
//! levels or EPS nodes.
use serde::{Deserialize, Serialize};

pub const MAX_TEXT: usize = 256;
/// Fixed scale of every exact figure in this module (the money rule allows nine fractional places).
pub const SCALE: u32 = 9;
const UNIT: i128 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStatus {
    Pending,
    Approved,
    Rejected,
}
impl LogStatus {
    pub fn words(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Approved => "Approved",
            Self::Rejected => "Rejected",
        }
    }
}

/// Signed decimal text: an optional leading minus and an unsigned money decimal.
/// Returns (negative, magnitude text). Zero is refused: a log entry changes the budget.
pub fn split_signed(text: &str) -> Result<(bool, &str), String> {
    let (negative, magnitude) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (n, _) = crate::costs::decimal(magnitude)
.map_err(|_| "A budget change amount is an exact decimal with an optional leading minus")?;
    if n == 0 {
        return Err("A budget change amount must not be zero".into());
    }
    Ok((negative, magnitude))
}

/// Exact value of signed or unsigned decimal text in units of 10^-9.
pub fn scaled(text: &str) -> Result<i128, String> {
    let (negative, magnitude) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (n, s) = crate::costs::decimal(magnitude)?;
    let factor = 10u128
.checked_pow(SCALE.checked_sub(s).ok_or("Budget arithmetic supports nine fractional places")?)
.ok_or("Budget arithmetic range exceeded")?;
    let v = i128::try_from(n.checked_mul(factor).ok_or("Budget arithmetic range exceeded")?)
.map_err(|_| "Budget arithmetic range exceeded")?;
    Ok(if negative { -v } else { v })
}

/// Decimal text of a value in units of 10^-9, without trailing zeros; a minus only when negative.
pub fn text(v: i128) -> String {
    let sign = if v < 0 { "-" } else { "" };
    let a = v.unsigned_abs();
    let (whole, frac) = (a / UNIT as u128, a % UNIT as u128);
    if frac == 0 {
        return format!("{sign}{whole}");
    }
    let f = format!("{frac:09}");
    format!("{sign}{whole}.{}", f.trim_end_matches('0'))
}

fn plain_text(label: &str, s: &str) -> Result<(), String> {
    if s.trim().is_empty() || s.len() > MAX_TEXT || s.chars().any(char::is_control) {
        return Err(format!("{label} is 1-{MAX_TEXT} UTF-8 bytes without control characters when entered"));
    }
    Ok(())
}

/// Shape checks of one budget log entry (the scope and ID rules are the finance module's own).
pub fn validate_log(
    currency: &str,
    amount: &str,
    date: &str,
    responsible: &Option<String>,
    reason: &Option<String>,
) -> Result<(), String> {
    crate::costs::Money { currency: currency.to_string(), amount: "0".into() }.validate()?;
    split_signed(amount)?;
    crate::finance::date(date)?;
    if let Some(r) = responsible {
        plain_text("Responsible", r)?;
    }
    if let Some(r) = reason {
        plain_text("Reason", r)?;
    }
    Ok(())
}

/// A period of the spread: (id, start, end), civil dates.
pub type SpreadPeriod = (String, String, String);

/// Inclusive civil day count of one period.
pub fn days(start: &str, end: &str) -> Result<i64, String> {
    Ok((crate::finance::date(end)? - crate::finance::date(start)?).num_days() + 1)
}

/// Periods of `calendar` from `first` to `last` by start date. `periods` holds
/// (id, calendar id, start, end). Refuses unknown or foreign periods and a reversed range.
pub fn spread_range(
    calendar: &str,
    first: &str,
    last: &str,
    periods: &[(&str, &str, &str, &str)],
) -> Result<Vec<SpreadPeriod>, String> {
    let find = |id: &str| {
        periods
.iter()
.find(|p| p.0 == id)
.ok_or_else(|| format!("Budget spread references unknown financial period {id}; clear the spread before deleting"))
    };
    let (a, b) = (find(first)?, find(last)?);
    if a.1 != calendar || b.1 != calendar {
        return Err("A budget spread's periods must belong to its financial calendar".into());
    }
    if a.2 > b.2 {
        return Err("A budget spread's first period must not start after its last period".into());
    }
    let mut v: Vec<SpreadPeriod> = periods
.iter()
.filter(|p| p.1 == calendar && p.2 >= a.2 && p.2 <= b.2)
.map(|p| (p.0.to_string(), p.2.to_string(), p.3.to_string()))
.collect();
    v.sort_by(|x, y| x.1.cmp(&y.1));
    Ok(v)
}

/// Spread `total` (exact decimal text) over the periods in proportion to inclusive days. Returns
/// (period id, days, amount text) per period; the amounts add up to `total` exactly.
pub fn interpolate(total: &str, periods: &[SpreadPeriod]) -> Result<Vec<(String, i64, String)>, String> {
    if periods.is_empty() {
        return Err("A budget spread needs at least one period".into());
    }
    let t = scaled(total)?;
    let counts = periods.iter().map(|p| days(&p.1, &p.2)).collect::<Result<Vec<_>, _>>()?;
    let all: i64 = counts.iter().sum();
    let mut left = t;
    let mut out = vec![];
    for (i, (p, d)) in periods.iter().zip(&counts).enumerate() {
        let share = if i + 1 == periods.len() {
            left
        } else {
            t.checked_mul(i128::from(*d)).ok_or("Budget arithmetic range exceeded")? / i128::from(all)
        };
        left -= share;
        out.push((p.0.clone(), *d, text(share)));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_and_text_round_trip_signed_decimals() {
        for t in ["0", "1", "-1", "12.5", "-0.000000001", "999999999999999999"] {
            assert_eq!(text(scaled(t).unwrap()), t);
        }
        assert_eq!(text(scaled("1.500").unwrap()), "1.5");
    }

    #[test]
    fn signed_amounts_refuse_zero_and_malformed_text() {
        assert!(split_signed("5").is_ok() && split_signed("-5").is_ok());
        for bad in ["0", "-0", "--5", "+5", "1e3", "", "-"] {
            assert!(split_signed(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn interpolation_adds_up_with_the_remainder_in_the_last_period() {
        let p = |id: &str, a: &str, b: &str| (id.to_string(), a.to_string(), b.to_string());
        let periods = [p("A", "2025-01-01", "2025-01-03"), p("B", "2025-01-04", "2025-01-09"), p("C", "2025-01-10", "2025-01-10")];
        let parts = interpolate("1", &periods).unwrap();
        let total: i128 = parts.iter().map(|x| scaled(&x.2).unwrap()).sum();
        assert_eq!(total, 1_000_000_000);
        assert_eq!(parts[0].2, "0.3");
        assert_eq!(parts[1].2, "0.6");
        assert_eq!(parts[2].2, "0.1");
        assert!(interpolate("1", &[]).is_err());
    }
}
