//! Bounded semantic input projection with an immutable copy of the whole XER.
//! Additional data is disclosed; unfamiliar populated columns block calculation.
pub(crate) mod calendar;
mod float_paths;
mod database_seed;
pub(crate) mod global_data;
pub use global_data::{ExistingCalendar, ExistingCurrency, GlobalAction, GlobalActions, GlobalData, GlobalUse, GlobalDataScope, current as current_global_data, enter_global_data, with_global_data};
mod global_merge;
/// A copy of a parsed file as the Preview reads it after the standard merge of same-named global records, for readers that map
/// the Preview's identities (reviewed resource copy: the Preview's calendar, resource and role IDs are the kept ones).
pub fn with_merged_globals(xer: &XerDocument) -> std::borrow::Cow<'_, XerDocument> {
    // The merge reads only the project, calendar, role and resource tables to find what to merge, and changes nothing when
    // it finds nothing (r30-speed): try it on a copy of those four, and copy the whole file (every activity and assignment
    // row of it) only when there is something to merge.
    let small: Vec<crate::Table> = xer.tables.iter()
.filter(|t| matches!(t.name.as_str(), "PROJECT" | "CALENDAR" | "ROLES" | "RSRC"))
.cloned()
.collect();
    let mut trial = XerDocument { raw: Vec::new(), header: Vec::new(), tables: small, unloaded_assignments: None };
    let mut notes = Vec::new();
    global_merge::merge_same_name_globals(&mut trial, &mut notes);
    if notes.is_empty() {
        return std::borrow::Cow::Borrowed(xer);
    }
    let mut merged = xer.clone();
    global_merge::merge_same_name_globals(&mut merged, &mut Vec::new());
    std::borrow::Cow::Owned(merged)
}
mod loading;
mod options;
mod packet;
/// Whether SAM admits this ERMHDR stamp for semantic import.
pub fn known_version(stamp: &str) -> std::result::Result<(), String> {
    loading::version(stamp)
}

pub use packet::{PacketProjectMetadata, baseline_meta, baseline_previews, current_baseline, packet_metadata_for_document, packet_metadata_for_project, preview_workspace, retained_closed_peer_events};
pub(crate) use packet::archive_project_code;
pub(crate) use packet::exported_alone;
pub(crate) use loading::PROJECT_ID_COLUMNS;
pub(crate) use loading::foreign_column;
pub(crate) use packet::interproject_links;
use crate::{Table, TextEncoding, XerDocument};
use crate::precision::XerHours;
use sam_domain::{
    schedule::*,
    sha256,
    workspace::{InterprojectRelationship, ProjectDocument, XerSource},
};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};

pub const PROFILE: &str = "xer-single-project-v3";
pub use sam_domain::workspace::{MAX_XER_SOURCE_BYTES as MAX_SOURCE_BYTES, MAX_XER_SOURCE_MIB as MAX_SOURCE_MIB};
type Result<T> = std::result::Result<T, String>;

/// written into a database). The week, shifts and exceptions come from `clndr_data` exactly as an import reads them; the
/// conversions from `hours` = day_hr_cnt, week_hr_cnt, month_hr_cnt, year_hr_cnt (the standard 8 / 40 / 172 / 2000 where blank).
pub fn compat_calendar_row(id: &str, clndr_data: &str, hours: [Option<&str>; 4]) -> Result<Calendar> {
    let parsed = calendar::weekly(clndr_data).map_err(|e| format!("Calendar {id}: {e}"))?;
    let read = |value: Option<&str>, default: u32, name: &str| -> Result<Hours> {
        match value.map(str::trim).filter(|v| !v.is_empty()) {
            None => Ok(Hours::from_minutes(default * 60)),
            Some(text) => match text.parse::<f64>() {
                Ok(h) if h.is_finite() && h > 0.0 && h * 60.0 <= f64::from(u32::MAX) => Ok(Hours::from_minutes((h * 60.0).round() as u32)),
                _ => Err(format!("Calendar {id}: CALENDAR.{name} {text:?} is not a positive number of hours")),
            },
        }
    };
    Ok(Calendar {
        id: format!("Source calendar {id}"),
        working_weekdays: parsed.weekdays,
        work_intervals: parsed.intervals,
        weekday_intervals: parsed.weekday_intervals,
        exceptions: parsed.exceptions,
        hours_per_day: read(hours[0], 8, "day_hr_cnt")?,
        hours_per_week: read(hours[1], 40, "week_hr_cnt")?,
        hours_per_month: read(hours[2], 172, "month_hr_cnt")?,
        hours_per_year: read(hours[3], 2000, "year_hr_cnt")?,
        calendar_type: None,
        base_calendar_id: None,
        personal: false,
        mspdi_exceptions: vec![],
    })
}

/// These calculation choices are not established by the supported XER columns.
/// The caller must supply them explicitly; no machine/user preference is read.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImportContext {
    pub automatic_scheduling: bool,
    pub level_during_scheduling: bool,
    pub recalculate_assignment_costs: bool,
    pub admin_use_assigned_calendar_conversions: bool,
}
impl ImportContext {
    pub fn from_settings(s: &ScheduleSettings) -> Self {
        Self {
            automatic_scheduling: s.automatic_scheduling,
            level_during_scheduling: s.level_during_scheduling,
            recalculate_assignment_costs: s.recalculate_assignment_costs,
            admin_use_assigned_calendar_conversions: s.admin_use_assigned_calendar_conversions,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct ImportReport {
    pub profile: &'static str,
    pub source_version: String,
    pub source_sha256: String,
    pub source_bytes: usize,
    pub project_id: String,
    pub activities: usize,
    pub relationships: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub interproject_relationships: Vec<InterprojectRelationship>,
    pub identity_maps: BTreeMap<String, BTreeMap<String, String>>,
    pub interpreted_columns: BTreeMap<String, BTreeSet<String>>,
    pub archived_columns: BTreeMap<String, Vec<String>>,
    pub archived_tables: BTreeMap<String, usize>,
    pub calculation_blockers: Vec<String>,
    /// Global calendars, resources and roles of the file matched against the database it goes into.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub global_data: Vec<GlobalUse>,
    pub local_context: ImportContext,
    pub notes: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct Preview {
    pub document: ProjectDocument,
    pub report: ImportReport,
}
struct Reader<'a> {
    xer: &'a XerDocument,
    used: RefCell<BTreeMap<String, BTreeSet<String>>>,
}
impl Reader<'_> {
    fn context(t: &Table, row: &[String]) -> String {
        let key = [
            "task_code",
            "wbs_short_name",
            "proj_short_name",
            "task_pred_id",
            "clndr_id",
            "proj_id",
        ]
.iter()
.find_map(|key| {
            t.field(key)
.ok()
.map(|i| row[i].chars().take(64).collect::<String>())
        });
        format!(
            "{} record {}",
            t.name,
            key.as_deref().unwrap_or("(unidentified)")
)
    }
    fn get<'a>(&self, t: &Table, row: &'a [String], field: &str) -> Result<&'a str> {
        let index = t
.field(field)
.map_err(|e| format!("{}: {e}", Self::context(t, row)))?;
        self.used
.borrow_mut()
.entry(t.name.clone())
.or_default()
.insert(field.into());
        Ok(&row[index])
    }
    fn optional<'a>(&self, t: &Table, row: &'a [String], field: &str) -> Result<Option<&'a str>> {
        if t.fields.iter().any(|f| f == field) {
            self.get(t, row, field).map(Some)
        } else {
            Ok(None)
        }
    }
    fn one(&self, name: &str) -> Result<(&Table, &[String])> {
        let table = self.xer.table(name)?;
        if table.rows.len() != 1 {
            return Err(format!("{name}: exactly one record is supported"));
        }
        Ok((table, &table.rows[0]))
    }
    #[allow(dead_code)]
    fn empty(&self, t: &Table, row: &[String], fields: &str) -> Result<()> {
        for f in fields.split_whitespace() {
            if self.optional(t, row, f)?.is_some_and(|v| !v.is_empty()) {
                return Err(format!(
                    "{}.{}: populated input is not represented by this import profile",
                    Self::context(t, row),
                    f
));
            }
        }
        Ok(())
    }
}
// Parse exact integral decimal text, without floating-point rounding or exponent
// acceptance. Fractional durations/lags are rejected, never truncated.
fn integer(value: &str) -> Result<i64> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty() || !fraction.bytes().all(|b| b == b'0') {
        return Err(format!(
            "Expected exact whole-hour/integer value, got {value:?}"
));
    }
    whole
.parse()
.map_err(|_| format!("Invalid integer {value:?}"))
}
fn flag(value: &str) -> Result<bool> {
    match value {
        "Y" => Ok(true),
        "N" => Ok(false),
        _ => Err(format!("Expected explicit Y/N, got {value:?}")),
    }
}
/// SCHEDOPTIONS sched_retained_logic / sched_progress_override as the 22.12 release's schedule log
/// names them: N/N Actual Dates, Y/N Retained Logic, N/Y Progress Override (gentrial1), and
/// Y/Y Retained Logic: the retained-logic flag wins (gentrial1-02, -04 and -09 logs, test
fn progress_mode(retained: bool, override_progress: bool) -> &'static str {
    match (retained, override_progress) {
        (true, _) => "retained_logic",
        (false, true) => "progress_override",
        (false, false) => "actual_dates",
    }
}
#[cfg(test)]
mod progress_mode_tests {
    #[test]
    fn both_flags_set_schedule_with_retained_logic_as_compat_logs() {
        assert_eq!(super::progress_mode(true, true), "retained_logic");
        assert_eq!(super::progress_mode(true, false), "retained_logic");
        assert_eq!(super::progress_mode(false, true), "progress_override");
        assert_eq!(super::progress_mode(false, false), "actual_dates");
    }
}
/// The standard behaviour writes "YYYY-MM-DD HH:MM"; whole-minute seconds are accepted.
fn xer_date(value: &str) -> Result<Option<String>> {
    if value.is_empty() {
        return Ok(None);
    }
    // The standard behaviour accepts date-only XER values; the retained source keeps the original bytes.
    if value.len() == 10 {
        let day = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
.map_err(|_| format!("Invalid XER date {value:?}"))?;
        if day.format("%Y-%m-%d").to_string() != value {
            return Err(format!("Invalid XER date {value:?}"));
        }
        return Ok(Some(format!("{value} 00:00")));
    }
    let text = value.strip_suffix(":00").filter(|v| v.len() == 16).unwrap_or(value);
    chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Invalid XER date {value:?}"))?;
    Ok(Some(text.to_owned()))
}
/// The earliest activity date of the project in the file (actual, planned, early or remaining start), read as the standard behaviour loads a
/// date; None when there is none. The stand-in for a project whose file gives neither Planned Start nor Data Date.
fn earliest_file_date(xer: &XerDocument, pid: &str) -> Option<String> {
    let table = xer.table("TASK").ok()?;
    let project = table.field("proj_id").ok();
    let columns: Vec<usize> = ["act_start_date", "target_start_date", "early_start_date", "restart_date"]
.iter()
.filter_map(|c| table.field(c).ok())
.collect();
    table
.rows
.iter()
.filter(|row| project.is_none_or(|i| row.get(i).is_none_or(|v| v.is_empty() || v == pid)))
.flat_map(|row| columns.iter().filter_map(|&i| row.get(i)))
.filter_map(|value| xer_date(value).ok().flatten())
.min()
}
fn planned_finish_date(value: &str) -> Result<Option<String>> {
    let Some(text) = xer_date(value)? else { return Ok(None); };
    let parsed = chrono::NaiveDateTime::parse_from_str(&text, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Invalid planned finish {value:?}"))?;
    if !(1..=9999).contains(&chrono::Datelike::year(&parsed))
        || parsed.format("%Y-%m-%d %H:%M").to_string() != text {
        return Err(format!("Invalid planned finish {value:?}"));
    }
    Ok(Some(text))
}

/// True when the retained file the standard behaviour never scheduled: no TASK of the project carries an early start date (the standard export after a Schedule always
/// does; the generated inputs do not). changes a Fixed Units / Fixed Units/Time Remaining Duration to its remaining units over the
/// Units/Time at its first Schedule (updprog3, rsn / upp3 / upp4); a file it already scheduled keeps the one stored (fuzz re-measures).
pub fn retained_unscheduled(document: &sam_domain::workspace::ProjectDocument) -> bool {
    let Some(source) = &document.source_xer else { return false };
    let Ok((xer, project)) = crate::retained_project(source, Some(&document.input.project.id)) else { return false };
    let Ok(task) = xer.table("TASK") else { return false };
    let (Ok(owner), Ok(early)) = (task.field("proj_id"), task.field("early_start_date")) else {
        // The XML projection has no early date columns. A dated source
        // already includes its curve adjustment. Do not spread it again.
        if let Ok(Some(bytes)) = crate::xml_import::retained_xml(source) {
            return !crate::xml_import::has_remaining_dates(bytes);
        }
        return true;
    };
    !task.rows.iter().filter(|row| row[owner] == project).any(|row| !row[early].trim().is_empty())
}

/// Retained TASK target dates indexed by source activity code for the current project.
pub fn retained_planned_dates(
    document: &sam_domain::workspace::ProjectDocument,
) -> Result<BTreeMap<String, (Option<String>, Option<String>)>> {
    let Some(source) = &document.source_xer else { return Ok(BTreeMap::new()) };
    let (xer, project) = crate::retained_project(source, Some(&document.input.project.id))?;
    let task = xer.table("TASK")?;
    let owner = task.field("proj_id")?;
    let code = task.field("task_code")?;
    let start = task.field("target_start_date").ok();
    let finish = task.field("target_end_date").ok();
    let mut dates = BTreeMap::new();
    for row in task.rows.iter().filter(|row| row[owner] == project) {
        let date = |column: Option<usize>| column.and_then(|i| planned_finish_date(&row[i]).ok().flatten());
        if dates.insert(row[code].clone(), (date(start), date(finish))).is_some() {
            return Err("Duplicate retained TASK code in the project".into());
        }
    }
    Ok(dates)
}

/// The task ids with an assignment that drives its activity's dates (TASKRSRC rollup_dates_flag Y).
/// Rows the load took out for naming a resource the file does not define count too (`XerDocument::assignment_tables`).
fn driving_task_ids(xer: &XerDocument) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for table in xer.assignment_tables() {
        let (Ok(task), Ok(flag), Ok(units)) = (table.field("task_id"), table.field("rollup_dates_flag"), table.field("target_qty")) else { continue };
        // assignments held 0 units over planned dates that span fewer hours.
        out.extend(table.rows.iter()
.filter(|r| r[flag].trim() == "Y" && r[units].trim().parse::<f64>().is_ok_and(|u| u > 0.0))
.map(|r| r[task].trim().to_owned()));
    }
    out
}

/// The longest remaining duration of each activity's assignments, in whole minutes (TASKRSRC remain_qty over
/// remain_qty_per_hr, rounded to the minute), with the resource calendars (RSRC clndr_id, blank for a resource without
/// one) of the rows that count, by TASK task_id. Rows without a positive rate or a readable number, and rows with an
/// assignment lag, give none.
/// XML export must use the same rates and rounding as opening the calculated file.
pub(crate) fn assignment_remaining(xer: &XerDocument) -> BTreeMap<String, (u32, BTreeSet<String>)> {
    let mut out = BTreeMap::new();
    for table in xer.assignment_tables() {
        assignment_remaining_of(xer, table, &mut out);
    }
    out
}

/// One assignment table's rows for `assignment_remaining`: the loaded TASKRSRC table, or the rows the load took out.
fn assignment_remaining_of(xer: &XerDocument, table: &Table, out: &mut BTreeMap<String, (u32, BTreeSet<String>)>) {
    let resource_calendars: BTreeMap<String, String> = xer.table("RSRC").ok().map(|t| {
        let (id, cal) = (t.field("rsrc_id").ok(), t.field("clndr_id").ok());
        t.rows.iter().filter_map(|r| Some((r[id?].trim().to_owned(), cal.map(|c| r[c].trim().to_owned()).unwrap_or_default()))).collect()
    }).unwrap_or_default();
    let column = |row: &[String], name: &str| table.field(name).ok().map(|i| row[i].trim().to_owned()).unwrap_or_default();
    for row in &table.rows {
        let lagged = ["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter()
.any(|f| column(row, f).parse::<f64>().is_ok_and(|v| v != 0.0));
        let (Ok(units), Ok(rate)) = (column(row, "remain_qty").parse::<f64>(), column(row, "remain_qty_per_hr").parse::<f64>()) else { continue };
        if lagged || !(units > 0.0 && rate > 0.0 && units.is_finite() && rate.is_finite()) {
            continue;
        }
        let minutes = (units / rate * 60.0).round();
        if minutes > 0.0 && minutes < f64::from(u32::MAX) {
            let entry = out.entry(column(row, "task_id")).or_insert((0u32, BTreeSet::new()));
            entry.0 = entry.0.max(minutes as u32);
            entry.1.insert(resource_calendars.get(&column(row, "rsrc_id")).cloned().unwrap_or_default());
        }
    }
}

/// `assignment_remaining` with the lag added to each row's remaining units over Units/Time (lagged rows included): the longest
/// assignment's span from the activity's start (the 25.12 release probe5 case7-linkN). A row without a lag gives what `assignment_remaining` does.
fn lagged_assignment_remaining(xer: &XerDocument) -> BTreeMap<String, u32> {
    let mut out: BTreeMap<String, u32> = BTreeMap::new();
    for table in xer.assignment_tables() {
        let column = |row: &[String], name: &str| table.field(name).ok().map(|i| row[i].trim().to_owned()).unwrap_or_default();
        for row in &table.rows {
            let (Ok(units), Ok(rate)) = (column(row, "remain_qty").parse::<f64>(), column(row, "remain_qty_per_hr").parse::<f64>()) else { continue };
            if !(units > 0.0 && rate > 0.0 && units.is_finite() && rate.is_finite()) {
                continue;
            }
            let lag = ["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter()
.find_map(|f| column(row, f).parse::<f64>().ok().filter(|v| *v != 0.0)).unwrap_or(0.0).max(0.0);
            let minutes = ((units / rate + lag) * 60.0).round();
            if minutes > 0.0 && minutes < f64::from(u32::MAX) {
                let entry = out.entry(column(row, "task_id")).or_insert(0);
                *entry = (*entry).max(minutes as u32);
            }
        }
    }
    out
}

/// Whether every assignment of the task has remaining units, no lag and no dates of its own, and its crew's calendar (the activity's when
/// the resource has none) works no time between `from` and `to` (`from` the data date, `to` the activity's own finish): the Resource
/// Dependent activity the standard behaviour reads as zero duration (the 25.12 release probe5 p5).
fn crew_idle_in_window(xer: &XerDocument, task_id: &str, resolved_of: &BTreeMap<String, Calendar>, activity_calendar: &Calendar, from: &str, to: &str) -> bool {
    let crews: BTreeMap<String, String> = xer.table("RSRC").ok().map(|t| {
        let (id, cal) = (t.field("rsrc_id").ok(), t.field("clndr_id").ok());
        t.rows.iter().filter_map(|r| Some((r[id?].trim().to_owned(), cal.map(|c| r[c].trim().to_owned()).unwrap_or_default()))).collect()
    }).unwrap_or_default();
    let mut any = false;
    for table in xer.assignment_tables() {
        let column = |row: &[String], name: &str| table.field(name).ok().map(|i| row[i].trim().to_owned()).unwrap_or_default();
        for row in table.rows.iter().filter(|row| column(row, "task_id") == task_id) {
            let nonzero = |name: &str| column(row, name).parse::<f64>().is_ok_and(|v| v != 0.0);
            if nonzero("relag_drtn_hr_cnt") || nonzero("target_lag_drtn_hr_cnt")
                || ["target_start_date", "target_end_date", "restart_date", "reend_date"].iter().any(|f| !column(row, f).is_empty())
                || column(row, "rsrc_id").is_empty()
            {
                return false;
            }
            let units = column(row, "remain_qty").parse::<f64>().unwrap_or(0.0);
            if units <= 0.0 {
                continue;
            }
            let crew = crews.get(&column(row, "rsrc_id")).filter(|id| !id.is_empty()).and_then(|id| resolved_of.get(id)).unwrap_or(activity_calendar);
            match crate::near::working_minutes_between(crew, from, to) {
                Ok(0) => any = true,
                _ => return false,
            }
        }
    }
    any
}

fn constraint_kind(compat: &str) -> Result<&'static str> {
    Ok(match compat {
        "CS_MSO" => "sam_start_on_v1",
        "CS_MSOA" => "sam_start_on_or_after_v1",
        "CS_MSOB" => "sam_start_on_or_before_v1",
        "CS_MEO" => "sam_finish_on_v1",
        "CS_MEOA" => "sam_finish_on_or_after_v1",
        "CS_MEOB" => "sam_finish_on_or_before_v1",
        "CS_MANDSTART" => "sam_mandatory_start_v1",
        "CS_MANDFIN" => "sam_mandatory_finish_v1",
        v => return Err(format!("TASK constraint type {v:?} is not supported")),
    })
}
fn mapped(value: &str, known: &[(&str, &str)]) -> String {
    known
.iter()
.find(|(key, _)| *key == value)
.map(|(_, v)| (*v).into())
.unwrap_or_else(|| format!("source:{value}"))
}
/// The estimation weights a file carries (PROJWBS.est_wt, TASK.est_wt) as SAM's top-down record. A
/// blank value and a weight of 1 are the default and store nothing; a weight SAM cannot hold exactly
/// (a sign, an exponent, more than four decimals) refuses the import rather than rounding.
fn estimation_weights(
    wbs: &[(&str, &str)], wbs_map: &BTreeMap<String, String>, tasks: &[(&str, &str)], task_map: &BTreeMap<String, String>,
    history: Vec<sam_domain::top_down::SavedEstimate>,
) -> Result<Vec<serde_json::Value>> {
    fn weight(table: &str, record: &str, raw: &str) -> Result<Option<String>> {
        let mut text = raw.trim().to_owned();
        if text.is_empty() {
            return Ok(None);
        }
        if text.contains('.') {
            text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
            if text.is_empty() {
                text = "0".into();
            }
        }
        sam_domain::top_down::parse_weight(&text).map_err(|e| format!("{table}.est_wt of record {record}: {e}"))?;
        Ok((text != sam_domain::top_down::DEFAULT_WEIGHT).then_some(text))
    }
    let mut store = sam_domain::top_down::Store::default();
    for (record, raw) in wbs {
        if let Some(w) = weight("PROJWBS", record, raw)? {
            store.wbs_weights.insert(lookup(wbs_map, record, "WBS")?.into(), w);
        }
    }
    for (record, raw) in tasks {
        if let Some(w) = weight("TASK", record, raw)? {
            store.activity_weights.insert(lookup(task_map, record, "activity")?.into(), w);
        }
    }
    store.history = history;
    sam_domain::top_down::record(&store)
}

/// estimates, in the file's order. The resource is named by its RSRC.rsrc_short_name. A row SAM cannot hold (a
/// bottom-up or material estimate, a WBS element or resource the file does not name, a value it cannot read) stays in
/// the original source only and is named in the notes; it never refuses the import.
fn estimate_history(
    r: &Reader<'_>, xer: &XerDocument, pid: &str, wbs_map: &BTreeMap<String, String>, notes: &mut Vec<String>,
) -> Result<Vec<sam_domain::top_down::SavedEstimate>> {
    use sam_domain::top_down::{EstimateInput, FunctionPoints, Method, SavedEstimate, UnitKind, number_from_compat, whole_for_compat};
    let Ok(et) = xer.table("PROJEST") else { return Ok(vec![]) };
    let resources: BTreeMap<String, String> = match xer.table("RSRC") {
        Ok(rt) => rt.rows.iter().filter_map(|row| Some((r.get(rt, row, "rsrc_id").ok()?.to_owned(), r.get(rt, row, "rsrc_short_name").ok()?.to_owned()))).collect(),
        Err(_) => BTreeMap::new(),
    };
    let mut out: Vec<SavedEstimate> = vec![];
    for row in &et.rows {
        if r.optional(et, row, "proj_id")?.is_some_and(|p| p != pid) {
            continue;
        }
        let cell = |column: &str| -> Result<String> { Ok(r.optional(et, row, column)?.unwrap_or_default().trim().to_owned()) };
        let id = cell("proj_est_id")?;
        let name = cell("est_name")?;
        let or_zero = |text: String| if text.is_empty() { "0".to_owned() } else { text };
        let read = || -> std::result::Result<SavedEstimate, String> {
            let wbs = cell("wbs_id")?;
            let scope_wbs = wbs_map.get(&wbs).cloned().ok_or_else(|| format!("names WBS record {wbs:?}, which is not in this project"))?;
            let kind = UnitKind::from_compat(&cell("rsrc_type")?)?;
            let method = Method::from_compat(&cell("est_type")?)?;
            let resource_id = match cell("rsrc_id")? {
                rsrc if rsrc.is_empty() => None,
                rsrc => Some(resources.get(&rsrc).cloned().ok_or_else(|| format!("names resource record {rsrc:?}, which is not in this file"))?),
            };
            let units = match cell("est_qty")? {
                q if q.is_empty() => "0".to_owned(),
                q => number_from_compat(&q, 2, "Estimated Units")?,
            };
            let adjustment = match cell("adj_mult_pct")? {
                a if a.is_empty() || a == "0" => None,
                a => Some(number_from_compat(&a, 2, "Adjustment Factor")?),
            };
            let function_points = match method {
                Method::FunctionPoint => Some(FunctionPoints {
                    unadjusted_count: or_zero(whole_for_compat(&cell("fp_unadj_cnt")?)),
                    total_degree_of_influence: or_zero(whole_for_compat(&cell("fp_cmplx_value")?)),
                    average_productivity: match cell("fp_prod_avg_value")? {
                        p if p.is_empty() => "0".to_owned(),
                        p => number_from_compat(&p, 4, "FP/Person-Month")?,
                    },
..FunctionPoints::default()
                }),
                Method::PriorExperience => None,
            };
            let input = EstimateInput {
                scope_wbs,
                kind,
                resource_id,
                method,
                estimated_units: if method == Method::PriorExperience { units } else { String::new() },
                function_points,
                adjustment_percent: adjustment,
            };
            sam_domain::top_down::check_values(&input)?;
            let date = cell("est_date")?;
            sam_domain::wbs_details::valid_date(&date).map_err(|e| format!("est_date {e}"))?;
            let name = if name.is_empty() { format!("Estimate {id}") } else { name.chars().take(sam_domain::top_down::MAX_NAME_CHARS).collect() };
            let assumptions: String = cell("est_notes")?.chars().take(sam_domain::top_down::MAX_NOTES_CHARS).collect();
            let total_activities = cell("est_task_cnt")?.parse::<usize>().unwrap_or(0);
            let key = if id.is_empty() || out.iter().any(|h| h.id == id) { (out.len() + 1).to_string() } else { id.clone() };
            Ok(SavedEstimate { id: key, name, notes: assumptions, input, total_activities, date, applied: cell("applied_flag")? == "Y" })
        };
        match read() {
            Ok(saved) => out.push(saved),
            Err(reason) => notes.push(format!("PROJEST record {id} ({name:?}): {reason}; it stays in the original source only.")),
        }
    }
    Ok(out)
}
/// `values` holds every value already in `map` (only this function writes either), so a repeated
/// 50,000-activity XER quadratic, at import and at every retained-source check).
fn unique(
    map: &mut BTreeMap<String, String>,
    values: &mut BTreeSet<String>,
    key: &str,
    value: &str,
    kind: &str,
) -> Result<()> {
    if key.is_empty()
        || value.is_empty()
        || values.contains(value)
        || map.insert(key.into(), value.into()).is_some()
    {
        return Err(format!(
            "Empty or duplicate {kind} identity/code (record {key:?}, code {value:?}); no IDs were merged"
));
    }
    values.insert(value.into());
    Ok(())
}
fn lookup<'a>(map: &'a BTreeMap<String, String>, id: &str, kind: &str) -> Result<&'a str> {
    map.get(id)
.map(String::as_str)
.ok_or_else(|| format!("Unknown {kind} reference {id:?}"))
}
/// UI-02: each WBS element's WBS category value, PROJWBS.phase_id named through the PHASE table (the standard WBS category
/// dictionary, phase_id and phase_name). A reference with no PHASE row, or a name outside SAM's category-name rule,
/// is kept in the retained source only and named in the notes, never dropped silently. A file without the column
/// has no values.
fn wbs_categories(
    r: &Reader<'_>, xer: &XerDocument, wt: &Table, wbs_map: &BTreeMap<String, String>, notes: &mut Vec<String>,
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    if !wt.fields.iter().any(|f| f == "phase_id") {
        return Ok(out);
    }
    let mut phases: Option<BTreeMap<String, String>> = None;
    for w in &wt.rows {
        let Some(phase) = r.optional(wt, w, "phase_id")?.filter(|v| !v.is_empty()) else { continue };
        let id = r.get(wt, w, "wbs_id")?;
        let sam_id = lookup(wbs_map, id, "WBS")?;
        if phases.is_none() {
            let mut names = BTreeMap::new();
            if let Ok(pt) = xer.table("PHASE") {
                for row in &pt.rows {
                    names.insert(r.get(pt, row, "phase_id")?.to_owned(), r.get(pt, row, "phase_name")?.to_owned());
                }
            }
            phases = Some(names);
        }
        match phases.as_ref().and_then(|p| p.get(phase)) {
            None => notes.push(format!(
                "WBS {sam_id}: its WBS category (PROJWBS.phase_id {phase}) names no PHASE record in this file; it stays in the original source only."
)),
            Some(value) => match sam_domain::categories::valid_name("WBS category value", value) {
                Ok(()) => { out.insert(sam_id.to_owned(), value.clone()); }
                Err(reason) => notes.push(format!("WBS {sam_id}: its WBS category stays in the original source only. {reason}")),
            },
        }
    }
    Ok(out)
}

/// anticip_end_date; every release's layout carries the three). The project's own element takes the project's
/// Status, so only its anticipated dates are read. An element at the standard new-element values (Active, no dates) stores
/// nothing, and a file with nothing else gives no map at all (so older files and their re-imports keep their exact
/// documents). A status code or date SAM cannot read stays in the original source only and is named in the notes.
fn wbs_details(
    r: &Reader<'_>, wt: &Table, wbs_map: &BTreeMap<String, String>, root: &str, notes: &mut Vec<String>,
) -> Result<Option<BTreeMap<String, sam_domain::wbs_details::WbsDetails>>> {
    use sam_domain::wbs_details::{WbsDetails, WbsStatus, valid_date};
    let mut out = BTreeMap::new();
    for w in &wt.rows {
        let id = r.get(wt, w, "wbs_id")?;
        let sam_id = lookup(wbs_map, id, "WBS")?;
        let mut details = WbsDetails::default();
        if id != root
            && let Some(code) = r.optional(wt, w, "status_code")?.filter(|v| !v.trim().is_empty())
        {
            match WbsStatus::from_xer_code(code) {
                Some(status) => details.status = status,
                None => notes.push(format!("WBS {sam_id}: its status (PROJWBS.status_code {code:?}) is not one of the valid WBS statuses; it stays in the original source only.")),
            }
        }
        for (column, slot) in [("anticip_start_date", &mut details.anticipated_start), ("anticip_end_date", &mut details.anticipated_finish)] {
            let Some(text) = r.optional(wt, w, column)?.map(str::trim).filter(|v| !v.is_empty()) else { continue };
            match valid_date(text) {
                Ok(()) => *slot = Some(text.to_owned()),
                Err(reason) => notes.push(format!("WBS {sam_id}: PROJWBS.{column} {reason}; it stays in the original source only.")),
            }
        }
        if !details.is_default() {
            out.insert(sam_id.to_owned(), details);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

/// ev_etc_user_value; the project's own element holds the project's) as SAM's WBS technique records
/// (`sam_domain::finance::record_from_compat`). An element at the standard new-element values (Activity percent complete, ETC =
/// remaining) stores nothing, so older files and their re-imports keep their exact documents; a file without the
/// columns (an old layout) gives nothing. A code or value SAM cannot read stays in the original source only and is
/// named in the notes.
fn wbs_techniques(r: &Reader<'_>, wt: &Table, wbs_map: &BTreeMap<String, String>, notes: &mut Vec<String>) -> Result<Vec<serde_json::Value>> {
    let mut out = vec![];
    for w in &wt.rows {
        let id = r.get(wt, w, "wbs_id")?;
        let sam_id = lookup(wbs_map, id, "WBS")?;
        let cell = |column: &str| -> Result<String> { Ok(r.optional(wt, w, column)?.unwrap_or_default().trim().to_owned()) };
        let (compute, user_pct, etc, etc_value) = (cell("ev_compute_type")?, cell("ev_user_pct")?, cell("ev_etc_compute_type")?, cell("ev_etc_user_value")?);
        let mut note = |reason: String| notes.push(format!("WBS {sam_id}: its earned value setting (PROJWBS) {reason}; it stays in the original source only."));
        if let Some(record) = sam_domain::finance::record_from_compat(sam_id, &compute, &user_pct, &etc, &etc_value, &mut note) {
            out.push(serde_json::to_value(record).map_err(|e| e.to_string())?);
        }
    }
    Ok(out)
}

fn belongs(reader: &Reader<'_>, t: &Table, row: &[String], pid: &str) -> Result<()> {
    if reader.get(t, row, "proj_id")? != pid {
        return Err(format!(
            "{} contains another project; multi-project import is not supported",
            t.name
));
    }
    Ok(())
}

/// No file writes or workspace mutation. Imported result/date columns are only
/// archived, never converted into a CalculatedSchedule.
pub fn preview(bytes: Vec<u8>, encoding: TextEncoding, context: ImportContext) -> Result<Preview> {
    let mut preview = preview_source(bytes, encoding, context)?;
    preview.report.include_calculation_check(&preview.document.input, &preview.document.settings);
    Ok(preview)
}

impl ImportReport {
    pub fn include_calculation_check(&mut self, input: &ProjectSnapshot, settings: &ScheduleSettings) {
        // The standard behaviour imports relationship loops and reports them when it schedules (Schedule Log, Errors); the report says so
        // in those words (real-cca-16146: 97 activities in 7 loops).
        let loops = sam_domain::schedule::relationship_loops(input);
        if !loops.is_empty() {
            let count: usize = loops.iter().map(Vec::len).sum();
            self.notes.push(format!(
                "Relationship loops: {count} activities in {} loop(s). Schedule stops on them and lists them under Activities that have invalid relationship loops, as the Schedule Log does.",
                loops.len()
));
            self.calculation_blockers.push(format!("Calculation profile: {count} activities have invalid relationship loops"));
            self.calculation_blockers.sort_unstable();
            return;
        }
        if let Err(error) = sam_engine::calculate(input, settings) {
            self.calculation_blockers.push(format!("Calculation profile: {error}"));
            self.calculation_blockers.sort_unstable();
        }
    }
}

/// Project the retained source and report unmodeled source records. Scheduling
/// must check the current document separately, since it may have been edited.
/// The Preview of a retained file, kept for the last file it was made from. Opening a project, the check of
/// its saved results, the typing of its assignments and an export each ask for the same Preview of the same bytes;
/// reading and projecting a large XER again for each cost seconds. The key is the file's own SHA-256 with the
/// encoding and the four settings the projection reads, so a cached answer is the one a fresh projection gives.
pub fn preview_source_cached(bytes: &[u8], encoding: TextEncoding, context: &ImportContext) -> Result<std::sync::Arc<Preview>> {
    // An import into a database that holds the file's calendars, resources or roles projects against them: no sharing.
    if global_data::current().is_some() {
        return preview_source(bytes.to_vec(), encoding, context.clone()).map(std::sync::Arc::new);
    }
    static LAST: sam_domain::recent::Recent<std::sync::Arc<Preview>> = sam_domain::recent::Recent::one();
    let key = format!("{:?}", (
        sam_domain::sha256(bytes),
        matches!(encoding, TextEncoding::Utf8),
        [context.automatic_scheduling, context.level_during_scheduling, context.recalculate_assignment_costs, context.admin_use_assigned_calendar_conversions],
));
    if let Some(preview) = LAST.get("", &key) { return Ok(preview); }
    let preview = std::sync::Arc::new(preview_source(bytes.to_vec(), encoding, context.clone())?);
    LAST.put("", key, bytes.len(), preview.clone());
    Ok(preview)
}

pub fn preview_source(bytes: Vec<u8>, encoding: TextEncoding, context: ImportContext) -> Result<Preview> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(format!("Semantic XER import limit exceeded ({MAX_SOURCE_MIB} MiB); original file is unchanged"));
    }
    let (encoding, encoding_note) = encoding.for_import(&bytes);
    let encoding_name = match encoding {
        TextEncoding::Utf8 => "utf8",
        TextEncoding::Windows1252 => "windows1252",
    };
    // Admission and projection use the stamp as written. The source bytes
    // are retained independently of the projected fields.
    let (mut xer, mut import_notes) = XerDocument::parse_as_compat_loads(bytes, encoding)?;
    if let Some(note) = encoding_note {
        import_notes.insert(0, note);
    }
    global_merge::merge_same_name_globals(&mut xer, &mut import_notes);
    loading::as_compat_loads(&mut xer, &mut import_notes)?;
    project_tables(&xer, context, Some(encoding_name), None, import_notes)
}

/// Project rows read through a database provider without applying XER file-loading defaults
/// or attaching the snapshot as an original XER. Settings absent from the database are
/// supplied by the caller and the resulting model is for read-only Preview.
pub(crate) fn preview_database_tables(
    tables: &XerDocument,
    settings: ScheduleSettings,
) -> Result<Preview> {
    let context = ImportContext::from_settings(&settings);
    let mut preview = project_tables(tables, context, None, Some(settings), vec![])?;
    preview.document.input.origin = "Read-only database snapshot".into();
    preview.document.input.case_id = format!("DB-{}", &preview.report.source_sha256[..16]);
    preview.report.profile = "database-read-preview-v1";
    preview.report.notes.insert(0, "Source rows and unmodeled tables are listed in the database Preview. Database schedule options and calculated results are not inferred.".into());
    preview.report.calculation_blockers.push("A database Preview has no verified scheduling options or reviewed workspace admission".into());
    Ok(preview)
}

fn project_tables(
    xer: &XerDocument,
    context: ImportContext,
    encoding_name: Option<&str>,
    database_settings: Option<ScheduleSettings>,
    mut import_notes: Vec<String>,
) -> Result<Preview> {
    let database = database_settings.is_some();
    let mut hour_fields = XerHours::default();
    let r = Reader {
        xer,
        used: RefCell::new(BTreeMap::new()),
    };
    let (pt, p) = r.one("PROJECT")?;
    let pid = r.get(pt, p, "proj_id")?;
    let project_id = r.get(pt, p, "proj_short_name")?.to_owned();
    if !flag(r.get(pt, p, "project_flag")?)? {
        return Err("EPS records cannot be imported as projects".into());
    }
    let calendar_id = r.get(pt, p, "clndr_id")?;
    let ct = xer.table("CALENDAR")?;
    let mut required = BTreeSet::from([calendar_id.to_owned()]);
    // Calendars named only by resources are kept when readable, and skipped with
    // a note when not: source assignments are retained for separate review.
    // P01's resource calendars inherit from a base and have no week of their own.
    let mut resource_only = BTreeSet::new();
    for table_name in ["TASK", "RSRC", "TASKRSRC"] {
        if let Ok(table) = xer.table(table_name) {
            for row in &table.rows {
                if let Ok(index) = table.field("clndr_id") {
                    let id = &row[index];
                    if id.is_empty() {
                    } else if table_name == "TASK" {
                        required.insert(id.to_owned());
                    } else {
                        resource_only.insert(id.to_owned());
                    }
                }
            }
        }
    }
    let resource_only: BTreeSet<String> = resource_only.difference(&required).cloned().collect();
    let globals = if database { None } else { global_data::current() };
    let mut global_uses: Vec<GlobalUse> = vec![];
    let mut calendars: BTreeMap<String, Calendar> = BTreeMap::new();
    let mut calendar_map = BTreeMap::new();
    // The file's global (CA_Base) calendars imported so far, by name: the first one's ID.
    let mut file_globals: BTreeMap<String, String> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut kinds = BTreeMap::new();
    let mut bases = BTreeMap::new();
    // CALENDAR.rsrc_private Y: a personal resource calendar (SHIFTS-3).
    let mut personal = BTreeSet::new();
    // Activity and project calendars SAM could not read: each blocks Schedule.
    let mut unreadable_calendars: Vec<String> = Vec::new();
    // Codes no release writes in fields that drive dates (`stand_in`): each blocks Schedule.
    let mut unknown_codes: Vec<String> = Vec::new();
    for c in &ct.rows {
        let id = r.get(ct, c, "clndr_id")?;
        let name = r.get(ct, c, "clndr_name")?;
        if id.is_empty() || !seen.insert(id.to_owned()) { return Err("Empty or duplicate calendar ID".into()); }
        let mut parse = || -> Result<(Calendar, Vec<String>)> {
            let parsed = calendar::weekly(r.get(ct, c, "clndr_data")?)?;
            Ok((Calendar {
                id: format!("Calendar {id}: {name}"),
                working_weekdays: parsed.weekdays,
                work_intervals: parsed.intervals,
                weekday_intervals: parsed.weekday_intervals,
                exceptions: parsed.exceptions,
                // Part hours are the standard (gen1: 9.5 and 7.5 hours a day).
                hours_per_day: hour_fields.hours(r.get(ct, c, "day_hr_cnt")?, "CALENDAR.day_hr_cnt")?,
                hours_per_week: hour_fields.hours(r.get(ct, c, "week_hr_cnt")?, "CALENDAR.week_hr_cnt")?,
                hours_per_month: hour_fields.hours(r.get(ct, c, "month_hr_cnt")?, "CALENDAR.month_hr_cnt")?,
                hours_per_year: hour_fields.hours(r.get(ct, c, "year_hr_cnt")?, "CALENDAR.year_hr_cnt")?,
                calendar_type: None,
                base_calendar_id: None,
                personal: false,
                mspdi_exceptions: vec![],
            }, parsed.notes))
        };
        match parse() {
            Ok((mut value, notes)) => {
                let kind = r.optional(ct, c, "clndr_type")?.unwrap_or_default();
                if kind == "CA_Base" {
                    if let Some(globals) = &globals {
                        use global_data::{Decision, decide};
                        let existing = globals.calendars.iter().find(|e| e.name == name);
                        let key = name.to_owned();
                        // A global calendar this file has already imported under the same name is in the database by
                        // the time the next one is read, so the import action decides against it (the 25.12 release,
                        // a reference case and -02: two global "5 days, 8 hours" calendars, ids 100 and 40100 with
                        // different holidays; the standard behaviour kept one calendar with the first one's data, used by both projects;
                        if let Some(earlier) = existing.is_none().then(|| file_globals.get(name)).flatten() {
                            let differs = calendars.get(earlier).is_some_and(|e: &Calendar| !same_week(e, &value));
                            match decide(globals.calendar_action, true) {
                                Decision::UseExisting => {
                                    if let Some(e) = calendars.get(earlier) {
                                        take_calendar_data(&mut value, e);
                                    }
                                    global_uses.push(GlobalUse { kind: "calendar".into(), key, outcome: "reused existing".into(), differs });
                                }
                                Decision::UseFile => {
                                    if let Some(e) = calendars.get_mut(earlier) {
                                        take_calendar_data(e, &value);
                                    }
                                    global_uses.push(GlobalUse { kind: "calendar".into(), key, outcome: "updated existing".into(), differs });
                                }
                                Decision::Insert | Decision::Missing => global_uses.push(GlobalUse { kind: "calendar".into(), key, outcome: "inserted new".into(), differs: false }),
                            }
                        } else {
                        let differs = existing.is_some_and(|e| !same_week(&e.calendar, &value));
                        match decide(globals.calendar_action, existing.is_some()) {
                            Decision::UseExisting => {
                                take_calendar_data(&mut value, &existing.expect("matched").calendar);
                                global_uses.push(GlobalUse { kind: "calendar".into(), key, outcome: "reused existing".into(), differs });
                            }
                            Decision::UseFile => global_uses.push(GlobalUse { kind: "calendar".into(), key, outcome: "updated existing".into(), differs }),
                            Decision::Insert => global_uses.push(GlobalUse { kind: "calendar".into(), key, outcome: "inserted new".into(), differs: false }),
                            Decision::Missing => {
                                global_uses.push(GlobalUse { kind: "calendar".into(), key, outcome: "not imported".into(), differs: false });
                                if required.contains(id) {
                                    return Err(format!("Calendar {name:?} (ID {id}) is a global calendar the database does not hold, and the Calendars import action is Do Not Import"));
                                }
                                import_notes.push(format!("Calendar {name:?} (ID {id}) not imported (Do Not Import)"));
                                continue;
                            }
                        }
                        }
                    }
                    file_globals.entry(name.to_owned()).or_insert_with(|| id.to_owned());
                }
                import_notes.extend(notes.into_iter().map(|note| format!("Calendar {name:?} (ID {id}): {note}")));
                calendar_map.insert(id.to_owned(), value.id.clone());
                calendars.insert(id.to_owned(), value);
                kinds.insert(id.to_owned(), r.optional(ct, c, "clndr_type")?.unwrap_or_default().to_owned());
                bases.insert(id.to_owned(), r.optional(ct, c, "base_clndr_id")?.unwrap_or_default().to_owned());
                if r.optional(ct, c, "rsrc_private")? == Some("Y") {
                    personal.insert(id.to_owned());
                }
            }
            Err(e) if resource_only.contains(id) && e != calendar::LITERAL_24 => import_notes.push(format!("Skipped calendar {name:?} (ID {id}), named only by resources: {e}")),
            Err(e) if !required.contains(id) && !(resource_only.contains(id) && e == calendar::LITERAL_24) => import_notes.push(format!("Skipped unused calendar {name:?} (ID {id}): {e}")),
            Err(e) if database => return Err(format!("Calendar {name:?} (ID {id}): {e}")),
            // An activity or project calendar SAM cannot read no longer refuses a file the standard behaviour imports: the
            // project opens with the standard database default calendar standing in for it, the original file keeps the
            // calendar, and Schedule is blocked (`unreadable_calendars`), so no date is calculated on the stand-in.
            Err(e) => {
                // The 25.12 release schedules a project whose calendar it cannot read on a Monday to Friday 08:00 to 16:00 week (xf-unreadable-calendar:
                // every finish at 16:00), the same reading as a blank CalendarData.
                let week = calendar::weekly("")?;
                let value = Calendar {
                    id: format!("Calendar {id}: {name}"),
                    working_weekdays: week.weekdays,
                    work_intervals: week.intervals,
                    weekday_intervals: week.weekday_intervals,
                    exceptions: vec![],
                    hours_per_day: hour_fields.hours(r.get(ct, c, "day_hr_cnt")?, "CALENDAR.day_hr_cnt").unwrap_or(Hours::from_minutes(8 * 60)),
                    hours_per_week: hour_fields.hours(r.get(ct, c, "week_hr_cnt")?, "CALENDAR.week_hr_cnt").unwrap_or(Hours::from_minutes(40 * 60)),
                    hours_per_month: hour_fields.hours(r.get(ct, c, "month_hr_cnt")?, "CALENDAR.month_hr_cnt").unwrap_or(Hours::from_minutes(172 * 60)),
                    hours_per_year: hour_fields.hours(r.get(ct, c, "year_hr_cnt")?, "CALENDAR.year_hr_cnt").unwrap_or(Hours::from_minutes(2000 * 60)),
                    calendar_type: None,
                    base_calendar_id: None,
                    personal: false,
                    mspdi_exceptions: vec![],
                };
                import_notes.push(format!(
                    "Calendar {name:?} (ID {id}) could not be read ({e}). The original file keeps it; SAM uses the default calendar {:?} in its place and schedules on it (xf-unreadable-calendar: its dates end 16:00 on the default 8-hour day).",
                    loading::DEFAULT_CALENDAR_NAME
));
                // Not a Schedule blocker: The 25.12 release schedules such a project on its default calendar.
                if database {
                    unreadable_calendars.push(format!("Calendar {name:?} (ID {id}) could not be read: {e}"));
                }
                calendar_map.insert(id.to_owned(), value.id.clone());
                calendars.insert(id.to_owned(), value);
                kinds.insert(id.to_owned(), r.optional(ct, c, "clndr_type")?.unwrap_or_default().to_owned());
                bases.insert(id.to_owned(), String::new());
            }
        }
    }
    for id in required.iter().chain(&resource_only) {
        if !calendars.contains_key(id) && !resource_only.contains(id) {
            return Err(format!("Required calendar {id:?} is missing"));
        }
    }
    apply_calendar_types(&mut calendars, &kinds, &bases, &required, &seen, &mut import_notes)?;
    // lists all seven days in a calendar's DaysOfWeek (`calendar::weekly` requires them), and a calendar based on
    // a global calendar takes only that calendar's holidays and exceptions, never its workweek (the standard "Base Calendar
    // for Holidays and Exceptions"). So a day the file gives no shifts is the calendar's own day off, not the base's
    // Sunday; the 25.12 release starts none of the 585 unstarted activities on 6660 on a weekend, SAM started 318 there).
    for c in calendars.values_mut().filter(|c| c.base_calendar_id.is_some()) {
        for day in 1..=7 {
            if !c.working_weekdays.contains(&day) {
                c.weekday_intervals.entry(day).or_default();
            }
        }
    }
    if let Some(globals) = &globals {
        global_records(xer, globals, &mut global_uses);
        for u in &global_uses {
            import_notes.push(format!("Global {} {:?}: {}{} ({} action).", u.kind, u.key, u.outcome,
                if u.differs { "; the database's data differs from the file's" } else { "" },
                match u.kind.as_str() { "calendar" => globals.calendar_action, "resource" => globals.resource_action, "currency" => globals.currency_action, _ => globals.role_action }.label()));
        }
    }
    for (id, c) in &mut calendars {
        c.personal = personal.contains(id) && c.calendar_type == Some(sam_domain::calendars::CalendarType::Resource);
    }
    let calendar_of: BTreeMap<String, Calendar> = calendars.clone();
    // Each calendar with its base's holidays and exceptions applied, as counts working time (calcA, the 25.12 release fuzz s4043565
    // A1220 and s2836024 A1280: The standard behaviour kept the file's 16 h and 56 h where the span between its dates on the calendar without the
    // base's exceptions gave 21 h and 52 h).
    let resolved_of: BTreeMap<String, Calendar> = calendar_of.iter().map(|(id, c)| {
        let resolved = c.base_calendar_id.as_deref().and_then(|b| calendar_of.values().find(|x| x.id == b))
.and_then(|b| sam_domain::calendars::resolve(c, b).ok());
        (id.clone(), resolved.unwrap_or_else(|| c.clone()))
    }).collect();
    let calendar = calendars.remove(calendar_id).ok_or("Project calendar is missing")?;
    let additional_calendars = calendars.into_values().collect();
    let schedule_row = if database { None } else { Some(r.one("SCHEDOPTIONS")?) };
    let mut settings = if let Some(mut settings) = database_settings {
        settings.default_project = project_id.clone();
        settings.critical_method = critical_method(r.get(pt, p, "critical_path_type")?);
        let threshold = r.get(pt, p, "critical_drtn_hr_cnt")?;
        if !threshold.is_empty() {
            settings.critical_threshold_hours = i32::try_from(integer(threshold)?)
.map_err(|_| "Critical threshold is outside the model range")?;
        }
        settings
    } else {
        let (st, s) = schedule_row.ok_or("Missing scheduling options")?;
        belongs(&r, st, s, pid)?;
        let retained = flag(r.get(st, s, "sched_retained_logic")?)?;
        let override_progress = flag(r.get(st, s, "sched_progress_override")?)?;
        ScheduleSettings {
            origin: "XER fields plus explicitly supplied local calculation context".into(),
            ignore_external_relationships: match r.get(st, s, "sched_outer_depend_type")? {
                "SD_Both" => false,
                "SD_None" => true,
                v => {
                    stand_in(database, &mut unknown_codes, format!("Unsupported external relationship option {v:?}"))?;
                    false
                }
            },
            make_open_ended_critical: flag(r.get(st, s, "sched_open_critical_flag")?)?,
            use_expected_finish: flag(r.get(st, s, "sched_use_expect_end_flag")?)?,
            automatic_scheduling: context.automatic_scheduling,
            level_during_scheduling: context.level_during_scheduling,
            recalculate_assignment_costs: context.recalculate_assignment_costs,
            progress_mode: progress_mode(retained, override_progress).into(),
            start_to_start_lag_from: if flag(r.get(st, s, "sched_lag_early_start_flag")?)? {
                "early_start"
            } else {
                "actual_start"
            }
.into(),
            critical_method: critical_method(r.get(pt, p, "critical_path_type")?),
            critical_threshold_hours: critical_threshold(r.get(pt, p, "critical_drtn_hr_cnt")?, &mut import_notes)?,
            float_end_date: if flag(r.get(st, s, "sched_use_project_end_date_for_float")?)? {
                "each_project"
            } else {
                "all_projects"
            }
.into(),
            total_float_method: mapped(
                r.get(st, s, "sched_float_type")?,
                &[
                    ("FT_Min", "smallest_of_start_and_finish"),
                    ("FT_FF", "finish_float"),
                    // The standard behaviour writes Start Float as FT_SS (gen1: Level of Effort and
                    // WBS Summary floats are start float). Its log also labels the
                    // cpm files' FT_Start "Start Float", but it schedules that as
                    // finish float: every Level of Effort and WBS Summary there has
                    // its finish float (P15 A1240: 247, start float -6; N20 A1240).
                    ("FT_SS", "start_float"),
                    ("FT_Start", "finish_float"),
                    // FT_Total, written by the 25.12 release itself: every activity's total
                    // float in the standard answers is its finish float (a reference case-2, A1-3, A1-5, A1-15: -128 / -96 hours
                    // while the start floats are larger in magnitude), so it is read as Finish Float.
                    ("FT_Total", "finish_float"),
                ],
),
            // The standard Successor calendar reading, 1 value apart from SAM's with Successor and 31 with Predecessor).
            lag_calendar: {
                let text = r.get(st, s, "sched_calendar_on_relationship_lag")?;
                let known = [
                    ("rcal_Predecessor", "predecessor"),
                    ("rcal_Successor", "successor"),
                    ("rcal_ProjDefault", "project_default"),
                    ("rcal_24Hour", "twenty_four_hour"),
                ];
                match known.iter().find(|(code, _)| *code != text && code.eq_ignore_ascii_case(text)) {
                    Some((code, _)) => {
                        import_notes.push(format!("SCHEDOPTIONS.sched_calendar_on_relationship_lag {text} read as {code}"));
                        mapped(code, &known)
                    }
                    None => mapped(text, &known),
                }
            },
            multiple_float_paths: flag(r.get(st, s, "enable_multiple_longest_path_calc")?)?,
            default_project: project_id.clone(),
            admin_use_assigned_calendar_conversions: context.admin_use_assigned_calendar_conversions,
            forecast_start_during_scheduling: flag(r.get(st, s, "sched_setplantoforecast")?)?,
            calculation_rules: Some(sam_engine::compat::RULES.into()),
            float_paths: None,
            // Both flags: logs Retained Logic and drops start links into started activities
            // in its forward pass and free float.
            progress_override_flag: retained && override_progress,
            // FT_Start and FT_Total both read as Finish Float; the code is kept (see the domain field).
            float_type_code: match r.get(st, s, "sched_float_type")? {
                code @ ("FT_Start" | "FT_Total") => Some(code.to_string()),
                _ => None,
            },
            // The release the file came from: its ERMHDR stamp (an XML import replaces it with the schema release).
            compat_release: sam_domain::compat_version::Release::parse(&xer.header[1]).map(|r| r.label()),
        }
    };
    let wt = xer.table("PROJWBS")?;
    // No count limit: import checks the memory the file needs (`sam_domain::capacity`).
    if wt.rows.is_empty() {
        return Err("WBS import needs at least one record".into());
    }
    let mut wbs_map = BTreeMap::new();
    let mut roots = vec![];
    let mut wbs_names: BTreeMap<String, String> = BTreeMap::new();
    // (record, parent record, code). The standard behaviour keeps WBS nodes with a blank code
    // (N11); Sam needs an ID, so it names them after their record. The
    // source keeps the blank code.
    let mut nodes = vec![];
    // PROJWBS.est_wt and TASK.est_wt: the top-down estimation weights (CONTROLS-015), kept by record.
    let mut wbs_estimation: Vec<(&str, &str)> = vec![];
    let mut task_estimation: Vec<(&str, &str)> = vec![];
    for w in &wt.rows {
        belongs(&r, wt, w, pid)?;
        let id = r.get(wt, w, "wbs_id")?;
        let code = match r.get(wt, w, "wbs_short_name")? {
            "" => {
                import_notes.push(format!("WBS record {id} has no code in the file; SAM calls it \"WBS {id}\""));
                format!("WBS {id}")
            }
            c => c.to_owned(),
        };
        if match r.get(wt, w, "proj_node_flag")? { "" => false, v => flag(v)? } {
            roots.push(id);
        }
        if let Some(weight) = r.optional(wt, w, "est_wt")? {
            wbs_estimation.push((id, weight));
        }
        nodes.push((id, r.get(wt, w, "parent_wbs_id")?, code, w));
    }
    if roots.len() != 1 {
        return Err("Import requires exactly one project-root WBS".into());
    }
    // children take the slots they held, in that order (a child still follows its parent). A group whose numbers are
    // missing or not whole numbers keeps the file's row order.
    {
        let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, node) in nodes.iter().enumerate() {
            groups.entry(node.1).or_default().push(i);
        }
        for slots in groups.values().filter(|s| s.len() > 1) {
            let keys: Option<Vec<i64>> = slots.iter().map(|&i| r.optional(wt, nodes[i].3, "seq_num").ok().flatten().and_then(|v| v.trim().parse::<i64>().ok())).collect();
            let Some(keys) = keys else { continue };
            let mut order: Vec<usize> = (0..slots.len()).collect();
            order.sort_by_key(|&k| keys[k]);
            let picked: Vec<_> = order.iter().map(|&k| nodes[slots[k]].clone()).collect();
            for (&slot, node) in slots.iter().zip(picked) {
                nodes[slot] = node;
            }
        }
    }
    let root = roots[0];
    // The standard behaviour lets one WBS code repeat under different parents; only siblings must
    // differ (gen1). Sam's WBS ID is the code where it is unique; where it
    // repeats, it is the parent's ID, a dot and the code ("P2.A"), as the standard behaviour shows
    // a WBS path.
    let records: BTreeSet<&str> = nodes.iter().map(|n| n.0).collect();
    let parent_of = |id: &str, parent: &str| -> Option<String> {
        (id != root).then(|| if records.contains(parent) { parent } else { root }.to_owned())
    };
    let mut repeats: BTreeMap<&str, usize> = BTreeMap::new();
    let mut siblings = BTreeSet::new();
    for (id, parent, code, _) in &nodes {
        *repeats.entry(code.as_str()).or_default() += 1;
        if !siblings.insert((parent_of(id, parent), code.as_str())) {
            return Err(format!(
                "WBS code {code:?} repeats under one parent (record {id}); sibling WBS codes must differ"
));
        }
    }
    let by_id: BTreeMap<&str, (Option<String>, &str)> = nodes
.iter()
.map(|(id, parent, code, _)| (*id, (parent_of(id, parent), code.as_str())))
.collect();
    let path = |id: &str| -> Result<String> {
        let (mut parts, mut at) = (vec![], Some(id.to_owned()));
        while let Some(i) = at {
            let (parent, code) = &by_id[i.as_str()];
            parts.push(*code);
            if parts.len() > by_id.len() {
                return Err(format!("WBS record {id} is in a parent loop"));
            }
            at = if repeats[code] > 1 { parent.clone() } else { None };
        }
        parts.reverse();
        Ok(parts.join("."))
    };
    let mut proposed = Vec::with_capacity(nodes.len());
    let mut proposed_counts = BTreeMap::<String, usize>::new();
    for (id, _, code, _) in &nodes {
        let sam_id = if repeats[code.as_str()] > 1 {
            path(id)?
        } else {
            code.clone()
        };
        *proposed_counts.entry(sam_id.clone()).or_default() += 1;
        proposed.push(sam_id);
    }
    // One line for all of them: a line for each filled the whole preview of a file with numbered codes.
    let repeated = repeats.values().filter(|n| **n > 1).count();
    if repeated > 0 {
        import_notes.push(format!("WBS codes that stand under more than one parent: {repeated}. That is allowed. SAM tells such elements apart by their path."));
    }
    let mut assigned = BTreeSet::new();
    let mut wbs_values = BTreeSet::new();
    for ((id, _, code, w), candidate) in nodes.iter().zip(proposed) {
        // Keep the numeric identity distinct when a code or generated path
        // cannot serve as a SAM WBS ID.
        let generated = repeats[code.as_str()] > 1;
        // The standard ID rule for an ID already in a file (sam_domain::workspace::saved_short_id): 40 characters, no outer spaces or
        // control characters. The strict rule for a NEW ID must not apply here: a project saved with a hidden character in its ID
        // reads its retained file back with the same WBS ID it was saved with, or its exports find no project root. A new import
        // is refused for such a character by the commands' `validate_new_ids`.
        let valid = sam_domain::workspace::saved_short_id(&candidate, sam_domain::workspace::MAX_COMPAT_ID_CHARS);
        let aliased = !valid || (generated && proposed_counts[&candidate] > 1);
        let sam_id = if aliased {
            let digest = sha256(id.as_bytes());
            let mut n = 0u32;
            loop {
                let alias = if n == 0 { format!("WBS-{}", &digest[..16]) } else { format!("WBS-{}-{n}", &digest[..16]) };
                if !proposed_counts.contains_key(&alias) && !assigned.contains(&alias) {
                    break alias;
                }
                n = n.checked_add(1).ok_or("Too many WBS identity collisions")?;
            }
        } else { candidate };
        if aliased {
            import_notes.push(format!("WBS record {id} has a code or path outside SAM's ID profile. SAM uses {sam_id:?} and retains the file's code."));
        }
        assigned.insert(sam_id.clone());
        unique(&mut wbs_map, &mut wbs_values, id, &sam_id, "WBS")?;
        wbs_names.insert(sam_id, r.get(wt, w, "wbs_name")?.into());
    }
    let name = wbs_names[lookup(&wbs_map, root, "root WBS")?].clone();
    let wbs_categories = wbs_categories(&r, xer, wt, &wbs_map, &mut import_notes)?;
    let wbs_details = wbs_details(&r, wt, &wbs_map, root, &mut import_notes)?;
    let wbs_techniques = wbs_techniques(&r, wt, &wbs_map, &mut import_notes)?;
    let mut wbs = vec![];
    // In `nodes` order: siblings by PROJWBS.seq_num (adoptC), not the order the rows are written in.
    for &(id, parent, _, _) in &nodes {
        // The standard root parent is an EPS node outside the exported project. A parent
        // inside the same project is not an EPS link and must not be discarded.
        if id == root && wbs_map.contains_key(parent) {
            return Err("Project-root WBS points inside its own project".into());
        }
        wbs.push(Wbs {
            id: lookup(&wbs_map, id, "WBS")?.into(),
            parent: if id == root {
                None
            } else {
                Some(lookup(&wbs_map, if parent.is_empty() { root } else { parent }, "parent WBS")?.into())
            },
        });
    }
    let tt = xer.table("TASK")?;
    if !database && tt.rows.is_empty() {
        import_notes.push("TASK: this project has no activity rows. It can be imported for inspection. SAM's behavior on an empty project in this packet is unverified.".into());
    }
    let mut task_map = BTreeMap::new();
    let mut task_values = BTreeSet::new();
    let mut activity_names = BTreeMap::new();
    let mut activity_guids = BTreeMap::new();
    let mut activity_planned_finishes = BTreeMap::new();
    let mut activities = vec![];
    let mut resource_dependent = 0;
    let assignment_remaining = assignment_remaining(xer);
    let lagged_assignment_remaining = lagged_assignment_remaining(xer);
    let driving_tasks = driving_task_ids(xer);
    // Link Budget and At Completion for not started activities on, with Reset Remaining Duration and Units to
    // Original (PROJECT rem_target_link_flag Y, reset_planned_flag N; raw cells, kept in the archive as before).
    let raw_flag = |column: &str| -> Option<String> {
        let table = xer.table("PROJECT").ok()?;
        let field = table.field(column).ok()?;
        let name = table.field("proj_short_name").ok()?;
        table.rows.iter().find(|row| row[name] == project_id).map(|row| row[field].clone())
    };
    let reset_remaining_to_planned = raw_flag("rem_target_link_flag").as_deref() == Some("Y")
        && raw_flag("reset_planned_flag").as_deref() == Some("N");
    for a in &tt.rows {
        belongs(&r, tt, a, pid)?;
        let code = r.get(tt, a, "task_code")?;
        if let Some(value) = r.optional(tt, a, "target_end_date")? {
            match planned_finish_date(value) {
                Ok(Some(date)) => { activity_planned_finishes.insert(code.to_owned(), date); }
                Ok(None) => {}
                Err(_) => import_notes.push(format!(
                    "Activity {code}: unrecognized planned finish is retained in the original source and unavailable for schedule checks"
)),
            }
        }
        unique(&mut task_map, &mut task_values, r.get(tt, a, "task_id")?, code, "activity")?;
        if let Some(weight) = r.optional(tt, a, "est_wt")? {
            task_estimation.push((r.get(tt, a, "task_id")?, weight));
        }
        let activity_calendar = lookup(&calendar_map, r.get(tt, a, "clndr_id")?, "activity calendar")?;
        let duration_type = match r.get(tt, a, "duration_type")? {
            // DT_FixedDrtn2 is read by the 25.12 release as Fixed Duration and Units: its own re-export of a reference case and a reference case
            // writes every such activity back as DT_FixedDUR2.
            "DT_FixedDUR2" | "DT_FixedDrtn2" => "fixed_duration_and_units",
            // DT_FixedDUR (no release writes it): The 25.12 release reads it as Fixed Duration and Units and writes
            // DT_FixedDUR2 back.
            "DT_FixedDUR" => {
                import_notes.push(format!("Activity {code}: TASK.duration_type DT_FixedDUR read as Fixed Duration and Units"));
                "fixed_duration_and_units"
            }
            "DT_FixedDrtn" => "fixed_duration",
            "DT_FixedQty" => "fixed_units",
            "DT_FixedRate" => "fixed_units_per_time",
            // Run10 rdunits6: an activity with no Duration Type takes the project's default one (the 25.12 release, duration-types probes dt1 /
            // dt3 / dt4 B1: blank in the file, the standard behaviour wrote DT_FixedRate / DT_FixedQty / DT_FixedDrtn = the project's def_duration_type, 3 of 3;
            // 20 blank Task Dependent rows of projects with no default came back DT_FixedDUR2).
            "" if matches!(raw_flag("def_duration_type").as_deref(), Some("DT_FixedDrtn" | "DT_FixedQty" | "DT_FixedRate" | "DT_FixedDUR2" | "DT_FixedDrtn2")) => {
                match raw_flag("def_duration_type").as_deref() {
                    Some("DT_FixedDrtn") => "fixed_duration",
                    Some("DT_FixedQty") => "fixed_units",
                    Some("DT_FixedRate") => "fixed_units_per_time",
                    _ => "fixed_duration_and_units",
                }
            }
            v => {
                stand_in(database, &mut unknown_codes, format!("Activity {code}: TASK.duration_type: unsupported {v:?}"))?;
                "fixed_duration_and_units"
            }
        };
        let activity_type = match r.get(tt, a, "task_type")? {
            "TT_Task" => "task_dependent",
            "TT_Rsrc" if database => "resource_dependent",
            "TT_Rsrc" => {
                resource_dependent += 1;
                "resource_dependent"
            }
            "TT_Mile" => "start_milestone",
            "TT_FinMile" => "finish_milestone",
            "TT_LOE" => "level_of_effort",
            "TT_WBS" => "wbs_summary",
            v => {
                stand_in(database, &mut unknown_codes, format!("Activity {code}: TASK.task_type: unsupported {v:?}"))?;
                "task_dependent"
            }
        };
        let mut status = match r.get(tt, a, "status_code")? {
            "TK_NotStart" => "not_started",
            "TK_Active" => "in_progress",
            "TK_Complete" => "completed",
            v => {
                stand_in(database, &mut unknown_codes, format!("Activity {code}: TASK.status_code: unsupported {v:?}"))?;
                "not_started"
            }
        };
        let percent_complete_type = match r.get(tt, a, "complete_pct_type")? {
            "CP_Drtn" => "duration",
            "CP_Phys" => "physical",
            "CP_Units" => "units",
            v => {
                stand_in(database, &mut unknown_codes, format!("Activity {code}: TASK.complete_pct_type: unsupported {v:?}"))?;
                "duration"
            }
        };
        let date = |field: &str| -> Result<Option<String>> { xer_date(r.get(tt, a, field)?) };
        let mut constraints = vec![];
        for (kind, when) in [("cstr_type", "cstr_date"), ("cstr_type2", "cstr_date2")] {
            let kind = r.get(tt, a, kind)?;
            let when = date(when)?;
            if kind.is_empty() {
                continue;
            }
            constraints.push(match (kind, when) {
                ("CS_ALAP", _) => serde_json::json!({"kind": "sam_as_late_as_possible_v1"}),
                (k, Some(d)) => match constraint_kind(k) {
                    Ok(kind) => serde_json::json!({"kind": kind, "date": d}),
                    Err(reason) => {
                        stand_in(database, &mut unknown_codes, format!("Activity {code}: {reason}"))?;
                        continue;
                    }
                },
                (k, None) => {
                    // The 25.12 release imports a dated constraint type with no date and keeps no constraint: it writes cstr_type
                    // empty and schedules the activity by its logic.
                    if database {
                        return Err(format!("Activity {code}: TASK.{k}: constraint has no date"));
                    }
                    import_notes.push(format!("Activity {code}: TASK.{k}: constraint {k} has no date and is dropped"));
                    continue;
                }
            });
        }
        // 22.12 help); one in the file is kept and written back, and Schedule ignores it.
        if activity_type == "wbs_summary" && !constraints.is_empty() {
            import_notes.push(format!("Activity {code}: a WBS Summary with a constraint. A WBS Summary takes no constraint, so Schedule ignores it and the file's value is kept."));
        }
        // External dates stand in for relationships to other projects; the standard behaviour uses
        // them only when those relationships are honoured (Q16; not used: P15).
        // Calc r8: they are kept whatever this project's own option says; Schedule uses them by the options it runs with
        // (for projects opened together, the first project's: engine `setup`).
        let external = |field: &str| -> Result<Option<String>> {
            match r.optional(tt, a, field)? {
                Some(v) => xer_date(v),
                _ => Ok(None),
            }
        };
        let (external_early_start, external_late_finish) =
            (external("external_early_start_date")?, external("external_late_end_date")?);
        // The standard behaviour schedules a blank duration as 0 (N07, N09, N11).
        let mut duration = hour_fields.duration(r.get(tt, a, "target_drtn_hr_cnt")?, "TASK.target_drtn_hr_cnt")?;
        let mut remaining = hour_fields.duration(r.get(tt, a, "remain_drtn_hr_cnt")?, "TASK.remain_drtn_hr_cnt")?;
        // A milestone holds no duration in the standard behaviour: one the file gives a duration is read with none, with a
        // note, instead of SAM's admission refusing the file ("Milestones have zero duration"). The standard import of such
        // a file is unverified; the original file keeps the values.
        if matches!(activity_type, "start_milestone" | "finish_milestone") && (duration != Hours::ZERO || remaining != Hours::ZERO) {
            import_notes.push(format!(
                "Activity {code}: a milestone with a duration of {duration} h (remaining {remaining} h) in the file is read with none, as a milestone holds none. The original file keeps the values."
));
            duration = Hours::ZERO;
            remaining = Hours::ZERO;
        }
        // Read on every row so each column is checked and counted as interpreted;
        // The standard behaviour uses each only for the status it belongs to.
        let (mut actual_start, mut actual_finish) = (date("act_start_date")?, date("act_end_date")?);
        // An actual finish without an actual start: counts the original
        // duration back from the finish (P07).
        if !database && let (None, Some(finish), "completed") = (&actual_start, &actual_finish, status) {
            let id = r.get(tt, a, "clndr_id")?;
            let c = resolved_of.get(id).ok_or_else(|| format!("Unknown activity calendar reference {id:?}"))?;
            actual_start = Some(sam_engine::compat::start_before(c, finish, i64::from(duration.minutes()))?);
            import_notes.push(format!("Activity {code}: actual start {} counted back from its actual finish by its duration", actual_start.as_deref().unwrap_or_default()));
        }
        // as "Completed requires Actual Start and Actual Finish". E5: Professional
        // 25.12 imported every such start milestone it was given as Not Started without actual
        // h2-batch-20261121-a05-ref3-fresh: export status TK_NotStart, act_start_date blank, early
        // dates at the data date), so SAM reads it so and notes it. A finish milestone of that
        // shape keeps its one date as both actuals, as the standard behaviour writes both columns equal on every
        // that finish milestone shape (no receipt). The source cells stay as they were in a
        // retained export.
        if !database
            && status == "completed"
            && matches!(activity_type, "start_milestone" | "finish_milestone")
            && actual_finish.is_none()
            && let Some(start) = actual_start.clone()
        {
            if activity_type == "start_milestone" {
                status = "not_started";
                actual_start = None;
                import_notes.push(format!("Activity {code}: a completed start milestone with an actual start {start} and no actual finish is read as Not Started without actual dates"));
            } else {
                actual_finish = Some(start.clone());
                import_notes.push(format!("Activity {code}: actual finish {start} taken from its actual start, as a completed milestone has one actual date"));
            }
        }
        // A Finish Milestone In Progress with an actual start (and so no finish): The 25.12 release exports it Not Started
        // without the actual start and with no remaining duration, and schedules it as a not started milestone
        // remaining on input; Not Started, early dates after its predecessors, 0 h; the one such milestone in
        // the development cases). A start milestone in progress is unverified and stays as read.
        if !database
            && status == "in_progress"
            && activity_type == "finish_milestone"
            && actual_finish.is_none()
            && let Some(start) = actual_start.clone()
        {
            status = "not_started";
            actual_start = None;
            remaining = duration;
            import_notes.push(format!("Activity {code}: a Finish Milestone In Progress from {start} is read as Not Started without actual dates"));
        }
        // A completed Resource Dependent activity with an Expected Finish while Use Expected Finish
        // Dates is on: reopens it, in progress without its actual finish, its remaining work
        // 2027-01-05 08:00 to 01-07 17:00 with Expected Finish 2027-01-28 17:00; the 25.12 release exports it
        // TK_Active, no actual finish, 112 h remaining from the 2027-01-11 08:00 data date). Before
        // this the calculated export refused the activity. Other activity types of that shape are
        // unverified (no receipt) and stay completed.
        if !database && status == "completed" && activity_type == "resource_dependent"
            && settings.use_expected_finish && actual_start.is_some()
            && let Some(expected) = date("expect_end_date")?
        {
            status = "in_progress";
            actual_finish = None;
            import_notes.push(format!("Activity {code}: a completed Resource Dependent activity with Expected Finish {expected} is read as in progress without its actual finish"));
        }
        // supplies planned dates on import when the XER leaves them blank.
        // Preserve unknown explicit values and never make a previously accepted import fail.
        let target_blank = r.optional(tt, a, "target_end_date")?.is_none_or(str::is_empty);
        if !database && target_blank && !activity_planned_finishes.contains_key(code) {
            let derived = match status {
                "completed" => actual_finish.clone(),
                "in_progress" => actual_start.as_deref().and_then(|start| {
                    let c = resolved_of.get(r.get(tt, a, "clndr_id").ok()?)?;
                    sam_engine::compat::finish_after(c, start, i64::from(duration.minutes())).ok()
                }),
                "not_started" => r.optional(tt, a, "early_end_date").ok().flatten()
.and_then(|v| planned_finish_date(v).ok().flatten()),
                _ => None,
            };
            if let Some(finish) = derived { activity_planned_finishes.insert(code.to_owned(), finish); }
        }
        // A not-started activity whose Remaining Duration differs from its Planned Duration takes the Planned one when
        // a reference case Planned 80 h, Remaining 96 h, scheduled with 80 h); with Reset
        // Original to Remaining the Planned Duration follows the Remaining one at Schedule (6 of 6), and with the link
        // off both stay (42 of 42; xer_calculated `link_planned`).
        if !database && reset_remaining_to_planned && status == "not_started"
            && matches!(activity_type, "task_dependent" | "resource_dependent") && remaining != duration
        {
            import_notes.push(format!("Activity {code}: Remaining Duration {remaining} h read as its Planned Duration {duration} h (Reset Remaining Duration and Units to Original)"));
            remaining = duration;
        }
        // An in-progress activity's Remaining Duration is at least its longest assignment's (remaining units over
        // remaining Units/Time): The 25.12 release scheduled 37 of 37 such Task and Resource Dependent activities of the
        // A1010: 8 h in the file, 14 units at 1 an hour, release 14 h). A shorter assignment leaves the activity's.
        // A Resource Dependent activity whose assignment works another calendar keeps the file's Remaining Duration: the
        // assignment's hours are on its resource calendar, and the 19.12 release kept 120 h for ACT-108 of a real-world schedule
        // three days and grew 20 h on every round trip). Every development activity the rule raises has its resources on
        let own_calendar = |calendars: &BTreeSet<String>| -> Result<bool> {
            let activity_calendar = r.get(tt, a, "clndr_id")?;
            Ok(calendars.iter().all(|c| c.is_empty() || c == activity_calendar))
        };
        // Calc3: an unknown duration type (DT_FixedDrtn2, no code) is not raised to the longest assignment's remaining
        // duration but set to it, lower as well: The 25.12 release a reference case (Cafe Project 1) wrote 8 h for the In Progress activities
        // whose file held 24 to 72 h and whose assignments hold 8 units at 1 an hour (A1-6, A1-11, A1-16, A1-21, A1-26, A1-31,
        // A1-36), the type its own re-export writes back as DT_FixedDUR2.
        let unknown_type_duration = r.get(tt, a, "duration_type")? == "DT_FixedDrtn2";
        if !database && status == "in_progress" && matches!(activity_type, "task_dependent" | "resource_dependent")
            && let Some((minutes, calendars)) = assignment_remaining.get(r.get(tt, a, "task_id")?)
            && (*minutes > remaining.minutes() || (unknown_type_duration && *minutes != remaining.minutes()))
            && (activity_type != "resource_dependent" || own_calendar(calendars)?)
        {
            let minutes = *minutes;
            let longest = sam_domain::schedule::Hours::from_minutes(minutes);
            import_notes.push(format!("Activity {code}: Remaining Duration {remaining} h read as {longest} h, its longest assignment's remaining units over Units/Time"));
            remaining = longest;
        }
        // Nightlev2: with Link Budget and At Completion off, a Not Started Fixed Units Task Dependent activity's Remaining
        // Duration is its longest assignment's remaining units over Units/Time, to the minute; its Planned Duration stays (the standard behaviour
        // 25.12 fz-s4376650 ACT-0019, 0.62 units at 0.25/h for 2.5 h: Remaining 2.48333 h, early finish 15:29, Planned Finish
        // 15:30, and some 150 dates behind it a minute earlier; fz-s2297324 A1450, 3.06 at 0.25 for 12.25 h: 12.2333 h). With the
        // link on (or absent) the file's duration stands (7 of 7 reffuzz w3 rows whose units are rounded off their duration).
        // Run8-lev: every duration type, not Fixed Units alone: over the reffuzz w3 captures, the 18
        // Not Started Task Dependent activities of a Link-off project whose units are rounded off their duration all take the
        // longest assignment's units over Units/Time to the minute (Fixed Duration and Units fz-s9748898 A2340, 10.38 at 0.5 for
        // 20.75 h: 20.7667 h, A1400, fz-s3462880 A1410 / A1520, fz-s8220203 A1720 / A1380; Fixed Duration and Units/Time
        // fz-s2297324 A1510, fz-s8807372 A2890 / A1240, fz-s4231416 A2690, fz-s9479209 A2870; 4 whose minutes round back to the
        // file's, fz-s9748898 A1990 12.2533 h = 12:15); the one exception tdfu4.py listed, fz-s5478432 A1060, sits in that file's
        // second project, whose link is on. With the link on or absent all 27 keep the file's duration.
        if !database && status == "not_started" && activity_type == "task_dependent"
            && matches!(duration_type, "fixed_units" | "fixed_units_per_time" | "fixed_duration_and_units" | "fixed_duration")
            && raw_flag("rem_target_link_flag").as_deref() == Some("N")
            // Run10 p5fix (the 25.12 release probe5 case7-linkN, 42 scenarios: every Task Dependent duration type, consistent and inconsistent
            // quantities, 5x8 and 7x24): a lagged row's remaining duration is its units over Units/Time plus the lag (16 units at 1 an
            // hour, lag 0 / 4 / 8 / 16: 16 / 20 / 24 / 32 h), the lag included in the longest-assignment rule.
            && let Some(minutes) = lagged_assignment_remaining.get(r.get(tt, a, "task_id")?)
            && *minutes != remaining.minutes()
        {
            let longest = sam_domain::schedule::Hours::from_minutes(*minutes);
            import_notes.push(format!("Activity {code}: Remaining Duration {remaining} h read as {longest} h, its longest assignment's remaining units over Units/Time (Fixed Units, Link Budget and At Completion off)"));
            remaining = longest;
        }
        // Run10 p5fix (the 25.12 release probe5 p5, 48 scenarios: a Not Started Resource Dependent Fixed Duration and Units/Time or Fixed Duration and
        // Units activity, a night crew, durations 4 and 8 h on 7x24, 3-shift, 5x8 and 4x10 activities: 24 of 24 zeroed, remaining and planned
        // duration 0, units 0, never at 16 h and longer; corpus fuzzin fz-s7322688 A1460 / A1540 / A1690, remaining and planned 0 beside 32 / 24 /
        // 24 h): when its crew works no time between the data date and the activity's own finish, counted on the activity calendar, the activity
        // has no duration. Link Budget and At Completion on (or blank), no assignment lag or dates of its own.
        if !database && status == "not_started" && activity_type == "resource_dependent"
            && matches!(duration_type, "fixed_duration_and_units" | "fixed_duration")
            && raw_flag("rem_target_link_flag").as_deref() != Some("N")
            && raw_flag("reset_planned_flag").as_deref() != Some("Y")
            && remaining.minutes() > 0
            && let Some(dd) = raw_flag("last_recalc_date").filter(|d| !d.trim().is_empty())
            && let Some(c) = resolved_of.get(r.get(tt, a, "clndr_id")?)
            && let Ok((_, Some(end))) = crate::near::started_planned_dates(c, dd.trim(), i64::from(remaining.minutes()), true)
            && crew_idle_in_window(xer, r.get(tt, a, "task_id")?, &resolved_of, c, dd.trim(), &end)
        {
            import_notes.push(format!("Activity {code}: Remaining and Planned Duration {remaining} h read as 0, its crews work none of its window"));
            remaining = Hours::from_minutes(0);
            duration = Hours::from_minutes(0);
        }
        // A Task Dependent activity with a driving assignment (TASKRSRC rollup_dates_flag Y, Drive Activity Dates) whose Planned
        // Start and Planned Finish do not span its Planned Duration on its own calendar takes the span as its Planned
        // Duration, and a Not Started one as its Remaining Duration (calc8c, corpus xp-25.12-1, a reference case Harbour Pointe: The standard behaviour
        // 25.12 wrote the working hours between the file's planned dates on 131 of 131 dated activities, 49 of them
        // not the file's duration, 720 -> 721, 192 -> 193; each one has a driving assignment, 6 of 6 without one agree
        // already). A started activity's Remaining Duration stays.
        // A completed activity keeps its Planned Duration: The 25.12 release's own export of xv-curves (A1010, TK_Complete, 16 h planned, planned
        // dates 04-20 08:00 to 04-21 00:00, a driving assignment of 16 units) holds 16 beside an 8 h planned span (nightgaps).
        if !database && activity_type == "task_dependent" && status != "completed"
            && driving_tasks.contains(r.get(tt, a, "task_id")?)
            && let (Some(start), Some(finish)) = (r.optional(tt, a, "target_start_date")?.map(xer_date).transpose()?.flatten(), r.optional(tt, a, "target_end_date")?.map(xer_date).transpose()?.flatten())
            && let Some(c) = resolved_of.get(r.get(tt, a, "clndr_id")?)
            && let Ok(minutes) = crate::near::working_minutes_between(c, &start, &finish)
            // Calc3: an unknown duration type whose planned dates hold no working time (a weekend) has no duration: The 25.12 release a reference case
            // A1-4, A1-18, A1-29 (Not Started, 64 / 8 / 40 h in the file, planned dates on a Saturday and Sunday): 0 h.
            && (minutes > 0 || (minutes == 0 && unknown_type_duration)) && minutes != i64::from(duration.minutes())
            && let Ok(minutes) = u32::try_from(minutes)
        {
            let span = Hours::from_minutes(minutes);
            import_notes.push(format!("Activity {code}: Planned Duration {duration} h read as {span} h, the working time between its Planned Start and Planned Finish on its calendar (a driving assignment)"));
            if status == "not_started" && remaining == duration { remaining = span; }
            duration = span;
        }
        // A completed activity with an actual start and no actual finish (not a milestone: those are read above as the standard behaviour
        // 25.12 imports them) has no reading SAM knows; SAM's admission refused the file ("Completed requires Actual
        // Start and Actual Finish"). It opens In Progress from its actual start and blocks Schedule.
        if !database && status == "completed" && actual_finish.is_none() && actual_start.is_some() {
            // The 25.12 release reads it as In Progress (TK_Active) with its remaining duration, and Schedule runs
            //.
            import_notes.push(format!("Activity {code}: TASK.status_code TK_Complete with an actual start and no actual finish read as In Progress"));
            status = "in_progress";
        }
        let resume_date = match r.optional(tt, a, "resume_date")? {
            Some(v) => xer_date(v)?,
            None => None,
        };
        // TASK.suspend_date: carried into the model as the Resume Date is, so the Schedule sees a suspended
        // activity
        // and the export writes it back from the model. The standard behaviour keeps a suspend date without a resume date (dd-suspension-02 A1050).
        let suspend_date = match r.optional(tt, a, "suspend_date")? {
            Some(v) => xer_date(v)?,
            None => None,
        };
        activity_names.insert(code.into(), r.get(tt, a, "task_name")?.into());
        if let Some(guid) = r.optional(tt, a, "guid")?.filter(|guid| !guid.trim().is_empty()) {
            activity_guids.insert(code.into(), guid.into());
        }
        activities.push(Activity {
            id: code.into(),
            wbs: lookup(&wbs_map, r.get(tt, a, "wbs_id")?, "activity WBS")?.into(),
            calendar: activity_calendar.into(),
            activity_type: activity_type.into(),
            duration_hours: duration,
            remaining_duration_hours: (status != "not_started" || remaining != duration).then_some(remaining),
            status: status.into(),
            duration_type: duration_type.into(),
            percent_complete_type: percent_complete_type.into(),
            // TASK.phys_complete_pct (B34): kept when not zero.
            // TASK.auto_compute_act_flag (B09 follow-up).
            auto_compute_actuals: r.optional(tt, a, "auto_compute_act_flag")? == Some("Y"),
            // TASK.priority_type: The standard Activity Leveling Priority; no column or a blank cell is Normal.
            // A code the standard five priorities do not include is read as Normal with a note, not a refusal:
            // the priority moves no date of an unleveled Schedule.
            leveling_priority: match r.optional(tt, a, "priority_type")? {
                None => sam_domain::schedule::LevelingPriority::Normal,
                Some(cell) => sam_domain::schedule::LevelingPriority::from_compat_code(cell).unwrap_or_else(|| {
                    import_notes.push(format!("Activity {code}: TASK.priority_type {cell:?} is not a valid leveling priority; read as Normal. The original file keeps the value."));
                    sam_domain::schedule::LevelingPriority::Normal
                }),
            },
            physical_percent_complete: r.optional(tt, a, "phys_complete_pct")?
.map(|v| v.trim().to_owned())
.filter(|v| !v.is_empty() && !sam_domain::assignments::zero_hours(v)),
            actual_start: actual_start.filter(|_| status != "not_started"),
            actual_finish: actual_finish.filter(|_| status == "completed"),
            constraints,
            resources: vec![],
            expected_finish: date("expect_end_date")?,
            suspend_date: suspend_date.filter(|_| matches!(status, "in_progress" | "completed")),
            // pub-xer-splitter-rehab-2 activities with one); the schedule reads it for an in-progress one only.
            resume_date: resume_date.filter(|_| matches!(status, "in_progress" | "completed")),
            external_early_start,
            external_late_finish,
        });
    }
    let mut relationships = vec![];
    if let Ok(rt) = xer.table("TASKPRED") {
        let mut ids = BTreeSet::new();
        // Relationships between this project's activities and another project's that the file does not hold (a file
        // of several projects keeps its own links between them, `packet`): The standard behaviour imports no relationship to an activity it
        // does not import, and schedules a relationship to a project that is not open through the activity's External
        // Early Start and External Late Finish dates, which the TASK rows carry. Kept in the original file and named
        // in a note; before such a file was refused.
        let mut outside = 0usize;
        for link in &rt.rows {
            if !database && (r.get(rt, link, "proj_id")? != pid || r.get(rt, link, "pred_proj_id")? != pid) {
                outside += 1;
                continue;
            }
            belongs(&r, rt, link, pid)?;
            if r.get(rt, link, "pred_proj_id")? != pid {
                return Err("External relationships are not represented yet".into());
            }
            let id = r.get(rt, link, "task_pred_id")?;
            if id.is_empty() || !ids.insert(id) {
                return Err("Empty or duplicate relationship record ID".into());
            }
            relationships.push(Relationship {
                predecessor: lookup(&task_map, r.get(rt, link, "pred_task_id")?, "predecessor")?
.into(),
                successor: lookup(&task_map, r.get(rt, link, "task_id")?, "successor")?.into(),
                relationship_type: mapped(
                    r.get(rt, link, "pred_type")?,
                    &[
                        ("PR_FS", "FS"),
                        ("PR_SS", "SS"),
                        ("PR_FF", "FF"),
                        ("PR_SF", "SF"),
                    ],
),
                lag_hours: hour_fields.lag(r.get(rt, link, "lag_hr_cnt")?, id)?,
            });
        }
        if outside > 0 {
            import_notes.push(format!(
                "TASKPRED: {outside} relationship(s) link this project's activities to activities of another project that the file does not hold. They stay in the original file only and go back unchanged in an export. Because a relationship to a project that is not open is scheduled from its dates, the activities' External Early Start and External Late Finish dates (TASK external_early_start_date, external_late_end_date) stand in for them when external relationships are honored."
));
        }
    }
    // An In Progress Level of Effort activity whose Finish to Start successors have started stays In Progress here, as the standard behaviour
    // 25.12's import read keeps it; completes it at Schedule, which the engine does
    // (sam_engine compat mod, loe_completed_by_started_successors).
    // The saved multiple float path settings (FP-3); the ending activity is a task_id.
    if let Some((st, s)) = schedule_row {
        settings.float_paths = float_paths::settings(
            &float_paths::Raw {
                enabled: settings.multiple_float_paths,
                limit: r.optional(st, s, "limit_multiple_longest_path_calc")?,
                max: r.optional(st, s, "max_multiple_longest_path")?,
                total_float: r.optional(st, s, "use_total_float_multiple_longest_paths")?,
                key: r.optional(st, s, "key_activity_for_multiple_longest_paths")?,
            },
            &task_map,
            &mut import_notes,
)?;
        // An XER file's ending activity does not survive the standard import (`float_paths::as_compat_imports`); the standard
        // database tables keep theirs.
        if !database {
            settings.float_paths = float_paths::as_compat_imports(settings.float_paths.take(), settings.multiple_float_paths, &mut import_notes);
        }
    }
    // Estimation weights feed only the standard Top Down Estimation: a weight SAM cannot hold exactly keeps every weight in the
    // original file, with a note, rather than refusing a file the standard behaviour imports.
    let history = estimate_history(&r, xer, pid, &wbs_map, &mut import_notes)?;
    let top_down = estimation_weights(&wbs_estimation, &wbs_map, &task_estimation, &task_map, history).unwrap_or_else(|reason| {
        import_notes.push(format!("PROJWBS.est_wt, TASK.est_wt: the estimation weights stay in the original file only ({reason}). Top Down Estimation in SAM starts from the default weight 1."));
        vec![]
    });
    // A file that gives the project neither a Planned Start nor a Data Date (another tool's file; 5 public corpus files,
    // xerformat3): The 22.12 release takes either from the other (P01, P02, P07, P08, P11; N11), and its reading of a file with
    // neither is uncaptured (CAPTURE-REQUESTS.md xf-no-project-dates). The project opens with the earliest activity date
    // of the file standing in for both (else the file's export date at midnight), a note, and a Schedule blocker, so no
    // date is calculated from the stand-in. A file with no date at all, and a database read, are still refused.
    let project_dates_stand_in = if !database
        && r.get(pt, p, "plan_start_date")?.is_empty()
        && r.get(pt, p, "last_recalc_date")?.is_empty()
    {
        earliest_file_date(xer, pid).or_else(|| xer.header.get(2).and_then(|d| xer_date(d.get(..10).unwrap_or(d)).ok().flatten()))
    } else {
        None
    };
    let source_hash = sha256(xer.original_bytes());
    let mut document = ProjectDocument {
        native_compat: None,
        interproject_relationships: vec![],
        original_source_xer: None,
        assignment_pricing: None,
        activity_planned_finishes,
        activity_numbering: match (
            r.optional(pt, p, "task_code_prefix")?,
            r.optional(pt, p, "task_code_base")?,
            r.optional(pt, p, "task_code_step")?,
) {
            (Some(prefix), Some(base), Some(step)) => {
                Some(sam_domain::workspace::ActivityNumbering {
                    prefix: prefix.into(),
                    base: base.into(),
                    step: step.into(),
                })
            }
            _ => None,
        },
        activity_expenses: vec![],
        activity_steps: vec![],
        activity_notes: vec![],
        // Documents and work products move no date: rows SAM cannot read stay in the original file with a note
        //.
        activity_details: crate::document_xer::read(&xer, pid, &task_map, &wbs_map).unwrap_or_else(|reason| {
            import_notes.push(format!("DOCUMENT, TASKDOC: the project's documents and work products stay in the original file only ({reason})."));
            vec![]
        }),
        finance: wbs_techniques,
        global_changes: vec![],
        thresholds: vec![],
        resource_cost_accounts: vec![],
        resource_details: vec![],
        project_issues: vec![],
        project_risks: vec![],
        top_down: top_down,
        // PROJECT.fcst_start_date: the project's Forecast Start (B01, SCH-23). The rest of the
        // project record keeps the standard new-project values.
        // PROJECT.add_act_remain_flag Y (B09 follow-up): Add Actual to Remaining.
        project_record: {
            let forecast_start = r.optional(pt, p, "fcst_start_date")?.filter(|v| !v.is_empty()).map(str::to_owned);
            let add_actual_to_remaining = r.optional(pt, p, "add_act_remain_flag")? == Some("Y");
            // The Notebook, Settings, Resources and Calculations settings.
            let options = options::read(&r, xer, pt, p, root, &wbs_map, &mut import_notes)?;
            (forecast_start.is_some() || add_actual_to_remaining || !options.is_default()).then(|| sam_domain::project_record::ProjectRecord {
                forecast_start, add_actual_to_remaining, options, ..Default::default()
            })
        },
        expense_categories: vec![],
        cost_accounts: vec![],
        activity_udf_definitions: vec![],
        activity_udf_values: vec![],
        activity_code_directory: vec![],
        structure_codes: vec![],
        subject_udfs: vec![],
        activity_code_assignments: vec![],
        resource_directory: vec![],
        schema_version: 1,
        name,
        input: ProjectSnapshot {
            additional_calendars,
            case_id: format!("XER-{}", &source_hash[..16]),
            origin: "Independent input projection from retained XER source".into(),
            project: Project {
                id: project_id.clone(),
                // Each falls back to the other when blank (P01, P02, P07, P08,
                // P11: no data date; N11: no planned start).
                planned_start: {
                    let date = r.get(pt, p, "plan_start_date")?;
                    let date = if date.is_empty() { r.get(pt, p, "last_recalc_date")? } else { date };
                    if database { xer_date(date)?.unwrap_or_default() } else { if project_dates_stand_in.is_some() { String::new() } else { date.into() } }
                },
                data_date: {
                    let date = r.get(pt, p, "last_recalc_date")?;
                    let date = if date.is_empty() { r.get(pt, p, "plan_start_date")? } else { date };
                    if database { xer_date(date)?.unwrap_or_default() } else { if project_dates_stand_in.is_some() { String::new() } else { date.into() } }
                },
                must_finish_by: {
                    let v = r.get(pt, p, "plan_end_date")?;
                    if database { xer_date(v)? } else if v.is_empty() { None } else { Some(v.into()) }
                },
            },
            calendar,
            wbs,
            activities,
            relationships,
        },
        settings,
        activity_names,
        activity_source_codes: BTreeMap::new(),
        wbs_source_codes: Default::default(),
        adopted_families: Default::default(),
        source_project_ids: Default::default(),
        activity_guids,
        wbs_names,
        wbs_categories,
        wbs_details,
        source_xer: encoding_name.map(|encoding_name| XerSource {
            encoding: encoding_name.into(),
            sha256: source_hash.clone(),
            bytes: xer.original_bytes().to_vec(),
        }),
    };
    // Documents and work products (DOCUMENT, TASKDOC) move no date: a record SAM cannot hold stays in the original file
    // and is named in a note, never a reason to refuse a file the standard behaviour imports.
    if let Err(reason) = sam_domain::activity_details::validate(&document) {
        if document.activity_details.is_empty() {
            return Err(reason);
        }
        import_notes.push(format!("DOCUMENT, TASKDOC: the project's documents and work products stay in the original file only ({reason})."));
        document.activity_details.clear();
        sam_domain::activity_details::validate(&document)?;
    }
    let used = r.used.borrow().clone();
    let mut archived_columns = BTreeMap::new();
    let mut archived_tables = BTreeMap::new();
    let mut blockers: BTreeSet<String> = unreadable_calendars.into_iter()
.map(|reason| format!("{reason}; Schedule needs the calendar itself")).collect();
    if !unknown_codes.is_empty() {
        import_notes.push(format!(
            "{} value(s) no release writes in fields that set dates (for example {}). The original file keeps them; SAM shows a stand-in (Fixed Duration and Units, Task Dependent, Not Started or In Progress, Duration percent complete, no constraint, external relationships honored) and does not schedule this project from the file.",
            unknown_codes.len(), unknown_codes[0]
));
    }
    blockers.extend(unknown_codes.into_iter().map(|reason| format!("{reason}; Schedule needs a value a release writes")));
    if project_dates_stand_in.is_some() {
        import_notes.push("PROJECT: the file gives no Planned Start and no Data Date (plan_start_date, last_recalc_date). SAM keeps both blank and Schedule leaves every activity date blank with zero float for such a file (xf-no-project-dates).".to_owned());
    }
    // Populated columns that only releases before 22.12 write (`xer_compat_format::older_release_only`).
    let mut older_release_columns = Vec::new();
    for table in &xer.tables {
        if !used.contains_key(&table.name) {
            archived_tables.insert(table.name.clone(), table.rows.len());
            let name = table.name.as_str();
            let shift = SHIFT_TABLES.contains(&name);
            let archive_only = shift || (UNLEVELLED_ARCHIVE_TABLES.contains(&name) && (!context.level_during_scheduling || LEVELING_NEUTRAL_TABLES.contains(&name)));
            if shift && !table.rows.is_empty() {
                import_notes.push(format!("{name}: retained {} source record(s). Resource shifts limit Max Units/Time by shift period when resources are leveled; they move no date otherwise.", table.rows.len()));
            } else if archive_only && !table.rows.is_empty() {
                import_notes.push(format!("{name}: retained {} source record(s) for inspection. They do not feed SAM's unlevelled calculation. Behavior here is unverified.", table.rows.len()));
            }
            if name == crate::xml_import::UNKNOWN_TABLE && !table.rows.is_empty() {
                let elements: Vec<&str> = table.rows.iter().filter_map(|row| row.first().map(String::as_str)).collect();
                blockers.insert(format!(
                    "XML elements no known release's schema names hold values ({}); a newer release may schedule from them, so Schedule needs them classified",
                    elements.join(", ")
));
            } else if !table.rows.is_empty() && !NON_DRIVING_TABLES.contains(&name) && !archive_only {
                blockers.insert(format!(
                    "Unmodeled table {} contains {} records",
                    table.name,
                    table.rows.len()
));
            }
        }
        let mut columns = vec![];
        for (i, f) in table.fields.iter().enumerate() {
            if used
.get(&table.name)
.is_some_and(|fields| fields.contains(f))
            {
                continue;
            }
            columns.push(f.clone());
            if used.contains_key(&table.name) && table.rows.iter().any(|row| !row[i].is_empty()) {
                if !archive_only(&table.name, f) {
                    blockers.insert(format!("Unmodeled populated column {}.{f}", table.name));
                } else if crate::xer_compat_format::older_release_only(&table.name, f) {
                    older_release_columns.push(format!("{}.{f}", table.name));
                }
            }
            // "Contains Summarized Data Only" (release 22 XER data map): such a project holds summaries, not the
            // activities it schedules from, so only its N is archive-only.
            if table.name == "PROJECT" && f == "sum_only_flag" && table.rows.iter().any(|row| row[i] == "Y") {
                blockers.insert("PROJECT.sum_only_flag: the project contains summarized data only".into());
            }
        }
        if !columns.is_empty() {
            archived_columns.insert(table.name.clone(), columns);
        }
    }
    if !older_release_columns.is_empty() {
        import_notes.push(format!(
            "XER version {}: {} hold values in columns that only releases before 22.12 write. They stay in the original file only and do not feed SAM's calculation; the 22.12 release and later drop them when they import the file.",
            xer.header[1], older_release_columns.join(", ")
));
    }
    hour_fields.append_notes(&mut import_notes);
    if resource_dependent > 0 {
        import_notes.push(format!("TASK.task_type: imported {resource_dependent} Resource Dependent activity record(s). Their source assignments require separate review before scheduling: copy them into an editable project with the reviewed resource copy (workspace prepare-resource-copy, then apply-resource-copy) and schedule that project."));
    }
    let report=ImportReport {profile:PROFILE,source_version:xer.header[1].clone(),source_sha256:source_hash,source_bytes:xer.original_bytes().len(),project_id:project_id.clone(),activities:document.input.activities.len(),relationships:document.input.relationships.len(),interproject_relationships: vec![],
        identity_maps:BTreeMap::from([("PROJECT".into(),BTreeMap::from([(pid.into(),project_id)])),("CALENDAR".into(),calendar_map),("PROJWBS".into(),wbs_map),("TASK".into(),task_map)]),
        interpreted_columns:used,archived_columns,archived_tables,calculation_blockers:blockers.into_iter().collect(),local_context:context,global_data:global_uses,
        notes:{ let mut notes = if database { vec![] } else { vec!["Original source bytes, including unmodeled fields, remain attached to the SAM project.".into(),"Imported dates/float are archived only. Schedule explicitly to calculate independently.".into(),"The project-root WBS parent is an external EPS link; the editable root has no parent.".into(),"Use Source name edits (.xer) for names, project dates, numbering and WBS parent edits, or Source names + Activity IDs (.xer) for those changes plus bounded ID edits. Other source bytes stay unchanged. Use SAM project (.schd) for all edits, or export the unchanged original XER.".into()] }; notes.extend(import_notes); notes }};
    Ok(Preview { document, report })
}

/// PROJECT.critical_drtn_hr_cnt, the standard "Total Float less than or equal to" in hours, as SAM's whole-hour threshold.
/// takes the threshold in the display unit, so a part of a day gives part hours (0.5d of a 7.5-hour day is 3.75): such a
/// value is read to the nearest hour, and a blank one as the standard default 0, each with a note, rather than refusing a file
/// imports. Activities whose Total Float lies between the two values are marked critical differently.
fn critical_threshold(text: &str, notes: &mut Vec<String>) -> Result<i32> {
    let range = || "Critical threshold is outside the model range".to_owned();
    if let Ok(hours) = integer(text) {
        return i32::try_from(hours).map_err(|_| range());
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        notes.push("PROJECT.critical_drtn_hr_cnt is blank: read as the default, Total Float less than or equal to 0 h.".into());
        return Ok(0);
    }
    let value: f64 = trimmed
.parse()
.ok()
.filter(|v: &f64| v.is_finite() && trimmed.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'-'))
.ok_or_else(|| format!("PROJECT.critical_drtn_hr_cnt {text:?} is not a number of hours"))?;
    let whole = value.round();
    if whole.abs() > f64::from(i32::MAX) {
        return Err(range());
    }
    notes.push(format!(
        "PROJECT.critical_drtn_hr_cnt {text} h read as {whole} h: SAM holds the critical Total Float threshold in whole hours, so an activity whose Total Float lies between the two is marked critical differently."
));
    Ok(whole as i32)
}

/// A code no release writes in a field that sets dates (an unknown duration type, activity type, status, percent
/// complete type or constraint, or an external relationship option): a file the standard behaviour imports is not refused for it
///. The project opens with a stand-in value, the original file keeps the code, and the code is a
/// Schedule blocker, so no date is calculated from the stand-in. A database read (read-only Preview) still refuses.
fn stand_in(database: bool, unknown: &mut Vec<String>, what: String) -> Result<()> {
    if database {
        return Err(what);
    }
    unknown.push(what);
    Ok(())
}

fn critical_method(value: &str) -> String {
    // The standard behaviour reads CT_DrivPath as Longest Path (gen1 log).
    mapped(value, &[("CT_TotFloat", "total_float"), ("CT_LongestPath", "longest_path"), ("CT_DrivPath", "longest_path")])
}

/// The 22.12 release calendar classes from CALENDAR.clndr_type (CA_Base is Global, CA_Project,
/// CA_Rsrc is Resource) and base_clndr_id, under the same rules SAM enforces on its
/// own calendars: a base is a Global calendar without a base, only a Project or
/// Resource calendar has one, no activity calendar is a Resource calendar. A file
/// that breaks them is imported unclassified with a note; one that also names a
/// base is refused, as before, because its week would then be misread.
///
/// Two base links of real files are read as expected:
/// - a Global calendar's own base_clndr_id is not applied: links only a Project or Resource calendar to a Global
///   calendar ("Base Calendar for Holidays and Exceptions"), so a Global calendar's link is left over from an older
///   release (5 of the 16 real files: Global calendars based on another Global calendar, two of them the base of a
///   Project calendar that activities use);
/// - a base calendar the file does not hold (`in_file`: every clndr_id of its CALENDAR table) leaves the calendar on its
///   own stored week and exceptions: The standard behaviour writes a based calendar's clndr_data whole (all seven days, and in the real files
///   every exception of a base the file holds, 268 of 268 on most calendars), and SAM's import cannot reach the base.
///   The 19.12 release wrote 7 of the 16 real files with activity calendars based on a Global calendar that none of them holds.
///
/// A base that the file holds but SAM does not import (unreadable, or Do Not Import) is still refused.
fn apply_calendar_types(
    calendars: &mut BTreeMap<String, Calendar>,
    kinds: &BTreeMap<String, String>,
    bases: &BTreeMap<String, String>,
    activity_ids: &BTreeSet<String>,
    in_file: &BTreeSet<String>,
    notes: &mut Vec<String>,
) -> Result<()> {
    use sam_domain::calendars::CalendarType::{Global, Project, Resource};
    let local: BTreeMap<String, String> = calendars.iter().map(|(k, c)| (k.clone(), c.id.clone())).collect();
    let mut typed = calendars.clone();
    let mut problem: Option<String> = None;
    let mut any_base = false;
    let mut link_notes = Vec::new();
    for (id, c) in &mut typed {
        c.calendar_type = match kinds.get(id).map(String::as_str) {
            Some("CA_Base") => Some(Global),
            Some("CA_Project") => Some(Project),
            Some("CA_Rsrc") => Some(Resource),
            _ => None,
        };
        let base = bases.get(id).map(String::as_str).unwrap_or_default();
        if base.is_empty() {
            continue;
        }
        if c.calendar_type == Some(Global) {
            link_notes.push(format!("calendar {id} is a Global calendar, which links to no base: its base_clndr_id {base} is not applied"));
            continue;
        }
        if !in_file.contains(base) {
            link_notes.push(format!("calendar {id} is based on calendar {base}, which the file does not hold: its own stored week and exceptions are used"));
            continue;
        }
        any_base = true;
        match local.get(base) {
            Some(base_local) => c.base_calendar_id = Some(base_local.clone()),
            None => problem = problem.take().or(Some(format!("calendar {id} is based on calendar {base}, which is not imported"))),
        }
    }
    notes.extend(link_notes.into_iter().map(|note| format!("CALENDAR: {note}")));
    for (id, c) in &typed {
        if let Some(base) = &c.base_calendar_id {
            let ok_kind = matches!(c.calendar_type, Some(Project | Resource));
            let base_ok = typed.values().find(|b| &b.id == base)
.is_some_and(|b| b.calendar_type == Some(Global) && b.base_calendar_id.is_none());
            if !ok_kind || !base_ok {
                problem = problem.take().or(Some(format!(
                    "calendar {id} has a base but is not a Project or Resource calendar, or the base is not a Global calendar without a base")));
            }
        }
        if activity_ids.contains(id) && c.calendar_type == Some(Resource) {
            problem = problem.take().or(Some(format!("calendar {id} is a Resource calendar used by an activity or as the project calendar")));
        }
    }
    match problem {
        None => *calendars = typed,
        Some(reason) if any_base => return Err(format!("CALENDAR: {reason}; populated base_clndr_id input is not represented by this import profile")),
        Some(reason) => notes.push(format!("Calendar types were not applied: {reason}")),
    }
    Ok(())
}

/// Tables kept in the source only. They do not move dates when nothing is
/// leveled and no activity is Resource Dependent (both refused).
const NON_DRIVING_TABLES: &[&str] = &[
    "SAMMSP", "SAMMSPDATA", "TASKDOC",
    "CURRTYPE", "OBS", "FINDATES", "FINTMPL", "RSRC", "TASKRSRC", "RSRCRATE", "ROLES", "RSRCROLE", "UDFTYPE",
    "UDFVALUE", "ACTVTYPE", "ACTVCODE", "TASKACTV", "MEMOTYPE", "TASKMEMO", "PROJCOST", "COSTTYPE",
    "ACCOUNT", "TASKPROC", crate::xml_import::XML_TABLE,
    // X6/X7: risk and WBS resource quantity records do not move dates; they stay in the retained source bytes and
    // go back unchanged. behaviour on them is unverified (no capture).
    "RISKTYPE", "PRORISK", "PROJRISK", "WBSRSRC", "WBSRSRC_QTY",
    // Real the 6.0 release and 7.0 files: the resource
    // code dictionary and its assignments (RCATTYPE, RCATVAL, RSRCRCAT: release 22 XER data map "Resource Codes", "Resource
    // Code Values", "Resource Code Assignments") group and filter resources, and POBS (the standard behaviour 6.x/7.x, not in the 22 map)
    // is a dictionary no row of these files names (RSRC, ROLES and TASKRSRC pobs_id are all empty). None moves a
    // date; they stay in the retained bytes and go back as expected.
    "RCATTYPE", "RCATVAL", "RSRCRCAT", "POBS",
    // real-expressway (the 7.0 release): the units-of-measure dictionary its Material resources name (release 22 XER data map
    // "Units of Measure"; the reviewed copy types it for Material) and the WBS notebook ("EPS, Project and WBS
    // Notebook", like TASKMEMO). Neither moves a date.
    "UMEASURE", "WBSMEMO",
    // real-cca-16146 (the 6.0 release): project codes (PCATTYPE, PCATVAL, PROJPCAT: "Project Codes", "Project Code Values",
    // "Project Code Assignments") and issue-monitoring thresholds (PROJTHRS, THRSPARM: "Thresholds",
    // "Threshold Parameters"), none of which moves a date.
    "PCATTYPE", "PCATVAL", "PROJPCAT", "PROJTHRS", "THRSPARM",
    // Real the 16.2 release files: the timesheet overhead codes ("Overhead Codes", nonwork_code and
    // nonwork_type), a dictionary no activity names. It moves no date.
    "NONWORK",
    // XER file. The standard XER Import/Export Data Map Guide (Project) 22 to 26 names each of them; none is a Schedule
    // input (the standard scheduler reads TASK, TASKPRED, CALENDAR, SCHEDOPTIONS, PROJECT, and for Resource Dependent
    // activities and leveling the resource tables, which have their own rules above and below):
    // - financial periods' stored past period actuals ("Activity Past Period Actuals" TASKFIN, "Resource Assignment
    //   Past Period Actuals" TRSRCFIN; the 22.12 release and 25.12 export layouts carry both; the reviewed resource copy admits
    //   TRSRCFIN as SAM finance records, finance_network/period_admission.rs);
    // - budgets and funding ("Budget Changes" BUDGCHNG, "WBS Budgets" WBSBUDG, "Project Funding" PROJFUND, "Funding
    //   Sources" FUNDSRC), "Project Estimates" PROJEST, "WBS Milestones" WBSSTEP (earned value weights);
    // - issues ("Project Issues" PROJISSU, "Issue History" ISSUHIST), "Document Categories" DOCCATG, "Document Status
    //   Codes" DOCSTAT, "Activity Notes" TASKNOTE, "Activity Owners" TASKUSER, "Activity Feedback" TASKFDBK;
    // - role codes (ROLECATTYPE, ROLECATVAL, ROLERCAT, and ROLRCAT as SAM's retained-source list names it) and
    //   assignment codes (ASGNMNTCATTYPE, ASGNMNTCATVAL, ASGNMNTACAT, ASGNMNTCAT);
    // - the risk register as the 17.12 release writes it (PROJRISK, TASKRISK: a public the 17.12 release export; the database tables
    //   behind the guide's PRORISK), EXPPROJ (in SAM's table list) and BASELINE_EXPORT (the baseline picker rows of a
    //   packet, project_import/packet.rs).
    // A table no release writes still blocks Schedule: a newer release may schedule from it.
    "TASKFIN", "TRSRCFIN", "BUDGCHNG", "WBSBUDG", "PROJFUND", "FUNDSRC", "PROJEST", "WBSSTEP",
    "PROJISSU", "ISSUHIST", "DOCCATG", "DOCSTAT", "TASKNOTE", "TASKUSER", "TASKFDBK",
    "ROLECATTYPE", "ROLECATVAL", "ROLERCAT", "ROLRCAT", "ASGNMNTCATTYPE", "ASGNMNTCATVAL", "ASGNMNTACAT", "ASGNMNTCAT",
    "PROJRISK", "TASKRISK", "EXPPROJ", "BASELINE_EXPORT",
];
/// Documented supplementary records are archived for ordinary, unlevelled
/// scheduling. The proof-pass comparison with licensed the standard behaviour is still pending.
/// Archived tables that stay archived when the project levels while scheduling (opdiff2, od-uo-lvsch: the Schedule of
/// action options, work products and phases: none limits or orders resource demand, so they move no leveled date.
const LEVELING_NEUTRAL_TABLES: &[&str] = &["APPLYACTOPTIONS", "DOCUMENT", "PHASE", "ROLERATE"];
const UNLEVELLED_ARCHIVE_TABLES: &[&str] = &[
    "APPLYACTOPTIONS", "DOCUMENT", "PHASE", "ROLERATE", "RSRCLEVELLIST", "RSRCCURVDATA",
    // limits; a 15.2-and-older layout's ROLELIMIT is folded into ROLERATE as the file is read, xer_version.rs). Like
    // ROLERATE it moves no date of an unleveled Schedule.
    "ROLELIMIT",
];
/// copy and the Schedule's typing of the retained file (`resource_copy::schedule_projection`) carry them into SAM's
/// shift model (SHIFT and SHIFTPER, RSRC.shift_id, RSRCRATE.shift_period_id). A shift moves no date when nothing is
/// leveled, and Level Resources on the standard rules (`sam_engine::level_compat`, also what leveling while scheduling runs for an
/// imported project) limits each hour by the Max Units/Time of the shift period covering it (the 25.12 release help, Define
/// resource shifts: "the limits for that period are determined from the shift definition for that resource"). So they
/// are admitted whether or not the project levels while scheduling.
const SHIFT_TABLES: &[&str] = &["SHIFT", "SHIFTPER"];
/// Known non-driving metadata or externally calculated outputs, kept only in the
/// source archive. No arbitrary new column is presumed harmless. These fields
/// are not claimed to be editable or semantically round-tripped.
pub(crate) fn archive_only(table: &str, field: &str) -> bool {
    archive_list(table).split_whitespace().any(|f| f == field)
}
pub(crate) fn archive_list(table: &str) -> &'static str {
    match table {
        // PROJECT's last six: release 22 XER data map "Resources Edit Percent Complete", "Risk Level",
        // "Contains Summarized Data Only" (its Y is a blocker, see the import loop) and the timesheet flags
        // "Resource can view activities from an inactive project" (both spellings) and the 6.0 release's mark-finished flag.
        // Then the 16.2 release's eight that the 22.12 and 25.12 layouts no longer carry:
        // update control, project history interval and level, publication flag and priority, and the WBS hierarchy
        // settings of the standard integrations. None is a Schedule input; SAM's import read of both files matched the standard stored
        // values 9,057 of 9,057.
        // Then: The 25.12 release's project and user baselines (base_proj_id, base_proj_id1,
        // base_proj_id2; its export layout, after next_data_date), the guide's check-out, integration, Microsoft
        // Project and summary columns (checkout_date, checkout_user_id, intg_proj_type, msp_managed_flag,
        // sum_data_date), and the 16.2 release's last leveling date, risk matrix, publication date and schedule type
        // (last_level_date, matrix_id, px_last_update_date, schedule_type: not in the 22.12 release and later, which drop them
        // on import). None is a Schedule input.
        "PROJECT" => {
            "fy_start_month_num rsrc_self_add_flag allow_complete_flag rsrc_multi_assign_flag checkout_flag step_complete_flag cost_qty_recalc_flag batch_sum_flag name_sep_char def_complete_pct_type acct_id orig_proj_id source_proj_id base_type_id sum_base_proj_id task_code_base task_code_step priority_num wbs_max_sum_level strgy_priority_num last_checksum def_cost_per_qty scd_end_date add_date last_tasksum_date def_duration_type task_code_prefix guid def_qty_type add_by_name web_local_root_path proj_url def_rate_type add_act_remain_flag act_this_per_link_flag def_task_type act_pct_link_flag task_code_prefix_flag def_rollup_dates_flag use_project_baseline_flag rem_target_link_flag reset_planned_flag allow_neg_act_flag sum_assign_level last_fin_dates_id fintmpl_id last_baseline_update_date cr_external_key apply_actuals_date location_id last_schedule_date loaded_scope_level export_flag new_fin_dates_id baselines_to_export baseline_names_to_export next_data_date close_period_flag sum_refresh_date trsrcsum_loaded sumtask_loaded chng_eff_cmp_pct_flag risk_level sum_only_flag ts_rsrc_mark_act_finish_flag ts_rsrc_vw_inact_actv_flag ts_rsrc_vs_inact_actv_flag control_updates_flag hist_interval hist_level px_enable_publication_flag px_priority sched_wbs_heir_type sync_wbs_heir_flag wbs_heir_levels base_proj_id base_proj_id1 base_proj_id2 checkout_date checkout_user_id intg_proj_type msp_managed_flag sum_data_date last_level_date matrix_id px_last_update_date schedule_type"
        }
        "CALENDAR" => "default_flag proj_id last_chng_date clndr_type rsrc_private",
        "SCHEDOPTIONS" => {
            "schedoptions_id level_float_thrs_cnt level_outer_assign_flag level_outer_assign_priority level_over_alloc_pct level_within_float_flag level_keep_sched_date_flag level_all_rsrc_flag limit_multiple_longest_path_calc max_multiple_longest_path use_total_float_multiple_longest_paths key_activity_for_multiple_longest_paths LevelPriorityList"
        }
        // status_reviewer: the guide's "User reviewing status" of a WBS element (the 16.2 release files and the
        // 22 to 26 guides), not a Schedule input.
        "PROJWBS" => {
            "obs_id seq_num est_wt sum_data_flag status_code phase_id ev_user_pct ev_etc_user_value orig_cost indep_remain_total_cost ann_dscnt_rate_pct dscnt_period_type indep_remain_work_qty anticip_start_date anticip_end_date ev_compute_type ev_etc_compute_type guid tmpl_guid plan_open_state status_reviewer"
        }
        // TASK review_type: "Review Status (the standard behaviour only)", a timesheet review flag
        // (real-expressway: RV_OK on all 823 rows). control_updates_flag: The 16.2 release's update control flag,
        // not in the 22.12 and 25.12 layouts. Then: review_end_date, the guide's
        // finish date of an activity proposed complete on a timesheet; the 16.2 release's cost breakdown structure link and its
        // risk analysis dates (cbs_id, pre_pess_start_date, pre_pess_finish_date, post_pess_start_date,
        // post_pess_finish_date) and the 6.0 release's old_restart_date, old_reend_date, old_remain_drtn_hr_cnt, none of which
        // The 22.12 release and later have (they drop them on import). None is a Schedule input.
        "TASK" => {
            "phys_complete_pct act_work_qty remain_work_qty target_work_qty target_equip_qty act_equip_qty remain_equip_qty act_this_per_work_qty act_this_per_equip_qty rsrc_id rev_fdbk_flag est_wt lock_plan_flag auto_compute_act_flag total_float_hr_cnt free_float_hr_cnt late_start_date late_end_date early_start_date early_end_date restart_date reend_date target_start_date target_end_date rem_late_start_date rem_late_end_date priority_type float_path float_path_order guid tmpl_guid driving_path_flag create_date update_date create_user update_user location_id crt_path_num review_type control_updates_flag review_end_date cbs_id pre_pess_start_date pre_pess_finish_date post_pess_start_date post_pess_finish_date old_restart_date old_reend_date old_remain_drtn_hr_cnt"
        }
        "TASKPRED" => "comments float_path aref arls",
        // UI-02 reads phase_id and phase_name (the WBS category values); the dictionary order stays in the source.
        "PHASE" => "seq_num",
        _ => "",
    }
}

/// `to` takes the working time of `from` (weeks, exceptions and hour counts); its ID and type stay.
fn take_calendar_data(to: &mut Calendar, from: &Calendar) {
    to.working_weekdays = from.working_weekdays.clone();
    to.work_intervals = from.work_intervals.clone();
    to.weekday_intervals = from.weekday_intervals.clone();
    to.exceptions = from.exceptions.clone();
    to.mspdi_exceptions = from.mspdi_exceptions.clone();
    to.hours_per_day = from.hours_per_day;
    to.hours_per_week = from.hours_per_week;
    to.hours_per_month = from.hours_per_month;
    to.hours_per_year = from.hours_per_year;
}

fn same_week(a: &Calendar, b: &Calendar) -> bool {
    a.working_weekdays == b.working_weekdays
        && a.work_intervals == b.work_intervals
        && a.weekday_intervals == b.weekday_intervals
        && a.exceptions == b.exceptions
        && a.hours_per_day == b.hours_per_day
        && a.hours_per_week == b.hours_per_week
        && a.hours_per_month == b.hours_per_month
        && a.hours_per_year == b.hours_per_year
}

/// Resources and roles of the file against the database's. SAM keeps their data archive-only, so the outcome is
/// reported (Preview) and no value of the projection changes.
fn global_records(xer: &XerDocument, globals: &GlobalData, out: &mut Vec<GlobalUse>) {
    use global_data::{Decision, decide};
    let currencies: Vec<String> = globals.currencies.iter().map(|c| c.short_name.clone()).collect();
    for (table, field, kind, known, action) in [
        ("RSRC", "rsrc_short_name", "resource", &globals.resources, globals.resource_action),
        ("ROLES", "role_short_name", "role", &globals.roles, globals.role_action),
        ("CURRTYPE", "curr_short_name", "currency", &currencies, globals.currency_action),
    ] {
        let Ok(t) = xer.table(table) else { continue };
        let Ok(i) = t.field(field) else { continue };
        let mut seen = BTreeSet::new();
        for row in &t.rows {
            let key = row[i].as_str();
            if key.is_empty() || !seen.insert(key) {
                continue;
            }
            let outcome = match decide(action, known.iter().any(|k| k == key)) {
                Decision::UseExisting => "reused existing",
                Decision::UseFile => "updated existing",
                Decision::Insert => "inserted new",
                Decision::Missing => "not imported",
            };
            out.push(GlobalUse { kind: kind.into(), key: key.into(), outcome: outcome.into(), differs: false });
        }
    }
}

/// By construction: every table and column
/// some release writes in an XER file has a
/// handling here, so the standard data never meets an "Unmodeled table" or "Unmodeled populated column" Schedule blocker.
#[cfg(test)]
mod compat_format_tests {
    use super::*;

    /// Tables whose columns the importer reads one by one (`project_tables`); PHASE and WBSMEMO only when a WBS
    /// element names a category or the notebook has its columns, so they also need a table handling.
    const READ_TABLES: [&str; 6] = ["PROJECT", "CALENDAR", "SCHEDOPTIONS", "PROJWBS", "TASK", "TASKPRED"];

    fn read_column(table: &str, column: &str) -> bool {
        loading::compat_column(table, column)
            || match table {
                "PHASE" => ["phase_id", "phase_name"].contains(&column) || archive_only(table, column),
                "WBSMEMO" => ["wbs_id", "memo_type_id", "wbs_memo", "proj_id", "wbs_memo_id"].contains(&column),
                _ => false,
            }
    }

    #[test]
    fn every_table_and_column_some_compat_release_writes_has_a_handling() {
        let mut unhandled = BTreeSet::new();
        for row in crate::xer_compat_format::rows() {
            let read = READ_TABLES.contains(&row.table) || ["PHASE", "WBSMEMO"].contains(&row.table);
            if read && !read_column(row.table, row.column) {
                unhandled.insert(format!("{}.{} ({})", row.table, row.column, row.releases));
            }
            // SHIFT_TABLES: kept whole and admitted whether or not the project levels while scheduling.
            let table_handled = NON_DRIVING_TABLES.contains(&row.table)
                || UNLEVELLED_ARCHIVE_TABLES.contains(&row.table)
                || SHIFT_TABLES.contains(&row.table);
            if !READ_TABLES.contains(&row.table) && !table_handled {
                unhandled.insert(format!("table {}", row.table));
            }
        }
        assert!(unhandled.is_empty(), "The standard behaviour writes these, and SAM has no handling for them: {unhandled:?}");
    }

    #[test]
    fn columns_only_older_releases_write_are_archived_with_a_note_and_never_block() {
        for row in crate::xer_compat_format::rows().filter(|row| READ_TABLES.contains(&row.table)) {
            if crate::xer_compat_format::older_release_only(row.table, row.column) {
                assert!(archive_only(row.table, row.column), "{}.{}", row.table, row.column);
            }
        }
    }
}
