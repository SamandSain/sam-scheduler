//! The calculation of one update and the measures on it: the calculated view of an update (finish, each activity's dates
//! and float, longest path membership), the unit movement is counted in, and an amount of time between two dates.
use super::report::{Amount, Basis, CalendarUsed, PathBasis, Span, Unit};
use crate::{Result, Session};
use chrono::{NaiveDate, NaiveDateTime};
use sam_domain::{
    schedule::Calendar,
    work_time::parse_minutes,
    workspace::{CalculatedSchedule, ProjectDocument},
};
use std::collections::BTreeMap;

/// The two keys SAM's calculation saves membership under, and the file's own flag.
const LONGEST: &str = "sam_longest_path_v1";
const DRIVING_FLAG: &str = "sam_driving_path_v1";
const FILE_FLAG: &str = "driving_path_flag";

/// One activity of a calculated update.
#[derive(Clone, Debug, Default)]
pub(crate) struct ActCalc {
    /// Start: the actual start, else the calculated early start.
    pub start: Option<String>,
    /// Finish: the actual finish, else the calculated early finish.
    pub finish: Option<String>,
    /// Total float in minutes; none for a completed activity or one without float.
    pub total_float: Option<i64>,
    pub on_path: bool,
    pub completed: bool,
}

/// An update as calculated (by SAM, or the dates its file holds).
#[derive(Clone, Debug)]
pub(crate) struct CalcView {
    pub finish: Option<String>,
    pub acts: BTreeMap<String, ActCalc>,
    pub path_basis: PathBasis,
}

fn text(v: &str) -> Option<String> {
    let v = v.trim();
    (!v.is_empty()).then(|| v.to_owned())
}

/// The calculated view of `doc` read from `calc`.
pub(crate) fn view_of(doc: &ProjectDocument, calc: &CalculatedSchedule) -> CalcView {
    let results: BTreeMap<&str, &BTreeMap<String, String>> = calc.activities.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect();
    let membership = |key: &str| {
        // Every activity of the project carries the flag, as Y or N; one not calculated disqualifies the key.
        let flags: Vec<Option<bool>> = doc
.input
.activities
.iter()
.map(|a| results.get(a.id.as_str()).and_then(|v| v.get(key)).map(String::as_str).and_then(|v| match v {
                "Y" => Some(true),
                "N" => Some(false),
                _ => None,
            }))
.collect();
        (!flags.is_empty() && flags.iter().all(Option::is_some)).then(|| flags.into_iter().map(|f| f == Some(true)).collect::<Vec<bool>>())
    };
    let (flags, basis) = if let Some(f) = membership(LONGEST) {
        (Some(f), PathBasis::LongestPath)
    } else if let Some(f) = membership(DRIVING_FLAG) {
        (Some(f), PathBasis::LongestPath)
    } else if let Some(f) = membership(FILE_FLAG) {
        (Some(f), PathBasis::FileFlag)
    } else {
        (None, PathBasis::ZeroTotalFloat)
    };
    let mut acts = BTreeMap::new();
    for (i, a) in doc.input.activities.iter().enumerate() {
        let values = results.get(a.id.as_str());
        let get = |k: &str| values.and_then(|v| v.get(k)).and_then(|v| text(v));
        let completed = a.status == "completed";
        let start = a.actual_start.as_deref().and_then(text).or_else(|| get("early_start_date"));
        let finish = a.actual_finish.as_deref().and_then(text).or_else(|| get("early_end_date")).or_else(|| get("act_end_date"));
        let total_float = if completed { None } else { get("total_float_hr_cnt").and_then(|v| parse_minutes(&v).ok()) };
        let on_path = match &flags {
            Some(f) => f[i],
            None => !completed && total_float.is_some_and(|t| t <= 0),
        };
        acts.insert(a.id.clone(), ActCalc { start, finish, total_float, on_path, completed });
    }
    let finish = calc.project_finish_v1.clone().and_then(|f| text(&f)).or_else(|| {
        doc.input
.activities
.iter()
.filter(|a| !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary"))
.filter_map(|a| acts.get(&a.id).and_then(|c| c.finish.clone()))
.max()
    });
    CalcView { finish, acts, path_basis: basis }
}

/// SAM's own calculation of `doc` at its own data date with its own saved options. The document is not changed; the
/// calculation runs on a copy held in memory.
pub(crate) fn recalculate(doc: &ProjectDocument, data_date: &str) -> Result<CalcView> {
    let mut session = Session::new(doc.clone()).map_err(|e| format!("{e}"))?;
    session.schedule_at(data_date)?;
    let calc = session.state().calculation.as_ref().ok_or("The schedule produced no result.")?;
    Ok(view_of(session.document(), calc))
}

/// The dates the source holds as a view (basis: the file's dates).
pub(crate) fn own_view(doc: &ProjectDocument, own: &CalculatedSchedule) -> CalcView {
    view_of(doc, own)
}

pub(crate) fn basis_label(basis: Basis) -> &'static str {
    match basis {
        Basis::SamRecalculation => "SAM's recalculation",
        Basis::FileDates => "the file's own dates",
    }
}

fn clip(date: &str) -> &str {
    date.get(..16).unwrap_or(date)
}

pub(crate) fn parse_time(date: &str) -> Result<NaiveDateTime> {
    NaiveDateTime::parse_from_str(clip(date), "%Y-%m-%d %H:%M").map_err(|_| format!("The date {date:?} is not YYYY-MM-DD HH:MM."))
}

pub(crate) fn parse_day(date: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(date.get(..10).unwrap_or(date), "%Y-%m-%d").map_err(|_| format!("The date {date:?} is not YYYY-MM-DD."))
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The calendar a person named: its full ID ("Calendar 1001: STANDARD-5D"), the number after "Calendar" (1001) or its name
/// (STANDARD-5D), in any capitals.
pub(crate) fn find_calendar<'a>(doc: &'a ProjectDocument, text: &str) -> Option<&'a Calendar> {
    let want = text.trim();
    if want.is_empty() {
        return None;
    }
    if let Some(found) = doc.input.calendar_by_id(want) {
        return Some(found);
    }
    let want = want.to_lowercase();
    doc.input.calendars().find(|c| {
        let id = c.id.to_lowercase();
        let rest = id.strip_prefix("calendar ").unwrap_or(&id);
        let (number, name) = rest.split_once(':').map_or((rest, rest), |(n, m)| (n.trim(), m.trim()));
        id == want || rest == want || number == want || name == want
    })
}

/// The update's calendars as the refusals list them.
pub(crate) fn calendar_choices(doc: &ProjectDocument) -> String {
    doc.input.calendars().map(|c| c.id.as_str()).collect::<Vec<_>>().join(", ")
}

/// The unit and calendar one window's movement is counted in.
#[derive(Clone, Debug)]
pub(crate) struct Measure {
    pub unit: Unit,
    pub calendar: Option<Calendar>,
    pub id: String,
    /// Minutes in one day of the unit.
    pub per_day: i64,
}

impl Measure {
    /// The measure for a window between `a` and `b`: the named calendar (it must be in the earlier update, else the later),
    /// else the earlier update's project default calendar.
    pub fn new(unit: Unit, calendar_id: Option<&str>, a: &ProjectDocument, b: &ProjectDocument) -> Result<Self> {
        if unit == Unit::CalendarDays {
            return Ok(Self { unit, calendar: None, id: "Calendar days".into(), per_day: 24 * 60 });
        }
        let calendar = match calendar_id {
            Some(id) => find_calendar(a, id).or_else(|| find_calendar(b, id)).cloned().ok_or_else(|| {
                let choices = calendar_choices(a);
                if a.input.project.data_date == b.input.project.data_date {
                    format!("The calendar {id} is not in the update. Its calendars are: {choices}. Give the ID, the number or the name of one of them.")
                } else {
                    format!("The calendar {id} is in neither update of the window ({} and {}). The earlier update's calendars are: {choices}. Give the ID, the number or the name of one of them, or count in calendar days.", a.input.project.data_date, b.input.project.data_date)
                }
            })?,
            None => a.input.calendar.clone(),
        };
        let minutes = i64::from(calendar.hours_per_day.minutes());
        let per_day = if minutes > 0 { minutes } else { 8 * 60 };
        Ok(Self { unit, id: calendar.id.clone(), calendar: Some(calendar), per_day })
    }

    pub fn used(&self) -> CalendarUsed {
        CalendarUsed { id: self.id.clone(), hours_per_day: round2(self.per_day as f64 / 60.0) }
    }

    /// Time from `from` to `to` (`YYYY-MM-DD HH:MM`), negative when `to` is earlier.
    pub fn amount(&self, from: &str, to: &str) -> Result<Amount> {
        let minutes = match &self.calendar {
            Some(calendar) => sam_engine::compat::working_minutes_between(calendar, clip(from), clip(to))?,
            None => (parse_time(to)? - parse_time(from)?).num_minutes(),
        };
        let calendar_days = (parse_day(to)? - parse_day(from)?).num_days();
        Ok(Amount { minutes, days: round2(minutes as f64 / self.per_day as f64), calendar_days })
    }

    pub fn span(&self, minutes: i64) -> Span {
        Span { minutes, days: round2(minutes as f64 / self.per_day as f64) }
    }

    /// An amount made of exact minutes and the calendar days between two dates.
    pub fn from_minutes(&self, minutes: i64, calendar_days: i64) -> Amount {
        Amount { minutes, days: round2(minutes as f64 / self.per_day as f64), calendar_days }
    }
}

/// `later` is not before `earlier`'s date part in days.
pub(crate) fn day_part(date: &str) -> &str {
    date.get(..10).unwrap_or(date)
}
