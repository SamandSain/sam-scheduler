//! WBS calendar-span durations for baseline comparison (CONTROLS-004 remaining scope).
//!
//! Definition (the 22.12 release help, Summarize / WBS summary durations; not captured from an installed
//! The standard behaviour, so no parity is claimed): a WBS node's duration is the working time between the earliest start and
//! the latest finish of the activities under it, counted on the project default calendar. SAM reads each
//! side's own saved calculation: the envelope of the members' remaining dates (`early_start_date` to
//! `early_end_date`), counted on that side's project default calendar (base calendar applied). Nothing
//! is stored and no engine rule changes.
use crate::Session;
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use sam_domain::{
    baselines::BaselineSlot,
    schedule::{Calendar, DatedCalendarOverride},
    workspace::{CalculatedSchedule, ProjectDocument},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Shifts = Vec<(NaiveTime, NaiveTime)>;

fn parse_time(text: &str) -> Result<NaiveTime, String> {
    let t = NaiveTime::parse_from_str(text, "%H:%M").map_err(|_| "Invalid work interval time")?;
    if t.format("%H:%M").to_string() != text {
        return Err("Invalid work interval time".into());
    }
    Ok(t)
}
fn parse_intervals(values: &[[String; 2]]) -> Result<Shifts, String> {
    let mut out: Shifts = vec![];
    for [a, b] in values {
        let (a, b) = (parse_time(a)?, parse_time(b)?);
        if a >= b || out.last().is_some_and(|(_, end)| *end > a) {
            return Err("Work intervals must be sorted, nonoverlapping and within one day".into());
        }
        out.push((a, b));
    }
    Ok(out)
}
/// A calendar read for counting only. Per-weekday shifts and unrecognized exceptions are refused rather
/// than guessed.
struct Counter {
    weekdays: BTreeSet<u32>,
    intervals: Shifts,
    exceptions: BTreeMap<NaiveDate, Shifts>,
}
impl Counter {
    fn new(c: &Calendar) -> Result<Self, String> {
        if !c.weekday_intervals.is_empty() {
            return Err("Different shifts by weekday are not counted".into());
        }
        let mut exceptions = BTreeMap::new();
        for value in &c.exceptions {
            let item = DatedCalendarOverride::read(value).map_err(|_| "Unrecognized calendar exception")?;
            let day = NaiveDate::parse_from_str(&item.date, "%Y-%m-%d").map_err(|_| "Invalid exception date")?;
            if exceptions.insert(day, parse_intervals(&item.work_intervals)?).is_some() {
                return Err("Duplicate calendar exception date".into());
            }
        }
        Ok(Self { weekdays: c.working_weekdays.iter().copied().collect(), intervals: parse_intervals(&c.work_intervals)?, exceptions })
    }
    fn shifts(&self, day: NaiveDate) -> &[(NaiveTime, NaiveTime)] {
        match self.exceptions.get(&day) {
            Some(s) => s,
            None if self.weekdays.contains(&day.weekday().number_from_monday()) => &self.intervals,
            None => &[],
        }
    }
    /// Working minutes in [from, to); zero when to <= from.
    fn minutes(&self, from: NaiveDateTime, to: NaiveDateTime) -> Result<i64, String> {
        if to <= from {
            return Ok(0);
        }
        if (to - from).num_days() > 3660 {
            return Err("Span exceeds calculation horizon".into());
        }
        let (mut day, mut total) = (from.date(), 0i64);
        while day <= to.date() {
            for (a, b) in self.shifts(day) {
                let (a, b) = (day.and_time(*a).max(from), day.and_time(*b).min(to));
                if b > a {
                    total += (b - a).num_minutes();
                }
            }
            day = day.succ_opt().ok_or("Calendar date overflow")?;
        }
        Ok(total)
    }
}
fn date(value: &str) -> Result<NaiveDateTime, String> {
    let d = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").map_err(|_| format!("Invalid date {value}"))?;
    (d.format("%Y-%m-%d %H:%M").to_string() == value).then_some(d).ok_or_else(|| format!("Invalid date {value}"))
}

/// Span facts for one set of activities on one side. `Err` text is the reason the span is unavailable.
pub struct Span {
    pub calendar_id: String,
    pub hours_per_day_minutes: i64,
    pub start: String,
    pub finish: String,
    pub remaining_span_minutes: i64,
    /// Equal to the remaining span only when every member is not started (planned and remaining dates
    /// then coincide); otherwise unavailable because SAM keeps no separate planned dates.
    pub planned_span_minutes: Option<i64>,
}
pub fn span(doc: &ProjectDocument, calc: Option<&CalculatedSchedule>, members: &BTreeSet<String>) -> Result<Span, String> {
    if members.is_empty() {
        return Err("No activities under this WBS node".into());
    }
    let calc = calc.ok_or("No saved calculation")?;
    let owner = &doc.input.project.id;
    let mut rows: BTreeMap<&str, Option<&sam_domain::ActivityResult>> = BTreeMap::new();
    for r in calc.activities.iter().filter(|r| r.key.project == *owner) {
        rows.entry(r.key.activity.as_str()).and_modify(|v| *v = None).or_insert(Some(r));
    }
    let (mut start, mut finish): (Option<NaiveDateTime>, Option<NaiveDateTime>) = (None, None);
    let mut all_not_started = true;
    for id in members {
        let activity = doc.input.activities.iter().find(|a| a.id == *id).ok_or("Missing member activity")?;
        if activity.status == "completed" {
            return Err("A completed member has no remaining dates".into());
        }
        all_not_started &= activity.status == "not_started";
        let row = rows.get(id.as_str()).copied().flatten().ok_or("A member has no unique calculated row")?;
        let get = |k: &str| row.values.get(k).filter(|v| !v.is_empty()).map(|v| date(v)).transpose();
        let (s, f) = (get("early_start_date")?.ok_or("A member has no remaining start")?, get("early_end_date")?.ok_or("A member has no remaining finish")?);
        start = Some(start.map_or(s, |x| x.min(s)));
        finish = Some(finish.map_or(f, |x| x.max(f)));
    }
    let (start, finish) = (start.unwrap(), finish.unwrap());
    let base = doc.input.resolved(&doc.input.calendar)?;
    let minutes = Counter::new(&base)?.minutes(start, finish)?;
    Ok(Span {
        calendar_id: doc.input.calendar.id.clone(),
        hours_per_day_minutes: i64::from(base.hours_per_day.minutes()),
        start: start.format("%Y-%m-%d %H:%M").to_string(),
        finish: finish.format("%Y-%m-%d %H:%M").to_string(),
        remaining_span_minutes: minutes,
        planned_span_minutes: all_not_started.then_some(minutes),
    })
}
fn side_json(r: &Option<Result<Span, String>>) -> Value {
    match r {
        None => Value::Null,
        Some(Ok(s)) => json!({"calendar_id":s.calendar_id,"hours_per_day_minutes":s.hours_per_day_minutes,"start":s.start,"finish":s.finish,"remaining_span_minutes":s.remaining_span_minutes,"planned_span_minutes":s.planned_span_minutes,"unavailable":Value::Null}),
        Some(Err(e)) => json!({"unavailable":e}),
    }
}
/// Current minus baseline minutes, only when both sides count on the same default calendar rules.
fn delta(before: &Option<Result<Span, String>>, after: &Option<Result<Span, String>>, same_calendar: bool) -> (Option<i64>, Option<String>) {
    match (before, after) {
        (Some(Ok(a)), Some(Ok(b))) if same_calendar => (Some(b.remaining_span_minutes - a.remaining_span_minutes), None),
        (Some(Ok(_)), Some(Ok(_))) => (None, Some("Default calendar differs between baseline and current".into())),
        (Some(_), Some(_)) => (None, Some("A side has no span".into())),
        _ => (None, Some("WBS node is not on both sides".into())),
    }
}
fn members(doc: &ProjectDocument, id: &str, subtree: bool) -> BTreeSet<String> {
    doc.input.activities.iter().filter(|a| {
        let mut at = Some(a.wbs.as_str());
        while let Some(w) = at {
            if w == id { return true; }
            if !subtree { break; }
            at = doc.input.wbs.iter().find(|n| n.id == w).and_then(|n| n.parent.as_deref());
        }
        false
    }).map(|a| a.id.clone()).collect()
}
/// One row per WBS node (union of both sides) and scope, with baseline, current and the signed delta.
pub fn report(s: &Session, slot: BaselineSlot) -> Result<Value, String> {
    let frozen = s.state().baseline_assignments.get(&slot).map(|id| s.baseline(id)).transpose()?;
    let old = frozen.as_ref().map_or(s.document(), |b| &b.document);
    let old_calc = frozen.as_ref().map_or(s.state().calculation.as_ref(), |b| b.calculation.as_ref());
    let new = s.document();
    let new_calc = s.state().calculation.as_ref();
    let same_calendar = old.input.resolved(&old.input.calendar).ok() == new.input.resolved(&new.input.calendar).ok()
        && old.input.resolved(&old.input.calendar).is_ok();
    let nodes = old.input.wbs.iter().chain(&new.input.wbs).map(|w| w.id.clone()).collect::<BTreeSet<_>>();
    let mut rows = vec![];
    for id in nodes {
        for subtree in [false, true] {
            let a = old.input.wbs.iter().any(|w| w.id == id).then(|| span(old, old_calc, &members(old, &id, subtree)));
            let b = new.input.wbs.iter().any(|w| w.id == id).then(|| span(new, new_calc, &members(new, &id, subtree)));
            let (d, why) = delta(&a, &b, same_calendar);
            rows.push(json!({"wbs_id":id,"scope":if subtree{"subtree"}else{"direct"},"baseline":side_json(&a),"current":side_json(&b),"current_minus_baseline_remaining_span_minutes":d,"delta_unavailable":why}));
        }
    }
    Ok(json!({"rows":rows,"disclosure":"WBS calendar span = working minutes between the earliest remaining start and latest remaining finish of the node's activities on the project default calendar (base applied), per the 22.12 help; no installed-release capture backs it. Completed members, missing dates, per-weekday shifts and unreadable exceptions leave it unavailable. Planned span exists only when every member is not started. The delta needs both sides on identical default-calendar rules. Task-duration sums stay separate."}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn calendar(exceptions: serde_json::Value) -> Calendar {
        serde_json::from_value(json!({"id":"C","working_weekdays":[1,2,3,4,5],"work_intervals":[["08:00","12:00"],["13:00","17:00"]],"exceptions":exceptions,"hours_per_day":8,"hours_per_week":40,"hours_per_month":172,"hours_per_year":2000})).unwrap()
    }
    fn at(s: &str) -> NaiveDateTime { date(s).unwrap() }
    #[test]
    fn counts_working_minutes_across_weekend_lunch_and_exceptions() {
        let c = Counter::new(&calendar(json!([]))).unwrap();
        // Friday 15:00 to Monday 09:00: two hours Friday plus one Monday.
        assert_eq!(c.minutes(at("2025-01-10 15:00"), at("2025-01-13 09:00")).unwrap(), 180);
        // Across lunch.
        assert_eq!(c.minutes(at("2025-01-06 11:00"), at("2025-01-06 14:00")).unwrap(), 120);
        assert_eq!(c.minutes(at("2025-01-06 09:00"), at("2025-01-06 09:00")).unwrap(), 0);
        // A closed Monday holiday removes its working time.
        let h = Counter::new(&calendar(json!([{"kind":"sam_dated_override_v1","date":"2025-01-13","work_intervals":[]}]))).unwrap();
        assert_eq!(h.minutes(at("2025-01-10 15:00"), at("2025-01-13 09:00")).unwrap(), 120);
    }
    #[test]
    fn refuses_unrecognized_exceptions() {
        assert!(Counter::new(&calendar(json!([{"kind":"future"}]))).is_err());
    }
}
