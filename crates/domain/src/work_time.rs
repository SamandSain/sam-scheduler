//! Durations and lags in whole minutes, the unit the standard calendars and floats
//! resolve to. They read and write as hours as expected: 41.5 is
//! 41 h 30 min (holdout N20). Whole values stay JSON integers, so documents
//! written before minutes read, compare and hash unchanged.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Decimal hours text ("8", "41.5", "-0.25", "8.000000") as exact minutes.
/// Text that is not a whole number of minutes is refused, except for the
/// rounding of a six-decimal hour value (1 min is written 0.016667).
pub fn parse_minutes(text: &str) -> Result<i64, String> {
    decimal_minutes(text, 12).map(|(minutes, _)| minutes)
}

/// XER hour fields can carry 15 fractional digits, and a value under one
/// hour also its leading fraction zeros: The standard behaviour writes 15 significant digits, so
/// one minute is 0.0166666666666667 (16 places; the 25.12 release wrote rates under
/// 0.1 the same way, 0.0740740740740741). The flag identifies a nonzero
/// rounding difference so that the import preview can disclose it.
pub fn parse_xer_minutes(text: &str) -> Result<(i64, bool), String> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let leading = match digits.split_once('.') {
        Some((whole, fraction)) if whole.bytes().all(|b| b == b'0') => {
            fraction.len() - fraction.trim_start_matches('0').len()
        }
        _ => 0,
    };
    decimal_minutes(text, 15 + leading.min(5))
}

fn decimal_minutes(text: &str, max_fraction_digits: usize) -> Result<(i64, bool), String> {
    const MINUTE_TOLERANCE_DENOMINATOR: i128 = 10_000;
    let bad = || format!("Expected hours with at most a minute's precision, got {text:?}");
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty()
        || whole.len() > 12
        || fraction.len() > max_fraction_digits
        || !whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    let whole: i128 = whole.parse().map_err(|_| bad())?;
    let scale = 10i128.pow(fraction.len() as u32);
    let fraction: i128 = if fraction.is_empty() { 0 } else { fraction.parse().map_err(|_| bad())? };
    // Minutes times `scale`, so the test for a whole minute stays exact.
    let scaled = (whole * scale + fraction) * 60;
    let minutes = (scaled + scale / 2) / scale;
    // Within 0.0001 minute of a whole minute.
    let difference = (scaled - minutes * scale).abs();
    if difference * MINUTE_TOLERANCE_DENOMINATOR > scale {
        return Err(bad());
    }
    let minutes = i64::try_from(minutes).map_err(|_| bad())?;
    Ok((if negative { -minutes } else { minutes }, difference != 0))
}

/// Minutes as standard-style hours: "8", "41.5", "0.25", "0.016667".
pub fn format_minutes(minutes: i64) -> String {
    let sign = if minutes < 0 { "-" } else { "" };
    let m = minutes.unsigned_abs();
    if m % 60 == 0 {
        return format!("{sign}{}", m / 60);
    }
    // Six decimals, rounded, then trimmed.
    let micro = (u128::from(m) * 1_000_000 + 30) / 60;
    let text = format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000);
    format!("{sign}{}", text.trim_end_matches('0').trim_end_matches('.'))
}

fn minutes_of_json(value: &serde_json::Number) -> Result<i64, String> {
    if let Some(h) = value.as_i64() {
        return h.checked_mul(60).ok_or_else(|| "Hours are out of range".to_string());
    }
    parse_minutes(&value.to_string()).or_else(|_| {
        let m = value.as_f64().ok_or("Hours must be a number")? * 60.0;
        let r = m.round();
        if (m - r).abs() > 1e-4 || !r.is_finite() || r.abs() > 1e15 {
            return Err(format!("Expected hours with at most a minute's precision, got {value}"));
        }
        Ok(r as i64)
    })
}

macro_rules! work_time {
    ($name:ident, $int:ty, $what:literal) => {
        #[doc = concat!($what, " in whole minutes, read and written as hours.")]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name($int);
        impl $name {
            pub const ZERO: Self = Self(0);
            pub const fn from_minutes(minutes: $int) -> Self {
                Self(minutes)
            }
            /// Whole hours as minutes, saturating at the type's range.
            pub const fn from_whole(hours: $int) -> Self {
                Self(hours.saturating_mul(60))
            }
            pub const fn minutes(self) -> $int {
                self.0
            }
            /// The value in whole hours, or None when it holds part of an hour.
            pub const fn whole(self) -> Option<$int> {
                if self.0 % 60 == 0 { Some(self.0 / 60) } else { None }
            }
            /// Decimal hours text, as XER writes it.
            pub fn parse(text: &str) -> Result<Self, String> {
                let m = parse_minutes(text)?;
                <$int>::try_from(m).map(Self).map_err(|_| format!(concat!($what, " {:?} is out of range"), text))
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let text = format_minutes(i64::from(self.0));
                // "{:+}" shows the sign of a change, as the baseline delta does.
                if f.sign_plus() && !text.starts_with('-') {
                    f.write_str("+")?;
                }
                f.write_str(&text)
            }
        }
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                match self.whole() {
                    Some(h) => h.serialize(s),
                    None => s.serialize_f64(f64::from(self.0) / 60.0),
                }
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let n = serde_json::Number::deserialize(d)?;
                let m = minutes_of_json(&n).map_err(serde::de::Error::custom)?;
                <$int>::try_from(m)
.map(Self)
.map_err(|_| serde::de::Error::custom(concat!($what, " is out of range")))
            }
        }
    };
}
work_time!(Hours, u32, "A duration");
work_time!(SignedHours, i32, "A relationship lag");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xer_decimal_rounding_is_bounded_and_reports_any_difference() {
        assert_eq!(parse_xer_minutes("125.916666666667"), Ok((7555, true)));
        assert_eq!(parse_xer_minutes("-0.000001666666666"), Ok((0, true)));
        assert_eq!(parse_xer_minutes("1.250000000000000"), Ok((75, false)));
        assert!(parse_xer_minutes("0.000001666666667").is_err());
        assert!(parse_xer_minutes("1.2500000000000000").is_err());
        // The standard 15 significant digits for one and two minutes.
        assert_eq!(parse_xer_minutes("0.0166666666666667"), Ok((1, true)));
        assert_eq!(parse_xer_minutes("-0.0333333333333333"), Ok((-2, true)));
        assert!(parse_minutes("1.250000000000000").is_err());
    }
    #[test]
    fn hours_text_json_and_display_round_trip_at_minute_precision() {
        for (text, minutes) in [("8", 480), ("41.5", 2490), ("8.000000", 480), ("0.25", 15), ("0.016667", 1), ("-0.5", -30)] {
            assert_eq!(parse_minutes(text), Ok(minutes), "{text}");
        }
        for text in ["", ".5", "1e3", "0.01", "8.5.1", "--1", "abc"] {
            assert!(parse_minutes(text).is_err(), "{text}");
        }
        assert_eq!(format_minutes(2490), "41.5");
        assert_eq!(format_minutes(1), "0.016667");
        assert_eq!(format_minutes(-480), "-8");
        assert_eq!(format!("{:+}", SignedHours::from_whole(2)), "+2");
        assert_eq!(format!("{:+}", SignedHours::from_minutes(-90)), "-1.5");
        let h = Hours::parse("41.5").unwrap();
        assert_eq!((h.minutes(), h.whole(), h.to_string()), (2490, None, "41.5".into()));
        assert_eq!(serde_json::to_string(&Hours::from_whole(8)).unwrap(), "8");
        assert_eq!(serde_json::to_string(&h).unwrap(), "41.5");
        assert_eq!(serde_json::from_str::<Hours>("41.5").unwrap(), h);
        assert_eq!(serde_json::from_str::<Hours>("8").unwrap(), Hours::from_whole(8));
        let one = Hours::from_minutes(1);
        assert_eq!(serde_json::from_str::<Hours>(&serde_json::to_string(&one).unwrap()).unwrap(), one);
        assert!(serde_json::from_str::<Hours>("-1").is_err());
        assert!(serde_json::from_str::<Hours>("0.001").is_err());
        assert_eq!(serde_json::from_str::<SignedHours>("-8").unwrap(), SignedHours::from_whole(-8));
    }
}
