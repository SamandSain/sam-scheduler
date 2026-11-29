//! IPMDAR Schedule Performance Dataset, version 1.0 (EXCHANGE-008 part 1): a SAM project's schedule
//! as the ZIP of JSON tables the IPMDAR File Format Specification defines, and a checker for any such
//! file. SAM's own build to that specification; no behaviour is claimed. See the project documentation.
//! The Contract Performance Dataset (cost, earned value) is a separate slice (X-H1-CPD).
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use sam_domain::{
    assignments::ResourceAssignment,
    schedule::{Activity, Calendar, DatedCalendarOverride, Hours, SignedHours},
    workspace::{CalculatedSchedule, ProjectDocument, ResourceType},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    io::{Cursor, Read, Write},
};

use crate::ipmdar_compat::dec;

type Result<T> = std::result::Result<T, String>;

/// The exact text of FileType.txt.
pub const FILE_TYPE: &str = "IPMDAR_SCHEDULE_PERFORMANCE_DATASET/1.0";
/// Written when the planner supplies no statement: the field cannot be empty.
pub const DEFAULT_DISTRIBUTION: &str = "Distribution statement not set by SAM; the contractor must assign one before delivery";
const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_ENTRY: u64 = 256 * 1024 * 1024;
const MAX_UNPACKED: u64 = 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 64;

/// Duration units written to every duration, float and lag in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    Days,
    Hours,
}
impl Units {
    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "days" => Ok(Self::Days),
            "hours" => Ok(Self::Hours),
            _ => Err("Duration units must be days or hours".into()),
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Days => "DAYS",
            Self::Hours => "HOURS",
        }
    }
}

/// Dataset and contract identification the planner supplies (a JSON file). Everything is optional;
/// SAM has no place to keep it, so it is never guessed.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub security_marking: Option<String>,
    pub distribution_statement: Option<String>,
    pub contractor_name: Option<String>,
    /// DUNS, DUNS_PLUS_4 or CAGE.
    pub contractor_id_code_type: Option<String>,
    pub contractor_id_code: Option<String>,
    pub contractor_address_street: Option<String>,
    pub contractor_address_city: Option<String>,
    pub contractor_address_state: Option<String>,
    pub contractor_address_country: Option<String>,
    pub contractor_address_zip_code: Option<String>,
    pub point_of_contact_name: Option<String>,
    pub point_of_contact_title: Option<String>,
    pub point_of_contact_telephone: Option<String>,
    pub point_of_contact_email: Option<String>,
    pub contract_name: Option<String>,
    pub contract_number: Option<String>,
    pub contract_type: Option<String>,
    pub contract_task_or_effort_name: Option<String>,
    pub program_name: Option<String>,
    pub program_phase: Option<String>,
    pub evms_accepted: Option<bool>,
    pub evms_acceptance_date: Option<String>,
    /// yyyy-mm-dd; the standard behaviour writes the day of the export when the template leaves it empty.
    #[serde(default)]
    pub reporting_period_end_date: Option<String>,
}
impl Metadata {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        serde_json::from_slice(bytes).map_err(|e| format!("IPMDAR metadata file: {e}"))
    }
}

/// A frozen baseline: its document and, when it was scheduled, its calculated dates.
pub struct BaselineInput<'a> {
    pub document: &'a ProjectDocument,
    pub calculation: Option<&'a CalculatedSchedule>,
}
pub struct Request<'a> {
    pub document: &'a ProjectDocument,
    /// The current, up-to-date calculation of the project (the caller checks it is current).
    pub calculation: Option<&'a CalculatedSchedule>,
    /// The project baseline, when one is assigned.
    pub baseline: Option<BaselineInput<'a>>,
    pub units: Units,
    pub metadata: &'a Metadata,
    /// The enterprise OBS: names each task's responsible OBS element (the standard behaviour writes OBSElementID).
    pub obs: Option<&'a sam_domain::obs::Directory>,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub file_type: &'static str,
    pub duration_units: &'static str,
    pub rows: BTreeMap<String, usize>,
    pub notices: Vec<String>,
    pub bytes: usize,
    pub sha256: String,
}
pub struct Export {
    pub bytes: Vec<u8>,
    pub report: Report,
}
#[derive(Debug, Serialize)]
pub struct Summary {
    pub rows: BTreeMap<String, usize>,
}

// ---------------------------------------------------------------------------------------------
// Calendars and dates
// ---------------------------------------------------------------------------------------------

type Shifts = Vec<(i64, i64)>;
pub(crate) struct Cal {
    week: [Shifts; 7],
    exceptions: BTreeMap<NaiveDate, Shifts>,
    /// Hours in one working day, the conversion to Days.
    hpd: f64,
}
pub(crate) fn minute_of(text: &str) -> Result<i64> {
    let bad = || format!("Invalid work interval time {text:?}");
    let (h, m) = text.split_once(':').ok_or_else(bad)?;
    let (h, m): (i64, i64) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
    if !(0..=24).contains(&h) || !(0..60).contains(&m) {
        return Err(bad());
    }
    Ok(h * 60 + m)
}
fn shifts_of(list: &[[String; 2]]) -> Result<Shifts> {
    list.iter().map(|[a, b]| Ok((minute_of(a)?, minute_of(b)?))).collect()
}
impl Cal {
    pub(crate) fn new(c: &Calendar) -> Result<Self> {
        let base = shifts_of(&c.work_intervals)?;
        let mut week: [Shifts; 7] = Default::default();
        for weekday in 1..=7u32 {
            if c.working_weekdays.contains(&weekday) {
                week[(weekday - 1) as usize] = match c.weekday_intervals.get(&weekday) {
                    Some(list) => shifts_of(list)?,
                    None => base.clone(),
                };
            }
        }
        let mut exceptions = BTreeMap::new();
        for value in &c.exceptions {
            let item = DatedCalendarOverride::read(value)
.map_err(|_| format!("Calendar {}: an unrecognized exception is retained; IPMDAR export is blocked", c.id))?;
            let day = NaiveDate::parse_from_str(&item.date, "%Y-%m-%d").map_err(|_| format!("Calendar {}: invalid exception date {:?}", c.id, item.date))?;
            exceptions.insert(day, shifts_of(&item.work_intervals)?);
        }
        let hpd = c.hours_per_day.minutes() as f64 / 60.0;
        if hpd <= 0.0 {
            return Err(format!("Calendar {}: hours per day must be positive", c.id));
        }
        Ok(Self { week, exceptions, hpd })
    }
    fn shifts(&self, day: NaiveDate) -> &[(i64, i64)] {
        match self.exceptions.get(&day) {
            Some(s) => s,
            None => &self.week[day.weekday().num_days_from_monday() as usize],
        }
    }
    fn day_minutes(&self, day: NaiveDate) -> i64 {
        self.shifts(day).iter().map(|(a, b)| (b - a).max(0)).sum()
    }
    /// Working minutes from `from` to `to` on this calendar; negative when `to` is earlier.
    pub(crate) fn work(&self, from: NaiveDateTime, to: NaiveDateTime) -> Result<i64> {
        if to < from {
            return Ok(-self.work(to, from)?);
        }
        if (to.date() - from.date()).num_days() > 40_000 {
            return Err("A calendar span is longer than 40000 days".into());
        }
        let (mut total, mut day) = (0, from.date());
        loop {
            let low = if day == from.date() { i64::from(from.hour()) * 60 + i64::from(from.minute()) } else { 0 };
            let high = if day == to.date() { i64::from(to.hour()) * 60 + i64::from(to.minute()) } else { 1440 };
            for &(a, b) in self.shifts(day) {
                let (lo, hi) = (a.max(low), b.min(high));
                if hi > lo {
                    total += hi - lo;
                }
            }
            if day >= to.date() {
                break;
            }
            day = day.succ_opt().ok_or("Calendar date overflow")?;
        }
        Ok(total)
    }
    fn units(&self, minutes: f64, units: Units) -> f64 {
        match units {
            Units::Hours => minutes / 60.0,
            Units::Days => minutes / 60.0 / self.hpd,
        }
    }
}
pub(crate) fn dt(text: &str) -> Result<NaiveDateTime> {
    let parsed = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.ok()
.or_else(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)));
    parsed.ok_or_else(|| format!("Invalid date {text:?}"))
}
fn opt_dt(text: &Option<String>) -> Result<Option<NaiveDateTime>> {
    match text.as_deref() {
        Some(t) if !t.is_empty() => dt(t).map(Some),
        _ => Ok(None),
    }
}
pub(crate) fn day_text(d: NaiveDateTime) -> String {
    d.format("%Y-%m-%d").to_string()
}
fn val<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    values.get(key).map(String::as_str).filter(|s| !s.is_empty())
}
fn signed_minutes(text: &str) -> Result<i64> {
    SignedHours::parse(text).map(|h| i64::from(h.minutes()))
}
pub(crate) fn num(x: f64) -> Value {
    let r = (x * 10_000.0).round() / 10_000.0;
    if r.fract() == 0.0 && r.abs() < 1e15 {
        Value::from(r as i64)
    } else {
        serde_json::Number::from_f64(r).map_or(Value::Null, Value::Number)
    }
}

// ---------------------------------------------------------------------------------------------
// Strings
// ---------------------------------------------------------------------------------------------

fn prohibited(c: char) -> bool {
    matches!(c as u32, 0..=8 | 0xB | 0xC | 0xE..=0x1F | 0x7F)
}
/// Normalized whitespace and no prohibited control characters.
pub(crate) fn norm(text: &str) -> String {
    text.chars().filter(|c| !prohibited(*c) || c.is_whitespace()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}
pub(crate) fn text_ok(text: &str) -> String {
    text.chars().filter(|c| !prohibited(*c)).collect()
}
/// An ID: printable ASCII with single inner spaces. Refused, not repaired, so identities stay exact.
pub(crate) fn sid(text: &str) -> Result<String> {
    if text.is_empty() || text.trim() != text || text.contains("  ") || !text.chars().all(|c| (' '..='~').contains(&c)) {
        return Err(format!("{text:?} cannot be an IPMDAR ID (printable ASCII, single spaces, no leading or trailing space)"));
    }
    Ok(text.to_owned())
}
fn name_or(text: Option<&String>, fallback: &str) -> String {
    let n = text.map(|t| norm(t)).unwrap_or_default();
    if n.is_empty() { norm(fallback) } else { n }
}

pub(crate) type Rec = Map<String, Value>;
pub(crate) fn put(m: &mut Rec, key: &str, value: impl Into<Value>) {
    m.insert(key.into(), value.into());
}
pub(crate) fn put_some(m: &mut Rec, key: &str, value: Option<Value>) {
    if let Some(v) = value {
        m.insert(key.into(), v);
    }
}
pub(crate) fn put_text(m: &mut Rec, key: &str, value: &Option<String>, plain: bool) {
    if let Some(t) = value {
        let t = if plain { norm(t) } else { text_ok(t) };
        if !t.is_empty() {
            m.insert(key.into(), Value::String(t));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------------------------

#[allow(dead_code)]
struct Row {
    start: NaiveDateTime,
    finish: NaiveDateTime,
    early: (NaiveDateTime, NaiveDateTime),
    late: (NaiveDateTime, NaiveDateTime),
    tf_min: i64,
    ff_min: i64,
    critical: bool,
    actual_start: Option<NaiveDateTime>,
    actual_finish: Option<NaiveDateTime>,
    remaining_min: i64,
    actual_min: i64,
    completed: bool,
    baseline: Option<(NaiveDateTime, NaiveDateTime, i64)>,
    /// Calculated (duration) percent complete as expected: 100.0 when finished, 0.0 when not started, 0.000 for a
    /// Level of Effort, otherwise the 28-digit decimal of actual / (actual + remaining).
    pct: String,
    /// Physical percent complete: 100 when finished, otherwise the planner's entry.
    physical: f64,
}
fn constraint_type(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "sam_mandatory_start_v1" => "MUST_START_ON",
        "sam_mandatory_finish_v1" => "MUST_FINISH_ON",
        "sam_as_late_as_possible_v1" => "AS_LATE_AS_POSSIBLE",
        "sam_start_on_v1" => "SHOULD_START_ON",
        "sam_finish_on_v1" => "SHOULD_FINISH_ON",
        "sam_start_on_or_after_v1" => "START_NO_EARLIER_THAN",
        "sam_start_on_or_before_v1" => "START_NO_LATER_THAN",
        "sam_finish_on_or_after_v1" => "FINISH_NO_EARLIER_THAN",
        "sam_finish_on_or_before_v1" => "FINISH_NO_LATER_THAN",
        _ => return None,
    })
}
fn relationship_type(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "FS" => "FINISH_TO_START",
        "SS" => "START_TO_START",
        "FF" => "FINISH_TO_FINISH",
        "SF" => "START_TO_FINISH",
        _ => return None,
    })
}

/// Build the dataset for the project and check it against the specification before returning it.
/// The DatasetMetadata fields both datasets share (nothing guessed).
pub(crate) fn metadata_record(md: &Metadata, notices: &mut Vec<String>) -> Rec {
    let mut meta = Rec::new();
    put_text(&mut meta, "SecurityMarking", &md.security_marking, true);
    put(&mut meta, "DistributionStatement", text_ok(md.distribution_statement.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(DEFAULT_DISTRIBUTION)));
    if md.distribution_statement.as_deref().map_or(true, |s| s.trim().is_empty()) {
        notices.push("No distribution statement was supplied; a placeholder was written. Set one in the metadata file before delivery.".into());
    }
    for (key, v, plain) in [
        ("ContractorName", &md.contractor_name, true),
        ("ContractorIDCodeTypeID", &md.contractor_id_code_type, true),
        ("ContractorIDCode", &md.contractor_id_code, true),
        ("ContractorAddress_Street", &md.contractor_address_street, false),
        ("ContractorAddress_City", &md.contractor_address_city, true),
        ("ContractorAddress_State", &md.contractor_address_state, true),
        ("ContractorAddress_Country", &md.contractor_address_country, true),
        ("ContractorAddress_ZipCode", &md.contractor_address_zip_code, true),
        ("PointOfContactName", &md.point_of_contact_name, true),
        ("PointOfContactTitle", &md.point_of_contact_title, true),
        ("PointOfContactTelephone", &md.point_of_contact_telephone, true),
        ("PointOfContactEmail", &md.point_of_contact_email, true),
        ("ContractName", &md.contract_name, true),
        ("ContractNumber", &md.contract_number, true),
        ("ContractType", &md.contract_type, true),
        ("ContractTaskOrEffortName", &md.contract_task_or_effort_name, true),
        ("ProgramName", &md.program_name, true),
        ("ProgramPhase", &md.program_phase, true),
        ("EVMSAcceptanceDate", &md.evms_acceptance_date, true),
    ] {
        put_text(&mut meta, key, v, plain);
    }
    if let Some(b) = md.evms_accepted {
        put(&mut meta, "EVMSAccepted", b);
    }
    meta
}
pub(crate) fn software_record() -> Rec {
    let mut software = Rec::new();
    for prefix in ["Data_", "Export_"] {
        put(&mut software, &format!("{prefix}SoftwareName"), "SAM Scheduler");
        put(&mut software, &format!("{prefix}SoftwareVersion"), env!("CARGO_PKG_VERSION"));
    }
    software
}

pub fn export(req: &Request) -> Result<Export> {
    let doc = req.document;
    let calc = req.calculation.ok_or_else(|| format!("Project {} has to be scheduled and summarised to be exported in IPMDAR format.", doc.input.project.id))?;
    let units = req.units;
    let mut notices: Vec<String> = Vec::new();
    // The standard IPMDAR template marks the Contractor ID Code mandatory (its Save refuses without one; the wording of
    // The standard message is not captured, CAPTURE-QUEUE row 91): SAM refuses the export, naming the field.
    if req.metadata.contractor_id_code.as_deref().map_or(true, |c| c.trim().is_empty()) {
        return Err("Contractor ID Code is required to export in IPMDAR format: enter it in the dataset metadata (contractor_id_code).".into());
    }
    let project = &doc.input.project;
    let data_date = dt(&project.data_date)?;
    if doc.input.activities.is_empty() {
        return Err("The project has no activities to report".into());
    }
    let results: HashMap<&str, &BTreeMap<String, String>> =
        calc.activities.iter().filter(|r| r.key.project == project.id).map(|r| (r.key.activity.as_str(), &r.values)).collect();
    let cals: HashMap<String, Cal> = doc.input.calendars().map(|c| Ok((c.id.clone(), Cal::new(c)?))).collect::<Result<_>>()?;
    if !cals.contains_key(&doc.input.calendar.id) {
        return Err("The project's primary calendar is missing".into());
    }
    // numbers each calendar (638, 641, 642 in its database) and lists the calendar's own name beside it. SAM holds
    // no such object numbers, so each calendar gets a stable ordinal: its place in the project's calendar list
    // (the project calendar first, then the others as stored), counted from 1. It differs from the standard database numbers.
    let cal_no: HashMap<String, String> = doc.input.calendars().enumerate().map(|(i, c)| (c.id.clone(), (i + 1).to_string())).collect();
    let lag_mode = doc.settings.lag_calendar.as_str();
    if !matches!(lag_mode, "predecessor" | "successor" | "project_default") {
        return Err(format!("Relationship lag calendar {lag_mode:?} has no IPMDAR equivalent (a lag names the predecessor, successor or project calendar); change the option before exporting"));
    }
    let base_view = match &req.baseline {
        None => None,
        Some(b) => {
            let acts: HashMap<&str, &Activity> = b.document.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
            let res: HashMap<&str, &BTreeMap<String, String>> = b
.calculation
.map(|c| c.activities.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect())
.unwrap_or_default();
            Some((acts, res))
        }
    };
    if req.baseline.is_none() {
        notices.push("No project baseline is assigned: baseline dates, durations and variances are omitted.".into());
    }

    // Per-activity rows.
    let mut rows: HashMap<&str, Row> = HashMap::new();
    let mut baseline_missing = 0usize;
    for a in &doc.input.activities {
        let cal = cals.get(&a.calendar).ok_or_else(|| format!("Activity {} uses calendar {}, which the project does not hold", a.id, a.calendar))?;
        let r = results.get(a.id.as_str()).ok_or_else(|| format!("No calculated dates for activity {}; schedule again before the IPMDAR export", a.id))?;
        let completed = a.status == "completed";
        let (a_start, a_finish) = (opt_dt(&a.actual_start)?, opt_dt(&a.actual_finish)?);
        let pick = |k: &str| val(r, k).map(dt).transpose();
        let (es, ef, ls, lf) = (pick("early_start_date")?, pick("early_end_date")?, pick("late_start_date")?, pick("late_end_date")?);
        let start = a_start.or(es).ok_or_else(|| format!("Activity {} has no start date", a.id))?;
        let finish = a_finish.or(ef).ok_or_else(|| format!("Activity {} has no finish date", a.id))?;
        let early = (es.unwrap_or(start), ef.unwrap_or(finish));
        let late = (ls.unwrap_or(early.0), lf.unwrap_or(early.1));
        let tf_min = if completed { 0 } else { val(r, "total_float_hr_cnt").map(signed_minutes).transpose()?.unwrap_or(0) };
        let ff_min = if completed { 0 } else { val(r, "free_float_hr_cnt").map(signed_minutes).transpose()?.unwrap_or(0) };
        let remaining_min = if completed {
            0
        } else if let Some(t) = val(r, "remain_drtn_hr_cnt") {
            signed_minutes(t)?
        } else {
            i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes())
        };
        let critical = !completed
            && matches!(a.activity_type.as_str(), "task_dependent" | "resource_dependent" | "start_milestone" | "finish_milestone")
            && if doc.settings.critical_method == "longest_path" {
                val(r, "sam_longest_path_v1") == Some("Y")
            } else {
                tf_min <= i64::from(doc.settings.critical_threshold_hours) * 60
            };
        let actual_min = match a_start {
            None => 0,
            Some(s) => cal.work(s, a_finish.unwrap_or(if completed { finish } else { data_date }).max(s))?,
        };
        let baseline = match &base_view {
            None => None,
            Some((acts, res)) => {
                let found = acts.get(a.id.as_str()).and_then(|b| {
                    let br = res.get(a.id.as_str());
                    let s = opt_dt(&b.actual_start).ok().flatten().or_else(|| br.and_then(|r| val(r, "early_start_date")).and_then(|t| dt(t).ok()));
                    let f = opt_dt(&b.actual_finish).ok().flatten().or_else(|| br.and_then(|r| val(r, "early_end_date")).and_then(|t| dt(t).ok()));
                    Some((s?, f?, i64::from(b.duration_hours.minutes())))
                });
                if found.is_none() {
                    baseline_missing += 1;
                }
                found
            }
        };
        let pct = if completed {
            "100.0".to_owned()
        } else if a.activity_type == "level_of_effort" {
            "0.000".to_owned()
        } else if a_start.is_none() {
            "0.0".to_owned()
        } else {
            crate::ipmdar_compat::percent_text(actual_min, remaining_min)
        };
        let physical = if completed { 100.0 } else { a.physical_percent_complete.as_deref().and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0) };
        rows.insert(
            a.id.as_str(),
            Row { start, finish, early, late, tf_min, ff_min, critical, actual_start: a_start, actual_finish: a_finish, remaining_min, actual_min, completed, baseline, pct, physical },
);
    }
    if baseline_missing > 0 {
        notices.push(format!("{baseline_missing} activities are not in the baseline (or it has no dates for them); their baseline fields are omitted."));
    }

    // Tasks: The standard behaviour exports the activities only (no row for a WBS node), in Activity ID order. The WBS code and the
    // responsible OBS element are fields of each task; every task is at outline Level 1.
    let wbs_ids: HashSet<&str> = doc.input.wbs.iter().map(|w| w.id.as_str()).collect();
    let parent_of: HashMap<&str, &str> = doc.input.wbs.iter().filter_map(|w| w.parent.as_deref().map(|p| (w.id.as_str(), p))).collect();
    for a in &doc.input.activities {
        if !wbs_ids.contains(a.wbs.as_str()) {
            return Err(format!("Activity {} is under WBS {}, which the project does not hold", a.id, a.wbs));
        }
    }
    let responsible = |wbs: &str| -> Option<String> {
        let dir = req.obs?;
        let managers = &doc.project_record.as_ref()?.responsible_managers;
        let mut at = Some(wbs);
        let mut hops = 0usize;
        while let Some(w) = at {
            if let Some(m) = managers.get(&format!("wbs:{w}")) {
                return dir.nodes.get(m).map(|n| norm(&n.name));
            }
            at = parent_of.get(w).copied();
            hops += 1;
            if hops > 100_000 {
                break;
            }
        }
        managers.get("project").and_then(|m| dir.nodes.get(m)).map(|n| norm(&n.name))
    };
    let mut ordered: Vec<&Activity> = doc.input.activities.iter().collect();
    ordered.sort_by(|a, b| a.id.cmp(&b.id));

    let mut tasks: Vec<Rec> = Vec::new();
    let mut schedule: Vec<Rec> = Vec::new();
    let mut outline: Vec<Rec> = Vec::new();
    let mut constraints: Vec<Rec> = Vec::new();
    let mut relationships: Vec<Rec> = Vec::new();
    for a in &ordered {
        let r = &rows[a.id.as_str()];
        let id = sid(&a.id)?;
        let ttype = match a.activity_type.as_str() {
            "task_dependent" | "resource_dependent" => "ACTIVITY",
            "start_milestone" | "finish_milestone" => "MILESTONE",
            "level_of_effort" => "HAMMOCK",
            "wbs_summary" => "SUMMARY",
            v => return Err(format!("Activity {}: type {v:?} has no IPMDAR task type", a.id)),
        };
        let mut t = Rec::new();
        put(&mut t, "ID", id.as_str());
        put(&mut t, "Name", name_or(doc.activity_names.get(&a.id), &a.id));
        put(&mut t, "TaskTypeID", ttype);
        put(&mut t, "WBSElementID", sid(&a.wbs)?);
        put_some(&mut t, "OBSElementID", responsible(&a.wbs).filter(|n| !n.is_empty()).map(Value::from));
        put(&mut t, "TaskPlanningLevelID", "ACTIVITY");
        tasks.push(t);

        let cal = &cals[&a.calendar];
        let mut m = Rec::new();
        put(&mut m, "TaskID", id.as_str());
        put(&mut m, "CalendarID", cal_no[&a.calendar].as_str());
        // The standard current duration is the remaining duration: 0 for a finished activity.
        put(&mut m, "CurrentDuration", dec(cal.units(r.remaining_min as f64, units)));
        put(&mut m, "CurrentStartDate", day_text(r.start));
        put(&mut m, "CurrentFinishDate", day_text(r.finish));
        put(&mut m, "EarlyStartDate", day_text(r.early.0));
        put(&mut m, "EarlyFinishDate", day_text(r.early.1));
        put(&mut m, "LateStartDate", day_text(r.late.0));
        put(&mut m, "LateFinishDate", day_text(r.late.1));
        put(&mut m, "FreeFloatDuration", dec(cal.units(r.ff_min as f64, units)));
        put(&mut m, "TotalFloatDuration", dec(cal.units(r.tf_min as f64, units)));
        put(&mut m, "OnCriticalPath", r.critical);
        if let Some((bs, bf, bd)) = r.baseline {
            put(&mut m, "BaselineDuration", dec(cal.units(bd as f64, units)));
            put(&mut m, "BaselineStartDate", day_text(bs));
            put(&mut m, "BaselineFinishDate", day_text(bf));
            // Positive means later than the baseline, current minus baseline on the task's calendar.
            put(&mut m, "StartVarianceDuration", dec(cal.units(cal.work(bs, r.start)? as f64, units)));
            put(&mut m, "FinishVarianceDuration", dec(cal.units(cal.work(bf, r.finish)? as f64, units)));
        }
        put(&mut m, "CalculatedPercentComplete", crate::ipmdar_compat::raw(&r.pct));
        put(&mut m, "PhysicalPercentComplete", dec(r.physical));
        put(&mut m, "RemainingDuration", dec(cal.units(r.remaining_min as f64, units)));
        put_some(&mut m, "ActualStartDate", r.actual_start.map(|d| Value::String(day_text(d))));
        put_some(&mut m, "ActualFinishDate", r.actual_finish.map(|d| Value::String(day_text(d))));
        schedule.push(m);

        let mut o = Rec::new();
        put(&mut o, "Level", 1);
        put(&mut o, "TaskID", id.as_str());
        outline.push(o);

        // The standard behaviour writes a constraint row for every task; a task with no constraint has the TaskID alone.
        if a.constraints.is_empty() {
            let mut m = Rec::new();
            put(&mut m, "TaskID", id.as_str());
            constraints.push(m);
        }
        for c in &a.constraints {
            let kind = c.get("kind").and_then(Value::as_str).unwrap_or_default();
            let ty = constraint_type(kind).ok_or_else(|| format!("Activity {}: an opaque constraint is retained; IPMDAR export is blocked", a.id))?;
            let mut m = Rec::new();
            put(&mut m, "TaskID", id.as_str());
            put(&mut m, "ConstraintTypeID", ty);
            if ty != "AS_LATE_AS_POSSIBLE" {
                let date = c.get("date").and_then(Value::as_str).ok_or_else(|| format!("Activity {}: a constraint has no date", a.id))?;
                put(&mut m, "ConstraintDate", day_text(dt(date)?));
            }
            constraints.push(m);
        }
    }

    // Relationships, by successor then predecessor; the lag and its calendar are always written (the standard behaviour).
    let by_id: HashMap<&str, &Activity> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut rel_rows: Vec<(String, String, Rec)> = Vec::new();
    for rel in &doc.input.relationships {
        let (Some(p), Some(s)) = (by_id.get(rel.predecessor.as_str()), by_id.get(rel.successor.as_str())) else {
            return Err(format!("Relationship {} to {} names an activity the project does not hold", rel.predecessor, rel.successor));
        };
        let ty = relationship_type(&rel.relationship_type).ok_or_else(|| format!("Relationship type {:?} has no IPMDAR type", rel.relationship_type))?;
        let lag = i64::from(rel.lag_hours.minutes());
        let lag_cal = match lag_mode {
            "predecessor" => &p.calendar,
            "project_default" => &doc.input.calendar.id,
            _ => &s.calendar,
        };
        let mut m = Rec::new();
        put(&mut m, "LagDuration", num(cals[lag_cal].units(lag as f64, units)));
        put(&mut m, "LagCalendarID", cal_no[lag_cal].as_str());
        put(&mut m, "PredecessorTaskID", sid(&p.id)?);
        put(&mut m, "SuccessorTaskID", sid(&s.id)?);
        put(&mut m, "RelationshipTypeID", ty);
        rel_rows.push((s.id.clone(), p.id.clone(), m));
    }
    rel_rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    relationships.extend(rel_rows.into_iter().map(|r| r.2));
    if !doc.interproject_relationships.is_empty() {
        notices.push(format!("{} relationships to other projects are not part of this single-project dataset.", doc.interproject_relationships.len()));
    }

    // Calendars: the ones the project, its activities and its resources use (the standard behaviour does not list the rest).
    let mut used: BTreeSet<String> = BTreeSet::new();
    used.insert(doc.input.calendar.id.clone());
    for a in &doc.input.activities {
        used.insert(a.calendar.clone());
    }
    for r in &doc.resource_directory {
        if let Some(c) = r.calendar_id.as_ref().filter(|c| cals.contains_key(*c)) {
            used.insert(c.clone());
        }
    }
    let (mut calendars, mut shifts, mut exceptions) = (Vec::new(), Vec::new(), Vec::new());
    for c in doc.input.calendars().filter(|c| used.contains(&c.id)) {
        let cal = &cals[&c.id];
        sid(&c.id)?;
        let id = cal_no[&c.id].clone();
        let mut m = Rec::new();
        put(&mut m, "ID", id.as_str());
        put(&mut m, "Name", name_or(None, &c.id));
        put_some(&mut m, "Comments", c.calendar_type.map(|t| Value::from(t.label())));
        calendars.push(m);
        let mut w = Rec::new();
        put(&mut w, "CalendarID", id.as_str());
        put(&mut w, "Ordinal", 0);
        for (weekday, field) in [(6, "SundayWorkHours"), (0, "MondayWorkHours"), (1, "TuesdayWorkHours"), (2, "WednesdayWorkHours"), (3, "ThursdayWorkHours"), (4, "FridayWorkHours"), (5, "SaturdayWorkHours")] {
            let minutes: i64 = cal.week[weekday].iter().map(|(a, b)| (b - a).max(0)).sum();
            put(&mut w, field, dec(minutes as f64 / 60.0));
        }
        shifts.push(w);
        for day in cal.exceptions.keys() {
            let mut e = Rec::new();
            put(&mut e, "CalendarID", id.as_str());
            put(&mut e, "ExceptionDate", day.format("%Y-%m-%d").to_string());
            put(&mut e, "WorkHours", dec(cal.day_minutes(*day) as f64 / 60.0));
            exceptions.push(e);
        }
    }
    // Calendars sorted by ID, as lists them (the shifts and exceptions follow the same order).
    let number = |v: Option<&Value>| key_text(v).parse::<u64>().unwrap_or(0);
    calendars.sort_by_key(|a| number(a.get("ID")));
    shifts.sort_by_key(|a: &Rec| number(a.get("CalendarID")));
    exceptions.sort_by(|a: &Rec, b: &Rec| (number(a.get("CalendarID")), key_text(a.get("ExceptionDate"))).cmp(&(number(b.get("CalendarID")), key_text(b.get("ExceptionDate")))));

    // Resources and assignments, hours and dollars. names the element of cost Labor, Material or Nonlabor.
    let mut resources: Vec<Rec> = Vec::new();
    let mut known: HashSet<String> = HashSet::new();
    for r in &doc.resource_directory {
        let mut m = Rec::new();
        put(&mut m, "ID", sid(&r.id)?);
        put(&mut m, "Name", name_or(Some(&r.name), &r.id));
        put(
            &mut m,
            "ElementOfCostID",
            match r.resource_type {
                ResourceType::Labor => "Labor",
                ResourceType::Material => "Material",
                ResourceType::Nonlabor => "Nonlabor",
            },
);
        known.insert(r.id.to_lowercase());
        resources.push(m);
    }
    let amount = |m: &sam_domain::costs::Money| m.amount.trim().parse::<f64>().unwrap_or(0.0);
    let price = |resource: &str, v: &ResourceAssignment| -> f64 {
        if let Some(p) = v.pricing.as_ref().and_then(|p| p.override_price_per_hour.as_ref()) {
            return amount(p);
        }
        doc.resource_directory.iter().find(|r| r.id == resource).and_then(|r| r.flat_price_per_hour.as_ref()).map_or(0.0, amount)
    };
    // (resource, task, [budget hours, budget dollars, estimate hours, estimate dollars, actual hours, actual dollars])
    let mut assignments: Vec<(String, String, [f64; 6])> = Vec::new();
    let mut unread = 0usize;
    for a in &ordered {
        for v in &a.resources {
            if !ResourceAssignment::recognized(v) {
                unread += 1;
                continue;
            }
            let row = ResourceAssignment::read(v)?;
            let hours = |t: &str| Hours::parse(t).map(|h| f64::from(h.minutes()) / 60.0);
            let unit_price = price(&row.resource_id, &row);
            let (planned, remaining) = (hours(&row.planned_units_hours)?, hours(&row.remaining_units_hours)?);
            let actual = row.actual_units_hours.as_deref().map(hours).transpose()?.unwrap_or(0.0);
            let budget_cost = row.planned_cost.as_ref().map_or(unit_price * planned, amount);
            let slot = match assignments.iter().position(|s| s.0 == row.resource_id && s.1 == a.id) {
                Some(i) => i,
                None => {
                    assignments.push((row.resource_id.clone(), a.id.clone(), [0.0; 6]));
                    assignments.len() - 1
                }
            };
            let sums = &mut assignments[slot].2;
            sums[0] += planned;
            sums[1] += budget_cost;
            sums[2] += remaining;
            sums[3] += unit_price * remaining;
            sums[4] += actual;
            sums[5] += row.actual_cost.as_ref().map_or(0.0, amount);
            if known.insert(row.resource_id.to_lowercase()) {
                let mut m = Rec::new();
                put(&mut m, "ID", sid(&row.resource_id)?);
                put(&mut m, "Name", name_or(None, &row.resource_id));
                resources.push(m);
                notices.push(format!("Resource {} is assigned but not in the resource directory; it is listed with its ID as the name.", row.resource_id));
            }
        }
    }
    if unread > 0 {
        notices.push(format!("{unread} retained assignments SAM does not read are not exported."));
    }
    let assignment_rows: Vec<Rec> = assignments
.into_iter()
.map(|(resource, task, s)| {
            let mut m = Rec::new();
            m.insert("ResourceID".into(), Value::String(resource));
            m.insert("TaskID".into(), Value::String(task.clone()));
            m.insert("Budget_AtCompletion_Dollars".into(), dec(s[1]));
            m.insert("Budget_AtCompletion_Hours".into(), dec(s[0]));
            m.insert("Estimate_ToComplete_Dollars".into(), dec(s[3]));
            m.insert("Estimate_ToComplete_Hours".into(), dec(s[2]));
            m.insert("Actual_ToDate_Dollars".into(), dec(s[5]));
            m.insert("Actual_ToDate_Hours".into(), dec(s[4]));
            // The assignment reports its activity's percent complete.
            m.insert("PhysicalPercentComplete".into(), crate::ipmdar_compat::raw(&rows[task.as_str()].pct));
            m
        })
.collect();
    for m in &assignment_rows {
        for key in ["ResourceID", "TaskID"] {
            sid(m[key].as_str().unwrap_or_default())?;
        }
    }

    // Project-level schedule data. The standard behaviour leaves the project's actual start and finish empty.
    let all: Vec<&Row> = doc.input.activities.iter().map(|a| &rows[a.id.as_str()]).collect();
    let start = all.iter().map(|r| r.start).min().ok_or("The project has no activities to report")?;
    let finish = all.iter().map(|r| r.finish).max().ok_or("The project has no activities to report")?;
    let mut project_row = Rec::new();
    put(&mut project_row, "StatusDate", day_text(data_date));
    put(&mut project_row, "DurationUnitsID", units.id());
    put(&mut project_row, "CurrentStartDate", day_text(start));
    put(&mut project_row, "CurrentFinishDate", day_text(finish));
    let baselines: Vec<_> = all.iter().filter_map(|r| r.baseline).collect();
    if let (Some(s), Some(f)) = (baselines.iter().map(|b| b.0).min(), baselines.iter().map(|b| b.1).max()) {
        put(&mut project_row, "BaselineStartDate", day_text(s));
        put(&mut project_row, "BaselineFinishDate", day_text(f));
    }

    // Dataset and software identification as expected: the security marking and the contractor ID type
    // default to UNCLASSIFIED and DUNS, EVMS accepted to false, the reporting period end to the day of the export,
    // and the distribution statement stays empty (null) unless supplied.
    let mut meta = metadata_record(req.metadata, &mut notices);
    if req.metadata.distribution_statement.as_deref().map_or(true, |s| s.trim().is_empty()) {
        meta.remove("DistributionStatement");
        notices.retain(|n| !n.starts_with("No distribution statement was supplied"));
        notices.push("No distribution statement was supplied; the field is left empty. Set one in the metadata file before delivery.".into());
    }
    if !meta.contains_key("SecurityMarking") {
        put(&mut meta, "SecurityMarking", "UNCLASSIFIED");
    }
    if meta.contains_key("ContractorIDCode") && !meta.contains_key("ContractorIDCodeTypeID") {
        put(&mut meta, "ContractorIDCodeTypeID", "DUNS");
    }
    if !meta.contains_key("EVMSAccepted") {
        put(&mut meta, "EVMSAccepted", false);
    }
    let reporting_end = match req.metadata.reporting_period_end_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => day_text(dt(d)?),
        None => chrono::Local::now().format("%Y-%m-%d").to_string(),
    };
    put(&mut meta, "ReportingPeriodEndDate", reporting_end);
    let mut software = software_record();
    put(&mut software, "Data_SoftwareComments", "");
    put(&mut software, "Export_SoftwareComments", "");

    let resource_ids: BTreeSet<String> = resources.iter().filter_map(|r| r.get("ID").and_then(Value::as_str).map(str::to_owned)).collect();
    let custom = crate::ipmdar_fields::custom_fields(doc, &resource_ids, &mut notices)?;
    notices.push("Not reported (SAM holds no such data): control accounts, work packages, subcontractor, SOW and IMP references, driving-path flag. Calendar names are SAM's calendar names; calendar IDs are SAM's own ordinals (1, 2, 3), not database numbers.".into());
    notices.push("Critical path: with the Total Float method an activity is critical at or below the project's critical-float threshold; with Longest Path, when it is on the longest path.".into());

    let mut files: Vec<(String, Value)> = vec![
        ("DatasetMetadata".into(), Value::Object(meta)),
        ("SourceSoftwareMetadata".into(), Value::Object(software)),
        ("ProjectScheduleData".into(), Value::Object(project_row)),
    ];
    for (name, list) in [
        ("Calendars", calendars),
        ("CalendarWorkshifts", shifts),
        ("CalendarExceptions", exceptions),
        ("Tasks", tasks),
        ("TaskScheduleData", schedule),
        ("TaskConstraints", constraints),
        ("TaskRelationships", relationships),
        ("TaskOutlineStructure", outline),
        ("Resources", resources),
        ("ResourceAssignments", assignment_rows),
    ] {
        if !list.is_empty() {
            files.push((name.into(), Value::Array(list.into_iter().map(Value::Object).collect())));
        }
    }
    for (name, list) in custom {
        files.push((name.into(), Value::Array(list.into_iter().map(Value::Object).collect())));
    }
    let bytes = write_zip_compat(&files)?;
    let summary = validate(&bytes).map_err(|e| format!("SAM built a dataset that does not meet the specification, so nothing was written: {e}"))?;
    let report = Report { file_type: FILE_TYPE, duration_units: units.id(), rows: summary.rows, notices, bytes: bytes.len(), sha256: sam_domain::sha256(&bytes) };
    Ok(Export { bytes, report })
}

#[cfg(test)]
fn write_zip(files: &[(String, Value)]) -> Result<Vec<u8>> {
    write_zip_as(files, FILE_TYPE)
}
/// The dataset as expected: indented JSON, CRLF, the standard key order (ipmdar_compat.rs). The entries are stored in the
/// same order as the list (lists them alphabetically).
fn write_zip_compat(files: &[(String, Value)]) -> Result<Vec<u8>> {
    let mut sorted: Vec<&(String, Value)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default());
    let mut add = |name: &str, body: &[u8]| -> Result<()> {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(body).map_err(|e| e.to_string())
    };
    // The standard behaviour writes FileType.txt among the entries in name order:...DatasetMetadata, FileType, ProjectCustom...
    let mut file_type_done = false;
    for (name, value) in sorted {
        if !file_type_done && name.as_str() > "FileType" {
            add("FileType.txt", FILE_TYPE.as_bytes())?;
            file_type_done = true;
        }
        add(&format!("{name}.json"), crate::ipmdar_compat::table_text(name, value)?.as_bytes())?;
    }
    if !file_type_done {
        add("FileType.txt", FILE_TYPE.as_bytes())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}
pub(crate) fn write_zip_as(files: &[(String, Value)], file_type: &str) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default());
    let mut add = |name: &str, body: &[u8]| -> Result<()> {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(body).map_err(|e| e.to_string())
    };
    add("FileType.txt", file_type.as_bytes())?;
    for (name, value) in files {
        add(&format!("{name}.json"), &serde_json::to_vec(value).map_err(|e| e.to_string())?)?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

// ---------------------------------------------------------------------------------------------
// The specification's tables, for the checker
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum T {
    Bool,
    Date,
    Dec,
    Int,
    Str,
    Id,
    Text,
}
#[derive(Clone, Copy)]
pub(crate) struct F {
    pub(crate) n: &'static str,
    pub(crate) t: T,
    pub(crate) req: bool,
    pub(crate) e: &'static [&'static str],
}
pub(crate) const fn f(n: &'static str, t: T, req: bool) -> F {
    F { n, t, req, e: &[] }
}
pub(crate) const fn fe(n: &'static str, t: T, req: bool, e: &'static [&'static str]) -> F {
    F { n, t, req, e }
}
pub(crate) struct Tab {
    pub(crate) name: &'static str,
    pub(crate) single: bool,
    pub(crate) fields: &'static [F],
    pub(crate) pk: &'static [&'static str],
}
pub(crate) const CONTRACTOR_ID: &[&str] = &["DUNS", "DUNS_PLUS_4", "CAGE"];
const UNITS: &[&str] = &["DAYS", "HOURS"];
const TASK_TYPE: &[&str] = &["ACTIVITY", "MILESTONE", "SUMMARY", "HAMMOCK"];
const SUBTYPE: &[&str] = &["RISK_MITIGATION_TASK", "SCHEDULE_VISIBILITY_TASK", "SCHEDULE_MARGIN", "CONTRACTUAL_MILESTONE"];
const PLANNING: &[&str] = &["SUMMARY_LEVEL_PLANNING_PACKAGE", "CONTROL_ACCOUNT", "PLANNING_PACKAGE", "WORK_PACKAGE", "ACTIVITY"];
pub(crate) const EVT: &[&str] = &["APPORTIONED_EFFORT", "LEVEL_OF_EFFORT", "MILESTONE", "FIXED_0_100", "FIXED_100_0", "FIXED_X_Y", "PERCENT_COMPLETE", "STANDARDS", "UNITS", "OTHER_DISCRETE"];
const CONSTRAINT: &[&str] = &[
    "START_NO_EARLIER_THAN",
    "FINISH_NO_EARLIER_THAN",
    "START_NO_LATER_THAN",
    "FINISH_NO_LATER_THAN",
    "MUST_START_ON",
    "MUST_FINISH_ON",
    "AS_LATE_AS_POSSIBLE",
    "SHOULD_START_NO_LATER_THAN",
    "SHOULD_FINISH_NO_LATER_THAN",
    "SHOULD_START_ON",
    "SHOULD_FINISH_ON",
    "RESOURCE_LEVELING_START_DELAY",
    "RESOURCE_LEVELING_FINISH_DELAY",
    "DEADLINE",
    "OTHER",
];
const REL: &[&str] = &["FINISH_TO_START", "START_TO_START", "FINISH_TO_FINISH", "START_TO_FINISH"];
const COST: &[&str] = &["LABOR", "MATERIAL", "OTHER_DIRECT_COSTS", "SUBCONTRACT", "Labor", "Material", "Nonlabor"];
pub(crate) const CUSTOM: &[&str] = &["FIELD_01", "FIELD_02", "FIELD_03", "FIELD_04", "FIELD_05", "FIELD_06", "FIELD_07", "FIELD_08", "FIELD_09", "FIELD_10"];

const TABLES: &[Tab] = &[
    Tab {
        name: "DatasetMetadata",
        single: true,
        pk: &[],
        fields: &[
            f("SecurityMarking", T::Str, false),
            f("DistributionStatement", T::Text, false),
            f("ReportingPeriodEndDate", T::Date, false),
            f("ContractorName", T::Str, false),
            fe("ContractorIDCodeTypeID", T::Id, false, CONTRACTOR_ID),
            f("ContractorIDCode", T::Str, false),
            f("ContractorAddress_Street", T::Text, false),
            f("ContractorAddress_City", T::Str, false),
            f("ContractorAddress_State", T::Str, false),
            f("ContractorAddress_Country", T::Str, false),
            f("ContractorAddress_ZipCode", T::Str, false),
            f("PointOfContactName", T::Str, false),
            f("PointOfContactTitle", T::Str, false),
            f("PointOfContactTelephone", T::Str, false),
            f("PointOfContactEmail", T::Str, false),
            f("ContractName", T::Str, false),
            f("ContractNumber", T::Str, false),
            f("ContractType", T::Str, false),
            f("ContractTaskOrEffortName", T::Str, false),
            f("ProgramName", T::Str, false),
            f("ProgramPhase", T::Str, false),
            f("EVMSAccepted", T::Bool, false),
            f("EVMSAcceptanceDate", T::Date, false),
        ],
    },
    Tab {
        name: "SourceSoftwareMetadata",
        single: true,
        pk: &[],
        fields: &[
            f("Data_SoftwareName", T::Str, false),
            f("Data_SoftwareVersion", T::Str, false),
            f("Data_SoftwareCompanyName", T::Str, false),
            f("Data_SoftwareComments", T::Text, false),
            f("Export_SoftwareName", T::Str, false),
            f("Export_SoftwareVersion", T::Str, false),
            f("Export_SoftwareCompanyName", T::Str, false),
            f("Export_SoftwareComments", T::Text, false),
        ],
    },
    Tab {
        name: "ProjectScheduleData",
        single: true,
        pk: &[],
        fields: &[
            f("StatusDate", T::Date, true),
            f("CurrentStartDate", T::Date, true),
            f("CurrentFinishDate", T::Date, true),
            f("BaselineStartDate", T::Date, false),
            f("BaselineFinishDate", T::Date, false),
            f("ActualStartDate", T::Date, false),
            f("ActualFinishDate", T::Date, false),
            fe("DurationUnitsID", T::Id, true, UNITS),
        ],
    },
    Tab {
        name: "ProjectCustomFieldDefinitions",
        single: false,
        pk: &["CustomFieldID"],
        fields: &[fe("CustomFieldID", T::Id, true, CUSTOM), f("Name", T::Str, true), f("Comments", T::Text, false)],
    },
    Tab { name: "ProjectCustomFieldValues", single: false, pk: &["CustomFieldID"], fields: &[fe("CustomFieldID", T::Id, true, CUSTOM), f("Value", T::Str, true)] },
    Tab { name: "Calendars", single: false, pk: &["ID"], fields: &[f("ID", T::Id, true), f("Name", T::Str, true), f("Comments", T::Text, false)] },
    Tab {
        name: "CalendarWorkshifts",
        single: false,
        pk: &["CalendarID", "Ordinal"],
        fields: &[
            f("CalendarID", T::Id, true),
            f("Ordinal", T::Int, false),
            f("SundayWorkHours", T::Dec, false),
            f("MondayWorkHours", T::Dec, false),
            f("TuesdayWorkHours", T::Dec, false),
            f("WednesdayWorkHours", T::Dec, false),
            f("ThursdayWorkHours", T::Dec, false),
            f("FridayWorkHours", T::Dec, false),
            f("SaturdayWorkHours", T::Dec, false),
        ],
    },
    Tab {
        name: "CalendarExceptions",
        single: false,
        pk: &["CalendarID", "ExceptionDate"],
        fields: &[f("CalendarID", T::Id, true), f("ExceptionDate", T::Date, true), f("WorkHours", T::Dec, false)],
    },
    Tab {
        name: "Tasks",
        single: false,
        pk: &["ID"],
        fields: &[
            f("ID", T::Id, true),
            f("Name", T::Str, true),
            fe("TaskTypeID", T::Id, true, TASK_TYPE),
            fe("TaskSubtypeID", T::Id, false, SUBTYPE),
            fe("TaskPlanningLevelID", T::Id, false, PLANNING),
            f("WBSElementID", T::Id, false),
            f("OBSElementID", T::Id, false),
            f("ControlAccountID", T::Id, false),
            f("WorkPackageID", T::Id, false),
            f("IMPElementID", T::Id, false),
            f("SOWReference", T::Str, false),
            f("SubcontractorReference", T::Str, false),
            fe("EarnedValueTechniqueID", T::Id, false, EVT),
            f("OtherEarnedValueTechnique", T::Str, false),
            f("SourceSubprojectReference", T::Str, false),
            f("SourceTaskReference", T::Str, false),
            f("Comments", T::Text, false),
        ],
    },
    Tab {
        name: "TaskScheduleData",
        single: false,
        pk: &["TaskID"],
        fields: &[
            f("TaskID", T::Id, true),
            f("CalendarID", T::Id, true),
            f("CurrentDuration", T::Dec, true),
            f("CurrentStartDate", T::Date, true),
            f("CurrentFinishDate", T::Date, true),
            f("EarlyStartDate", T::Date, true),
            f("EarlyFinishDate", T::Date, true),
            f("LateStartDate", T::Date, true),
            f("LateFinishDate", T::Date, true),
            f("FreeFloatDuration", T::Dec, true),
            f("TotalFloatDuration", T::Dec, true),
            f("OnCriticalPath", T::Bool, true),
            f("OnDrivingPath", T::Bool, false),
            f("BaselineDuration", T::Dec, false),
            f("BaselineStartDate", T::Date, false),
            f("BaselineFinishDate", T::Date, false),
            f("StartVarianceDuration", T::Dec, false),
            f("FinishVarianceDuration", T::Dec, false),
            f("CalculatedPercentComplete", T::Dec, true),
            f("PhysicalPercentComplete", T::Dec, false),
            f("RemainingDuration", T::Dec, true),
            f("ActualStartDate", T::Date, false),
            f("ActualFinishDate", T::Date, false),
        ],
    },
    Tab {
        name: "TaskCustomFieldDefinitions",
        single: false,
        pk: &["CustomFieldID"],
        fields: &[fe("CustomFieldID", T::Id, true, CUSTOM), f("Name", T::Str, true), f("Comments", T::Text, false)],
    },
    Tab {
        name: "TaskCustomFieldValues",
        single: false,
        pk: &["TaskID", "CustomFieldID"],
        fields: &[f("TaskID", T::Id, true), fe("CustomFieldID", T::Id, true, CUSTOM), f("Value", T::Str, true)],
    },
    Tab {
        name: "TaskConstraints",
        single: false,
        pk: &["TaskID", "ConstraintTypeID"],
        fields: &[f("TaskID", T::Id, true), fe("ConstraintTypeID", T::Id, false, CONSTRAINT), f("OtherConstraintType", T::Str, false), f("ConstraintDate", T::Date, false)],
    },
    Tab {
        name: "TaskRelationships",
        single: false,
        pk: &["PredecessorTaskID", "SuccessorTaskID", "RelationshipTypeID"],
        fields: &[
            f("PredecessorTaskID", T::Id, true),
            f("SuccessorTaskID", T::Id, true),
            fe("RelationshipTypeID", T::Id, true, REL),
            f("LagDuration", T::Dec, false),
            f("LagCalendarID", T::Id, false),
        ],
    },
    Tab { name: "TaskOutlineStructure", single: false, pk: &["TaskID"], fields: &[f("Level", T::Int, true), f("TaskID", T::Id, true), f("ParentTaskID", T::Id, false)] },
    Tab {
        name: "Resources",
        single: false,
        pk: &["ID"],
        fields: &[f("ID", T::Id, true), f("Name", T::Str, true), fe("ElementOfCostID", T::Id, false, COST), f("Comments", T::Text, false)],
    },
    Tab {
        name: "ResourceCustomFieldDefinitions",
        single: false,
        pk: &["CustomFieldID"],
        fields: &[fe("CustomFieldID", T::Id, true, CUSTOM), f("Name", T::Str, true), f("Comments", T::Text, false)],
    },
    Tab {
        name: "ResourceCustomFieldValues",
        single: false,
        pk: &["ResourceID", "CustomFieldID"],
        fields: &[f("ResourceID", T::Id, true), fe("CustomFieldID", T::Id, true, CUSTOM), f("Value", T::Str, true)],
    },
    Tab {
        name: "ResourceAssignments",
        single: false,
        pk: &["ResourceID", "TaskID"],
        fields: &[
            f("ResourceID", T::Id, true),
            f("TaskID", T::Id, true),
            f("Budget_AtCompletion_Dollars", T::Dec, false),
            f("Budget_AtCompletion_Hours", T::Dec, false),
            f("Estimate_ToComplete_Dollars", T::Dec, false),
            f("Estimate_ToComplete_Hours", T::Dec, false),
            f("Actual_ToDate_Dollars", T::Dec, false),
            f("Actual_ToDate_Hours", T::Dec, false),
            f("PhysicalPercentComplete", T::Dec, false),
        ],
    },
];
/// Child table, child field, parent table, parent field.
const FKS: &[(&str, &str, &str, &str)] = &[
    ("ProjectCustomFieldValues", "CustomFieldID", "ProjectCustomFieldDefinitions", "CustomFieldID"),
    ("CalendarWorkshifts", "CalendarID", "Calendars", "ID"),
    ("CalendarExceptions", "CalendarID", "Calendars", "ID"),
    ("TaskScheduleData", "TaskID", "Tasks", "ID"),
    ("TaskScheduleData", "CalendarID", "Calendars", "ID"),
    ("TaskCustomFieldValues", "TaskID", "Tasks", "ID"),
    ("TaskCustomFieldValues", "CustomFieldID", "TaskCustomFieldDefinitions", "CustomFieldID"),
    ("TaskConstraints", "TaskID", "Tasks", "ID"),
    ("TaskRelationships", "PredecessorTaskID", "Tasks", "ID"),
    ("TaskRelationships", "SuccessorTaskID", "Tasks", "ID"),
    ("TaskRelationships", "LagCalendarID", "Calendars", "ID"),
    ("TaskOutlineStructure", "TaskID", "Tasks", "ID"),
    ("TaskOutlineStructure", "ParentTaskID", "Tasks", "ID"),
    ("ResourceCustomFieldValues", "ResourceID", "Resources", "ID"),
    ("ResourceCustomFieldValues", "CustomFieldID", "ResourceCustomFieldDefinitions", "CustomFieldID"),
    ("ResourceAssignments", "ResourceID", "Resources", "ID"),
    ("ResourceAssignments", "TaskID", "Tasks", "ID"),
];

fn normalized(text: &str) -> bool {
    text.trim() == text && !text.contains("  ") && !text.chars().any(|c| c.is_whitespace() && c != ' ')
}
pub(crate) fn check_value(field: &F, v: &Value) -> Result<()> {
    let empty = matches!(v, Value::Null) || v.as_str() == Some("");
    if empty {
        if field.req {
            return Err("a value is required".into());
        }
        if matches!(v, Value::Null) || matches!(field.t, T::Str | T::Id | T::Text) {
            return Ok(());
        }
        return Err("an empty string is allowed only for text fields".into());
    }
    match field.t {
        T::Bool => {
            if !v.is_boolean() {
                return Err("must be true or false".into());
            }
        }
        T::Dec => {
            if !v.is_number() {
                return Err("must be a JSON number".into());
            }
        }
        T::Int => {
            let ok = v.as_i64().is_some() || v.as_f64().is_some_and(|x| x.fract() == 0.0);
            if !ok {
                return Err("must be a whole number".into());
            }
        }
        T::Date => {
            let s = v.as_str().ok_or("must be a yyyy-mm-dd string")?;
            if NaiveDate::parse_from_str(s, "%Y-%m-%d").map(|d| d.format("%Y-%m-%d").to_string()) != Ok(s.to_owned()) {
                return Err(format!("{s:?} is not a valid yyyy-mm-dd date"));
            }
        }
        T::Str | T::Id | T::Text => {
            let s = v.as_str().ok_or("must be a string")?;
            if s.chars().any(prohibited) {
                return Err("contains a prohibited control character".into());
            }
            if field.t != T::Text && !normalized(s) {
                return Err("must have normalized whitespace".into());
            }
            if field.t == T::Id && !s.chars().all(|c| (' '..='~').contains(&c)) {
                return Err("an ID is limited to printable ASCII characters".into());
            }
            if !field.e.is_empty() && !field.e.contains(&s) {
                return Err(format!("{s:?} is not one of {}", field.e.join(", ")));
            }
        }
    }
    Ok(())
}
pub(crate) fn key_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.to_lowercase(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}
pub(crate) fn field_str<'a>(rec: &'a Rec, k: &str) -> Option<&'a str> {
    rec.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The archive's entries by name, within the size limits.
pub(crate) fn read_archive(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>> {
    if bytes.len() > MAX_BYTES {
        return Err("The dataset is larger than 256 MiB".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Not an IPMDAR dataset (a ZIP file): {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("The dataset has more than {MAX_ENTRIES} entries"));
    }
    let (mut texts, mut total): (BTreeMap<String, Vec<u8>>, u64) = (BTreeMap::new(), 0);
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("Unreadable dataset entry: {e}"))?;
        let name = entry.name().map_err(|e| format!("Unreadable entry name: {e}"))?.into_owned();
        if entry.is_dir() {
            return Err(format!("Entry {name} is a folder; the dataset holds files only"));
        }
        if !matches!(entry.compression(), zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated) {
            return Err(format!("Entry {name} is not DEFLATE compressed"));
        }
        total = total.saturating_add(entry.size());
        if total > MAX_UNPACKED {
            return Err("The dataset unpacks to more than 1 GiB".into());
        }
        let mut body = Vec::new();
        (&mut entry).take(MAX_ENTRY + 1).read_to_end(&mut body).map_err(|e| format!("Unreadable entry {name}: {e}"))?;
        if body.len() as u64 > MAX_ENTRY {
            return Err(format!("Entry {name} is larger than 256 MiB"));
        }
        if texts.insert(name.clone(), body).is_some() {
            return Err(format!("Entry {name} appears twice"));
        }
    }
    Ok(texts)
}

/// Loads every table of a dataset and checks its records, primary keys and foreign keys.
pub(crate) fn load_tables(texts: &BTreeMap<String, Vec<u8>>, tables: &'static [Tab], fks: &[(&str, &str, &str, &str)]) -> Result<HashMap<&'static str, Vec<Rec>>> {
    let names: BTreeSet<String> = tables.iter().map(|t| format!("{}.json", t.name)).collect();
    for name in texts.keys() {
        if name != "FileType.txt" && !names.contains(name) {
            return Err(format!("Entry {name} is not part of the specification"));
        }
    }
    let mut data: HashMap<&'static str, Vec<Rec>> = HashMap::new();
    for table in tables {
        let Some(body) = texts.get(&format!("{}.json", table.name)) else {
            if table.single && table.fields.iter().any(|f| f.req) {
                return Err(format!("{} is required but missing", table.name));
            }
            continue;
        };
        let text = std::str::from_utf8(body).map_err(|_| format!("{}.json is not UTF-8", table.name))?;
        let value: Value = serde_json::from_str(text).map_err(|e| format!("{}.json: {e}", table.name))?;
        let records: Vec<Rec> = match (table.single, value) {
            (true, Value::Object(o)) => vec![o],
            (false, Value::Array(items)) => items
.into_iter()
.map(|v| if let Value::Object(o) = v { Ok(o) } else { Err(format!("{}.json: every record must be a JSON object", table.name)) })
.collect::<Result<_>>()?,
            (true, _) => return Err(format!("{}.json must be a single JSON object", table.name)),
            (false, _) => return Err(format!("{}.json must be a JSON array", table.name)),
        };
        for (n, rec) in records.iter().enumerate() {
            let at = |m: &str| format!("{} record {}: {m}", table.name, n + 1);
            if let Some(unknown) = rec.keys().find(|k| !table.fields.iter().any(|f| f.n == k.as_str())) {
                return Err(at(&format!("{unknown} is not a field of this table")));
            }
            for field in table.fields {
                check_value(field, rec.get(field.n).unwrap_or(&Value::Null)).map_err(|e| at(&format!("{}: {e}", field.n)))?;
            }
        }
        data.insert(table.name, records);
    }
    let rows = |t: &str| data.get(t).map_or(&[][..], Vec::as_slice);
    // Primary keys (not case sensitive).
    for table in tables.iter().filter(|t| !t.pk.is_empty()) {
        let mut seen = HashSet::new();
        for rec in rows(table.name) {
            let key: Vec<String> = table.pk.iter().map(|k| if *k == "Ordinal" && rec.get(*k).map_or(true, Value::is_null) { "0".into() } else { key_text(rec.get(*k)) }).collect();
            if !seen.insert(key.join("\u{1}")) {
                return Err(format!("{}: two records have the key {}", table.name, key.join(", ")));
            }
        }
    }
    // Foreign keys.
    for (child, field, parent, pfield) in fks {
        let keys: HashSet<String> = rows(parent).iter().map(|r| key_text(r.get(*pfield))).collect();
        for rec in rows(child) {
            let k = key_text(rec.get(*field));
            if !k.is_empty() && !keys.contains(&k) {
                return Err(format!("{child}: {field} {k:?} has no matching record in {parent}"));
            }
        }
    }
    Ok(data)
}

/// Check a dataset against the File Format Specification: the archive, every table, key and
/// enumeration constraint and the conditional rules. Reads nothing outside `bytes`.
pub fn validate(bytes: &[u8]) -> Result<Summary> {
    let texts = read_archive(bytes)?;
    match texts.get("FileType.txt") {
        None => return Err("FileType.txt is missing".into()),
        Some(b) if b.as_slice() == FILE_TYPE.as_bytes() => {}
        Some(b) if b.as_slice() == crate::ipmdar_cpd::FILE_TYPE.as_bytes() => return crate::ipmdar_cpd::validate_texts(&texts),
        Some(_) => return Err(format!("FileType.txt must read exactly {FILE_TYPE} or {}", crate::ipmdar_cpd::FILE_TYPE)),
    }
    let data = load_tables(&texts, TABLES, FKS)?;
    let rows = |t: &str| data.get(t).map_or(&[][..], Vec::as_slice);
    // Conditional rules.
    for rec in rows("DatasetMetadata") {
        if field_str(rec, "ContractorIDCode").is_some() && field_str(rec, "ContractorIDCodeTypeID").is_none() {
            return Err("DatasetMetadata: ContractorIDCode needs a ContractorIDCodeTypeID".into());
        }
        if field_str(rec, "EVMSAcceptanceDate").is_some() && rec.get("EVMSAccepted").and_then(Value::as_bool) != Some(true) {
            return Err("DatasetMetadata: EVMSAcceptanceDate needs EVMSAccepted to be true".into());
        }
    }
    let schedule_ids: HashSet<String> = rows("TaskScheduleData").iter().map(|r| key_text(r.get("TaskID"))).collect();
    let outline_ids: HashSet<String> = rows("TaskOutlineStructure").iter().map(|r| key_text(r.get("TaskID"))).collect();
    let mut task_type: HashMap<String, &str> = HashMap::new();
    for rec in rows("Tasks") {
        let id = key_text(rec.get("ID"));
        let ty = field_str(rec, "TaskTypeID").unwrap_or_default();
        task_type.insert(id.clone(), ty);
        if ty == "ACTIVITY" && field_str(rec, "TaskPlanningLevelID").is_none() {
            return Err(format!("Tasks: {id} is an ACTIVITY and needs a TaskPlanningLevelID"));
        }
        let other = field_str(rec, "OtherEarnedValueTechnique").is_some();
        if other && !matches!(field_str(rec, "EarnedValueTechniqueID"), Some("OTHER_DISCRETE" | "FIXED_X_Y")) {
            return Err(format!("Tasks: {id} has OtherEarnedValueTechnique without OTHER_DISCRETE or FIXED_X_Y"));
        }
        if !schedule_ids.contains(&id) {
            return Err(format!("Tasks: {id} has no TaskScheduleData record"));
        }
        if ty == "SUMMARY" && !outline_ids.contains(&id) {
            return Err(format!("Tasks: summary task {id} has no TaskOutlineStructure record"));
        }
    }
    for rec in rows("TaskScheduleData") {
        let group = ["BaselineDuration", "BaselineStartDate", "BaselineFinishDate", "StartVarianceDuration", "FinishVarianceDuration"];
        let present = group.iter().filter(|k| !rec.get(**k).map_or(true, Value::is_null)).count();
        if present != 0 && present != group.len() {
            return Err(format!("TaskScheduleData: {} must report the five baseline fields together", key_text(rec.get("TaskID"))));
        }
    }
    for rec in rows("TaskConstraints") {
        let ty = field_str(rec, "ConstraintTypeID").unwrap_or_default();
        if field_str(rec, "OtherConstraintType").is_some() && ty != "OTHER" {
            return Err("TaskConstraints: OtherConstraintType needs the type OTHER".into());
        }
        if field_str(rec, "ConstraintDate").is_none() && !matches!(ty, "" | "AS_LATE_AS_POSSIBLE" | "OTHER") {
            return Err(format!("TaskConstraints: {ty} needs a ConstraintDate"));
        }
    }
    for rec in rows("CalendarWorkshifts") {
        let hours: Vec<f64> = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"].iter().map(|d| rec.get(&format!("{d}WorkHours")).and_then(Value::as_f64).unwrap_or(0.0)).collect();
        if hours.iter().any(|h| *h < 0.0) {
            return Err("CalendarWorkshifts: work hours cannot be negative".into());
        }
        if hours.iter().all(|h| *h == 0.0) {
            return Err("CalendarWorkshifts: at least one WorkHours field must be greater than zero".into());
        }
    }
    let with_shift: HashSet<String> = rows("CalendarWorkshifts").iter().map(|r| key_text(r.get("CalendarID"))).collect();
    for rec in rows("Calendars") {
        if !with_shift.contains(&key_text(rec.get("ID"))) {
            return Err(format!("Calendars: {} has no CalendarWorkshifts record", key_text(rec.get("ID"))));
        }
    }
    if rows("CalendarExceptions").iter().any(|r| r.get("WorkHours").and_then(Value::as_f64).is_some_and(|h| h < 0.0)) {
        return Err("CalendarExceptions: WorkHours cannot be negative".into());
    }
    // The outline: depth-first levels and parents.
    let mut stack: Vec<(i64, String)> = Vec::new();
    for (n, rec) in rows("TaskOutlineStructure").iter().enumerate() {
        let level = rec.get("Level").and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).unwrap_or(0);
        let id = key_text(rec.get("TaskID"));
        let at = |m: &str| format!("TaskOutlineStructure record {}: {m}", n + 1);
        if level < 1 {
            return Err(at("Level must be at least 1"));
        }
        match stack.last() {
            None if level != 1 => return Err(at("the first record must have Level 1")),
            Some((prev, _)) if level > prev + 1 => return Err(at("a node may be at most one level deeper than the node before it")),
            _ => {}
        }
        while stack.last().is_some_and(|(l, _)| *l >= level) {
            stack.pop();
        }
        let parent = stack.last().map(|(_, id)| id.clone());
        let declared = Some(key_text(rec.get("ParentTaskID"))).filter(|s| !s.is_empty());
        if parent != declared {
            return Err(at("ParentTaskID must be the nearest preceding task at a lower level (none at Level 1)"));
        }
        if let Some(p) = &parent {
            if task_type.get(p) != Some(&"SUMMARY") {
                return Err(at(&format!("parent {p} must be a SUMMARY task")));
            }
        }
        stack.push((level, id));
    }
    Ok(Summary { rows: data.iter().map(|(k, v)| ((*k).to_owned(), v.len())).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn document() -> ProjectDocument {
        let calendar = json!({
            "id": "5d", "working_weekdays": [1, 2, 3, 4, 5], "work_intervals": [["08:00", "12:00"], ["13:00", "17:00"]],
            "exceptions": [{"kind": "sam_dated_override_v1", "date": "2026-11-26", "work_intervals": []}],
            "hours_per_day": 8, "hours_per_week": 40, "hours_per_month": 172, "hours_per_year": 2000
        });
        let activity = |id: &str, wbs: &str, kind: &str, hours: u32, status: &str, start: Option<&str>, finish: Option<&str>, constraints: Value| {
            json!({"id": id, "wbs": wbs, "type": kind, "calendar": "5d", "duration_hours": hours, "status": status,
                "duration_type": "fixed_duration", "percent_complete_type": "duration", "actual_start": start, "actual_finish": finish,
                "constraints": constraints, "resources": [], "expected_finish": null})
        };
        let mut a2 = activity("A2", "W1", "task_dependent", 16, "in_progress", Some("2026-11-17 08:00"), None, json!([]));
        a2["remaining_duration_hours"] = json!(8);
        a2["resources"] = json!([{"kind": "sam_resource_assignment_v1", "resource_id": "ENG", "planned_units_hours": "16", "remaining_units_hours": "8"}]);
        serde_json::from_value(json!({
            "schema_version": 1, "name": "Demo",
            "input": {
                "case_id": "c", "origin": "test",
                "project": {"id": "P1", "planned_start": "2026-11-16 08:00", "data_date": "2026-11-18 08:00", "must_finish_by": null},
                "calendar": calendar,
                "wbs": [{"id": "ROOT", "parent": null}, {"id": "W1", "parent": "ROOT"}],
                "activities": [
                    activity("A1", "W1", "task_dependent", 8, "completed", Some("2026-11-16 08:00"), Some("2026-11-16 17:00"), json!([])),
                    a2,
                    activity("A3", "ROOT", "finish_milestone", 0, "not_started", None, None, json!([{"kind": "sam_start_on_or_after_v1", "date": "2026-11-30 08:00"}])),
                ],
                "relationships": [{"predecessor": "A1", "successor": "A2", "type": "FS", "lag_hours": 8}, {"predecessor": "A2", "successor": "A3", "type": "FS", "lag_hours": 0}]
            },
            "settings": {
                "origin": "test", "ignore_external_relationships": false, "make_open_ended_critical": false, "use_expected_finish": false,
                "automatic_scheduling": true, "level_during_scheduling": false, "recalculate_assignment_costs": false, "progress_mode": "retained_logic",
                "start_to_start_lag_from": "early_start", "critical_method": "total_float", "critical_threshold_hours": 0, "float_end_date": "",
                "total_float_method": "finish", "lag_calendar": "successor", "multiple_float_paths": false, "default_project": "P1",
                "admin_use_assigned_calendar_conversions": false, "forecast_start_during_scheduling": false
            },
            "activity_names": {"A1": "Design", "A2": "Build", "A3": "Handover"},
            "wbs_names": {"ROOT": "Project", "W1": "Works"},
            "resource_directory": [{"id": "ENG", "name": "Engineer", "resource_type": "labor"}]
        }))
.expect("fixture document")
    }
    fn calculation(finish: &str) -> CalculatedSchedule {
        let row = |id: &str, es: &str, ef: &str, tf: &str| {
            let values: BTreeMap<String, String> = [
                ("early_start_date", es),
                ("early_end_date", ef),
                ("late_start_date", es),
                ("late_end_date", ef),
                ("total_float_hr_cnt", tf),
                ("free_float_hr_cnt", "0"),
                ("remain_drtn_hr_cnt", if id == "A2" { "8" } else { "0" }),
            ]
.into_iter()
.map(|(k, v)| (k.to_owned(), v.to_owned()))
.collect();
            json!({"key": {"project": "P1", "activity": id}, "values": values})
        };
        serde_json::from_value(json!({
            "input_sha256": "x", "settings_sha256": "x", "engine_source_sha256": "x", "profile": "test",
            "activities": [
                row("A1", "2026-11-16 08:00", "2026-11-16 17:00", "0"),
                row("A2", "2026-11-17 08:00", "2026-11-19 17:00", "0"),
                row("A3", finish, finish, "16"),
            ]
        }))
.expect("fixture calculation")
    }
    fn export_demo(baseline: bool) -> Export {
        let doc = document();
        let calc = calculation("2026-11-30 08:00");
        let md = Metadata { contractor_id_code: Some("123456789".into()), ..Default::default() };
        let base = BaselineInput { document: &doc, calculation: Some(&calc) };
        export(&Request { document: &doc, calculation: Some(&calc), baseline: baseline.then_some(base), units: Units::Days, metadata: &md, obs: None }).expect("export")
    }
    fn read_table(bytes: &[u8], name: &str) -> Value {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
        let mut text = String::new();
        zip.by_name(&format!("{name}.json")).expect("entry").read_to_string(&mut text).expect("read");
        serde_json::from_str(&text).expect("json")
    }
    fn rebuild(bytes: &[u8], change: impl Fn(&str, Value) -> Value) -> Vec<u8> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
        let mut files = Vec::new();
        for i in 0..zip.len() {
            let mut e = zip.by_index(i).expect("entry");
            let name = e.name().expect("name").trim_end_matches(".json").to_owned();
            let mut text = String::new();
            e.read_to_string(&mut text).expect("read");
            if name != "FileType.txt" {
                files.push((name.clone(), change(&name, serde_json::from_str(&text).expect("json"))));
            }
        }
        write_zip(&files).expect("zip")
    }

    #[test]
    fn export_meets_the_specification_and_reports_the_schedule() {
        let out = export_demo(true);
        assert_eq!(out.report.rows["Tasks"], 3); // The standard behaviour writes the activities only, no row for a WBS node
        assert_eq!(out.report.rows["TaskRelationships"], 2);
        assert_eq!(out.report.rows["TaskConstraints"], 3); // one row per task; A1 and A2 have none, A3 has one
        assert_eq!(out.report.rows["ResourceAssignments"], 1);
        validate(&out.bytes).expect("valid");
        let tasks = read_table(&out.bytes, "Tasks");
        assert_eq!(tasks[0]["ID"], "A1");
        assert_eq!(tasks[0]["TaskTypeID"], "ACTIVITY");
        assert_eq!(tasks[0]["WBSElementID"], "W1");
        assert_eq!(tasks[2]["TaskTypeID"], "MILESTONE");
        assert_eq!(tasks[2]["TaskPlanningLevelID"], "ACTIVITY");
        let data = read_table(&out.bytes, "TaskScheduleData");
        let a2 = data.as_array().expect("rows").iter().find(|r| r["TaskID"] == "A2").expect("A2");
        assert_eq!(a2["CurrentDuration"].as_f64(), Some(1.0)); // The standard current duration is the remaining duration
        assert_eq!(a2["RemainingDuration"].as_f64(), Some(1.0));
        assert_eq!(a2["OnCriticalPath"], true);
        assert_eq!(a2["BaselineDuration"].as_f64(), Some(2.0));
        assert_eq!(a2["StartVarianceDuration"].as_f64(), Some(0.0));
        let a1 = data.as_array().expect("rows").iter().find(|r| r["TaskID"] == "A1").expect("A1");
        assert_eq!(a1["OnCriticalPath"], false); // a finished activity is never critical
        assert_eq!(a1["CalculatedPercentComplete"].as_f64(), Some(100.0));
    }
    #[test]
    fn lag_and_calendar_hours_use_the_conversion_units() {
        let out = export_demo(false);
        let rel = read_table(&out.bytes, "TaskRelationships");
        assert_eq!(rel[0]["LagDuration"], 1); // 8 hours on an 8-hour day
        let shifts = read_table(&out.bytes, "CalendarWorkshifts");
        assert_eq!(shifts[0]["MondayWorkHours"].as_f64(), Some(8.0));
        assert_eq!(shifts[0]["SundayWorkHours"].as_f64(), Some(0.0));
        let ex = read_table(&out.bytes, "CalendarExceptions");
        assert_eq!(ex[0]["ExceptionDate"], "2026-11-26");
        assert_eq!(ex[0]["WorkHours"].as_f64(), Some(0.0));
    }
    #[test]
    fn a_milestone_constraint_and_the_baseline_group_are_written() {
        let out = export_demo(true);
        let c = read_table(&out.bytes, "TaskConstraints");
        assert!(c[0].get("ConstraintTypeID").is_none(), "an unconstrained task has its TaskID alone");
        assert_eq!(c[2]["ConstraintTypeID"], "START_NO_EARLIER_THAN");
        assert_eq!(c[2]["ConstraintDate"], "2026-11-30");
        let no_baseline = export_demo(false);
        let data = read_table(&no_baseline.bytes, "TaskScheduleData");
        assert!(data[0].get("BaselineStartDate").map_or(true, Value::is_null));
    }
    #[test]
    fn an_unscheduled_project_and_a_stale_result_are_refused() {
        let doc = document();
        let md = Metadata { contractor_id_code: Some("123456789".into()), ..Default::default() };
        assert!(export(&Request { document: &doc, calculation: None, baseline: None, units: Units::Hours, metadata: &md, obs: None }).is_err());
        let mut calc = calculation("2026-11-30 08:00");
        calc.activities.pop();
        let err = export(&Request { document: &doc, calculation: Some(&calc), baseline: None, units: Units::Hours, metadata: &md, obs: None }).err().expect("stale");
        assert!(err.contains("A3"));
    }
    #[test]
    fn a_24_hour_lag_calendar_is_refused() {
        let mut doc = document();
        doc.settings.lag_calendar = "twenty_four_hour".into();
        let calc = calculation("2026-11-30 08:00");
        let md = Metadata { contractor_id_code: Some("123456789".into()), ..Default::default() };
        assert!(export(&Request { document: &doc, calculation: Some(&calc), baseline: None, units: Units::Hours, metadata: &md, obs: None }).is_err());
    }
    #[test]
    fn the_checker_accepts_the_specifications_own_resources_sample() {
        let sample = json!([
            {"ID": "ENG-01", "Name": "Engineering 01", "ElementOfCostID": "LABOR"},
            {"ID": "ENG-02", "Name": "Engineering 02", "ElementOfCostID": "LABOR"},
            {"ID": "MAT-01", "Name": "Material 01", "ElementOfCostID": "MATERIAL"}
        ]);
        let project = json!({"StatusDate": "2020-01-31", "CurrentStartDate": "2020-01-01", "CurrentFinishDate": "2020-12-31", "DurationUnitsID": "DAYS"});
        let meta = json!({"DistributionStatement": "Distribution A"});
        let bytes = write_zip(&[("DatasetMetadata".into(), meta), ("ProjectScheduleData".into(), project), ("Resources".into(), sample)]).expect("zip");
        assert_eq!(validate(&bytes).expect("valid").rows["Resources"], 3);
    }
    #[test]
    fn the_checker_refuses_what_the_specification_forbids() {
        let good = export_demo(true).bytes;
        let bad = |change: fn(&str, Value) -> Value| validate(&rebuild(&good, change)).is_err();
        // A key repeated in a different case.
        assert!(bad(|n, v| if n == "Calendars" { json!([{"ID": "A", "Name": "a"}, {"ID": "a", "Name": "b"}]) } else { v }));
        // An unknown enumeration value.
        assert!(bad(|n, mut v| {
            if n == "Tasks" {
                v[2]["TaskTypeID"] = json!("BOGUS");
            }
            v
        }));
        // A task without schedule data.
        assert!(bad(|n, mut v| {
            if n == "TaskScheduleData" {
                v.as_array_mut().expect("rows").pop();
            }
            v
        }));
        // An outline that skips a level.
        assert!(bad(|n, mut v| {
            if n == "TaskOutlineStructure" {
                v[1]["Level"] = json!(3);
            }
            v
        }));
        // A date that is not a calendar date.
        assert!(bad(|n, mut v| {
            if n == "ProjectScheduleData" {
                v["StatusDate"] = json!("2026-02-30");
            }
            v
        }));
        // Baseline fields reported only in part.
        assert!(bad(|n, mut v| {
            if n == "TaskScheduleData" {
                v[1].as_object_mut().expect("row").remove("StartVarianceDuration");
            }
            v
        }));
        // An unknown field and an unknown entry.
        assert!(bad(|n, mut v| {
            if n == "Resources" {
                v[0]["Extra"] = json!(1);
            }
            v
        }));
        assert!(validate(b"not a zip").is_err());
        let wrong_type = write_zip(&[]).expect("zip");
        assert!(validate(&wrong_type).is_err());
    }
    #[test]
    fn working_time_follows_shifts_exceptions_and_weekends() {
        let doc = document();
        let cal = Cal::new(&doc.input.calendar).expect("calendar");
        let at = |s: &str| dt(s).expect("date");
        assert_eq!(cal.work(at("2026-11-16 08:00"), at("2026-11-16 17:00")).expect("work"), 8 * 60);
        assert_eq!(cal.work(at("2026-11-20 08:00"), at("2026-11-23 08:00")).expect("work"), 8 * 60); // over the weekend
        assert_eq!(cal.work(at("2026-11-25 08:00"), at("2026-11-27 08:00")).expect("work"), 8 * 60); // the 26th is closed
        assert_eq!(cal.work(at("2026-11-17 08:00"), at("2026-11-16 08:00")).expect("work"), -8 * 60);
    }
}
