//! SAM's words in other languages. Every text stays in the code in English and is its own key: `tr` gives the words of the chosen
//! language for it, or the English ones when that language has none yet, so a missing translation never leaves a hole. A sentence
//! with something in it ("Saved 3 rows of Bridge") is looked up by its pattern ("Saved {} rows of {}"), and what stood in the
//! places comes back unchanged. What a person typed (names, codes, notes) is never given to these functions.
//!
//! A language is one text file, `lang/<code>.txt`: its name on the first line, then a line with the English text, a line with the
//! translation under it, an empty line, and so on. `\n` stands for a new line. build.rs finds the files; tools/lang.py lists the
//! texts, checks a language and says what it lacks.
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock, PoisonError};
#[cfg(not(any(test, feature = "test-state")))]
use std::sync::RwLock;

/// A language SAM can speak: its code, and its name in its own words, as the choice shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language { pub code: &'static str, pub name: &'static str, packed: &'static [u8] }

pub const ENGLISH: Language = Language { code: "en", name: "English", packed: &[] };
/// Every language of this build, English first.
pub const LANGUAGES: &[Language] = include!(concat!(env!("OUT_DIR"), "/languages.rs"));

/// The words of the language SAM speaks; none in English, where nothing is looked up.
#[cfg(not(any(test, feature = "test-state")))]
static NOW: RwLock<Option<&'static Words>> = RwLock::new(None);
// Per test thread, as High Contrast is (theme.rs): a test in another language leaves the others in English.
#[cfg(any(test, feature = "test-state"))]
thread_local! {
    static NOW: std::cell::Cell<Option<&'static Words>> = const { std::cell::Cell::new(None) };
}
#[cfg(not(any(test, feature = "test-state")))]
fn words() -> Option<&'static Words> { *NOW.read().unwrap_or_else(PoisonError::into_inner) }
#[cfg(any(test, feature = "test-state"))]
fn words() -> Option<&'static Words> { NOW.with(std::cell::Cell::get) }
#[cfg(not(any(test, feature = "test-state")))]
fn set(words: Option<&'static Words>) { *NOW.write().unwrap_or_else(PoisonError::into_inner) = words; }
#[cfg(any(test, feature = "test-state"))]
fn set(words: Option<&'static Words>) { NOW.with(|now| now.set(words)); }

/// How a date reads in another calendar than the Gregorian one (User Preferences > Dates): from its year, month and day.
pub type Calendar = fn(i32, u32, u32) -> Option<String>;
#[cfg(not(any(test, feature = "test-state")))]
static CALENDAR: RwLock<Option<Calendar>> = RwLock::new(None);
#[cfg(any(test, feature = "test-state"))]
thread_local! {
    static CALENDAR: std::cell::Cell<Option<Calendar>> = const { std::cell::Cell::new(None) };
}
#[cfg(not(any(test, feature = "test-state")))]
fn calendar() -> Option<Calendar> { *CALENDAR.read().unwrap_or_else(PoisonError::into_inner) }
#[cfg(any(test, feature = "test-state"))]
fn calendar() -> Option<Calendar> { CALENDAR.with(std::cell::Cell::get) }

/// The dates SAM writes into sentences and reports ("02-Mar-26") read in this calendar from now on; None: as they are.
pub fn show_days_in(other: Option<Calendar>) {
    if other.is_some() { let _ = OWN_FROM.set(english); }
    #[cfg(not(any(test, feature = "test-state")))]
    { *CALENDAR.write().unwrap_or_else(PoisonError::into_inner) = other; }
    #[cfg(any(test, feature = "test-state"))]
    CALENDAR.with(|now| now.set(other));
    forget_sentences();
}

/// The sentences looked up before have dates in them as they were written then.
fn forget_sentences() {
    for words in READ.lock().unwrap_or_else(PoisonError::into_inner).values().copied().chain(OWN.get().copied().flatten()) {
        for known in words.known.lock().unwrap_or_else(PoisonError::into_inner).iter_mut() { known.clear(); }
    }
}

#[cfg(not(any(test, feature = "test-state")))]
static SIGNED: RwLock<Option<String>> = RwLock::new(None);
#[cfg(any(test, feature = "test-state"))]
thread_local! {
    static SIGNED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// What stands at the foot of every page SAM prints or writes from now on, beside its own words: "Made in class at Riverside College: Project
/// Planning". None: nothing, as everywhere but in a class.
pub fn sign_with(words: Option<String>) {
    #[cfg(not(any(test, feature = "test-state")))]
    { *SIGNED.write().unwrap_or_else(PoisonError::into_inner) = words; }
    #[cfg(any(test, feature = "test-state"))]
    SIGNED.with(|now| *now.borrow_mut() = words);
}

pub fn signature() -> Option<String> {
    #[cfg(not(any(test, feature = "test-state")))]
    { SIGNED.read().unwrap_or_else(PoisonError::into_inner).clone() }
    #[cfg(any(test, feature = "test-state"))]
    SIGNED.with(|now| now.borrow().clone())
}

/// A finished HTML page with the signature at its foot.
pub fn signed_html(page: String) -> String {
    let Some(words) = signature() else { return page };
    let line = format!("<p style=\"color:#5b6b78;font-size:11px\">{}</p></body>", words.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
    match page.rfind("</body>") { Some(at) => format!("{}{line}{}", &page[..at], &page[at + "</body>".len()..]), None => page }
}

/// Where people write the year first, what stands between the numbers of a date: "2027/03/02" in Japanese and Chinese, "2027-03-02" in
/// Korean ("02-3月-27" is no date there; 31 Dec 2026). The tables have it from sam_domain::user_preferences::year_first, the same.
fn year_first(code: &str) -> Option<&'static str> {
    match code { "ja" | "zh-CN" => Some("/"), "ko" => Some("-"), _ => None }
}

#[cfg(not(any(test, feature = "test-state")))]
static KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(any(test, feature = "test-state"))]
thread_local! {
    static KEPT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(not(any(test, feature = "test-state")))]
fn kept() -> bool { KEPT.load(std::sync::atomic::Ordering::Relaxed) }
#[cfg(any(test, feature = "test-state"))]
fn kept() -> bool { KEPT.with(std::cell::Cell::get) }

/// Somebody chose to have the day or the month first in a language that has the year first: SAM's dates stay "02-3月-27" there.
pub fn keep_days(on: bool) {
    #[cfg(not(any(test, feature = "test-state")))]
    KEPT.store(on, std::sync::atomic::Ordering::Relaxed);
    #[cfg(any(test, feature = "test-state"))]
    KEPT.with(|now| now.set(on));
    forget_sentences();
}

/// Year, month and day of a text that `is_day`; SAM writes two digits for the years 1970 to 2069.
fn day_parts(text: &str) -> Option<(i32, u32, u32)> {
    let number = |at: std::ops::Range<usize>| text[at].parse::<u32>().ok();
    let year = number(7..9)? as i32;
    Some((if year < 70 { 2000 + year } else { 1900 + year }, MONTHS.iter().position(|m| *m == &text[3..6])? as u32 + 1, number(0..2)?))
}

/// "02-Mar-26", "02-Mar-26 A", "02-Mar-26 17:00" where the year stands first: "2026/03/02 A".
fn year_first_day(text: &str) -> Option<String> {
    let between = year_first(spoken()).filter(|_| !kept() && is_day(text))?;
    let (year, month, day) = day_parts(text)?;
    Some(format!("{year}{between}{month:02}{between}{day:02}{}", &text[9..]))
}

/// A heading of more than one part where the year stands first: "March 2027" is "2027年3月", "01 Mar" is "3月1日", "Mon 01 Mar"
/// is "3月1日 (月)", "Monday 1 March 2027" is "2027年3月1日月曜日". None for everything else, and in every other language.
fn year_first_heading(text: &str) -> Option<String> {
    let korean = match spoken() { "ko" => true, code => { year_first(code)?; false } };
    let (mut weekday, mut day, mut month, mut year, mut whole) = (None, None, None, None, None);
    for (n, word) in text.split(' ').enumerate() {
        let digits = !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit());
        if n == 0 && WEEKDAYS.iter().any(|(short, long)| word == *short || word == *long) { weekday = Some(word); }
        else if digits && word.len() <= 2 && day.is_none() && month.is_none() && whole.is_none() { day = word.parse::<u32>().ok(); }
        else if digits && word.len() == 4 && month.is_some() && year.is_none() { year = Some(word); }
        else if month.is_none() && whole.is_none() && let Some(at) = MONTHS.iter().zip(LONG_MONTHS).position(|(short, long)| word == *short || word == long) { month = Some(at); }
        else if weekday.is_some() && n == 1 && word.len() == 9 && is_day(word) { whole = Some(year_first_day(word)?); }
        else { return None; }
    }
    let date = match (whole, month) {
        (Some(date), _) => date,
        // The month alone is said like every other word.
        (None, Some(_)) if year.is_none() && day.is_none() => return None,
        (None, Some(month)) => {
            let (after_year, before_day, after_day) = if korean { ("\u{b144} ", " ", "\u{c77c}") } else { ("\u{5e74}", "", "\u{65e5}") };
            let year = year.map_or_else(String::new, |year| format!("{year}{after_year}"));
            let day = day.map_or_else(String::new, |day| format!("{before_day}{day}{after_day}"));
            format!("{year}{}{day}", tr(MONTHS[month]))
        }
        _ => return None,
    };
    Some(match weekday {
        None => date,
        Some(short) if short.len() == 3 => format!("{date} ({})", tr(short)),
        Some(long) => format!("{date}{}{}", if korean { " " } else { "" }, tr(long)),
    })
}

/// Whether dates are shown in another calendar than the Gregorian one: the Persian one, the only other SAM has.
pub fn persian_days() -> bool { calendar().is_some() }

/// The English sentences as a language of their own, for English with another calendar: only so is it known which part of a sentence is
/// a date of SAM's and which a name a person typed. Taken from the texts of a packed language; the browser has none packed.
static OWN: OnceLock<Option<&'static Words>> = OnceLock::new();
/// Where they come from; known once another calendar was chosen. A program that never chooses one (the server) then does not carry the
/// thirteen languages in it, 8 MB, only because it writes sentences.
static OWN_FROM: OnceLock<fn() -> Option<&'static Words>> = OnceLock::new();

fn english() -> Option<&'static Words> {
    let any = LANGUAGES.iter().find(|l| !l.packed.is_empty())?.text();
    let own: String = any.replace("\r\n", "\n").split("\n\n").filter_map(|entry| entry.lines().find(|l| !l.starts_with("# name: ") && !l.is_empty())).map(|l| format!("{l}\n{l}\n\n")).collect();
    Some(&*Box::leak(Box::new(Words::from_text("en", &own))))
}

/// The words sentences are looked up in: the language's, or the English ones when only the dates change.
fn sayers() -> Option<&'static Words> {
    words().or_else(|| {
        calendar()?;
        *OWN.get_or_init(|| OWN_FROM.get().and_then(|from| from()))
    })
}

/// "02-Mar-26", "02-Mar-26 A", "2027-05-28 17:00" in the calendar chosen, what stands after the day kept. In the Gregorian calendar only
/// where the year stands first (`year_first_day`). None when it is no date or stays as it is.
fn in_calendar(text: &str) -> Option<String> {
    let Some(calendar) = calendar() else { return year_first_day(text) };
    let number = |at: std::ops::Range<usize>| text[at].parse::<u32>().ok();
    let (year, month, day, end) = if is_day(text) {
        let (year, month, day) = day_parts(text)?;
        (year, month, day, 9)
    } else if is_iso(text) {
        (number(0..4)? as i32, number(5..7)?, number(8..10)?, 10)
    } else {
        return None;
    };
    Some(calendar(year, month, day)? + &text[end..])
}

/// A text with places: what stands between them, and the translation as pieces and the number of the place after each.
struct Pattern { around: Vec<&'static str>, told: Vec<(&'static str, Option<usize>)>, says: usize }

/// The letters of its own a pattern needs before a variable is taken for that sentence: "{} of {}" would fit a project's name.
const ENOUGH: usize = 10;

struct Words {
    code: &'static str,
    exact: HashMap<&'static str, &'static str>,
    /// By the first word of what comes before the first place, so only a few are tried. "" holds those that begin with a place.
    patterns: HashMap<&'static str, Vec<Pattern>>,
    /// Sentences looked up before, because a window asks for the same ones many times a second.
    known: Mutex<[HashMap<String, Option<String>>; 2]>,
}

/// Phrases that stand inside a sentence of a report and are SAM's though they are short: nothing a person would call an activity.
const INSIDE: &[&str] = &["SAM's recalculation", "the file's own dates", "working days of the window's calendar", "Check Schedule Parameters",
    "Western European letters", "Arabic or Persian letters", "Cyrillic letters", "Turkish letters", "Central European letters", "Greek letters", "Hebrew letters", "Baltic letters", "Thai letters", "Simplified Chinese characters", "Traditional Chinese characters", "Japanese characters", "Korean characters"];

/// A message of more parts than this is a list, not sentences.
const MOST_PARTS: usize = 12;

/// How many sentences stay known. A window shows far fewer; a long list of messages starts again now and then.
const MOST_KNOWN: usize = 4096;

/// SAM speaks `code` from the next frame on; a code this build does not have means English.
pub fn speak(code: &str) {
    set(read(code));
}

fn read(code: &str) -> Option<&'static Words> {
    let language = LANGUAGES.iter().find(|l| l.code == code).copied().unwrap_or(ENGLISH);
    if !language.packed.is_empty() && !knows(language.code) { learn(language.code, &language.text()); }
    READ.lock().unwrap_or_else(PoisonError::into_inner).get(language.code).copied()
}

/// The languages read so far, each once and kept: a person tries one or two.
static READ: Mutex<BTreeMap<&'static str, &'static Words>> = Mutex::new(BTreeMap::new());

/// Whether SAM has the words of `code`. In the browser they come from the server first (`learn`); the desktop has them packed.
pub fn knows(code: &str) -> bool { READ.lock().unwrap_or_else(PoisonError::into_inner).contains_key(code) }

/// Takes in the file of a language, as it stands in `lang/`.
pub fn learn(code: &str, text: &str) {
    let Some(language) = LANGUAGES.iter().find(|l| l.code == code && **l != ENGLISH) else { return };
    let words = Box::leak(Box::new(Words::from_text(language.code, text)));
    READ.lock().unwrap_or_else(PoisonError::into_inner).insert(language.code, words);
}

impl Language {
    fn text(self) -> String {
        miniz_oxide::inflate::decompress_to_vec(self.packed).ok().and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default()
    }
}

/// The code of the language SAM speaks.
pub fn spoken() -> &'static str { words().map_or("en", |w| w.code) }

/// The language spoken is read from right to left.
pub fn from_the_right() -> bool { spoken() == "fa" }

/// What the `<html...>` of a page SAM writes says about its language: `lang="de"`, and that it starts at the right in Persian.
pub fn html_language() -> String { format!("lang=\"{}\"{}", spoken(), if from_the_right() { " dir=\"rtl\"" } else { "" }) }

/// The language of this build for a computer set to `locale` ("fr-CA", "pt_BR.UTF-8"): the same region first, then the same
/// language; English when there is none.
pub fn for_locale(locale: &str) -> Language {
    let locale = locale.split(['.', '@']).next().unwrap_or_default().replace('_', "-").to_lowercase();
    // Chinese says its script or its region: Hong Kong, Macau and Taiwan write the traditional one.
    let locale = match locale.as_str() {
        l if l.starts_with("zh-hant") || ["zh-tw", "zh-hk", "zh-mo"].contains(&l) => "zh-tw".to_owned(),
        l if l.starts_with("zh") => "zh-cn".to_owned(),
        l if l == "nb" || l.starts_with("nb-") || l == "nn" || l.starts_with("nn-") => "no".to_owned(),
        _ => locale,
    };
    let main = |code: &str| code.split('-').next().unwrap_or_default().to_lowercase();
    LANGUAGES.iter().find(|l| l.code.eq_ignore_ascii_case(&locale)).or_else(|| LANGUAGES.iter().find(|l| main(l.code) == main(&locale))).copied().unwrap_or(ENGLISH)
}

#[cfg(not(any(test, feature = "test-state")))]
fn asked(_: &str) {}
/// Tests only: every text that was looked up goes to the file SAM_LANG_ASKED names, a line each. A text on the screen that is not
/// in it never went through this lookup, so no language would change it (tools/lang.py missed).
#[cfg(any(test, feature = "test-state"))]
fn asked(text: &str) {
    use std::io::Write as _;
    static FILE: std::sync::LazyLock<Option<Mutex<(std::fs::File, std::collections::HashSet<String>)>>> =
        std::sync::LazyLock::new(|| Some(Mutex::new((std::fs::OpenOptions::new().create(true).append(true).open(std::env::var_os("SAM_LANG_ASKED")?).ok()?, Default::default()))));
    let Some(file) = FILE.as_ref() else { return };
    let (file, seen) = &mut *file.lock().unwrap_or_else(PoisonError::into_inner);
    if seen.insert(text.to_owned()) { let _ = file.write_all(format!("{text:?}\n").as_bytes()); }
}

/// `text` in the language SAM speaks. For a caption, a label or a sentence with nothing put in.
pub fn tr(text: &str) -> &str {
    asked(text);
    words().and_then(|w| w.exact.get(text).copied()).unwrap_or(text)
}

/// A column heading said on two lines when it has two words or more ("Original\nDuration"), cut at the space nearest its middle. A
/// heading that is on two lines already, or that a person wrote, is only looked up.
pub fn heading(text: &str) -> Cow<'_, str> {
    if !text.contains('\n') { return Cow::Borrowed(tr(text)); }
    let one = text.replace('\n', " ");
    let said = tr(&one);
    if said == one { return Cow::Borrowed(text); }
    let middle = said.len() / 2;
    match said.char_indices().filter(|(_, c)| *c == ' ').map(|(at, _)| at).min_by_key(|at| at.abs_diff(middle)) {
        Some(at) => Cow::Owned(format!("{}\n{}", &said[..at], &said[at + 1..])),
        None => Cow::Owned(said.to_owned()),
    }
}

/// A sentence just made with `format!`: what was put in comes back unchanged.
pub fn trs(text: String) -> String {
    asked(&text);
    match sayers().and_then(|w| w.say(&text, true)) { Some(said) => said, None => text }
}

/// A variable that holds SAM's own words: a caption, a message, a reason, an answer of the calculation or of a server.
pub fn told<'a>(text: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    let text = text.into();
    asked(&text);
    match sayers().and_then(|w| w.say(&text, false)) { Some(said) => Cow::Owned(said), None => text }
}

/// The caption of a button. One English word can be two things ("Finish" is a date and a button), and the button's word is the
/// one with an access key ("&Finish"), so that one is said, without its mark.
pub fn button(text: &str) -> Cow<'_, str> {
    match words().and_then(|w| w.exact.get(format!("&{text}").as_str()).copied()) {
        Some(said) => Cow::Owned(said.replacen('&', "", 1)),
        None => told(text),
    }
}

/// A choice of a list, or a value that is one of SAM's own words and may also be a name: only a whole text is said differently.
pub fn word<'a>(text: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    let text = text.into();
    let said = tr(&text);
    if said == text { text } else { Cow::Owned(said.to_owned()) }
}

/// The status line: whatever stands there is an answer of SAM's, so even a short sentence is known by its pattern ("Opened {}").
pub fn answer(text: &str) -> Cow<'_, str> {
    asked(text);
    sayers().and_then(|w| w.say(text, true)).map_or(Cow::Borrowed(text), Cow::Owned)
}

/// A cell that may be a date as files hold it ("2027-05-28 17:00"): in the calendar chosen. Everything else, and every date in the
/// Gregorian calendar, stays as it is.
pub fn stored(text: &str) -> Cow<'_, str> {
    if calendar().is_none() { return Cow::Borrowed(text); }
    in_calendar(text).map_or(Cow::Borrowed(text), Cow::Owned)
}

/// A value of SAM's with a date after it: "Mandatory Finish 28-May-27", "Start On or After 2027-05-28 17:00". The date's month is said too.
pub fn with_date(text: &str) -> Cow<'_, str> {
    let Some(w) = sayers() else { return Cow::Borrowed(text) };
    let begins = |at: &usize| text[*at..].starts_with(|c: char| c.is_ascii_digit()) && (is_day(&text[*at..]) || is_iso(&text[*at..]));
    if let Some(at) = text.match_indices(' ').map(|(at, _)| at + 1).find(begins)
        && let Some(said) = w.exact.get(&text[..at - 1])
    {
        return Cow::Owned(format!("{said} {}", day(text[at..].to_owned())));
    }
    w.say(text, true).map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Tests only: whether the language SAM speaks has words for this text, also when they are the English ones ("Total float").
#[cfg(any(test, feature = "test-state"))]
pub fn has(text: &str) -> bool {
    let prefix = text.match_indices(' ').map(|(at, _)| at).find(|at| is_day(&text[at + 1..]) || is_iso(&text[at + 1..])).map(|at| &text[..at]);
    words().is_none_or(|w| w.say(text, true).is_some() || prefix.is_some_and(|p| w.exact.contains_key(p)))
}

/// Month and weekday names, long and short, as they stand in a heading ("March 2026", "Mon 02"), in the order of the language.
pub fn dated(text: String) -> String { year_first_heading(&text).unwrap_or_else(|| month_names(text, false)) }

/// A date with the short month name ("02-Mar-26"). date_picker::parse_typed reads it back in the same language.
pub fn day(text: String) -> String { in_calendar(&text).or_else(|| year_first_heading(&text)).unwrap_or_else(|| month_names(text, true)) }

/// "May" is the one month whose short name is its whole name in English: elsewhere the short one is its first three letters.
pub fn short_may() -> String {
    let may = tr("May");
    if may.chars().any(|c| c.is_ascii_digit()) { may.to_owned() } else { may.chars().take(3).collect() }
}

fn month_names(text: String, short: bool) -> String {
    if words().is_none() { return text; }
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text.as_str();
    while let Some(at) = rest.find(|c: char| c.is_ascii_alphabetic()) {
        let end = rest[at..].find(|c: char| !c.is_ascii_alphabetic()).map_or(rest.len(), |n| at + n);
        out.push_str(&rest[..at]);
        let word = &rest[at..end];
        if short && word == "May" { out.push_str(&short_may()); } else { out.push_str(tr(word)); }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

impl Words {
    fn from_text(code: &'static str, text: &str) -> Self {
        let mut exact = HashMap::new();
        let mut patterns: HashMap<&'static str, Vec<Pattern>> = HashMap::new();
        for entry in text.replace("\r\n", "\n").split("\n\n") {
            let mut lines = entry.lines().filter(|line| !line.starts_with("# name: ") && !line.is_empty());
            let (Some(english), Some(told)) = (lines.next(), lines.next()) else { continue };
            let keep = |line: &str| -> &'static str { Box::leak(line.replace("\\n", "\n").into_boxed_str()) };
            let (english, told) = (keep(english), keep(told));
            if has_place(english) {
                let around: Vec<&'static str> = pieces(english).into_iter().map(|(piece, _)| piece).collect();
                let says = around.iter().flat_map(|p| p.chars()).filter(|c| c.is_alphabetic()).count();
                patterns.entry(first_word(around[0])).or_default().push(Pattern { around, told: pieces(told), says });
            } else {
                exact.insert(english, told);
            }
        }
        // The one that says most is tried first: "Saved {} rows of {}" before "Saved {}".
        for list in patterns.values_mut() { list.sort_by_key(|p| std::cmp::Reverse(p.says)); }
        Self { code, exact, patterns, known: Mutex::default() }
    }

    /// `made`: the sentence was just made with `format!`, so any pattern may be its own.
    fn say(&self, text: &str, made: bool) -> Option<String> {
        if let Some(told) = self.exact.get(text) { return Some((*told).to_owned()); }
        if let Some(said) = self.known.lock().unwrap_or_else(PoisonError::into_inner)[usize::from(made)].get(text) { return said.clone(); }
        // Several messages under each other are not one sentence with a long name at its end: only a text of several lines is tried whole.
        let several = text.contains('\n');
        let said = self.pattern(text, made)
.or_else(|| {
                if !several { return self.in_parts(text); }
                let lines: Vec<Option<String>> = text.split('\n').map(|line| self.say(line, made)).collect();
                lines.iter().any(Option::is_some).then(|| lines.into_iter().zip(text.split('\n')).map(|(said, line)| said.unwrap_or_else(|| line.to_owned())).collect::<Vec<_>>().join("\n"))
            });
        let known = &mut self.known.lock().unwrap_or_else(PoisonError::into_inner)[usize::from(made)];
        if known.len() >= MOST_KNOWN { known.clear(); }
        known.insert(text.to_owned(), said.clone());
        said
    }

    fn pattern(&self, text: &str, made: bool) -> Option<String> {
        let several = text.contains('\n');
        [first_word(text), ""].iter().filter_map(|word| self.patterns.get(word)).flatten().filter(|p| made || p.says >= ENOUGH)
.filter(|p| !several || p.around.iter().any(|piece| piece.contains('\n')))
.find_map(|p| p.apply(text, |value| self.sentence(value)))
    }

    /// Many messages are put together: a second sentence is added only when it applies ("Another program saved P-1. Reload to see the
    /// change."), and so is a remark ("; 3 read-only skipped", " (primary role)"). Each part is said by itself, as many together as one
    /// entry of the language has. A part nobody has words for stays as it is.
    fn in_parts(&self, text: &str) -> Option<String> {
        let parts = parts(text);
        if parts.len() > MOST_PARTS { return None; }
        let mut out = String::with_capacity(text.len() + 16);
        out.push_str(&text[..parts[0].0]);
        let (mut any, mut at) = (false, 0);
        while at < parts.len() {
            let told = (at + 1..=parts.len()).rev().find_map(|to| {
                let piece = &text[parts[at].0..parts[to - 1].1];
                if piece.is_empty() || piece.len() == text.len() { return None; }  // the whole text was looked up already
                self.exact.get(piece).map(|told| (*told).to_owned()).or_else(|| self.pattern(piece, false)).map(|said| (said, to))
            });
            any |= told.is_some();
            let (said, to) = told.unwrap_or_else(|| (text[parts[at].0..parts[at].1].to_owned(), at + 1));
            out.push_str(&said);
            // What stood between this part and the next one.
            let between = &text[parts[to - 1].1..parts.get(to).map_or(text.len(), |next| next.0)];
            out.push_str(if between == "; " && self.code == "fa" { "\u{61b} " } else { between });
            at = to;
        }
        any.then_some(out)
    }

    /// What stands in a place when it is a sentence of SAM's itself: "Could not save: the disk is full." A short one may be a name
    /// a person gave, so it stays.
    fn sentence(&self, value: &str) -> Option<String> {
        // "3 activities", "can edit": the small words SAM puts together with a name (tools/lang.py WORDS) are all in small letters.
        if value.bytes().all(|b| b.is_ascii_lowercase() || b == b' ') {
            let core = value.trim();
            return self.exact.get(core).filter(|_| !core.is_empty()).map(|told| value.replacen(core, told, 1));
        }
        if let Some(day) = in_calendar(value) { return Some(day); }
        if is_day(value) { return Some(self.day(value)); }
        if INSIDE.contains(&value) { return self.exact.get(value).map(|told| (*told).to_owned()); }
        // A part that is put on only when it applies brings its own beginning with it: " Reload to see the change.", "; 3 read-only
        // skipped", " (primary role)". A name does not begin like this, so a short one is said too.
        let part = value.trim_start_matches([' ', ';', ',', '.', ':', '|', '\u{b7}']);
        let core = part.trim_end();
        if core.is_empty() || part.len() == value.len() && core.split_whitespace().count() < 4 { return None; }
        let begin = value.len() - part.len();
        self.say(core, part.len() < value.len()).map(|said| format!("{}{said}{}", &value[..begin], &value[begin + core.len()..]))
    }

    /// "02-Mar-26" with this language's short name of the month.
    fn day(&self, text: &str) -> String {
        let month = &text[3..6];
        let said = self.exact.get(month).copied().unwrap_or(month);
        let said: String = if month == "May" && !said.chars().any(|c| c.is_ascii_digit()) { said.chars().take(3).collect() } else { said.to_owned() };
        format!("{}{said}{}", &text[..3], &text[6..])
    }
}

impl Pattern {
    fn apply(&self, text: &str, sentence: impl Fn(&str) -> Option<String>) -> Option<String> {
        let (first, rest) = self.around.split_first()?;
        let mut left = text.strip_prefix(first)?;
        let mut found = Vec::with_capacity(rest.len());
        for (n, piece) in rest.iter().enumerate() {
            // The last piece ends the sentence; one in between is the next place it stands.
            let at = if n + 1 == rest.len() { left.len().checked_sub(piece.len()).filter(|at| left.is_char_boundary(*at) && left[*at..] == **piece)? } else { left.find(piece)? };
            found.push(&left[..at]);
            left = &left[at + piece.len()..];
        }
        let mut said = String::with_capacity(text.len() + 16);
        for (piece, place) in &self.told {
            said.push_str(piece);
            if let Some(value) = place.and_then(|n| found.get(n)) { said.push_str(sentence(value).as_deref().unwrap_or(value)); }
        }
        Some(said)
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const LONG_MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS: [(&str, &str); 7] = [("Mon", "Monday"), ("Tue", "Tuesday"), ("Wed", "Wednesday"), ("Thu", "Thursday"), ("Fri", "Friday"), ("Sat", "Saturday"), ("Sun", "Sunday")];

/// A date as SAM's reports write it: "02-Mar-26", also with its hour and with the "A" of an actual date.
fn is_day(text: &str) -> bool {
    let b = text.as_bytes();
    let digits = |at: std::ops::Range<usize>| b[at].iter().all(u8::is_ascii_digit);
    if b.len() < 9 || !text.is_ascii() || b[2] != b'-' || b[6] != b'-' || !digits(0..2) || !digits(7..9) || !MONTHS.contains(&&text[3..6]) { return false; }
    let rest = text[9..].strip_suffix(" A").unwrap_or(&text[9..]).as_bytes();
    rest.is_empty() || rest.len() == 6 && rest[0] == b' ' && rest[3] == b':' && [1, 2, 4, 5].iter().all(|n| rest[*n].is_ascii_digit())
}

/// "2027-05-28", also with its hour, and as SAM says when a report was made: "2027-01-01 03:40 UTC".
fn is_iso(text: &str) -> bool {
    let b = text.as_bytes();
    let like = |shape: &[u8]| b.len() == shape.len() && b.iter().zip(shape).all(|(b, s)| if *s == b'0' { b.is_ascii_digit() } else { b == s });
    like(b"0000-00-00") || like(b"0000-00-00 00:00") || like(b"0000-00-00 00:00 UTC")
}

/// The parts of a message that is put together, each from where to where: its sentences, what stands between "; " and " \u{b7} ", and a
/// remark in brackets at its end.
fn parts(text: &str) -> Vec<(usize, usize)> {
    let (mut out, mut from) = (Vec::new(), text.len() - text.trim_start().len());
    let remark = text.ends_with(')').then(|| text.rfind(" (")).flatten();
    for (at, c) in text.char_indices() {
        let rest = &text[at + c.len_utf8()..];
        let (end, next) = match c {
            '.' | '!' | '?' if rest.starts_with(' ') && !rest.trim_start().starts_with(char::is_lowercase) => (at + 1, at + 2),
            ';' if rest.starts_with(' ') => (at, at + 2),
            ' ' if rest.starts_with("\u{b7} ") => (at, at + 4),
            ' ' if remark == Some(at) => (at, at + 1),
            _ => continue,
        };
        if end > from && !text[next..].trim().is_empty() {
            out.push((from, end));
            from = next + text[next..].len() - text[next..].trim_start().len();
        }
    }
    out.push((from, text.trim_end().len().max(from)));
    out
}

fn first_word(text: &str) -> &str {
    // Only a whole word counts: in "Row{}" the place may continue it.
    text.find(' ').map_or("", |at| &text[..at])
}

fn has_place(text: &str) -> bool { pieces(text).len() > 1 }

/// "Saved {} of {1}" as its pieces, each with the number of the place after it. Places are numbered as they come unless they
/// say their number, which a translation does when it needs another order.
fn pieces(text: &str) -> Vec<(&str, Option<usize>)> {
    let (mut out, mut start, mut from, mut next) = (Vec::new(), 0, 0, 0);
    while let Some(open) = text[from..].find('{').map(|at| from + at) {
        let Some(close) = text[open..].find('}').map(|at| open + at) else { break };
        let inside = &text[open + 1..close];
        if inside.is_empty() || inside.bytes().all(|b| b.is_ascii_digit()) {
            let number = inside.parse().unwrap_or(next);
            next += 1;
            out.push((&text[start..open], Some(number)));
            start = close + 1;
        }
        from = close + 1;
    }
    out.push((&text[start..], None));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn french() -> Words {
        Words::from_text("fr", "# name: Français\n\nFinish\nTerminer\n\nNot started\nNon commencée\n\nSaved {} rows of {}\n{1} : {0} lignes enregistrées\n\nSaved {}\nEnregistré : {}\n\n{} is {} now\n{} est maintenant {}\n\nLine one\\nLine two\nLigne une\\nLigne deux\n\nThe disk is full today\nLe disque est plein aujourd'hui\n\nCould not save: {}\nÉchec de l'enregistrement : {}\n\nactivities\nactivités\n\nMar\nmars\n\n{} {} have no dates\n{} {} sont sans dates\n\nNo translation yet\n")
    }

    #[test]
    fn a_text_is_its_own_key_and_a_missing_one_stays_english() {
        let w = french();
        assert_eq!(w.say("Finish", false).as_deref(), Some("Terminer"));
        assert_eq!(w.say("Line one\nLine two", false).as_deref(), Some("Ligne une\nLigne deux"));
        assert_eq!((w.say("No translation yet", true), w.say("Something else", true)), (None, None));
        assert_eq!((tr("Finish"), told("Saved 3 rows of X").as_ref(), spoken()), ("Finish", "Saved 3 rows of X", "en"), "English looks nothing up");
    }

    #[test]
    fn what_stands_in_the_places_comes_back_unchanged_and_in_the_order_of_the_language() {
        let w = french();
        assert_eq!(w.say("Saved 3 rows of Pont, phase 2", true).as_deref(), Some("Pont, phase 2 : 3 lignes enregistrées"));
        assert_eq!(w.say("Saved C:\\Work\\a.xer", true).as_deref(), Some("Enregistré : C:\\Work\\a.xer"), "the longer pattern does not fit, the shorter one does");
        assert_eq!(w.say("Finish is Finish now", true).as_deref(), Some("Finish est maintenant Finish"), "a name that is also a word of SAM's stays");
        assert_eq!(w.say("Could not save: The disk is full today", true).as_deref(), Some("Échec de l'enregistrement : Le disque est plein aujourd'hui"));
        assert_eq!(w.say("3 activities have no dates", true).as_deref(), Some("3 activités sont sans dates"));
        assert_eq!(w.say("Saved 02-Mar-26 A", true).as_deref(), Some("Enregistré : 02-mars-26 A"), "a date in a place has the language's month");
        assert_eq!(w.say("Saved Mar", true).as_deref(), Some("Enregistré : Mar"), "a name that is a month stays");
        assert_eq!(w.say("Saved 3 rows of Pont\nPont itself\nThe disk is full today", true).as_deref(), Some("Pont : 3 lignes enregistrées\nPont itself\nLe disque est plein aujourd'hui"), "a line at a time");
        assert_eq!(w.say("Finish is Finish now", false), None, "a name could read like this, so a variable is not taken for it");
        assert_eq!(w.say("Saved 3 rows of Pont, phase 2", true), w.say("Saved 3 rows of Pont, phase 2", true));
    }

    #[test]
    fn a_message_put_together_from_parts_is_said_part_by_part() {
        let w = Words::from_text("fr", "Another program saved {}\nUn autre programme a enregistré {}\n\nReload to see the change.\nRechargez pour voir la modification.\n\nPasted {} cell(s){}. Undo is available.\n{} cellule(s) collée(s){}. Annulation possible.\n\n{} read-only skipped\n{} en lecture seule ignorée(s)\n\n(primary role)\n(rôle principal)\n\nSchedule finished today\nCalcul terminé aujourd'hui\n\nNewer changes show later\nLa suite viendra plus tard\n\nOne thing. Two things.\nUne chose et deux.\n\nCould not save: {}\nÉchec de l'enregistrement : {}\n");
        let say = |text: &str| w.say(text, true).unwrap_or_else(|| format!("NOT SAID: {text}"));
        assert_eq!(say("Another program saved P-1. Reload to see the change."), "Un autre programme a enregistré P-1. Rechargez pour voir la modification.");
        assert_eq!(say("Pasted 4 cell(s); 3 read-only skipped. Undo is available."), "4 cellule(s) collée(s); 3 en lecture seule ignorée(s). Annulation possible.");
        assert_eq!(say("Pasted 4 cell(s). Undo is available."), "4 cellule(s) collée(s). Annulation possible.");
        assert_eq!(say("Engineer (primary role)"), "Engineer (rôle principal)");
        assert_eq!(say("Schedule finished today \u{b7} Newer changes show later"), "Calcul terminé aujourd'hui \u{b7} La suite viendra plus tard");
        assert_eq!(say("Bridge St. Mary was opened. One thing. Two things. Reload to see the change."), "Bridge St. Mary was opened. Une chose et deux. Rechargez pour voir la modification.", "the longest entry first, a part without words stays");
        assert_eq!(say("Could not save: no room. Reload to see the change."), "Échec de l'enregistrement : no room. Rechargez pour voir la modification.");
        assert_eq!(say("    Reload to see the change."), "    Rechargez pour voir la modification.");
        assert_eq!(w.say("St. Mary (north)", true), None);
        for text in ["", " ", ". ", "; ", "()", " ()", "a (b) c", "é. É", "· · ·", "A. "] { let _ = w.say(text, true); assert!(!parts(text).is_empty()); }
    }

    #[test]
    fn a_date_in_a_report_is_read_in_the_calendar_chosen_and_a_name_stays() {
        fn made_up(year: i32, month: u32, day: u32) -> Option<String> { (month != 12).then(|| format!("{}/{month:02}/{day:02}", year - 621)) }
        let w = french();
        let said = |text: &str| w.say(text, true).unwrap();
        assert_eq!((day("02-Mar-26 A".into()), said("Saved 02-Mar-26")), ("02-Mar-26 A".into(), "Enregistré : 02-mars-26".into()));
        show_days_in(Some(made_up));
        w.known.lock().unwrap().iter_mut().for_each(HashMap::clear); // `w` is not one of the languages read
        assert!(persian_days());
        assert_eq!((day("02-Mar-26 A".into()), day("02-Mar-26 08:00".into()), said("Saved 02-Mar-26")), ("1405/03/02 A".into(), "1405/03/02 08:00".into(), "Enregistré : 1405/03/02".into()));
        assert_eq!((day("1405/03/02".into()), day("02-Dec-26".into()), day("Mar".into())), ("1405/03/02".into(), "02-Dec-26".into(), "Mar".into()), "said once, or a day the calendar does not have, or no date");
        assert_eq!(said("Saved Update 02-Mar-26"), "Enregistré : Update 02-Mar-26", "a name with a date in it stays");
        assert_eq!((said("Saved 2026-03-02 17:00"), stored("2026-03-02").into_owned(), stored("Bridge").into_owned()), ("Enregistré : 1405/03/02 17:00".into(), "1405/03/02".into(), "Bridge".into()));
        assert_eq!(stored("2026-03-02 03:40 UTC"), "1405/03/02 03:40 UTC", "the moment a report was made");
        // English: the same, with the sentences known from a language that is packed.
        assert_eq!((trs("Data date 02-Mar-26".into()), with_date("Mandatory Finish 28-May-27").into_owned()), ("Data date 1405/03/02".into(), "Mandatory Finish 1406/05/28".into()));
        assert_eq!((tr("Finish"), spoken()), ("Finish", "en"));
        show_days_in(None);
        assert_eq!((trs("Data date 02-Mar-26".into()), day("02-Mar-26".into())), ("Data date 02-Mar-26".into(), "02-Mar-26".into()));
    }

    #[test]
    fn the_year_stands_first_where_people_write_it_so() {
        let own = |text: &str| dated(text.to_owned());
        for (code, date, month, short, weekday, long) in [
            ("ja", "2027/03/01", "2027\u{5e74}3\u{6708}", "3\u{6708}1\u{65e5}", "3\u{6708}1\u{65e5} (\u{6708})", "2027\u{5e74}3\u{6708}1\u{65e5}\u{6708}\u{66dc}\u{65e5}"),
            ("zh-CN", "2027/03/01", "2027\u{5e74}3\u{6708}", "3\u{6708}1\u{65e5}", "3\u{6708}1\u{65e5} (\u{5468}\u{4e00})", "2027\u{5e74}3\u{6708}1\u{65e5}\u{661f}\u{671f}\u{4e00}"),
            ("ko", "2027-03-01", "2027\u{b144} 3\u{c6d4}", "3\u{c6d4} 1\u{c77c}", "3\u{c6d4} 1\u{c77c} (\u{c6d4})", "2027\u{b144} 3\u{c6d4} 1\u{c77c} \u{c6d4}\u{c694}\u{c77c}"),
        ] {
            speak(code);
            assert_eq!((own("March 2027"), day("Mar 2027".into()), day("01 Mar".into())), (month.into(), month.into(), short.into()), "{code}");
            assert_eq!((own("Mon 01 Mar"), own("Monday 1 March 2027")), (weekday.into(), long.into()), "{code}");
            assert_eq!((day("01-Mar-27".into()), day("01-Mar-27 08:00".into()), day("01-Mar-27 A".into())), (date.into(), format!("{date} 08:00"), format!("{date} A")), "{code}");
            assert!(day("Mon 01-Mar-27".into()).starts_with(&format!("{date} (")), "{code}");
            assert!(trs("Data date 01-Mar-27".into()).contains(date), "{code}: {}", trs("Data date 01-Mar-27".into()));
            // A month alone, a year alone, a quarter and what is no date are as in every language; a stored cell stays.
            assert_eq!((own("March"), own("2027"), own("Q1 2027"), own("Bridge 2027")), (tr("March").into(), "2027".into(), "Q1 2027".into(), "Bridge 2027".into()), "{code}");
            assert_eq!((stored("2027-03-01 08:00"), stored("01-Mar-27"), persian_days()), ("2027-03-01 08:00".into(), "01-Mar-27".into(), false), "{code}");
            // Chosen otherwise: as they come, with the month's name.
            keep_days(true);
            assert_eq!(day("01-Mar-27".into()), format!("01-{}-27", tr("Mar")), "{code}");
            keep_days(false);
        }
        speak("de");
        assert_eq!((own("March 2027"), day("01 Mar".into()), day("01-Mar-27".into())), (format!("{} 2027", tr("March")), format!("01 {}", tr("Mar")), format!("01-{}-27", tr("Mar"))));
        speak("en");
        assert_eq!((own("March 2027"), day("01-Mar-27".into())), ("March 2027".into(), "01-Mar-27".into()));
    }

    #[test]
    fn a_computer_gets_its_own_language_or_english() {
        for (locale, code) in [("en-CA", "en"), ("xx-YY", "en"), ("", "en")] { assert_eq!(for_locale(locale).code, code, "{locale}"); }
        for language in LANGUAGES { assert_eq!(for_locale(language.code), *language); }
    }

    /// 31 Dec 2026: these stood in English in the French browser version, because they begin with a quotation mark, a place or a small letter.
    #[test]
    fn a_refusal_is_said_in_every_language_whatever_it_begins_with() {
        for language in LANGUAGES.iter().filter(|l| l.code != ENGLISH.code) {
            let w = read(language.code).expect("the language reads");
            for (text, kept) in [("\"a30\" is not a duration: type a number, then a unit such as d or h.", "a30"), ("\"x\" is not a date: choose one in the calendar, or type YYYY-MM-DD HH:MM.", "x"),
                ("its remaining working time after the Data Date is 90 minutes, not whole hours; enter its progress by hand.", "90"), ("Bids.zip: the archive holds more than 500 files. Unpack it and choose the folder.", "Bids.zip")] {
                let said = w.say(text, false).unwrap_or_else(|| panic!("{}: {text}", language.code));
                assert!(said != text && said.contains(kept), "{}: {said}", language.code);
            }
        }
    }

    #[test]
    fn every_language_reads_and_keeps_the_places_of_every_text() {
        for language in LANGUAGES {
            for entry in language.text().replace("\r\n", "\n").split("\n\n") {
                let lines: Vec<&str> = entry.lines().filter(|l| !l.starts_with("# name: ") && !l.is_empty()).collect();
                let [english, told] = lines[..] else { continue };
                let places = |s: &str| { let mut n: Vec<_> = pieces(s).into_iter().filter_map(|(_, p)| p).collect(); n.sort_unstable(); n };
                assert_eq!(places(english), places(told), "{}: {english}", language.code);
            }
        }
    }
}
