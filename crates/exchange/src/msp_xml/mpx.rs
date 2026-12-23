//! MPX reader (EXCHANGE-006): the text format Microsoft Project for Windows 4.0 and earlier saved.
//!
//! A file is lines of delimiter-separated fields, the first field a record number. SAM reads the task
//! model (record 60) and tasks (record 70) in the order the model lists them, the resource model (40)
//! and resources (50) the same way, assignments (75: resource ID, units, work, planned work, actual
//! work, …, resource unique ID) under the task before them, default settings (11: hours per day and
//! week), base calendars (20: name and the seven days from Sunday, 0 nonworking, 1 working; 25: a
//! day's up to three shifts; 26: an exception's dates, working flag and shifts) and the project header
//! (30: project, company, manager, calendar, start date, finish date, schedule from, current date).
//! These are the MPX record layouts of Microsoft Project 4.0 as published; the 22.12 release imports and exports
//! MPX (Importing and Exporting Guide v22). The MPX writer is mpx_write.rs.
//!
//! X11: a field model may also come as numeric field codes (record 61 for tasks, 41 for
//! resources), which Microsoft Project writes beside the named model (60, 40) in the user's own language.
//! `TASK_CODES` and `RESOURCE_CODES` hold only the codes the retained samples settle; notes (71 for the task
//! before it, 51 for the resource before it) are read into the neutral model and kept as activity notebook and
//! resource notes. A quoted field may run over several lines; its line breaks are kept as written.
use super::{Assignment, Calendar, LagKind, Link, Project, Resource, Result, SamTypes, Task};
use std::collections::BTreeMap;

fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(text).to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// The file's records, each as its fields. A record ends at a line break outside quotes; a quoted field may hold
/// the separator, doubled quotes and line breaks (kept exactly as written, so a note keeps its lines). Blank lines
/// are skipped.
fn records(text: &str, sep: char) -> Result<Vec<Vec<String>>> {
    let (mut out, mut record, mut cur, mut quoted, mut line) = (vec![], vec![], String::new(), false, 1usize);
    let mut chars = text.chars().peekable();
    let end = |record: &mut Vec<String>, cur: &mut String, out: &mut Vec<Vec<String>>| {
        record.push(std::mem::take(cur));
        let row = std::mem::take(record);
        if !(row.len() == 1 && row[0].trim().is_empty()) {
            out.push(row);
        }
    };
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', true) => quoted = false,
            ('"', false) if cur.is_empty() => quoted = true,
            (c, false) if c == sep => record.push(std::mem::take(&mut cur)),
            ('\r', false) => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                line += 1;
                end(&mut record, &mut cur, &mut out);
            }
            ('\n', false) => {
                line += 1;
                end(&mut record, &mut cur, &mut out);
            }
            (c, _) => {
                if c == '\n' {
                    line += 1;
                }
                cur.push(c);
            }
        }
    }
    if quoted {
        return Err(format!("A quoted field that starts before line {line} is not closed. Nothing was imported."));
    }
    end(&mut record, &mut cur, &mut out);
    Ok(out)
}
fn norm(name: &str) -> String {
    name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}
/// A field name as SAM matches it: letters and digits only, lower case. Microsoft Project names two fields with a
/// percent sign ("% Complete", "% Work Complete"); they read as Percent Complete and Percent Work Complete.
fn field_name(name: &str) -> String {
    match norm(name).as_str() {
        "complete" => "percentcomplete".into(),
        "workcomplete" => "percentworkcomplete".into(),
        other => other.to_owned(),
    }
}

/// Task field codes of a numeric task model (record 61) as SAM's field names. Every pair is settled by the retained
/// 4.0 that carry the named model, record 60, and the numeric one, record 61, column by column; the English and
/// the German sample agree code for code, and no code names two fields). A code outside this list keeps its
/// column, which is reported and not read. Remaining Duration and Unique ID Predecessors have no settled code:
/// SAM reads them from a named model only.
const TASK_CODES: &[(u32, &str)] = &[
    (1, "name"), (2, "wbs"), (3, "outlinelevel"), (4, "text1"), (5, "text2"), (6, "text3"), (7, "text4"), (8, "text5"),
    (9, "text6"), (10, "text7"), (11, "text8"), (12, "text9"), (13, "text10"), (15, "contact"), (20, "work"),
    (21, "baselinework"), (22, "actualwork"), (25, "percentworkcomplete"), (30, "cost"), (31, "baselinecost"),
    (32, "actualcost"), (33, "remainingcost"), (35, "fixedcost"), (36, "cost1"), (37, "cost2"), (38, "cost3"),
    (40, "duration"), (41, "baselineduration"), (44, "percentcomplete"), (46, "duration1"), (47, "duration2"),
    (48, "duration3"), (50, "start"), (51, "finish"), (52, "earlystart"), (53, "earlyfinish"), (54, "latestart"),
    (55, "latefinish"), (56, "baselinestart"), (57, "baselinefinish"), (58, "actualstart"), (59, "actualfinish"),
    (60, "start1"), (61, "finish1"), (62, "start2"), (63, "finish2"), (64, "start3"), (65, "finish3"),
    (68, "constraintdate"), (70, "predecessors"), (80, "fixed"), (81, "milestone"), (82, "critical"), (83, "marked"),
    (84, "rollup"), (90, "id"), (91, "constrainttype"), (92, "delay"), (93, "freeslack"), (94, "totalslack"),
    (95, "priority"), (96, "subprojectfile"), (98, "uniqueid"), (99, "outlinenumber"), (110, "flag1"), (111, "flag2"),
    (112, "flag3"), (113, "flag4"), (114, "flag5"), (115, "flag6"), (116, "flag7"), (117, "flag8"), (118, "flag9"),
    (119, "flag10"), (120, "summary"), (125, "created"), (126, "start4"), (127, "finish4"), (128, "start5"),
    (129, "finish5"), (140, "number1"), (141, "number2"), (142, "number3"), (143, "number4"), (144, "number5"),
    (150, "stop"), (151, "resumenoearlierthan"),
];
/// Resource field codes of a numeric resource model (record 41), settled the same way as `TASK_CODES`.
const RESOURCE_CODES: &[(u32, &str)] = &[
    (1, "name"), (2, "initials"), (3, "group"), (4, "code"), (5, "text1"), (6, "text2"), (7, "text3"), (8, "text4"),
    (9, "text5"), (11, "emailaddress"), (20, "work"), (21, "baselinework"), (22, "actualwork"), (24, "overtimework"),
    (30, "cost"), (31, "baselinecost"), (32, "actualcost"), (40, "id"), (41, "maxunits"), (42, "standardrate"),
    (43, "overtimerate"), (44, "costperuse"), (45, "accrueat"), (49, "uniqueid"),
];

/// One field model as SAM's field names, column by column. `names` is the named model (record 60 or 40) and
/// `codes` the numeric one (61 or 41). With codes, each column is its code's field; where the file also names the
/// columns, both must have the same number of columns and every name SAM knows must be that column's code. A code
/// SAM does not know keeps its column (as `code<n>`), so the columns after it stay aligned, and is listed in
/// `unknown`.
fn field_model(
    what: &str,
    (name_record, code_record): (&str, &str),
    names: Option<Vec<String>>,
    codes: Option<Vec<String>>,
    book: &[(u32, &str)],
    unknown: &mut Vec<u32>,
) -> Result<Option<Vec<String>>> {
    if let Some(n) = names.iter().flatten().find(|n| n.trim().parse::<u32>().is_ok()) {
        return Err(format!(
            "The {what} model (record {name_record}) lists the number {:?} where a field name belongs; numeric field codes belong in record {code_record}. Nothing was imported.",
            n.trim()
));
    }
    let Some(codes) = codes else {
        return Ok(names.map(|n| n.iter().map(|v| field_name(v)).collect()));
    };
    let mut fields = Vec::with_capacity(codes.len());
    for raw in &codes {
        let code: u32 = raw.trim().parse().map_err(|_| {
            format!("The {what} model codes (record {code_record}) hold {raw:?}, which is not a field number. Nothing was imported.")
        })?;
        match book.iter().find(|(c, _)| *c == code) {
            Some((_, field)) => fields.push((*field).to_owned()),
            None => {
                unknown.push(code);
                fields.push(format!("code{code}"));
            }
        }
    }
    if let Some(names) = names {
        if names.len() != fields.len() {
            return Err(format!(
                "The {what} model names {} columns (record {name_record}) but numbers {} (record {code_record}), so the columns cannot be lined up. Nothing was imported.",
                names.len(),
                fields.len()
));
        }
        for (k, (name, field)) in names.iter().zip(&fields).enumerate() {
            let named = field_name(name);
            if named != *field && book.iter().any(|(_, f)| *f == named) {
                return Err(format!(
                    "Column {} of the {what} model is named {:?} (record {name_record}) but numbered as {field} (record {code_record}); the two models disagree. Nothing was imported.",
                    k + 1,
                    name.trim()
));
            }
        }
    }
    Ok(Some(fields))
}

/// A note's text as SAM keeps it. MPX keeps a record on one line; Microsoft Project is understood to write a line
/// break inside a note as the character 0x7F (unverified: the retained samples hold only one-line notes), so each
/// 0x7F reads as a line break. Line breaks inside a quoted field are kept as written.
fn note_text(fields: &[String], sep: char) -> String {
    fields.join(sep.to_string().as_str()).replace('\u{7f}', "\n")
}
fn yes(text: &str) -> bool {
    matches!(norm(text).as_str(), "yes" | "y" | "true" | "1")
}

/// How the file writes numbers, dates and days: its currency (10), default (11) and date (12) records, which come before the rows.
#[derive(Clone, Copy)]
struct Style {
    decimal: char,
    thousands: char,
    /// 0 month first, 1 day first, 2 year first; None when the file does not say.
    order: Option<u8>,
    /// Working minutes in a day and a week.
    day: f64,
    week: f64,
}
const USUAL: Style = Style { decimal: '.', thousands: ',', order: None, day: 480., week: 2400. };
thread_local! {
    static STYLE: std::cell::Cell<Style> = const { std::cell::Cell::new(USUAL) };
}
fn style(change: impl FnOnce(&mut Style)) {
    STYLE.with(|s| {
        let mut style = s.get();
        change(&mut style);
        s.set(style);
    });
}
/// A number in the file's own form: "1.234,5" where the file writes a decimal comma.
fn decimal_number(text: &str) -> Option<f64> {
    let s = STYLE.with(std::cell::Cell::get);
    let plain: String = text.trim().chars().filter(|c| *c != s.thousands || s.thousands == s.decimal).map(|c| if c == s.decimal { '.' } else { c }).collect();
    plain.parse().ok().filter(|v: &f64| v.is_finite())
}

/// A duration or lag, and what it counts: "8h", "1d", "2w", around the clock with an "e" before the unit ("5ed"), or a percent.
fn span(text: &str, what: &str) -> Result<(i64, LagKind)> {
    let s = STYLE.with(std::cell::Cell::get);
    let t = text.trim().trim_end_matches('?');
    let bad = || format!("{what} {text:?} is not a duration such as 8h, 1d, 2w or 30m");
    let split = t.find(|c: char| c.is_alphabetic() || c == '%').ok_or_else(bad)?;
    let value = decimal_number(&t[..split]).ok_or_else(bad)?;
    let unit = t[split..].trim().to_lowercase();
    let (elapsed, unit) = unit.strip_prefix('e').map_or((false, unit.as_str()), |u| (true, u));
    let size = match unit {
        "%" => return Ok((value.round() as i64, if elapsed { LagKind::ElapsedPercent } else { LagKind::Percent })),
        "m" | "min" | "mins" | "minute" | "minutes" => 1.0,
        // German (Stunde, Tag) and French (jour) files write their own letters.
        "h" | "hr" | "hrs" | "hour" | "hours" | "std" | "s" => 60.0,
        "d" | "dy" | "day" | "days" | "t" | "tag" | "tage" | "j" | "jour" | "jours" => if elapsed { 1_440. } else { s.day },
        "w" | "wk" | "wks" | "week" | "weeks" => if elapsed { 10_080. } else { s.week },
        "mo" | "mon" | "mons" | "month" | "months" => if elapsed { 43_200. } else { s.day * 20. },
        _ => return Err(bad()),
    };
    let total = value * size;
    if (total - total.round()).abs() > 1e-6 {
        super::read::rounded();
    }
    Ok((total.round() as i64, if elapsed { LagKind::Elapsed } else { LagKind::Work }))
}
/// The minutes of a duration or an amount of work.
fn minutes(text: &str, what: &str) -> Result<i64> {
    match span(text, what)? {
        (_, LagKind::Percent | LagKind::ElapsedPercent) => Err(format!("{what} {text:?} is a percentage, not a duration")),
        (minutes, _) => Ok(minutes),
    }
}

/// The parts of a date written any of the ways Microsoft Project offers: "14/11/2005 08:00", "Thu 02/12/04 08:00", " 2005
/// 8:00 AM", "Nov 14, '05". The file's own order decides which number is the month, else month first (true in the result).
fn written_date(text: &str) -> Option<(chrono::NaiveDateTime, bool)> {
    let order = STYLE.with(std::cell::Cell::get).order;
    let (mut day_words, mut time, mut half) = (Vec::new(), None, None);
    for word in text.split_whitespace() {
        let upper = word.trim_matches(',').to_uppercase();
        let (clock, tail) = upper.strip_suffix("AM").map(|c| (c, Some(false))).or_else(|| upper.strip_suffix("PM").map(|c| (c, Some(true)))).unwrap_or((upper.as_str(), None));
        if tail.is_some() && (clock.is_empty() || clock.contains(':')) {
            half = tail;
        }
        if clock.contains(':') {
            time = chrono::NaiveTime::parse_from_str(clock, "%H:%M").or_else(|_| chrono::NaiveTime::parse_from_str(clock, "%H:%M:%S")).ok();
            time?;
        } else if !clock.is_empty() && !(tail.is_some() && clock.is_empty()) {
            day_words.push(upper.clone());
        }
    }
    let time = match (time, half) {
        (Some(t), Some(pm)) => { use chrono::Timelike; t.with_hour(t.hour() % 12 + if pm { 12 } else { 0 })? }
        (t, _) => t.unwrap_or_default(),
    };
    const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    let (mut numbers, mut month) = (Vec::new(), None);
    for part in day_words.iter().flat_map(|w| w.split(['/', '.', '-', ','])).map(|p| p.trim_matches('\'')).filter(|p| !p.is_empty()) {
        if let Ok(n) = part.parse::<u32>() {
            numbers.push((n, part.len()));
        } else if let Some(m) = part.get(..3).and_then(|p| MONTHS.iter().position(|m| *m == p)) {
            month = Some(m as u32 + 1);
        }
        // Any other word is the name of the weekday.
    }
    let mut assumed = false;
    let ((year, digits), month, day) = match (month, numbers.as_slice()) {
        (Some(m), [d, y]) if d.1 <= 2 => (*y, m, d.0),
        (Some(m), [y, d]) => (*y, m, d.0),
        (None, [y, m, d]) if y.1 == 4 || order == Some(2) => (*y, m.0, d.0),
        (None, [a, b, y]) => match order {
            Some(1) => (*y, b.0, a.0),
            Some(_) => (*y, a.0, b.0),
            None if a.0 > 12 => (*y, b.0, a.0),
            None => { assumed = true; (*y, a.0, b.0) }
        },
        _ => return None,
    };
    let year = if digits <= 2 { if year < 80 { 2000 + year } else { 1900 + year } } else { year };
    Some((chrono::NaiveDate::from_ymd_opt(year as i32, month, day)?.and_time(time), assumed))
}

/// `(date text as SAM keeps it, true when it was read month first without the file saying so)`
fn date(text: &str, what: &str) -> Result<Option<(String, bool)>> {
    let t = text.trim();
    // "NV" is a German file's "NA".
    if t.is_empty() || t.eq_ignore_ascii_case("na") || t.eq_ignore_ascii_case("nv") {
        return Ok(None);
    }
    use chrono::NaiveDateTime;
    for f in ["%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(v) = NaiveDateTime::parse_from_str(t, f) {
            return Ok(Some((v.format("%Y-%m-%d %H:%M").to_string(), false)));
        }
    }
    match written_date(t) {
        Some((at, assumed)) => Ok(Some((at.format("%Y-%m-%d %H:%M").to_string(), assumed))),
        None => Err(format!("{what} {text:?} is not a date SAM can read (such as 2026-11-14 08:00, 11/14/2026 08:00 or 14 November 2026)")),
    }
}

fn constraint(text: &str, what: &str) -> Result<u32> {
    let n = norm(text);
    if n.is_empty() {
        return Ok(0);
    }
    if let Ok(v) = n.parse::<u32>() {
        return if v <= 7 { Ok(v) } else { Err(format!("{what} {text:?} is not a constraint type")) };
    }
    Ok(match n.as_str() {
        "asapasap" | "assoonaspossible" | "asap" => 0,
        "alap" | "aslateaspossible" => 1,
        "musstartson" | "muststarton" | "mso" => 2,
        "mustfinishon" | "mfo" => 3,
        "startnoearlierthan" | "snet" => 4,
        "startnolaterthan" | "snlt" => 5,
        "finishnoearlierthan" | "fnet" => 6,
        "finishnolaterthan" | "fnlt" => 7,
        _ => return Err(format!("{what} {text:?} is not a constraint type")),
    })
}

/// "2FS+1d,3SS-2h": task numbers, a link type (default FS) and a signed lag.
fn predecessors(text: &str, what: &str) -> Result<Vec<(String, u32, i64, LagKind)>> {
    let mut out = vec![];
    for item in text.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()) {
        let digits = item.chars().take_while(char::is_ascii_digit).count();
        let (id, rest) = item.split_at(digits);
        if id.is_empty() {
            return Err(format!("{what} {item:?} does not start with a task number"));
        }
        let kind = rest.get(..2).map(str::to_ascii_uppercase);
        let (kind, rest) = match kind.as_deref() {
            Some("FF") => (0, &rest[2..]),
            Some("FS") => (1, &rest[2..]),
            Some("SF") => (2, &rest[2..]),
            Some("SS") => (3, &rest[2..]),
            _ => (1, rest),
        };
        let rest = rest.trim();
        let lag = match rest.chars().next() {
            None => (0, LagKind::Work),
            Some(sign @ ('+' | '-')) => {
                let (m, kind) = span(&rest[1..], &format!("{what} lag"))?;
                (if sign == '-' { -m } else { m }, kind)
            }
            Some(_) => return Err(format!("{what} {item:?} has text after the link type that is not a +/- lag")),
        };
        out.push((id.to_owned(), kind, lag.0, lag.1));
    }
    Ok(out)
}

/// Whose note a 71 or 51 record is: the task (70) or resource (50) row before it. A model, header, settings or
/// calendar record in between ends that ownership, so a note there has no owner and is refused.
#[derive(Clone, Copy)]
enum Owner {
    None,
    Task(usize),
    Resource(usize),
}

pub(crate) fn project(bytes: &[u8]) -> Result<Project> {
    if crate::xml::is_mpp(bytes) {
        return Err(crate::xml::mpp_message());
    }
    let text = decode(bytes);
    let first = text.lines().find(|l| !l.trim().is_empty()).ok_or("The MPX file is empty")?;
    if !first.starts_with("MPX") {
        return Err("The file does not start with MPX; it is not an MPX file".into());
    }
    let sep = first.chars().nth(3).ok_or("The MPX header line has no field separator")?;
    // A file SAM wrote ("MPX,SAM Scheduler,...") keeps the Activity ID in Text1, the activity's own calendar in Text2 and
    // its types in Text3 (Microsoft Project's MPX has no field for them); a file from elsewhere keeps its own Text fields.
    let by_sam = first.get(3 + sep.len_utf8()..).and_then(|rest| rest.split(sep).next()).map(str::trim) == Some("SAM Scheduler");
    let mut p = Project { name: "MPX project".into(), days_per_month: 20, minutes_per_day: 480, minutes_per_week: 2400, default_calendar: 1, ..Project::default() };
    // The named (60, 40) and numeric (61, 41) field models; `model` below lines them up.
    let (mut task_names, mut task_codes, mut resource_names, mut resource_codes): (Option<Vec<String>>, Option<Vec<String>>, Option<Vec<String>>, Option<Vec<String>>) = (None, None, None, None);
    let mut rows: Vec<Vec<String>> = vec![];
    let mut month_first = false;
    let mut resource_rows: Vec<Vec<String>> = vec![];
    // Notes (71, 51), by the row index of their task or resource.
    let mut task_notes: BTreeMap<usize, String> = BTreeMap::new();
    let mut resource_notes: BTreeMap<usize, String> = BTreeMap::new();
    let mut owner = Owner::None;
    // (row index of the task it follows, fields)
    let mut assignment_rows: Vec<(usize, Vec<String>)> = vec![];
    // (name, seven day flags, per-day shifts, holidays, special days)
    type DayShifts = Vec<(String, String)>;
    let mut calendars: Vec<(String, [String; 7], [Option<DayShifts>; 7], Vec<chrono::NaiveDate>, Vec<(chrono::NaiveDate, DayShifts)>)> = vec![];
    let mut header: Option<Vec<String>> = None;
    let clock = |t: &str, what: &str| -> Result<Option<String>> {
        let t = t.trim();
        if t.is_empty() {
            return Ok(None);
        }
        let parsed = chrono::NaiveTime::parse_from_str(t, "%H:%M")
.or_else(|_| chrono::NaiveTime::parse_from_str(&t.to_ascii_uppercase(), "%I:%M %p"))
.or_else(|_| chrono::NaiveTime::parse_from_str(&t.to_ascii_uppercase(), "%I:%M%p"))
.map_err(|_| format!("{what} {t:?} is not a time such as 08:00"))?;
        Ok(Some(parsed.format("%H:%M").to_string()))
    };
    let shifts_of = |f: &[String], from: usize, what: &str| -> Result<DayShifts> {
        let mut out = vec![];
        for k in 0..3 {
            let (a, b) = (f.get(from + 2 * k).cloned().unwrap_or_default(), f.get(from + 2 * k + 1).cloned().unwrap_or_default());
            if let (Some(s), Some(e)) = (clock(&a, what)?, clock(&b, what)?) {
                // A shift to 00:00 runs to midnight; one that does not run forward is left out.
                let e = super::read::shift_end(e);
                if e > s {
                    out.push((s, e));
                }
            }
        }
        Ok(out)
    };
    // A model given twice leaves the rows' columns ambiguous.
    let once = |slot: &mut Option<Vec<String>>, f: &[String], what: &str| -> Result<()> {
        if slot.replace(f[1..].to_vec()).is_some() {
            return Err(format!("The file holds a second {what}; SAM cannot tell which one the rows follow. Nothing was imported."));
        }
        Ok(())
    };
    STYLE.with(|s| s.set(USUAL));
    for f in records(&text, sep)?.into_iter().skip(1) {
        let number = f[0].trim().to_owned();
        // The records that belong to the task or resource before them keep it as a note's owner: a task's notes,
        // recurrence, costs, assignments and workgroup (71 to 76), a resource's notes and calendar (51, 55 to 57).
        let keeps_owner = matches!(number.as_str(), "50" | "51" | "55" | "56" | "57" | "70" | "71" | "72" | "73" | "75" | "76");
        match number.as_str() {
            "40" => once(&mut resource_names, &f, "resource model (record 40)")?,
            "41" => once(&mut resource_codes, &f, "numeric resource model (record 41)")?,
            "60" => once(&mut task_names, &f, "task model (record 60)")?,
            "61" => once(&mut task_codes, &f, "numeric task model (record 61)")?,
            "50" => {
                resource_rows.push(f[1..].to_vec());
                owner = Owner::Resource(resource_rows.len() - 1);
            }
            "51" => {
                let Owner::Resource(r) = owner else {
                    return Err("A resource note (record 51) does not follow a resource (record 50), so whose note it is is unknown. Nothing was imported.".into());
                };
                if resource_notes.insert(r, note_text(&f[1..], sep)).is_some() {
                    return Err(format!("Resource row {} has two notes (record 51); SAM cannot tell whether they are one note or two. Nothing was imported.", r + 1));
                }
            }
            "71" => {
                let Owner::Task(t) = owner else {
                    return Err("A task note (record 71) does not follow a task (record 70), so whose note it is is unknown. Nothing was imported.".into());
                };
                if task_notes.insert(t, note_text(&f[1..], sep)).is_some() {
                    return Err(format!("Task row {} has two notes (record 71); SAM cannot tell whether they are one note or two. Nothing was imported.", t + 1));
                }
            }
            "75" => {
                let task = rows.len().checked_sub(1).ok_or("An assignment (record 75) comes before any task")?;
                assignment_rows.push((task, f[1..].to_vec()));
            }
            // Currency settings: symbol, its position, digits, the thousands and the decimal separator.
            "10" => {
                let one = |i: usize| f.get(i).and_then(|v| v.trim().chars().next());
                if let Some(d) = one(5) {
                    style(|s| {
                        s.decimal = d;
                        s.thousands = one(4).unwrap_or(if d == ',' { '.' } else { ',' });
                    });
                }
            }
            // Date settings: the order of day, month and year first.
            "12" => style(|s| s.order = f.get(1).and_then(|v| v.trim().parse().ok()).filter(|o| *o <= 2)),
            "11" => {
                // Default settings: duration units, duration is fixed, work units, hours per day, hours per week, …
                let hours = |i: usize, what: &str| -> Result<Option<i64>> {
                    match f.get(i).map(|v| v.trim()).filter(|v| !v.is_empty()) {
                        None => Ok(None),
                        Some(v) => {
                            let h = decimal_number(v).ok_or_else(|| format!("Default settings: {what} {v:?} is not a number"))?;
                            if h <= 0.0 || (h * 60.0 - (h * 60.0).round()).abs() > 1e-6 {
                                return Err(format!("Default settings: {what} {v:?} is not a positive whole number of minutes"));
                            }
                            Ok(Some((h * 60.0).round() as i64))
                        }
                    }
                };
                if let Some(m) = hours(4, "hours per day")? {
                    p.minutes_per_day = m;
                    style(|s| s.day = m as f64);
                }
                if let Some(m) = hours(5, "hours per week")? {
                    p.minutes_per_week = m;
                    style(|s| s.week = m as f64);
                }
            }
            "20" => {
                let name = f.get(1).cloned().unwrap_or_default();
                let mut days: [String; 7] = Default::default();
                for (d, slot) in days.iter_mut().enumerate() {
                    *slot = f.get(2 + d).map(|v| v.trim().to_owned()).unwrap_or_default();
                }
                calendars.push((name, days, Default::default(), vec![], vec![]));
            }
            "25" => {
                let cal = calendars.last_mut().ok_or("Calendar hours (record 25) come before any base calendar (record 20)")?;
                let day: usize = f.get(1).and_then(|v| v.trim().parse().ok()).filter(|d| (1..=7).contains(d)).ok_or_else(|| format!("Calendar {}: hours name day {:?}, not 1 (Sunday) to 7", cal.0, f.get(1)))?;
                cal.2[day - 1] = Some(shifts_of(&f, 2, &format!("Calendar {} hours", cal.0))?);
            }
            "26" => {
                let name = calendars.last().map(|c| c.0.clone()).ok_or("A calendar exception (record 26) comes before any base calendar (record 20)")?;
                let what = format!("Calendar {name} exception");
                let day = |i: usize| -> Result<chrono::NaiveDate> {
                    let t = f.get(i).cloned().unwrap_or_default();
                    let d = date(&t, &what)?.ok_or_else(|| format!("{what}: no date"))?.0;
                    chrono::NaiveDate::parse_from_str(&d[..10], "%Y-%m-%d").map_err(|_| format!("{what}: date {t:?}"))
                };
                let (from, to) = (day(1)?, day(2).or_else(|_| day(1))?);
                if to < from || (to - from).num_days() > 3660 {
                    return Err(format!("{what}: from {from} to {to} is not a period SAM keeps"));
                }
                let working = yes(f.get(3).map(String::as_str).unwrap_or("0"));
                let shifts = if working { shifts_of(&f, 4, &what)? } else { vec![] };
                let shifts = if working && shifts.is_empty() { vec![("08:00".to_owned(), "12:00".to_owned()), ("13:00".to_owned(), "17:00".to_owned())] } else { shifts };
                let cal = calendars.last_mut().expect("checked above");
                let mut at = from;
                while at <= to {
                    if working { cal.4.push((at, shifts.clone())); } else { cal.3.push(at); }
                    at = at.succ_opt().ok_or_else(|| format!("{what}: date out of range"))?;
                }
            }
            "30" => header = Some(f[1..].to_vec()),
            // A recurring task comes in as the file lists it; only its pattern has no place in SAM.
            "72" => *p.ignored.entry("the pattern of a recurring task (record 72)".into()).or_default() += 1,
            "70" => {
                rows.push(f[1..].to_vec());
                owner = Owner::Task(rows.len() - 1);
            }
            other => *p.ignored.entry(format!("record {other}")).or_default() += 1,
        }
        if !keeps_owner {
            owner = Owner::None;
        }
    }
    if rows.is_empty() {
        return Err("The file holds no tasks (record 70), so there is nothing to import.".into());
    }
    let (mut unknown_task_codes, mut unknown_resource_codes) = (vec![], vec![]);
    let model = field_model("task", ("60", "61"), task_names, task_codes, TASK_CODES, &mut unknown_task_codes)?
.ok_or("The file has no task model (record 60 or 61)")?;
    let resource_model = field_model("resource", ("40", "41"), resource_names, resource_codes, RESOURCE_CODES, &mut unknown_resource_codes)?;
    for (what, codes) in [("task", &unknown_task_codes), ("resource", &unknown_resource_codes)] {
        if !codes.is_empty() {
            let list = codes.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
            p.notes.push(format!("The {what} model uses field codes SAM does not know ({list}). Their columns are kept in line and not read; any values in them are listed as not imported."));
        }
    }
    // A column read from neither list: by its field name, or by its code when SAM does not know the code.
    let label = |what: &str, name: &str, unknown: &[u32]| -> String {
        match name.strip_prefix("code").and_then(|c| c.parse::<u32>().ok()).filter(|c| unknown.contains(c)) {
            Some(code) => format!("{what} field code {code} (not a code SAM knows)"),
            None => format!("{what} field {name}"),
        }
    };
    let col: BTreeMap<&str, usize> = model.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let get = |row: &[String], name: &str| -> String { col.get(name).and_then(|&i| row.get(i)).map(|v| v.trim().to_owned()).unwrap_or_default() };
    if !col.contains_key("name") {
        return Err("The task model has no Name field".into());
    }
    for (n, name) in model.iter().enumerate() {
        const READ: &[&str] = &["id", "uniqueid", "name", "outlinelevel", "duration", "remainingduration", "start", "actualstart", "actualfinish", "percentcomplete", "predecessors", "uniqueidpredecessors", "constrainttype", "constraintdate", "milestone", "summary", "wbs", "outlinenumber"];
        let filled = rows.iter().filter(|r| r.get(n).is_some_and(|v| !v.trim().is_empty())).count();
        let sam_text = by_sam && matches!(name.as_str(), "text1" | "text2" | "text3");
        if !READ.contains(&name.as_str()) && !sam_text && filled > 0 {
            *p.ignored.entry(label("task", name.as_str(), unknown_task_codes.as_slice())).or_default() += filled;
        }
    }
    let mut starts = vec![];
    let mut read_date = |text: String, what: &str| -> Result<Option<String>> {
        Ok(date(&text, what)?.map(|(d, m)| {
            month_first |= m;
            d
        }))
    };
    let mut tasks: Vec<Task> = vec![];
    let mut ids: BTreeMap<String, i64> = BTreeMap::new();
    for (n, row) in rows.iter().enumerate() {
        let seq = (n + 1) as i64;
        let id_text = get(row, "id");
        let uid: i64 = match get(row, "uniqueid") {
            u if !u.is_empty() => u.parse().map_err(|_| format!("Task row {seq}: Unique ID {u:?} is not a whole number"))?,
            _ => id_text.parse().unwrap_or(seq),
        };
        let what = format!("Task {uid}");
        let mut t = Task { uid, id: if id_text.is_empty() { uid.to_string() } else { id_text.clone() }, name: get(row, "name"), outline_level: 1, task_type: 0, ..Task::default() };
        if let Some(v) = Some(get(row, "outlinelevel")).filter(|v| !v.is_empty()) {
            t.outline_level = v.parse().map_err(|_| format!("{what}: Outline Level {v:?} is not a whole number"))?;
        }
        if by_sam {
            if let Some(code) = Some(get(row, "text1")).filter(|v| !v.is_empty()) {
                t.id = code;
            }
            t.sam = Some(get(row, "text3")).filter(|v| !v.is_empty()).map(|v| SamTypes::parse(&v));
        }
        t.milestone = yes(&get(row, "milestone"));
        t.summary = yes(&get(row, "summary"));
        t.wbs = { let w = get(row, "wbs"); if w.is_empty() { get(row, "outlinenumber") } else { w } };
        (t.duration, t.elapsed) = match get(row, "duration") { d if d.is_empty() => (0, false), d => { let (m, kind) = span(&d, &format!("{what} Duration"))?; (m, kind == LagKind::Elapsed) } };
        t.remaining = Some(get(row, "remainingduration")).filter(|d| !d.is_empty()).map(|d| minutes(&d, &format!("{what} Remaining Duration"))).transpose()?;
        t.actual_start = read_date(get(row, "actualstart"), &format!("{what} Actual Start"))?;
        t.actual_finish = read_date(get(row, "actualfinish"), &format!("{what} Actual Finish"))?;
        if let Some(s) = read_date(get(row, "start"), &format!("{what} Start"))? {
            t.file_start = Some(s.clone());
            starts.push(s);
        }
        t.file_finish = read_date(get(row, "finish"), &format!("{what} Finish")).ok().flatten();
        t.percent = match get(row, "percentcomplete").trim_end_matches('%') { v if v.is_empty() => 0, v => decimal_number(v).ok_or(()).map_err(|()| format!("{what}: Percent Complete {v:?} is not a number"))?.round() as u32 };
        t.constraint = constraint(&get(row, "constrainttype"), &format!("{what} Constraint Type"))?;
        t.constraint_date = read_date(get(row, "constraintdate"), &format!("{what} Constraint Date"))?;
        if let Some(s) = &t.constraint_date {
            starts.push(s.clone());
        }
        // The task's note (record 71), kept exactly; an empty note is no note.
        t.notes = task_notes.remove(&n).filter(|v| !v.trim().is_empty());
        if ids.insert(id_text.clone(), uid).is_some() && !id_text.is_empty() {
            return Err(format!("Task row {seq}: the ID {id_text:?} is repeated"));
        }
        tasks.push(t);
    }
    // Links: by Unique ID when the model has that column, else by task ID.
    let by_uid = col.contains_key("uniqueidpredecessors");
    let known: BTreeMap<String, i64> = tasks.iter().map(|t| (t.uid.to_string(), t.uid)).collect();
    for (t, row) in tasks.iter_mut().zip(&rows) {
        let text = get(row, if by_uid { "uniqueidpredecessors" } else { "predecessors" });
        for (target, kind, lag, lag_kind) in predecessors(&text, &format!("Task {} predecessors", t.uid))? {
            let uid = if by_uid { known.get(&target).copied() } else { ids.get(&target).copied() }
.ok_or_else(|| format!("Task {}: predecessor {target} is not a task of the file. The file may be cut off before that task, or the link may be wrong; export it again from Microsoft Project", t.uid))?;
            t.links.push(Link { uid, kind, lag, lag_kind });
        }
    }
    // A task is a summary when the file says so, or when the next task is indented under it.
    if !col.contains_key("summary") {
        let levels: Vec<u32> = tasks.iter().map(|t| t.outline_level).collect();
        for (i, t) in tasks.iter_mut().enumerate() {
            t.summary = levels.get(i + 1).is_some_and(|next| *next > t.outline_level);
        }
    }
    // Project header (30): project name, company, manager, calendar, start date, finish date, schedule from, current date.
    let mut header_calendar = None;
    if let Some(h) = &header {
        let field = |i: usize| h.get(i).map(|v| v.trim().to_owned()).unwrap_or_default();
        if !field(0).is_empty() {
            p.name = field(0);
        }
        // SAM writes the project's ID into the header's Comments field (the ninth).
        if by_sam {
            p.id = field(8).strip_prefix("SAM project ID: ").map(|id| id.trim().to_owned()).filter(|id| !id.is_empty());
        }
        header_calendar = Some(field(3)).filter(|v| !v.is_empty());
        if let Some(s) = read_date(field(4), "Project header Start Date")? {
            starts.push(s);
        }
        if field(6) == "1" {
            return Err("The project is scheduled from its finish date, which SAM does not import. Nothing was imported.".into());
        }
        p.status = read_date(field(7), "Project header Current Date")?;
    }
    starts.sort();
    p.start = match header.as_ref().and_then(|h| h.get(4)).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
        Some(v) => read_date(v, "Project header Start Date")?.ok_or("The project header's Start Date is empty")?,
        None => starts.into_iter().next().ok_or("The file gives no date to start the project from: add the Start column to the task model or a project header")?,
    };
    let standard = || vec![("08:00".to_owned(), "12:00".to_owned()), ("13:00".to_owned(), "17:00".to_owned())];
    if calendars.is_empty() {
        p.calendars.push(Calendar { uid: 1, name: "Standard".into(), days: [vec![], standard(), standard(), standard(), standard(), standard(), vec![]], holidays: vec![], special: vec![], exceptions: vec![] });
        p.notes.push("The file holds no base calendar: SAM uses a Standard calendar (Monday to Friday, 08:00 to 12:00 and 13:00 to 17:00).".into());
    } else {
        for (n, (name, flags, hours, holidays, special)) in calendars.into_iter().enumerate() {
            let mut days: [Vec<(String, String)>; 7] = Default::default();
            for d in 0..7 {
                let working = match flags[d].as_str() {
                    "0" => false,
                    "1" => true,
                    // 2 (default) and blank: Microsoft Project's default week, Monday to Friday.
                    _ => (1..=5).contains(&d),
                };
                if working {
                    days[d] = hours[d].clone().filter(|s| !s.is_empty()).unwrap_or_else(standard);
                }
            }
            let uid = n as i64 + 1;
            if header_calendar.as_deref() == Some(name.as_str()) {
                p.default_calendar = uid;
            }
            p.calendars.push(Calendar { uid, name: if name.is_empty() { format!("Calendar {uid}") } else { name }, days, holidays, special, exceptions: vec![] });
        }
    }
    // The activity's own calendar (SAM's Text2), by the name the file's calendar records give it.
    if by_sam {
        let uid_of: BTreeMap<String, i64> = p.calendars.iter().map(|c| (c.name.clone(), c.uid)).collect();
        for (t, row) in tasks.iter_mut().zip(&rows) {
            let named = get(row, "text2");
            match uid_of.get(&named) {
                Some(uid) => t.calendar = Some(*uid),
                None if !named.is_empty() => p.notes.push(format!("Activity {}: its calendar {named:?} (Text2) is no calendar of the file, so it uses the project calendar.", t.id)),
                None => {}
            }
        }
    }
    // Resources (40, 50) and assignments (75).
    if !resource_rows.is_empty() {
        let rmodel = resource_model.ok_or("The file holds resources (record 50) but no resource model (record 40 or 41)")?;
        let rcol: BTreeMap<&str, usize> = rmodel.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
        let rget = |row: &[String], name: &str| -> String { rcol.get(name).and_then(|&i| row.get(i)).map(|v| v.trim().to_owned()).unwrap_or_default() };
        for (n, name) in rmodel.iter().enumerate() {
            const READ: &[&str] = &["id", "uniqueid", "name", "maxunits", "standardrate"];
            let filled = resource_rows.iter().filter(|r| r.get(n).is_some_and(|v| !v.trim().is_empty())).count();
            if !READ.contains(&name.as_str()) && filled > 0 {
                *p.ignored.entry(label("resource", name.as_str(), unknown_resource_codes.as_slice())).or_default() += filled;
            }
        }
        let money = |t: &str| -> String {
            let digits: String = t.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
            decimal_number(&digits).map(|v| v.to_string()).unwrap_or_default()
        };
        let mut by_id: BTreeMap<String, i64> = BTreeMap::new();
        for (n, row) in resource_rows.iter().enumerate() {
            let seq = (n + 1) as i64;
            let id = rget(row, "id");
            let uid: i64 = match rget(row, "uniqueid") {
                u if !u.is_empty() => u.parse().map_err(|_| format!("Resource row {seq}: Unique ID {u:?} is not a whole number"))?,
                _ => id.parse().unwrap_or(seq),
            };
            let max_units = Some(rget(row, "maxunits")).filter(|v| !v.is_empty()).map(|v| {
                let pct = decimal_number(v.trim_end_matches('%')).unwrap_or(100.0);
                format!("{}", pct / 100.0)
            });
            let rate = Some(money(&rget(row, "standardrate"))).filter(|v| !v.is_empty());
            let notes = resource_notes.remove(&n).filter(|v| !v.trim().is_empty());
            p.resources.push(Resource { uid, name: rget(row, "name"), kind: 1, max_units, rate, calendar: None, rates: None, notes });
            by_id.insert(if id.is_empty() { uid.to_string() } else { id }, uid);
        }
        for (task_row, f) in &assignment_rows {
            let task = tasks.get(*task_row).ok_or("An assignment follows no task")?;
            let field = |i: usize| f.get(i).map(|v| v.trim().to_owned()).unwrap_or_default();
            let resource_uid = match field(12) {
                u if !u.is_empty() => u.parse().map_err(|_| format!("Task {}: assignment resource unique ID {u:?} is not a whole number", task.uid))?,
                _ => *by_id.get(&field(0)).ok_or_else(|| format!("Task {}: the assignment names resource {:?}, not a resource of the file", task.uid, field(0)))?,
            };
            let work = |i: usize, what: &str| -> Result<Option<i64>> {
                match field(i) {
                    v if v.is_empty() => Ok(None),
                    v => minutes(&v, &format!("Task {} assignment {what}", task.uid)).map(Some),
                }
            };
            let w = work(1 + 1, "Work")?.unwrap_or(0);
            let actual = work(4, "Actual Work")?;
            // Units are a percentage of the resource ("50%"); 1 is 100%.
            let units = decimal_number(field(1).trim_end_matches('%')).filter(|v| v.is_finite() && *v > 0.0).map(|v| format!("{}", v / 100.0));
            if !field(1).is_empty() && units.is_none() {
                p.notes.push(format!("Task {} ({}): the assignment Units {:?} are not a percentage above 0, so its Units/Time was worked out from the work over the duration.", task.uid, if task.id.is_empty() { task.name.as_str() } else { task.id.as_str() }, field(1)));
            }
            p.assignments.push(Assignment { task_uid: task.uid, resource_uid, work: w, remaining: None, actual, units, ..Assignment::default() });
        }
    } else if !assignment_rows.is_empty() {
        return Err("The file holds assignments (record 75) but no resources (record 50)".into());
    }
    p.tasks = tasks;
    super::read::rounding_note(&mut p);
    let (task_notes, resource_notes) = (p.tasks.iter().filter(|t| t.notes.is_some()).count(), p.resources.iter().filter(|r| r.notes.is_some()).count());
    if task_notes + resource_notes > 0 {
        p.notes.push(format!("The file holds {task_notes} task notes (record 71) and {resource_notes} resource notes (record 51). An activity's note is kept as an activity notebook note (topic Notes) and a resource's note on the resource, with their line breaks; a summary task's note is listed as not imported. Reading 0x7F inside a note as a line break is not yet confirmed against Microsoft Project."));
    }
    p.notes.push("MPX durations use the file's hours per day and week (record 11) when it gives them, else Microsoft Project's 8-hour day and 40-hour week, and a 20-day month.".into());
    p.notes.push("Task types are read as Fixed Units (MPX task type is not read); constraints map Must Start On to Start On, Must Finish On to Finish On, and the No Earlier/No Later types to On or After/On or Before.".into());
    if month_first {
        p.notes.push("A date written as 11/12/2026 was read month first, as MPX's default; a file that writes day first would read wrongly, so check the dates in the preview.".into());
    }
    Ok(p)
}
