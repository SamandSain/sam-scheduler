//! The calendar dates are shown and typed in (User Preferences > Dates): the Gregorian one, or the Persian one. Days stay `NaiveDate`
//! everywhere; what needs years and months to show (a date, the date window, the time scale's months, quarters and years) asks here.
use chrono::{NaiveDate, NaiveDateTime};
use sam_domain::{persian::Shown, user_preferences::DateCalendar};

pub fn is_persian() -> bool {
    crate::rate_display::date_calendar() == DateCalendar::Persian
}
fn shown() -> Shown { Shown { persian: is_persian() } }

/// Year, month (1 to 12) and day of `day` in the shown calendar.
pub fn parts(day: NaiveDate) -> (i32, u32, u32) { shown().parts(day) }
/// The day with this year, month and day in the shown calendar.
pub fn day(year: i32, month: u32, day: u32) -> Option<NaiveDate> { shown().day(year, month, day) }
/// The first day of the month holding `date`.
pub fn month_start(date: NaiveDate) -> NaiveDate { shown().month_start(date) }
/// The first day of the quarter holding `date`.
pub fn quarter_start(date: NaiveDate) -> NaiveDate { shown().quarter_start(date) }
/// The first day of the year holding `date`.
pub fn year_start(date: NaiveDate) -> NaiveDate { shown().year_start(date) }
/// `date` moved by whole months, the day kept or cut to the month's last day.
pub fn add_months(date: NaiveDate, months: i32) -> Option<NaiveDate> { shown().add_months(date, months) }
/// The month's name in English letters, whole or in three; the caller gives it to the language.
pub fn month_name(month: u32, long: bool) -> &'static str { shown().month_name(month, long) }
/// `at` in a chrono pattern, with the year, month and day of the shown calendar; `%q` is the quarter's number.
pub fn format(at: NaiveDateTime, pattern: &str) -> String { shown().format(at, pattern) }
