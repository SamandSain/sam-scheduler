//! The global records of a new database, one place for every seed.
//!
//! Construction). Each seed below is what that database holds, taken from the captures, not from a manual. One
//! table per version; `GlobalData::compat_new_database` uses `NEW_DATABASE_25_12`. A version layer adds its own table
//! (22.12's clean database writes the same 17 currencies, checked against the cap22 captures) and picks it by release; nothing else reads these tables.

/// CURRTYPE columns of a seed row, in the standard column order after `curr_id`.
pub(super) const CURRTYPE_COLUMNS: [&str; 11] = [
    "curr_id", "decimal_digit_cnt", "curr_symbol", "decimal_symbol", "digit_group_symbol", "pos_curr_fmt_type",
    "neg_curr_fmt_type", "curr_type", "curr_short_name", "group_digit_cnt", "base_exch_rate",
];

/// The 17 currencies of a new 25.12 release database, in the order and with the curr_id the standard behaviour writes them: every one of the
/// the ids have gaps at 2-9, 12, 18-19, 22 and 27).
pub(super) const NEW_DATABASE_25_12_CURRENCIES: [[&str; 11]; 17] = [
    ["1", "2", "$", ".", ",", "#1.1", "(#1.1)", "Dollar", "USD", "3", "1"],
    ["10", "2", "$", ".", ",", "#1.1", "(#1.1)", "Argentine Peso", "ARS", "3", "3.077"],
    ["11", "2", "A$", ".", ",", "#1.1", "(#1.1)", "Australian Dollar", "AUST", "3", "1.208"],
    ["13", "2", "R$", ".", ",", "#1.1", "(#1.1)", "Brazilian Real", "BRL", "3", "2.014"],
    ["14", "2", "\u{a3}", ".", ",", "#1.1", "(#1.1)", "British Pound", "U.K.", "3", "0.501762"],
    ["15", "2", "CA$", ".", ",", "#1.1", "(#1.1)", "Canadian Dollar", "CAD", "3", "1.10573"],
    ["16", "2", "Y", ".", ",", "#1.1", "(#1.1)", "Chinese Yuan", "CNY", "3", "7.694"],
    ["17", "2", "\u{20ac}", ".", ",", "#1.1", "(#1.1)", "EURO", "EUR", "3", "0.739088"],
    ["20", "2", "HK$", ".", ",", "#1.1", "(#1.1)", "Hong Kong Dollar", "HKD", "3", "7.81967"],
    ["21", "2", "Rs", ".", ",", "#1.1", "(#1.1)", "Indian Rupee", "INR", "3", "40.67"],
    ["23", "2", "\u{a5}", ".", ",", "#1.1", "(#1.1)", "Japanese Yen", "JPY", "3", "120.167"],
    ["24", "2", "K", ".", ",", "#1.1", "(#1.1)", "Korean Won", "KRW", "3", "924.743"],
    ["25", "2", "N$", ".", ",", "#1.1", "(#1.1)", "Mexican Peso", "MXN", "3", "10.7938"],
    ["26", "2", "R", ".", ",", "#1.1", "(#1.1)", "Russian Rouble", "RUB", "3", "25.8085"],
    ["28", "2", "Sk", ".", ",", "#1.1", "(#1.1)", "Swedish Krona", "SEK", "3", "6.80579"],
    ["29", "2", "kr", ".", ",", "#1.1", "(#1.1)", "Swiss Franc", "CHF", "3", "1.21864"],
    ["30", "2", "NIS", ".", ",", "#1.1", "(#1.1)", "Israel Shekel", "ILS", "3", "3.96384"],
];

pub(super) fn currencies(table: &[[&str; 11]]) -> Vec<super::global_data::ExistingCurrency> {
    table
.iter()
.map(|row| super::global_data::ExistingCurrency {
            short_name: row[8].to_owned(),
            fields: CURRTYPE_COLUMNS.iter().zip(row).map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        })
.collect()
}
