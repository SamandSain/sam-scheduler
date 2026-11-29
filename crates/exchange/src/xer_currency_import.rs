//! import exactly as expected).
//!
//! The standard behaviour keeps every money value in its database's base currency. When a file's base currency is another one, the 25.12 release
//! divides each money value of the file by the database's exchange rate for the file's base currency (found by its short
//! name, curr_short_name) and keeps 4 decimals, rounding half up. Evidence: a real CAD-base the 19.12 release schedule (real-world
//! TASKRSRC target_cost and 716 of 716 remain_cost came back as the file's value / 1.10573 to 4 places (252,439.07 ->
//! 228,300.8239); the file's own USD rate (0.90438) gives 1 of 716. The file's resources keep their currency (CAD) and
//! The standard export header names the database's base (USD).
//!
//! The base of a file is the currency its ERMHDR names when a CURRTYPE row of that name has rate 1, else its only rate-1
//! row. Public files with two rate-1 rows (one of them USD) came back unconverted from both 25.12 release and the 22.12 release
//! (coverage pub-compat-viewer-terminal-building-airport, header EGP; pub-xer-checker-expressway-project, header OMR: 24 of
//! 24 assignment costs, 3 of 3 resource prices equal), as this rule gives: their header's base is not in the database.
//!
//! The columns converted are every money column of the standard XER (`xer_layout::is_money`, the four-decimal cost columns) and
//! the money of the tables that list does not format (`EXTRA_MONEY`). Cost-type user fields (UDFVALUE.udf_number of an
//! are zero); the others follow the standard base-currency storage and are checked by the synthetic FXC capture (evidence
//! real-xer-20261123\currency\capture-manifest.json: fxc-01 prices, assignments, expenses; fxc-02 roles; fxc-03 WBS
//! budgets; fxc-04 funding; fxc-05 cost UDFs: kept). A zero or blank stays as the file writes it.
//!
//! The converted reading then names the database's base as its own: ERMHDR's currency field becomes the database's base
//! and each CURRTYPE row takes the database's rate (a currency the database lacks: the file's rate times the database's
//! rate of the file's base, 6 places; a file without a row of the database's base gets the database's row). So the
//! reading is in one currency throughout (`XerDocument::base_currency` names it), and a working source written from it
//! (a project of a multi-project file, `project_import::packet`) reads back unconverted, never divided twice.
//!
//! Nothing is converted without a database (`project_import::current_global_data`), or one without currencies, when the
//! bases are the same, or when the database lacks the file's base currency (the standard handling of that is not captured: a
//! note says the money was kept). The rule follows the release that calculates the file (its stamp, or SAM_COMPAT_RELEASE),
//! as `CalcRules` do: it is the 25.12 release's; a file read with the 22.12 release's rules keeps its money until a 22.12 capture shows the
//! same conversion.

use crate::Table;

/// Money columns of tables `xer_layout::is_money` does not list (the standard column names; checked by the FXC capture).
const EXTRA_MONEY: &[(&str, &[&str])] = &[
    ("ROLERATE", &["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"]),
    ("WBSBUDG", &["spend_cost", "benefit_cost"]),
    ("BUDGCHNG", &["chng_cost"]),
    ("PROJFUND", &["fund_cost"]),
];

fn is_money(table: &str, column: &str) -> bool {
    crate::xer_layout::is_money(table, column)
        || EXTRA_MONEY.iter().any(|(t, columns)| *t == table && columns.contains(&column))
}

/// A signed exact decimal: (negative, digits, places).
fn exact(text: &str) -> Option<(bool, u128, u32)> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if (whole.is_empty() && fraction.is_empty())
        || !whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit())
        || whole.len() + fraction.len() > 30
    {
        return None;
    }
    let value: u128 = format!("{whole}{fraction}").parse().ok()?;
    Some((negative, value, fraction.len() as u32))
}

/// `numerator / denominator` rounded half up (away from zero) to a whole number.
fn scaled(numerator: u128, denominator: u128) -> Option<u128> {
    let (quotient, remainder) = (numerator / denominator, numerator % denominator);
    Some(if remainder.checked_mul(2)? >= denominator { quotient + 1 } else { quotient })
}

fn written(negative: bool, digits: u128, places: u32) -> String {
    let unit = 10u128.pow(places);
    let sign = if negative && digits != 0 { "-" } else { "" };
    format!("{sign}{}.{:0width$}", digits / unit, digits % unit, width = places as usize)
}

/// `value / divisor` rounded half up (away from zero) to 4 decimals, written with 4 decimals as the standard behaviour writes money;
/// None when either does not read, the divisor is not positive, or the digits are too many to divide exactly.
pub(crate) fn divide_to_four_places(value: &str, divisor: &str) -> Option<String> {
    let (negative, v, vs) = exact(value)?;
    let (divisor_negative, d, ds) = exact(divisor)?;
    if d == 0 || divisor_negative {
        return None;
    }
    // value / divisor = (v / 10^vs) / (d / 10^ds); scaled by 10^4: v * 10^(ds + 4) / (d * 10^vs).
    let numerator = v.checked_mul(10u128.checked_pow(ds + 4)?)?;
    let denominator = d.checked_mul(10u128.checked_pow(vs)?)?;
    Some(written(negative, scaled(numerator, denominator)?, 4))
}

/// `a * b` rounded half up to 6 decimals, trailing zeros dropped (a rate as expected: 1, 3.077, 1.10573).
fn multiply_to_six_places(a: &str, b: &str) -> Option<String> {
    let (an, av, ap) = exact(a)?;
    let (bn, bv, bp) = exact(b)?;
    let product = av.checked_mul(bv)?;
    let places = ap + bp;
    let digits = if places > 6 { scaled(product, 10u128.checked_pow(places - 6)?)? } else { product.checked_mul(10u128.checked_pow(6 - places)?)? };
    let text = written(an != bn, digits, 6);
    Some(text.trim_end_matches('0').trim_end_matches('.').to_owned())
}

/// Whether an exchange rate text is exactly 1: the database's base currency has rate 1 as expected. Every place that
/// needs "the" currency of a CURRTYPE table asks for this row, never for the first one.
pub(crate) fn is_one(text: &str) -> bool {
    exact(text).is_some_and(|(negative, value, places)| !negative && 10u128.checked_pow(places) == Some(value))
}

fn is_zero(text: &str) -> bool {
    exact(text).is_some_and(|(_, value, _)| value == 0)
}

/// The file's base currency (module notes): the ERMHDR currency when a rate-1 CURRTYPE row has that name, else the
/// only rate-1 row. None when the file names none, or several without the header choosing one.
pub(crate) fn file_base(header: &[String], tables: &[Table]) -> Option<String> {
    let currencies = tables.iter().find(|t| t.name == "CURRTYPE")?;
    let (short, rate) = (currencies.field("curr_short_name").ok()?, currencies.field("base_exch_rate").ok()?);
    let based: Vec<&str> = currencies
.rows
.iter()
.filter(|row| row.get(rate).is_some_and(|r| is_one(r)))
.filter_map(|row| row.get(short).map(|s| s.trim()))
.filter(|s| !s.is_empty())
.collect();
    let named = header.get(8).map(|h| h.trim()).filter(|h| !h.is_empty());
    match (named, based.as_slice()) {
        (Some(h), _) if based.contains(&h) => Some(h.to_owned()),
        (_, [only]) => Some((*only).to_owned()),
        _ => None,
    }
}

/// The currencies of the database each file (by SHA-256) was last read into (reviewfix F16-5). The conversion on import
/// depends on the thread's database scope (`current_global_data`); a later re-read of the retained source (the calculated
/// export, the resource copy, Apply Actuals) from code without that scope would read the file's money unconverted while the
/// project's own values were converted. A read with no database in scope therefore uses the database the same file was last
/// read into in this process; a read with one in scope uses it and records it. Per process only: a project opened afresh
/// is re-read inside the workspace's database scope, which is the database it was imported into.
fn remembered() -> &'static std::sync::Mutex<Vec<(String, Vec<crate::project_import::ExistingCurrency>)>> {
    static HELD: std::sync::Mutex<Vec<(String, Vec<crate::project_import::ExistingCurrency>)>> = std::sync::Mutex::new(Vec::new());
    &HELD
}

fn database_currencies(raw: &[u8]) -> Option<Vec<crate::project_import::ExistingCurrency>> {
    let held = crate::project_import::current_global_data().map(|d| d.currencies).filter(|c| !c.is_empty());
    let mut slot = remembered().lock().ok()?;
    if held.is_none() && slot.is_empty() {
        return None;
    }
    let key = sam_domain::sha256(raw);
    match held {
        Some(currencies) => {
            slot.retain(|(k, _)| *k != key);
            slot.push((key, currencies.clone()));
            if slot.len() > 8 {
                slot.remove(0);
            }
            Some(currencies)
        }
        None => slot.iter().find(|(k, _)| *k == key).map(|(_, c)| c.clone()),
    }
}

/// The database the import goes into, as the key of a cached reading: its base currency and every rate.
pub(crate) fn target_signature(raw: &[u8]) -> Option<String> {
    let currencies = database_currencies(raw)?;
    Some(currencies.iter().map(|c| format!("{}={}", c.short_name, c.fields.get("base_exch_rate").map_or("", String::as_str))).collect::<Vec<_>>().join(";"))
}

/// Converts the file's money into the import database's base currency (module notes); returns the import note.
pub(crate) fn convert_to_database_currency(raw: &[u8], header: &mut [String], tables: &mut [Table]) -> Option<String> {
    let database = database_currencies(raw)?;
    let rate_of = |c: &crate::project_import::ExistingCurrency| c.fields.get("base_exch_rate").cloned().unwrap_or_default();
    let database_base = database.iter().find(|c| is_one(&rate_of(c)))?.short_name.clone();
    let file_base = file_base(header, tables)?;
    if file_base == database_base {
        return None;
    }
    let Some(row) = database.iter().find(|c| c.short_name == file_base) else {
        return Some(format!(
            "CURRTYPE: the file's base currency {file_base} is not a currency of the database (base {database_base}); its money is kept as the file has it (how it should be handled is not captured)"
));
    };
    let divisor = rate_of(row);
    exact(&divisor).filter(|(negative, value, _)| !negative && *value != 0)?;
    let (mut converted, mut kept) = (0usize, 0usize);
    for table in tables.iter_mut() {
        let at: Vec<usize> = table.fields.iter().enumerate().filter(|(_, f)| is_money(&table.name, f.as_str())).map(|(i, _)| i).collect();
        if at.is_empty() {
            continue;
        }
        for row in &mut table.rows {
            for &i in &at {
                let Some(cell) = row.get_mut(i) else { continue };
                if cell.trim().is_empty() || is_zero(cell) {
                    continue;
                }
                match divide_to_four_places(cell, &divisor) {
                    Some(value) => {
                        *cell = value;
                        converted += 1;
                    }
                    None => kept += 1,
                }
            }
        }
    }
    // The reading now names the database's base as its own (module notes).
    if let Some(currencies) = tables.iter_mut().find(|t| t.name == "CURRTYPE")
        && let (Ok(short), Ok(rate)) = (currencies.field("curr_short_name"), currencies.field("base_exch_rate"))
    {
        for row in &mut currencies.rows {
            let name = row.get(short).map(|s| s.trim().to_owned()).unwrap_or_default();
            let Some(cell) = row.get_mut(rate) else { continue };
            let held = database.iter().find(|c| c.short_name == name).map(&rate_of);
            if let Some(value) = held.or_else(|| multiply_to_six_places(cell, &divisor)) {
                *cell = value;
            }
        }
        // A file without a row of the database's base gets the database's row (under an id the file does not use), so
        // the reading has its rate-1 currency.
        if !currencies.rows.iter().any(|row| row.get(short).is_some_and(|s| s.trim() == database_base))
            && let Some(base_row) = database.iter().find(|c| c.short_name == database_base)
        {
            let id_at = currencies.field("curr_id").ok();
            let used: std::collections::BTreeSet<u64> =
                id_at.map(|i| currencies.rows.iter().filter_map(|r| r.get(i)?.trim().parse().ok()).collect()).unwrap_or_default();
            let own = base_row.fields.get("curr_id").and_then(|id| id.trim().parse::<u64>().ok()).filter(|id| !used.contains(id));
            let id = own.unwrap_or_else(|| used.iter().max().map_or(1, |m| m + 1)).to_string();
            let row: Vec<String> = currencies
.fields
.iter()
.map(|f| match f.as_str() {
                    "curr_id" => id.clone(),
                    "curr_short_name" => database_base.clone(),
                    other => base_row.fields.get(other).cloned().unwrap_or_default(),
                })
.collect();
            currencies.rows.push(row);
        }
    }
    if let Some(field) = header.get_mut(8) {
        *field = database_base.clone();
    }
    let unread = if kept > 0 { format!("; {kept} value(s) that could not be divided exactly were kept as written") } else { String::new() };
    Some(format!(
        "Money converted from the file's base currency {file_base} into the database's base currency {database_base}: {converted} value(s) divided by the database's {file_base} rate {divisor} and kept to 4 decimals{unread}"
))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn division_rounds_half_up_to_four_places() {
        assert_eq!(divide_to_four_places("252439.0700", "1.10573").as_deref(), Some("228300.8239"));
        assert_eq!(divide_to_four_places("757317.2100", "1.10573").as_deref(), Some("684902.4717"));
        assert_eq!(divide_to_four_places("1", "3").as_deref(), Some("0.3333"));
        assert_eq!(divide_to_four_places("2", "3").as_deref(), Some("0.6667"));
        assert_eq!(divide_to_four_places("0.00005", "1").as_deref(), Some("0.0001"));
        assert_eq!(divide_to_four_places("-10", "4").as_deref(), Some("-2.5000"));
        assert_eq!(divide_to_four_places("1", "0"), None);
        assert_eq!(divide_to_four_places("x", "1"), None);
    }

    #[test]
    fn a_rate_of_one_is_recognised_in_any_spelling() {
        assert!(is_one("1") && is_one("1.0") && is_one("1.000000"));
        assert!(!is_one("1.10573") && !is_one("0.9") && !is_one("-1"));
    }

    #[test]
    fn a_rate_the_database_lacks_is_restated_against_its_base() {
        // EUR 0.68 per CAD, CAD 1.10573 per USD: 0.75189640 EUR per USD.
        assert_eq!(multiply_to_six_places("0.68", "1.10573").as_deref(), Some("0.751896"));
        assert_eq!(multiply_to_six_places("1", "1.10573").as_deref(), Some("1.10573"));
        assert_eq!(multiply_to_six_places("2", "0.5").as_deref(), Some("1"));
    }

    #[test]
    fn the_header_chooses_among_several_rate_one_rows() {
        let table = |rows: &[(&str, &str)]| Table {
            name: "CURRTYPE".into(),
            fields: vec!["curr_id".into(), "curr_short_name".into(), "base_exch_rate".into()],
            rows: rows.iter().enumerate().map(|(n, (s, r))| vec![(n + 1).to_string(), (*s).to_owned(), (*r).to_owned()]).collect(),
        };
        let header = |c: &str| ["ERMHDR", "19.12", "2026-01-01", "Project", "u", "u", "db", "Project Management", c].map(str::to_owned).to_vec();
        assert_eq!(file_base(&header("CAD"), &[table(&[("CAD", "1"), ("USD", "0.90438")])]).as_deref(), Some("CAD"));
        assert_eq!(file_base(&header("EP"), &[table(&[("U.K.", "1"), ("USD", "1.99")])]).as_deref(), Some("U.K."));
        assert_eq!(file_base(&header("EGP"), &[table(&[("USD", "1"), ("EGP", "1")])]).as_deref(), Some("EGP"));
        assert_eq!(file_base(&header("XYZ"), &[table(&[("USD", "1"), ("EGP", "1")])]), None);
    }
}
