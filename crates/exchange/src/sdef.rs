//! SDEF, the Standard Data Exchange Format (EXCHANGE-009).
//!
//! SAM's own specification, built from the standard SDEF Conversion Guide (the format is a
//! 132-character, fixed-column ASCII file defined by Engineer Regulation ER 1-1-11; the standard
//! guide gives its limits) and from the record layout that the open-source MPXJ reader and writer
//! implement. The standard conversion utilities (XERP330Convert.exe, P330XERConvert.exe) were not run, so
//! nothing here claims parity: behaviour is the end-of-build check.
//!
//! Every record is a four-letter identifier, a space, then fields of fixed length separated by
//! single spaces. Records read: VOLM, PROJ, CLDR, HOLI, ACTV, PRED, PROG (UNIT is counted and not
//! imported). Dates are DDMMMYY with no time, durations are whole working days.
//!
//! The reader fills the neutral Microsoft Project model (`msp_xml::Project`) so the project
//! reaches SAM through the same typed projection, identity and calculation checks as every other
//! non-XER file (`msp_xml::Format::Sdef`). The writer produces a new file from a typed project
//! and refuses, writing nothing, whatever SDEF cannot carry.
use crate::msp_xml::{Calendar, Link, Project, Task};
use crate::xlsx_compat::{Rows, number_of};
use crate::{TextEncoding, XerDocument};
use chrono::{Datelike, NaiveDate};
use sam_domain::{sha256, work_time::SignedHours, workspace::{CalculatedSchedule, ProjectDocument}};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

type Result<T> = std::result::Result<T, String>;

/// Width of a line in an SDEF file.
pub const LINE: usize = 132;
/// SDEF's calendar codes: one character each, so at most these 36.
const CODES: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
/// The working day SDEF files are read with: 8 hours, Monday to Friday (SDEF carries no hours).
const DAY: i64 = 480;
const OPEN: &str = "08:00";
const CLOSE: &str = "17:00";

// ---- reading ----

/// The text of `line` from `offset` for `len` columns, trimmed (a short line reads as blanks).
fn field(line: &str, offset: usize, len: usize) -> String {
    let end = (offset + len).min(line.len());
    if offset >= line.len() { String::new() } else { line[offset..end].trim().to_owned() }
}

/// `19NOV26` to a date. Two-digit years 00 to 49 are 2000 to 2049, 50 to 99 are 1950 to 1999.
fn parse_date(text: &str, what: &str) -> Result<Option<NaiveDate>> {
    if text.is_empty() {
        return Ok(None);
    }
    let bad = || format!("{what} {text:?} is not a date written DDMMMYY (such as 19NOV26)");
    if text.len() != 7 || !text.is_char_boundary(2) || !text.is_char_boundary(5) {
        return Err(bad());
    }
    let day: u32 = text[..2].parse().map_err(|_| bad())?;
    let month = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(&text[2..5])).ok_or_else(bad)? as u32 + 1;
    let yy: i32 = text[5..].parse().map_err(|_| bad())?;
    let year = if yy < 50 { 2000 + yy } else { 1900 + yy };
    NaiveDate::from_ymd_opt(year, month, day).map(Some).ok_or_else(bad)
}
fn at(date: NaiveDate, clock: &str) -> String {
    format!("{} {clock}", date.format("%Y-%m-%d"))
}
fn whole(text: &str, what: &str) -> Result<Option<i64>> {
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<i64>().map(Some).map_err(|_| format!("{what} {text:?} is not a whole number"))
}

struct Prog {
    id: String,
    start: Option<NaiveDate>,
    finish: Option<NaiveDate>,
    remaining: Option<i64>,
}

fn count(p: &mut Project, key: &str) {
    *p.ignored.entry(key.to_owned()).or_insert(0) += 1;
}

/// Read an SDEF file into the neutral project model. Refuses what it cannot keep, naming the line.
pub(crate) fn read(bytes: &[u8]) -> Result<Project> {
    if let Some(words) = sam_domain::file_messages::not_kind_words(bytes, "an SDEF file") {
        return Err(words);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "An SDEF file is ASCII text; this file holds other characters".to_owned())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
    if first.is_empty() {
        return Err("The file is empty. Choose an SDEF file starting with VOLM or PROJ.".into());
    }
    if !matches!(first.get(..4).unwrap_or(first).trim(), "VOLM" | "PROJ" | "CLDR" | "HOLI" | "ACTV" | "PRED" | "PROG" | "UNIT" | "END") {
        return Err("This looks like plain text. Choose an SDEF file starting with VOLM or PROJ.".into());
    }
    let mut p = Project { minutes_per_day: DAY, minutes_per_week: DAY * 5, days_per_month: 20, ..Project::default() };
    let mut calendars: Vec<(char, Calendar)> = vec![];
    let mut tasks: Vec<Task> = vec![];
    let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut preds: Vec<(usize, String, String, char, i64)> = vec![];
    let mut progs: Vec<(usize, Prog)> = vec![];
    let mut cal_of: Vec<Option<char>> = vec![];
    let (mut data_date, mut start, mut proj_seen, mut ended) = (None, None, false, false);
    for (n, raw) in text.lines().enumerate() {
        let n = n + 1;
        if raw.trim().is_empty() {
            continue;
        }
        if ended {
            return Err(format!("Line {n}: content after the END record"));
        }
        if !raw.is_ascii() || raw.contains('\t') {
            return Err(format!("Line {n}: an SDEF line is fixed-column ASCII (no tabs, no other characters)"));
        }
        if raw.len() > LINE {
            return Err(format!("Line {n}: {} characters; an SDEF line is {LINE} at most", raw.len()));
        }
        let id = field(raw, 0, 4);
        let e = |m: String| format!("Line {n} ({id}): {m}");
        match id.as_str() {
            "END" => ended = true,
            "VOLM" => count(&mut p, "VOLM"),
            "PROJ" => {
                if proj_seen {
                    return Err(e("a second PROJ record; SDEF holds one project".into()));
                }
                proj_seen = true;
                data_date = parse_date(&field(raw, 5, 7), "Data Date").map_err(&e)?;
                p.name = field(raw, 18, 48);
                for (key, off, len) in [("PROJ.identifier", 13, 4), ("PROJ.contractor_name", 67, 36), ("PROJ.contract_number", 106, 6)] {
                    if !field(raw, off, len).is_empty() {
                        count(&mut p, key);
                    }
                }
                let precedence = field(raw, 104, 1);
                if !precedence.is_empty() && precedence != "P" {
                    return Err(e(format!("network type {precedence:?}: SAM imports precedence (P) networks, not arrow diagrams")));
                }
                start = parse_date(&field(raw, 113, 7), "Project Start").map_err(&e)?;
                if !field(raw, 121, 7).is_empty() {
                    parse_date(&field(raw, 121, 7), "Project End").map_err(&e)?;
                    count(&mut p, "PROJ.project_end");
                }
            }
            "CLDR" => {
                let code = field(raw, 5, 1);
                let code = code.chars().next().ok_or_else(|| e("a calendar with no code".into()))?;
                if calendars.iter().any(|(c, _)| *c == code) {
                    return Err(e(format!("calendar {code} is defined twice")));
                }
                let flags = field(raw, 7, 7);
                if flags.len() != 7 || !flags.chars().all(|c| c == 'Y' || c == 'N') {
                    return Err(e(format!("workdays {flags:?} must be seven letters Y or N, Sunday first")));
                }
                let shifts = || vec![(OPEN.to_owned(), "12:00".to_owned()), ("13:00".to_owned(), CLOSE.to_owned())];
                let mut days: [Vec<(String, String)>; 7] = Default::default();
                for (d, flag) in flags.chars().enumerate() {
                    if flag == 'Y' {
                        days[d] = shifts();
                    }
                }
                let name = field(raw, 15, 30);
                let uid = calendars.len() as i64 + 1;
                calendars.push((code, Calendar { uid, name: if name.is_empty() { format!("Calendar {code}") } else { name }, days, holidays: vec![], special: vec![], exceptions: vec![] }));
            }
            "HOLI" => {
                let code = field(raw, 5, 1).chars().next().ok_or_else(|| e("a holiday record with no calendar code".into()))?;
                let cal = calendars.iter_mut().find(|(c, _)| *c == code).ok_or_else(|| e(format!("calendar {code} is not defined before its holidays")))?;
                for k in 0..15 {
                    if let Some(d) = parse_date(&field(raw, 7 + 8 * k, 7), "Holiday Date").map_err(&e)? {
                        if !cal.1.holidays.contains(&d) {
                            cal.1.holidays.push(d);
                        }
                    }
                }
            }
            "ACTV" => {
                let aid = field(raw, 5, 10);
                if aid.is_empty() {
                    return Err(e("an activity with no ID".into()));
                }
                if by_id.contains_key(&aid) {
                    return Err(e(format!("the activity ID {aid:?} appears twice")));
                }
                if field(raw, 64, 1) == "Y" {
                    return Err(e(format!("activity {aid} is a hammock (Hammock Code Y); SAM does not import hammock activities")));
                }
                let duration = whole(&field(raw, 47, 3), "Duration").map_err(&e)?.ok_or_else(|| e(format!("activity {aid} has no duration")))?;
                if duration < 0 {
                    return Err(e(format!("activity {aid} has a negative duration")));
                }
                let (ctype, cdate) = (field(raw, 59, 2), parse_date(&field(raw, 51, 7), "Constraint Date").map_err(&e)?);
                let (constraint, constraint_date) = match (ctype.as_str(), cdate) {
                    ("", None) => (0, None),
                    ("ES", Some(d)) => (4, Some(at(d, OPEN))),
                    ("LF", Some(d)) => (7, Some(at(d, CLOSE))),
                    ("ES" | "LF", None) => return Err(e(format!("activity {aid} has a {ctype} constraint with no date"))),
                    ("", Some(_)) => return Err(e(format!("activity {aid} has a constraint date with no type"))),
                    (other, _) => return Err(e(format!("activity {aid}: constraint type {other:?} is not ES (start no earlier than) or LF (finish no later than)"))),
                };
                for (key, off, len) in [
                    ("ACTV.workers_per_day", 66, 3),
                    ("ACTV.responsibility", 70, 4),
                    ("ACTV.area", 75, 4),
                    ("ACTV.mod_or_claim", 80, 6),
                    ("ACTV.bid_item", 87, 6),
                    ("ACTV.phase", 94, 2),
                    ("ACTV.category_of_work", 97, 1),
                    ("ACTV.feature_of_work", 99, 30),
                ] {
                    if !field(raw, off, len).is_empty() {
                        count(&mut p, key);
                    }
                }
                let cal = field(raw, 62, 1).chars().next();
                by_id.insert(aid.clone(), tasks.len());
                cal_of.push(cal);
                let uid = tasks.len() as i64 + 1;
                let name = field(raw, 16, 30);
                tasks.push(Task {
                    uid,
                    id: aid,
                    name: if name.is_empty() { format!("Activity {uid}") } else { name },
                    outline_level: 1,
                    milestone: duration == 0,
                    duration: duration * DAY,
                    constraint,
                    constraint_date,
                    task_type: 1,
..Task::default()
                });
            }
            "PRED" => {
                let (succ, pred) = (field(raw, 5, 10), field(raw, 16, 10));
                let kind = field(raw, 27, 1).chars().next().unwrap_or('C');
                let lag = whole(&field(raw, 29, 4), "Lag").map_err(&e)?.unwrap_or(0);
                preds.push((n, succ, pred, kind, lag));
            }
            "PROG" => {
                let aid = field(raw, 5, 10);
                let prog = Prog {
                    id: aid,
                    start: parse_date(&field(raw, 16, 7), "Actual Start").map_err(&e)?,
                    finish: parse_date(&field(raw, 24, 7), "Actual Finish").map_err(&e)?,
                    remaining: whole(&field(raw, 32, 3), "Remaining Duration").map_err(&e)?,
                };
                for (key, off, len) in [("PROG.activity_cost", 36, 12), ("PROG.cost_to_date", 49, 12), ("PROG.stored_material", 62, 12)] {
                    let v = field(raw, off, len);
                    if !v.is_empty() && v.parse::<f64>().map_or(true, |x| x != 0.0) {
                        count(&mut p, key);
                    }
                }
                for (off, len) in [(75, 7), (83, 7), (91, 7), (99, 7), (109, 3)] {
                    if !field(raw, off, len).is_empty() {
                        count(&mut p, "PROG.calculated_dates_and_float");
                        break;
                    }
                }
                progs.push((n, prog));
            }
            "UNIT" => count(&mut p, "UNIT"),
            other => return Err(format!("Line {n}: the record type {other:?} is not one SAM reads (VOLM, PROJ, CLDR, HOLI, ACTV, PRED, PROG, UNIT)")),
        }
    }
    if !proj_seen {
        return Err("The file has no PROJ record".into());
    }
    if !ended {
        return Err("The SDEF file has no END record and may be cut off. Export the whole file again, including all PRED records.".into());
    }
    if calendars.is_empty() {
        return Err("The file has no CLDR (calendar) record".into());
    }
    if calendars.len() > CODES.len() {
        return Err("More than 36 calendars".into());
    }
    if tasks.is_empty() {
        return Err("The file has no ACTV (activity) record".into());
    }
    let data_date = data_date.ok_or("The PROJ record has no Data Date")?;
    if p.name.is_empty() {
        p.name = "SDEF".into();
    }
    p.start = at(start.unwrap_or(data_date), OPEN);
    p.status = Some(at(data_date, OPEN));
    p.default_calendar = calendars[0].1.uid;
    for (i, cal) in cal_of.iter().enumerate() {
        if let Some(code) = cal {
            let (_, c) = calendars.iter().find(|(k, _)| k == code).ok_or_else(|| format!("Activity {}: calendar {code} is not defined", tasks[i].id))?;
            tasks[i].calendar = Some(c.uid);
        }
    }
    for (n, succ, pred, kind, lag) in preds {
        let (Some(&s), Some(&q)) = (by_id.get(&succ), by_id.get(&pred)) else {
            return Err(format!("Line {n} (PRED): {succ:?} and {pred:?} must both be activities of the file"));
        };
        let kind = match kind {
            'C' => 1,
            'S' => 3,
            'F' => 0,
            other => return Err(format!("Line {n} (PRED): relationship type {other:?} is not C (finish to start), S (start to start) or F (finish to finish)")),
        };
        let uid = tasks[q].uid;
        tasks[s].links.push(Link { uid, kind, lag: lag * DAY, lag_kind: Default::default() });
    }
    for (n, prog) in progs {
        let &i = by_id.get(&prog.id).ok_or_else(|| format!("Line {n} (PROG): {:?} is not an activity of the file", prog.id))?;
        let t = &mut tasks[i];
        if t.actual_start.is_some() || t.actual_finish.is_some() || t.remaining.is_some() {
            return Err(format!("Line {n} (PROG): a second progress record for {}", prog.id));
        }
        t.actual_start = prog.start.map(|d| at(d, OPEN));
        t.actual_finish = prog.finish.map(|d| at(d, CLOSE));
        if t.milestone && t.actual_start.is_none() {
            t.actual_start = prog.finish.map(|d| at(d, OPEN));
        }
        if t.actual_start.is_none() && t.actual_finish.is_some() {
            return Err(format!("Line {n} (PROG): {} has an actual finish and no actual start", prog.id));
        }
        t.remaining = prog.remaining.map(|d| d * DAY);
        if t.actual_start.is_none() && t.remaining.is_some_and(|r| r != t.duration) {
            return Err(format!("Line {n} (PROG): {} has remaining work different from its duration but no actual start", prog.id));
        }
    }
    p.calendars = calendars.into_iter().map(|(_, c)| c).collect();
    p.tasks = tasks;
    p.notes.push("SDEF carries no hours: SAM reads it with an 8-hour day, a Monday-to-Friday style week (the Y/N workdays of each calendar, 08:00 to 12:00 and 13:00 to 17:00 on a working day), a 20-day month, and durations and lags in whole working days. The first CLDR calendar is the project calendar and an activity with no calendar code uses it.".into());
    p.notes.push("SDEF has no milestones: a zero-duration activity is read as a Start Milestone, or a Finish Milestone when its constraint is LF. ES reads as Start On or After (at 08:00) and LF as Finish On or Before (at 17:00). Activities read as Fixed Duration and Units; actual starts at 08:00 and actual finishes at 17:00.".into());
    p.notes.push("Not imported and counted in not_imported: contract and contractor fields, the activity code fields (workers per day, responsibility, area, mod or claim, bid item, phase, category and feature of work), costs, quantities and the calculated dates and float of PROG records (SAM calculates its own).".into());
    Ok(p)
}

// ---- writing ----

/// What an SDEF file was written from and what it could not hold. Every number of something left out is told to the person.
#[derive(Debug, Serialize)]
pub struct SdefExportReport {
    pub profile: &'static str,
    pub sha256: String,
    pub bytes: usize,
    pub activities: usize,
    pub relationships: usize,
    pub calendars: usize,
    pub holidays: usize,
    /// One for every activity.
    pub progress_records: usize,
    /// The activities' costs together, as written: what the contract's items have to add up to.
    pub activity_cost: String,
    pub cost_to_date: String,
    pub stored_material: String,
    /// The activity codes of the standard's structure that the project does not have; their columns are blank.
    pub codes_missing: Vec<&'static str>,
    /// Calendar code written for each SAM calendar, in file order.
    pub calendar_codes: Vec<(String, String)>,
    /// Durations, lags and floats that were not a whole number of the calendar's days and were rounded to the nearest day.
    pub rounded_values: usize,
    pub names_shortened: usize,
    /// Start On and Mandatory Start as ES, Finish On and Mandatory Finish as LF: the nearest SDEF has.
    pub constraints_simplified: usize,
    /// Constraints with no SDEF code, and second constraints.
    pub constraints_left_out: usize,
    /// Expected finish, suspend, resume and external dates. The calculated dates already follow them.
    pub dates_left_out: usize,
    /// Expenses: SDEF's costs are those of the resource assignments.
    pub expenses_left_out: usize,
    pub summaries_left_out: usize,
    /// Calendar days with working hours of their own: SDEF lists whole holidays only.
    pub calendar_days_left_out: usize,
    /// Saved snapshots are separate from the current schedule.
    pub baselines_left_out: usize,
    pub note: &'static str,
}
pub struct SdefExport {
    pub bytes: Vec<u8>,
    pub report: SdefExportReport,
}
impl std::fmt::Debug for SdefExport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.report.fmt(f)
    }
}

pub const PROFILE: &str = "sdef-write-v2";
const NOTE: &str = "Dates are written to the day, durations, lags and float in whole days of each calendar. Not yet tried in a government system: check the first file there before you rely on it.";

/// The activity codes the standard prescribes (guide specification UFGS 01 32 01.00 10, "Standard Activity Coding Dictionary"),
/// with the width of each column. The feature of work is the code's description, the others are the code's value.
const CODE_COLUMNS: [(&str, usize); 8] = [("WRKP", 3), ("RESP", 4), ("AREA", 4), ("MODF", 6), ("BIDI", 6), ("PHAS", 2), ("CATW", 1), ("FOW", 30)];

fn ascii(text: &str, what: &str) -> Result<()> {
    if text.chars().all(|c| (' '..='~').contains(&c)) {
        Ok(())
    } else {
        Err(format!("{what} {text:?} holds a character outside printable ASCII, which an SDEF file cannot carry. Nothing was written."))
    }
}
fn lset(text: &str, width: usize) -> String {
    format!("{:<width$}", text.chars().take(width).collect::<String>())
}
fn rset(text: &str, width: usize) -> String {
    format!("{text:>width$}")
}
fn day(text: &str, what: &str) -> Result<String> {
    let date = text.trim().get(..10).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).ok_or_else(|| format!("The date {text:?} ({what}) is not YYYY-MM-DD. Nothing was written."))?;
    if !(1950..=2049).contains(&date.year()) {
        return Err(format!("The date {text:?} ({what}) is outside 1950 to 2049, the years a two-digit SDEF year can mean. Nothing was written."));
    }
    Ok(format!("{:02}{}{:02}", date.day(), MONTHS[date.month0() as usize], date.year() % 100))
}
fn line(id: &str, body: &str) -> String {
    format!("{:<width$}\r\n", format!("{id} {body}"), width = LINE)
}
fn days(minutes: i64, per_day: i64, rounded: &mut usize) -> i64 {
    if minutes % per_day != 0 {
        *rounded += 1;
    }
    (2 * minutes + per_day).div_euclid(2 * per_day)
}

/// An amount with two decimals, at the right of its twelve columns.
fn money(amount: f64, what: &str) -> Result<String> {
    // Never "-0.00".
    let text = format!("{:.2}", if amount.abs() < 0.005 { 0.0 } else { amount });
    if text.len() > 12 { Err(format!("{what} {text} is longer than SDEF's twelve columns. Nothing was written.")) } else { Ok(rset(&text, 12)) }
}
/// A calculated finish to the day: midnight is the end of the day before.
fn finish_day(text: &str, what: &str) -> Result<String> {
    let text = text.trim();
    let midnight = text.get(11..16) == Some("00:00");
    match text.get(..10).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).and_then(|d| if midnight { d.pred_opt() } else { None }) {
        Some(before) => day(&before.format("%Y-%m-%d").to_string(), what),
        None => day(text, what),
    }
}

/// What the project's XER form says about each activity (by its ID) that SDEF has a column for.
#[derive(Default)]
struct Money {
    cost: f64,
    to_date: f64,
    stored: f64,
}
#[derive(Default)]
struct Extras {
    money: HashMap<String, Money>,
    codes: HashMap<(String, &'static str), String>,
    has: BTreeSet<&'static str>,
    contractor: String,
    contract: String,
    expenses: usize,
}
fn extras(xer: &[u8], project: &str) -> Result<Extras> {
    let doc = match XerDocument::parse(xer.to_vec(), TextEncoding::Utf8) {
        Ok(d) => d,
        Err(_) => XerDocument::parse(xer.to_vec(), TextEncoding::Windows1252)?,
    };
    let mut out = Extras::default();
    let projects = Rows::of(&doc, "PROJECT").each();
    let proj = projects.iter().find(|p| p.get("proj_short_name") == project).or(projects.first()).map_or("", |p| p.get("proj_id"));
    let id_of: HashMap<&str, &str> = Rows::of(&doc, "TASK").each().into_iter().filter(|t| t.get("proj_id") == proj).map(|t| (t.get("task_id"), t.get("task_code"))).collect();
    // Budgeted cost, and actual cost, of the activity's assignments: what the reference's converter writes.
    for a in Rows::of(&doc, "TASKRSRC").each() {
        if let Some(id) = id_of.get(a.get("task_id")) {
            let m = out.money.entry((*id).to_owned()).or_default();
            m.cost += number_of(a.get("target_cost"));
            m.to_date += number_of(a.get("act_reg_cost")) + number_of(a.get("act_ot_cost"));
        }
    }
    out.expenses = Rows::of(&doc, "PROJCOST").each().iter().filter(|c| id_of.contains_key(c.get("task_id"))).count();
    let named = |text: &str, name: &str| text.trim().eq_ignore_ascii_case(name);
    let types: HashMap<&str, &'static str> = Rows::of(&doc, "ACTVTYPE").each().into_iter()
.filter_map(|t| CODE_COLUMNS.iter().find(|(n, _)| named(t.get("actv_code_type"), n)).map(|(n, _)| (t.get("actv_code_type_id"), *n))).collect();
    let values: HashMap<&str, (&str, &str)> = Rows::of(&doc, "ACTVCODE").each().into_iter().map(|v| (v.get("actv_code_id"), (v.get("short_name"), v.get("actv_code_name")))).collect();
    out.has = types.values().copied().collect();
    for t in Rows::of(&doc, "TASKACTV").each() {
        let (Some(id), Some(name), Some((value, description))) = (id_of.get(t.get("task_id")), types.get(t.get("actv_code_type_id")), values.get(t.get("actv_code_id"))) else { continue };
        let text = if *name == "FOW" && !description.trim().is_empty() { description } else { value };
        out.codes.insert(((*id).to_owned(), name), text.trim().to_owned());
    }
    // The three user fields the reference's converter reads: stored material on an activity, the contract and the contractor.
    let fields: HashMap<&str, &str> = Rows::of(&doc, "UDFTYPE").each().into_iter()
.filter_map(|u| {
            let is = |name: &str| named(u.get("udf_type_label"), name) || named(u.get("udf_type_name"), name);
            let kind = match u.get("table_name") {
                "TASK" if is("STMA") => "stored",
                "PROJECT" if is("Contract Number") => "contract",
                "PROJECT" if is("Contractor Name") => "contractor",
                _ => return None,
            };
            Some((u.get("udf_type_id"), kind))
        })
.collect();
    for v in Rows::of(&doc, "UDFVALUE").each() {
        match fields.get(v.get("udf_type_id")).copied() {
            Some("stored") => {
                if let Some(id) = id_of.get(v.get("fk_id")) {
                    out.money.entry((*id).to_owned()).or_default().stored += number_of(v.get("udf_number"));
                }
            }
            Some("contract") if v.get("fk_id") == proj => out.contract = v.get("udf_text").trim().to_owned(),
            Some("contractor") if v.get("fk_id") == proj => out.contractor = v.get("udf_text").trim().to_owned(),
            _ => {}
        }
    }
    Ok(out)
}

/// Write the project as a new SDEF file. Refuses, writing nothing, what SDEF cannot carry. `calculation` is the project's current
/// Schedule (without it the calculated dates and float stay blank) and `xer` its XER form (without it: no costs and no codes).
pub fn export(doc: &ProjectDocument, calculation: Option<&CalculatedSchedule>, xer: Option<&[u8]>) -> Result<SdefExport> {
    let input = &doc.input;
    if !doc.interproject_relationships.is_empty() {
        return Err("Relationships to other projects cannot be written into SDEF. Nothing was written.".into());
    }
    if input.activities.len() > 10_000 {
        return Err("SDEF holds at most 10,000 activities. Nothing was written.".into());
    }
    let extra = xer.map(|x| extras(x, &input.project.id)).transpose()?.unwrap_or_default();
    let results: HashMap<&str, &BTreeMap<String, String>> =
        calculation.iter().flat_map(|c| &c.activities).filter(|r| r.key.project == input.project.id).map(|r| (r.key.activity.as_str(), &r.values)).collect();
    // The primary calendar comes first so a reader's first-calendar default is the project's; then those the activities use.
    let used: BTreeSet<&str> = input.activities.iter().map(|a| a.calendar.as_str()).collect();
    let resolved = input.resolved_calendars().map_err(|e| format!("{}. Nothing was written.", e.trim_end_matches('.')))?;
    let mut ordered: Vec<&sam_domain::schedule::Calendar> = resolved.iter().filter(|c| c.id == input.calendar.id).collect();
    ordered.extend(resolved.iter().filter(|c| c.id != input.calendar.id && used.contains(c.id.as_str())));
    if ordered.len() > CODES.len() {
        return Err(format!("SDEF holds at most {} calendars; this project has {}. Nothing was written.", CODES.len(), ordered.len()));
    }
    let code_of: BTreeMap<&str, char> = ordered.iter().zip(CODES.chars()).map(|(c, k)| (c.id.as_str(), k)).collect();
    let per_day_of: BTreeMap<&str, i64> = ordered.iter().map(|c| (c.id.as_str(), i64::from(c.hours_per_day.minutes()))).collect();
    if per_day_of.values().any(|m| *m <= 0) {
        return Err("A calendar has no hours per day to count SDEF days in. Nothing was written.".into());
    }
    let (mut rounded, mut shortened) = (0usize, 0usize);
    let (mut simplified, mut constraints_left_out, mut dates_left_out, mut summaries, mut odd_days) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut cost, mut to_date, mut stored) = (0f64, 0f64, 0f64);
    let mut out = String::new();
    out.push_str(&line("VOLM", " 1"));
    let name = doc.name.clone();
    ascii(&name, "The project name")?;
    ascii(&input.project.id, "The project ID")?;
    ascii(&extra.contractor, "The contractor name")?;
    ascii(&extra.contract, "The contract number")?;
    shortened += [(name.as_str(), 48), (extra.contractor.as_str(), 36), (extra.contract.as_str(), 6)].iter().filter(|(t, w)| t.chars().count() > *w).count();
    let end = match &input.project.must_finish_by {
        Some(d) => day(d, "the project's finish constraint")?,
        None => String::new(),
    };
    let body = format!(
        "{} {} {} {} {} {} {} {}",
        day(&input.project.data_date, "the data date")?,
        lset(&input.project.id, 4),
        lset(&name, 48),
        lset(&extra.contractor, 36),
        "P",
        lset(&extra.contract, 6),
        lset(&day(&input.project.planned_start, "the planned start")?, 7),
        lset(&end, 7)
);
    out.push_str(&line("PROJ", &body));
    let mut holidays = 0;
    let mut closed = String::new();
    for c in &ordered {
        let code = code_of[c.id.as_str()];
        ascii(&c.id, "A calendar ID")?;
        let flags: String = (1..=7u32)
.map(|d| {
                // SDEF lists Sunday first; SAM's ISO weekdays run Monday 1 to Sunday 7.
                let iso = if d == 1 { 7 } else { d - 1 };
                let works = c.weekday_intervals.get(&iso).map_or_else(|| c.working_weekdays.contains(&iso), |s| !s.is_empty());
                if works { 'Y' } else { 'N' }
            })
.collect();
        out.push_str(&line("CLDR", &format!("{code} {flags} {}", lset(&c.id, 30))));
        let mut sorted: Vec<NaiveDate> = vec![];
        for v in &c.exceptions {
            let o = sam_domain::schedule::DatedCalendarOverride::read(v).map_err(|_| format!("Calendar {}: an exception SAM cannot read. Nothing was written.", c.id))?;
            if !o.work_intervals.is_empty() {
                odd_days += 1;
                continue;
            }
            let date = o.date.get(..10).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).ok_or_else(|| format!("Calendar {}: the exception date {:?} is not YYYY-MM-DD. Nothing was written.", c.id, o.date))?;
            sorted.push(date);
        }
        sorted.sort();
        sorted.dedup();
        for chunk in sorted.chunks(15) {
            let dates: Vec<String> = chunk.iter().map(|d| day(&d.format("%Y-%m-%d").to_string(), "a holiday")).collect::<Result<_>>()?;
            holidays += dates.len();
            closed.push_str(&line("HOLI", &format!("{code} {}", dates.join(" "))));
        }
    }
    // The records stand in the order the standard gives: every calendar, then every holiday.
    out.push_str(&closed);
    // Activities in the project's order; an ID is at most ten characters and is never shortened.
    let mut ids = BTreeSet::new();
    let mut progress = String::new();
    let act: BTreeMap<&str, &sam_domain::schedule::Activity> = input.activities.iter().filter(|a| a.activity_type != "wbs_summary").map(|a| (a.id.as_str(), a)).collect();
    for a in &input.activities {
        let refuse = |why: &str| format!("Activity {}: {why} cannot be written into SDEF. Nothing was written.", a.id);
        // SDEF is flat: a WBS Summary activity has nothing to sum there.
        if a.activity_type == "wbs_summary" {
            summaries += 1;
            continue;
        }
        ascii(&a.id, "An activity ID")?;
        if a.id.is_empty() || a.id.chars().count() > 10 {
            return Err(refuse("an activity ID longer than ten characters (SDEF's limit; SAM does not shorten IDs)"));
        }
        if !ids.insert(a.id.as_str()) {
            return Err(refuse("a repeated activity ID"));
        }
        dates_left_out += [&a.expected_finish, &a.suspend_date, &a.resume_date, &a.external_early_start, &a.external_late_finish].iter().filter(|d| d.is_some()).count();
        let (milestone, hammock) = match a.activity_type.as_str() {
            "task_dependent" | "resource_dependent" => (false, false),
            "start_milestone" | "finish_milestone" => (true, false),
            "level_of_effort" => (false, true),
            other => return Err(refuse(&format!("the activity type {other:?}"))),
        };
        let per_day = *per_day_of.get(a.calendar.as_str()).ok_or_else(|| refuse(&format!("the unknown calendar {}", a.calendar)))?;
        let result = results.get(a.id.as_str()).copied();
        if calculation.is_some() && result.is_none() {
            return Err(refuse("an activity Schedule gave no dates"));
        }
        let given = |key: &str| result.and_then(|r| r.get(key)).map(|v| v.trim()).filter(|v| !v.is_empty());
        let minutes = |key: &str| given(key).map(|v| SignedHours::parse(v).map(|h| i64::from(h.minutes()))).transpose();
        let own = i64::from(a.duration_hours.minutes());
        let completed = a.status == "completed";
        let left = if completed { 0 } else { minutes("remain_drtn_hr_cnt")?.unwrap_or_else(|| a.remaining_duration_hours.map_or(own, |h| i64::from(h.minutes()))) };
        // A Level of Effort activity is as long as Schedule found it.
        let duration = if milestone { 0 } else { days(if hammock { own.max(left) } else { own }, per_day, &mut rounded) };
        let remaining = if milestone { 0 } else { days(left, per_day, &mut rounded) };
        for d in [duration, remaining] {
            if d > 999 {
                return Err(refuse(&format!("a duration of {d} days (SDEF holds at most 999)")));
            }
        }
        let description = doc.activity_names.get(&a.id).cloned().unwrap_or_else(|| a.id.clone());
        ascii(&description, "An activity name")?;
        if description.chars().count() > 30 {
            shortened += 1;
        }
        let (mut cdate, mut ctype) = (String::new(), "");
        for c in &a.constraints {
            let kind = c.get("kind").and_then(|k| k.as_str()).unwrap_or_default();
            let (code, exact) = match kind {
                "sam_start_on_or_after_v1" => ("ES", true),
                "sam_start_on_v1" | "sam_mandatory_start_v1" => ("ES", false),
                "sam_finish_on_or_before_v1" => ("LF", true),
                "sam_finish_on_v1" | "sam_mandatory_finish_v1" => ("LF", false),
                _ => ("", true),
            };
            if code.is_empty() || !ctype.is_empty() {
                constraints_left_out += 1;
                continue;
            }
            let when = c.get("date").and_then(|d| d.as_str()).ok_or_else(|| refuse("a dated constraint without its date"))?;
            (cdate, ctype) = (day(when, "a constraint date")?, code);
            simplified += usize::from(!exact);
        }
        let mut columns = vec![];
        for (name, width) in CODE_COLUMNS {
            let value = extra.codes.get(&(a.id.clone(), name)).map_or("", String::as_str);
            ascii(value, "An activity code")?;
            if value.chars().count() > width {
                if name != "FOW" {
                    return Err(refuse(&format!("the {name} code {value:?} (SDEF holds at most {width} characters)")));
                }
                shortened += 1;
            }
            columns.push(lset(value, width));
        }
        let body = format!(
            "{} {} {} {} {} {} {} {}",
            lset(&a.id, 10),
            lset(&description, 30),
            rset(&duration.to_string(), 3),
            lset(&cdate, 7),
            lset(ctype, 2),
            code_of[a.calendar.as_str()],
            if hammock { "Y" } else { " " },
            columns.join(" ")
);
        out.push_str(&line("ACTV", &body));
        let (started, finished) = match a.status.as_str() {
            "not_started" => (String::new(), String::new()),
            "in_progress" | "completed" => (
                day(a.actual_start.as_deref().ok_or_else(|| refuse("a started activity without an actual start"))?, "an actual start")?,
                a.actual_finish.as_deref().map(|f| day(f, "an actual finish")).transpose()?.unwrap_or_default(),
),
            other => return Err(refuse(&format!("the status {other:?}"))),
        };
        // As the reference's converter writes them: a started activity has no early and late start any more, a completed one no
        // calculated dates and no float.
        let shown = |key: &str, wanted: bool, finish: bool| match given(key).filter(|_| wanted) {
            Some(text) if finish => finish_day(text, "a calculated date"),
            Some(text) => day(text, "a calculated date"),
            None => Ok(String::new()),
        };
        let waiting = a.status == "not_started";
        let (es, ef, ls, lf) = (shown("early_start_date", waiting, false)?, shown("early_end_date", !completed, true)?, shown("late_start_date", waiting, false)?, shown("late_end_date", !completed, true)?);
        let (sign, float) = match minutes("total_float_hr_cnt")?.filter(|_| !completed) {
            // Three columns: more than 999 days of float is 999.
            Some(m) => { let d = days(m, per_day, &mut rounded); (if d < 0 { "-" } else { "+" }, d.abs().min(999).to_string()) }
            None => (" ", String::new()),
        };
        let none = Money::default();
        let m = extra.money.get(&a.id).unwrap_or(&none);
        // Cost to date holds the material that is stored and not yet built in, as in the reference's converter.
        let spent = m.to_date + m.stored;
        let what = format!("The cost of activity {},", a.id);
        progress.push_str(&line("PROG", &format!(
            "{} {} {} {} {} {} {} {} {} {} {} {sign} {}",
            lset(&a.id, 10), lset(&started, 7), lset(&finished, 7), rset(&remaining.to_string(), 3),
            money(m.cost, &what)?, money(spent, &what)?, money(m.stored, &what)?,
            lset(&es, 7), lset(&ef, 7), lset(&ls, 7), lset(&lf, 7), rset(&float, 3)
)));
        // The sums are those of the amounts as written, to the cent.
        let cents = |x: f64| (x * 100.0).round() / 100.0;
        (cost, to_date, stored) = (cost + cents(m.cost), to_date + cents(spent), stored + cents(m.stored));
    }
    let mut relationships = 0;
    for r in &input.relationships {
        let refuse = |why: &str| format!("The relationship {} to {}: {why} cannot be written into SDEF. Nothing was written.", r.predecessor, r.successor);
        let (Some(pred), Some(_)) = (act.get(r.predecessor.as_str()), act.get(r.successor.as_str())) else {
            return Err(refuse("a link to an activity outside the project"));
        };
        let kind = match r.relationship_type.as_str() {
            "FS" => 'C',
            "SS" => 'S',
            "FF" => 'F',
            other => return Err(refuse(&format!("the relationship type {other:?} (SDEF has finish to start, start to start and finish to finish)"))),
        };
        let lag = days(i64::from(r.lag_hours.minutes()), per_day_of[pred.calendar.as_str()], &mut rounded);
        if !(-999..=9999).contains(&lag) {
            return Err(refuse(&format!("a lag of {lag} days")));
        }
        relationships += 1;
        out.push_str(&line("PRED", &format!("{} {} {kind} {}", lset(&r.successor, 10), lset(&r.predecessor, 10), rset(&lag.to_string(), 4))));
    }
    out.push_str(&progress);
    out.push_str(&line("END", ""));
    let bytes = out.into_bytes();
    let report = SdefExportReport {
        profile: PROFILE,
        sha256: sha256(&bytes),
        bytes: bytes.len(),
        activities: ids.len(),
        relationships,
        calendars: ordered.len(),
        holidays,
        progress_records: ids.len(),
        activity_cost: format!("{cost:.2}"),
        cost_to_date: format!("{to_date:.2}"),
        stored_material: format!("{stored:.2}"),
        codes_missing: CODE_COLUMNS.iter().map(|(n, _)| *n).filter(|n| !extra.has.contains(n)).collect(),
        calendar_codes: ordered.iter().map(|c| (code_of[c.id.as_str()].to_string(), c.id.clone())).collect(),
        rounded_values: rounded,
        names_shortened: shortened,
        constraints_simplified: simplified,
        constraints_left_out,
        dates_left_out,
        expenses_left_out: extra.expenses,
        summaries_left_out: summaries,
        calendar_days_left_out: odd_days,
        baselines_left_out: 0,
        note: NOTE,
    };
    Ok(SdefExport { bytes, report })
}
