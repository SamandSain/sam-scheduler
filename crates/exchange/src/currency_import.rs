//! Read SAM's currency dictionary from the CURRTYPE and UMEASURE tables of an XER (ADMINISTRATION-015 part 3).
//!
//! Nothing is saved here: the result is a candidate `Dictionary` that the reviewed currency Preview and Commit
//! (`sam_commands::currencies`) names change by change. Columns and formats are as the 22.12 release writes them
//!: CURRTYPE `curr_id decimal_digit_cnt curr_symbol decimal_symbol
//! digit_group_symbol pos_curr_fmt_type neg_curr_fmt_type curr_type curr_short_name group_digit_cnt base_exch_rate`,
//! UMEASURE `unit_id seq_num unit_name unit_abbrev`. The base currency is the one whose base_exch_rate is exactly 1
//! (the standard behaviour writes 1 for its database currency). Anything SAM cannot hold exactly is refused and named; nothing is rounded
//! or dropped.
use crate::{TextEncoding, XerDocument};
use sam_domain::{
    costs::decimal,
    currencies::{Appearance, Currency, Dictionary, Unit},
};

#[derive(Debug)]
pub struct Imported {
    pub dictionary: Dictionary,
    /// Plain-words facts the reviewer should see (what the standard behaviour holds that SAM keeps differently).
    pub notes: Vec<String>,
}

pub fn dictionary_from_bytes(raw: Vec<u8>, encoding: TextEncoding) -> Result<Imported, String> {
    let (xer, read_notes) = XerDocument::parse_as_compat_loads(raw, encoding)?;
    let mut imported = dictionary_from_xer(&xer)?;
    // A file that ends without its end line is passed on in the notes, so the caller can refuse it (`require_whole_file`).
    if read_notes.iter().any(|n| n == crate::MISSING_END_NOTE) {
        imported.notes.push(crate::MISSING_END_NOTE.to_owned());
    }
    Ok(imported)
}

pub fn dictionary_from_xer(xer: &XerDocument) -> Result<Imported, String> {
    let table = xer.table("CURRTYPE").map_err(|_| "This XER has no CURRTYPE table, so there is no currency dictionary to read.".to_string())?;
    let column = |name: &str| table.field(name);
    let (id, name, symbol) = (column("curr_short_name")?, column("curr_type")?, column("curr_symbol")?);
    let (places, decimal_symbol, grouping) = (column("decimal_digit_cnt")?, column("decimal_symbol")?, column("digit_group_symbol")?);
    let (positive, negative, rate) = (column("pos_curr_fmt_type")?, column("neg_curr_fmt_type")?, column("base_exch_rate")?);
    let mut currencies = Vec::new();
    let mut bases = Vec::new();
    for row in &table.rows {
        let short = row[id].as_str();
        let decimal_places: u8 = row[places]
.parse()
.map_err(|_| format!("Currency {short}: the number of decimal places {:?} is not a whole number from 0 to 6.", row[places]))?;
        let positive_format = super::project_export::format_from_xer_text(&row[positive]);
        let negative_format = super::project_export::format_from_xer_text(&row[negative]);
        let exchange_rate = row[rate].clone();
        if matches!(decimal(&exchange_rate), Ok((1, 0))) {
            bases.push(short.to_string());
        }
        currencies.push(Currency {
            id: short.into(),
            name: row[name].clone(),
            symbol: row[symbol].clone(),
            exchange_rate,
            appearance: Appearance {
                decimal_symbol: row[decimal_symbol].clone(),
                decimal_places,
                digit_grouping_symbol: row[grouping].clone(),
                positive_format,
                negative_format,
            },
        });
    }
    let base = match bases.as_slice() {
        [one] => one.clone(),
        [] => return Err("No currency has the exchange rate 1, so the base currency cannot be told.".into()),
        many => return Err(format!("Several currencies have the exchange rate 1 ({}), so the base currency cannot be told.", many.join(", "))),
    };
    let mut units = Vec::new();
    if let Ok(units_table) = xer.table("UMEASURE") {
        let (seq, unit_name, abbrev) = (units_table.field("seq_num")?, units_table.field("unit_name")?, units_table.field("unit_abbrev")?);
        let mut rows: Vec<(i64, &Vec<String>)> = Vec::new();
        for row in &units_table.rows {
            let order = row[seq].parse::<i64>().map_err(|_| format!("Unit {}: seq_num {:?} is not a whole number.", row[abbrev], row[seq]))?;
            rows.push((order, row));
        }
        rows.sort_by_key(|(order, _)| *order);
        units = rows.into_iter().map(|(_, row)| Unit { abbreviation: row[abbrev].clone(), name: row[unit_name].clone() }).collect();
    }
    let dictionary = Dictionary { base, currencies, units };
    dictionary.validate().map_err(|e| format!("The XER's currencies cannot be held as SAM's dictionary: {e}"))?;
    let mut notes = vec![format!(
        "{} currencies, base {}; {} units of measure. Digit group size is not kept (SAM groups by the digit grouping symbol).",
        dictionary.currencies.len(),
        dictionary.base,
        dictionary.units.len()
)];
    if dictionary.units.is_empty() {
        notes.push("The XER lists no units of measure; SAM leaves unit names free.".into());
    }
    Ok(Imported { dictionary, notes })
}
