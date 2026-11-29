//! Value rules and helpers shared by every user-defined field family (UDF-1, STRUCTURE-009). The
//! project, WBS and resource fields (`subject_udf`) and the activity fields (`activity_udf`) both
//! parse Cost and date values here, so one spelling is the only spelling in every family.
//! SAM's own specification: parity of ranges, rounding and date handling is not claimed.
use chrono::Datelike;

pub const DATE_ERROR: &str = "requires a date and time written YYYY-MM-DD HH:MM (years 0001-9999)";
pub const COST_ERROR: &str = "Cost requires a canonical decimal amount with exactly two places in local range (-92233720368547758.08..92233720368547758.07); no currency symbol, grouping or rounding";

/// Cost: the exact fixed-two-decimal spelling of the local Number rule.
pub fn check_cost(value: &str) -> Result<(), String> {
    crate::activity_udf::Number::try_from(value.to_owned()).map(|_| ()).map_err(|_| COST_ERROR.to_owned())
}

/// Start and finish dates: `YYYY-MM-DD HH:MM`, years 1..9999, the canonical spelling only.
pub fn check_date(label: &str, value: &str) -> Result<(), String> {
    let error = || format!("{label} {DATE_ERROR}");
    let parsed = chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").map_err(|_| error())?;
    if !(1..=9999).contains(&parsed.year()) || parsed.format("%Y-%m-%d %H:%M").to_string() != value {
        return Err(error());
    }
    Ok(())
}

/// Cost fields hold money, so a reader without the "see costs" access item never receives their
/// values (apps/server visibility; `privileges::redact_value`).
pub const COST_VALUE_KINDS: [&str; 1] = ["sam_activity_udf_cost_v1"];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cost_and_date_have_one_spelling() {
        assert!(check_cost("12.50").is_ok() && check_cost("-0.01").is_ok());
        for bad in ["12.5", "$1.00", "1,000.00", "01.00", "-0.00", "", "92233720368547758.08"] {
            assert!(check_cost(bad).is_err(), "{bad}");
        }
        assert!(check_date("Start date", "2028-02-29 17:00").is_ok());
        for bad in ["2027-02-29 08:00", "2027-3-1 08:00", "2027-03-01", "2027-03-01 24:00", "2027-03-01T08:00", "10000-01-01 00:00"] {
            assert!(check_date("Start date", bad).is_err(), "{bad}");
        }
    }
}
