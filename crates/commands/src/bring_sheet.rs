//! A schedule kept in a spreadsheet or a CSV file, as a project (bring.rs): the sheet whose headings name activities and their times, read by
//! the same rules as rows pasted from Excel (pasted_rows.rs). A row that only names something, with no time, date or link, is the title of
//! the rows under it. Nothing is written.
use crate::{Command, Result, Session, pasted_rows::{MOST_ROWS, Pasted, Reading}};
use chrono::{Days, NaiveDate};
use std::collections::{BTreeMap, BTreeSet};

/// How far down a sheet its headings may stand, below a title and what else people write there.
const HEADINGS_WITHIN: usize = 25;
/// What a sheet that is no schedule gets, the same words as any other file.
pub const NOT_ONE: &str = "It is not a schedule SAM reads.";

pub(crate) struct Sheet {
    pub session: Session,
    /// The sheet's own dates of each activity, as whole working days.
    pub there: BTreeMap<String, (String, String)>,
    /// Cells that could not be read, named by row; the activity is there without them.
    pub unread: Vec<String>,
}

/// `name`: the file's, for a project that has no other. `ending`: "xlsx" or "csv".
pub(crate) fn read(name: &str, ending: &str, bytes: &[u8]) -> Result<Sheet> {
    let sheets = if ending == "csv" { vec![(String::new(), csv(&text(bytes)))] } else { sam_exchange::xlsx::sheets_text(bytes)? };
    // The sheet with the most activities is the schedule; the others are lists, prices, or an older one.
    let best = sheets.into_iter().filter_map(|(sheet, rows)| table(rows).map(|(pasted, reading)| (sheet, pasted, reading))).max_by_key(|(_, pasted, _)| pasted.lines.len());
    let Some((sheet, pasted, reading)) = best else { return Err(NOT_ONE.into()) };
    let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem).trim();
    let title = if stem.is_empty() { sheet.as_str() } else { stem };
    let dates = pasted.dates(&reading);
    let first = dates.iter().filter_map(|(_, start, finish)| start.or(*finish)).min();
    let start = first.unwrap_or_else(|| chrono::Utc::now().date_naive());
    let mut session = Session::new(crate::new_document(&id_of(title), title, &format!("{start} 08:00"))?)?;
    if pasted.lines.len() > MOST_ROWS { return Err(format!("The sheet has {} rows. SAM imports sheets of up to {MOST_ROWS}.", pasted.lines.len())); }
    let plan = pasted.plan(session.document(), &reading)?;
    let mut unread: Vec<String> = plan.rows.iter().flat_map(|row| row.problems.iter().map(|(_, why)| format!("Row {}: {why}", row.line + 1))).collect();
    // A row that names a part of the work, and no work.
    let titles: BTreeSet<usize> = {
        let named: BTreeSet<&str> = plan.rows.iter().flat_map(|row| &row.links).map(|link| link.from.as_str()).collect();
        let dated: BTreeSet<usize> = dates.iter().filter(|(_, start, finish)| start.is_some() || finish.is_some()).map(|(line, ..)| *line).collect();
        plan.rows.iter().filter(|row| row.usual && row.links.is_empty() && row.problems.is_empty() && !named.contains(row.id.as_str()) && !dated.contains(&row.line)).map(|row| row.line).collect()
    };
    // A sheet where most rows have no time at all is a list of tasks whose times are still to come: then nothing is a title.
    let titles = if titles.len() * 2 < plan.rows.len() { titles } else { BTreeSet::new() };
    let (mut under, mut place) = (BTreeMap::new(), None);
    for row in &plan.rows {
        if titles.contains(&row.line) {
            let id = format!("{}", under.len() + 1);
            session.execute(Command::AddWbs { id: id.clone(), name: row.name.clone(), parent: "ROOT".into() })?;
            under.insert(id.clone(), BTreeSet::new());
            place = Some(id);
        } else if let Some(rows) = place.as_ref().and_then(|place| under.get_mut(place)) { rows.insert(row.id.clone()); }
    }
    let mut rows = plan;
    rows.rows.retain(|row| !titles.contains(&row.line));
    if rows.rows.is_empty() { return Err(NOT_ONE.into()); }
    let by_line: BTreeMap<usize, String> = rows.rows.iter().map(|row| (row.line, row.id.clone())).collect();
    session.execute(rows.change("ROOT").into())?;
    // Each activity under its title.
    let mut document = session.document().clone();
    for activity in &mut document.input.activities { if let Some((part, _)) = under.iter().find(|(_, rows)| rows.contains(&activity.id)) { activity.wbs.clone_from(part); } }
    document.settings.automatic_scheduling = true;
    let mut session = Session::new(document)?;
    let calendar = session.document().input.calendar.clone();
    let from = calendar.work_intervals.first().map_or("08:00", |i| i[0].as_str()).to_owned();
    let to = calendar.work_intervals.last().map_or("17:00", |i| i[1].as_str()).to_owned();
    let there = dates.into_iter().filter_map(|(line, start, finish)| Some((by_line.get(&line)?.clone(), (format!("{} {from}", start?), format!("{} {to}", finish?))))).collect();
    // Its dates are there at once, as they were in the sheet. A sheet SAM cannot calculate stays without, and says why.
    if session.schedule().is_err() { unread.push("SAM could not calculate the dates yet.".into()); }
    session.undo.clear();
    Ok(Sheet { session, there, unread })
}

/// The rows from the headings on, when the headings name activities and their times.
fn table(rows: Vec<Vec<String>>) -> Option<(Pasted, Reading)> {
    let rows: Vec<Vec<String>> = rows.into_iter().map(|row| row.into_iter().map(plain).collect()).collect();
    (0..rows.len().min(HEADINGS_WITHIN)).find_map(|from| {
        let pasted = Pasted::of(rows[from..].iter().cloned(), from)?;
        // The first row looked at has to be the headings themselves.
        if pasted.lines.first()?.at != from { return None; }
        let mut reading = pasted.guess(false);
        if let Some(first) = pasted.days_first() { reading.day_first = first; }
        (reading.headings && pasted.is_schedule()).then_some((pasted, reading))
    })
}

/// A day Excel keeps as a number, as a date people read.
fn plain(cell: String) -> String {
    let Some(serial) = cell.strip_prefix("excel-date:").and_then(|n| n.parse::<f64>().ok()) else { return cell };
    if !(1. ..=200_000.).contains(&serial) { return String::new(); }
    NaiveDate::from_ymd_opt(1899, 12, 30).and_then(|day| day.checked_add_days(Days::new(serial as u64))).map_or(String::new(), |day| day.to_string())
}

/// The text of a CSV file: UTF-8, UTF-16 with its mark, or the old Windows letters.
fn text(bytes: &[u8]) -> String {
    let wide = |pair: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|b| pair([b[0], b[1]])).collect::<Vec<_>>());
    if bytes.starts_with(&[0xff, 0xfe]) { return wide(u16::from_le_bytes); }
    if bytes.starts_with(&[0xfe, 0xff]) { return wide(u16::from_be_bytes); }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned())
}

/// The cells of a CSV file. What stands between them is the mark that most lines have: a comma, a semicolon or a tab.
fn csv(text: &str) -> Vec<Vec<String>> {
    let head: Vec<&str> = text.lines().take(30).collect();
    let between = [',', ';', '\t'].into_iter().max_by_key(|mark| head.iter().map(|line| line.matches(*mark).count().min(60)).sum::<usize>()).unwrap_or(',');
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => { cell.push('"'); letters.next(); }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            _ if quoted => cell.push(c),
            '\r' => {}
            '\n' => { row.push(std::mem::take(&mut cell)); rows.push(std::mem::take(&mut row)); }
            _ if c == between => row.push(std::mem::take(&mut cell)),
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() { row.push(cell); rows.push(row); }
    rows
}

/// A project ID out of a file's name.
fn id_of(title: &str) -> String {
    let id: String = title.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '-' }).collect();
    let id: String = id.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-").chars().take(20).collect();
    let id = id.trim_matches('-');
    if id.is_empty() { "SHEET".into() } else { id.into() }
}
