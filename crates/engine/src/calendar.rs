use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike};
use sam_domain::schedule::{Calendar, DatedCalendarOverride};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const HORIZON_DAYS: i64 = 3660;
type Shifts = Vec<(NaiveTime, NaiveTime)>;
pub(crate) struct WorkCalendar {
    weekdays: BTreeSet<u32>,
    intervals: Vec<(NaiveTime, NaiveTime)>,
    exceptions: BTreeMap<NaiveDate, Vec<(NaiveTime, NaiveTime)>>,
}
/// A rate's or capacity's effective instant (`YYYY-MM-DD HH:MM`): The standard behaviour writes the minute of the import for a rate that had
/// no date, so unlike `date` the minute is kept (fuzzfix1, fz-s3133896).
pub(crate) fn effective_instant(value: &str) -> Result<NaiveDateTime, String> {
    let d = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Invalid minute date: {value}"))?;
    if d.format("%Y-%m-%d %H:%M").to_string() != value || !(1900..=2200).contains(&d.year()) {
        return Err("Dates must use YYYY-MM-DD HH:MM in years 1900..2200".into());
    }
    Ok(d)
}
pub(crate) fn date(value: &str) -> Result<NaiveDateTime, String> {
    let d = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Invalid minute date: {value}"))?;
    if d.format("%Y-%m-%d %H:%M").to_string() != value || !(1900..=2200).contains(&d.year()) {
        return Err("Dates must use YYYY-MM-DD HH:MM in years 1900..2200".into());
    }
    if d.minute() != 0 {
        return Err("This first engine profile requires whole-hour dates".into());
    }
    Ok(d)
}
impl WorkCalendar {
    pub(crate) fn new(c: &Calendar) -> Result<Self, String> {
        Self::build(c, false)
    }
    /// The calendar for the usage grid and distribution planning, whose hourly slots start on the activity's own minute: shifts
    /// may start and end on any minute (the 25.12 release fuzz fz-s2419053, a shift 14:30 to 22:30; real calendars often start at 7:30).
    /// Everything else keeps `new`, whole hours only.
    pub(crate) fn new_minutes(c: &Calendar) -> Result<Self, String> {
        Self::build(c, true)
    }
    fn build(c: &Calendar, minutes: bool) -> Result<Self, String> {
        if c.id.trim().is_empty() {
            return Err("A named calendar is required by this profile".into());
        }
        // fuzzfix1 (reffuzz2 seed 5760197): a day off of a project calendar based on another (an empty list on a day the
        // calendar does not work, `project_import` adds one for each) is no different shift; only a working day with
        // shifts of its own needs the calculation rules.
        if c.weekday_intervals.iter().any(|(day, shifts)| !shifts.is_empty() || c.working_weekdays.contains(day)) {
            return Err("Different shifts on different weekdays work only on a project that keeps the calculation rules of the file it was imported from".into());
        }
        let weekdays: BTreeSet<_> = c.working_weekdays.iter().copied().collect();
        if weekdays.is_empty()
            || weekdays.len() != c.working_weekdays.len()
            || weekdays.iter().any(|d| !(1..=7).contains(d))
        {
            return Err("Calendar weekdays must be unique ISO numbers 1..7".into());
        }
        if [
            c.hours_per_day,
            c.hours_per_week,
            c.hours_per_month,
            c.hours_per_year,
        ]
.contains(&sam_domain::schedule::Hours::ZERO)
        {
            return Err("Calendar duration conversions must be positive".into());
        }
        let intervals = Self::parse_intervals(&c.work_intervals, minutes)
.map_err(|e| format!("Workweek shifts: {e}"))?;
        if intervals.is_empty() {
            return Err("Workweek shifts: calendar has no working intervals".into());
        }
        let mut exceptions = BTreeMap::new();
        for (index, value) in c.exceptions.iter().enumerate() {
            let item = DatedCalendarOverride::read(value)
.map_err(|_| "Unrecognized calendar exception retained; scheduling is blocked")?;
            let label = format!("Override {} ({:?})", index + 1, item.date);
            let (day, shifts) = Self::parse_override_with(&item, minutes).map_err(|e| format!("{label}: {e}"))?;
            if exceptions.insert(day, shifts).is_some() {
                return Err(format!("{label}: duplicate calendar override date"));
            }
        }
        Ok(Self {
            weekdays,
            intervals,
            exceptions,
        })
    }
    pub(crate) fn parse_override(
        item: &DatedCalendarOverride,
) -> Result<(NaiveDate, Shifts), String> {
        Self::parse_override_with(item, false)
    }
    fn parse_override_with(
        item: &DatedCalendarOverride,
        minutes: bool,
) -> Result<(NaiveDate, Shifts), String> {
        let day = NaiveDate::parse_from_str(&item.date, "%Y-%m-%d")
.map_err(|_| "Date must use YYYY-MM-DD")?;
        if day.format("%Y-%m-%d").to_string() != item.date || !(1900..=2200).contains(&day.year()) {
            return Err("Date must use YYYY-MM-DD in years 1900..2200".into());
        }
        let shifts = Self::parse_intervals(&item.work_intervals, minutes)?;
        Ok((day, shifts))
    }
    fn parse_intervals(values: &[[String; 2]], minutes: bool) -> Result<Vec<(NaiveTime, NaiveTime)>, String> {
        let mut intervals = Vec::new();
        for [from, to] in values {
            let parse = |text: &str| -> Result<NaiveTime, String> {
                // 24:00, the end of a day-long shift (a 24-hour calendar, fuzzfix1: seeds 2169792 and 2419053), is kept as
                // 00:00 and read as the next day's midnight by `shifts`; a start of 24:00 is not a time.
                if text == "24:00" {
                    return Ok(NaiveTime::MIN);
                }
                let time = NaiveTime::parse_from_str(text, "%H:%M")
.map_err(|_| "Invalid work interval time")?;
                if time.format("%H:%M").to_string() != text || (time.minute() != 0 && !minutes) {
                    return Err("Work intervals must use HH:00 in this profile".into());
                }
                Ok(time)
            };
            let (a, b) = (parse(from)?, parse(to)?);
            let day_end = to == "24:00";
            if from == "24:00" || (!day_end && a >= b)
                || intervals.last().is_some_and(|(_, end)| *end == NaiveTime::MIN || *end > a) {
                return Err(
                    "Work intervals must be sorted, nonoverlapping and within one day".into(),
);
            }
            intervals.push((a, b));
        }
        Ok(intervals)
    }
    pub(crate) fn working_at(&self, time: NaiveDateTime) -> bool {
        self.shifts(time.date())
.iter()
.any(|(a, b)| *a <= time && time < *b)
    }
    fn shifts(&self, day: NaiveDate) -> Vec<(NaiveDateTime, NaiveDateTime)> {
        let shifts = match self.exceptions.get(&day) {
            Some(shifts) => shifts,
            None if self.weekdays.contains(&day.weekday().number_from_monday()) => &self.intervals,
            None => return vec![],
        };
        shifts
.iter()
.map(|(a, b)| {
                // An end of 00:00 after a start is 24:00: the next day's midnight.
                let end = if *b == NaiveTime::MIN { day.succ_opt().unwrap_or(day).and_time(*b) } else { day.and_time(*b) };
                (day.and_time(*a), end)
            })
.collect()
    }
    // Start is inclusive; a finish at the end of a shift remains on that shift.
    pub(crate) fn next_start(&self, time: NaiveDateTime) -> Result<NaiveDateTime, String> {
        let mut day = time.date();
        for _ in 0..=HORIZON_DAYS {
            for (a, b) in self.shifts(day) {
                if time < b {
                    return Ok(time.max(a));
                }
            }
            day = day.succ_opt().ok_or("Calendar date overflow")?;
        }
        Err("No working time found".into())
    }
    pub(crate) fn add(&self, time: NaiveDateTime, hours: i64) -> Result<NaiveDateTime, String> {
        let mut remaining = hours;
        let mut day = time.date();
        for _ in 0..=HORIZON_DAYS {
            for (a, b) in self.shifts(day) {
                let start = a.max(time);
                if start >= b {
                    continue;
                }
                let available = (b - start).num_hours();
                if remaining <= available {
                    return Ok(start + TimeDelta::hours(remaining));
                }
                remaining -= available;
            }
            day = day.succ_opt().ok_or("Calendar date overflow")?;
        }
        Err("Schedule exceeds the 3660-day calculation horizon".into())
    }
    pub(crate) fn subtract(
        &self,
        time: NaiveDateTime,
        hours: i64,
) -> Result<NaiveDateTime, String> {
        let mut remaining = hours;
        let mut day = time.date();
        for _ in 0..=HORIZON_DAYS {
            for (a, b) in self.shifts(day).into_iter().rev() {
                let finish = b.min(time);
                if finish <= a {
                    continue;
                }
                let available = (finish - a).num_hours();
                if remaining <= available {
                    return Ok(finish - TimeDelta::hours(remaining));
                }
                remaining -= available;
            }
            day = day.pred_opt().ok_or("Calendar date overflow")?;
        }
        Err("Schedule exceeds the 3660-day calculation horizon".into())
    }
    pub(crate) fn shift(&self, time: NaiveDateTime, hours: i64) -> Result<NaiveDateTime, String> {
        match hours.cmp(&0) {
            std::cmp::Ordering::Greater => self.add(time, hours),
            std::cmp::Ordering::Less => self.subtract(time, -hours),
            std::cmp::Ordering::Equal => Ok(time),
        }
    }
    pub(crate) fn hours_between(
        &self,
        from: NaiveDateTime,
        to: NaiveDateTime,
) -> Result<i64, String> {
        if from > to {
            return Ok(-self.hours_between(to, from)?);
        }
        if (to - from).num_days() > HORIZON_DAYS {
            return Err("Float exceeds calculation horizon".into());
        }
        let mut day = from.date();
        let mut total = 0;
        while day <= to.date() {
            for (a, b) in self.shifts(day) {
                total += (b.min(to) - a.max(from)).num_hours().max(0);
            }
            day = day.succ_opt().ok_or("Calendar date overflow")?;
        }
        Ok(total)
    }
    pub(crate) fn finish_at_or_before(&self, time: NaiveDateTime) -> Result<NaiveDateTime, String> {
        // Zero work backwards snaps a nonworking boundary to the previous shift end.
        self.subtract(time, 0)
    }
    pub(crate) fn finish_at_or_after(&self, time: NaiveDateTime) -> Result<NaiveDateTime, String> {
        // A positive whole-hour task cannot finish at a shift's first instant.
        let mut day = time.date();
        for _ in 0..=HORIZON_DAYS {
            for (a, b) in self.shifts(day) {
                if time <= b {
                    return Ok(time.max(a + TimeDelta::hours(1)));
                }
            }
            day = day.succ_opt().ok_or("Calendar date overflow")?;
        }
        Err("No working finish found".into())
    }
    pub(crate) fn event_before(
        &self,
        time: NaiveDateTime,
        finish: bool,
) -> Result<NaiveDateTime, String> {
        let mut day = time.date();
        for _ in 0..=HORIZON_DAYS {
            for (a, b) in self.shifts(day).into_iter().rev() {
                let end = if finish { b } else { b - TimeDelta::hours(1) };
                if time >= a {
                    return Ok(time.min(end));
                }
            }
            day = day.pred_opt().ok_or("Calendar date overflow")?;
        }
        Err("No working milestone instant found".into())
    }
}

/// Working hours between two whole-hour dates (`YYYY-MM-DD HH:MM`) on a calendar: the length of
/// the working time the calendar offers from `from` to `to`, negative when `to` is earlier. This
/// is the same count the scheduler uses for float and for original duration.
pub fn working_hours_between(calendar: &Calendar, from: &str, to: &str) -> Result<i64, String> {
    WorkCalendar::new(calendar)?.hours_between(date(from)?, date(to)?)
}

/// `working_hours_between` for many date pairs on one calendar, building the calendar once. Each
/// pair has its own result, so one bad date does not hide the others.
pub fn working_hours_between_each(calendar: &Calendar, pairs: &[(String, String)]) -> Result<Vec<Result<i64, String>>, String> {
    let work = WorkCalendar::new(calendar)?;
    Ok(pairs.iter().map(|(from, to)| work.hours_between(date(from)?, date(to)?)).collect())
}
