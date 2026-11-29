//! Material resources (RESOURCES-003): dated unit prices and progress of a Material quantity.
//!
//! SAM's own bounded specification, informed by the 22.12 release help for Material resources: a Material resource has
//! a unit of measure and a price per unit; its assignment holds Budgeted (planned), Actual and Remaining units;
//! At Completion = Actual + Remaining; Units % Complete = Actual / At Completion. A Material assignment spreads
//! no hours and drives no dates. SAM prices a Material assignment with ONE price, the one in effect at the
//! start of the activity (the actual start once it has started, else the calculated early start). spreads
//! units over the activity with a resource curve and prices each period; SAM does not claim that.
use crate::costs::{self, Money};
use serde::{Deserialize, Serialize};

/// The most dated prices one Material resource may hold (the same bound as dated resource capacities).
pub const MAX_MATERIAL_PRICES: usize = 4096;
const TIME_FORMAT: &str = "%Y-%m-%d %H:%M";

/// One dated price per base unit; the table is strictly ascending in time and holds one currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialPrice {
    /// `YYYY-MM-DD HH:MM`.
    pub effective: String,
    pub price: Money,
}

fn parse_time(text: &str) -> Option<chrono::NaiveDateTime> {
    chrono::NaiveDateTime::parse_from_str(text, TIME_FORMAT)
.ok()
.filter(|at| at.format(TIME_FORMAT).to_string() == text)
}

/// At least one price, at most [`MAX_MATERIAL_PRICES`], strictly ascending valid times, one currency.
pub fn validate_prices(prices: &[MaterialPrice]) -> Result<(), String> {
    if prices.is_empty() {
        return Err("A dated Material price table needs at least one price".into());
    }
    if prices.len() > MAX_MATERIAL_PRICES {
        return Err(format!("Material price table exceeds {MAX_MATERIAL_PRICES} entries; no partial table accepted"));
    }
    let mut previous: Option<chrono::NaiveDateTime> = None;
    for row in prices {
        let at = parse_time(&row.effective).ok_or("Material price effective time must be YYYY-MM-DD HH:MM")?;
        if previous.is_some_and(|before| before >= at) {
            return Err("Material prices must have distinct, ascending effective times".into());
        }
        previous = Some(at);
        row.price.validate()?;
        if row.price.currency != prices[0].price.currency {
            return Err("Material prices must all use one currency".into());
        }
    }
    Ok(())
}

/// The price in effect at `date` (`YYYY-MM-DD HH:MM`, or a longer text that starts with it) and a plain-words
/// basis. The last dated price at or before the date wins; before the first dated price (or with no usable
/// date) the flat price stands, and with no flat price either the price is unknown.
pub fn price_at<'a>(
    flat: Option<&'a Money>,
    dated: &'a [MaterialPrice],
    date: Option<&str>,
) -> (Option<&'a Money>, String) {
    if dated.is_empty() {
        return (flat, "flat price".into());
    }
    let Some(at) = date.and_then(|d| d.get(..16)).and_then(parse_time) else {
        return (flat, "flat price (no start date; run Schedule for the dated price)".into());
    };
    match dated.iter().rev().find(|p| parse_time(&p.effective).is_some_and(|e| e <= at)) {
        Some(p) => (Some(&p.price), format!("dated price effective {}", p.effective)),
        None => (flat, "flat price (before the first dated price)".into()),
    }
}

/// How a progress entry is stated, always in the assignment's own unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProgressEntry {
    /// Actual units; At Completion is kept, so Remaining = At Completion - Actual (zero when Actual passes it).
    Actual { actual: String },
    /// Actual and Remaining units, each stated.
    ActualRemaining { actual: String, remaining: String },
    /// Units % Complete, 0 to 100: Actual = At Completion x percent / 100, At Completion is kept.
    Percent { percent: String },
}

fn is_negative(signed: &str) -> bool {
    signed.starts_with('-')
}

/// The (actual, remaining) a progress entry produces, exactly, or a plain-words refusal.
/// `status` is the activity's status: a Not Started activity takes no Actual units (start it first), and a
/// Completed activity ends with zero Remaining (an Actual-only entry sets it to zero, as the standard behaviour does on completion).
pub fn progress(
    status: &str,
    old_actual: &str,
    old_remaining: &str,
    entry: &ProgressEntry,
) -> Result<(String, String), String> {
    let at_completion = costs::sum(old_actual, old_remaining)?;
    let (actual, mut remaining) = match entry {
        ProgressEntry::Actual { actual } => {
            costs::decimal(actual)?;
            let left = costs::difference(&at_completion, actual)?;
            (actual.clone(), if is_negative(&left) { "0".into() } else { left })
        }
        ProgressEntry::ActualRemaining { actual, remaining } => {
            costs::decimal(actual)?;
            costs::decimal(remaining)?;
            (actual.clone(), remaining.clone())
        }
        ProgressEntry::Percent { percent } => {
            costs::decimal(percent)?;
            if is_negative(&costs::difference("100", percent)?) {
                return Err("Units % Complete is between 0 and 100".into());
            }
            let actual = costs::product(&costs::product(&at_completion, percent)?, "0.01")?;
            costs::decimal(&actual)
.map_err(|_| "The percent gives a quantity beyond nine decimal places; enter Actual units instead")?;
            let left = costs::difference(&at_completion, &actual)?;
            (actual, left)
        }
    };
    let started = !crate::assignments::zero_hours(&actual);
    if status == "not_started" && started {
        return Err("Start the activity before entering Actual Material units".into());
    }
    if status == "completed" {
        if matches!(entry, ProgressEntry::Actual { .. }) {
            remaining = "0".into();
        } else if !crate::assignments::zero_hours(&remaining) {
            return Err("A Completed activity has no Remaining Material units".into());
        }
    }
    Ok((actual, remaining))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usd(amount: &str) -> Money {
        Money { currency: "USD".into(), amount: amount.into() }
    }
    fn price(effective: &str, amount: &str) -> MaterialPrice {
        MaterialPrice { effective: effective.into(), price: usd(amount) }
    }

    #[test]
    fn price_in_effect_follows_the_start_date() {
        let table = [price("2025-01-01 00:00", "2"), price("2025-02-01 00:00", "3")];
        validate_prices(&table).unwrap();
        let flat = usd("1");
        let at = |d: &str| price_at(Some(&flat), &table, Some(d)).0.unwrap().amount.clone();
        assert_eq!(at("2024-12-31 08:00"), "1");
        assert_eq!(at("2025-01-06 08:00"), "2");
        assert_eq!(at("2025-02-01 00:00"), "3");
        assert!(price_at(None, &table, Some("2024-12-31 08:00")).0.is_none());
        assert!(price_at(Some(&flat), &table, None).1.contains("no start date"));
    }
    #[test]
    fn price_tables_refuse_disorder_and_mixed_currency() {
        assert!(validate_prices(&[]).is_err());
        assert!(validate_prices(&[price("2025-02-01 00:00", "3"), price("2025-01-01 00:00", "2")]).is_err());
        let mut mixed = [price("2025-01-01 00:00", "2"), price("2025-02-01 00:00", "3")];
        mixed[1].price.currency = "CAD".into();
        assert!(validate_prices(&mixed).is_err());
    }
    #[test]
    fn progress_keeps_at_completion_and_gates_by_status() {
        let actual = ProgressEntry::Actual { actual: "4".into() };
        assert_eq!(progress("in_progress", "0", "10", &actual).unwrap(), ("4".into(), "6".into()));
        let percent = ProgressEntry::Percent { percent: "25".into() };
        assert_eq!(progress("in_progress", "0", "10", &percent).unwrap(), ("2.5".into(), "7.5".into()));
        assert!(progress("not_started", "0", "10", &actual).is_err());
        assert_eq!(
            progress("completed", "4", "6", &ProgressEntry::Actual { actual: "9".into() }).unwrap(),
            ("9".into(), "0".into())
);
        let both = ProgressEntry::ActualRemaining { actual: "9".into(), remaining: "1".into() };
        assert!(progress("completed", "4", "6", &both).is_err());
        assert!(progress("in_progress", "0", "10", &ProgressEntry::Percent { percent: "101".into() }).is_err());
    }
}
