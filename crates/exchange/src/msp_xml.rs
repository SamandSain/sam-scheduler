//! Microsoft Project exchange (EXCHANGE-005 Microsoft Project XML, EXCHANGE-006 Microsoft Project MPX).
//!
//! Both readers fill one neutral model (`Project`); `build` turns it into the same XER-shaped
//! projection an XER or XML import uses, so identities, calendar rules and the calculation
//! check are shared with them. The writer (`write`) produces MSPDI XML from a typed project.
//! MPX is read only. The project holds a typed projection and no original XER, so the XER
//! exports refuse it (`refuse_xer_export`, called from `xml_import::refuse_xer_export`).
mod mpx;
mod read;
mod tidy;
mod write;

use crate::project_import::{self, ImportContext};
use crate::{TextEncoding, XerDocument};
use sam_domain::{sha256, work_time::format_minutes, workspace::ProjectDocument};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub use write::{MspExport, MspExportReport, MspVersion, export, export_version};
/// Assignment records shared by direct and calculated XML exports. Imported projects cannot use resource curves.
pub fn assignment_records(input: &sam_domain::schedule::ProjectSnapshot) -> std::collections::HashMap<(String, String), String> {
    let mut records = std::collections::HashMap::new();
    for activity in &input.activities {
        for assignment in &activity.resources {
            if let Some(resource) = assignment.get("resource_id").and_then(|r| r.as_str()) {
                let mut row = assignment.clone();
                if let Some(fields) = row.as_object_mut() {
                    fields.remove("distribution");
                }
                records.insert((activity.id.clone(), resource.to_owned()), row.to_string());
            }
        }
    }
    records
}

/// The MPX writer (EXCHANGE-006).
mod mpx_write;
pub use mpx_write::{PROFILE_MPX_EXPORT, export_mpx, export_mpx_with_xer};

type Result<T> = std::result::Result<T, String>;

pub const PROFILE_XML: &str = "msp-xml-single-project-v1";
pub const PROFILE_MPX: &str = "msp-mpx-single-project-v1";
pub const PROFILE_SDEF: &str = "sdef-single-project-v1";
/// The XER-shaped table that marks a project as Microsoft Project-origin (hash and size of the file, not its bytes).
pub const MSP_TABLE: &str = "SAMMSP";
/// The notebook topic that holds a Microsoft Project task's notes (one untitled notes field per task in Microsoft
/// Project; SAM's own choice of topic, X11).
pub const MSP_NOTES_TOPIC_ID: &str = "notes";
pub const MSP_NOTES_TOPIC: &str = "Notes";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Xml,
    Mpx,
    /// SDEF (EXCHANGE-009): read by `crate::sdef`, which fills the same neutral model.
    Sdef,
}
impl Format {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "xml" => Ok(Self::Xml),
            "mpx" => Ok(Self::Mpx),
            "sdef" => Ok(Self::Sdef),
            _ => Err("Format must be xml, mpx or sdef".into()),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Xml => "mspdi-xml",
            Self::Mpx => "mpx",
            Self::Sdef => "sdef",
        }
    }
    fn profile(self) -> &'static str {
        match self {
            Self::Xml => PROFILE_XML,
            Self::Mpx => PROFILE_MPX,
            Self::Sdef => PROFILE_SDEF,
        }
    }
}

/// What a link's lag counts, as the file holds it; `tidy` turns every other kind into working minutes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LagKind {
    /// Working minutes.
    #[default]
    Work,
    /// Minutes around the clock.
    Elapsed,
    /// Percent of the predecessor's duration, in working time.
    Percent,
    /// Percent of the predecessor's duration, around the clock.
    ElapsedPercent,
}
/// One link into a task. `kind` is Microsoft Project's code: 0 FF, 1 FS, 2 SF, 3 SS. Lag is whole minutes (`lag_kind`).
#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub uid: i64,
    pub kind: u32,
    pub lag: i64,
    pub lag_kind: LagKind,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Task {
    pub uid: i64,
    pub id: String,
    pub name: String,
    pub outline_level: u32,
    pub summary: bool,
    pub milestone: bool,
    pub wbs: String,
    pub duration: i64,
    pub remaining: Option<i64>,
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
    pub percent: u32,
    /// Microsoft Project constraint type 0..=7 (0 as soon as possible, 1 as late as possible, 2 must start on,
    /// 3 must finish on, 4 start no earlier, 5 start no later, 6 finish no earlier, 7 finish no later).
    pub constraint: u32,
    pub constraint_date: Option<String>,
    pub calendar: Option<i64>,
    /// Microsoft Project task type: 0 fixed units, 1 fixed duration, 2 fixed work.
    pub task_type: u32,
    pub links: Vec<Link>,
    /// The task's notes as plain text with their line breaks (MPX record 71, X11); None when it has none.
    pub notes: Option<String>,
    /// The value of SAM's own "Activity ID" text field when the file holds one (a file SAM wrote): the real Activity ID.
    pub ext_id: Option<String>,
    /// SAM's own record of the activity's types, read from a file SAM wrote (see `SamTypes`).
    pub sam: Option<SamTypes>,
    /// Microsoft Project's PhysicalPercentComplete (a whole percent).
    pub physical: u32,
    /// The task is switched off (Active 0): it takes no part in the schedule.
    pub inactive: bool,
    /// The duration is elapsed time ("1 eweek"): it runs around the clock, whatever the calendar.
    pub elapsed: bool,
    /// Where Microsoft Project takes up the remaining work of a task under way (Resume), `YYYY-MM-DD HH:MM`.
    pub resume: Option<String>,
    /// Work resources with working times of their own do the task, so their calendars place it (`tidy`).
    pub by_resource: bool,
    /// Microsoft Project's own Start and Finish, `YYYY-MM-DD HH:MM`: never imported as dates, only to read an elapsed lag and to tell
    /// which task of a summary starts first.
    pub file_start: Option<String>,
    pub file_finish: Option<String>,
}
/// What SAM keeps beside a task that Microsoft Project has no field for, written by SAM into a text field and read back
/// from a file SAM wrote: the activity type, duration type, percent complete type and the constraints, as SAM's own
/// codes (TT_Task, DT_FixedDUR2, CP_Drtn, CS_MANDSTART...). An empty value means the file said nothing, so the
/// Microsoft Project field decides.
#[derive(Clone, Debug, Default)]
pub(crate) struct SamTypes {
    pub task_type: String,
    pub duration_type: String,
    pub pct_type: String,
    pub cstr: String,
    pub cstr2: String,
    pub cstr_date2: String,
    /// The task fields of the XER that Microsoft Project has no element for: the Expected Finish, the Suspend and Resume dates, the
    /// External Early Start and External Late Finish, the exact Physical % Complete, the leveling priority and Auto Compute Actuals.
    pub expect_end: String,
    pub suspend: String,
    pub resume: String,
    pub external_start: String,
    pub external_finish: String,
    pub physical: String,
    pub priority: String,
    pub auto_actuals: String,
}
impl SamTypes {
    /// `TT_Task|DT_FixedDUR2|CP_Drtn|CS_MSO|CS_ALAP|2027-01-04 08:00|expected|suspend|resume|ext start|ext finish|physical|priority|auto`; fewer
    /// fields are read as the first ones.
    pub(crate) fn parse(text: &str) -> Self {
        let mut f = text.split('|').map(|v| v.trim().to_owned());
        let mut next = || f.next().unwrap_or_default();
        Self {
            task_type: next(), duration_type: next(), pct_type: next(), cstr: next(), cstr2: next(), cstr_date2: next(),
            expect_end: next(), suspend: next(), resume: next(), external_start: next(), external_finish: next(), physical: next(),
            priority: next(), auto_actuals: next(),
        }
    }
    /// The fields of the record that hold a word SAM does not know (a field left empty is simply not given).
    pub(crate) fn unknown(&self) -> Vec<(&'static str, String)> {
        let fields: [(&'static str, &String, &[&str]); 5] = [
            ("activity type", &self.task_type, SAM_TASK_TYPES),
            ("duration type", &self.duration_type, SAM_DURATION_TYPES),
            ("percent complete type", &self.pct_type, SAM_PCT_TYPES),
            ("constraint", &self.cstr, SAM_CONSTRAINTS),
            ("second constraint", &self.cstr2, SAM_CONSTRAINTS),
        ];
        fields.into_iter().filter(|(_, value, allowed)| !value.is_empty() && !allowed.contains(&value.as_str())).map(|(what, value, _)| (what, value.clone())).collect()
    }
}
/// The words SAM's own Text3 record (MPX) and SAM Types attribute (Microsoft Project XML) may hold.
const SAM_TASK_TYPES: &[&str] = &["TT_Task", "TT_Rsrc", "TT_Mile", "TT_FinMile", "TT_LOE", "TT_WBS"];
const SAM_DURATION_TYPES: &[&str] = &["DT_FixedQty", "DT_FixedRate", "DT_FixedDrtn", "DT_FixedDUR2"];
const SAM_PCT_TYPES: &[&str] = &["CP_Drtn", "CP_Phys", "CP_Units"];
const SAM_CONSTRAINTS: &[&str] = &["CS_ALAP", "CS_MANDSTART", "CS_MANDFIN", "CS_MSO", "CS_MEO", "CS_MSOA", "CS_MSOB", "CS_MEOA", "CS_MEOB"];
/// The calculation settings SAM keeps in the "SAM Settings" text field of the project summary task, by their XER names:
/// the scheduling options of the project (SCHEDOPTIONS) and its critical path definition (PROJECT). Microsoft Project XML
/// has no element for them, so a file from elsewhere reads with SAM's defaults (below) and the report says so.
pub(crate) const SETTING_NAMES: [&str; 17] = [
    "sched_outer_depend_type", "sched_open_critical_flag", "sched_use_expect_end_flag", "sched_retained_logic", "sched_progress_override",
    "sched_lag_early_start_flag", "sched_use_project_end_date_for_float", "sched_float_type", "sched_calendar_on_relationship_lag",
    "enable_multiple_longest_path_calc", "sched_setplantoforecast", "critical_path_type", "critical_drtn_hr_cnt", "limit_multiple_longest_path_calc",
    "max_multiple_longest_path", "use_total_float_multiple_longest_paths", "plan_end_date",
];
/// The settings that live on the PROJECT row, not on SCHEDOPTIONS.
pub(crate) const SETTING_FROM_PROJECT: [&str; 3] = ["critical_path_type", "critical_drtn_hr_cnt", "plan_end_date"];
/// `value` when it is one of `allowed`, else `fallback`.
fn pick(value: Option<&str>, allowed: &[&str], fallback: &str) -> String {
    value.filter(|v| allowed.contains(v)).unwrap_or(fallback).to_owned()
}
#[derive(Clone, Debug)]
pub(crate) struct Calendar {
    pub uid: i64,
    pub name: String,
    /// Sunday first, as Microsoft Project numbers its days; shifts are (from, to) as HH:MM.
    pub days: [Vec<(String, String)>; 7],
    /// Whole days the calendar is closed on (dated exceptions); empty for the other formats.
    pub holidays: Vec<chrono::NaiveDate>,
    /// Dated working-time exceptions (EXCHANGE-005): the day's shifts replace the week's.
    pub special: Vec<(chrono::NaiveDate, Vec<(String, String)>)>,
    pub exceptions: Vec<sam_domain::mspdi::Exception>,
}
/// A Microsoft Project resource (EXCHANGE-005). `kind`: 0 material, 1 work, 2 cost.
#[derive(Clone, Debug, Default)]
pub(crate) struct Resource {
    pub uid: i64,
    pub name: String,
    pub kind: u32,
    /// MaxUnits as a decimal (1 is 100%).
    pub max_units: Option<String>,
    /// StandardRate per hour as a decimal.
    pub rate: Option<String>,
    /// CalendarUID: a base calendar or a resource calendar of the file.
    pub calendar: Option<i64>,
    pub rates: Option<sam_domain::mspdi::RateSheet>,
    /// The resource's notes as plain text with their line breaks (MPX record 51, X11); None when it has none.
    pub notes: Option<String>,
}
/// A Microsoft Project resource calendar: its base calendar's week with the days it sets
/// (Sunday first; Some(empty) closes the day) and its own exceptions.
#[derive(Clone, Debug)]
pub(crate) struct ResourceCalendar {
    pub uid: i64,
    pub name: String,
    pub base: Option<i64>,
    pub days: [Option<Vec<(String, String)>>; 7],
    pub holidays: Vec<chrono::NaiveDate>,
    pub special: Vec<(chrono::NaiveDate, Vec<(String, String)>)>,
    pub exceptions: Vec<sam_domain::mspdi::Exception>,
}
/// A Microsoft Project assignment; work in whole minutes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Assignment {
    pub task_uid: i64,
    pub resource_uid: i64,
    pub work: i64,
    pub remaining: Option<i64>,
    pub actual: Option<i64>,
    pub rate_table: u8,
    pub actual_cost: Option<String>,
    /// The assignment's Units (1 is 100%): the allocation in hours of work per hour, as the file wrote it.
    pub units: Option<String>,
    /// SAM's own record of the assignment (its typed form as JSON), from a file SAM wrote; None for a file from elsewhere.
    pub sam: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Project {
    pub name: String,
    /// The Project ID SAM wrote into the file (the project summary task's "Activity ID" text field); None for a file
    /// from elsewhere, where the project name is also its ID.
    pub id: Option<String>,
    /// `YYYY-MM-DD HH:MM`
    pub start: String,
    pub status: Option<String>,
    pub minutes_per_day: i64,
    pub minutes_per_week: i64,
    pub days_per_month: i64,
    pub default_calendar: i64,
    pub calendars: Vec<Calendar>,
    pub tasks: Vec<Task>,
    pub resources: Vec<Resource>,
    pub assignments: Vec<Assignment>,
    pub resource_calendars: Vec<ResourceCalendar>,
    /// The calculation settings of a file SAM wrote (its "SAM Settings" field), by XER name; empty for a file from elsewhere.
    pub settings: BTreeMap<String, String>,
    /// CurrencyCode of the project (EXCHANGE-005), for resource rates.
    pub currency: Option<String>,
    pub notes: Vec<String>,
    /// Elements read but not imported, by element path, with how many.
    pub ignored: BTreeMap<String, usize>,
}

#[derive(Debug, Serialize)]
pub struct MspImportReport {
    pub profile: &'static str,
    pub format: &'static str,
    pub source_sha256: String,
    pub source_bytes: usize,
    pub project_id: String,
    pub activities: usize,
    pub summary_tasks_as_wbs: usize,
    pub relationships: usize,
    pub calendars: usize,
    pub resources: usize,
    pub assignments: usize,
    pub rate_rows: usize,
    pub recurring_exceptions: usize,
    /// Task notes kept as activity notebook notes, and resource notes kept on their resources (MPX, X11).
    pub activity_notes: usize,
    pub resource_notes: usize,
    /// Elements and fields read but not imported, by path, with how many.
    pub not_imported: BTreeMap<String, usize>,
    pub calculation_blockers: Vec<String>,
    pub notes: Vec<String>,
}
pub struct MspPreview {
    pub document: ProjectDocument,
    pub report: MspImportReport,
}
impl std::fmt::Debug for MspPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.report.fmt(f)
    }
}

fn tab(rows: &mut String, name: &str, fields: &[&str], data: &[Vec<String>]) {
    rows.push_str(&format!("%T\t{name}\r\n%F\t{}\r\n", fields.join("\t")));
    for r in data {
        rows.push_str(&format!("%R\t{}\r\n", r.join("\t")));
    }
}
fn clean(text: &str, what: &str) -> Result<String> {
    if text.contains(['\t', '\r', '\n']) {
        return Err(format!("{what} holds a tab or line break, which a SAM project cannot keep"));
    }
    Ok(text.trim().to_owned())
}
/// `2026-11-19T08:00:00` (or with a space) to SAM's `2026-11-19 08:00`; seconds must be zero.
pub(crate) fn sam_date(text: &str, what: &str) -> Result<String> {
    let t = text.trim();
    let parsed = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S")
.or_else(|_| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S"))
.or_else(|_| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M"))
.map_err(|_| format!("{what} {text:?} is not a date and time (YYYY-MM-DDTHH:MM:SS)"))?;
    if parsed.format("%S").to_string() != "00" {
        return Err(format!("{what} {text:?} has seconds; SAM keeps dates to the minute"));
    }
    Ok(parsed.format("%Y-%m-%d %H:%M").to_string())
}

const CONSTRAINT_CODES: [Option<&str>; 8] =
    [None, Some("CS_ALAP"), Some("CS_MSO"), Some("CS_MEO"), Some("CS_MSOA"), Some("CS_MSOB"), Some("CS_MEOA"), Some("CS_MEOB")];

struct Built {
    xer: String,
    activities: usize,
    wbs: usize,
    relationships: usize,
    notes: Vec<String>,
}

fn build(p: &Project, format: Format, sha: &str, size: usize) -> Result<Built> {
    let mut notes = p.notes.clone();
    let pid = "1".to_owned();
    let project_name = clean(if p.name.is_empty() { "MSP" } else { &p.name }, "The project name")?;
    // A file SAM wrote carries the project's ID beside its name; any other file's name is also its ID.
    let short = match p.id.as_deref().map(|id| clean(id, "The project ID")).transpose()? {
        Some(id) if !id.is_empty() => id,
        _ => project_name.clone(),
    };
    let mut wbs_rows = vec![vec!["1".to_owned(), pid.clone(), short.clone(), project_name.clone(), "Y".into(), String::new()]];
    let mut tasks = vec![];
    let mut stack: Vec<(u32, String)> = vec![];
    let mut leaf_uids = BTreeSet::new();
    let calendar_ids: BTreeSet<i64> = p.calendars.iter().map(|c| c.uid).collect();
    if !calendar_ids.contains(&p.default_calendar) {
        return Err(format!("The project's calendar {} is not a base calendar of the file", p.default_calendar));
    }
    let mut seen_uids = BTreeSet::new();
    let mut seen_codes = BTreeSet::new();
    let mut project_summary = BTreeSet::new();
    for t in &p.tasks {
        if t.uid == 0 || t.outline_level == 0 {
            // The project summary task: it stands for the project (the root WBS node).
            project_summary.insert(t.uid);
            continue;
        }
        if t.uid < 0 || !seen_uids.insert(t.uid) {
            return Err(format!("Task {:?}: its unique ID {} is negative or repeated", t.name, t.uid));
        }
        while stack.last().is_some_and(|(level, _)| *level >= t.outline_level) {
            stack.pop();
        }
        let parent = stack.last().map_or_else(|| "1".to_owned(), |(_, id)| id.clone());
        let name = clean(&t.name, &format!("Task {}'s name", t.uid))?;
        if name.is_empty() {
            return Err(format!("Task {} has no name", t.uid));
        }
        let key = (t.uid + 1).to_string();
        if t.summary {
            if t.constraint != 0 || t.constraint_date.is_some() {
                notes.push(format!("Summary task {} holds a constraint; WBS nodes carry none, so it is not imported", t.uid));
            }
            let fallback = t.uid.to_string();
            let code = clean(if t.wbs.is_empty() { &fallback } else { &t.wbs }, "A WBS code")?;
            wbs_rows.push(vec![key.clone(), pid.clone(), code, name, "N".into(), parent]);
            stack.push((t.outline_level, key));
            continue;
        }
        let code = clean(&t.id, &format!("Task {}'s activity ID", t.uid))?;
        // A file SAM wrote keeps the Activity ID in Text1 (MPX) or its "Activity ID" attribute (XML), so text there that is no ID
        // names the cause.
        let own_ids = if matches!(format, Format::Mpx) { " In a file with SAM's own header, Text1 holds the Activity ID: clear Text1 on the tasks, or change the header line, to number the tasks instead." } else { "" };
        if code.is_empty() {
            return Err(format!("Task {} ({name}) has no activity ID.{own_ids}", t.uid));
        }
        if !seen_codes.insert(code.clone()) {
            return Err(format!("Task {} ({name}): the activity ID {code:?} is already used by an earlier task, and every activity needs its own.{own_ids}", t.uid));
        }
        leaf_uids.insert(t.uid);
        let calendar = t.calendar.filter(|c| *c >= 0).unwrap_or(p.default_calendar);
        if !calendar_ids.contains(&calendar) {
            return Err(format!("Task {} ({name}): calendar {calendar} is not a base calendar of the file", t.uid));
        }
        if t.duration < 0 {
            return Err(format!("Task {} ({name}): a negative duration", t.uid));
        }
        let (cstr, cdate) = match CONSTRAINT_CODES.get(t.constraint as usize) {
            Some(None) => (String::new(), String::new()),
            Some(Some("CS_ALAP")) => ("CS_ALAP".to_owned(), String::new()),
            Some(Some(code)) => (
                (*code).to_owned(),
                t.constraint_date
.clone()
.ok_or_else(|| format!("Task {} ({name}): constraint type {} needs a ConstraintDate", t.uid, t.constraint))?,
),
            None => return Err(format!("Task {} ({name}): constraint type {} is not one of 0 to 7", t.uid, t.constraint)),
        };
        let (mut start, mut finish) = (t.actual_start.clone(), t.actual_finish.clone());
        if t.milestone && finish.is_none() && start.is_some() {
            finish = start.clone();
        }
        if t.milestone && start.is_none() && finish.is_some() {
            start = finish.clone();
        }
        let status = match (&start, &finish) {
            (None, None) => {
                if t.percent > 0 {
                    return Err(format!("Task {} ({name}) is {}% complete but has no actual start; SAM needs the actual dates", t.uid, t.percent));
                }
                "TK_NotStart"
            }
            (Some(_), None) => "TK_Active",
            (_, Some(_)) => "TK_Complete",
        };
        let duration = if t.milestone { 0 } else { t.duration };
        let remaining = match status {
            // A calculated SAM task can have more (or less) work time left than its original duration,
            // even before it starts. Its remaining assignment rates use that same interval.
            "TK_NotStart" if t.sam.is_none() || !matches!(format, Format::Xml) => duration,
            "TK_Complete" => 0,
            _ => {
                let r = t.remaining.unwrap_or_else(|| duration * i64::from(100 - t.percent.min(100)) / 100);
                if r < 0 {
                    return Err(format!("Task {} ({name}): a negative remaining duration", t.uid));
                }
                r
            }
        };
        let task_type = if t.milestone {
            if matches!(t.constraint, 3 | 6 | 7) { "TT_FinMile" } else { "TT_Mile" }
        } else if t.by_resource {
            "TT_Rsrc"
        } else {
            "TT_Task"
        };
        let duration_type = match t.task_type {
            0 => "DT_FixedRate",
            1 => "DT_FixedDrtn",
            2 => "DT_FixedQty",
            n => return Err(format!("Task {} ({name}): task type {n} is not 0, 1 or 2", t.uid)),
        };
        // What SAM wrote beside the task (activity type, duration type, percent complete type, constraints) wins over
        // Microsoft Project's coarser fields, so a file SAM wrote comes back as the schedule it was.
        let own = t.sam.clone().unwrap_or_default();
        for (what, value) in own.unknown() {
            notes.push(format!("Activity {code}: SAM's own record of the activity holds the {what} {value:?}, which SAM does not know; the file's own fields were read instead."));
        }
        let task_type = pick(Some(own.task_type.as_str()), SAM_TASK_TYPES, task_type);
        let duration_type = pick(Some(own.duration_type.as_str()), SAM_DURATION_TYPES, duration_type);
        let pct_type = pick(Some(own.pct_type.as_str()), SAM_PCT_TYPES, "CP_Drtn");
        const CONSTRAINTS: &[&str] = SAM_CONSTRAINTS;
        let cstr = if CONSTRAINTS.contains(&own.cstr.as_str()) && !cstr.is_empty() { own.cstr.clone() } else { cstr };
        let (cstr2, cdate2) = if CONSTRAINTS.contains(&own.cstr2.as_str()) && own.cstr2 != "CS_ALAP" && !own.cstr_date2.is_empty() {
            (own.cstr2.clone(), own.cstr_date2.clone())
        } else {
            (String::new(), String::new())
        };
        // Physical % Complete: SAM's exact value when the file holds it, else Microsoft Project's own whole percent.
        let physical = if own.physical.is_empty() { if t.physical > 0 { t.physical.to_string() } else { String::new() } } else { own.physical.clone() };
        tasks.push(vec![
            pid.clone(),
            key,
            code,
            calendar.to_string(),
            duration_type.into(),
            task_type.into(),
            status.into(),
            pct_type,
            cstr,
            cdate,
            cstr2,
            cdate2,
            format_minutes(duration),
            format_minutes(remaining),
            start.unwrap_or_default(),
            finish.unwrap_or_default(),
            name,
            parent,
            own.expect_end.clone(),
            own.external_start.clone(),
            own.external_finish.clone(),
            if own.resume.is_empty() && status == "TK_Active" { t.resume.clone().unwrap_or_default() } else { own.resume.clone() },
            String::new(),
            own.suspend.clone(),
            physical,
            own.priority.clone(),
            own.auto_actuals.clone(),
        ]);
    }
    let mut preds = vec![];
    for t in &p.tasks {
        if project_summary.contains(&t.uid) && t.outline_level == 0 {
            continue;
        }
        for l in &t.links {
            if !leaf_uids.contains(&t.uid) {
                return Err(format!("Task {}: a link into a summary task is not imported (a WBS node has no logic)", t.uid));
            }
            if !leaf_uids.contains(&l.uid) {
                return Err(format!("Task {}: its predecessor {} is a summary task, the project summary or not a task of the file", t.uid, l.uid));
            }
            if l.uid == t.uid {
                return Err(format!("Task {}: it is its own predecessor", t.uid));
            }
            let kind = match l.kind {
                0 => "PR_FF",
                1 => "PR_FS",
                2 => "PR_SF",
                3 => "PR_SS",
                k => return Err(format!("Task {}: link type {k} is not 0 to 3", t.uid)),
            };
            preds.push(vec![
                (preds.len() + 1).to_string(),
                (t.uid + 1).to_string(),
                (l.uid + 1).to_string(),
                pid.clone(),
                pid.clone(),
                kind.into(),
                format_minutes(l.lag),
            ]);
        }
    }
    let day = format_minutes(p.minutes_per_day);
    let week = format_minutes(p.minutes_per_week);
    let month = format_minutes(p.minutes_per_day * p.days_per_month);
    let year = format_minutes(p.minutes_per_day * p.days_per_month * 12);
    let mut cals = vec![];
    for c in &p.calendars {
        let mut data = String::from("(0||CalendarData()((0||DaysOfWeek()(");
        for (n, shifts) in c.days.iter().enumerate() {
            if shifts.is_empty() {
                data.push_str(&format!("(0||{}()())", n + 1));
            } else {
                data.push_str(&format!("(0||{}()(", n + 1));
                for (k, (s, f)) in shifts.iter().enumerate() {
                    data.push_str(&format!("(0||{k}(s|{s}|f|{})())", xer_finish(f)));
                }
                data.push_str("))");
            }
        }
        if c.holidays.is_empty() && c.special.is_empty() {
            data.push_str("))(0||Exceptions()())))");
        } else {
            let epoch = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).expect("epoch");
            // Serial day -> shifts (none: a holiday). A working exception wins over a holiday on the same day.
            let mut days: std::collections::BTreeMap<i64, Vec<(String, String)>> =
                c.holidays.iter().map(|d| ((*d - epoch).num_days(), vec![])).collect();
            for (d, shifts) in &c.special {
                days.insert((*d - epoch).num_days(), shifts.clone());
            }
            data.push_str("))(0||Exceptions()(");
            for (k, (serial, shifts)) in days.iter().enumerate() {
                if shifts.is_empty() {
                    data.push_str(&format!("(0||{k}(d|{serial})())"));
                } else {
                    data.push_str(&format!("(0||{k}(d|{serial})("));
                    for (n, (s, f)) in shifts.iter().enumerate() {
                        data.push_str(&format!("(0||{n}(s|{s}|f|{})())", xer_finish(f)));
                    }
                    data.push_str("))");
                }
            }
            data.push_str("))))");
        }
        let default = if c.uid == p.default_calendar { "Y" } else { "N" };
        // A calendar's own hour counts, when the file SAM wrote holds them; else the project's.
        let own: Vec<&str> = p.settings.get(&format!("cal.{}", c.uid)).map(|v| v.split(';').collect()).unwrap_or_default();
        let count = |i: usize, fallback: &String| own.get(i).filter(|v| !v.trim().is_empty()).map_or_else(|| fallback.clone(), |v| v.trim().to_owned());
        cals.push(vec![
            c.uid.to_string(),
            default.into(),
            clean(&c.name, "A calendar name")?,
            pid.clone(),
            String::new(),
            "CA_Project".into(),
            count(0, &day),
            count(1, &week),
            count(2, &month),
            count(3, &year),
            "N".into(),
            data,
        ]);
    }
    // The settings of a file SAM wrote replace the defaults one by one (a name the file does not hold keeps its default).
    let setting = |name: &str, default: &str| p.settings.get(name).cloned().unwrap_or_else(|| default.to_owned());
    let data_date = p.status.clone().unwrap_or_else(|| p.start.clone());
    let project_row = vec![
        pid.clone(),
        short,
        "Y".into(),
        p.default_calendar.to_string(),
        setting("critical_path_type", "CT_TotFloat"),
        setting("critical_drtn_hr_cnt", "0"),
        p.start.clone(),
        data_date,
        setting("plan_end_date", ""),
        "A".into(),
        "1000".into(),
        "10".into(),
    ];
    let mut xer = String::from("ERMHDR\t22.12\t\tProject\tsam-msp\tsam-msp\tsam-msp\tProject Management\t\r\n");
    tab(&mut xer, "PROJECT", &["proj_id", "proj_short_name", "project_flag", "clndr_id", "critical_path_type", "critical_drtn_hr_cnt", "plan_start_date", "last_recalc_date", "plan_end_date", "task_code_prefix", "task_code_base", "task_code_step"], &[project_row]);
    tab(&mut xer, "CALENDAR", &["clndr_id", "default_flag", "clndr_name", "proj_id", "base_clndr_id", "clndr_type", "day_hr_cnt", "week_hr_cnt", "month_hr_cnt", "year_hr_cnt", "rsrc_private", "clndr_data"], &cals);
    let mut option_fields = vec!["proj_id", "sched_outer_depend_type", "sched_open_critical_flag", "sched_use_expect_end_flag", "sched_retained_logic", "sched_progress_override", "sched_lag_early_start_flag", "sched_use_project_end_date_for_float", "sched_float_type", "sched_calendar_on_relationship_lag", "enable_multiple_longest_path_calc", "sched_setplantoforecast"];
    let mut options: Vec<String> = [
        ("1", ""), ("", "SD_Both"), ("", "N"), ("", "N"), ("", "Y"), ("", "N"), ("", "N"), ("", "N"), ("", "FT_Min"), ("", "rcal_Predecessor"), ("", "N"), ("", "N"),
    ].iter().zip(&option_fields).map(|((fixed, default), name)| if fixed.is_empty() { setting(name, default) } else { (*fixed).to_owned() }).collect();
    for extra in ["limit_multiple_longest_path_calc", "max_multiple_longest_path", "use_total_float_multiple_longest_paths"] {
        if let Some(value) = p.settings.get(extra) {
            option_fields.push(extra);
            options.push(value.clone());
        }
    }
    tab(&mut xer, "SCHEDOPTIONS", &option_fields, &[options]);
    tab(&mut xer, "PROJWBS", &["wbs_id", "proj_id", "wbs_short_name", "wbs_name", "proj_node_flag", "parent_wbs_id"], &wbs_rows);
    tab(&mut xer, "TASK", &["proj_id", "task_id", "task_code", "clndr_id", "duration_type", "task_type", "status_code", "complete_pct_type", "cstr_type", "cstr_date", "cstr_type2", "cstr_date2", "target_drtn_hr_cnt", "remain_drtn_hr_cnt", "act_start_date", "act_end_date", "task_name", "wbs_id", "expect_end_date", "external_early_start_date", "external_late_end_date", "resume_date", "target_end_date", "suspend_date", "phys_complete_pct", "priority_type", "auto_compute_act_flag"], &tasks);
    tab(&mut xer, "TASKPRED", &["task_pred_id", "task_id", "pred_task_id", "proj_id", "pred_proj_id", "pred_type", "lag_hr_cnt"], &preds);
    tab(&mut xer, MSP_TABLE, &["msp_format", "msp_sha256", "msp_bytes"], &[vec![format.name().into(), sha.into(), size.to_string()]]);
    xer.push_str("%E\r\n");
    Ok(Built { xer, activities: tasks.len(), wbs: wbs_rows.len(), relationships: preds.len(), notes })
}

fn finish(mut project: Project, format: Format, bytes: &[u8], context: ImportContext) -> Result<MspPreview> {
    let sha = sha256(bytes);
    tidy::tidy(&mut project);
    let Built { mut xer, activities, wbs, relationships, notes } = build(&project, format, &sha, bytes.len())?;
    if matches!(format, Format::Xml) {
        xer.truncate(xer.len() - "%E\r\n".len());
        tab(&mut xer, "SAMMSPDATA", &["xml_base64"], &[vec![crate::xml_import::base64(bytes)]]);
        xer.push_str("%E\r\n");
    }
    let source_limit = if matches!(format, Format::Xml) {
        project_import::MAX_SOURCE_BYTES
    } else {
        crate::xml_import::MAX_XML_SOURCE_BYTES
    };
    if xer.len() > source_limit {
        return Err(format!(
            "This project is too large for SAM's {}-byte project slot (its typed projection needs {} bytes). It was not imported.",
            source_limit,
            xer.len()
));
    }
    let label = match format {
        Format::Xml => "Microsoft Project XML",
        Format::Mpx => "Microsoft Project MPX",
        Format::Sdef => "SDEF",
    };
    let preview = project_import::preview(xer.into_bytes(), TextEncoding::Utf8, context)
.map_err(|e| format!("{label}: {e}. It was not imported."))?;
    let mut document = preview.document;
    let calendar_ids = preview.report.identity_maps.get("CALENDAR").cloned().unwrap_or_default();
    for source_calendar in &project.calendars {
        let Some(id) = calendar_ids.get(&source_calendar.uid.to_string()) else { continue };
        if let Some(calendar) = std::iter::once(&mut document.input.calendar)
.chain(&mut document.input.additional_calendars).find(|calendar| calendar.id == *id)
        {
            calendar.calendar_type = Some(sam_domain::calendars::CalendarType::Global);
            calendar.mspdi_exceptions.clone_from(&source_calendar.exceptions);
        }
    }
    let mut unit_notes: Vec<String> = Vec::new();
    let (resources, assignments) = attach_resources(&project, &mut document, &calendar_ids, &mut unit_notes)?;
    // Task notes (MPX record 71, X11) become activity notebook notes under the topic Notes, kept exactly. A summary
    // task or the project summary becomes a WBS node, which keeps no notebook in SAM, so its notes are listed as
    // not imported. A note SAM cannot keep (too long, or a control character) refuses the import.
    let mut not_imported = project.ignored.clone();
    let mut activity_notes = 0;
    let mut summary_notes = 0;
    for t in &project.tasks {
        let Some(text) = &t.notes else { continue };
        let code = t.id.trim();
        if !document.input.activities.iter().any(|a| a.id == code) {
            summary_notes += 1;
            continue;
        }
        let note = sam_domain::activity_notebook::ActivityNote {
            activity_id: code.to_owned(),
            topic_id: MSP_NOTES_TOPIC_ID.into(),
            topic: MSP_NOTES_TOPIC.into(),
            text: text.clone(),
            html: None,
        };
        note.validate().map_err(|e| format!("Task {} ({}): its notes cannot be kept ({e}). It was not imported.", t.uid, t.name.trim()))?;
        document.activity_notes.push(sam_domain::activity_notebook::write_record(&note)?);
        activity_notes += 1;
    }
    if summary_notes > 0 {
        *not_imported.entry("notes on summary tasks (a WBS node keeps no notebook)".into()).or_default() += summary_notes;
    }
    document.input.case_id = format!("MSP-{}", &sha[..16]);
    document.input.origin = format!("Independent input projection from a {label} file");
    document.settings.origin = format!("{label} fields plus explicitly supplied local calculation context");
    let mut notes = notes;
    notes.extend(unit_notes);
    if matches!(format, Format::Xml) {
        notes.push("Microsoft Project rate tables A to E and assignment selections are saved. SAM prices supported hourly rates using its dated price types. Overtime rates, per-use charges and other units are retained for XML export.".into());
        if !project.calendars.iter().all(|cal| cal.exceptions.is_empty())
            || !project.resource_calendars.iter().all(|cal| cal.exceptions.is_empty()) {
            notes.push("Calendar definitions are saved with their effective dates. Later exceptions take precedence on overlapping dates.".into());
        }
    }
    notes.extend(preview.report.notes.into_iter().filter(|n| !n.contains("XER") && !n.contains("EPS link")));
    let report = MspImportReport {
        profile: format.profile(),
        format: format.name(),
        source_sha256: sha,
        source_bytes: bytes.len(),
        project_id: preview.report.project_id,
        activities,
        summary_tasks_as_wbs: wbs - 1,
        relationships,
        calendars: project.calendars.len(),
        resources,
        assignments,
        rate_rows: project.resources.iter().filter_map(|r| r.rates.as_ref()).map(|sheet| sheet.rows.len()).sum(),
        recurring_exceptions: project.calendars.iter().flat_map(|c| &c.exceptions)
.chain(project.resource_calendars.iter().flat_map(|c| &c.exceptions))
.filter(|rule| rule.kind.is_some()).count(),
        activity_notes,
        resource_notes: project.resources.iter().filter(|r| r.notes.is_some()).count(),
        not_imported,
        calculation_blockers: preview.report.calculation_blockers,
        notes,
    };
    Ok(MspPreview { document, report })
}

/// A shift end as an XER calendar writes it: midnight is 00:00 (the XER calendar reader refuses a literal 24:00, which
/// left a 24-hour calendar unread, so its dated exceptions were lost).
fn xer_finish(finish: &str) -> &str {
    if finish == "24:00" { "00:00" } else { finish }
}

/// Decimal text for a SAM field: up to six decimals, no trailing zeros.
fn decimal(text: &str, what: &str) -> Result<String> {
    let v: f64 = text.trim().parse().map_err(|_| format!("{what} {text:?} is not a number"))?;
    if !v.is_finite() || v < 0.0 {
        return Err(format!("{what} {text:?} is not a non-negative number"));
    }
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    Ok(if s.is_empty() { "0".into() } else { s.to_owned() })
}

/// Microsoft Project resources and assignments (EXCHANGE-005) as SAM local resources and activity assignments.
/// Work resources become Labor, material resources Material and cost resources Nonlabor (no units of their
/// own); MaxUnits is the capacity in hours per hour, StandardRate the flat price per hour in the project's
/// currency. Returns how many resources and assignments were added.
fn attach_resources(p: &Project, doc: &mut ProjectDocument, calendar_ids: &BTreeMap<String, String>, unit_notes: &mut Vec<String>) -> Result<(usize, usize)> {
    use sam_domain::workspace::LocalResource;
    let mut ids: BTreeMap<i64, String> = BTreeMap::new();
    let mut used = BTreeSet::new();
    for r in &p.resources {
        let base = clean(&r.name, &format!("Resource {}'s name", r.uid))?;
        // The first 20 characters of the name, without the space the cut may leave at the end (a Resource ID has no outer spaces).
        let mut id: String = base.chars().take(20).collect::<String>().trim().to_owned();
        if id.is_empty() || id.chars().any(char::is_control) || !used.insert(id.to_lowercase()) {
            id = format!("R{}", r.uid);
            if !used.insert(id.to_lowercase()) {
                return Err(format!("Resource {}: its ID {id} is repeated", r.uid));
            }
        }
        let kind = match r.kind {
            0 => "material",
            1 => "labor",
            2 => "nonlabor",
            k => return Err(format!("Resource {} ({base}): type {k} is not 0, 1 or 2", r.uid)),
        };
        let mut value = serde_json::json!({"id": id, "name": base, "resource_type": kind});
        if let Some(m) = &r.max_units {
            if r.kind != 2 {
                value["capacity_units_per_hour"] = serde_json::Value::String(decimal(m, &format!("Resource {} MaxUnits", r.uid))?);
            }
        }
        let currency = p.currency.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| "USD".into());
        if let Some(sheet) = &r.rates {
            let kind = serde_json::from_value(value["resource_type"].clone()).map_err(|e| e.to_string())?;
            let (flat, dated) = sheet.sam_prices(kind)?;
            if !dated.is_empty() {
                value["dated_prices"] = serde_json::to_value(dated).map_err(|e| e.to_string())?;
            }
            if let Some(price) = flat {
                value["flat_price_per_hour"] = serde_json::to_value(price).map_err(|e| e.to_string())?;
            }
            value["mspdi_rates"] = serde_json::to_value(sheet).map_err(|e| e.to_string())?;
        } else if let Some(rate) = &r.rate {
            let amount = decimal(rate, &format!("Resource {} StandardRate", r.uid))?;
            if amount != "0" {
                value["flat_price_per_hour"] = serde_json::json!({"currency": currency, "amount": amount});
            }
        }
        // The resource's calendar: a base calendar of the file, or its own resource calendar,
        // imported as a personal Resource calendar built from its base calendar.
        if let Some(c) = r.calendar {
            if let Some(sam) = calendar_ids.get(&c.to_string()) {
                value["calendar_id"] = serde_json::Value::String(sam.clone());
            } else {
                let rc = p.resource_calendars.iter().find(|x| x.uid == c).ok_or_else(|| format!("Resource {} ({base}): calendar {c} is not a calendar of the file", r.uid))?;
                let mut cal = match rc.base {
                    Some(b) => {
                        let sam = calendar_ids.get(&b.to_string()).ok_or_else(|| format!("Resource calendar {c}: its base calendar {b} is not a base calendar of the file"))?;
                        doc.input.calendar_by_id(sam).cloned().ok_or_else(|| format!("Resource calendar {c}: base calendar {sam} is missing"))?
                    }
                    None => doc.input.calendar.clone(),
                };
                // but unused).
                let base_id = if rc.name.trim().is_empty() { format!("RC{c}") } else { rc.name.trim().to_owned() };
                let mut new_id = base_id.clone();
                let mut k = 1;
                while doc.input.calendar_by_id(&new_id).is_some() {
                    k += 1;
                    new_id = format!("{base_id}-{k}");
                }
                cal.id = new_id.clone();
                for (d, set) in rc.days.iter().enumerate() {
                    let iso = if d == 0 { 7 } else { d as u32 };
                    match set {
                        Some(shifts) if shifts.is_empty() => {
                            cal.working_weekdays.retain(|w| *w != iso);
                            cal.weekday_intervals.remove(&iso);
                        }
                        Some(shifts) => {
                            if !cal.working_weekdays.contains(&iso) {
                                cal.working_weekdays.push(iso);
                            }
                            cal.weekday_intervals.insert(iso, shifts.iter().map(|(a, b)| [a.clone(), b.clone()]).collect());
                        }
                        None => {}
                    }
                }
                cal.working_weekdays.sort_unstable();
                let mut own: BTreeMap<String, Vec<[String; 2]>> = BTreeMap::new();
                for h in &rc.holidays {
                    own.insert(h.to_string(), vec![]);
                }
                for (dt, shifts) in &rc.special {
                    own.insert(dt.to_string(), shifts.iter().map(|(a, b)| [a.clone(), b.clone()]).collect());
                }
                cal.exceptions.retain(|v| sam_domain::schedule::DatedCalendarOverride::read(v).map_or(true, |o| !own.contains_key(o.date.get(..10).unwrap_or_default())));
                for (dt, iv) in own {
                    cal.exceptions.push(serde_json::to_value(sam_domain::schedule::DatedCalendarOverride::new(dt, iv)).map_err(|e| e.to_string())?);
                }
                // A personal calendar exports as a standalone week. Its own rules stay
                // attached. Inherited base exceptions outside its rules remain dated days.
                cal.mspdi_exceptions.clone_from(&rc.exceptions);
                cal.calendar_type = Some(sam_domain::calendars::CalendarType::Resource);
                cal.personal = true;
                cal.base_calendar_id = None;
                doc.input.additional_calendars.push(cal);
                value["calendar_id"] = serde_json::Value::String(new_id);
            }
        }
        // The resource's notes (MPX record 51, X11), kept exactly; checked like a notebook note.
        if let Some(text) = &r.notes {
            sam_domain::workspace::check_resource_notes(text).map_err(|e| format!("Resource {} ({base}): {e}", r.uid))?;
            value["notes"] = serde_json::Value::String(text.clone());
        }
        let resource: LocalResource = serde_json::from_value(value).map_err(|e| format!("Resource {} ({base}): {e}", r.uid))?;
        doc.resource_directory.push(resource);
        if ids.insert(r.uid, id).is_some() {
            return Err(format!("Resource UID {} appears twice", r.uid));
        }
    }
    let codes: BTreeMap<i64, String> = p.tasks.iter().map(|t| (t.uid, t.id.trim().to_owned())).collect();
    let mut count = 0;
    let mut seen = BTreeSet::new();
    for a in &p.assignments {
        let resource = ids.get(&a.resource_uid).ok_or_else(|| format!("An assignment names resource {} that the file does not hold", a.resource_uid))?;
        let code = codes.get(&a.task_uid).ok_or_else(|| format!("An assignment names task {} that the file does not hold", a.task_uid))?;
        let activity = doc
.input
.activities
.iter_mut()
.find(|x| &x.id == code)
.ok_or_else(|| format!("Task {}: an assignment on a summary task is not imported (a WBS node has no resources)", a.task_uid))?;
        if !seen.insert((code.clone(), resource.clone())) {
            return Err(format!("Task {}: resource {resource} is assigned twice", a.task_uid));
        }
        // Report bad Units even when a valid SAM record supplies the rate.
        let given = a.units.as_deref().map(|u| decimal(u, "Assignment Units"));
        let unusable = match &given {
            Some(Err(_)) => true,
            Some(Ok(u)) => u == "0" || u.parse::<f64>().is_ok_and(|v| v > 100.0),
            None => false,
        };
        if unusable && activity.duration_hours.minutes() > 0 {
            unit_notes.push(format!("Activity {code}: the Units {:?} of resource {resource}'s assignment are not usable. Check the rate. SAM uses the saved assignment when valid, otherwise it calculates Units/Time from the work and duration.", a.units.as_deref().unwrap_or_default()));
        }
        // Schedule checks fixed rates against the activity as well as checking the assignment itself.
        // Resource Dependent assignments have their own calendars and do not use this check.
        if let Some(record) = a.sam.as_deref() {
            if let Ok(serde_json::Value::Object(mut fields)) = serde_json::from_str(record) {
                fields.insert("resource_id".into(), serde_json::Value::String(resource.clone()));
                fields.remove("distribution");
                let value = serde_json::Value::Object(fields);
                let fixed_rate = activity.activity_type == "task_dependent" && activity.duration_type == "fixed_duration";
                if sam_domain::assignments::ResourceAssignment::read(&value).is_ok_and(|row| {
                    !fixed_rate || sam_engine::validate_fixed_duration_assignment(activity, &row).is_ok()
                }) {
                    activity.resources.push(value);
                    count += 1;
                    continue;
                }
            }
            unit_notes.push(format!("Activity {code}, resource {resource}: SAM could not use the saved assignment. It used the work and duration fields instead. Check the assignment before saving."));
        }
        let planned = format_minutes(a.work);
        let progressed = matches!(activity.status.as_str(), "in_progress" | "completed");
        // A finished task has no remaining work whatever the file's field says (SAM refuses the other).
        let remaining_minutes = if activity.status == "completed" { 0 } else { a.remaining.unwrap_or(a.work - a.actual.unwrap_or(0)).max(0) };
        let remaining = format_minutes(remaining_minutes);
        let mut value = serde_json::json!({"kind": "sam_resource_assignment_v1", "resource_id": resource,
            "planned_units_hours": planned, "remaining_units_hours": remaining});
        if a.rate_table > 4 {
            return Err(format!("Task {}: CostRateTable must select A through E (0 through 4)", a.task_uid));
        }
        if a.rate_table != 0 {
            value["pricing"] = serde_json::json!({"price_type": a.rate_table + 1});
        }
        if let Some(raw) = &a.actual_cost {
            let currency = p.currency.as_deref().unwrap_or("USD");
            let amount = raw.strip_prefix('+').unwrap_or(raw);
            let amount = if amount.contains('.') { amount.trim_end_matches('0').trim_end_matches('.') } else { amount };
            let money = sam_domain::costs::Money { currency: currency.into(), amount: amount.into() };
            if money.validate().is_ok() && money.amount != "0" {
                value["actual_cost"] = serde_json::to_value(money).map_err(|e| e.to_string())?;
            }
        }
        // SAM's rule for a progressed task is an explicit Actual units on every assignment, zero included; a file
        // that writes none for work not yet done gets zero, not a refusal.
        if let Some(actual) = a.actual.filter(|v| *v > 0) {
            value["actual_units_hours"] = serde_json::Value::String(format_minutes(actual));
        } else if progressed {
            value["actual_units_hours"] = serde_json::Value::String(format_minutes(0));
        }
        // An explicit Units/Time on every assignment (Fixed Units/Time and Fixed Duration schedule from it, and refuse an
        // assignment without one). The file's Units when they fit the work over the duration, else the work over the
        // Original Duration, as SAM shows an assignment that holds none; the remaining side is held apart when the work
        // left does not fit it. An activity with no duration has no Units/Time.
        let duration = activity.duration_hours;
        if duration.minutes() > 0 {
            let fits = |units: &str, rate: &str, over: sam_domain::schedule::Hours| sam_engine::units_fit(units, rate, over).unwrap_or(false);
            let rate = match given {
                Some(Ok(u)) if !unusable && fits(&planned, &u, duration) => u,
                _ => units_per_time(&planned, duration.minutes())?,
            };
            let left = activity.remaining_duration_hours.unwrap_or(duration);
            if left.minutes() > 0 && !fits(&remaining, &rate, left) {
                value["remaining_units_per_hour"] = serde_json::Value::String(units_per_time(&remaining, left.minutes())?);
            }
            value["fixed_units_per_hour"] = serde_json::Value::String(rate);
        }
        activity.resources.push(value);
        count += 1;
    }
    Ok((p.resources.len(), count))
}

/// Units over `minutes` of duration, per hour: exact when that ends within 18 places, else to the 15 significant
/// digits SAM's engine reads back (`units_fit`). The same figure the activity's Fixed Units/Time shows (commands
/// activity_choices.rs `units_per_time`).
fn units_per_time(units: &str, minutes: u32) -> Result<String> {
    const RANGE: &str = "Units exceed exact arithmetic range";
    if minutes == 0 {
        return Err("An activity with no Original Duration has no Units/Time; give it a duration first".into());
    }
    let (n, scale) = sam_domain::costs::decimal(units)?;
    let num = n.checked_mul(60).ok_or(RANGE)?;
    let den = 10u128.checked_pow(scale).and_then(|p| p.checked_mul(u128::from(minutes))).ok_or(RANGE)?;
    let text = |value: u128, places: u32| -> String {
        if places == 0 {
            return value.to_string();
        }
        let digits = format!("{value:0width$}", width = places as usize + 1);
        let (whole, part) = digits.split_at(digits.len() - places as usize);
        let part = part.trim_end_matches('0');
        if part.is_empty() { whole.to_owned() } else { format!("{whole}.{part}") }
    };
    for places in 0..=18u32 {
        let scaled = num.checked_mul(10u128.pow(places)).ok_or(RANGE)?;
        if scaled % den == 0 {
            return Ok(text(scaled / den, places));
        }
    }
    let mut places = 0u32;
    loop {
        let scaled = num.checked_mul(10u128.checked_pow(places).ok_or(RANGE)?).ok_or(RANGE)?;
        if scaled / den >= 100_000_000_000_000 || places >= 30 {
            let doubled = scaled.checked_mul(2).and_then(|v| v.checked_add(den)).ok_or(RANGE)?;
            return Ok(text(doubled / den.checked_mul(2).ok_or(RANGE)?, places));
        }
        places += 1;
    }
}

/// Read a Microsoft Project file and project it as a SAM project; no writes.
pub fn preview(format: Format, bytes: Vec<u8>, context: ImportContext) -> Result<MspPreview> {
    let project = match format {
        Format::Xml => read::project(&bytes)?,
        Format::Mpx => mpx::project(&bytes)?,
        Format::Sdef => crate::sdef::read(&bytes)?,
    };
    finish(project, format, &bytes, context)
}

pub fn is_xml_origin(doc: &ProjectDocument) -> bool {
    doc.source_xer.as_ref().is_some_and(|source|
        matches!(origin(source), Ok(Some((format, _, _))) if format == Format::Xml.name()))
}

/// The Microsoft Project file a project came from: its format, hash and size.
pub fn origin(source: &sam_domain::workspace::XerSource) -> Result<Option<(String, String, String)>> {
    if !source.bytes.windows(MSP_TABLE.len() + 3).any(|w| w.starts_with(b"%T\t") && &w[3..] == MSP_TABLE.as_bytes()) {
        return Ok(None);
    }
    let xer = XerDocument::parse(source.bytes.clone(), TextEncoding::Utf8)?;
    let Ok(table) = xer.table(MSP_TABLE) else { return Ok(None) };
    let [row] = table.rows.as_slice() else { return Err("The retained Microsoft Project record is damaged".into()) };
    Ok(Some((row[table.field("msp_format")?].clone(), row[table.field("msp_sha256")?].clone(), row[table.field("msp_bytes")?].clone())))
}
/// The XER form of a Microsoft Project XML or MPX project's retained projection: the typed tables without SAM's private ones
/// (SAMMSP, SAMMSPDATA). None for any other source, and for an SDEF project.
pub fn xer_form_of_source(source: &sam_domain::workspace::XerSource) -> Result<Option<sam_domain::workspace::XerSource>> {
    let Some((format, _, _)) = origin(source)? else { return Ok(None) };
    if format == Format::Sdef.name() {
        return Ok(None);
    }
    projection_without_private_tables(source).map(Some)
}
/// The same for a project of any of these formats, SDEF's too: what SAM's own SDEF export reads costs and codes from.
pub fn xer_form_of_any_source(source: &sam_domain::workspace::XerSource) -> Result<Option<sam_domain::workspace::XerSource>> {
    if origin(source)?.is_none() { Ok(None) } else { projection_without_private_tables(source).map(Some) }
}
fn projection_without_private_tables(source: &sam_domain::workspace::XerSource) -> Result<sam_domain::workspace::XerSource> {
    let text = std::str::from_utf8(&source.bytes).map_err(|_| "The retained projection is not UTF-8".to_owned())?;
    let mut kept: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in text.split('\n') {
        let bare = line.trim_end_matches('\r');
        if let Some(name) = bare.strip_prefix("%T\t") {
            skipping = name == MSP_TABLE || name == "SAMMSPDATA";
        }
        if bare == "%E" {
            skipping = false;
        }
        if !skipping && !bare.is_empty() {
            kept.push(bare);
        }
    }
    let bytes = (kept.join("\r\n") + "\r\n").into_bytes();
    Ok(sam_domain::workspace::XerSource { encoding: source.encoding.clone(), sha256: sha256(&bytes), bytes })
}
/// A Microsoft Project-origin project holds a typed projection, not an XER it never had: every XER export refuses it.
pub fn refuse_xer_export(source: &sam_domain::workspace::XerSource) -> Result<()> {
    if let Some((format, _, _)) = origin(source)? {
        if format == Format::Sdef.name() {
            return Err("This project came from an SDEF file, so it has no original XER. Use the SDEF export (workspace export-sdef).".into());
        }
        return Err("This project came from a Microsoft Project file, so it has no original XER. Use the Microsoft Project XML export (workspace export-msp).".into());
    }
    Ok(())
}
