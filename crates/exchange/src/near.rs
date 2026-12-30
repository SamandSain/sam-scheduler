//! Working time on a calendar with many dated days, asked for thousands of times.
//!
//! The engine reads a whole calendar for each question, and a calendar may list a thousand dated days. The answer depends on the days
//! between the dates alone, so only the dated days near them go along. Every function here gives what the engine's own of the same name
//! gives (`the_near_days_say_what_the_whole_calendar_says`); where an answer lies further away, the whole calendar is asked.
use chrono::{Duration, NaiveDate};
use sam_domain::schedule::Calendar;

type Result<T> = std::result::Result<T, String>;

/// Fewer dated days than this are read as quickly as they are chosen.
const FEW: usize = 24;
/// The engine looks two weeks further than the dates it is asked for.
const AROUND: i64 = 15;

fn day(text: &str) -> Option<NaiveDate> { NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok() }

/// The calendar with its dated days from `first` to `last` only.
fn cut(calendar: &Calendar, first: NaiveDate, last: NaiveDate) -> Calendar {
    let (first, last) = (first.format("%Y-%m-%d").to_string(), last.format("%Y-%m-%d").to_string());
    let near = |value: &&serde_json::Value| value.get("date").and_then(serde_json::Value::as_str).is_none_or(|d| (first.as_str()..=last.as_str()).contains(&d));
    Calendar {
        id: calendar.id.clone(), working_weekdays: calendar.working_weekdays.clone(), work_intervals: calendar.work_intervals.clone(), weekday_intervals: calendar.weekday_intervals.clone(),
        exceptions: calendar.exceptions.iter().filter(near).cloned().collect(), mspdi_exceptions: Vec::new(),
        hours_per_day: calendar.hours_per_day, hours_per_week: calendar.hours_per_week, hours_per_month: calendar.hours_per_month, hours_per_year: calendar.hours_per_year,
        calendar_type: calendar.calendar_type, base_calendar_id: None, personal: calendar.personal,
    }
}

/// How many days either side the work can need when no long closure lies there: three times its weeks and two months.
fn reach(calendar: &Calendar, minutes: i64) -> Option<i64> {
    let time = |t: &str| Some(t.get(..2)?.parse::<i64>().ok()? * 60 + t.get(3..5)?.parse::<i64>().ok()?);
    let week: i64 = calendar.working_weekdays.iter().flat_map(|d| calendar.weekday_intervals.get(d).unwrap_or(&calendar.work_intervals)).filter_map(|[a, b]| Some((time(b)? - time(a)?).max(0))).sum();
    (week > 0).then(|| (minutes.max(0) / week).saturating_mul(21).saturating_add(60)).filter(|days| *days < 20_000)
}

pub fn working_minutes_between(calendar: &Calendar, start: &str, finish: &str) -> Result<i64> {
    let window = (calendar.exceptions.len() > FEW).then(|| day(start).zip(day(finish))).flatten();
    match window {
        Some((a, b)) => sam_engine::compat::working_minutes_between(&cut(calendar, a.min(b) - Duration::days(AROUND), a.max(b) + Duration::days(AROUND)), start, finish),
        None => sam_engine::compat::working_minutes_between(calendar, start, finish),
    }
}

pub fn assignment_span(calendar: &Calendar, start: &str, late_finish: &str, minutes: i64) -> Result<(String, String)> {
    if calendar.exceptions.len() > FEW && let (Some(a), Some(b), Some(reach)) = (day(start), day(late_finish), reach(calendar, minutes)) {
        let (first, last) = (a.min(b) - Duration::days(reach), a.max(b) + Duration::days(reach));
        if let Ok((finish, late_start)) = sam_engine::compat::assignment_span(&cut(calendar, first, last), start, late_finish, minutes)
            && [&finish, &late_start].iter().all(|t| day(t).is_some_and(|d| d > first && d < last)) {
            return Ok((finish, late_start));
        }
    }
    sam_engine::compat::assignment_span(calendar, start, late_finish, minutes)
}

pub fn started_planned_dates(calendar: &Calendar, planned_start: &str, planned_minutes: i64, with_finish: bool) -> Result<(String, Option<String>)> {
    if calendar.exceptions.len() > FEW && let (Some(a), Some(reach)) = (day(planned_start), reach(calendar, planned_minutes)) {
        let (first, last) = (a - Duration::days(reach), a + Duration::days(reach));
        if let Ok((start, finish)) = sam_engine::compat::started_planned_dates(&cut(calendar, first, last), planned_start, planned_minutes, with_finish)
            && std::iter::once(&start).chain(&finish).all(|t| day(t).is_some_and(|d| d > first && d < last)) {
            return Ok((start, finish));
        }
    }
    sam_engine::compat::started_planned_dates(calendar, planned_start, planned_minutes, with_finish)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::schedule::DatedCalendarOverride;

    #[test]
    fn the_near_days_say_what_the_whole_calendar_says() {
        let first = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        // Numbers in an order nobody chose, the same each time.
        let mut seed = 20_261_229u64;
        let mut some = |most: u64| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed % most };
        let mut calendar: Calendar = serde_json::from_value(serde_json::json!({"id": "Site", "working_weekdays": [1, 2, 3, 4, 5], "work_intervals": [["07:00", "12:00"], ["12:30", "17:30"]],
            "exceptions": [], "hours_per_day": 10, "hours_per_week": 50, "hours_per_month": 200, "hours_per_year": 2400})).unwrap();
        let mut days = std::collections::BTreeSet::new();
        // Holidays and short days here and there, and closures of three weeks and of seven months.
        for _ in 0..260 { days.insert(some(2_000) as i64); }
        for (from, long) in [(330, 21), (695, 21), (1_000, 215)] { days.extend(from..from + long); }
        calendar.exceptions = days.iter().map(|d| {
            let shifts = if (330..1_215).contains(d) || d % 3 > 0 { vec![] } else { vec![["09:00".to_owned(), "13:15".to_owned()]] };
            serde_json::to_value(DatedCalendarOverride::new((first + Duration::days(*d)).to_string(), shifts)).unwrap()
        }).collect();
        assert!(calendar.exceptions.len() > 400);
        for _ in 0..1_500 {
            let mut at = || format!("{} {:02}:{:02}", first + Duration::days(some(2_000) as i64), some(24), some(4) * 15);
            let (a, b) = (at(), at());
            let minutes = some(60_000) as i64;
            assert_eq!(working_minutes_between(&calendar, &a, &b), sam_engine::compat::working_minutes_between(&calendar, &a, &b), "{a} {b}");
            assert_eq!(assignment_span(&calendar, &a, &b, minutes), sam_engine::compat::assignment_span(&calendar, &a, &b, minutes), "{a} {b} {minutes}");
            assert_eq!(started_planned_dates(&calendar, &a, minutes, true), sam_engine::compat::started_planned_dates(&calendar, &a, minutes, true), "{a} {minutes}");
        }
    }
}
