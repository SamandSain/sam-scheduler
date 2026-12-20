//! Apply Actuals (Tools > Apply Actuals): bring the schedule's planned work up to a new Data
//! Date as progress, through the reviewed progress route.
//!
//! The plan is computed from the project's last calculated dates (the schedule's planned
//! dates) and the chosen Data Date, and nothing else: no clock, no timesheet. The same plan
//! drives the read-only report (`plan`) and the staging (`Session::apply_actuals`), which
//! issues the existing `ActivityProgress` / `AssignedActivityProgress` commands, so every rule
//! of the progress route applies and any refusal names the activity.
use crate::{Command, Result, Session, current};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use sam_domain::{
    assignments::{AssignmentProgress, ResourceAssignment},
    costs::Money,
    expenses::ActivityExpense,
    schedule::{Activity, Calendar, DatedCalendarOverride},
    workspace::ProjectState,
};
use serde::Serialize;
use std::collections::BTreeMap;

/// What Apply Actuals covers, in the words every surface shows.
pub const SCOPE: &str = "Apply Actuals does not progress a milestone unless it is set to Auto Compute Actuals (source leaves it Not Started otherwise; Update Progress finishes any due milestone). Apply Actuals sets progress from the last calculated dates up to the new Data Date: an activity due before it is Started (or Advanced, if already started) with the working time left after the date as Remaining Duration, or Finished at its planned finish; assignment hours move from remaining to actual by the same share, and expenses accrue by their accrual type (all at the start, nothing until the finish, or the same share when uniform). It does not read timesheets, costs or units by percent, leaves Level of Effort and WBS Summary activities to the Schedule that follows (on the source rules it sets their progress, dates and summary durations from their links and members; SAM's own rules do not calculate them, so they are skipped there), skips Resource Dependent activities, and refuses (naming the activity, writing nothing) anything the progress route refuses.";

const FORMAT: &str = "%Y-%m-%d %H:%M";

/// Progress fields as Apply Actuals sets them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub status: String,
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
    pub remaining_duration_hours: Option<u32>,
}

/// One assignment's actual and remaining hours, before and after.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AssignmentRow {
    pub resource_id: String,
    pub actual_hours_before: String,
    pub actual_hours_after: String,
    pub remaining_hours_before: String,
    pub remaining_hours_after: String,
}

/// One expense of an activity Apply Actuals finishes, starts or advances: its actual and remaining cost before and
/// after. A finished activity's expenses get their at-completion cost as actual and nothing remaining, as the standard Auto
/// Compute Actuals does for a completed activity (PROGRESS-B). A started or advanced activity's expenses accrue by
/// their accrual type (APPLY-ACTUALS-C, B09): Start of Activity all at once, End of Activity nothing until it
/// finishes, Uniform over Activity (and an unspecified type) the share of the remaining cost that the work done
/// covers, exactly as assignment hours move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExpenseRow {
    pub expense_id: String,
    pub actual_before: Option<Money>,
    pub remaining_before: Option<Money>,
    pub actual_after: Money,
    pub remaining_after: Money,
    #[serde(skip)]
    pub updated: ActivityExpense,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    pub activity_id: String,
    /// `Started`, `Advanced` or `Finished`.
    pub outcome: &'static str,
    pub before: Progress,
    pub after: Progress,
    pub assignments: Vec<AssignmentRow>,
    pub expenses: Vec<ExpenseRow>,
    /// A Level of Effort or WBS Summary completed at its planned dates (Auto Compute Actuals): written straight to the activity, since
    /// the progress route refuses these types and the Schedule keeps the result.
    #[serde(skip)]
    pub direct: bool,
}

/// The at-completion cost of an expense: entered actual plus entered remaining, else planned units times unit price;
/// None when nothing sets an amount. Refused when actual and remaining use different currencies.
fn at_completion(e: &ActivityExpense) -> Result<Option<Money>> {
    match (&e.actual_cost, &e.remaining_cost) {
        (None, None) => Ok(match (&e.planned_units, &e.price_per_unit) {
            (Some(units), Some(price)) => Some(Money { currency: price.currency.clone(), amount: sam_domain::costs::product(units, &price.amount)? }),
            _ => None,
        }),
        (Some(a), None) => Ok(Some(a.clone())),
        (None, Some(r)) => Ok(Some(r.clone())),
        (Some(a), Some(r)) if a.currency == r.currency => Ok(Some(Money { currency: a.currency.clone(), amount: sam_domain::costs::sum(&a.amount, &r.amount)? })),
        (Some(_), Some(_)) => Err("its actual and remaining cost use different currencies".into()),
    }
}

/// The expense rows of an activity Apply Actuals finishes.
fn finished_expenses(state: &ProjectState, activity_id: &str) -> Result<Vec<ExpenseRow>> {
    let mut rows = Vec::new();
    for value in &state.document.activity_expenses {
        let Ok(e) = ActivityExpense::read(value) else { continue };
        if e.activity_id != activity_id {
            continue;
        }
        let Some(total) = at_completion(&e)? else { continue };
        let zero = Money { currency: total.currency.clone(), amount: "0".into() };
        let mut updated = e.clone();
        updated.actual_cost = Some(total.clone());
        updated.remaining_cost = Some(zero.clone());
        if updated == e {
            continue;
        }
        rows.push(ExpenseRow { expense_id: e.id.clone(), actual_before: e.actual_cost.clone(), remaining_before: e.remaining_cost.clone(), actual_after: total, remaining_after: zero, updated });
    }
    Ok(rows)
}

/// The expense rows of an activity Apply Actuals starts or advances from `old_remaining` to `new_remaining` hours of
/// remaining duration (B09).
fn started_expenses(state: &ProjectState, activity_id: &str, old_remaining: u32, new_remaining: u32) -> Result<Vec<ExpenseRow>> {
    use sam_domain::expenses::AccrualType;
    let mut rows = Vec::new();
    for value in &state.document.activity_expenses {
        let Ok(e) = ActivityExpense::read(value) else { continue };
        if e.activity_id != activity_id {
            continue;
        }
        let Some(total) = at_completion(&e)? else { continue };
        let actual_before = e.actual_cost.as_ref().map_or_else(|| "0".to_string(), |m| m.amount.clone());
        let accrual = e.accrual_type.unwrap_or(AccrualType::UniformOverActivity);
        let actual_after = match accrual {
            AccrualType::EndOfActivity => continue,
            AccrualType::StartOfActivity => total.amount.clone(),
            AccrualType::UniformOverActivity | AccrualType::Unspecified => {
                if old_remaining == 0 {
                    continue;
                }
                let remaining_before = sam_domain::costs::difference(&total.amount, &actual_before)?;
                if remaining_before.starts_with('-') {
                    continue;
                }
                let remaining = Decimal::parse(&remaining_before)?;
                let burned = remaining.times(u128::from(old_remaining.saturating_sub(new_remaining)), u128::from(old_remaining))
.ok_or_else(|| format!("the remaining cost {remaining_before} of expense {} does not split exactly by the work done (more than 12 decimals)", e.id))?;
                sam_domain::costs::sum(&actual_before, &Decimal::text(burned.int, burned.scale))?
            }
        };
        let remaining_after = sam_domain::costs::difference(&total.amount, &actual_after)?;
        let actual = Money { currency: total.currency.clone(), amount: actual_after };
        let remaining = Money { currency: total.currency.clone(), amount: remaining_after };
        let mut updated = e.clone();
        updated.actual_cost = Some(actual.clone());
        updated.remaining_cost = Some(remaining.clone());
        if updated == e {
            continue;
        }
        rows.push(ExpenseRow { expense_id: e.id.clone(), actual_before: e.actual_cost.clone(), remaining_before: e.remaining_cost.clone(), actual_after: actual, remaining_after: remaining, updated });
    }
    Ok(rows)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub activity_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub data_date_before: String,
    pub data_date_after: String,
    /// Activities Apply Actuals changes, in the project's activity order.
    pub rows: Vec<Row>,
    /// Activities it leaves alone because their dates follow other activities.
    pub skipped: Vec<Skipped>,
    /// rules: Level of Effort and WBS Summary activities. Apply Actuals writes nothing to
    /// them; the Schedule at the new Data Date derives their progress and dates from their links
    /// and members (crates/engine/src/compat/loe_wbs.rs), so the saved result shows it.
    pub derived: Vec<Skipped>,
    /// Activities that need no change (not yet due, or already finished).
    pub unchanged: usize,
    /// Activities left out because Update Progress was limited to a selection (always 0 for Apply Actuals).
    pub not_selected: usize,
}

/// The time Apply Actuals ran, to the minute, as the standard behaviour stamps PROJECT.apply_actuals_date (local time; the stamp is the only value here that
/// differs between runs, so a comparison with the standard behaviour ignores it). Local time as expected. A preview or review identity leaves it
/// out (`sam_domain::activity_details::neutral_audit`), so a Commit that restages in a later minute still matches its Preview (E-1).
pub(crate) fn apply_stamp() -> Option<String> {
    Some(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string())
}

/// A refusal as a sentence, with the zero-write promise.
fn refused(words: &str) -> String {
    let stop = if words.ends_with(['.', '!', '?']) { "" } else { "." };
    format!("{words}{stop} Nothing was changed.")
}

fn minute_date(text: &str) -> Result<NaiveDateTime> {
    let d = NaiveDateTime::parse_from_str(text, FORMAT)
.map_err(|_| format!("Invalid date {text:?}; use YYYY-MM-DD HH:MM"))?;
    if d.format(FORMAT).to_string() != text || !(1900..=2200).contains(&d.year()) {
        return Err("Dates must use YYYY-MM-DD HH:MM in years 1900..2200".into());
    }
    Ok(d)
}

// ---------------------------------------------------------------------------------------
// Working hours on Sam's own calendar rules (whole-hour shifts, weekly pattern, dated overrides)

fn shift_times(intervals: &[[String; 2]]) -> Result<Vec<(NaiveTime, NaiveTime)>> {
    intervals
.iter()
.map(|[from, to]| {
            let parse = |t: &str| NaiveTime::parse_from_str(t, "%H:%M").map_err(|_| "Invalid work interval time".to_string());
            Ok((parse(from)?, parse(to)?))
        })
.collect()
}

/// Working hours between two instants on a Sam-rules calendar. Whole hours only.
fn working_hours(calendar: &Calendar, from: NaiveDateTime, to: NaiveDateTime) -> Result<i64> {
    if !calendar.weekday_intervals.is_empty() {
        return Err("shifts that differ by weekday need the source calculation rules".into());
    }
    let weekly = shift_times(&calendar.work_intervals)?;
    let mut overrides: BTreeMap<NaiveDate, Vec<(NaiveTime, NaiveTime)>> = BTreeMap::new();
    for value in &calendar.exceptions {
        let item = DatedCalendarOverride::read(value).map_err(|_| "an unrecognized calendar exception is retained".to_string())?;
        let day = NaiveDate::parse_from_str(&item.date, "%Y-%m-%d").map_err(|_| "a calendar exception date is invalid".to_string())?;
        overrides.insert(day, shift_times(&item.work_intervals)?);
    }
    if (to - from).num_days() > 3660 {
        return Err("the span exceeds the calculation horizon".into());
    }
    let mut total = 0;
    let mut day = from.date();
    while day <= to.date() {
        let shifts: &[(NaiveTime, NaiveTime)] = match overrides.get(&day) {
            Some(shifts) => shifts,
            None if calendar.working_weekdays.contains(&day.weekday().number_from_monday()) => &weekly,
            None => &[],
        };
        for (a, b) in shifts {
            let (a, b) = (day.and_time(*a), day.and_time(*b));
            total += (b.min(to) - a.max(from)).num_minutes().max(0);
        }
        day = day.succ_opt().ok_or("calendar date overflow")?;
    }
    if total % 60 != 0 {
        return Err("the working time holds part of an hour".into());
    }
    Ok(total / 60)
}

// ---------------------------------------------------------------------------------------
// Exact decimal hours

struct Decimal {
    int: u128,
    scale: u32,
}

impl Decimal {
    fn parse(text: &str) -> Result<Self> {
        let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
        if whole.len() + frac.len() > 30 {
            return Err(format!("{text} has more digits than Apply Actuals splits exactly (30)"));
        }
        let int = format!("{whole}{frac}").parse::<u128>().map_err(|_| format!("{text} is not unsigned decimal hours"))?;
        Ok(Self { int, scale: frac.len() as u32 })
    }
    fn at_scale(&self, scale: u32) -> Option<u128> {
        self.int.checked_mul(10u128.checked_pow(scale - self.scale)?)
    }
    fn text(int: u128, scale: u32) -> String {
        if scale == 0 {
            return int.to_string();
        }
        let digits = format!("{int:0>width$}", width = scale as usize + 1);
        let split = digits.len() - scale as usize;
        format!("{}.{}", &digits[..split], &digits[split..])
    }
    /// self x num / den, exactly, at the fewest extra decimals (at most 12); None when inexact.
    fn times(&self, num: u128, den: u128) -> Option<Self> {
        let product = self.int.checked_mul(num)?;
        for extra in 0..=12u32 {
            let scaled = product.checked_mul(10u128.checked_pow(extra)?)?;
            if scaled % den == 0 {
                return Some(Self { int: scaled / den, scale: self.scale + extra });
            }
        }
        None
    }
}

/// The assignment rows for one activity moving from `old_remaining` to `new_remaining` hours of
/// remaining duration: the share of each assignment's remaining hours that the burned duration
/// covers moves from remaining to actual.
fn assignment_rows(a: &Activity, old_remaining: u32, new_remaining: u32) -> Result<Vec<AssignmentRow>> {
    let mut rows = vec![];
    for value in &a.resources {
        let row = ResourceAssignment::read(value)?;
        let remaining = Decimal::parse(&row.remaining_units_hours)?;
        let actual = Decimal::parse(row.actual_units_hours.as_deref().unwrap_or("0"))?;
        let inexact = || format!("the remaining hours {} of resource {} do not split exactly by the work done (more than 12 decimals)", row.remaining_units_hours, row.resource_id);
        if new_remaining > old_remaining && old_remaining > 0 {
            // An activity ahead of its plan whose Remaining Duration grows (probe2 upp1): nothing is burned and the remaining units grow
            // with the duration (the units per hour stay), so a fixed-rate assignment still fits. A curved one is spread by its curve in the export.
            let grown = remaining.times(u128::from(new_remaining), u128::from(old_remaining)).ok_or_else(inexact)?;
            rows.push(AssignmentRow {
                resource_id: row.resource_id.clone(),
                actual_hours_before: row.actual_units_hours.clone().unwrap_or_else(|| "0".into()),
                actual_hours_after: row.actual_units_hours.clone().unwrap_or_else(|| "0".into()),
                remaining_hours_before: row.remaining_units_hours.clone(),
                remaining_hours_after: Decimal::text(grown.int, grown.scale),
            });
            continue;
        }
        let burned = remaining
.times(u128::from(old_remaining.saturating_sub(new_remaining)), u128::from(old_remaining))
.ok_or_else(inexact)?;
        let actual_scale = actual.scale.max(burned.scale);
        let remaining_scale = remaining.scale.max(burned.scale);
        let overflow = || format!("the hours of resource {} are too large", row.resource_id);
        let burned_for_actual = burned.at_scale(actual_scale).ok_or_else(overflow)?;
        let burned_for_remaining = burned.at_scale(remaining_scale).ok_or_else(overflow)?;
        rows.push(AssignmentRow {
            resource_id: row.resource_id.clone(),
            actual_hours_before: row.actual_units_hours.clone().unwrap_or_else(|| "0".into()),
            actual_hours_after: Decimal::text(actual.at_scale(actual_scale).ok_or_else(overflow)?.checked_add(burned_for_actual).ok_or_else(overflow)?, actual_scale),
            remaining_hours_before: row.remaining_units_hours.clone(),
            remaining_hours_after: Decimal::text(remaining.at_scale(remaining_scale).ok_or_else(overflow)?.checked_sub(burned_for_remaining).ok_or_else(overflow)?, remaining_scale),
        });
    }
    Ok(rows)
}

// ---------------------------------------------------------------------------------------
// The plan

fn calendar_of<'a>(state: &'a ProjectState, a: &Activity) -> Result<&'a Calendar> {
    let input = &state.document.input;
    if input.calendar.id == a.calendar {
        return Ok(&input.calendar);
    }
    input.additional_calendars.iter().find(|c| c.id == a.calendar).ok_or_else(|| format!("its calendar {} is unknown", a.calendar))
}

/// The Remaining Duration a curved In Progress Task Dependent Fixed Units or Fixed Units/Time activity held before the last Schedule gave
/// it the one its remaining units over their Units/Time make (`carry_scheduled_remaining`): progress is measured from the duration the
/// file's units were spread over, as it was before that Schedule carried the value into the activity.
fn held_remaining(state: &ProjectState, a: &Activity) -> Option<sam_domain::schedule::Hours> {
    let before = state.calculation.as_ref()?.transition_v1.as_ref()?.before_activities.get(&a.id)?;
    let curved = a.activity_type == "task_dependent" && a.status == "in_progress" && matches!(a.duration_type.as_str(), "fixed_units" | "fixed_units_per_time");
    (curved && before.remaining_duration_hours != a.remaining_duration_hours).then(|| before.remaining_duration_hours.unwrap_or(before.duration_hours))
}

fn progress_of(a: &Activity) -> Progress {
    Progress {
        status: a.status.clone(),
        actual_start: a.actual_start.clone(),
        actual_finish: a.actual_finish.clone(),
        remaining_duration_hours: a.remaining_duration_hours.and_then(|h| h.whole()),
    }
}

/// The early dates a retained source file carries for each activity (its TASK rows' early start and finish), keyed by
/// Activity ID; None when the project has no retained source. Used until the project is scheduled once.
///
/// reviewfix F16-3: only for an activity that is unchanged since the import. The file is read as the import read it
/// (the same Preview) and each activity is compared with the activity as imported; an edited or added activity gets no
/// entry, and when the project's links, calendars, WBS or project settings differ from the import no activity does, since
/// a changed link or calendar moves the dates of activities that were not themselves edited. The standard behaviour always holds calculated
/// dates; SAM's nearest equivalent is to refuse naming the activity and ask for a Schedule first.
fn imported_early_dates(doc: &sam_domain::workspace::ProjectDocument) -> Result<Option<BTreeMap<String, BTreeMap<String, String>>>> {
    let Some(source) = doc.source_xer.as_ref().or(doc.original_source_xer.as_ref()) else { return Ok(None) };
    if sam_domain::sha256(&source.bytes) != source.sha256 {
        return Err("Attached source schedule checksum mismatch".into());
    }
    let encoding = sam_exchange::TextEncoding::parse(&source.encoding)?;
    let context = sam_exchange::project_import::ImportContext::from_settings(&doc.settings);
    // The import read the file into the workspace's database (its calendars and currencies); read it the same way here:
    // the database in scope now, and, when none is, the standard new database, which the project may have been imported into.
    let mut databases: Vec<Option<sam_exchange::project_import::GlobalData>> = vec![None];
    if sam_exchange::project_import::current_global_data().is_none() {
        databases.push(Some(sam_exchange::project_import::GlobalData::compat_new_database()));
    }
    let now = &doc.input;
    let same = |a: &dyn erased::Json, b: &dyn erased::Json| a.bytes() == b.bytes();
    let mut unchanged: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for database in &databases {
        let _scope = database.as_ref().map(sam_exchange::project_import::enter_global_data);
        let Ok(preview) = sam_exchange::project_import::preview_source_cached(&source.bytes, encoding, &context) else { continue };
        let imported = &preview.document.input;
        let (mut imported_project, mut current_project) = (imported.project.clone(), now.project.clone());
        imported_project.data_date.clear();
        current_project.data_date.clear();
        let structure_unchanged = same(&imported_project, &current_project)
            && same(&imported.calendar, &now.calendar)
            && same(&imported.additional_calendars, &now.additional_calendars)
            && same(&imported.wbs, &now.wbs)
            && same(&imported.relationships, &now.relationships);
        if structure_unchanged {
            let as_imported: BTreeMap<&str, &Activity> = imported.activities.iter().map(|a| (a.id.as_str(), a)).collect();
            unchanged = now.activities.iter()
.filter(|a| as_imported.get(a.id.as_str()).is_some_and(|b| same(*b, *a)))
.map(|a| a.id.clone())
.collect();
            break;
        }
    }
    let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding)?;
    let task = xer.table("TASK")?;
    let code = task.field("task_code")?;
    let mut out = BTreeMap::new();
    for row in &task.rows {
        if !unchanged.contains(&row[code]) {
            continue;
        }
        let mut values = BTreeMap::new();
        for name in ["early_start_date", "early_end_date"] {
            if let Ok(at) = task.field(name) {
                if !row[at].is_empty() {
                    values.insert(name.to_owned(), row[at].clone());
                }
            }
        }
        out.insert(row[code].clone(), values);
    }
    Ok(Some(out))
}

/// The planned (target) start and finish of each activity as the project's calculated XER export writes them, keyed by Activity ID: the
/// values the standard behaviour holds after it schedules (a Level of Effort's planned dates, a WBS Summary's envelope). A retained file may have none of its own
///, and the planned dates of a not started Level of Effort or WBS Summary are the standard
/// own to derive, which the export already does. Empty without a current calculation.
fn calculated_planned_dates(state: &ProjectState) -> BTreeMap<String, (String, String)> {
    let Some(calc) = state.calculation.as_ref() else { return BTreeMap::new() };
    let Ok(export) = sam_exchange::source_schedule::export(&state.document, Some(calc)) else { return BTreeMap::new() };
    let text = String::from_utf8_lossy(&export.bytes).into_owned();
    let (mut table, mut fields) = (String::new(), Vec::<String>::new());
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        match cells[0] {
            "%T" => table = cells.get(1).copied().unwrap_or_default().to_owned(),
            "%F" => fields = cells[1..].iter().map(|c| (*c).to_owned()).collect(),
            "%R" if table == "TASK" => {
                let row: BTreeMap<&str, &str> = fields.iter().map(String::as_str).zip(cells[1..].iter().copied()).collect();
                let get = |k: &str| row.get(k).copied().unwrap_or("");
                if !get("task_code").is_empty() && !get("target_start_date").is_empty() && !get("target_end_date").is_empty() {
                    out.insert(get("task_code").to_owned(), (get("target_start_date").to_owned(), get("target_end_date").to_owned()));
                }
            }
            _ => {}
        }
    }
    out
}

/// The planned dates of the Level of Effort and WBS Summary activities of a project not scheduled since its import, as the 25.12 release holds
/// them after the import: the retained file's own planned (target) dates, else the Data Date for both (row 61: A1100 and A1110 planned
/// 12-Apr 08:00 to 12-Apr 08:00 in the standard export before Update Progress).
fn unscheduled_planned_dates(state: &ProjectState) -> Result<BTreeMap<String, (String, String)>> {
    let doc = &state.document;
    let data_date = doc.input.project.data_date.clone();
    let retained = sam_exchange::project_import::retained_planned_dates(doc)?;
    let mut out = BTreeMap::new();
    for a in doc.input.activities.iter().filter(|a| matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary")) {
        let source_code = doc.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str);
        let dates = match retained.get(source_code) {
            Some((Some(start), Some(finish))) => (start.clone(), finish.clone()),
            _ => (data_date.clone(), data_date.clone()),
        };
        out.insert(a.id.clone(), dates);
    }
    Ok(out)
}

/// The Planned Finish the standard behaviour holds for a started activity, for Update Progress: with a current calculation the one the
/// project's calculated export writes (its Planned Start plus Planned Duration on the activity calendar, `xer_calculated`); without
/// one the retained file's Planned Start, else the Actual Start, plus the Planned Duration the same way (row 61 A1020: 5-Apr 08:00 +
/// 56 h = 13-Apr 17:00, where finished it). None when it cannot be worked out. `cache` holds every started activity's, by ID.
fn started_planned_finish(state: &ProjectState, a: &Activity, cache: &mut Option<BTreeMap<String, String>>) -> Result<Option<String>> {
    if cache.is_none() {
        let doc = &state.document;
        *cache = Some(if state.calculation.is_some() {
            calculated_planned_dates(state).into_iter().map(|(id, (_, finish))| (id, finish)).collect()
        } else {
            let retained = sam_exchange::project_import::retained_planned_dates(doc).unwrap_or_default();
            let mut out = BTreeMap::new();
            for started in doc.input.activities.iter().filter(|s| s.status == "in_progress") {
                let source_code = doc.activity_source_codes.get(&started.id).map_or(started.id.as_str(), String::as_str);
                let Some(start) = retained.get(source_code).and_then(|(start, _)| start.clone()).or_else(|| started.actual_start.clone()) else { continue };
                let Ok(calendar) = calendar_of(state, started).and_then(|c| doc.input.resolved(c)) else { continue };
                if let Ok((_, Some(finish))) = sam_engine::compat::started_planned_dates(&calendar, &start, i64::from(started.duration_hours.minutes()), true) {
                    out.insert(started.id.clone(), finish);
                }
            }
            out
        });
    }
    Ok(cache.as_ref().and_then(|all| all.get(&a.id)).cloned())
}

/// Serialised bytes of a value, so two differently typed values compare through one function.
mod erased {
    pub trait Json {
        fn bytes(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Json for T {
        fn bytes(&self) -> Vec<u8> {
            serde_json::to_vec(self).unwrap_or_default()
        }
    }
}

/// The planned dates of a retained file that carries none, as the standard behaviour gives them at the import: every unfinished task or milestone starts at the Data Date
/// (at the next working time of its calendar) and runs its remaining duration, with no logic (`early_start_date` / `early_end_date` keys, as the
/// retained file's own would be). A Resource Dependent activity is placed the same way, on its activity calendar (the 25.12 release row 61: A1120, 16 h from the
/// Data Date, planned 12-Apr 08:00 to 13-Apr 17:00). Level of Effort and WBS Summary activities are not listed: they are handled before dates are read.
fn unscheduled_import_dates(state: &ProjectState) -> Result<BTreeMap<String, BTreeMap<String, String>>> {
    let doc = &state.document;
    let data_date = doc.input.project.data_date.as_str();
    let milestone_dates = retained_milestone_dates(doc)?;
    let mut out = BTreeMap::new();
    for a in &doc.input.activities {
        if a.status == "completed" || !matches!(a.activity_type.as_str(), "task_dependent" | "start_milestone" | "finish_milestone" | "resource_dependent") {
            continue;
        }
        // A Not Started milestone keeps the date the file plans it on, also before the Data Date (the 25.12 release, progressops captures
        // up-ms-before / row 61: A1000 planned 29-Mar stays there at the import and Update Progress leaves it Not Started).
        let source_code = doc.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str);
        if a.status == "not_started" && matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone") {
            if let Some(date) = milestone_dates.get(source_code) {
                let mut values = BTreeMap::new();
                values.insert("early_start_date".to_owned(), date.clone());
                values.insert("early_end_date".to_owned(), date.clone());
                out.insert(a.id.clone(), values);
                continue;
            }
        }
        let refuse = |why: String| refused(&format!("Activity {}: {why}", a.id));
        let hours = if a.status == "in_progress" { a.remaining_duration_hours.unwrap_or(a.duration_hours) } else { a.duration_hours };
        let calendar = doc.input.resolved(calendar_of(state, a).map_err(&refuse)?).map_err(&refuse)?;
        let (start, finish) = sam_engine::compat::started_planned_dates(&calendar, data_date, i64::from(hours.minutes()), true).map_err(&refuse)?;
        let mut values = BTreeMap::new();
        values.insert("early_start_date".to_owned(), start.clone());
        values.insert("early_end_date".to_owned(), finish.unwrap_or(start));
        out.insert(a.id.clone(), values);
    }
    Ok(out)
}

/// The date a retained file plans each Not Started milestone on, by source Activity ID, as the 25.12 release imports it: a start milestone's
/// Planned Start (TASK target_start_date), a finish milestone's Planned Finish (target_end_date), and for a start milestone the file
/// marks Complete with an actual start and no actual finish (read as Not Started, project_import.rs) that actual start (row 61 A1000:
/// The standard export before Update Progress plans it on 29-Mar, its actual start). Milestones without such a date are not listed.
fn retained_milestone_dates(doc: &sam_domain::workspace::ProjectDocument) -> Result<BTreeMap<String, String>> {
    let Some(source) = doc.source_xer.as_ref().or(doc.original_source_xer.as_ref()) else { return Ok(BTreeMap::new()) };
    let encoding = sam_exchange::TextEncoding::parse(&source.encoding)?;
    let (xer, _) = sam_exchange::XerDocument::parse_as_compat_loads(source.bytes.clone(), encoding)?;
    let task = xer.table("TASK")?;
    let field = |name: &str| task.field(name).ok();
    let (code, kind, status) = (task.field("task_code")?, field("task_type"), field("status_code"));
    let (planned_start, planned_finish, actual_start, actual_finish) = (field("target_start_date"), field("target_end_date"), field("act_start_date"), field("act_end_date"));
    let text = |row: &Vec<String>, at: Option<usize>| -> String { at.and_then(|i| row.get(i)).map(|v| v.trim().to_owned()).unwrap_or_default() };
    let cell = |row: &Vec<String>, at: Option<usize>| -> Option<String> {
        let value = at.and_then(|i| row.get(i)).map(|v| v.trim()).filter(|v| !v.is_empty())?;
        let value = value.strip_suffix(":00").filter(|v| v.len() == 16).unwrap_or(value);
        minute_date(value).ok().map(|_| value.to_owned())
    };
    let mut out = BTreeMap::new();
    for row in &task.rows {
        let (kind, status) = (text(row, kind), text(row, status));
        let date = match (kind.as_str(), status.as_str()) {
            ("TT_Mile", "TK_NotStart") => cell(row, planned_start),
            ("TT_FinMile", "TK_NotStart") => cell(row, planned_finish),
            ("TT_Mile", "TK_Complete") if cell(row, actual_finish).is_none() => cell(row, actual_start),
            _ => None,
        };
        if let Some(date) = date {
            out.insert(row[code].clone(), date);
        }
    }
    Ok(out)
}

/// What Apply Actuals would set, up to `data_date`, from the project's last calculated dates.
/// Reads only; refuses in plain words and names the activity when it cannot cover one.
pub fn plan(state: &ProjectState, data_date: &str) -> Result<Plan> {
    plan_for(state, data_date, None, false)
}

/// The same plan limited to `selected` activity IDs (Tools > Update Progress, selected only);
/// `None` covers every activity. An unselected activity is never read, so it cannot cause a refusal.
///
/// `milestones` is whether a due milestone is finished too: The 25.12 release's Update Progress finishes it at its date, its Apply
/// Actuals leaves it Not Started ( captures: A1000 of period-expenses stayed Not Started through Apply Actuals
/// to 21 Apr, while Update Progress finished A1000 and rates2's finish milestone A1090 in every other period case).
pub(crate) fn plan_for(state: &ProjectState, data_date: &str, selected: Option<&std::collections::BTreeSet<String>>, milestones: bool) -> Result<Plan> {
    let doc = &state.document;
    crate::compat_conversion::require_scheduling(doc)?;
    let compat = crate::uses_compat_rules(doc);
    let target = minute_date(data_date).map_err(|e| refused(&format!("Data Date: {e}")))?;
    if !compat && target.format("%M").to_string() != "00" {
        return Err("Data Date: SAM's own rules use whole-hour dates. Nothing was changed.".into());
    }
    let before = &doc.input.project.data_date;
    let current_date = minute_date(before).map_err(|e| refused(&format!("The project's Data Date: {e}")))?;
    if target < current_date {
        return Err(format!("The new Data Date {data_date} is earlier than the project's Data Date {before}. Apply Actuals only moves the Data Date forward. Nothing was changed."));
    }
    // An imported project that has not been scheduled yet (refusefix F5): The standard behaviour applies actuals on the dates the file
    // carries, so those retained early dates stand in for the last calculation until the first Schedule.
    let imported: BTreeMap<String, BTreeMap<String, String>>;
    let imported_dates = state.calculation.is_none();
    // The standard export before Update Progress has no early dates, and the activities progress from their planned dates): each unfinished
    // activity starts at the Data Date and runs its remaining duration on its calendar, with no logic.
    let mut file_dates = if state.calculation.is_none() { imported_early_dates(doc)? } else { None };
    if file_dates.as_ref().is_some_and(|all| !all.values().any(|v| v.contains_key("early_start_date"))) {
        file_dates = Some(unscheduled_import_dates(state)?);
    }
    // Update Progress to the current Data Date covers no period, so nothing is due; a project without readable dates (no calculation since
    // an earlier Update Progress, no retained file) is not refused for the dates it does not need.
    if milestones && target == current_date && state.calculation.is_none() && file_dates.is_none() {
        let not_selected = doc.input.activities.iter().filter(|a| selected.is_some_and(|set| !set.contains(a.id.as_str()))).count();
        return Ok(Plan { data_date_before: before.clone(), data_date_after: data_date.into(), rows: vec![], skipped: vec![], derived: vec![], unchanged: doc.input.activities.len() - not_selected, not_selected });
    }
    let results: BTreeMap<&str, &BTreeMap<String, String>> = match state.calculation.as_ref() {
        Some(calc) => {
            if !current(doc, calc)? {
                return Err("The calculated dates are stale: Schedule the project again (Schedule, F9) before Apply Actuals. Nothing was changed.".into());
            }
            calc.activities.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect()
        }
        None => {
            imported = file_dates.ok_or("Schedule the project first (Schedule, F9): Apply Actuals reads the planned dates from the last calculation. Nothing was changed.")?;
            imported.iter().map(|(id, values)| (id.as_str(), values)).collect()
        }
    };
    let mut source_targets: Option<BTreeMap<String, (String, String)>> = None;
    let mut started_finishes: Option<BTreeMap<String, String>> = None;
    let mut plan = Plan { data_date_before: before.clone(), data_date_after: data_date.into(), rows: vec![], skipped: vec![], derived: vec![], unchanged: 0, not_selected: 0 };
    for a in &doc.input.activities {
        let id = a.id.as_str();
        let refuse = |why: String| refused(&format!("Activity {id}: {why}"));
        if selected.is_some_and(|set| !set.contains(id)) {
            plan.not_selected += 1;
            continue;
        }
        if a.status == "completed" {
            plan.unchanged += 1;
            continue;
        }
        // The 25.12 release ( recapture, od-aa-same-Y against -N): with Auto Compute Actuals on, Apply Actuals completes a Level of Effort or
        // WBS Summary whose planned (target) finish is on or before the new Data Date, at its planned dates, whatever its links and members
        // show (A1100 on 12-Apr, A1110 from 29-Mar to 13-Apr). The planned dates are the retained source's TASK target dates.
        // Update Progress does the same whatever the activity's Auto Compute Actuals (progressops up-sched-N: A1100 Active since 29-Mar,
        // planned 12-Apr, completed 12-Apr to 12-Apr; A1110 completed 29-Mar to 13-Apr; row 61 unscheduled: both planned at the Data Date
        // and completed there).
        if matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary") && compat && (milestones || a.auto_compute_actuals) && a.resources.is_empty() {
            if source_targets.is_none() {
                source_targets = Some(if state.calculation.is_some() { calculated_planned_dates(state) } else { unscheduled_planned_dates(state)? });
            }
            if let Some((planned_start, planned_finish)) = source_targets.as_ref().and_then(|all| all.get(id)).cloned() {
                let planned_end = minute_date(&planned_finish).map_err(&refuse)?;
                minute_date(&planned_start).map_err(&refuse)?;
                if planned_end <= target {
                    let after = Progress { status: "completed".into(), actual_start: Some(planned_start), actual_finish: Some(planned_finish), remaining_duration_hours: Some(0) };
                    plan.rows.push(Row { activity_id: a.id.clone(), outcome: "Finished", before: progress_of(a), after, assignments: vec![], expenses: vec![], direct: true });
                    continue;
                }
            }
        }
        if matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary") && compat {
            // Not skipped: the Schedule that closes Apply Actuals applies the rules to them.
            plan.derived.push(Skipped {
                activity_id: a.id.clone(),
                reason: match a.activity_type.as_str() {
                    "level_of_effort" => "Level of Effort: not written here; scheduling at the new Data Date starts or finishes it from its predecessors and successors".into(),
                    _ => "WBS Summary: not written here; scheduling at the new Data Date recalculates its status, dates and durations from its members".into(),
                },
            });
            continue;
        }
        // The 25.12 release's Update Progress (row 61, A1120) finishes a due Resource Dependent activity on its planned dates like a task, and its
        // assignments' units become actual (an unscheduled import: 12-Apr 08:00 to 13-Apr 17:00, 16 units). It is progressed below.
        let resource_dependent_progress = a.activity_type == "resource_dependent" && compat && milestones;
        if a.activity_type == "resource_dependent" && compat && !resource_dependent_progress {
            // RD-2: not skipped on the rules. Its dates follow its assignments, whose units Apply Actuals does not
            // spread; the Schedule that closes Apply Actuals recalculates it, and assignment progress enters its units.
            plan.derived.push(Skipped {
                activity_id: a.id.clone(),
                reason: "Resource Dependent: enter its assignments' actual and remaining units with assignment progress; scheduling at the new Data Date then places their remaining work from the Data Date on each resource calendar".into(),
            });
            continue;
        }
        if matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary" | "resource_dependent") && !resource_dependent_progress {
            plan.skipped.push(Skipped {
                activity_id: a.id.clone(),
                reason: match a.activity_type.as_str() {
                    "resource_dependent" => "Resource Dependent: its dates follow its assignments; Apply Actuals does not progress it".into(),
                    _ => "its dates follow the activities it spans; Apply Actuals does not progress it".into(),
                },
            });
            continue;
        }
        let values = results.get(id).ok_or_else(|| refuse(if imported_dates {
            "it, or the links and calendars around it, changed since the import, so the imported file's dates no longer describe it; Schedule the project first (Schedule, F9)."
        } else {
            "it has no calculated dates; Schedule the project again."
        }.into()))?;
        let field = |name: &str| values.get(name).filter(|v| !v.is_empty());
        let (Some(start_text), Some(finish_text)) = (field("early_start_date"), field("early_end_date")) else {
            plan.unchanged += 1;
            continue;
        };
        let (start, finish) = (minute_date(start_text).map_err(&refuse)?, minute_date(finish_text).map_err(&refuse)?);
        let before_progress = progress_of(a);
        let milestone = matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone");
        // The 25.12 release ( recapture, od-aa-same-N / -Y): Apply Actuals completes a due milestone only when it is set to Auto Compute
        // Actuals; every other activity is progressed whatever its setting.
        if milestone && !milestones && !a.auto_compute_actuals {
            plan.skipped.push(Skipped { activity_id: a.id.clone(), reason: "Milestone: Apply Actuals does not progress it unless it is set to Auto Compute Actuals (Update Progress finishes a due milestone)".into() });
            continue;
        }
        let started = a.status == "in_progress";
        let (after, old_remaining, new_remaining) = if milestone {
            // A milestone has one date: it is Finished once that date is up to the Data Date.
            if start > target {
                plan.unchanged += 1;
                continue;
            }
            // Update Progress covers the period from the current Data Date: a milestone planned before it is left Not Started (the 25.12 release,
            // progressops up-ms-before and row 61 A1000: planned 29-Mar, Data Date 12-Apr, still Not Started after the update to 19-Apr).
            if milestones && start < current_date {
                plan.skipped.push(Skipped { activity_id: a.id.clone(), reason: "Milestone planned before the Data Date: Update Progress covers the period from the Data Date and leaves it Not Started".into() });
                continue;
            }
            if !compat {
                return Err(refuse("it is a milestone, and milestone progress is entered only on the source rules (SAM's own rules refuse it). Move the project to the source rules or choose an earlier Data Date.".into()));
            }
            (Progress { status: "completed".into(), actual_start: Some(start_text.clone()), actual_finish: Some(start_text.clone()), remaining_duration_hours: Some(0) }, 0, 0)
        } else if start >= target && !(started && compat && !milestones) {
            // (UPP-6, probe2: Apply Actuals measures an In Progress activity against its Planned Finish whatever its early start, which sits
            // at the Data Date: The standard behaviour gave 64 h at the unmoved Data Date, so a started activity is never "not due yet" there.)
            // Not due yet: its remaining work starts at or after the new Data Date.
            plan.unchanged += 1;
            continue;
        } else {
            let old = if started {
                held_remaining(state, a).or(a.remaining_duration_hours).and_then(|h| h.whole()).ok_or_else(|| refuse("its Remaining Duration is not whole hours.".into()))?
            } else {
                a.duration_hours.whole().ok_or_else(|| refuse("its Original Duration is not whole hours.".into()))?
            };
            let actual_start = if started { a.actual_start.clone() } else { Some(start_text.clone()) };
            // Updprog: The 25.12 release's Update Progress measures an In Progress activity against its Planned Finish, not its early
            // 4-May, Planned Finish 7-May 17:00; Update Progress to 3-May 08:00 left 40 h for every duration type, finish 7-May, where
            // the early finish gives 16; rsq A1050 started 20-Apr, Planned Finish 3-May 17:00: 8 h left, not 16; rsp: activities whose
            // Planned Finish 28-Apr 17:00 passed were finished there, A1030 too, whose early finish was 29-Apr). A Not Started
            // activity's Planned dates are its early dates, so it is unchanged. Left as it was when its Planned Finish would give more
            // than the Remaining Duration it has (an activity ahead of its plan: unverified, never captured) or falls before its start.
            let planned_finish = if started && compat {
                started_planned_finish(state, a, &mut started_finishes).map_err(&refuse)?
.filter(|f| a.actual_start.as_ref().is_none_or(|s| f.as_str() > s.as_str()))
            } else {
                None
            };
            let by_plan = planned_finish.is_some();
            let (finish, finish_text) = match planned_finish {
                Some(f) => (minute_date(&f).map_err(&refuse)?, f),
                None => (finish, finish_text.clone()),
            };
            let finish_text = &finish_text;
            if finish <= target {
                // finishes it at its planned finish (the standard Update Progress; the capture: A1010 started before
                // the Data Date finished at its planned 03-17 though its remaining work was calculated to 03-19).
                let planned = if by_plan { finish_text } else { doc.activity_planned_finishes.get(id).filter(|p| !p.is_empty() && p.as_str() <= finish_text.as_str()).unwrap_or(finish_text) };
                (Progress { status: "completed".into(), actual_start, actual_finish: Some(planned.clone()), remaining_duration_hours: Some(0) }, old, 0)
            } else {
                // An activity spanning the new Data Date on the rules (B09): its remaining duration is the
                // calendar's working time from the Data Date to its planned finish, which must be whole hours here.
                let remaining = if compat {
                    let calendar = state.document.input.resolved(calendar_of(state, a).map_err(&refuse)?).map_err(&refuse)?;
                    let minutes = sam_engine::compat::actual_duration_minutes(&calendar, data_date, finish_text)
.map_err(|e| refuse(format!("its remaining working time after the Data Date cannot be counted ({e}).")))?;
                    if minutes % 60 != 0 {
                        return Err(refuse(format!("its remaining working time after the Data Date is {minutes} minutes, not whole hours; enter its progress by hand.")));
                    }
                    minutes / 60
                } else {
                    working_hours(calendar_of(state, a).map_err(&refuse)?, target, finish).map_err(|e| refuse(format!("its remaining working time after the Data Date cannot be counted ({e}).")))?
                };
                let remaining = u32::try_from(remaining).map_err(|_| refuse("its remaining duration is out of range.".into()))?;
                // An activity ahead of its plan takes the Planned
                // Finish less the Data Date even when that is longer (56 h): raises the Remaining Duration.
                if remaining == 0 || (remaining > old && !by_plan) {
                    return Err(refuse(format!("its remaining working time after the Data Date is {remaining} hours against {old} remaining; the calculated dates do not fit its calendar.")));
                }
                (Progress { status: "in_progress".into(), actual_start, actual_finish: None, remaining_duration_hours: Some(remaining) }, old, remaining)
            }
        };
        let assignments = if a.resources.is_empty() { vec![] } else { assignment_rows(a, old_remaining, new_remaining).map_err(&refuse)? };
        let outcome = match (after.status.as_str(), started) {
            ("completed", _) => "Finished",
            (_, true) => "Advanced",
            _ => "Started",
        };
        let expenses = if after.status == "completed" {
            finished_expenses(state, &a.id).map_err(&refuse)?
        } else {
            started_expenses(state, &a.id, old_remaining, new_remaining).map_err(&refuse)?
        };
        // The progress route refuses a Resource Dependent activity's own progress; one whose assignments the retained file holds (none here)
        // is written straight to the activity, and the export carries the progress into its TASKRSRC rows (source_schedule.rs progress_to_row).
        let direct = a.activity_type == "resource_dependent" && a.resources.is_empty();
        plan.rows.push(Row { activity_id: a.id.clone(), outcome, before: before_progress, after, assignments, expenses, direct });
    }
    Ok(plan)
}

impl Plan {
    /// The existing progress commands that carry each row of this plan, in activity order: its progress command (none for a row
    /// written directly, `Row::direct`), then its expenses. Every command of a row runs, so an activity's expenses never take the
    /// place of the next activity's progress.
    pub(crate) fn row_commands(&self) -> Vec<(&Row, Vec<Command>)> {
        self.rows
.iter()
.map(|row| {
                let expenses = row.expenses.iter().map(|e| Command::SaveExpense { expense: e.updated.clone(), replace: true });
                let progress = (!row.direct).then(|| Self::progress_command(row));
                (row, progress.into_iter().chain(expenses).collect())
            })
.collect()
    }

    /// Writes the rows the progress route cannot carry (`Row::direct`: a Level of Effort or WBS Summary completed at its planned dates, a
    /// Resource Dependent activity whose assignments the retained file holds) straight to their activities.
    pub(crate) fn write_direct(&self, doc: &mut sam_domain::workspace::ProjectDocument) -> Result<()> {
        for row in self.rows.iter().filter(|r| r.direct) {
            let a = doc.input.activities.iter_mut().find(|a| a.id == row.activity_id).ok_or_else(|| refused(&format!("Activity {} is unknown", row.activity_id)))?;
            a.status = row.after.status.clone();
            a.actual_start = row.after.actual_start.clone();
            a.actual_finish = row.after.actual_finish.clone();
            a.remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(row.after.remaining_duration_hours.unwrap_or(0)));
            a.suspend_date = None;
            a.resume_date = None;
        }
        Ok(())
    }

    fn progress_command(row: &Row) -> Command {
        {
            {
                let (id, status) = (row.activity_id.clone(), row.after.status.clone());
                let (actual_start, actual_finish) = (row.after.actual_start.clone(), row.after.actual_finish.clone());
                let remaining_duration_hours = sam_domain::schedule::Hours::from_whole(row.after.remaining_duration_hours.unwrap_or(0));
                if row.assignments.is_empty() {
                    Command::ActivityProgress { id, status, actual_start, actual_finish, remaining_duration_hours }
                } else {
                    let assignments = row
.assignments
.iter()
.map(|r| AssignmentProgress {
                            resource_id: r.resource_id.clone(),
                            actual_units_hours: r.actual_hours_after.clone(),
                            remaining_units_hours: r.remaining_hours_after.clone(),
                            // The assignments' actual dates follow the activity's progress (R25-RESPROG, assignments::follow_activity_progress).
                            actual_start: None,
                            actual_finish: None,
                        })
.collect();
                    Command::AssignedActivityProgress { id, status, actual_start, actual_finish, remaining_duration_hours, assignments }
                }
            }
        }
    }
}

impl Session {
    /// The reviewed Apply Actuals change: set the Data Date, set each planned activity's progress
    /// through the existing progress commands, then Schedule at the new Data Date. Reached only
    /// from a reviewed route's staging (the activity-network route and the desktop's Review
    /// Changes); the caller discards this Session when it fails.
    pub(crate) fn apply_actuals(&mut self, data_date: &str) -> Result<()> {
        self.require_whole()?;
        let plan = plan(&self.state, data_date)?;
        // r19: an in-progress activity is always measured (UPP-6), so a repeat at the same Data Date lists it with nothing changed:
        // that is still nothing to apply.
        let no_change = |r: &Row| {
            r.before == r.after
                && r.assignments.iter().all(|x| x.actual_hours_before == x.actual_hours_after && x.remaining_hours_before == x.remaining_hours_after)
                && r.expenses.iter().all(|e| e.actual_before.as_ref() == Some(&e.actual_after) && e.remaining_before.as_ref() == Some(&e.remaining_after))
        };
        if plan.rows.iter().all(no_change) && plan.data_date_before == plan.data_date_after {
            return Err(format!("Nothing to apply: no planned activity is due up to {data_date} and the Data Date is already {data_date}. Nothing was changed."));
        }
        let doc = self.document();
        let details = Command::ProjectDetails { name: doc.name.clone(), planned_start: doc.input.project.planned_start.clone(), data_date: data_date.into() };
        self.execute_resource_review(details, false)?;
        for (row, commands) in plan.row_commands() {
            for command in commands {
                self.execute_resource_review(command, false).map_err(|e| refused(&format!("Applying actuals to activity {} was refused: {e}", row.activity_id)))?;
            }
        }
        // A Level of Effort or WBS Summary completed at its planned dates is written to the activity itself (the progress route no longer refuses these
        // types); the Schedule below keeps it (engine Act.forced_complete).
        plan.write_direct(&mut self.state.document)?;
        self.forget_state_hash();
        // prices every assignment on its scheduled and actual dates when Apply Actuals runs.
        let rates_written = self.state.document.assignment_pricing.as_ref().is_some_and(|p| p.rates_written);
        // The expenses an earlier Update Progress completed stay completed (the standard behaviour wrote their costs then).
        let finished_expenses = self.state.document.assignment_pricing.as_ref().map(|p| p.finished_expenses.clone()).unwrap_or_default();
        self.state.document.assignment_pricing = Some(sam_domain::workspace::AssignmentPricing { on_schedule: true, rates_written, frozen: std::collections::BTreeMap::new(), apply_actuals_date: apply_stamp(), progress_data_date: Some(data_date.to_owned()), finished_expenses });
        self.schedule().map_err(|e| refused(&format!("The project cannot be scheduled at {data_date} after Apply Actuals: {e}")))?;
        // The prices it gave stand until the next pricing event.
        self.freeze_assignment_prices(false)
    }
}
