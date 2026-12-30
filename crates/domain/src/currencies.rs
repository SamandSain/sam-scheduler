//! The currency dictionary the standard behaviour keeps under Admin > Currencies: one base currency, other currencies with an
//! exchange rate against it, and each currency's display format (Appearance tab). One revisioned record per
//! workspace; revision 0 is the built-in dictionary (US Dollar as the base) and is never stored.
//!
//! Money rule (Decided): the dictionary is a display and conversion layer over exact stored values. Nothing here
//! rounds or rewrites stored money; `format_amount` and `convert` round only the text they return, to the target
//! currency's decimal places. Labels, the base-currency rule and the default Appearance come from the 22.12 release
//! capture; the length bounds and the format lists are listed in
//! the project documentation.
use crate::costs::decimal;
use serde::{Deserialize, Serialize};

pub const MAX_CURRENCIES: usize = 200;
/// SAM bounds (the standard column widths were not captured).
pub const MAX_ID_CHARS: usize = 6;
pub const MAX_NAME_CHARS: usize = 40;
pub const MAX_SYMBOL_CHARS: usize = 6;
pub const MAX_DECIMAL_PLACES: u8 = 6;
/// Exchange rates carry at most this many decimal places (the standard behaviour shows six).
pub const MAX_RATE_PLACES: usize = 6;
pub const MAX_UNITS: usize = 200;
pub const MAX_UNIT_ABBREVIATION_CHARS: usize = 8;
pub const MAX_UNIT_NAME_CHARS: usize = 40;

/// `$` stands for the currency symbol and `1.1` for the number. The first entry of each list is the standard default
/// (captured for CAD); the rest are the Windows regional formats the standard behaviour offers (the database documentation).
pub const POSITIVE_FORMATS: [&str; 4] = ["$1.1", "1.1$", "$ 1.1", "1.1 $"];
/// fifteen keep their places.
pub const NEGATIVE_FORMATS: [&str; 16] = [
    "($1.1)", "-$1.1", "$-1.1", "$1.1-", "(1.1$)", "-1.1$", "1.1-$", "1.1$-", "-1.1 $", "-$ 1.1", "1.1 $-", "$ 1.1-", "$ -1.1",
    "(1.1 $)", "($ 1.1)", "1.1- $",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    pub decimal_symbol: String,
    pub decimal_places: u8,
    /// Empty means no digit grouping.
    pub digit_grouping_symbol: String,
    pub positive_format: String,
    pub negative_format: String,
}

impl Default for Appearance {
    /// The captured CAD Appearance tab: ".", 2 places, ",", "$1.1" and "($1.1)".
    fn default() -> Self {
        Self {
            decimal_symbol: ".".into(),
            decimal_places: 2,
            digit_grouping_symbol: ",".into(),
            positive_format: POSITIVE_FORMATS[0].into(),
            negative_format: NEGATIVE_FORMATS[0].into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Currency {
    pub id: String,
    pub name: String,
    pub symbol: String,
    /// Units of this currency per one unit of the base currency, as exact decimal text. The base is exactly 1.
    pub exchange_rate: String,
    pub appearance: Appearance,
}

impl Currency {
    pub fn new(id: &str, name: &str, symbol: &str, rate: &str) -> Self {
        Self { id: id.into(), name: name.into(), symbol: symbol.into(), exchange_rate: rate.into(), appearance: Appearance::default() }
    }
}

/// An enterprise unit of measure (Admin Categories > Units of Measure: Unit Abbreviation, Unit Name). The list
/// order is the order the standard Shift up and Shift down set. The 22.12 release ships with none.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub abbreviation: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Dictionary {
    pub base: String,
    pub currencies: Vec<Currency>,
    #[serde(default)]
    pub units: Vec<Unit>,
}

impl Default for Dictionary {
    fn default() -> Self {
        Self { base: "USD".into(), currencies: vec![Currency::new("USD", "US Dollar", "$", "1")], units: Vec::new() }
    }
}

impl Dictionary {
    /// The 17 currencies a new database holds, base currency first (Dollar, USD; rates as in every 25.12 release behaviour:
    /// project_import/database_seed.rs holds the same table with the standard curr_id numbering). A new SAM workspace saves this
    /// as its first dictionary, so
    /// exports write the currencies the database holds as expected.
    pub fn new_compat_database() -> Self {
        let rows: [(&str, &str, &str, &str); 17] = [
            ("USD", "Dollar", "$", "1"),
            ("ARS", "Argentine Peso", "$", "3.077"),
            ("AUST", "Australian Dollar", "A$", "1.208"),
            ("BRL", "Brazilian Real", "R$", "2.014"),
            ("U.K.", "British Pound", "\u{a3}", "0.501762"),
            ("CAD", "Canadian Dollar", "CA$", "1.10573"),
            ("CNY", "Chinese Yuan", "Y", "7.694"),
            ("EUR", "EURO", "\u{20ac}", "0.739088"),
            ("HKD", "Hong Kong Dollar", "HK$", "7.81967"),
            ("INR", "Indian Rupee", "Rs", "40.67"),
            ("JPY", "Japanese Yen", "\u{a5}", "120.167"),
            ("KRW", "Korean Won", "K", "924.743"),
            ("MXN", "Mexican Peso", "N$", "10.7938"),
            ("RUB", "Russian Rouble", "R", "25.8085"),
            ("SEK", "Swedish Krona", "Sk", "6.80579"),
            ("CHF", "Swiss Franc", "kr", "1.21864"),
            ("ILS", "Israel Shekel", "NIS", "3.96384"),
        ];
        Self {
            base: "USD".into(),
            currencies: rows.iter().map(|(id, name, symbol, rate)| Currency::new(id, name, symbol, rate)).collect(),
            units: Vec::new(),
        }
    }
}

/// The sign of a currency by its three-letter code, for a file whose currency SAM's dictionary may not hold; none where the code is the
/// usual sign.
pub fn symbol_of(code: &str) -> Option<&'static str> {
    Some(match code {
        "USD" | "CAD" | "AUD" | "NZD" | "SGD" | "HKD" | "MXN" | "ARS" | "CLP" | "COP" => "$",
        "EUR" => "\u{20ac}",
        "GBP" => "\u{a3}",
        "JPY" | "CNY" => "\u{a5}",
        "KRW" => "\u{20a9}",
        "INR" => "\u{20b9}",
        "RUB" => "\u{20bd}",
        "TRY" => "\u{20ba}",
        "ILS" => "\u{20aa}",
        "NGN" => "\u{20a6}",
        "BRL" => "R$",
        "ZAR" => "R",
        "PLN" => "z\u{142}",
        "CZK" => "K\u{10d}",
        "SEK" | "NOK" | "DKK" => "kr",
        _ => return None,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    pub revision: i64,
    pub dictionary: Dictionary,
}

impl Default for Saved {
    fn default() -> Self {
        Self { revision: 0, dictionary: Dictionary::default() }
    }
}

/// The complete new dictionary, saved only if the saved revision is still `expected_revision`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    pub dictionary: Dictionary,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Plan {
    pub after: Saved,
    pub lines: Vec<String>,
}

fn is_one(rate: &str) -> bool {
    matches!(decimal(rate), Ok((1, 0)))
}

fn single_char(text: &str) -> bool {
    text.chars().count() == 1
}

impl Appearance {
    pub fn validate(&self) -> Result<(), String> {
        if !single_char(&self.decimal_symbol)
            || self.decimal_symbol.chars().any(|c| c.is_ascii_digit() || c.is_whitespace() || c.is_control())
        {
            return Err("The decimal symbol is one character that is not a digit or a space.".into());
        }
        let grouping = &self.digit_grouping_symbol;
        if !grouping.is_empty()
            && (!single_char(grouping) || grouping.chars().any(|c| c.is_ascii_digit() || c.is_control()) || *grouping == self.decimal_symbol)
        {
            return Err("The digit grouping symbol is empty or one character that is not a digit and differs from the decimal symbol.".into());
        }
        if self.decimal_places > MAX_DECIMAL_PLACES {
            return Err(format!("Number of decimal places is 0 to {MAX_DECIMAL_PLACES}."));
        }
        if !POSITIVE_FORMATS.contains(&self.positive_format.as_str()) {
            return Err(format!("The positive currency format is one of {}.", POSITIVE_FORMATS.join("  ")));
        }
        if !NEGATIVE_FORMATS.contains(&self.negative_format.as_str()) {
            return Err(format!("The negative currency format is one of {}.", NEGATIVE_FORMATS.join("  ")));
        }
        Ok(())
    }
}

fn plain(text: &str, max: usize, what: &str) -> Result<(), String> {
    let n = text.chars().count();
    if n == 0 || n > max || text != text.trim() || text.chars().any(|c| c.is_control()) {
        return Err(format!("{what} is 1 to {max} characters, with no leading or trailing space and no control characters."));
    }
    Ok(())
}

impl Dictionary {
    pub fn validate(&self) -> Result<(), String> {
        if self.currencies.is_empty() || self.currencies.len() > MAX_CURRENCIES {
            return Err(format!("A dictionary holds 1 to {MAX_CURRENCIES} currencies."));
        }
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.currencies {
            plain(&c.id, MAX_ID_CHARS, "A Currency ID")?;
            if c.id.chars().any(|ch| ch.is_whitespace()) {
                return Err(format!("The Currency ID {:?} holds a space.", c.id));
            }
            plain(&c.name, MAX_NAME_CHARS, "A Currency Name")?;
            plain(&c.symbol, MAX_SYMBOL_CHARS, "A Currency Symbol")?;
            if !seen.insert(c.id.to_lowercase()) {
                return Err(format!("The Currency ID {} is used twice (letter case does not distinguish IDs).", c.id));
            }
            let (coefficient, scale) = decimal(&c.exchange_rate)
.map_err(|_| format!("The exchange rate of {} must be unsigned decimal text.", c.id))?;
            if scale as usize > MAX_RATE_PLACES {
                return Err(format!("The exchange rate of {} has more than {MAX_RATE_PLACES} decimal places.", c.id));
            }
            if coefficient == 0 {
                return Err(format!("The exchange rate of {} must be more than zero.", c.id));
            }
            c.appearance.validate().map_err(|e| format!("{}: {e}", c.id))?;
        }
        if self.units.len() > MAX_UNITS {
            return Err(format!("A dictionary holds at most {MAX_UNITS} units of measure."));
        }
        let mut abbreviations = std::collections::BTreeSet::new();
        for u in &self.units {
            plain(&u.abbreviation, MAX_UNIT_ABBREVIATION_CHARS, "A Unit Abbreviation")?;
            plain(&u.name, MAX_UNIT_NAME_CHARS, "A Unit Name")?;
            if !abbreviations.insert(u.abbreviation.to_lowercase()) {
                return Err(format!("The Unit Abbreviation {} is used twice (letter case does not distinguish them).", u.abbreviation));
            }
        }
        let bases: Vec<&Currency> = self.currencies.iter().filter(|c| c.id == self.base).collect();
        let [base] = bases.as_slice() else {
            return Err(format!("The base currency {} must be one of the currencies listed.", self.base));
        };
        if !is_one(&base.exchange_rate) {
            return Err(format!("The exchange rate of the base currency {} is 1.", base.id));
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Currency> {
        self.currencies.iter().find(|c| c.id == id)
    }

    /// Whether `id` names a currency in the dictionary.
    pub fn knows(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// The exchange rate of `id` as an exact decimal (coefficient, number of decimal places).
    pub fn rate(&self, id: &str) -> Result<(u128, u32), String> {
        let c = self.get(id).ok_or_else(|| format!("{id} is not in the currency dictionary."))?;
        decimal(&c.exchange_rate)
    }

    /// Whether the enterprise unit list names `abbreviation` (ignoring letter case).
    pub fn has_unit(&self, abbreviation: &str) -> bool {
        self.units.iter().any(|u| u.abbreviation.eq_ignore_ascii_case(abbreviation))
    }

    /// The text for a signed decimal amount in the currency, in its Appearance. Display only: stored money is
    /// untouched; the amount is rounded half away from zero to the currency's decimal places.
    pub fn format_amount(&self, id: &str, amount: &str) -> Result<String, String> {
        let c = self.get(id).ok_or_else(|| format!("{id} is not in the currency dictionary."))?;
        let (negative, magnitude) = split_sign(amount)?;
        let (coefficient, scale) = decimal(magnitude).map_err(|_| "The amount must be decimal text.".to_string())?;
        let places = u32::from(c.appearance.decimal_places);
        let scaled = rescale(coefficient, scale, places)?;
        let number = number_text(scaled, &c.appearance);
        let pattern = if negative && scaled != 0 { &c.appearance.negative_format } else { &c.appearance.positive_format };
        Ok(pattern.replacen("1.1", &number, 1).replacen('$', &c.symbol, 1))
    }

    /// `amount` of currency `from` expressed in currency `to`, as plain decimal text rounded half away from zero
    /// to the target's decimal places: amount / rate(from) * rate(to). The base currency has rate 1.
    pub fn convert(&self, amount: &str, from: &str, to: &str) -> Result<String, String> {
        self.convert_places(amount, from, to, None)
    }

    /// Like `convert`, but rounded to `places` decimal places when given (reports that combine currencies use 6,
    /// finer than any display); `None` rounds to the target's own decimal places.
    pub fn convert_places(&self, amount: &str, from: &str, to: &str, places: Option<u32>) -> Result<String, String> {
        let a = self.get(from).ok_or_else(|| format!("{from} is not in the currency dictionary."))?;
        let b = self.get(to).ok_or_else(|| format!("{to} is not in the currency dictionary."))?;
        let (negative, magnitude) = split_sign(amount)?;
        let (m, ms) = decimal(magnitude).map_err(|_| "The amount must be decimal text.".to_string())?;
        let (rf, sf) = decimal(&a.exchange_rate)?;
        let (rt, st) = decimal(&b.exchange_rate)?;
        let places = places.unwrap_or_else(|| u32::from(b.appearance.decimal_places));
        // result = m * rt / rf * 10^(sf - ms - st); scaled by 10^places and rounded.
        let mut numerator = m.checked_mul(rt).ok_or("The amount is too large to convert.")?;
        let mut denominator = rf;
        let k = i64::from(places) + i64::from(sf) - i64::from(ms) - i64::from(st);
        let ten = |n: u32| 10u128.checked_pow(n).ok_or_else(|| "The amount is too large to convert.".to_string());
        if k >= 0 {
            numerator = numerator.checked_mul(ten(k as u32)?).ok_or("The amount is too large to convert.")?;
        } else {
            denominator = denominator.checked_mul(ten((-k) as u32)?).ok_or("The amount is too large to convert.")?;
        }
        let scaled = (numerator + denominator / 2) / denominator;
        Ok(plain_text(scaled, places, negative && scaled != 0))
    }

    /// Plain-words differences from `before` to this dictionary.
    pub fn differences(&self, before: &Dictionary) -> Vec<String> {
        let mut lines = Vec::new();
        if self.base != before.base {
            lines.push(format!(
                "Base currency changes from {} to {}. Stored amounts are not converted: they are read as {} from now on. Check every exchange rate.",
                before.base, self.base, self.base
));
        }
        for c in &self.currencies {
            match before.get(&c.id) {
                None => lines.push(format!("Adds {} {} ({}), exchange rate {}.", c.id, c.name, c.symbol, c.exchange_rate)),
                Some(old) if old != c => {
                    let mut parts = Vec::new();
                    if old.name != c.name { parts.push(format!("name {:?} to {:?}", old.name, c.name)); }
                    if old.symbol != c.symbol { parts.push(format!("symbol {} to {}", old.symbol, c.symbol)); }
                    if decimal(&old.exchange_rate).ok().map(norm) != decimal(&c.exchange_rate).ok().map(norm) {
                        parts.push(format!("exchange rate {} to {}", old.exchange_rate, c.exchange_rate));
                    }
                    if old.appearance != c.appearance {
                        let (o, n) = (&old.appearance, &c.appearance);
                        if o.decimal_symbol != n.decimal_symbol { parts.push(format!("decimal symbol {} to {}", o.decimal_symbol, n.decimal_symbol)); }
                        if o.decimal_places != n.decimal_places { parts.push(format!("decimal places {} to {}", o.decimal_places, n.decimal_places)); }
                        if o.digit_grouping_symbol != n.digit_grouping_symbol { parts.push(format!("digit grouping symbol {:?} to {:?}", o.digit_grouping_symbol, n.digit_grouping_symbol)); }
                        if o.positive_format != n.positive_format { parts.push(format!("positive format {} to {}", o.positive_format, n.positive_format)); }
                        if o.negative_format != n.negative_format { parts.push(format!("negative format {} to {}", o.negative_format, n.negative_format)); }
                    }
                    if !parts.is_empty() {
                        lines.push(format!("{}: {}.", c.id, parts.join("; ")));
                    }
                }
                Some(_) => {}
            }
        }
        for old in &before.currencies {
            if self.get(&old.id).is_none() {
                lines.push(format!("Removes {} {}. Amounts already stored in {} are not changed.", old.id, old.name, old.id));
            }
        }
        for u in &self.units {
            match before.units.iter().find(|o| o.abbreviation == u.abbreviation) {
                None => lines.push(format!("Adds unit of measure {} ({}).", u.abbreviation, u.name)),
                Some(o) if o.name != u.name => lines.push(format!("Unit {}: name {:?} to {:?}.", u.abbreviation, o.name, u.name)),
                Some(_) => {}
            }
        }
        for o in &before.units {
            if !self.units.iter().any(|u| u.abbreviation == o.abbreviation) {
                lines.push(format!("Removes unit of measure {} ({}). Stored quantities are not changed.", o.abbreviation, o.name));
            }
        }
        let kept = |d: &Dictionary, other: &Dictionary| -> Vec<String> {
            d.units.iter().filter(|u| other.units.iter().any(|o| o.abbreviation == u.abbreviation)).map(|u| u.abbreviation.clone()).collect()
        };
        if kept(self, before) != kept(before, self) {
            lines.push("The order of the units of measure changes.".into());
        }
        lines
    }
}

fn norm((mut c, mut s): (u128, u32)) -> (u128, u32) {
    while s > 0 && c % 10 == 0 {
        c /= 10;
        s -= 1;
    }
    (c, s)
}

impl Saved {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 {
            return Err("A revision is not negative.".into());
        }
        self.dictionary.validate()
    }

    pub fn plan(&self, change: &Change) -> Result<Plan, String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "The currency dictionary is now at revision {}, not {}. Review it again.", self.revision, change.expected_revision
));
        }
        change.dictionary.validate()?;
        let lines = change.dictionary.differences(&self.dictionary);
        if lines.is_empty() {
            return Err("The currency dictionary already holds exactly these currencies and formats.".into());
        }
        let after = Saved { revision: self.revision + 1, dictionary: change.dictionary.clone() };
        Ok(Plan { after, lines })
    }
}

fn split_sign(amount: &str) -> Result<(bool, &str), String> {
    match amount.strip_prefix('-') {
        Some(rest) => Ok((true, rest)),
        None => Ok((false, amount)),
    }
}

/// `coefficient / 10^scale` as an integer count of 10^-places, rounded half away from zero.
fn rescale(coefficient: u128, scale: u32, places: u32) -> Result<u128, String> {
    if scale <= places {
        coefficient.checked_mul(10u128.pow(places - scale)).ok_or_else(|| "The amount is too large to format.".to_string())
    } else {
        let divisor = 10u128.pow(scale - places);
        Ok((coefficient + divisor / 2) / divisor)
    }
}

fn plain_text(scaled: u128, places: u32, negative: bool) -> String {
    let digits = scaled.to_string();
    let places = places as usize;
    let padded = format!("{digits:0>width$}", width = places + 1);
    let (whole, fraction) = padded.split_at(padded.len() - places);
    let sign = if negative { "-" } else { "" };
    if places == 0 { format!("{sign}{whole}") } else { format!("{sign}{whole}.{fraction}") }
}

fn number_text(scaled: u128, appearance: &Appearance) -> String {
    let places = appearance.decimal_places as usize;
    let digits = scaled.to_string();
    let padded = format!("{digits:0>width$}", width = places + 1);
    let (whole, fraction) = padded.split_at(padded.len() - places);
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push_str(&appearance.digit_grouping_symbol);
        }
        grouped.push(ch);
    }
    if places == 0 { grouped } else { format!("{grouped}{}{fraction}", appearance.decimal_symbol) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Dictionary {
        Dictionary {
            base: "CAD".into(),
            currencies: vec![
                Currency::new("CAD", "Canadian Dollar", "C$", "1.000000"),
                Currency::new("EUR", "EURO", "\u{20ac}", "0.739088"),
                Currency::new("JPY", "Japanese Yen", "\u{a5}", "120.167000"),
            ],
            units: Vec::new(),
        }
    }

    #[test]
    fn the_built_in_dictionary_is_valid_and_the_sample_too() {
        Dictionary::default().validate().unwrap();
        sample().validate().unwrap();
    }

    #[test]
    fn the_sixteenth_negative_format_compat_offers_formats_and_validates() {
        assert_eq!(NEGATIVE_FORMATS.len(), 16);
        let mut d = sample();
        d.currencies[0].appearance.negative_format = "1.1- $".into();
        d.validate().unwrap();
        assert_eq!(d.format_amount("CAD", "-1234.5").unwrap(), "1,234.50- C$");
    }

    #[test]
    fn exactly_one_base_at_rate_one_and_no_duplicate_ids() {
        let mut d = sample();
        d.base = "XXX".into();
        assert!(d.validate().is_err());
        let mut d = sample();
        d.currencies[0].exchange_rate = "1.5".into();
        assert!(d.validate().unwrap_err().contains("base currency"));
        let mut d = sample();
        d.currencies[1].id = "cad".into();
        assert!(d.validate().unwrap_err().contains("used twice"));
        let mut d = sample();
        d.currencies[1].exchange_rate = "0".into();
        assert!(d.validate().is_err());
        d.currencies[1].exchange_rate = "0.1234567".into();
        assert!(d.validate().is_err(), "seven places");
        d.currencies[1].exchange_rate = "-1".into();
        assert!(d.validate().is_err());
    }

    #[test]
    fn formats_follow_the_appearance() {
        let d = sample();
        assert_eq!(d.format_amount("CAD", "1234567.891").unwrap(), "C$1,234,567.89");
        assert_eq!(d.format_amount("CAD", "-1234.5").unwrap(), "(C$1,234.50)");
        assert_eq!(d.format_amount("CAD", "-0.001").unwrap(), "C$0.00", "a rounded zero is not negative");
        assert_eq!(d.format_amount("CAD", "0.005").unwrap(), "C$0.01", "half rounds away from zero");
        let mut d = sample();
        let a = &mut d.currencies[2].appearance;
        a.decimal_places = 0;
        a.positive_format = "1.1 $".into();
        a.negative_format = "-1.1 $".into();
        assert_eq!(d.format_amount("JPY", "1234567").unwrap(), "1,234,567 \u{a5}");
        assert_eq!(d.format_amount("JPY", "-999.5").unwrap(), "-1,000 \u{a5}");
        let a = &mut d.currencies[1].appearance;
        a.decimal_symbol = ",".into();
        a.digit_grouping_symbol = ".".into();
        assert_eq!(d.format_amount("EUR", "1234.5").unwrap(), "\u{20ac}1.234,50");
        assert!(d.format_amount("GBP", "1").is_err());
    }

    #[test]
    fn conversion_goes_through_the_base_and_rounds_only_the_result() {
        let d = sample();
        assert_eq!(d.convert("100", "CAD", "EUR").unwrap(), "73.91");
        assert_eq!(d.convert("100", "CAD", "JPY").unwrap(), "12016.70");
        assert_eq!(d.convert("73.9088", "EUR", "CAD").unwrap(), "100.00");
        assert_eq!(d.convert("-100", "CAD", "EUR").unwrap(), "-73.91");
        assert_eq!(d.convert("5", "CAD", "CAD").unwrap(), "5.00");
        assert!(d.convert("1", "CAD", "GBP").is_err());
        assert!(d.convert("340282366920938463463374607431768211455", "CAD", "EUR").is_err());
    }

    #[test]
    fn units_of_measure_are_unique_ordered_and_reviewed() {
        let unit = |a: &str, n: &str| Unit { abbreviation: a.into(), name: n.into() };
        let mut d = sample();
        d.units = vec![unit("m", "Metre"), unit("kg", "Kilogram")];
        d.validate().unwrap();
        let before = sample();
        assert!(d.differences(&before).iter().any(|l| l.contains("Adds unit of measure m")));
        let mut reordered = d.clone();
        reordered.units.reverse();
        assert!(reordered.differences(&d).iter().any(|l| l.contains("order of the units")));
        let mut dup = d.clone();
        dup.units.push(unit("KG", "Kilo"));
        assert!(dup.validate().unwrap_err().contains("used twice"));
        let mut empty = d.clone();
        empty.units[0].name = String::new();
        assert!(empty.validate().is_err());
    }

    #[test]
    fn a_change_is_reviewed_against_the_saved_revision() {
        let saved = Saved::default();
        let change = Change { expected_revision: 0, dictionary: sample() };
        let plan = saved.plan(&change).unwrap();
        assert_eq!(plan.after.revision, 1);
        assert!(plan.lines.iter().any(|l| l.contains("Base currency changes from USD to CAD")));
        assert!(plan.lines.iter().any(|l| l.contains("Removes USD")));
        assert!(saved.plan(&Change { expected_revision: 3, dictionary: sample() }).is_err());
        assert!(plan.after.plan(&Change { expected_revision: 1, dictionary: sample() }).is_err(), "no change");
    }
}
