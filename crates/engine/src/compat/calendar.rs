//! work-time arithmetic at minute resolution. A date is placed on the
//! calendar's work-time axis (working minutes since the origin). A start shown
//! for a position is the first working minute at it; a finish is the last.
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use sam_domain::schedule::{Calendar, DatedCalendarOverride};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;
type Shifts = Vec<(i64, i64)>;

pub(crate) struct CompatCalendar {
    origin: NaiveDate,
    patterns: Vec<Shifts>,
    day: Vec<u16>,
    /// cum[k] = working minutes before day k; one entry more than `day`.
    cum: Vec<i64>,
}

/// "HH:MM" minutes; "24:00" is the end of the day.
pub(crate) fn clock(text: &str) -> Result<i64> {
    let b = text.as_bytes();
    if b.len() != 5 || b[2] != b':' || !b.iter().enumerate().all(|(i, c)| i == 2 || c.is_ascii_digit()) {
        return Err(format!("Invalid calendar time {text:?}; use HH:MM"));
    }
    let h = i64::from(b[0] - b'0') * 10 + i64::from(b[1] - b'0');
    let m = i64::from(b[3] - b'0') * 10 + i64::from(b[4] - b'0');
    if h > 24 || m > 59 || (h == 24 && m != 0) {
        return Err(format!("Invalid calendar time {text:?}"));
    }
    Ok(h * 60 + m)
}

pub(crate) fn shifts(values: &[[String; 2]]) -> Result<Shifts> {
    let mut out: Shifts = vec![];
    for [from, to] in values {
        let (a, b) = (clock(from)?, clock(to)?);
        if a >= b || out.last().is_some_and(|(_, end)| *end > a) {
            return Err("Calendar shifts must be ordered, nonoverlapping and within one day".into());
        }
        out.push((a, b));
    }
    Ok(out)
}

/// Week (ISO weekday 1..7) and dated overrides of a domain calendar.
pub(crate) fn pattern(c: &Calendar) -> Result<([Shifts; 7], BTreeMap<NaiveDate, Shifts>)> {
    let mut week: [Shifts; 7] = Default::default();
    for day in 1..=7u32 {
        if c.working_weekdays.contains(&day) {
            let values = c.weekday_intervals.get(&day).unwrap_or(&c.work_intervals);
            week[day as usize - 1] = shifts(values).map_err(|e| format!("Calendar {:?}: {e}", c.id))?;
        } else if c.weekday_intervals.get(&day).is_some_and(|v| !v.is_empty()) {
            return Err(format!("Calendar {:?}: shifts given for a nonworking weekday", c.id));
        }
    }
    let mut dated = BTreeMap::new();
    for value in &c.exceptions {
        let item = DatedCalendarOverride::read(value)
.map_err(|_| format!("Calendar {:?}: unrecognized exception record", c.id))?;
        let day = NaiveDate::parse_from_str(&item.date, "%Y-%m-%d")
.map_err(|_| format!("Calendar {:?}: exception date must use YYYY-MM-DD", c.id))?;
        let s = shifts(&item.work_intervals).map_err(|e| format!("Calendar {:?}: {e}", c.id))?;
        if dated.insert(day, s).is_some() {
            return Err(format!("Calendar {:?}: duplicate exception date {}", c.id, item.date));
        }
    }
    Ok((week, dated))
}

/// The Planned Start and (with `with_finish`) Planned Finish the 22.12 release writes for a started
/// activity when it schedules: the input Planned Start moved onto the next working time of the
/// activity calendar, and Planned Start plus Planned Duration on that calendar. A started task or
/// 25.12 development exports) or completed; `with_finish` false leaves it (`None`).
/// 921 of 1,000 in-progress tasks already satisfy it in the input and the rest change to it.
/// development receipts, `xer_calculated::Calculated::task`).
pub fn started_planned_dates(
    calendar: &Calendar,
    planned_start: &str,
    planned_minutes: i64,
    with_finish: bool,
) -> Result<(String, Option<String>)> {
    let start = NaiveDateTime::parse_from_str(planned_start, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Planned start {planned_start:?} is not YYYY-MM-DD HH:MM"))?;
    let (week, _) = pattern(calendar)?;
    let weekly: i64 = week.iter().flatten().map(|(a, b)| b - a).sum();
    if weekly <= 0 {
        return Err(format!("Calendar {:?} has no working time in its week", calendar.id));
    }
    // Two weeks of slack either side, and twice the calendar weeks the duration needs; a calendar whose
    // exceptions close longer than that widens it (`widened`).
    let weeks = usize::try_from(planned_minutes.max(0) / weekly + 1).unwrap_or(usize::MAX / 32);
    let origin = start.date() - Duration::days(14);
    let (start, finish) = widened(calendar, origin, 28 + weeks.saturating_mul(14), |cal| {
        let start = cal.next_start(start)?;
        Ok((start, with_finish.then(|| cal.add(start, planned_minutes)).transpose()?))
    })?;
    let text = |t: NaiveDateTime| t.format("%Y-%m-%d %H:%M").to_string();
    Ok((text(start), finish.map(text)))
}

/// Runs `f` on the calendar built over `days` from `origin`, widening the window on both sides while a date falls outside
/// it, up to about a century. A calendar whose dated exceptions close months of working days needs more than the
/// and the 25.12 release moved the completed ACT-100's Planned Start 2022-09-20 07:00 to 10-25 07:00 and its finish 20 h on to
/// 10-26 17:00 (ACT-101 30 h to 10-27 17:00); ACT-102 300 h from 2022-10-25 07:00 to 2023-04-25 17:00 and
/// ACT-103 200 h from 2023-08-28 07:00 to 2024-07-09 17:00 across seasonal shutdowns, where the narrow window failed
fn widened<T>(calendar: &Calendar, origin: NaiveDate, days: usize, f: impl Fn(&CompatCalendar) -> Result<T>) -> Result<T> {
    let (mut origin, mut days) = (origin, days);
    loop {
        let cal = CompatCalendar::new(calendar, origin, days)?;
        match f(&cal) {
            Err(e) if e.contains("outside the calculation horizon") && days < 40_000 => {
                origin -= Duration::days(i64::try_from(days).unwrap_or(40_000));
                days = days.saturating_mul(3);
            }
            other => return other,
        }
    }
}

/// their activity; their start is the activity's and their late finish the activity's on every row): it starts with
/// its activity and spans `minutes` of work of the activity calendar, and its late dates end at the activity's late
/// finish. Returns the finish (`start` plus the work) and the late start (`late_finish` less the work).
pub fn assignment_span(calendar: &Calendar, start: &str, late_finish: &str, minutes: i64) -> Result<(String, String)> {
    let parse = |t: &str| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").map_err(|_| format!("{t:?} is not YYYY-MM-DD HH:MM"));
    let (start, late_finish) = (parse(start)?, parse(late_finish)?);
    let (week, _) = pattern(calendar)?;
    let weekly: i64 = week.iter().flatten().map(|(a, b)| b - a).sum();
    if weekly <= 0 {
        return Err(format!("Calendar {:?} has no working time in its week", calendar.id));
    }
    // Two weeks and twice the calendar weeks the work needs on both sides, so holidays cannot push past the horizon.
    let pad = 14 + (minutes.max(0) / weekly + 1).saturating_mul(14);
    let first = start.min(late_finish).date() - Duration::days(pad);
    let span = (start.max(late_finish).date() - first).num_days().saturating_add(pad).saturating_add(1);
    let days = usize::try_from(span).map_err(|_| "Assignment span is outside the calculation range")?;
    let text = |t: NaiveDateTime| t.format("%Y-%m-%d %H:%M").to_string();
    let (finish, late_start) = widened(calendar, first, days, |cal| {
        Ok((cal.add(cal.next_start(start)?, minutes)?, cal.add(cal.prev_finish(late_finish)?, -minutes)?))
    })?;
    Ok((text(finish), text(late_start)))
}

/// What kind of new activity `new_activity_dates` places: The standard behaviour places a Task Dependent task from the data date as it is, but moves a
/// milestone, a WBS summary, a Resource Dependent and a Level of Effort activity onto working time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewActivityKind {
    Task,
    StartMilestone,
    FinishMilestone,
    WbsSummary,
    /// Resource Dependent (TT_Rsrc) and Level of Effort (TT_LOE): placed alike, like a WBS summary.
    ResourceDependent,
}

impl NewActivityKind {
    /// The kind of a TASK.task_type code; anything else places like a task.
    pub fn of(task_type: &str) -> Self {
        match task_type {
            "TT_Mile" => Self::StartMilestone,
            "TT_FinMile" => Self::FinishMilestone,
            "TT_WBS" => Self::WbsSummary,
            "TT_Rsrc" | "TT_LOE" => Self::ResourceDependent,
            _ => Self::Task,
        }
    }
}

/// - a task starts at the data date itself, even outside working time (00:00 stays 00:00, 19:00 stays 19:00), and finishes at
///   the calendar finish of `minutes` of work counted from there (40 h: Tuesday 05-04 17:00 from 08:00 or 00:00, Wednesday
///   05-05 17:00 from 19:00);
/// - a WBS summary starts at the next working time (00:00 became 08:00) and finishes `minutes` of work later; so do a Resource
///   Dependent and a Level of Effort activity (probe2 pm-rd-* and pm-loe-*, 40 h: data date 00:00 gives 04-28 08:00 to 05-04 17:00,
///   19:00 gives 04-29 08:00 to 05-05 17:00), unlike a Task Dependent task, which keeps 00:00;
/// - a start milestone sits at the next working start (08:00 from 08:00 and from 00:00);
/// - a finish milestone sits at the end of the working day of that next working start (17:00 from 08:00 and from 00:00; the
///   next day's 17:00 from 19:00).
///
/// Returns (start, finish) as YYYY-MM-DD HH:MM; a milestone's start and finish are the same.
pub fn new_activity_dates(calendar: &Calendar, from: &str, minutes: i64, kind: NewActivityKind) -> Result<(String, String)> {
    let parse = |t: &str| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").map_err(|_| format!("{t:?} is not YYYY-MM-DD HH:MM"));
    let from = parse(from)?;
    if minutes < 0 {
        return Err("A new activity's duration cannot be negative".into());
    }
    let (week, _) = pattern(calendar)?;
    let weekly: i64 = week.iter().flatten().map(|(a, b)| b - a).sum();
    if weekly <= 0 {
        return Err(format!("Calendar {:?} has no working time in its week", calendar.id));
    }
    // Two weeks before, and two weeks plus twice the calendar weeks the work needs after, so holidays cannot push past the horizon.
    let pad = 14 + (minutes / weekly + 1).saturating_mul(14);
    let first = from.date() - Duration::days(14);
    let days = usize::try_from(pad.saturating_add(28)).map_err(|_| "A new activity's dates are outside the calculation range")?;
    let text = |t: NaiveDateTime| t.format("%Y-%m-%d %H:%M").to_string();
    let (start, finish) = widened(calendar, first, days, |cal| match kind {
        NewActivityKind::Task => Ok((from, cal.add(from, minutes)?)),
        NewActivityKind::WbsSummary | NewActivityKind::ResourceDependent => {
            let start = cal.next_start(from)?;
            Ok((start, cal.add(start, minutes)?))
        }
        NewActivityKind::StartMilestone => {
            let start = cal.next_start(from)?;
            Ok((start, start))
        }
        NewActivityKind::FinishMilestone => {
            let finish = cal.day_end(cal.next_start(from)?)?;
            Ok((finish, finish))
        }
    })?;
    Ok((text(start), text(finish)))
}

/// Where a Task Dependent assignment with a lag starts: `lag_minutes` of
/// working time after the activity's `start` on its calendar, at the next working time (P11, 16 h from Tue 9 Mar 08:00: Thu 11 Mar
/// 08:00). The activity keeps its own dates; the late start moves by the same lag.
pub fn lagged_start(calendar: &Calendar, start: &str, lag_minutes: i64) -> Result<String> {
    let parse = |t: &str| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").map_err(|_| format!("{t:?} is not YYYY-MM-DD HH:MM"));
    let start = parse(start)?;
    let (week, _) = pattern(calendar)?;
    let weekly: i64 = week.iter().flatten().map(|(a, b)| b - a).sum();
    if weekly <= 0 {
        return Err(format!("Calendar {:?} has no working time in its week", calendar.id));
    }
    let pad = 14 + (lag_minutes.max(0) / weekly + 1).saturating_mul(14);
    let first = start.date() - Duration::days(pad);
    let span = pad.saturating_mul(2).saturating_add(1);
    let days = usize::try_from(span).map_err(|_| "Assignment lag is outside the calculation range")?;
    let at = widened(calendar, first, days, |cal| {
        let begin = cal.next_start(start)?;
        if lag_minutes > 0 { cal.next_start(cal.add(begin, lag_minutes)?) } else { Ok(begin) }
    })?;
    Ok(at.format("%Y-%m-%d %H:%M").to_string())
}

/// Working minutes from `start` to `finish` on a calendar (negative when `finish` is
/// earlier). A WBS Summary's Planned Duration is this count between its Planned Start and
/// Planned Finish on its own calendar.
pub fn working_minutes_between(calendar: &Calendar, start: &str, finish: &str) -> Result<i64> {
    let read = |text: &str| {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Date {text:?} is not YYYY-MM-DD HH:MM"))
    };
    let (start, finish) = (read(start)?, read(finish)?);
    let origin = start.min(finish).date() - Duration::days(14);
    let days = usize::try_from((start.max(finish).date() - origin).num_days() + 14)
.map_err(|_| "Dates are outside the calculation horizon".to_owned())?;
    let cal = CompatCalendar::new(calendar, origin, days)?;
    Ok(cal.pos(finish)? - cal.pos(start)?)
}

/// The stretches between `start` and `finish` (`YYYY-MM-DD HH:MM`) in which the calendar has no working time at all
/// (whole non-working days: weekends and holidays), each as a `[from, to]` pair of the same text, adjacent days merged.
/// Bar necking draws a bar thin across them (Bar Settings: Calendar nonwork time; r8 look).
pub fn nonwork_spans(calendar: &Calendar, start: &str, finish: &str) -> Result<Vec<[String; 2]>> {
    let read = |text: &str| {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Date {text:?} is not YYYY-MM-DD HH:MM"))
    };
    let (start, finish) = (read(start)?, read(finish)?);
    if finish <= start {
        return Ok(Vec::new());
    }
    let origin = start.date() - Duration::days(14);
    let days = usize::try_from((finish.date() - origin).num_days() + 16)
.map_err(|_| "Dates are outside the calculation horizon".to_owned())?;
    let cal = CompatCalendar::new(calendar, origin, days)?;
    let mut out: Vec<[String; 2]> = Vec::new();
    let mut day = start.date();
    while day <= finish.date() {
        let begin = day.and_hms_opt(0, 0, 0).ok_or("Dates are outside the calculation horizon")?;
        let end = begin + Duration::days(1);
        if cal.pos(end)? - cal.pos(begin)? == 0 {
            let (from, to) = (begin.max(start), end.min(finish));
            if from < to {
                let (from, to) = (from.format("%Y-%m-%d %H:%M").to_string(), to.format("%Y-%m-%d %H:%M").to_string());
                match out.last_mut() {
                    Some(last) if last[1] == from => last[1] = to,
                    _ => out.push([from, to]),
                }
            }
        }
        day += Duration::days(1);
    }
    Ok(out)
}

impl CompatCalendar {
    pub(crate) fn new(c: &Calendar, origin: NaiveDate, days: usize) -> Result<Self> {
        let (week, dated) = pattern(c)?;
        if week.iter().all(Vec::is_empty) {
            return Err(format!("Calendar {:?} has no working time in its week", c.id));
        }
        Ok(Self::build(&week, &dated, origin, days))
    }
    pub(crate) fn twenty_four_hour(origin: NaiveDate, days: usize) -> Self {
        let week: [Shifts; 7] = std::array::from_fn(|_| vec![(0, 1440)]);
        Self::build(&week, &BTreeMap::new(), origin, days)
    }
    fn build(week: &[Shifts; 7], dated: &BTreeMap<NaiveDate, Shifts>, origin: NaiveDate, days: usize) -> Self {
        let mut patterns: Vec<Shifts> = week.to_vec();
        let mut day = Vec::with_capacity(days);
        let mut cum = Vec::with_capacity(days + 1);
        cum.push(0);
        let mut date = origin;
        for _ in 0..days {
            let index = match dated.get(&date) {
                Some(s) => match patterns.iter().position(|p| p == s) {
                    Some(i) => i,
                    None => {
                        patterns.push(s.clone());
                        patterns.len() - 1
                    }
                },
                None => date.weekday().number_from_monday() as usize - 1,
            };
            day.push(index as u16);
            let work: i64 = patterns[index].iter().map(|(a, b)| b - a).sum();
            cum.push(cum.last().copied().unwrap_or(0) + work);
            date = date.succ_opt().unwrap_or(date);
        }
        Self { origin, patterns, day, cum }
    }
    fn index(&self, t: NaiveDateTime) -> Result<usize> {
        let k = (t.date() - self.origin).num_days();
        usize::try_from(k)
.ok()
.filter(|k| *k < self.day.len())
.ok_or_else(|| format!("{} is outside the calculation horizon", t.format("%Y-%m-%d %H:%M")))
    }
    fn at(&self, k: usize, minutes: i64) -> NaiveDateTime {
        (self.origin + Duration::days(k as i64)).and_hms_opt(0, 0, 0).unwrap_or_default() + Duration::minutes(minutes)
    }
    /// Working minutes from the origin to `t`.
    pub(crate) fn pos(&self, t: NaiveDateTime) -> Result<i64> {
        let k = self.index(t)?;
        let m = i64::from(t.hour() * 60 + t.minute());
        let mut w = 0;
        for (a, b) in &self.patterns[self.day[k] as usize] {
            if m <= *a {
                break;
            }
            w += m.min(*b) - a;
        }
        Ok(self.cum[k] + w)
    }
    /// The first civil time at work position `p` (the start of the next work).
    pub(crate) fn start(&self, p: i64) -> Result<NaiveDateTime> {
        let k = self.cum.partition_point(|c| *c <= p);
        if k == 0 || k >= self.cum.len() {
            return Err("Calculated date is outside the calculation horizon".into());
        }
        let k = k - 1;
        let mut off = p - self.cum[k];
        for (a, b) in &self.patterns[self.day[k] as usize] {
            if off < b - a {
                return Ok(self.at(k, a + off));
            }
            off -= b - a;
        }
        Err("Calendar position inconsistency".into())
    }
    /// The last civil time at work position `p` (the end of the previous work).
    pub(crate) fn finish(&self, p: i64) -> Result<NaiveDateTime> {
        let k = self.cum.partition_point(|c| *c < p);
        if k == 0 || k >= self.cum.len() {
            return Err("Calculated date is outside the calculation horizon".into());
        }
        let k = k - 1;
        let mut off = p - self.cum[k];
        for (a, b) in &self.patterns[self.day[k] as usize] {
            if off <= b - a {
                return Ok(self.at(k, a + off));
            }
            off -= b - a;
        }
        Err("Calendar position inconsistency".into())
    }
    pub(crate) fn next_start(&self, t: NaiveDateTime) -> Result<NaiveDateTime> {
        self.start(self.pos(t)?)
    }
    /// The working time in `[from, to)` as civil intervals, in order (Level Resources books an assignment's
    /// demand on them, level.rs).
    pub(crate) fn intervals(&self, from: NaiveDateTime, to: NaiveDateTime) -> Result<Vec<(NaiveDateTime, NaiveDateTime)>> {
        let mut out = Vec::new();
        if from >= to {
            return Ok(out);
        }
        let mut k = self.index(from)?;
        while self.at(k, 0) < to {
            if k >= self.day.len() {
                return Err("Calculated date is outside the calculation horizon".into());
            }
            for (a, b) in &self.patterns[self.day[k] as usize] {
                let (start, end) = (self.at(k, *a).max(from), self.at(k, *b).min(to));
                if start < end {
                    out.push((start, end));
                }
            }
            k += 1;
        }
        Ok(out)
    }
    pub(crate) fn prev_finish(&self, t: NaiveDateTime) -> Result<NaiveDateTime> {
        self.finish(self.pos(t)?)
    }
    /// Earliest civil time not before `t` that can hold a finish: `t` itself when
    /// it ends work or lies inside it, otherwise the start of the next work.
    pub(crate) fn finish_after(&self, t: NaiveDateTime) -> Result<NaiveDateTime> {
        let p = self.pos(t)?;
        if self.finish(p)? == t { Ok(t) } else { self.start(p) }
    }
    /// Latest civil time not after `t` that can hold a start: `t` itself when it
    /// starts work or lies inside it, otherwise the end of the previous work.
    pub(crate) fn start_before(&self, t: NaiveDateTime) -> Result<NaiveDateTime> {
        let p = self.pos(t)?;
        if self.start(p)? == t { Ok(t) } else { self.finish(p) }
    }
    /// The end of the last shift of `t`'s day (the working day `t` lies in).
    pub(crate) fn day_end(&self, t: NaiveDateTime) -> Result<NaiveDateTime> {
        let k = self.index(t)?;
        let end = self.patterns[self.day[k] as usize].iter().map(|(_, b)| *b).max().ok_or("The day has no working time")?;
        Ok(self.at(k, end))
    }
    /// Move `minutes` of work from `t`: forward ends as a finish, backward as a start.
    pub(crate) fn add(&self, t: NaiveDateTime, minutes: i64) -> Result<NaiveDateTime> {
        match minutes {
            0 => Ok(t),
            m if m > 0 => self.finish(self.pos(t)? + m),
            m => self.start(self.pos(t)? + m),
        }
    }
}

