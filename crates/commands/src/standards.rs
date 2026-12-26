//! The calendars of a project as a company compares them over all of its projects (apps/server/src/standards.rs): what each says about
//! a week and the days off, and whether another project's can take its place.
use sam_domain::{schedule::{Calendar, DatedCalendarOverride}, workspace::ProjectState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FORMAT: i32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept {
    pub calendar: Calendar,
    /// The activities on it.
    pub used: usize,
    /// The one new activities get.
    pub default: bool,
    /// Another one can take its place: it has nothing that only its own project can say.
    pub plain: bool,
    /// Hours of each weekday, Monday first, in minutes.
    pub week: [u32; 7],
    /// The days nobody works, and the days with other hours than their weekday's, "YYYY-MM-DD".
    pub off: Vec<String>,
    pub other: Vec<String>,
}

fn minutes(intervals: &[[String; 2]]) -> u32 {
    let at = |t: &str| t.split_once(':').and_then(|(h, m)| Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?));
    intervals.iter().filter_map(|[from, to]| Some(at(to)?.saturating_sub(at(from)?))).sum()
}

pub fn calendars(state: &ProjectState) -> Vec<Kept> {
    let input = &state.document.input;
    let mut used: BTreeMap<&str, usize> = BTreeMap::new();
    for a in &input.activities { *used.entry(if a.calendar.is_empty() { &input.calendar.id } else { &a.calendar }).or_default() += 1; }
    std::iter::once(&input.calendar).chain(&input.additional_calendars).filter(|c| !c.personal).map(|c| {
        let dated: Vec<DatedCalendarOverride> = c.exceptions.iter().filter_map(|e| serde_json::from_value(e.clone()).ok()).collect();
        let mut week = [0; 7];
        for day in &c.working_weekdays {
            if let Some(slot) = (*day as usize).checked_sub(1).and_then(|n| week.get_mut(n)) { *slot = minutes(c.weekday_intervals.get(day).unwrap_or(&c.work_intervals)); }
        }
        let (off, other): (Vec<_>, Vec<_>) = dated.iter().partition(|d| d.work_intervals.is_empty());
        let days = |list: Vec<&DatedCalendarOverride>| { let mut days: Vec<String> = list.into_iter().map(|d| d.date.clone()).collect(); days.sort(); days.dedup(); days };
        Kept {
            used: used.get(c.id.as_str()).copied().unwrap_or(0), default: c.id == input.calendar.id, plain: dated.len() == c.exceptions.len() && c.mspdi_exceptions.is_empty() && c.base_calendar_id.is_none(),
            week, off: days(off), other: days(other), calendar: c.clone(),
        }
    }).collect()
}

/// What two projects would work by is the same, whatever kind of calendar each calls it.
pub fn same(a: &Kept, b: &Kept) -> bool { said(&a.calendar) == said(&b.calendar) }

fn said(calendar: &Calendar) -> Option<serde_json::Value> {
    let mut value = serde_json::to_value(calendar).ok()?;
    let fields = value.as_object_mut()?;
    fields.remove("calendar_type");
    if let Some(serde_json::Value::Array(dated)) = fields.get_mut("exceptions") { dated.sort_by_key(ToString::to_string); }
    Some(value)
}

/// `source` in the place of the calendar of this name in `target`, which keeps what kind of calendar it is.
pub fn in_place_of(source: &Calendar, target: &Calendar) -> Calendar { Calendar { id: target.id.clone(), calendar_type: target.calendar_type, ..source.clone() } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;

    #[test]
    fn two_projects_differ_by_a_day_off_and_not_by_the_order_or_the_kind() {
        let one = Session::new(new_document("P", "One", "2027-01-04 08:00").unwrap()).unwrap();
        let first = calendars(one.state()).remove(0);
        assert_eq!((first.default, first.plain, first.used, first.off.len()), (true, true, 0, 0));
        assert_eq!((first.week[0], first.week[6]), (480, 0));
        let off = |days: &[&str]| { let mut state = one.state().clone(); state.document.input.calendar.exceptions = days.iter().map(|d| serde_json::to_value(DatedCalendarOverride::new((*d).into(), vec![])).unwrap()).collect(); state };
        let (a, b) = (off(&["2027-07-01", "2027-12-27"]), off(&["2027-12-27", "2027-07-01"]));
        let (a, mut b) = (calendars(&a).remove(0), calendars(&b).remove(0));
        assert_eq!(a.off, ["2027-07-01", "2027-12-27"]);
        b.calendar.calendar_type = Some(sam_domain::calendars::CalendarType::Project);
        assert!(same(&a, &b) && !same(&a, &first));
        assert_eq!(in_place_of(&a.calendar, &b.calendar).calendar_type, b.calendar.calendar_type);
        let mut state = off(&["2027-07-01"]);
        state.document.input.calendar.exceptions.push(json!({"unknown": true}));
        assert!(!calendars(&state).remove(0).plain);
    }
}
