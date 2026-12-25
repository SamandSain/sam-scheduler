//! Schedule Health's composed lines in the language SAM speaks. The report's data keeps them in English, put together from the
//! check's name, its counts and its target; here each part is said on its own, for the window and for every report file.
use super::report::*;
use super::texts;
use sam_lang::{spoken, told, tr, trs};

/// "3 of 5 activities (60.0%)" and "target under 5%".
fn counts_and_target(text: &str) -> String {
    match text.rsplit_once(", target ") {
        Some((counts, target)) => format!("{}, {}", trs(counts.to_owned()), trs(format!("target {}", trs(target.to_owned())))),
        None => match text.strip_prefix("not counted: ") {
            Some(reason) => trs(format!("not counted: {}", told(reason))),
            None => trs(text.to_owned()),
        },
    }
}

/// A check's headline, "3 \u{b7} Lags: 41 of 512 relationships (8.0%), target under 5%".
pub fn headline(check: &Check) -> String {
    if spoken() == "en" { return check.headline.clone(); }
    let rest = check.headline.split_once(": ").map_or("", |(_, rest)| rest);
    format!("{} \u{b7} {}: {}", check.number, tr(&check.name), counts_and_target(rest))
}

/// The same for the two tests with a detail of their own (12 and 13), whose headline is only the part after the name.
pub fn detail_headline(number: u32, headline: &str) -> String {
    format!("{number} \u{b7} {}: {}", tr(texts::name(number)), counts_and_target(headline))
}

/// "5 of 14", "under 5%", "0.95 or more": a counted, a target or a result.
pub fn value(text: &str) -> String { trs(text.to_owned()) }

/// What is counted; the two that begin with a small sign or a place are sentences too.
pub fn counted(check: &Check) -> String { trs(check.what_counted.clone()) }

/// "Fix first, by what each failure does to the dates: 1 Logic \u{b7} 3 Lags".
pub fn fix_first(fix: &FixFirst) -> String {
    if fix.numbers.is_empty() || spoken() == "en" { return fix.text.clone(); }
    let list: Vec<String> = fix.numbers.iter().map(|n| format!("{n} {}", tr(texts::name(*n)))).collect();
    trs(format!("Fix first, by what each failure does to the dates: {}", list.join(" \u{b7} ")))
}

/// "5 activities, by Activity ID.": how the items are listed. The window adds what its Go To button does (`on_paper` leaves it out).
pub fn items_note(note: &str, on_paper: bool) -> String {
    let (list, more) = note.split_once(". ").map_or((note.trim_end_matches('.'), ""), |(list, more)| (list, more));
    let list = match list.split_once(", ") {
        Some((count, order)) => format!("{}, {}.", trs(count.to_owned()), tr(order)),
        None => return told(note).into(),
    };
    if on_paper || more.is_empty() { list } else { format!("{list} {}", tr(more)) }
}

/// "17-May-27 to 23-Jul-27": the days the path runs across.
pub fn from_to(text: &str) -> String {
    match text.split_once(" to ") {
        Some((from, to)) => format!("{} {} {}", sam_lang::day(from.to_owned()), tr("to"), sam_lang::day(to.to_owned())),
        None => text.to_owned(),
    }
}

/// An item's value: a length of days as it is, a constraint with its date, a finding in words.
pub fn item(text: &str) -> String { sam_lang::with_date(text).into_owned() }
