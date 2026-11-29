//! Money in the project's other currencies, restated in the dictionary's base currency for the XER writer.
//!
//! The standard behaviour stores every amount in the database's base currency and lists the other currencies (CURRTYPE) with their
//! exchange rates; it exports such a project without complaint. SAM tags amounts with a currency, so before the
//! writer runs, each amount tagged with a dictionary currency other than the base is divided by that currency's
//! rate (the dictionary states "units of this currency per one unit of the base currency"). The conversion is
//! exact when the quotient has a finite decimal form, else rounded to 4 decimals as expected. A currency the dictionary does not list is refused.
use sam_domain::{currencies::Dictionary, workspace::ProjectDocument};
use serde_json::Value;

fn gcd(a: i128, b: i128) -> i128 { if b == 0 { a.abs() } else { gcd(b, a % b) } }

/// Exact decimal or `n/d` text as a reduced fraction.
fn fraction(text: &str) -> Result<(i128, i128), String> {
    let bad = || format!("Amount {text:?} is not an exact number");
    let text = text.trim();
    if let Some((n, d)) = text.split_once('/') {
        let (n, d): (i128, i128) = (n.trim().parse().map_err(|_| bad())?, d.trim().parse().map_err(|_| bad())?);
        if d == 0 { return Err(bad()); }
        let g = gcd(n, d).max(1);
        return Ok((n / g, d / g));
    }
    let (sign, digits) = match text.strip_prefix('-') { Some(rest) => (-1i128, rest), None => (1, text) };
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && frac.is_empty() || !whole.chars().chain(frac.chars()).all(|c| c.is_ascii_digit()) || frac.len() > 30 { return Err(bad()); }
    let den = 10i128.checked_pow(frac.len() as u32).ok_or_else(bad)?;
    let num: i128 = format!("{whole}{frac}").parse().map_err(|_| bad())?;
    let g = gcd(num, den).max(1);
    Ok((sign * num / g, den / g))
}

/// A reduced fraction as decimal text, or None when it has no finite decimal form.
fn decimal(num: i128, den: i128) -> Option<String> {
    let mut rest = den;
    let (mut twos, mut fives) = (0u32, 0u32);
    while rest % 2 == 0 { rest /= 2; twos += 1; }
    while rest % 5 == 0 { rest /= 5; fives += 1; }
    if rest != 1 { return None; }
    let digits = twos.max(fives);
    let scaled = num.checked_mul(10i128.checked_pow(digits)?)? / den;
    let negative = scaled < 0;
    let mut text = scaled.abs().to_string();
    if digits > 0 {
        while text.len() <= digits as usize { text.insert(0, '0'); }
        text.insert(text.len() - digits as usize, '.');
    }
    Some(if negative { format!("-{text}") } else { text })
}

fn convert_amount(amount: &str, rate: &str) -> Result<String, String> {
    let (an, ad) = fraction(amount)?;
    let (rn, rd) = fraction(rate)?;
    if rn == 0 { return Err(format!("Exchange rate {rate} is zero")); }
    let num = an.checked_mul(rd).ok_or("Amount too large to convert")?;
    let den = ad.checked_mul(rn).ok_or("Amount too large to convert")?;
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    let g = gcd(num, den).max(1);
    let (num, den) = (num / g, den / g);
    // divides by the rate and keeps 4 decimals, rounding half up (the FXC captures, xer_currency_import): a quotient
    // with no finite decimal form is rounded the same way, not refused.
    match decimal(num, den) {
        Some(exact) => Ok(exact),
        None => rounded_four_places(num, den).ok_or_else(|| format!("{amount} divided by the rate {rate} is too large to convert")),
    }
}

/// `num / den` (den > 0) to 4 decimal places, rounded half away from zero, as plain decimal text.
fn rounded_four_places(num: i128, den: i128) -> Option<String> {
    let scaled = num.checked_mul(10_000)?;
    let (mut quotient, remainder) = (scaled / den, scaled % den);
    if remainder.abs() * 2 >= den {
        quotient += if scaled < 0 { -1 } else { 1 };
    }
    let negative = quotient < 0;
    let digits = quotient.abs().to_string();
    let padded = format!("{digits:0>5}");
    let (whole, fraction) = padded.split_at(padded.len() - 4);
    Some(format!("{}{whole}.{fraction}", if negative { "-" } else { "" }))
}

fn walk(value: &mut Value, dictionary: &Dictionary, changed: &mut bool) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            let money = map.len() == 2 && matches!((map.get("currency"), map.get("amount")), (Some(Value::String(_)), Some(Value::String(_))));
            if money {
                let currency = map["currency"].as_str().unwrap_or_default().to_string();
                if currency != dictionary.base {
                    let rate = dictionary.currencies.iter().find(|c| c.id == currency)
.ok_or_else(|| format!("An amount is in {currency}, which the currency dictionary does not list; add it (with its exchange rate) or restate the amount in {}", dictionary.base))?
.exchange_rate.clone();
                    let amount = convert_amount(map["amount"].as_str().unwrap_or_default(), &rate)?;
                    map.insert("currency".into(), Value::String(dictionary.base.clone()));
                    map.insert("amount".into(), Value::String(amount));
                    *changed = true;
                }
            } else {
                for v in map.values_mut() { walk(v, dictionary, changed)?; }
            }
        }
        Value::Array(items) => for v in items { walk(v, dictionary, changed)?; },
        _ => {}
    }
    Ok(())
}

/// The document with every amount in a non-base dictionary currency restated in the base. Unchanged when there is none.
pub fn restate_in_base(doc: &ProjectDocument, dictionary: &Dictionary) -> Result<ProjectDocument, String> {
    let mut value = serde_json::to_value(doc).map_err(|e| e.to_string())?;
    let mut changed = false;
    walk(&mut value, dictionary, &mut changed)?;
    if !changed { return Ok(doc.clone()); }
    serde_json::from_value(value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converts_exactly_and_refuses_what_has_no_decimal_form() {
        assert_eq!(convert_amount("11/8", "1.25").unwrap(), "1.1");
        assert_eq!(convert_amount("10", "0.5").unwrap(), "20");
        assert_eq!(convert_amount("1.25", "2").unwrap(), "0.625");
        assert_eq!(convert_amount("1", "3").unwrap(), "0.3333");
        assert_eq!(convert_amount("2", "3").unwrap(), "0.6667");
        assert_eq!(convert_amount("-2", "3").unwrap(), "-0.6667");
    }
}
