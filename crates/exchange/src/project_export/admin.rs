//! Currency and unit-of-measure tables (CURRTYPE, UMEASURE).
//! Edited by: ADM-CURRENCY-XER (CURRTYPE and UMEASURE from SAM's currency dictionary) and ADM-CATS.
use super::{Ctx, Record};
use crate::resource_export::ResourceTables;
use sam_domain::currencies::Dictionary;

pub(super) fn currtype(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.currency.clone())
}
pub(super) fn umeasure(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.units.clone())
}

/// The standard behaviour writes `#` where SAM's format text has `$` (the currency symbol); `1.1` stands for the number in both.
/// Captured: positive `#1.1` and negative `(#1.1)` for every currency of 22.12 release.
pub(crate) fn format_to_xer(format: &str) -> String {
    format.replace('$', "#")
}
pub(crate) fn format_from_xer(format: &str) -> String {
    format.replace('#', "$")
}

/// An exchange rate as expected: the exact decimal without trailing zeros (`1`, `3.077`, `0.739088`).
fn rate_text(rate: &str) -> String {
    if rate.contains('.') {
        let trimmed = rate.trim_end_matches('0').trim_end_matches('.');
        if trimmed.is_empty() { "0".into() } else { trimmed.into() }
    } else {
        rate.into()
    }
}

/// Replace the single-currency CURRTYPE and the material-derived UMEASURE with SAM's dictionary.
///
/// The base currency is written first (curr_id 1, rate 1, as the standard behaviour does for its database currency), then the other
/// currencies in dictionary order. Stored money is in the base currency, so the export currency must be the base.
/// When the dictionary lists units of measure they become UMEASURE in list order and each material's unit_id is
/// moved to its place in the list (abbreviations matched ignoring letter case); a material unit that is not listed
/// is refused. An empty unit list keeps the units derived from the materials.
pub(crate) fn with_dictionary(tables: &mut ResourceTables, currency: &str, dictionary: &Dictionary) -> Result<(), String> {
    dictionary.validate()?;
    if currency != dictionary.base {
        return Err(format!(
            "The export currency {currency} is not the dictionary's base currency {}. XER stores money in the base currency; export in {} or change the base first.",
            dictionary.base, dictionary.base
));
    }
    let mut ordered: Vec<&sam_domain::currencies::Currency> = dictionary.currencies.iter().filter(|c| c.id == dictionary.base).collect();
    ordered.extend(dictionary.currencies.iter().filter(|c| c.id != dictionary.base));
    tables.currency = ordered
.iter()
.enumerate()
.map(|(index, c)| {
            row![
                "curr_id" => index + 1, "decimal_digit_cnt" => c.appearance.decimal_places, "curr_symbol" => c.symbol,
                "decimal_symbol" => c.appearance.decimal_symbol, "digit_group_symbol" => c.appearance.digit_grouping_symbol,
                "pos_curr_fmt_type" => format_to_xer(&c.appearance.positive_format),
                "neg_curr_fmt_type" => format_to_xer(&c.appearance.negative_format),
                "curr_type" => c.name, "curr_short_name" => c.id, "group_digit_cnt" => 3,
                "base_exch_rate" => rate_text(&c.exchange_rate)
            ]
        })
.collect();
    if dictionary.units.is_empty() {
        return Ok(());
    }
    let cell = |row: &Record, key: &str| row.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()).unwrap_or_default();
    // Old unit_id (derived from the materials) to the material's abbreviation.
    let used: Vec<(String, String)> = tables.units.iter().map(|r| (cell(r, "unit_id"), cell(r, "unit_abbrev"))).collect();
    let mut moved: Vec<(String, String)> = Vec::new();
    for (old_id, abbreviation) in &used {
        let place = dictionary
.units
.iter()
.position(|u| u.abbreviation.eq_ignore_ascii_case(abbreviation) || u.abbreviation.to_lowercase() == abbreviation.to_lowercase())
.ok_or_else(|| format!("A material uses the unit {abbreviation}, which is not on the dictionary's units of measure list."))?;
        moved.push((old_id.clone(), (place + 1).to_string()));
    }
    for resource in &mut tables.resources {
        for (key, value) in resource.iter_mut() {
            if *key == "unit_id" && !value.is_empty() {
                let new_id = moved.iter().find(|(old, _)| old == value).map(|(_, new)| new.clone());
                *value = new_id.ok_or("A resource names a unit that has no UMEASURE row.")?;
            }
        }
    }
    tables.units = dictionary
.units
.iter()
.enumerate()
.map(|(index, u)| row!["unit_id" => index + 1, "seq_num" => index + 1, "unit_name" => u.name, "unit_abbrev" => u.abbreviation])
.collect();
    Ok(())
}
