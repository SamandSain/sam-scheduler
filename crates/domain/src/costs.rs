//! Explicit local money identities and checked exact decimal arithmetic. No FX or rounding.
use serde::{Deserialize, Serialize};
pub const RESULT_FIELD: &str = "sam_resource_costs_v1";
pub const SCOPE: &str = "Flat local estimates across all dates; no dated rates, FX or source cost verification. Missing amounts are unknown. Actual cost is entered separately, never derived from hours. Results are exact, without rounding.";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Money {
    pub currency: String,
    pub amount: String,
}
impl Money {
    /// Shape check. A currency is named by a dictionary ID: 1 to 6 characters, no spaces or control characters
    /// (the old three-capital-letter rule is one case of it, so stored money stays valid). Whether the ID is in
    /// the dictionary is `validate_in`.
    pub fn validate(&self) -> Result<(), String> {
        let n = self.currency.chars().count();
        if n == 0
            || n > crate::currencies::MAX_ID_CHARS
            || self.currency.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err("Currency must be a currency ID: 1 to 6 characters with no spaces".into());
        }
        decimal(&self.amount)?;
        Ok(())
    }
    /// Shape check, and the currency must be in the currency dictionary (Administration > Currencies).
    pub fn validate_in(&self, dictionary: &crate::currencies::Dictionary) -> Result<(), String> {
        self.validate()?;
        if !dictionary.knows(&self.currency) {
            return Err(format!(
                "Currency {} is not in the currency dictionary; add it under Administration > Currencies first",
                self.currency
));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssignmentCosts {
    pub resource_id: String,
    pub planned: Option<Money>,
    pub remaining: Option<Money>,
    pub actual: Option<Money>,
    pub at_completion: Option<Money>,
    pub note: String,
}
fn parse(text: &str, bounded: bool) -> Result<(u128, u32), String> {
    let mut p = text.split('.');
    let whole = p.next().unwrap_or("");
    let fraction = p.next();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if text.len() > 128
        || !digits(whole)
        || fraction.is_some_and(|f| !digits(f))
        || p.next().is_some()
    {
        return Err("Money and cost quantities require unsigned decimal text without signs, spaces or exponents".into());
    }
    let f = fraction.unwrap_or("").trim_end_matches('0');
    let coefficient = format!("{}{f}", whole.trim_start_matches('0'));
    let n = coefficient.trim_start_matches('0');
    // precision: The standard behaviour writes a quantity or rate from
    // its double arithmetic with up to 15 significant digits, so 189.295774647887 (12 places) and 0.172839506172839
    // (15 places) are the standard files. More than 9 fractional places are read exactly, up to 18, when the value carries
    // at least 10 significant digits (a rendering); a short value such as 0.0000000001 stays refused as before.
    if (bounded && (n.len() > 18 || f.len() > 18 || (f.len() > 9 && n.len() < 10))) || f.len() > 38 {
        return Err("Exact cost inputs support at most 18 coefficient digits and 9 fractional places after trailing zeros (up to 18 places when the value has at least 10 significant digits)".into());
    }
    Ok((
        if n.is_empty() {
            0
        } else {
            n.parse()
.map_err(|_| "Exact cost arithmetic range exceeded")?
        },
        f.len() as u32,
))
}
pub fn decimal(text: &str) -> Result<(u128, u32), String> {
    parse(text, true)
}
fn format(n: u128, scale: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    if scale == 0 {
        return n.to_string();
    }
    let digits = format!("{n:0width$}", width = scale as usize + 1);
    let cut = digits.len() - scale as usize;
    let value = format!("{}.{}", &digits[..cut], &digits[cut..]);
    value.trim_end_matches('0').trim_end_matches('.').into()
}
pub fn product(left: &str, right: &str) -> Result<String, String> {
    let (a, sa) = decimal(left)?;
    let (b, sb) = decimal(right)?;
    Ok(format(
        a.checked_mul(b)
.ok_or("Exact cost product exceeds arithmetic range")?,
        sa + sb,
))
}
pub fn sum(left: &str, right: &str) -> Result<String, String> {
    let (a, b, scale) = aligned(left, right)?;
    let n = a.checked_add(b)
.ok_or("Exact at-completion cost exceeds arithmetic range; inputs remain unchanged")?;
    Ok(format(n, scale))
}

/// Exact signed decimal for current minus baseline, without rounding or signed overflow.
pub fn difference(current: &str, baseline: &str) -> Result<String, String> {
    let (current, baseline, scale) = aligned(current, baseline)?;
    let magnitude = format(current.abs_diff(baseline), scale);
    Ok(if current < baseline { format!("-{magnitude}") } else { magnitude })
}

/// True when `current` minus `baseline` is exactly zero: `difference(..) == "0"` without building the text;
/// the same error for the same inputs.
pub fn equal(current: &str, baseline: &str) -> Result<bool, String> {
    let (a, b, _) = aligned(current, baseline)?;
    Ok(a == b)
}

/// A file's signed quantity or cost text: (negative, magnitude). The standard behaviour writes negative actual units and costs
///; every other
/// rule of the unsigned form applies to the magnitude.
fn signed(text: &str) -> (bool, &str) {
    match text.strip_prefix('-') {
        Some(magnitude) => (true, magnitude),
        None => (false, text),
    }
}

fn with_sign(negative: bool, magnitude: String) -> String {
    if negative && magnitude != "0" { format!("-{magnitude}") } else { magnitude }
}

/// `product` over signed text (a negative actual quantity times a price), exact.
pub fn signed_product(left: &str, right: &str) -> Result<String, String> {
    let ((na, a), (nb, b)) = (signed(left), signed(right));
    Ok(with_sign(na != nb, product(a, b)?))
}

/// `sum` over signed text, exact.
pub fn signed_sum(left: &str, right: &str) -> Result<String, String> {
    let ((na, a), (nb, b)) = (signed(left), signed(right));
    Ok(match (na, nb) {
        (false, false) => sum(a, b)?,
        (true, true) => with_sign(true, sum(a, b)?),
        (false, true) => difference(a, b)?,
        (true, false) => difference(b, a)?,
    })
}

/// `equal` over signed text: the same signed amount (0 and -0 alike).
pub fn signed_equal(left: &str, right: &str) -> Result<bool, String> {
    let ((na, a), (nb, b)) = (signed(left), signed(right));
    if !equal(a, b)? {
        return Ok(false);
    }
    Ok(na == nb || equal(a, "0")?)
}

fn aligned(left: &str, right: &str) -> Result<(u128, u128, u32), String> {
    let (a, sa) = parse(left, false)?;
    let (b, sb) = parse(right, false)?;
    let scale = sa.max(sb);
    let align = |n: u128, s: u32| 10u128.checked_pow(scale - s).and_then(|p| n.checked_mul(p));
    align(a, sa).zip(align(b, sb)).map(|(a, b)| (a, b, scale))
.ok_or_else(|| "Exact at-completion cost exceeds arithmetic range; inputs remain unchanged".into())
}

#[cfg(test)]
mod signed_tests {
    use super::*;

    #[test]
    fn signed_amounts_from_compat_files() {
        // The 25.12 release wrote act_reg_qty -16 at 170 a unit as act_reg_cost -2720.0000.
        assert_eq!(signed_product("-16", "170").unwrap(), "-2720");
        assert_eq!(signed_product("0", "170").unwrap(), "0");
        assert_eq!(signed_product("-0", "170").unwrap(), "0");
        assert_eq!(signed_sum("-16", "16").unwrap(), "0");
        assert_eq!(signed_sum("-20", "34").unwrap(), "14");
        assert_eq!(signed_sum("4", "-12.5").unwrap(), "-8.5");
        assert_eq!(signed_sum("-1", "-2").unwrap(), "-3");
        assert!(signed_equal("-1920.0000", "-1920").unwrap());
        assert!(!signed_equal("-1920", "1920").unwrap());
        assert!(signed_equal("-0.000", "0").unwrap());
        assert!(signed_product("1e3", "2").is_err());
    }
}
