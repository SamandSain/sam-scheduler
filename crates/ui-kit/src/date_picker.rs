//! The one date (and date and time) field every SAM dialog uses, working as the 25.12 release's date edits do, step for step,
//! 25.12-finperiods-* and 25.12-status-*):
//!
//! - The box shows the date in the user's Dates preferences (User Preferences > Dates: order, month names, 2- or
//!   4-digit year, leading zeros, separator, 12 hour / 24 hour / Do not show time, minutes; the standard default look is
//!   dd-Mon-yy) and takes typing: SAM's stored forms or the user's own format. A two-digit year is 20yy, as the standard behaviour reads it
//!   (29, 50, 99 and 00 give 2029, 2050, 2099 and 2000).
//! - Its button (the standard "..." button, drawn with SAM's calendar icon) opens the standard calendar window (TfrmCalendarPopup), a
//!   modal window: "<", the month title, ">"; the week's day names; six rows holding the shown month's days only; the
//!   selected day boxed. "<" and ">" move a month, keeping the day. The title switches to the month chooser (the year
//!   between "<" and ">", January to December, the shown month greyed); a month returns to its days. A day click only
//!   selects it. "Hour:" (the time in the user's clock, with up and down) appears where the field has a time and the
//!   preferences show times. Select writes the date and closes; Cancel or Escape closes with no change.
//! - A date-range box (the standard TCCalendarDateRangeDBEdit: the Time Scale's start and finish) opens a menu instead: PS,
//!   PF, DD, CD, CW, CM and Custom Date..., which opens the calendar window.
//!
//! The dialog keeps its stored text (YYYY-MM-DD, YYYY-MM-DD HH:MM or the XML form): only the box shows the user's
//! format. Text that is not a date (a relative date such as DD-2w, or a mistake) is passed on as typed, so the
//! dialog's own check accepts or refuses it as before.
use crate::lang::{told, tr, trs};
use crate::shown_calendar;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use eframe::egui::{self, Color32, CornerRadius, Key, Rect, Sense, Stroke, StrokeKind, Vec2};
use sam_domain::user_preferences::{DateOrder, DateParts, Dates, format_date};

use crate::theme::{BLUE, BLUE_SELECT, BLUE_SELECT_EDGE, BLUE_TINT, BORDER, INK};

/// What the field stores, and whether it has a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `YYYY-MM-DD`.
    Date,
    /// `YYYY-MM-DD HH:MM`, SAM's project dates.
    DateTime,
    /// `YYYY-MM-DDTHH:MM:SS`, the XML exchange forms.
    XmlDateTime,
    /// `YYYY-MM-DD HH:MM:SS`, the write time of a reviewed database change.
    DateTimeSeconds,
    /// `YYYY-MM-DD`, or `YYYY-MM-DD HH:MM` when a time is typed: filter values on date columns, where a date alone
    /// means the whole day. The calendar picks the day alone.
    DateOptionalTime,
}

impl Kind {
    /// The field always carries a time (the calendar window shows Hour; a typed date takes a time).
    pub fn has_time(self) -> bool {
        matches!(self, Kind::DateTime | Kind::XmlDateTime | Kind::DateTimeSeconds)
    }
    /// The box shows the stored time when there is one (and the preferences show times).
    fn shows_time(self) -> bool {
        !matches!(self, Kind::Date)
    }
    /// The stored text for a picked or typed date.
    pub fn store(self, at: NaiveDateTime) -> String {
        match self {
            Kind::Date | Kind::DateOptionalTime => at.format("%Y-%m-%d").to_string(),
            Kind::DateTime => at.format("%Y-%m-%d %H:%M").to_string(),
            Kind::XmlDateTime => at.format("%Y-%m-%dT%H:%M:%S").to_string(),
            Kind::DateTimeSeconds => at.format("%Y-%m-%d %H:%M:%S").to_string(),
        }
    }
}

/// A stored value read back: the date and, when it has one, the time. Accepts every stored shape SAM writes.
pub fn read_stored(text: &str) -> Option<(NaiveDate, Option<NaiveTime>)> {
    let text = text.trim();
    for pattern in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"] {
        if let Ok(at) = NaiveDateTime::parse_from_str(text, pattern) {
            return Some((at.date(), Some(at.time())));
        }
    }
    (text.len() == 10).then(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()).flatten().map(|d| (d, None))
}

const MONTH_NAMES: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
/// The month chooser's buttons, as captions them.
const MONTH_BUTTONS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The calendar window's day names from Sunday, as the standard behaviour writes them ("Thr" for Thursday).
fn compat_day_name(day: chrono::Weekday) -> &'static str {
    match day {
        chrono::Weekday::Sun => "Sun",
        chrono::Weekday::Mon => "Mon",
        chrono::Weekday::Tue => "Tue",
        chrono::Weekday::Wed => "Wed",
        chrono::Weekday::Thu => "Thr",
        chrono::Weekday::Fri => "Fri",
        chrono::Weekday::Sat => "Sat",
    }
}

/// A month written as a name: three letters or more of it (Nov, Sept, November), any case, in the language SAM speaks or in English.
fn month_of(word: &str) -> Option<u32> {
    let word = word.to_lowercase();
    if crate::lang::spoken() != crate::lang::ENGLISH.code {
        let own = |i: usize| {
            let short = if i == 4 { crate::lang::short_may() } else { crate::lang::tr(MONTH_BUTTONS[i]).to_owned() };
            short.trim_end_matches('.').to_lowercase() == word || word.chars().count() >= 3 && crate::lang::tr(MONTH_NAMES[i]).to_lowercase().starts_with(&word)
        };
        if let Some(i) = (0..12).find(|&i| own(i)) { return Some(i as u32 + 1); }
    }
    if word.len() < 3 {
        return None;
    }
    MONTH_NAMES.iter().position(|m| m.to_ascii_lowercase().starts_with(&word)).map(|i| i as u32 + 1)
}

/// A typed year: one or two digits are 20yy, as the 25.12 release reads them (1-Jan-29, -30, -49, -50, -99 and -00 became
/// 2029, 2030, 2049, 2050, 2099 and 2000); three or four digits are taken as written.
fn full_year(digits: &str) -> Option<i32> {
    let n: i32 = digits.parse().ok()?;
    Some(if digits.len() <= 2 { 2000 + n } else { n })
}

/// What the user typed, read as a date and an optional time: SAM's stored forms first, then the user's own date
/// order with any of the separators the standard behaviour offers (- /. space), month names or numbers, 1- to 4-digit years (no year
/// is this year) and a time of `H`, `H:MM` or `H:MM:SS` with an optional AM/PM.
pub fn parse_typed(text: &str, order: DateOrder, today: NaiveDate) -> Option<(NaiveDate, Option<NaiveTime>)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    // Persian and Arabic digits are digits too.
    let digits: String = text.chars().map(|c| match c { '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8), '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8), c => c }).collect();
    let text = digits.as_str();
    // 1405-10-06 is a Persian date where those are shown, not a day of the Middle Ages.
    if let Some(found) = read_stored(text).filter(|(day, _)| !shown_calendar::is_persian() || day.year() >= FIRST_GREGORIAN) {
        return Some(found);
    }
    // Split the date from the time: the time starts at the first token holding a colon, or AM/PM.
    let lower = text.to_lowercase();
    let (meridiem, body) = if let Some(rest) = lower.strip_suffix("am") {
        (Some(false), rest.trim_end().to_owned())
    } else if let Some(rest) = lower.strip_suffix("pm") {
        (Some(true), rest.trim_end().to_owned())
    } else {
        (None, lower.clone())
    };
    let tokens: Vec<&str> = body.split(|c: char| c.is_whitespace() || matches!(c, '-' | '/' | '.' | ',')).filter(|t| !t.is_empty()).collect();
    let time_at = tokens.iter().position(|t| t.contains(':'));
    let (date_tokens, time_tokens) = match time_at {
        Some(i) => (&tokens[..i], &tokens[i..]),
        // " 8 pm": a fourth number before AM/PM is the hour.
        None if meridiem.is_some() && tokens.len() == 4 => (&tokens[..3], &tokens[3..]),
        None => (&tokens[..], &[][..]),
    };
    let date = read_date(date_tokens, order, today)?;
    let time = match time_tokens {
        [] if meridiem.is_none() => None,
        [] => return None,
        [one] => Some(read_time(one, meridiem)?),
        _ => return None,
    };
    Some((date, time))
}

/// A day typed without a date box: 12-May-27, 12/05/2027, 2027-05-12, the day before the month unless the preferences say otherwise.
pub fn typed_day(text: &str) -> Option<NaiveDate> {
    let order = crate::rate_display::date_format().map_or(DateOrder::DayMonthYear, |dates| dates.order);
    parse_typed(text, order, local_now().date()).map(|(day, _)| day)
}

fn read_date(tokens: &[&str], order: DateOrder, today: NaiveDate) -> Option<NaiveDate> {
    if !(2..=3).contains(&tokens.len()) || tokens.iter().any(|t| !t.chars().all(char::is_alphanumeric)) {
        return None;
    }
    let named = tokens.iter().position(|t| t.chars().any(char::is_alphabetic));
    let (day, month): (Option<&str>, Option<u32>);
    let mut year: Option<&str> = None;
    // Where Persian dates are shown, a Gregorian month's name still means the Gregorian calendar.
    let mut persian = shown_calendar::is_persian();
    if let Some(i) = named {
        month = Some(match persian_month_of(tokens[i]).filter(|_| persian) {
            Some(month) => month,
            None => { persian = false; month_of(tokens[i])? }
        });
        let rest: Vec<&str> = tokens.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, t)| *t).collect();
        if rest.iter().any(|t| !t.chars().all(|c| c.is_ascii_digit())) {
            return None;
        }
        match (rest.as_slice(), order) {
            ([d], _) => day = Some(*d),
            // where the year usually comes first: four digits are the year.
            ([d, y], _) if y.len() == 4 => (day, year) = (Some(*d), Some(*y)),
            ([y, d], DateOrder::YearMonthDay) => (year, day) = (Some(*y), Some(*d)),
            ([a, b], _) if a.len() == 4 => (year, day) = (Some(*a), Some(*b)),
            ([d, y], _) => (day, year) = (Some(*d), Some(*y)),
            _ => return None,
        }
    } else {
        if tokens.iter().any(|t| !t.chars().all(|c| c.is_ascii_digit())) {
            return None;
        }
        let m = |t: &str| t.parse::<u32>().ok();
        match (tokens, order) {
            // A 4-digit first number is a year whatever the order (2026/11/21).
            ([y, mo, d], _) if y.len() == 4 => (year, month, day) = (Some(*y), m(mo), Some(*d)),
            ([d, mo, y], DateOrder::DayMonthYear) => (day, month, year) = (Some(*d), m(mo), Some(*y)),
            ([mo, d, y], DateOrder::MonthDayYear) => (day, month, year) = (Some(*d), m(mo), Some(*y)),
            ([y, mo, d], DateOrder::YearMonthDay) => (day, month, year) = (Some(*d), m(mo), Some(*y)),
            ([d, mo], DateOrder::DayMonthYear) => (day, month) = (Some(*d), m(mo)),
            ([mo, d], _) => (day, month) = (Some(*d), m(mo)),
            _ => return None,
        }
    }
    let (month, day): (u32, u32) = (month?, day?.parse().ok()?);
    if persian {
        let year = match year {
            Some(y) if y.len() <= 2 => 1400 + y.parse::<i32>().ok()?,
            Some(y) => y.parse().ok()?,
            None => shown_calendar::parts(today).0,
        };
        // A year no Persian schedule holds is a Gregorian one (11/21/2026).
        return if year < FIRST_GREGORIAN { sam_domain::persian::day(year, month, day) } else { NaiveDate::from_ymd_opt(year, month, day) };
    }
    let year = match year {
        Some(y) => full_year(y)?,
        None => today.year(),
    };
    NaiveDate::from_ymd_opt(year, month, day)
}
/// Years from here on are Gregorian where Persian dates are shown: 1800 of the one calendar is far from any 1800 of the other.
const FIRST_GREGORIAN: i32 = 1800;
/// A Persian month's name: three letters or more of it, in the language SAM speaks or in Latin letters.
fn persian_month_of(word: &str) -> Option<u32> {
    use sam_domain::persian::{MONTHS, SHORT};
    let word = word.to_lowercase();
    if word.chars().count() < 2 { return None; }
    (0..12).find(|&i| {
        let own = crate::lang::tr(MONTHS[i]).to_lowercase();
        own == word || word.chars().count() >= 3 && (own.starts_with(&word) || MONTHS[i].to_lowercase().starts_with(&word) || SHORT[i].to_lowercase() == word)
    }).map(|i| i as u32 + 1)
}

fn read_time(token: &str, meridiem: Option<bool>) -> Option<NaiveTime> {
    let mut parts = token.split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next().map_or(Some(0), |m| m.parse().ok())?;
    let second: u32 = parts.next().map_or(Some(0), |s| s.parse().ok())?;
    if parts.next().is_some() {
        return None;
    }
    let hour = match meridiem {
        None => hour,
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(pm) => hour % 12 + if pm { 12 } else { 0 },
    };
    NaiveTime::from_hms_opt(hour, minute, second)
}

/// The text the box shows for a stored value: the user's Dates format when the preferences are loaded and the value
/// is a date; otherwise the stored text itself (until preferences load, SAM shows dates as stored).
pub fn shown(value: &str, kind: Kind, dates: Option<&Dates>) -> String {
    let (Some(dates), Some((date, time))) = (dates, read_stored(value)) else { return value.to_owned() };
    let with_time = kind.shows_time() && time.is_some();
    let time = time.unwrap_or_default();
    let parts = DateParts { year: date.year(), month: date.month(), day: date.day(), hour: time.hour(), minute: time.minute() };
    format_date(parts, dates, with_time).map(crate::lang::day).unwrap_or_else(|_| value.to_owned())
}

/// The time in the calendar window's Hour field as expected: "08:00 AM" at 12 hours, "08:00" at 24 (minutes only
/// when the preferences show them).
pub fn hour_text(time: NaiveTime, dates: Option<&Dates>) -> String {
    let twelve = dates.is_some_and(|d| !d.clock_24_hour);
    let minutes = dates.is_none_or(|d| d.show_minutes);
    let hour = if twelve { if time.hour() % 12 == 0 { 12 } else { time.hour() % 12 } } else { time.hour() };
    let mut text = format!("{hour:02}");
    if minutes {
        text.push_str(&format!(":{:02}", time.minute()));
    }
    if twelve {
        text.push_str(if time.hour() < 12 { " AM" } else { " PM" });
    }
    text
}

/// The Hour field's typed text read back ("8", "08:30", "8:30 pm").
pub fn read_hour(text: &str) -> Option<NaiveTime> {
    let lower = text.trim().to_ascii_lowercase();
    let (meridiem, body) = match (lower.strip_suffix("am"), lower.strip_suffix("pm")) {
        (Some(rest), _) => (Some(false), rest.trim().to_owned()),
        (_, Some(rest)) => (Some(true), rest.trim().to_owned()),
        _ => (None, lower.clone()),
    };
    read_time(&body, meridiem)
}

/// The pattern the empty box shows: the user's format in words ("DD-Mon-YY HH:MM").
pub fn pattern(kind: Kind, dates: Option<&Dates>) -> String {
    let Some(d) = dates else {
        return if kind.has_time() { "YYYY-MM-DD HH:MM".into() } else { "YYYY-MM-DD".into() };
    };
    let day = if d.leading_zeros { "DD" } else { "D" };
    let month = if d.month_names { "Mon" } else if d.leading_zeros { "MM" } else { "M" };
    let year = if d.year_digits == 2 { "YY" } else { "YYYY" };
    let pieces = match d.order {
        DateOrder::DayMonthYear => [day, month, year],
        DateOrder::MonthDayYear => [month, day, year],
        DateOrder::YearMonthDay => [year, month, day],
    };
    let mut text = pieces.join(&d.separator);
    if kind.has_time() && d.show_time {
        text.push(' ');
        text.push_str(if d.leading_zeros { "HH" } else { "H" });
        if d.show_minutes {
            text.push_str(":MM");
        }
        if !d.clock_24_hour {
            text.push_str(" AM");
        }
    }
    text
}

/// The stored value for typed text. A date keeps the field's earlier time when none is typed (then the caller's
/// default time, then midnight); text that is not a date is passed on as typed.
pub fn stored_for_typed(text: &str, kind: Kind, previous: &str, default_time: Option<NaiveTime>, order: DateOrder, today: NaiveDate) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    match parse_typed(text, order, today) {
        // A filter date keeps a time only when one is typed.
        Some((date, Some(time))) if kind == Kind::DateOptionalTime => Kind::DateTime.store(date.and_time(time)),
        Some((date, time)) => {
            let time = time.or_else(|| read_stored(previous).and_then(|(_, t)| t)).or(default_time).unwrap_or_default();
            kind.store(date.and_time(time))
        }
        None => text.to_owned(),
    }
}

/// `date` moved by whole months, the day kept or cut to the month's last day (the standard behaviour keeps the boxed day when "<" or ">"
/// moves the month: 15 April to 15 March).
pub fn add_months(date: NaiveDate, months: i32) -> NaiveDate {
    shown_calendar::add_months(date, months).unwrap_or(date)
}

/// The 42 cells of the calendar window: the shown month's days in their weekday columns from `week_start`, the
/// cells before and after them empty (the standard behaviour shows no other month's days).
pub fn month_page(month: NaiveDate, week_start: chrono::Weekday) -> [Option<NaiveDate>; 42] {
    let first = shown_calendar::month_start(month);
    let next = add_months(first, 1);
    let lead = ((first.weekday().num_days_from_sunday() + 7 - week_start.num_days_from_sunday()) % 7) as i64;
    std::array::from_fn(|i| {
        let day = first + Duration::days(i as i64 - lead);
        (first <= day && day < next).then_some(day)
    })
}

/// Where a key moves the selected day: arrows a day or a week, Page Up / Page Down a month, with Ctrl (or Shift) a
/// year, Home and End the month's first and last day. (the standard keys in the window are not recorded; Escape is.)
pub fn moved(cursor: NaiveDate, key: Key, modifiers: egui::Modifiers) -> Option<NaiveDate> {
    let years = modifiers.ctrl || modifiers.shift || modifiers.command;
    Some(match key {
        Key::ArrowLeft => cursor - Duration::days(1),
        Key::ArrowRight => cursor + Duration::days(1),
        Key::ArrowUp => cursor - Duration::days(7),
        Key::ArrowDown => cursor + Duration::days(7),
        Key::PageUp => add_months(cursor, if years { -12 } else { -1 }),
        Key::PageDown => add_months(cursor, if years { 12 } else { 1 }),
        Key::Home => shown_calendar::month_start(cursor),
        Key::End => add_months(shown_calendar::month_start(cursor), 1) - Duration::days(1),
        _ => return None,
    })
}

pub fn chrono_weekday(day: sam_domain::admin_preferences::Weekday) -> chrono::Weekday {
    use sam_domain::admin_preferences::Weekday as W;
    match day {
        W::Sunday => chrono::Weekday::Sun,
        W::Monday => chrono::Weekday::Mon,
        W::Tuesday => chrono::Weekday::Tue,
        W::Wednesday => chrono::Weekday::Wed,
        W::Thursday => chrono::Weekday::Thu,
        W::Friday => chrono::Weekday::Fri,
        W::Saturday => chrono::Weekday::Sat,
    }
}

/// A day's accessible name in the calendar window: "Saturday".
pub fn day_name(day: NaiveDate) -> String {
    let (year, month, d) = shown_calendar::parts(day);
    crate::lang::dated(format!("{} {d} {} {year}", day.format("%A"), shown_calendar::month_name(month, true)))
}

// ---- the clock ----

/// In the browser the page's own clock gives the local time directly (no offset to ask a child process for).
#[cfg(target_arch = "wasm32")]
mod clock {
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

    pub fn local_now() -> NaiveDateTime {
        let now = js_sys::Date::new_0();
        let date = NaiveDate::from_ymd_opt(now.get_full_year() as i32, now.get_month() + 1, now.get_date());
        let time = NaiveTime::from_hms_opt(now.get_hours(), now.get_minutes(), now.get_seconds());
        match (date, time) {
            (Some(date), Some(time)) => NaiveDateTime::new(date, time),
            _ => NaiveDateTime::default(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod clock {
    use chrono::{Duration, NaiveDateTime};
    use std::sync::OnceLock;

    static OFFSET_MINUTES: OnceLock<i64> = OnceLock::new();
    #[cfg(not(any(test, feature = "test-state")))]
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn utc_now() -> NaiveDateTime {
        let secs = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        chrono::DateTime::from_timestamp(secs as i64, 0).map(|t| t.naive_utc()).unwrap_or_default()
    }

    /// This computer's local time. The date library is built without a clock and the crate forbids unsafe code, so the
    /// local offset is read once, in the background, through a hidden PowerShell child; until it arrives (and in
    /// tests) the time is UTC.
    pub fn local_now() -> NaiveDateTime {
        if let Some(offset) = OFFSET_MINUTES.get() {
            return utc_now() + Duration::minutes(*offset);
        }
        #[cfg(not(any(test, feature = "test-state")))]
        if !ASKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let _ = std::thread::Builder::new().name("sam-local-offset".into()).spawn(|| {
                #[cfg(not(windows))]
                {
                    // `date +%z` prints +hhmm or -hhmm.
                    let minutes = std::process::Command::new("date").arg("+%z").output().ok().and_then(|o| {
                        let text = String::from_utf8_lossy(&o.stdout).trim().to_owned();
                        let (sign, digits) = (if text.starts_with('-') { -1 } else { 1 }, text.trim_start_matches(['+', '-']));
                        if digits.len() != 4 { return None; }
                        Some(sign * (digits[..2].parse::<i64>().ok()? * 60 + digits[2..].parse::<i64>().ok()?))
                    });
                    let _ = OFFSET_MINUTES.set(minutes.unwrap_or(0));
                }
                #[cfg(windows)]
                {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let minutes = std::process::Command::new("powershell.exe")
.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command",
                        "[Console]::Out.Write([int][TimeZoneInfo]::Local.GetUtcOffset([DateTime]::Now).TotalMinutes)"])
.creation_flags(CREATE_NO_WINDOW)
.output()
.ok()
.and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<i64>().ok());
                let _ = OFFSET_MINUTES.set(minutes.unwrap_or(0));
                }
            });
        }
        utc_now()
    }
}

/// Today on this computer's clock (the Time Scale's CD, CW and CM; an empty date's calendar window).
pub fn local_today() -> NaiveDate {
    clock::local_now().date()
}

/// Now on this computer's clock (a saved top-down estimate's date).
pub fn local_now() -> NaiveDateTime {
    clock::local_now()
}

const TODAY_KEY: &str = "sam-date-picker-today";

/// Fix "today" for this context (headless tests and renders), so the calendar opens on the same day every run.
#[cfg(any(test, feature = "test-state"))]
pub fn set_today(ctx: &egui::Context, now: NaiveDateTime) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TODAY_KEY), now));
}

fn now(ctx: &egui::Context) -> NaiveDateTime {
    ctx.data(|d| d.get_temp::<NaiveDateTime>(egui::Id::unique(TODAY_KEY))).unwrap_or_else(clock::local_now)
}

// ---- the widget ----

/// The text being typed, kept while the box has the focus so the box does not reformat under the cursor.
#[derive(Clone, Default)]
struct Typing {
    text: String,
    /// The stored value this typing last wrote; another change to the value (the calendar, the dialog) ends it.
    wrote: String,
}

/// Which page the calendar window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// The shown month's days.
    Days,
    /// The month chooser: the year and its twelve months.
    Months,
}

/// The open calendar window: the shown month, the selected (boxed) day, the Hour field and the page.
#[derive(Clone)]
struct Page {
    month: NaiveDate,
    selected: NaiveDate,
    time: NaiveTime,
    mode: Mode,
    /// The year the month chooser shows.
    year: i32,
    /// The Hour field's text while it is being typed in.
    hour_typing: Option<String>,
    /// The first frame: the day grid takes the keyboard.
    focus: bool,
}

impl Page {
    fn open(day: NaiveDate, time: NaiveTime) -> Self {
        Page { month: shown_calendar::month_start(day), selected: day, time, mode: Mode::Days, year: shown_calendar::parts(day).0, hour_typing: None, focus: true }
    }
    /// "<" and ">" on the day page: a month, the boxed day kept (cut to the month's last day).
    fn step_month(&mut self, months: i32) {
        self.selected = add_months(self.selected, months);
        self.month = shown_calendar::month_start(self.selected);
    }
    /// A month chosen on the month chooser: back to its days, the boxed day kept.
    fn choose_month(&mut self, month0: u32) {
        let (year, month, _) = shown_calendar::parts(self.selected);
        let shift = (self.year - year) * 12 + month0 as i32 + 1 - month as i32;
        self.step_month(shift);
        self.mode = Mode::Days;
    }
}

/// One date field. `ui.add(DateEdit::new(&mut value, Kind::DateTime).name("Actual Start"))` returns the text box's
/// response, so `labelled_by`, hover hints and `changed` (true when the stored value changes, typed or picked) work
/// as they did on the text box it replaces.
pub struct DateEdit<'a> {
    value: &'a mut String,
    kind: Kind,
    name: Option<String>,
    width: Option<f32>,
    hint: Option<String>,
    open_on: Option<String>,
    default_time: Option<NaiveTime>,
    text_color: Option<Color32>,
    format: Option<(Option<Dates>, chrono::Weekday)>,
    relative: bool,
    read_only: bool,
}

impl<'a> DateEdit<'a> {
    pub fn new(value: &'a mut String, kind: Kind) -> Self {
        Self { value, kind, name: None, width: None, hint: None, open_on: None, default_time: None, text_color: None, format: None, relative: false, read_only: false }
    }
    /// A date the standard behaviour shows but will not take now (Actual Finish before the activity finishes, a constraint date with no
    /// constraint): The standard TCCalendarDBEdit stays an enabled box that takes no typing, and its "..." button is greyed
    ///. The box is drawn greyed and reported read only.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
    /// The field's accessible name (its caption); the button and the calendar window are named after it.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
    /// The text box's width (the width the dialog's text box had); the button sits after it.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    /// Words for the empty box, replacing the user's date pattern (for example "blank clears").
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    /// The day (stored form) the calendar window opens on when the field is empty, as the standard behaviour opens Expected Finish on the
    /// activity's early finish and Must Finish By on the project's finish. Without it the window opens on today.
    pub fn open_on(mut self, stored: impl Into<String>) -> Self {
        self.open_on = Some(stored.into());
        self
    }
    /// The time a date typed or selected without one takes when the field had none (a start's 08:00).
    pub fn default_time(mut self, hour: u32, minute: u32) -> Self {
        self.default_time = NaiveTime::from_hms_opt(hour, minute, 0);
        self
    }
    pub fn text_color(mut self, color: Color32) -> Self {
        self.text_color = Some(color);
        self
    }
    /// A date-range box (the standard TCCalendarDateRangeDBEdit, the Time Scale's start and finish): the button opens the
    /// menu of relative dates (PS, PF, DD, CD, CW, CM) and Custom Date..., which opens the calendar window.
    pub fn relative_dates(mut self) -> Self {
        self.relative = true;
        self
    }
    /// Fixed Dates format and week start instead of the signed-in user's (headless tests and renders).
    #[cfg(any(test, feature = "test-state"))]
    pub fn format(mut self, dates: Option<Dates>, week_start: chrono::Weekday) -> Self {
        self.format = Some((dates, week_start));
        self
    }
}

/// A captioned date field: the caption, then the field named and labelled by it (the date form of
/// dialogs::text_field). Returns the field's response.
pub fn field(ui: &mut egui::Ui, caption: &str, value: &mut String, kind: Kind) -> egui::Response {
    let label = ui.label(told(caption));
    ui.add(DateEdit::new(value, kind).name(caption)).labelled_by(label.id)
}

/// What the calendar window did this frame.
enum Outcome {
    None,
    Select(NaiveDateTime),
    Cancel,
}

/// A calendar-window button in SAM's look: white, blue-tint hover, and the given accessible name.
fn window_button(ui: &mut egui::Ui, size: Vec2, text: &str, name: &str, enabled: bool) -> egui::Response {
    let response = ui.add_enabled(enabled, egui::Button::new(told(text)).min_size(size));
    if name != text { response.accessible_name(told(name)) } else { response }
}

#[allow(clippy::too_many_arguments)]
fn calendar_window(ui: &mut egui::Ui, page: &mut Page, kind: Kind, dates: Option<&Dates>, week_start: chrono::Weekday, grid_id: egui::Id, hour_id: egui::Id) -> Outcome {
    let mut outcome = Outcome::None;
    let cell = Vec2::new(36., 30.);
    let width = cell.x * 7.;
    ui.set_width(width);
    ui.spacing_mut().item_spacing = Vec2::new(0., 6.);
    // "<", the title, ">": a month on the day page, a year on the month chooser. The title switches to the chooser.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let arrow = Vec2::new(40., 26.);
        let (back, ahead) = if page.mode == Mode::Days { ("Previous month", "Next month") } else { ("Previous year", "Next year") };
        if window_button(ui, arrow, "<", back, true).clicked() {
            match page.mode {
                Mode::Days => page.step_month(-1),
                Mode::Months => page.year -= 1,
            }
        }
        let title = match page.mode {
            Mode::Days => crate::lang::dated({ let (year, month, _) = shown_calendar::parts(page.month); format!("{} {year}", shown_calendar::month_name(month, true)) }),
            Mode::Months => page.year.to_string(),
        };
        let title_button = ui.add(egui::Button::new(egui::RichText::new(told(&title)).font(crate::theme::semibold(crate::theme::BODY))).min_size(Vec2::new(width - 2. * arrow.x - 8., arrow.y)));
        if title_button.clicked() && page.mode == Mode::Days {
            page.mode = Mode::Months;
            page.year = shown_calendar::parts(page.month).0;
        }
        if window_button(ui, arrow, ">", ahead, true).clicked() {
            match page.mode {
                Mode::Days => page.step_month(1),
                Mode::Months => page.year += 1,
            }
        }
    });
    match page.mode {
        Mode::Days => {
            // The day names, as heads its columns.
            let (heads, _) = ui.allocate_exact_size(Vec2::new(width, 24.), Sense::hover());
            let mut day = week_start;
            for i in 0..7 {
                let rect = Rect::from_min_size(heads.min + Vec2::new(cell.x * i as f32, 0.), Vec2::new(cell.x, 24.)).shrink2(Vec2::new(1., 0.));
                ui.painter().rect_filled(rect, CornerRadius::same(3), crate::theme::HEAD);
                let text = crate::lang::tr(compat_day_name(day));
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, crate::theme::semibold(crate::theme::SMALL), INK);
                let head = ui.interact(rect, grid_id.with(("head", i)), Sense::hover());
                head.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, told(text)));
                day = day.succ();
            }
            // Six rows of the month's days; a click only selects (boxes) a day.
            let (grid, _) = ui.allocate_exact_size(Vec2::new(width, cell.y * 6.), Sense::hover());
            let grid_response = ui.interact(grid, grid_id, Sense::click());
            grid_response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Grid, true, tr("Days")));
            let just_opened = page.focus;
            if just_opened {
                ui.memory_mut(|m| m.request_focus(grid_id));
                page.focus = false;
            }
            if !just_opened && grid_response.has_focus() {
                ui.memory_mut(|m| m.set_focus_lock_filter(grid_id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: false }));
                let pressed: Vec<(Key, egui::Modifiers)> = ui.input(|i| {
                    i.events.iter().filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                        _ => None,
                    }).collect()
                });
                for (key, modifiers) in pressed {
                    if let Some(next) = moved(page.selected, key, modifiers) {
                        page.selected = next;
                        page.month = shown_calendar::month_start(next);
                    }
                }
            }
            for (i, cell_day) in month_page(page.month, week_start).iter().enumerate() {
                let rect = Rect::from_min_size(grid.min + Vec2::new(cell.x * (i % 7) as f32, cell.y * (i / 7) as f32), cell).shrink(1.);
                let painter = ui.painter();
                painter.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1., crate::theme::GRID_LINE), StrokeKind::Inside);
                let Some(day) = cell_day else { continue };
                let response = ui.interact(rect, grid_id.with(i), Sense::click());
                let name = day_name(*day);
                let selected = *day == page.selected;
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name));
                let painter = ui.painter();
                if response.hovered() {
                    painter.rect_filled(rect, CornerRadius::same(3), BLUE_TINT);
                }
                if selected {
                    painter.rect_filled(rect, CornerRadius::same(3), BLUE_SELECT);
                    painter.rect_stroke(rect, CornerRadius::same(3), Stroke::new(2., BLUE), StrokeKind::Inside);
                }
                let font = if selected { crate::theme::semibold(crate::theme::SMALL) } else { crate::theme::font(crate::theme::SMALL) };
                painter.text(rect.left_top() + Vec2::new(5., 4.), egui::Align2::LEFT_TOP, shown_calendar::parts(*day).2.to_string(), font, INK);
                if response.clicked() {
                    page.selected = *day;
                }
            }
        }
        Mode::Months => {
            // Twelve months, three to a row; the shown month is greyed. A month returns to its days.
            let size = Vec2::new(width / 3. - 4., 50.);
            for row in 0..4u32 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    for col in 0..3u32 {
                        let month0 = row * 3 + col;
                        let (year, month, _) = shown_calendar::parts(page.month);
                        let shown = page.year == year && month0 + 1 == month;
                        // Persian months have no usual short form: their buttons carry the whole name.
                        if ui.add_enabled(!shown, egui::Button::new(crate::lang::tr(shown_calendar::month_name(month0 + 1, shown_calendar::is_persian()))).min_size(size)).clicked() {
                            page.choose_month(month0);
                        }
                    }
                });
            }
        }
    }
    // Hour, where the field has a time and the preferences show times: the time in the user's clock, up and down an
    // hour, typing allowed. Laid out left to right with fixed widths at the window's right edge, as the standard behaviour places it (a
    // right-to-left layout here would take the window's whole height).
    let hour_shown = kind.has_time() && dates.is_none_or(|d| d.show_time);
    if hour_shown {
        ui.add_space(crate::layout::SP_XS);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let (label_width, field_width, spin_width) = (40., 100., 20.);
            ui.add_space((width - label_width - field_width - spin_width - 8.).max(0.));
            let (label_rect, _) = ui.allocate_exact_size(Vec2::new(label_width, 24.), Sense::hover());
            ui.painter().text(label_rect.right_center(), egui::Align2::RIGHT_CENTER, tr("Hour:"), crate::theme::font(crate::theme::BODY), INK);
            let hour_label = ui.interact(label_rect, hour_id.with("label"), Sense::hover());
            hour_label.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, tr("Hour:")));
            let mut text = page.hour_typing.clone().unwrap_or_else(|| hour_text(page.time, dates));
            let edit = ui.add_sized([field_width, 24.], egui::TextEdit::singleline(&mut text).id(hour_id)).accessible_name(tr("Hour"));
            if edit.changed() {
                if let Some(time) = read_hour(&text) {
                    page.time = time;
                }
                page.hour_typing = Some(text);
            }
            if edit.lost_focus() {
                page.hour_typing = None;
            }
            // Up and down, painted (no glyphs needed), one hour each.
            let (spin, _) = ui.allocate_exact_size(Vec2::new(spin_width, 24.), Sense::hover());
            for (up, half) in [(true, Rect::from_min_max(spin.min, egui::pos2(spin.max.x, spin.center().y))), (false, Rect::from_min_max(egui::pos2(spin.min.x, spin.center().y), spin.max))] {
                let name = if up { "Hour up" } else { "Hour down" };
                let response = ui.interact(half, hour_id.with(name), Sense::click());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                let fill = if response.hovered() { BLUE_TINT } else { crate::theme::CANVAS };
                ui.painter().rect(half.shrink(0.5), CornerRadius::same(2), fill, Stroke::new(1., BORDER), StrokeKind::Inside);
                let c = half.center();
                let (tip, base) = if up { (c.y - 2.5, c.y + 2.5) } else { (c.y + 2.5, c.y - 2.5) };
                ui.painter().add(egui::Shape::convex_polygon(vec![egui::pos2(c.x, tip), egui::pos2(c.x + 4., base), egui::pos2(c.x - 4., base)], INK, Stroke::NONE));
                if response.clicked() {
                    page.time = page.time + Duration::hours(if up { 1 } else { -1 });
                    page.hour_typing = None;
                }
            }
        });
    }
    // Select writes and closes; Cancel closes with no change. Left to right, at the window's right edge.
    ui.add_space(crate::layout::SP_XS);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        let size = Vec2::new(96., 28.);
        ui.add_space((width - 2. * size.x - 8.).max(0.));
        let select = crate::theme::primary_button("Select").min_size(size);
        if ui.add(select).clicked() {
            outcome = Outcome::Select(page.selected.and_time(page.time));
        }
        if ui.add(crate::kit::cmd("Cancel").min_size(size)).clicked() {
            outcome = Outcome::Cancel;
        }
    });
    outcome
}

impl egui::Widget for DateEdit<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let DateEdit { value, kind, name, width, hint, open_on, default_time, text_color, format, relative, read_only } = self;
        // Inside a loop, the caller's push_id keeps each field's id apart, as it does for the text box this replaces.
        let base = ui.next_auto_id().with("sam-date");
        let (text_id, window_id, grid_id, hour_id) = (base.with("text"), base.with("calendar"), base.with("days"), base.with("hour"));
        let page_key = window_id.with("page");
        // 22.12 and 25.12, Activity Status Start).
        let mode_key = window_id.with("mode");
        let (dates, week_start) = format.unwrap_or_else(|| (crate::rate_display::date_format(), chrono_weekday(crate::rate_display::first_day_of_week())));
        let order = dates.as_ref().map_or(DateOrder::YearMonthDay, |d| d.order);
        let now = now(ui.ctx());
        let today = now.date();
        let height = ui.spacing().interact_size.y;
        let text_width = width.unwrap_or(if kind.shows_time() { 146. } else { 100. });
        let button_width = height;
        let button_name = name.as_deref().map_or_else(|| "Calendar".to_owned(), |n| format!("{n} calendar"));
        let window_name = name.as_deref().map_or_else(|| "Calendar".to_owned(), |n| format!("Calendar for {n}"));
        let open = ui.data(|d| d.get_temp::<Page>(page_key)).is_some();

        // The box shows what is being typed while it has the focus; otherwise the stored value in the user's format.
        let focused = ui.memory(|m| m.has_focus(text_id));
        let typing = ui.data(|d| d.get_temp::<Typing>(base)).filter(|t| focused && t.wrote == *value);
        let mut text = typing.as_ref().map_or_else(|| shown(value, kind, dates.as_ref()), |t| t.text.clone());
        let hint = hint.unwrap_or_else(|| pattern(kind, dates.as_ref()));

        let (mut response, button) = ui
.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                let mut edit = egui::TextEdit::singleline(&mut text).id(text_id).hint_text(told(hint));
                if let Some(color) = text_color {
                    edit = edit.text_color(color);
                }
                if read_only {
                    edit = edit.interactive(false).background_color(crate::theme::PANEL);
                }
                let response = ui.add_sized([text_width, height], edit);
                if read_only {
                    crate::compat_fields::mark_read_only(ui, &response);
                }
                // A read-only date's button is greyed (the standard "..." beside a date it will not take).
                let (rect, button) = ui
.add_enabled_ui(!read_only, |ui| ui.allocate_exact_size(Vec2::new(button_width, height), Sense::click()))
.inner;
                let enabled = ui.is_enabled() && !read_only;
                let fill = if !enabled { ui.visuals().widgets.noninteractive.weak_bg_fill } else if open { BLUE_SELECT } else if button.hovered() { BLUE_TINT } else { crate::theme::CANVAS };
                let stroke = if button.hovered() || open { BLUE_SELECT_EDGE } else { BORDER };
                ui.painter().rect(rect, CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 }, fill, Stroke::new(1., stroke), StrokeKind::Inside);
                crate::icons::paint(ui.painter(), rect.shrink(4.), crate::icons::IconId::Calendar, enabled);
                button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &button_name));
                (response, button)
            })
.inner;
        if let Some(name) = &name {
            response = response.accessible_name(told(name.clone()));
        }

        // Typing: every change reaches the stored value at once (the dialog's Apply/OK reads it as before). A range box
        // takes the relative dates in capitals as expected.
        let mut typing = typing;
        if response.changed() {
            let token = text.trim().to_ascii_uppercase();
            *value = if relative && sam_domain::layouts::TIMESCALE_TOKENS.iter().any(|(t, _)| *t == token) {
                token
            } else {
                stored_for_typed(&text, kind, value, default_time, order, today)
            };
            typing = Some(Typing { text: text.clone(), wrote: value.clone() });
        }
        if response.lost_focus() {
            typing = None;
        }
        ui.data_mut(|d| match &typing {
            Some(t) => {
                d.insert_temp(base, t.clone());
            }
            None => d.remove::<Typing>(base),
        });

        // The window opens on the box's date (typed or stored); an empty box on the field's default, else today at
        // the field's time or the current time.
        let open_window = |ui: &mut egui::Ui, value: &str| {
            let current = parse_typed(&text, order, today).or_else(|| read_stored(value));
            let (day, time) = match current {
                Some((d, t)) => (d, t.or(default_time).unwrap_or_default()),
                None => match open_on.as_deref().and_then(read_stored) {
                    Some((d, t)) => (d, t.or(default_time).unwrap_or_default()),
                    None => (today, default_time.unwrap_or_else(|| NaiveTime::from_hms_opt(now.hour(), 0, 0).unwrap_or_default())),
                },
            };
            let mut page = Page::open(day, time);
            page.mode = ui.data(|d| d.get_temp::<Mode>(mode_key)).unwrap_or(Mode::Days);
            ui.data_mut(|d| d.insert_temp(page_key, page));
        };
        // The button (or Alt+Down / F4 in the box, SAM's keyboard way to it) opens the window, or a range box's menu.
        let keys = response.has_focus()
            && ui.input(|i| {
                i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key { key: Key::ArrowDown, pressed: true, modifiers, .. } if modifiers.alt)
                        || matches!(e, egui::Event::Key { key: Key::F4, pressed: true, .. })
                })
            });
        let pressed = (button.clicked() || keys) && ui.is_enabled() && !read_only && !open;
        if relative {
            let command = if button.clicked() {
                Some(egui::SetOpenCommand::Toggle)
            } else if keys {
                Some(egui::SetOpenCommand::Bool(true))
            } else {
                None
            };
            let menu = egui::Popup::menu(&button).open_memory(command).accessible_name(trs(format!("{button_name} menu")));
            let mut chosen: Option<String> = None;
            let mut custom = false;
            menu.show(|ui| {
                for (token, words) in sam_domain::layouts::TIMESCALE_TOKENS {
                    if ui.button(format!("{token} - {words}")).clicked() {
                        chosen = Some(token.to_owned());
                    }
                }
                if ui.add(crate::kit::cmd("Custom Date...")).clicked() {
                    custom = true;
                }
            });
            if let Some(token) = chosen {
                *value = token;
                response.mark_changed();
            }
            if custom {
                open_window(ui, value.as_str());
            }
        } else if pressed {
            open_window(ui, value.as_str());
        }

        // The calendar window: modal, as the standard is (a click elsewhere does nothing; Escape is Cancel).
        if let Some(mut page) = ui.data(|d| d.get_temp::<Page>(page_key)) {
            let pos = egui::pos2(response.rect.left(), button.rect.bottom() + 2.);
            let area = egui::Area::new(window_id)
.kind(egui::UiKind::Modal)
.sense(Sense::hover())
.order(egui::Order::Foreground)
.interactable(true)
.fixed_pos(pos)
.constrain(true);
            let frame = egui::Frame::window(ui.style())
.fill(crate::theme::CANVAS)
.stroke(Stroke::new(1., BORDER))
.corner_radius(CornerRadius::same(8))
.inner_margin(egui::Margin::same(10));
            let shown_window = egui::Modal::new(window_id).area(area).backdrop_color(Color32::TRANSPARENT).frame(frame).show(ui.ctx(), |ui| {
                ui.scope(|ui| {
                    let out = calendar_window(ui, &mut page, kind, dates.as_ref(), week_start, grid_id, hour_id);
                    (out, ui.min_rect())
                })
.inner
            });
            shown_window.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Dialog, true, &window_name));
            let (outcome, _) = shown_window.inner;
            let escape = shown_window.is_top_modal && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
            let hour_editing = ui.memory(|m| m.has_focus(hour_id));
            let enter = shown_window.is_top_modal && !hour_editing && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            let outcome = match outcome {
                Outcome::None if escape => Outcome::Cancel,
                Outcome::None if enter && page.mode == Mode::Days => Outcome::Select(page.selected.and_time(page.time)),
                other => other,
            };
            match outcome {
                Outcome::None => {
                    ui.data_mut(|d| d.insert_temp(page_key, page));
                }
                Outcome::Cancel => {
                    ui.data_mut(|d| {
                        d.remove::<Page>(page_key);
                        d.insert_temp(mode_key, page.mode);
                    });
                    ui.memory_mut(|m| m.request_focus(text_id));
                }
                Outcome::Select(at) => {
                    *value = kind.store(at);
                    ui.data_mut(|d| {
                        d.remove::<Page>(page_key);
                        d.insert_temp(mode_key, page.mode);
                        d.remove::<Typing>(base);
                    });
                    ui.memory_mut(|m| m.request_focus(text_id));
                    response.mark_changed();
                }
            }
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::user_preferences::Settings;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }
    fn at(h: u32, m: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, 0)
    }
    fn today() -> NaiveDate {
        day(2026, 11, 21)
    }

    #[test]
    fn a_date_shown_in_a_language_is_read_back_in_it_and_in_english() {
        let dates = Dates { month_names: true, ..Settings::default().dates };
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        for language in crate::lang::LANGUAGES {
            crate::lang::speak(language.code);
            for month in 1..=12 {
                let day = NaiveDate::from_ymd_opt(2027, month, 9).unwrap();
                let text = shown(&day.format("%Y-%m-%d").to_string(), Kind::Date, Some(&dates));
                assert_eq!(parse_typed(&text, dates.order, today).map(|d| d.0), Some(day), "{}: {text}", language.code);
                let english = day.format("%d-%b-%y").to_string();
                assert_eq!(parse_typed(&english, dates.order, today).map(|d| d.0), Some(day), "{}: {english}", language.code);
            }
        }
        crate::lang::speak("en");
    }

    #[test]
    fn typing_reads_the_stored_forms_and_the_users_own_order() {
        let t = today();
        assert_eq!(parse_typed("2026-11-21 08:00", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), at(8, 0))));
        assert_eq!(parse_typed("2026-11-21", DateOrder::MonthDayYear, t), Some((day(2026, 11, 21), None)));
        assert_eq!(parse_typed("2026-11-21T17:30:00", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), at(17, 30))));
        // The standard default look: day, month name, two-digit year.
        assert_eq!(parse_typed("21-Nov-26", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), None)));
        assert_eq!(parse_typed("21-nov-2026 08:00", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), at(8, 0))));
        assert_eq!(parse_typed("15-Apr-2027 08:00 AM", DateOrder::DayMonthYear, t), Some((day(2027, 4, 15), at(8, 0))));
        assert_eq!(parse_typed("21 November 2026", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), None)));
        assert_eq!(parse_typed("Nov 21 2026 3:30 PM", DateOrder::MonthDayYear, t), Some((day(2026, 11, 21), at(15, 30))));
        // Numbers follow the user's order, with any of the standard separators.
        assert_eq!(parse_typed("11/21/26", DateOrder::MonthDayYear, t), Some((day(2026, 11, 21), None)));
        assert_eq!(parse_typed("21.11.2026 8:00", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), at(8, 0))));
        assert_eq!(parse_typed("2026/11/21", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), None)), "a 4-digit first number is the year");
        assert_eq!(parse_typed("26/11/21", DateOrder::YearMonthDay, t), Some((day(2026, 11, 21), None)));
        assert_eq!(parse_typed("3/4", DateOrder::DayMonthYear, t), Some((day(2026, 4, 3), None)), "no year is this year");
        assert_eq!(parse_typed("12:00 AM", DateOrder::DayMonthYear, t), None, "a time alone is not a date");
        assert_eq!(parse_typed("21-Nov-26 12 AM", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), at(0, 0))));
        assert_eq!(parse_typed("21-Nov-26 12:15 PM", DateOrder::DayMonthYear, t), Some((day(2026, 11, 21), at(12, 15))));
        // Not dates: passed on as typed so the dialog's own check answers.
        for text in ["31-Feb-2026", "DD-2w", "PS", "2026-13-01", "21-Nov-26 25:00", "21-Nov-26 13:00 PM", "hello", ""] {
            assert_eq!(parse_typed(text, DateOrder::DayMonthYear, t), None, "{text}");
        }
    }

    #[test]
    fn two_digit_years_are_20yy_as_compat_reads_them() {
        // The 25.12 release, Financial Periods: 1-Jan-29, -30, -49, -50, -99 and -00 became 2029, 2030, 2049, 2050, 2099, 2000.
        let t = today();
        for (typed, year) in [("1-Jan-29", 2029), ("1-Jan-30", 2030), ("1-Jan-49", 2049), ("1-Jan-50", 2050), ("1-Jan-99", 2099), ("1-Jan-00", 2000)] {
            assert_eq!(parse_typed(typed, DateOrder::DayMonthYear, t), Some((day(year, 1, 1), None)), "{typed}");
        }
        assert_eq!(full_year("5"), Some(2005));
        assert_eq!(full_year("1999"), Some(1999));
        assert_eq!(full_year("950"), Some(950));
    }

    #[test]
    fn the_box_shows_the_users_format_and_stores_sams_form() {
        let mut dates = Settings::default().dates;
        // Until preferences load, the stored text shows as it is.
        assert_eq!(shown("2026-11-21 08:00", Kind::DateTime, None), "2026-11-21 08:00");
        // The standard factory look is dd-Mon-yy with Do not show time; 24 hour shows times; 4-digit year gives dd-Mon-yyyy.
        assert_eq!(shown("2026-11-21", Kind::Date, Some(&dates)), "21-Nov-26");
        assert_eq!(shown("2026-11-21 08:00", Kind::DateTime, Some(&dates)), "21-Nov-26");
        assert_eq!(pattern(Kind::DateTime, Some(&dates)), "DD-Mon-YY");
        dates.show_time = true;
        assert_eq!(shown("2026-11-21 08:00", Kind::DateTime, Some(&dates)), "21-Nov-26 08:00");
        dates.year_digits = 4;
        assert_eq!(shown("2026-11-21 08:00", Kind::DateTime, Some(&dates)), "21-Nov-2026 08:00");
        assert_eq!(shown("2026-11-21 08:00", Kind::Date, Some(&dates)), "21-Nov-2026", "a date field shows no time");
        dates.clock_24_hour = false;
        assert_eq!(shown("2027-04-15 08:00", Kind::DateTime, Some(&dates)), "15-Apr-2027 08:00 AM", "The standard behaviour, Activity Status at 12 hours");
        dates.show_time = false;
        assert_eq!(shown("2027-04-15 08:00", Kind::DateTime, Some(&dates)), "15-Apr-2027", "Do not show time");
        assert_eq!(pattern(Kind::DateTime, Some(&dates)), "DD-Mon-YYYY");
        dates.show_time = true;
        assert_eq!(shown("DD-2w", Kind::DateTime, Some(&dates)), "DD-2w");
        dates.order = DateOrder::MonthDayYear;
        dates.month_names = false;
        dates.separator = "/".into();
        dates.year_digits = 2;
        assert_eq!(shown("2026-11-21 15:30", Kind::DateTime, Some(&dates)), "11/21/26 03:30 PM");
        assert_eq!(pattern(Kind::DateTime, Some(&dates)), "MM/DD/YY HH:MM AM");
        assert_eq!(pattern(Kind::Date, None), "YYYY-MM-DD");
        // What the user's own format shows reads back to the same stored value.
        let t = today();
        let text = shown("2026-11-21 15:30", Kind::DateTime, Some(&dates));
        assert_eq!(stored_for_typed(&text, Kind::DateTime, "", None, dates.order, t), "2026-11-21 15:30");
        // A date without a time keeps the field's time, then the caller's default, then midnight.
        assert_eq!(stored_for_typed("11/24/26", Kind::DateTime, "2026-11-02 17:00", at(8, 0), dates.order, t), "2026-11-24 17:00");
        assert_eq!(stored_for_typed("11/24/26", Kind::DateTime, "", at(8, 0), dates.order, t), "2026-11-24 08:00");
        assert_eq!(stored_for_typed("11/24/26", Kind::DateTime, "", None, dates.order, t), "2026-11-24 00:00");
        assert_eq!(stored_for_typed("11/24/26 9:15", Kind::Date, "", None, dates.order, t), "2026-11-24");
        assert_eq!(stored_for_typed("11/24/26 9:15", Kind::XmlDateTime, "", None, dates.order, t), "2026-11-24T09:15:00");
        assert_eq!(stored_for_typed("DD-2w", Kind::DateTime, "2026-11-02 17:00", None, dates.order, t), "DD-2w");
        assert_eq!(stored_for_typed("   ", Kind::DateTime, "2026-11-02 17:00", None, dates.order, t), "");
        // A filter date keeps a time only when one is typed, and shows it back.
        assert_eq!(stored_for_typed("11/24/26", Kind::DateOptionalTime, "2026-11-02 17:00", None, dates.order, t), "2026-11-24");
        assert_eq!(stored_for_typed("11/24/26 5 PM", Kind::DateOptionalTime, "", None, dates.order, t), "2026-11-24 17:00");
        assert_eq!(shown("2026-11-24 17:00", Kind::DateOptionalTime, Some(&dates)), "11/24/26 05:00 PM");
        assert_eq!(shown("2026-11-24", Kind::DateOptionalTime, Some(&dates)), "11/24/26");
    }

    #[test]
    fn the_hour_field_shows_and_reads_the_users_clock() {
        let mut dates = Settings::default().dates;
        dates.show_time = true;
        let eight = NaiveTime::from_hms_opt(8, 0, 0).unwrap();
        assert_eq!(hour_text(eight, Some(&dates)), "08:00");
        dates.clock_24_hour = false;
        assert_eq!(hour_text(eight, Some(&dates)), "08:00 AM", "The standard behaviour, Activity Status at 12 hours");
        assert_eq!(hour_text(NaiveTime::from_hms_opt(0, 30, 0).unwrap(), Some(&dates)), "12:30 AM");
        assert_eq!(hour_text(NaiveTime::from_hms_opt(13, 5, 0).unwrap(), Some(&dates)), "01:05 PM");
        dates.show_minutes = false;
        assert_eq!(hour_text(eight, Some(&dates)), "08 AM");
        assert_eq!(read_hour("08:00 AM"), at(8, 0));
        assert_eq!(read_hour("1:05 pm"), at(13, 5));
        assert_eq!(read_hour("17:30"), at(17, 30));
        assert_eq!(read_hour("9"), at(9, 0));
        assert_eq!(read_hour("13 PM"), None);
    }

    #[test]
    fn the_calendar_page_holds_only_the_months_days() {
        // December 2026 begins on a Tuesday: two empty cells, then 1 to 31, then empty cells (the standard behaviour shows no other month).
        let page = month_page(day(2026, 12, 18), chrono::Weekday::Sun);
        assert_eq!(&page[..2], &[None, None]);
        assert_eq!(page[2], Some(day(2026, 12, 1)));
        assert_eq!(page[32], Some(day(2026, 12, 31)));
        assert!(page[33..].iter().all(Option::is_none));
        assert_eq!(page.iter().flatten().count(), 31);
        let monday = month_page(day(2026, 11, 1), chrono::Weekday::Mon);
        assert_eq!(monday[6], Some(day(2026, 11, 1)), "1 November 2026 is a Sunday, the last column from Monday");
        // "<" and ">" keep the boxed day: 15 April to 15 March; 31 January to 28 February.
        let mut p = Page::open(day(2027, 4, 15), NaiveTime::MIN);
        p.step_month(-1);
        assert_eq!((p.month, p.selected), (day(2027, 3, 1), day(2027, 3, 15)));
        let mut p = Page::open(day(2026, 1, 31), NaiveTime::MIN);
        p.step_month(1);
        assert_eq!(p.selected, day(2026, 2, 28));
        // The month chooser: another year and month, back to the days with the day kept.
        let mut p = Page::open(day(2026, 11, 16), NaiveTime::MIN);
        p.mode = Mode::Months;
        p.year = 2027;
        p.choose_month(3);
        assert_eq!((p.mode, p.month, p.selected), (Mode::Days, day(2027, 4, 1), day(2027, 4, 16)));
    }

    #[test]
    fn calendar_keys_move_by_day_week_month_and_year() {
        let none = egui::Modifiers::NONE;
        let c = day(2026, 1, 31);
        assert_eq!(moved(c, Key::ArrowRight, none), Some(day(2026, 2, 1)));
        assert_eq!(moved(c, Key::ArrowLeft, none), Some(day(2026, 1, 30)));
        assert_eq!(moved(c, Key::ArrowDown, none), Some(day(2026, 2, 7)));
        assert_eq!(moved(c, Key::ArrowUp, none), Some(day(2026, 1, 24)));
        assert_eq!(moved(c, Key::PageDown, none), Some(day(2026, 2, 28)), "the day is cut to the month's last");
        assert_eq!(moved(c, Key::PageUp, none), Some(day(2025, 12, 31)));
        assert_eq!(moved(day(2028, 2, 29), Key::PageDown, egui::Modifiers::CTRL), Some(day(2029, 2, 28)));
        assert_eq!(moved(c, Key::PageUp, egui::Modifiers::SHIFT), Some(day(2025, 1, 31)));
        assert_eq!(moved(day(2026, 2, 14), Key::Home, none), Some(day(2026, 2, 1)));
        assert_eq!(moved(day(2026, 2, 14), Key::End, none), Some(day(2026, 2, 28)));
        assert_eq!(moved(c, Key::A, none), None);
        assert_eq!(day_name(day(2026, 11, 21)), "Saturday 21 November 2026");
        assert_eq!(compat_day_name(chrono::Weekday::Thu), "Thr");
    }
}
