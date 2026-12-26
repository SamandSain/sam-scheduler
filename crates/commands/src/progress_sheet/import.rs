//! Import (preview): read a progress sheet with calamine and say, in plain words, what each filled cell would do
//! (XP-IMPORT). It never changes the workbook (the bytes are only read) and never changes the project: the result is a
//! preview whose `edits` `apply` turns into the ordinary activity edits.
//!
//! Refused: a workbook without the SAM fingerprint, or of another project. A different data date is a "needs you" note
//! at the top and the rows are still read. Per filled cell: unchanged, changes (with knock-ons: an actual finish makes
//! Remaining 0 and the status Completed; an actual start makes it In Progress), or needs you (an unreadable value, an
//! actual finish without an actual start, a finish before the start, remaining below 0, a date after the data date,
//! an activity SAM cannot take progress for) or not read (an activity that is not in the project). Out of sequence
//! (it starts before a predecessor finishes) is still a change, flagged. Blank cells are never read: to take an actual
//! back, edit the activity in Activities.
use super::common::*;
use super::types::*;
use calamine::{Data, Range, Reader, Xlsx, open_workbook_from_rs};
use chrono::{NaiveDate, NaiveDateTime};
use sam_domain::schedule::{Activity, Hours};
use sam_domain::workspace::ProjectState;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

/// A cell read from the sheet.
#[derive(Clone, Debug)]
enum Cell<T> {
    Empty,
    Value(T),
    /// Not readable: the text as written.
    Bad(String),
}

impl<T> Cell<T> {
    fn filled(&self) -> bool {
        !matches!(self, Cell::Empty)
    }
}

/// One filled-in row of a sheet.
struct Filled {
    sheet: String,
    row: u32,
    activity: String,
    sheet_name: String,
    actual_start: Cell<NaiveDate>,
    actual_finish: Cell<NaiveDate>,
    remaining: Cell<f64>,
    percent: Cell<f64>,
    note: Option<String>,
}

impl Filled {
    fn any(&self) -> bool {
        self.actual_start.filled() || self.actual_finish.filled() || self.remaining.filled() || self.percent.filled() || self.note.is_some()
    }
}

fn number_text(n: f64) -> String {
    let r = (n * 100.0).round() / 100.0;
    format!("{r}")
}

fn data_text(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_owned(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => number_text(*f),
        Data::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
        Data::DateTime(t) => from_serial(t.as_f64()).map(date_text).unwrap_or_else(|| number_text(t.as_f64())),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.trim().to_owned(),
        Data::Error(e) => format!("{e:?}"),
    }
}

fn date_cell(d: Option<&Data>) -> Cell<NaiveDate> {
    let Some(d) = d else { return Cell::Empty };
    match d {
        Data::Empty => Cell::Empty,
        Data::String(s) if s.trim().is_empty() => Cell::Empty,
        Data::DateTime(t) => from_serial(t.as_f64()).map_or_else(|| Cell::Bad(data_text(d)), Cell::Value),
        Data::DateTimeIso(s) => parse_date_text(s).map_or_else(|| Cell::Bad(s.clone()), Cell::Value),
        Data::String(s) => parse_date_text(s).map_or_else(|| Cell::Bad(s.trim().to_owned()), Cell::Value),
        Data::Int(_) | Data::Float(_) => {
            let n = match d {
                Data::Int(i) => *i as f64,
                Data::Float(f) => *f,
                _ => 0.0,
            };
            if (20_000.0..80_000.0).contains(&n) { from_serial(n).map_or_else(|| Cell::Bad(data_text(d)), Cell::Value) } else { Cell::Bad(data_text(d)) }
        }
        other => Cell::Bad(data_text(other)),
    }
}

fn number_cell(d: Option<&Data>, suffixes: &[&str]) -> Cell<f64> {
    let Some(d) = d else { return Cell::Empty };
    match d {
        Data::Empty => Cell::Empty,
        Data::Int(i) => Cell::Value(*i as f64),
        Data::Float(f) if f.is_finite() => Cell::Value(*f),
        Data::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                return Cell::Empty;
            }
            let mut body = t.to_ascii_lowercase();
            for suffix in suffixes {
                if let Some(rest) = body.strip_suffix(suffix) {
                    body = rest.trim().to_owned();
                    break;
                }
            }
            body.parse::<f64>().ok().filter(|v| v.is_finite()).map_or_else(|| Cell::Bad(t.to_owned()), Cell::Value)
        }
        other => Cell::Bad(data_text(other)),
    }
}

fn note_text(d: Option<&Data>) -> Option<String> {
    let text = d.map(data_text)?;
    let clean: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    let clean = clean.trim().to_owned();
    (!clean.is_empty()).then_some(clean)
}

fn empty_belongs(state: &ProjectState, revision: i64) -> Belongs {
    Belongs {
        this_project: false,
        fingerprint_found: false,
        data_date_matches: false,
        revision_matches: false,
        sheet_project_id: String::new(),
        sheet_project_name: String::new(),
        sheet_data_date: String::new(),
        sheet_revision: None,
        project_id: state.document.input.project.id.clone(),
        project_name: state.document.name.clone(),
        data_date: state.document.input.project.data_date.clone(),
        revision,
        text: String::new(),
    }
}

fn refusal(file: &str, belongs: Belongs, why: String) -> ImportPreview {
    ImportPreview {
        file: file.into(),
        refused: Some(why.clone()),
        belongs: Belongs { text: why, ..belongs },
        suggested_data_date: None,
        new_data_date: None,
        notes: Vec::new(),
        counts: Counts::default(),
        rows: Vec::new(),
        activity_notes: Vec::new(),
        assignment_dates: Vec::new(),
        edits: Vec::new(),
        footer: "Nothing was read from this workbook and nothing was changed.".into(),
    }
}

fn cell_at<'a>(range: &'a Range<Data>, row: u32, col: usize) -> Option<&'a Data> {
    range.get_value((row, col as u32))
}

/// Reads the fingerprint sheet: key, value, extra per row.
fn fingerprint(range: &Range<Data>) -> Vec<(String, String, String)> {
    let end = range.end().map_or(0, |e| e.0);
    (0..=end)
.filter_map(|r| {
            let key = cell_at(range, r, 0).map(data_text).unwrap_or_default();
            (!key.is_empty()).then(|| (key, cell_at(range, r, 1).map(data_text).unwrap_or_default(), cell_at(range, r, 2).map(data_text).unwrap_or_default()))
        })
.collect()
}

/// What the workbook's fingerprint holds that the reading needs.
struct Print {
    columns: BTreeMap<String, usize>,
    header_row: u32,
    sheets: Vec<String>,
}

fn print_of(facts: &[(String, String, String)]) -> Option<Print> {
    let get = |k: &str| facts.iter().find(|f| f.0 == k).map(|f| f.1.as_str());
    let columns: Vec<serde_json::Value> = serde_json::from_str(get("columns")?).ok()?;
    let map: BTreeMap<String, usize> = columns
.iter()
.filter_map(|c| Some((c.get("key")?.as_str()?.to_owned(), usize::try_from(c.get("column")?.as_u64()?).ok()?)))
.collect();
    map.contains_key(COL_ACTIVITY).then_some(())?;
    let header_row = get("header_row").and_then(|v| v.parse().ok()).unwrap_or(3);
    let sheets = facts.iter().filter(|f| f.0 == "sheet").map(|f| f.1.clone()).collect();
    Some(Print { columns: map, header_row, sheets })
}

fn read_rows(range: &Range<Data>, sheet: &str, print: &Print) -> Vec<Filled> {
    let Some((end, _)) = range.end() else { return Vec::new() };
    let col = |key: &str| print.columns.get(key).copied();
    let activity_col = col(COL_ACTIVITY).unwrap_or(0);
    let mut out = Vec::new();
    for r in print.header_row..=end {
        let id = cell_at(range, r, activity_col).map(data_text).unwrap_or_default();
        if id.starts_with(LAST_ROW) {
            break;
        }
        if id.is_empty() {
            continue;
        }
        let get = |key: &str| col(key).and_then(|c| cell_at(range, r, c));
        let filled = Filled {
            sheet: sheet.to_owned(),
            row: r + 1,
            activity: id,
            sheet_name: get(COL_NAME).map(data_text).unwrap_or_default(),
            actual_start: date_cell(get(COL_ACTUAL_START)),
            actual_finish: date_cell(get(COL_ACTUAL_FINISH)),
            remaining: number_cell(get(COL_REMAINING), &["days", "day", "d"]),
            percent: number_cell(get(COL_PERCENT), &["%"]),
            note: note_text(get(COL_NOTES)),
        };
        if filled.any() {
            out.push(filled);
        }
    }
    out
}

/// An activity's state in dates, for the out-of-sequence test.
#[derive(Clone, Default)]
struct Stand {
    started: bool,
    finished: bool,
    start: Option<NaiveDate>,
    finish: Option<NaiveDate>,
}

fn stand_of(a: &Activity) -> Stand {
    Stand {
        started: a.status != "not_started",
        finished: a.status == "completed",
        start: a.actual_start.as_deref().and_then(iso_date),
        finish: a.actual_finish.as_deref().and_then(iso_date),
    }
}

/// How a relationship is broken by the successor's progress: the plain words, or none.
fn broken(kind: &str, pred: &str, p: &Stand, s: &Stand) -> Option<String> {
    let at = |d: Option<NaiveDate>| d.map(date_text).unwrap_or_default();
    match kind {
        "FS" if s.started => {
            if !p.finished {
                Some(format!("it starts before its predecessor {pred} has finished"))
            } else if matches!((s.start, p.finish), (Some(a), Some(b)) if a < b) {
                Some(format!("it starts before its predecessor {pred} finishes ({})", at(p.finish)))
            } else {
                None
            }
        }
        "SS" if s.started => {
            if !p.started {
                Some(format!("it starts before its predecessor {pred} has started"))
            } else if matches!((s.start, p.start), (Some(a), Some(b)) if a < b) {
                Some(format!("it starts before its predecessor {pred} starts ({})", at(p.start)))
            } else {
                None
            }
        }
        "FF" if s.finished => {
            if !p.finished {
                Some(format!("it finishes before its predecessor {pred} has finished"))
            } else if matches!((s.finish, p.finish), (Some(a), Some(b)) if a < b) {
                Some(format!("it finishes before its predecessor {pred} finishes ({})", at(p.finish)))
            } else {
                None
            }
        }
        "SF" if s.finished => {
            if !p.started {
                Some(format!("it finishes before its predecessor {pred} has started"))
            } else if matches!((s.finish, p.start), (Some(a), Some(b)) if a < b) {
                Some(format!("it finishes before its predecessor {pred} starts ({})", at(p.start)))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The result of reading one activity's cells.
struct Outcome {
    rows: Vec<PreviewRow>,
    edit: Option<ActivityEdit>,
    note: Option<NoteRow>,
    /// Indexes into `rows` of the Actual Start and Actual Finish rows that changed (for the out-of-sequence flag).
    start_row: Option<usize>,
    finish_row: Option<usize>,
}

struct Ctx<'a> {
    state: &'a ProjectState,
    day: i64,
    /// The data date the dates are read against (the new one when the preview was made at one).
    data_date: NaiveDateTime,
    data_date_text: String,
    compat: bool,
    notes: Option<Vec<sam_domain::activity_notebook::ActivityNote>>,
}

fn parse_stamp(text: &str) -> Option<NaiveDateTime> {
    let t = text.trim();
    NaiveDateTime::parse_from_str(t.get(..16)?, "%Y-%m-%d %H:%M").ok().or_else(|| iso_date(t).and_then(|d| d.and_hms_opt(0, 0, 0)))
}

fn stamp(ctx: &Ctx<'_>, calendar: &str, date: NaiveDate, closing: bool) -> String {
    let (open, close) = workday(&ctx.state.document, calendar, date);
    let mut time = if closing { close } else { open };
    if date == ctx.data_date.date() {
        let limit = ctx.data_date.format("%H:%M").to_string();
        if time > limit {
            time = limit;
        }
    }
    format!("{} {time}", date.format("%Y-%m-%d"))
}

fn pct_text(p: Option<&str>) -> String {
    p.and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| *v != 0.0).map(|v| format!("{}%", number_text(v))).unwrap_or_default()
}

fn evaluate(ctx: &Ctx<'_>, f: &Filled, a: &Activity) -> Outcome {
    let doc = &ctx.state.document;
    let name = doc.activity_names.get(&a.id).cloned().unwrap_or_default();
    let day = ctx.day;
    let started_now = a.status != "not_started";
    let cur_as = a.actual_start.as_deref().and_then(iso_date);
    let cur_af = a.actual_finish.as_deref().and_then(iso_date);
    let duration_min = i64::from(a.duration_hours.minutes());
    let cur_rem = a.remaining_duration_hours.map_or(duration_min, |h| i64::from(h.minutes()));
    let milestone = matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone");
    let blocked: Option<&str> = if derived_type(&a.activity_type) {
        Some("Its progress comes from the activities it spans, so SAM does not take it from a sheet.")
    } else if !a.resources.is_empty() && !matches!(a.activity_type.as_str(), "resource_dependent" | "task_dependent") {
        // R27: a Task Dependent activity's own progress is taken and its assignments follow (engine progress.rs); a milestone
        // that carries assignments is still entered with them.
        Some("It has resource assignments, so its progress is entered with them: use Status in Activities.")
    } else {
        None
    };
    let mut rows: Vec<PreviewRow> = Vec::new();
    let make = |field: &str, in_sam: String, from_sheet: String, kind: ResultKind, result: String| PreviewRow {
        activity: a.id.clone(),
        name: name.clone(),
        field: field.into(),
        in_sam,
        from_sheet,
        kind,
        out_of_sequence: false,
        result,
        sheet: f.sheet.clone(),
        sheet_row: f.row,
    };
    macro_rules! add {
        ($field:expr, $in_sam:expr, $from:expr, $kind:expr, $result:expr) => {{
            rows.push(make($field, $in_sam, $from, $kind, $result));
            let index = rows.len() - 1;
            index
        }};
    }
    let bad_date = "Not a date SAM can read: write it as dd-mmm-yy, for example 21-May-27.".to_owned();
    let after_dd = |_d: NaiveDate| format!("It is after the data date ({}); the data date has to move to cover it.", date_text(ctx.data_date.date()));

    let mut t_as = cur_as;
    let mut t_af = cur_af;
    let mut new_rem: Option<i64> = None;
    let mut changed_rows: Vec<usize> = Vec::new();
    let (mut start_row, mut finish_row) = (None, None);
    // An Actual Start that was filled but not taken (it needs you: after the data date, or not a date) is why the finish
    // or the remaining cannot be read yet; saying "no Actual Start" there was wrong (r38).
    let start_needs_you = !matches!(f.actual_start, Cell::Empty);

    // Actual Start
    match &f.actual_start {
        Cell::Empty => {}
        Cell::Bad(text) => {
            add!("Actual Start", cur_as.map(date_text).unwrap_or_default(), text.clone(), ResultKind::NeedsYou, bad_date.clone());
        }
        Cell::Value(d) => {
            let in_sam = cur_as.map(date_text).unwrap_or_default();
            if let Some(why) = blocked {
                add!("Actual Start", in_sam, date_text(*d), ResultKind::NeedsYou, why.into());
            } else if *d > ctx.data_date.date() {
                add!("Actual Start", in_sam, date_text(*d), ResultKind::NeedsYou, after_dd(*d));
            } else if Some(*d) == cur_as {
                add!("Actual Start", in_sam, date_text(*d), ResultKind::Unchanged, "Unchanged".into());
            } else {
                let i = add!("Actual Start", in_sam, date_text(*d), ResultKind::Changes, "Changes".into());
                changed_rows.push(i);
                start_row = Some(i);
                t_as = Some(*d);
            }
        }
    }
    // Actual Finish
    match &f.actual_finish {
        Cell::Empty => {}
        Cell::Bad(text) => {
            add!("Actual Finish", cur_af.map(date_text).unwrap_or_default(), text.clone(), ResultKind::NeedsYou, bad_date.clone());
        }
        Cell::Value(d) => {
            let in_sam = cur_af.map(date_text).unwrap_or_default();
            let sheet = date_text(*d);
            if let Some(why) = blocked {
                add!("Actual Finish", in_sam, sheet, ResultKind::NeedsYou, why.into());
            } else if *d > ctx.data_date.date() {
                add!("Actual Finish", in_sam, sheet, ResultKind::NeedsYou, after_dd(*d));
            } else if milestone && matches!(t_as, Some(s) if s != *d) {
                add!("Actual Finish", in_sam, sheet, ResultKind::NeedsYou, "A milestone has one date: its Actual Start and Actual Finish must be the same day.".into());
            } else if !milestone && t_as.is_none() {
                let why = if start_needs_you { START_FIRST } else { "It has an Actual Finish but no Actual Start: fill the Actual Start too." }.into();
                add!("Actual Finish", in_sam, sheet, ResultKind::NeedsYou, why);
            } else if !milestone && matches!(t_as, Some(s) if *d < s) {
                add!("Actual Finish", in_sam, sheet, ResultKind::NeedsYou, format!("The finish is before the start ({}).", date_text(t_as.unwrap_or(*d))));
            } else if Some(*d) == cur_af && a.status == "completed" {
                add!("Actual Finish", in_sam, sheet, ResultKind::Unchanged, "Unchanged".into());
            } else {
                let i = add!("Actual Finish", in_sam, sheet, ResultKind::Changes, "Changes".into());
                changed_rows.push(i);
                finish_row = Some(i);
                t_af = Some(*d);
            }
        }
    }
    // Remaining
    match &f.remaining {
        Cell::Empty => {}
        Cell::Bad(text) => {
            add!("Remaining", if started_now { days_text(cur_rem, day) } else { String::new() }, text.clone(), ResultKind::NeedsYou, "Not a number of working days: write it as a number such as 3.".into());
        }
        Cell::Value(days) => {
            let in_sam = if started_now { days_text(cur_rem, day) } else { String::new() };
            let sheet = format!("{}d", number_text(*days));
            let minutes = (*days * day as f64).round();
            if let Some(why) = blocked {
                add!("Remaining", in_sam, sheet, ResultKind::NeedsYou, why.into());
            } else if *days < 0.0 {
                add!("Remaining", in_sam, sheet, ResultKind::NeedsYou, "Remaining is below 0.".into());
            } else if minutes > 87_840.0 * 60.0 {
                add!("Remaining", in_sam, sheet, ResultKind::NeedsYou, "Remaining is longer than SAM allows (87,840 hours).".into());
            } else if milestone {
                add!("Remaining", in_sam, sheet, ResultKind::NeedsYou, "A milestone has no remaining duration.".into());
            } else if t_as.is_none() && !started_now {
                let why = if start_needs_you { START_FIRST } else { "It has Remaining but no Actual Start: fill the Actual Start too." }.into();
                add!("Remaining", in_sam, sheet, ResultKind::NeedsYou, why);
            } else if t_af.is_some() && *days > 0.0 && t_af != cur_af && started_now && ((*days * day as f64) - cur_rem as f64).abs() < 0.005 * day as f64 {
                // End test pass (4 Dec 2026, the month on the public airport sample): the crew wrote the finish and left the
                // remaining days the sheet came with; nothing remains once it finishes, so that old figure is set aside.
                add!("Remaining", in_sam, sheet, ResultKind::Unchanged, "Set aside: it finishes, so nothing remains.".into());
            } else if t_af.is_some() && *days > 0.0 {
                add!("Remaining", in_sam, sheet, ResultKind::NeedsYou, "It has an Actual Finish, so nothing remains: leave Remaining at 0.".into());
            } else if started_now && ((*days * day as f64) - cur_rem as f64).abs() < 0.005 * day as f64 {
                add!("Remaining", in_sam, sheet, ResultKind::Unchanged, "Unchanged".into());
            } else {
                let i = add!("Remaining", in_sam, sheet, ResultKind::Changes, "Changes".into());
                changed_rows.push(i);
                new_rem = Some(minutes as i64);
            }
        }
    }

    // The progress the accepted cells make.
    let mut progress: Option<ProgressEdit> = None;
    let mut explain = String::new();
    if !changed_rows.is_empty() {
        let (status, as_, af, rem) = if milestone {
            let d = t_af.or(t_as);
            ("completed", d, d, 0)
        } else if t_af.is_some() {
            ("completed", t_as, t_af, 0)
        } else {
            let status = if t_as.is_some() { "in_progress" } else { a.status.as_str() };
            let rem = new_rem.unwrap_or(if started_now { cur_rem } else { duration_min });
            (status, t_as, None, rem)
        };
        let keep = |d: Option<NaiveDate>, cur: Option<NaiveDate>, text: &Option<String>, closing: bool| -> Option<String> {
            match d {
                None => None,
                Some(d) if Some(d) == cur => text.clone(),
                Some(d) => Some(stamp(ctx, &a.calendar, d, closing)),
            }
        };
        let (s_text, f_text) = if milestone {
            // A milestone has one date, so its Actual Start and Actual Finish are the same moment: the start of the day
            // for a start milestone, the end of it for a finish milestone (end test pass, 4 Dec 2026: the same day in
            // both cells was refused because the start took 08:00 and the finish the day's end).
            let closing = a.activity_type == "finish_milestone";
            let one = if closing { keep(af, cur_af, &a.actual_finish, true) } else { keep(as_, cur_as, &a.actual_start, false) };
            (one.clone(), one)
        } else {
            (keep(as_, cur_as, &a.actual_start, false), keep(af, cur_af, &a.actual_finish, true))
        };
        match u32::try_from(rem) {
            Err(_) => {}
            Ok(rem_u) => {
                let edit = ProgressEdit { status: status.into(), actual_start: s_text, actual_finish: f_text, remaining_duration_hours: Hours::from_minutes(rem_u) };
                let mut probe = a.clone();
                probe.status = edit.status.clone();
                probe.actual_start = edit.actual_start.clone();
                probe.actual_finish = edit.actual_finish.clone();
                probe.remaining_duration_hours = Some(edit.remaining_duration_hours);
                if probe.status == "not_started" {
                    probe.remaining_duration_hours = None;
                }
                let checked = sam_engine::validate_progress_edit_for(a, ctx.compat)
.and_then(|()| sam_engine::validate_progress_for(&probe, &ctx.data_date_text, ctx.compat));
                match checked {
                    Err(why) => {
                        for &i in &changed_rows {
                            rows[i].kind = ResultKind::NeedsYou;
                            rows[i].result = format!("SAM cannot take this as written: {why}.");
                        }
                        start_row = None;
                        finish_row = None;
                    }
                    Ok(()) => {
                        let same = edit.status == a.status
                            && edit.actual_start == a.actual_start
                            && edit.actual_finish == a.actual_finish
                            && i64::from(edit.remaining_duration_hours.minutes()) == cur_rem;
                        if !same {
                            let mut parts = Vec::new();
                            if edit.status == "completed" && a.status != "completed" {
                                if cur_rem != 0 || a.status == "not_started" {
                                    parts.push("Remaining becomes 0".to_owned());
                                }
                                parts.push("Status becomes Completed".to_owned());
                            } else if edit.status == "in_progress" && a.status == "not_started" {
                                parts.push("Status becomes In Progress".to_owned());
                            } else if edit.status == "completed" && cur_rem != 0 {
                                parts.push("Remaining becomes 0".to_owned());
                            }
                            explain = parts.join("; ");
                            progress = Some(edit);
                        }
                    }
                }
            }
        }
    }
    // The knock-ons are said on the row that causes them.
    if !explain.is_empty() {
        let at = finish_row.or(start_row).or(changed_rows.first().copied());
        if let Some(i) = at {
            rows[i].result = format!("Changes; {explain}");
        }
    }

    // % Complete
    let mut percent = None;
    match &f.percent {
        Cell::Empty => {}
        Cell::Bad(text) => {
            add!("% Complete", pct_text(a.physical_percent_complete.as_deref()), text.clone(), ResultKind::NeedsYou, "Not a number: write % Complete as a number from 0 to 100.".into());
        }
        Cell::Value(p) => {
            let in_sam = pct_text(a.physical_percent_complete.as_deref());
            let cur = a.physical_percent_complete.as_deref().and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let sheet = format!("{}%", number_text(*p));
            if !(0.0..=100.0).contains(p) {
                add!("% Complete", in_sam, sheet, ResultKind::NeedsYou, "% Complete must be between 0 and 100.".into());
            } else if (*p - cur).abs() < 0.005 {
                add!("% Complete", in_sam, sheet, ResultKind::Unchanged, "Unchanged".into());
            } else {
                let how = if a.percent_complete_type == "physical" {
                    "Changes".to_owned()
                } else {
                    format!("Changes; kept as Physical % Complete (this activity's % Complete is measured by {})", a.percent_complete_type)
                };
                add!("% Complete", in_sam, sheet, ResultKind::Changes, how);
                percent = Some(PercentEdit { percent_complete_type: a.percent_complete_type.clone(), physical_percent_complete: number_text(*p) });
            }
        }
    }

    // The note.
    let mut note_row = None;
    let mut note_edit = None;
    if let (Some(text), Some(existing)) = (&f.note, &ctx.notes) {
        let old = existing.iter().find(|n| n.activity_id == a.id && n.topic_id.eq_ignore_ascii_case(NOTE_TOPIC_ID));
        let already = old.is_some_and(|n| n.text.lines().any(|l| l.trim() == text.trim()) || n.text.trim() == text.trim());
        if !already {
            let full = match old {
                Some(n) => format!("{}\n{}", n.text.trim_end(), text),
                None => text.clone(),
            };
            if full.len() <= 60_000 {
                note_edit = Some(NoteEdit { text: full, replace: old.is_some() });
                note_row = Some(NoteRow { activity: a.id.clone(), name: name.clone(), text: text.clone(), appended: old.is_some(), sheet: f.sheet.clone(), sheet_row: f.row });
            }
        }
    }
    let edit = (progress.is_some() || percent.is_some() || note_edit.is_some()).then(|| ActivityEdit { activity: a.id.clone(), progress, percent_complete: percent, note: note_edit });
    Outcome { rows, edit, note: note_row, start_row, finish_row }
}

/// Reads a progress sheet and says what it would do. Nothing is changed: the workbook is only read, the project is not
/// touched. `Err` only for a file that is not a workbook at all; a workbook SAM refuses comes back as a preview with
/// `refused` set.
pub fn preview(state: &ProjectState, revision: i64, bytes: &[u8], file: &str) -> Result<ImportPreview> {
    preview_at(state, revision, bytes, file, None)
}

fn stamp_text(t: NaiveDateTime) -> String {
    t.format("%Y-%m-%d %H:%M").to_string()
}

/// The same read against a new data date (`new_data_date`, "YYYY-MM-DD" or "YYYY-MM-DD HH:MM"): actual dates up to it
/// are valid, dates after it still need you, and `apply` moves the project's data date there first. A date without a
/// time is the start of that day on the project's default calendar (its closing time when an actual falls on that day).
pub fn preview_at(state: &ProjectState, revision: i64, bytes: &[u8], file: &str, new_data_date: Option<&str>) -> Result<ImportPreview> {
    let doc = &state.document;
    let mut belongs = empty_belongs(state, revision);
    sam_exchange::xlsx::check_archive(bytes).map_err(|e| format!("The file {file} cannot be read as a progress sheet: {e}"))?;
    let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).map_err(|e| format!("The file {file} is not an Excel workbook SAM can read: {e}"))?;
    let names = book.sheet_names();
    let Some(print_name) = names.iter().find(|n| n.eq_ignore_ascii_case(FINGERPRINT_SHEET)).cloned() else {
        return Ok(refusal(file, belongs, "This workbook has no SAM fingerprint, so SAM cannot tell which project it belongs to. Bring in a sheet saved from File > Export > Progress Sheet; nothing was read.".into()));
    };
    let facts = fingerprint(&book.worksheet_range(&print_name).map_err(|e| format!("The SAM sheet cannot be read: {e}"))?);
    let get = |k: &str| facts.iter().find(|f| f.0 == k).map(|f| f.1.clone());
    if get("format").as_deref() != Some(FORMAT) {
        return Ok(refusal(file, belongs, "This workbook's SAM sheet is not a progress sheet's fingerprint, so SAM cannot tell which project it belongs to; nothing was read.".into()));
    }
    belongs.fingerprint_found = true;
    belongs.sheet_project_id = get("project_id").unwrap_or_default();
    belongs.sheet_project_name = get("project_name").unwrap_or_default();
    belongs.sheet_data_date = get("data_date").unwrap_or_default();
    belongs.sheet_revision = get("revision").and_then(|v| v.parse().ok());
    if belongs.sheet_project_id != doc.input.project.id {
        let why = format!(
            "This sheet belongs to project {} ({}), not to this project ({}: {}). Nothing was read.",
            belongs.sheet_project_id, belongs.sheet_project_name, doc.input.project.id, doc.name
);
        return Ok(refusal(file, belongs, why));
    }
    belongs.this_project = true;
    let Some(print) = print_of(&facts) else {
        return Ok(refusal(file, Belongs { this_project: false, ..belongs }, "The SAM sheet's column map is damaged, so the columns cannot be found. Export the sheet again; nothing was read.".into()));
    };
    let dd_sheet = parse_stamp(&belongs.sheet_data_date);
    let dd_now = parse_stamp(&doc.input.project.data_date).ok_or("The project's data date is not a date.")?;
    belongs.data_date_matches = dd_sheet.map(|d| d.date()) == Some(dd_now.date()) && dd_sheet == Some(dd_now);
    belongs.revision_matches = belongs.sheet_revision == Some(revision);
    let mut notes = Vec::new();
    if belongs.data_date_matches {
        belongs.text = format!("This project: fingerprint and data date {} match.", date_text(dd_now.date()));
    } else {
        let then = dd_sheet.map_or_else(|| belongs.sheet_data_date.clone(), |d| date_text(d.date()));
        belongs.text = format!("This project: fingerprint matches; the sheet was made at data date {then}, the project is at {}.", date_text(dd_now.date()));
        notes.push(PreviewNote {
            kind: NoteKind::NeedsYou,
            text: format!("The sheet was made when the data date was {then}; this project's data date is {}. Every row is still read.", date_text(dd_now.date())),
        });
    }
    if !belongs.revision_matches {
        if let Some(then) = belongs.sheet_revision {
            notes.push(PreviewNote { kind: NoteKind::Info, text: format!("The project has been saved since the sheet was made (revision {then}, now {revision}). Values are compared with the project as it is now.") });
        }
    }

    // Read every sheet.
    let mut filled: Vec<Filled> = Vec::new();
    for name in &names {
        if name.eq_ignore_ascii_case(FINGERPRINT_SHEET) {
            continue;
        }
        if !print.sheets.is_empty() && !print.sheets.contains(name) {
            notes.push(PreviewNote { kind: NoteKind::Info, text: format!("Sheet \"{name}\" is not one SAM wrote, so it was not read.") });
            continue;
        }
        let range = book.worksheet_range(name).map_err(|e| format!("Sheet \"{name}\" cannot be read: {e}"))?;
        filled.extend(read_rows(&range, name, &print));
    }
    let progress_to = get("progress_to").as_deref().and_then(iso_date);
    compare(state, revision, file, belongs, notes, filled, progress_to, new_data_date)
}

/// What the filled rows would do to the project, wherever they were filled: in a workbook, or on a phone (phone.rs).
#[allow(clippy::too_many_arguments)]
fn compare(
    state: &ProjectState, _revision: i64, file: &str, belongs: Belongs, mut notes: Vec<PreviewNote>, filled: Vec<Filled>, progress_to: Option<NaiveDate>, new_data_date: Option<&str>,
) -> Result<ImportPreview> {
    let doc = &state.document;
    let dd_now = parse_stamp(&doc.input.project.data_date).ok_or("The project's data date is not a date.")?;
    let day = day_minutes(doc)?;
    let compat = crate::uses_compat_rules(doc);
    let existing_notes = match sam_domain::activity_notebook::edit_document(doc) {
        Ok(rows) => Some(rows),
        Err(why) => {
            notes.push(PreviewNote { kind: NoteKind::NeedsYou, text: format!("The Notebook holds records SAM cannot edit ({why}), so the sheet's notes are not read.") });
            None
        }
    };

    let by_id: BTreeMap<&str, &Activity> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();

    // The data date the actuals call for: the latest actual date read, against the project's own data date.
    let latest: Option<NaiveDate> = filled
.iter()
.filter(|f| by_id.contains_key(f.activity.as_str()))
.flat_map(|f| [&f.actual_start, &f.actual_finish])
.filter_map(|c| if let Cell::Value(d) = c { Some(*d) } else { None })
.max();
    let day_stamp = |date: NaiveDate| -> NaiveDateTime {
        let (open, close) = workday(doc, &doc.input.calendar.id, date);
        let time = if latest == Some(date) { close } else { open };
        parse_stamp(&format!("{} {time}", date.format("%Y-%m-%d"))).unwrap_or_else(|| date.and_hms_opt(0, 0, 0).expect("midnight"))
    };
    let suggested = latest.filter(|l| *l > dd_now.date()).map(|l| {
        let target = match progress_to {
            Some(p) if p >= l => p,
            _ => l + chrono::Duration::days(1),
        };
        stamp_text(day_stamp(target))
    });
    let effective = match new_data_date {
        None => dd_now,
        Some(text) => {
            let t = text.trim();
            let at = if t.len() > 10 { parse_stamp(t) } else { iso_date(t).map(day_stamp) };
            let at = at.ok_or_else(|| format!("{text} is not a data date. Give it as YYYY-MM-DD or YYYY-MM-DD HH:MM."))?;
            if at < dd_now {
                return Err(format!("The new data date {} is before the project's data date {}; a sheet can only move it later.", date_text(at.date()), date_text(dd_now.date())));
            }
            at
        }
    };
    let moved = (effective != dd_now).then(|| stamp_text(effective));
    if let Some(at) = &moved {
        notes.push(PreviewNote { kind: NoteKind::Info, text: format!("Compared with the new data date {}. Apply moves the project's data date there first.", date_text(parse_stamp(at).map_or(dd_now.date(), |d| d.date()))) });
    }
    let ctx = Ctx { state, day, data_date: effective, data_date_text: stamp_text(effective), compat, notes: existing_notes };
    let mut seen: BTreeMap<String, (String, u32)> = BTreeMap::new();
    let mut rows: Vec<PreviewRow> = Vec::new();
    let mut outcomes: Vec<(usize, Outcome)> = Vec::new(); // first row index of each activity's outcome
    let mut activity_notes = Vec::new();
    let mut edits: Vec<ActivityEdit> = Vec::new();
    for f in &filled {
        if let Some((sheet, row)) = seen.get(&f.activity) {
            rows.push(PreviewRow {
                activity: f.activity.clone(),
                name: f.sheet_name.clone(),
                field: String::new(),
                in_sam: String::new(),
                from_sheet: String::new(),
                kind: ResultKind::NeedsYou,
                out_of_sequence: false,
                result: format!("Listed twice: the first one ({sheet}, row {row}) is read; this one is not."),
                sheet: f.sheet.clone(),
                sheet_row: f.row,
            });
            continue;
        }
        seen.insert(f.activity.clone(), (f.sheet.clone(), f.row));
        match by_id.get(f.activity.as_str()) {
            None => {
                let first = [
                    match &f.actual_start { Cell::Value(d) => Some(date_text(*d)), Cell::Bad(t) => Some(t.clone()), Cell::Empty => None },
                    match &f.actual_finish { Cell::Value(d) => Some(date_text(*d)), Cell::Bad(t) => Some(t.clone()), Cell::Empty => None },
                    match &f.remaining { Cell::Value(n) => Some(format!("{}d", number_text(*n))), Cell::Bad(t) => Some(t.clone()), Cell::Empty => None },
                    match &f.percent { Cell::Value(n) => Some(format!("{}%", number_text(*n))), Cell::Bad(t) => Some(t.clone()), Cell::Empty => None },
                    f.note.clone(),
                ]
.into_iter()
.flatten()
.next()
.unwrap_or_default();
                rows.push(PreviewRow {
                    activity: f.activity.clone(),
                    name: f.sheet_name.clone(),
                    field: String::new(),
                    in_sam: String::new(),
                    from_sheet: first,
                    kind: ResultKind::NotRead,
                    out_of_sequence: false,
                    result: "Not in this project; not read. Add it in Activities if it belongs.".into(),
                    sheet: f.sheet.clone(),
                    sheet_row: f.row,
                });
            }
            Some(a) => {
                let outcome = evaluate(&ctx, f, a);
                outcomes.push((rows.len(), Outcome { rows: Vec::new(), edit: None, note: None, start_row: outcome.start_row, finish_row: outcome.finish_row }));
                rows.extend(outcome.rows);
                if let Some(n) = outcome.note {
                    activity_notes.push(n);
                }
                if let Some(e) = outcome.edit {
                    edits.push(e);
                }
            }
        }
    }

    // Out of sequence: a change that starts or finishes before a predecessor allows (checked on the project as it will
    // stand after every change, so a predecessor finished on the same sheet counts).
    let overlay: BTreeMap<&str, Stand> = edits
.iter()
.filter_map(|e| {
            let p = e.progress.as_ref()?;
            Some((e.activity.as_str(), Stand {
                started: p.status != "not_started",
                finished: p.status == "completed",
                start: p.actual_start.as_deref().and_then(iso_date),
                finish: p.actual_finish.as_deref().and_then(iso_date),
            }))
        })
.collect();
    let mut incoming: BTreeMap<&str, Vec<&sam_domain::schedule::Relationship>> = BTreeMap::new();
    for r in &doc.input.relationships {
        if overlay.contains_key(r.successor.as_str()) {
            incoming.entry(r.successor.as_str()).or_default().push(r);
        }
    }
    let now_of = |id: &str| by_id.get(id).map(|a| stand_of(a)).unwrap_or_default();
    let after_of = |id: &str| overlay.get(id).cloned().unwrap_or_else(|| now_of(id));
    for (first, outcome) in &outcomes {
        let activity = &rows[*first].activity.clone();
        for r in incoming.get(activity.as_str()).into_iter().flatten() {
            let before = broken(&r.relationship_type, &r.predecessor, &now_of(&r.predecessor), &now_of(&r.successor));
            let Some(after) = broken(&r.relationship_type, &r.predecessor, &after_of(&r.predecessor), &after_of(&r.successor)) else { continue };
            if before.is_some() {
                continue;
            }
            let target = if matches!(r.relationship_type.as_str(), "FS" | "SS") { outcome.start_row.or(outcome.finish_row) } else { outcome.finish_row };
            let Some(i) = target.map(|t| first + t) else { continue };
            if rows[i].kind != ResultKind::Changes || rows[i].out_of_sequence {
                continue;
            }
            rows[i].out_of_sequence = true;
            let extra = if compat { String::new() } else { " This project's rules refuse out-of-sequence work at Schedule (F9) until the predecessor has finished.".to_owned() };
            rows[i].result = format!("Changes, but out of sequence: {after}. Kept as reported; Schedule Health lists it for review.{extra}");
        }
    }

    let mut counts = Counts { rows: rows.len(), ..Counts::default() };
    for r in &rows {
        match r.kind {
            ResultKind::Changes => counts.values_change += 1,
            ResultKind::Unchanged => counts.unchanged += 1,
            ResultKind::NeedsYou => counts.need_you += 1,
            ResultKind::NotRead => {
                counts.need_you += 1;
                counts.not_read += 1;
            }
        }
        if r.out_of_sequence {
            counts.out_of_sequence += 1;
            counts.need_you += 1;
        }
    }
    let assignment_dates = assignment_notes(&ctx.state.document, &edits);
    counts.activities_changing = edits.len();
    counts.notes = activity_notes.len();
    let unique: BTreeSet<&str> = edits.iter().map(|e| e.activity.as_str()).collect();
    debug_assert_eq!(unique.len(), edits.len());
    notes.sort_by_key(|n| n.kind != NoteKind::NeedsYou);
    Ok(ImportPreview {
        file: file.into(),
        refused: None,
        belongs,
        suggested_data_date: suggested,
        new_data_date: moved,
        notes,
        counts,
        rows,
        activity_notes,
        assignment_dates,
        edits,
        footer: "Notes go into each activity's Notebook. Nothing changes until you choose Apply. Then schedule (F9).".into(),
    })
}

/// The actual start and finish of each resource assignment kept in the project's imported file (TASKRSRC), by Activity ID.
fn retained_assignment_dates(doc: &sam_domain::workspace::ProjectDocument) -> BTreeMap<String, Vec<(String, String)>> {
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let Some(source) = doc.source_xer.as_ref() else { return out };
    let Ok(encoding) = sam_exchange::TextEncoding::parse(&source.encoding) else { return out };
    let Ok(parsed) = sam_exchange::XerDocument::parse_as_compat_loads_shared(&source.bytes, encoding) else { return out };
    let xer = &parsed.0;
    let (Ok(task), Ok(rsrc)) = (xer.table("TASK"), xer.table("TASKRSRC")) else { return out };
    let (Ok(task_id), Ok(code), Ok(row_task)) = (task.field("task_id"), task.field("task_code"), rsrc.field("task_id")) else { return out };
    let codes: BTreeMap<&str, &str> = task.rows.iter().map(|r| (r[task_id].trim(), r[code].trim())).collect();
    let (start, finish) = (rsrc.field("act_start_date").ok(), rsrc.field("act_end_date").ok());
    for r in &rsrc.rows {
        if let Some(activity) = codes.get(r[row_task].trim()) {
            let cell = |i: Option<usize>| i.and_then(|i| r.get(i)).map(|v| v.trim().to_owned()).unwrap_or_default();
            out.entry((*activity).to_owned()).or_default().push((cell(start), cell(finish)));
        }
    }
    out
}

/// What the export's rule gives the imported file's assignment rows of one activity (sam_exchange source_schedule
/// `follow_row_dates`): a start where there is none once the activity has started, the activity's finish where there is
/// no valid one of their own once it finishes, and no dates when it is back at Not Started.
fn retained_follow(rows: &[(String, String)], status: &str, finish: Option<&str>) -> crate::assignments::FollowedProgress {
    let mut done = crate::assignments::FollowedProgress::default();
    for (start, end) in rows {
        match status {
            "not_started" => {
                if !start.is_empty() || !end.is_empty() {
                    done.dates_cleared += 1;
                }
            }
            "in_progress" => {
                if start.is_empty() {
                    done.start_filled += 1;
                }
            }
            "completed" => {
                if start.is_empty() {
                    done.start_filled += 1;
                }
                let valid = !start.is_empty() && !end.is_empty() && end.get(..16) >= start.get(..16);
                if !valid && finish.is_some() {
                    done.finish_filled += 1;
                }
            }
            _ => {}
        }
    }
    done
}

/// R25-RESPROG: for each activity whose progress the sheet changes, what its resource assignments take from it, by the
/// same function the progress edit uses (`assignments::follow_activity_progress`, run here on a copy).
fn assignment_notes(doc: &sam_domain::workspace::ProjectDocument, edits: &[ActivityEdit]) -> Vec<AssignmentDatesNote> {
    let mut out = Vec::new();
    let retained = retained_assignment_dates(doc);
    for edit in edits {
        let Some(p) = &edit.progress else { continue };
        let Some(a) = doc.input.activities.iter().find(|a| a.id == edit.activity) else { continue };
        let mut units_changed = 0usize;
        let mut unit_lines: Vec<String> = Vec::new();
        let done = if a.resources.is_empty() {
            // End test pass (4 Dec 2026): an imported project keeps its assignments in the imported file's own rows, and
            // the export gives them the activity's dates by the same rule (sam_exchange source_schedule follow_row_dates);
            // the preview says so for them too (the airport sample's BA-P1-10 had no line).
            let Some(rows) = retained.get(&edit.activity) else { continue };
            // Only when the sheet changes the activity's status or actual dates (a later week's remaining days alone give
            // its assignments nothing new).
            if a.status == p.status && a.actual_start == p.actual_start && a.actual_finish == p.actual_finish {
                continue;
            }
            retained_follow(rows, &p.status, p.actual_finish.as_deref())
        } else {
            let mut copy = a.clone();
            let (before_status, before_finish) = (copy.status.clone(), copy.actual_finish.clone());
            copy.status.clone_from(&p.status);
            copy.actual_start.clone_from(&p.actual_start);
            copy.actual_finish.clone_from(&p.actual_finish);
            copy.remaining_duration_hours = Some(p.remaining_duration_hours);
            // R27-TYPEDPROG: the same two steps the progress edit takes, so the units that move are the ones it moves.
            let old_remaining = i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes());
            if crate::assignments::remaining_duration_edit(&mut copy, old_remaining).is_err() { continue; }
            let Ok(done) = crate::assignments::follow_activity_progress(&mut copy, &before_status, before_finish.as_deref(), true) else { continue };
            for (was, now) in a.resources.iter().zip(&copy.resources) {
                let (Ok(was), Ok(now)) = (sam_domain::assignments::ResourceAssignment::read(was), sam_domain::assignments::ResourceAssignment::read(now)) else { continue };
                // A finished activity's cleared units have their own line (remaining_cleared); the moved ones are listed here.
                if was.remaining_units_hours != now.remaining_units_hours && !(p.status == "completed" && sam_domain::assignments::zero_hours(&now.remaining_units_hours)) {
                    units_changed += 1;
                    unit_lines.push(format!("{}'s remaining units go from {} to {} hours", now.resource_id, was.remaining_units_hours, now.remaining_units_hours));
                } else if was.remaining_units_per_hour != now.remaining_units_per_hour && !(p.status == "completed") {
                    units_changed += 1;
                    let rate = |r: &Option<String>| r.clone().unwrap_or_else(|| "the planned Units/Time".into());
                    unit_lines.push(format!("{}'s remaining Units/Time goes from {} to {}", now.resource_id, rate(&was.remaining_units_per_hour), rate(&now.remaining_units_per_hour)));
                }
            }
            done
        };
        if done.is_empty() && units_changed == 0 {
            continue;
        }
        let day = |text: &Option<String>| text.as_deref().and_then(iso_date).map(date_text).unwrap_or_default();
        let many = |n: usize| if n == 1 { "1 resource assignment".to_owned() } else { format!("{n} resource assignments") };
        let mut parts: Vec<String> = Vec::new();
        match (done.start_filled > 0, done.finish_filled > 0) {
            (true, true) => {
                let n = done.start_filled.max(done.finish_filled);
                parts.push(format!(
                    "{} {} the activity's actual start, {}, and actual finish, {}.", many(n), if n == 1 { "takes" } else { "take" }, day(&p.actual_start), day(&p.actual_finish)))
            }
            (true, false) => parts.push(format!(
                "{} {} the activity's actual start, {}.", many(done.start_filled), if done.start_filled == 1 { "takes" } else { "take" }, day(&p.actual_start))),
            (false, true) => parts.push(format!(
                "{} {} the activity's actual finish, {}.", many(done.finish_filled), if done.finish_filled == 1 { "takes" } else { "take" }, day(&p.actual_finish))),
            (false, false) => {}
        }
        if done.remaining_cleared > 0 {
            parts.push(format!("{}'s remaining units become 0 because the activity finishes.", many(done.remaining_cleared)));
        }
        if done.dates_cleared > 0 {
            parts.push(format!("{} {} actual dates removed.", many(done.dates_cleared), if done.dates_cleared == 1 { "has its" } else { "have their" }));
        }
        if units_changed > 0 {
            parts.push(format!("{}.", unit_lines.join("; ")));
        }
        let assignments = done.start_filled.max(done.finish_filled).max(done.remaining_cleared).max(done.dates_cleared).max(units_changed);
        out.push(AssignmentDatesNote {
            activity: edit.activity.clone(),
            name: doc.activity_names.get(&edit.activity).cloned().unwrap_or_default(),
            assignments,
            take_start: done.start_filled,
            take_finish: done.finish_filled,
            remaining_cleared: done.remaining_cleared,
            dates_cleared: done.dates_cleared,
            units_changed,
            text: format!("{}: {}", edit.activity, parts.join(" ")),
        });
    }
    out
}

/// The same from a file on disk (read only; the file is never written).
pub fn preview_file(state: &ProjectState, revision: i64, path: &std::path::Path) -> Result<ImportPreview> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    preview(state, revision, &bytes, &path.display().to_string())
}

/// `preview_file` against a new data date (see `preview_at`).
pub fn preview_file_at(state: &ProjectState, revision: i64, path: &std::path::Path, new_data_date: Option<&str>) -> Result<ImportPreview> {
    let bytes = std::fs::read(path).map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    preview_at(state, revision, &bytes, &path.display().to_string(), new_data_date)
}

/// The finish or the remaining duration cannot be judged before the start is right, and its row says what is wrong with it.
const START_FIRST: &str = "The Actual Start needs you first: see its row.";

/// Answers given on a phone (phone.rs), as filled rows: the row number is the answer's place in what was sent.
pub(super) fn preview_answers(state: &ProjectState, revision: i64, sent: &super::phone::Sent, new_data_date: Option<&str>) -> Result<ImportPreview> {
    let doc = &state.document;
    let mut belongs = empty_belongs(state, revision);
    (belongs.sheet_project_id, belongs.sheet_project_name) = (doc.input.project.id.clone(), doc.name.clone());
    (belongs.sheet_data_date, belongs.sheet_revision) = (sent.data_date.clone(), Some(sent.revision));
    (belongs.this_project, belongs.fingerprint_found, belongs.revision_matches) = (true, true, sent.revision == revision);
    let now = parse_stamp(&doc.input.project.data_date).ok_or("The project's data date is not a date.")?;
    let then = parse_stamp(&sent.data_date);
    belongs.data_date_matches = then == Some(now);
    let mut notes = Vec::new();
    if belongs.data_date_matches {
        belongs.text = format!("{} answered on a phone, at data date {}.", sent.from, date_text(now.date()));
    } else {
        let asked = then.map_or_else(|| sent.data_date.clone(), |d| date_text(d.date()));
        belongs.text = format!("{} answered on a phone. It was asked for at data date {asked}, and the project is at {} now.", sent.from, date_text(now.date()));
    }
    if !belongs.revision_matches { notes.push(PreviewNote { kind: NoteKind::Info, text: "The project has been saved since this was asked for. The answers are compared with the project as it is now.".into() }); }
    let date = |text: &Option<String>| text.as_deref().map_or(Cell::Empty, |t| iso_date(t).map_or_else(|| Cell::Bad(t.to_owned()), Cell::Value));
    let names: BTreeMap<&str, &str> = sent.tasks.iter().map(|t| (t.activity.as_str(), t.name.as_str())).collect();
    let filled = sent.answers.iter().enumerate().map(|(n, a)| Filled {
        sheet: sent.from.clone(),
        row: n as u32 + 1,
        activity: a.activity.clone(),
        sheet_name: names.get(a.activity.as_str()).map(|name| (*name).to_owned()).unwrap_or_default(),
        actual_start: date(&a.started),
        actual_finish: date(&a.finished),
        remaining: a.left.filter(|_| a.finished.is_none()).map_or(Cell::Empty, Cell::Value),
        percent: Cell::Empty,
        note: a.note.as_deref().map(str::trim).filter(|note| !note.is_empty()).map(str::to_owned),
    }).filter(Filled::any).collect();
    compare(state, revision, &sent.from, belongs, notes, filled, None, new_data_date)
}

/// Whether SAM takes an activity's progress from a sheet or a phone at all: not when it comes from others, or from assignments.
pub(super) fn takes_progress(a: &Activity) -> bool {
    !derived_type(&a.activity_type) && (a.resources.is_empty() || matches!(a.activity_type.as_str(), "resource_dependent" | "task_dependent"))
}
