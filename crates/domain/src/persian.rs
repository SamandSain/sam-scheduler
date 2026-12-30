//! The Persian (Shamsi, Solar Hijri) calendar: a day as year, month and day of it, and back. SAM keeps every date in the Gregorian
//! calendar, in projects and in files; this is only how a person sees and types it. The leap years follow the cycles Kazimierz
//! Borkowski computed from the March equinox at Iran's meridian, which are the official ones for the years a schedule can hold; checked
//! against Windows' own Persian calendar, day by day (tests).
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta};

/// The months in Latin letters, as an English text writes them.
pub const MONTHS: [&str; 12] = ["Farvardin", "Ordibehesht", "Khordad", "Tir", "Mordad", "Shahrivar", "Mehr", "Aban", "Azar", "Dey", "Bahman", "Esfand"];
/// The same in three letters, for a date with a month name (06-Dey-05).
pub const SHORT: [&str; 12] = ["Far", "Ord", "Kho", "Tir", "Mor", "Sha", "Meh", "Aba", "Aza", "Dey", "Bah", "Esf"];

/// The years where the rhythm of leap years changes.
const BREAKS: [i32; 20] = [-61, 9, 38, 199, 426, 686, 756, 818, 1111, 1181, 1210, 1635, 2060, 2097, 2192, 2262, 2324, 2394, 2456, 3178];

/// How many years since the last leap year (0: `year` is one), and the first day of `year`.
fn year_start(year: i32) -> Option<(i32, NaiveDate)> {
    if !(BREAKS[0]..BREAKS[19]).contains(&year) {
        return None;
    }
    let gregorian = year + 621;
    let (mut leaps, mut from, mut span) = (-14, BREAKS[0], 0);
    for &next in &BREAKS[1..] {
        span = next - from;
        if year < next { break; }
        leaps += span / 33 * 8 + span % 33 / 4;
        from = next;
    }
    let mut n = year - from;
    leaps += n / 33 * 8 + (n % 33 + 3) / 4;
    if span % 33 == 4 && span - n == 4 { leaps += 1; }
    let gregorian_leaps = gregorian / 4 - (gregorian / 100 + 1) * 3 / 4 - 150;
    let march = 20 + leaps - gregorian_leaps;
    if span - n < 6 { n = n - span + (span + 4) / 33 * 33; }
    let since = match ((n + 1) % 33 - 1) % 4 { -1 => 4, since => since };
    Some((since, NaiveDate::from_ymd_opt(gregorian, 3, u32::try_from(march).ok()?)?))
}

/// The days of a month: 31 in the first six, 30 in the next five, 29 or 30 in the last.
pub fn month_days(year: i32, month: u32) -> Option<u32> {
    Some(match month { 1..=6 => 31, 7..=11 => 30, 12 => if year_start(year)?.0 == 0 { 30 } else { 29 }, _ => return None })
}

/// Year, month and day of `day`. None outside the years the calendar is computed for (560 to 3798).
pub fn of(day: NaiveDate) -> Option<(i32, u32, u32)> {
    let mut year = day.year() - 621;
    let mut from = year_start(year)?.1;
    if day < from {
        year -= 1;
        from = year_start(year)?.1;
    }
    let n = u32::try_from((day - from).num_days()).ok()?;
    Some(if n < 186 { (year, n / 31 + 1, n % 31 + 1) } else { (year, (n - 186) / 30 + 7, (n - 186) % 30 + 1) })
}

/// The day a Persian date names; None for a date that does not exist (30 Esfand in a common year).
pub fn day(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    if day == 0 || day > month_days(year, month)? {
        return None;
    }
    let before = if month <= 7 { (month - 1) * 31 } else { 186 + (month - 7) * 30 };
    year_start(year)?.1.checked_add_signed(TimeDelta::days(i64::from(before + day - 1)))
}

/// The calendar a person sees dates in: the Persian one, or the Gregorian one. The screens take it from User Preferences
/// (ui-kit shown_calendar), the reports from the language (sam_lang::persian_days).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown { pub persian: bool }

impl Shown {
    /// Year, month (1 to 12) and day of `day`.
    pub fn parts(self, day: NaiveDate) -> (i32, u32, u32) {
        self.persian.then(|| of(day)).flatten().unwrap_or_else(|| (day.year(), day.month(), day.day()))
    }
    /// The day with this year, month and day.
    pub fn day(self, year: i32, month: u32, day_: u32) -> Option<NaiveDate> {
        if self.persian { day(year, month, day_) } else { NaiveDate::from_ymd_opt(year, month, day_) }
    }
    pub fn month_start(self, date: NaiveDate) -> NaiveDate {
        let (year, month, _) = self.parts(date);
        self.day(year, month, 1).unwrap_or(date)
    }
    pub fn quarter_start(self, date: NaiveDate) -> NaiveDate {
        let (year, month, _) = self.parts(date);
        self.day(year, (month - 1) / 3 * 3 + 1, 1).unwrap_or(date)
    }
    pub fn year_start(self, date: NaiveDate) -> NaiveDate {
        self.day(self.parts(date).0, 1, 1).unwrap_or(date)
    }
    /// `date` moved by whole months, the day kept or cut to the month's last day.
    pub fn add_months(self, date: NaiveDate, months: i32) -> Option<NaiveDate> {
        let (year, month, d) = self.parts(date);
        let index = year * 12 + month as i32 - 1 + months;
        let (year, month) = (index.div_euclid(12), index.rem_euclid(12) as u32 + 1);
        (1..=d).rev().find_map(|d| self.day(year, month, d))
    }
    /// The month's name in English letters, whole or in three.
    pub fn month_name(self, month: u32, long: bool) -> &'static str {
        const LONG: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        const THREE: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let names = match (self.persian, long) { (false, true) => &LONG, (false, false) => &THREE, (true, true) => &MONTHS, (true, false) => &SHORT };
        names[(month.clamp(1, 12) - 1) as usize]
    }
    /// `at` in a chrono pattern, with the year, month and day of this calendar; `%q` is the quarter's number.
    pub fn format(self, at: NaiveDateTime, pattern: &str) -> String {
        let (year, month, day) = self.parts(at.date());
        let pattern = pattern.replace("%q", &((month - 1) / 3 + 1).to_string());
        if !self.persian {
            return at.format(&pattern).to_string();
        }
        let pattern = pattern.replace("%Y", &year.to_string()).replace("%y", &format!("{:02}", year.rem_euclid(100))).replace("%m", &format!("{month:02}"))
.replace("%-d", &day.to_string()).replace("%d", &format!("{day:02}")).replace("%B", self.month_name(month, true)).replace("%b", self.month_name(month, false));
        at.format(&pattern).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(y: i32, m: u32, d: u32) -> NaiveDate { NaiveDate::from_ymd_opt(y, m, d).unwrap() }

    #[test]
    fn known_days() {
        // 22 Bahman 1357, Nowruz of three years around a leap year, and the longest night of 1405.
        assert_eq!(of(g(1979, 2, 11)), Some((1357, 11, 22)));
        assert_eq!([day(1403, 1, 1), day(1404, 1, 1), day(1405, 1, 1)], [Some(g(2024, 3, 20)), Some(g(2025, 3, 21)), Some(g(2026, 3, 21))]);
        assert_eq!(of(g(2026, 12, 27)), Some((1405, 10, 6)));
        assert_eq!((day(1403, 12, 30), day(1404, 12, 30)), (Some(g(2025, 3, 20)), None));
        assert_eq!((day(1405, 0, 1), day(1405, 13, 1), day(1405, 1, 32), day(1405, 7, 31)), (None, None, None, None));
    }

    /// Windows' own Persian calendar (.NET's PersianCalendar): the first day of each year from 1250 to 1500, as days after 1 January 1871.
    #[test]
    fn every_year_begins_where_windows_says() {
        let base = g(1871, 1, 1);
        for (n, line) in include_str!("persian_years.txt").lines().enumerate() {
            let (year, days) = line.split_once(' ').unwrap();
            let (year, days): (i32, i64) = (year.parse().unwrap(), days.parse().unwrap());
            assert_eq!(year, 1250 + n as i32);
            assert_eq!(day(year, 1, 1), Some(base + TimeDelta::days(days)), "{year}");
        }
    }

    #[test]
    fn every_day_goes_there_and_back() {
        let (mut at, mut last) = (g(1871, 3, 21), (0, 0, 0));
        while at < g(2121, 3, 1) {
            let (y, m, d) = of(at).unwrap();
            assert_eq!(day(y, m, d), Some(at));
            assert!((y, m, d) > last, "{at}");
            last = (y, m, d);
            at = at.succ_opt().unwrap();
        }
    }
}
