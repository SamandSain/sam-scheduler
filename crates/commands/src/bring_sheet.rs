//! A schedule kept in a spreadsheet or a CSV file, as a project (bring.rs): the sheet whose headings name activities and their times, read by
//! the same rules as rows pasted from Excel (pasted_rows.rs). A row that only names something, with no time, date or link, is the title of
//! the rows under it. A sheet with other headings, or none, is read as a person says (`Columns`), who sees its first rows and what SAM takes
//! them for (`offers`); what was said once holds for every sheet with the same headings (`Remembered`). Nothing is written.
use crate::{Command, Result, Session, pasted_rows::{Kind, MOST_COLUMNS, MOST_ROWS, Pasted, Reading, Unit, used}};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How far down a sheet its headings may stand, below a title and what else people write there.
const HEADINGS_WITHIN: usize = 25;
/// What a sheet that is no schedule gets, the same words as any other file.
pub const NOT_ONE: &str = "It is not a schedule SAM reads.";

/// How many rows and letters of a sheet a person sees who says what its columns hold.
const SHOWN_ROWS: usize = 15;
const SHOWN_LETTERS: usize = 60;

/// What each column of a sheet holds, as a person says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Columns {
    /// The sheet's name in its workbook; nothing for a CSV file.
    #[serde(default)]
    pub sheet: String,
    /// The first row that is read, the sheet's first being 0: its headings, or its first activity.
    pub from: usize,
    pub headings: bool,
    pub kinds: Vec<Kind>,
    /// What a plain number in the Duration column counts.
    pub unit: Unit,
    pub day_first: bool,
}

/// What was said before, by the headings it was said about (`Columns::key`).
pub type Remembered = BTreeMap<String, Columns>;

/// A sheet a person can say the columns of, with what SAM takes them for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offer {
    /// How many rows it has, and the first of them.
    pub rows: usize,
    pub first: Vec<Vec<String>>,
    pub columns: Columns,
    /// The dates of each column, for the one question a person has to answer about them.
    pub days: Vec<Days>,
    /// Whether the day stands first, as far as the sheet tells: its dates themselves, or how they fit the durations and each other. None: only
    /// the person knows.
    pub day_first: Option<bool>,
    /// SAM reads this sheet without being told.
    pub known: bool,
}

/// `either`: a date of the column that can be read both ways. `day_first`: which way it is, where another date of the column says so.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Days { pub either: Option<String>, pub day_first: Option<bool> }

impl Columns {
    /// Whether a sheet can be read this way at all.
    pub fn check(&self) -> Result<()> {
        if self.kinds.is_empty() || self.kinds.len() > MOST_COLUMNS { return Err(format!("A sheet has 1 to {MOST_COLUMNS} columns here.")); }
        if !self.kinds.contains(&Kind::Name) { return Err("Say which column holds the activity names.".into()); }
        for kind in Kind::ALL { if kind != Kind::Unused && self.kinds.iter().filter(|k| **k == kind).count() > 1 { return Err(format!("Two columns are {}. Choose one of them.", kind.label())); } }
        Ok(())
    }

    /// What tells sheets with these headings from all others. None: the sheet has no headings, so nothing can be known again.
    pub fn key(&self, name: &str, bytes: &[u8]) -> Result<Option<String>> {
        if !self.headings { return Ok(None); }
        Ok(sheets(name, bytes)?.into_iter().find(|(sheet, _)| *sheet == self.sheet).and_then(|(_, rows)| rows.get(self.from).and_then(|row| headings_key(row))))
    }
}

/// Headings are the same however they are spaced and written.
fn headings_key(row: &[String]) -> Option<String> {
    let mut cells: Vec<String> = row.iter().map(|cell| cell.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()).collect();
    while cells.last().is_some_and(String::is_empty) { cells.pop(); }
    (cells.iter().filter(|cell| !cell.is_empty()).count() > 1).then(|| sam_domain::sha256(cells.join("\u{1f}").as_bytes()))
}

/// The sheets of a workbook, or the one of a CSV file, as people read them.
fn sheets(name: &str, bytes: &[u8]) -> Result<Vec<(String, Vec<Vec<String>>)>> {
    let sheets = if bytes.starts_with(b"PK\x03\x04") { sam_exchange::xlsx::sheets_text(bytes)? } else if crate::bring::kind(name) == Some("csv") { vec![(String::new(), csv(&text(bytes)))] } else { vec![] };
    Ok(sheets.into_iter().map(|(sheet, rows)| (sheet, rows.into_iter().map(|row| row.into_iter().map(plain).collect()).collect())).collect())
}

/// The sheets of a file whose columns a person can say, the longest first. Empty: it has no table.
pub fn offers(name: &str, bytes: &[u8]) -> Result<Vec<Offer>> {
    let mut out: Vec<Offer> = sheets(name, bytes)?.into_iter().filter_map(|(sheet, rows)| {
        let (pasted, reading, known) = match table(&rows) { Some((pasted, reading)) => (pasted, reading, true), None => { let (pasted, reading) = likely(&rows)?; (pasted, reading, false) } };
        let short = |cell: &String| if cell.chars().count() > SHOWN_LETTERS { cell.chars().take(SHOWN_LETTERS - 1).chain(['\u{2026}']).collect() } else { cell.clone() };
        // As far down as the headings stand, and some rows more.
        let shown = SHOWN_ROWS.max(pasted.lines[0].at + 6);
        let day_first = way(&pasted, &reading);
        Some(Offer {
            rows: rows.len(), known, day_first,
            days: (0..pasted.columns).map(|n| { let (either, day_first) = pasted.days(n, reading.headings); Days { either: either.map(str::to_owned), day_first } }).collect(),
            first: rows.iter().take(shown).map(|row| (0..pasted.columns).map(|n| row.get(n).map(short).unwrap_or_default()).collect()).collect(),
            columns: Columns { sheet, from: pasted.lines[0].at, headings: reading.headings, kinds: reading.kinds, unit: reading.unit, day_first: day_first.unwrap_or(reading.day_first) },
        })
    }).collect();
    out.sort_by_key(|offer| (std::cmp::Reverse(offer.known), std::cmp::Reverse(offer.rows)));
    Ok(out)
}

/// Whether the day stands first in the dates of a sheet, as far as it tells.
fn way(pasted: &Pasted, reading: &Reading) -> Option<bool> {
    pasted.day_first(&reading.kinds, reading.headings).or_else(|| pasted.day_first_by_fit(&crate::new_document("SHEET", "Sheet", "2027-01-04 08:00").ok()?, reading))
}

/// The rows of a sheet whose headings say nothing to SAM: from the first row on that is filled like the others, below what people write
/// above a table.
fn likely(rows: &[Vec<String>]) -> Option<(Pasted, Reading)> {
    let filled: Vec<usize> = rows.iter().take(HEADINGS_WITHIN * 2).map(|row| row.iter().take(MOST_COLUMNS).filter(|cell| !cell.trim().is_empty()).count()).collect();
    let most = *filled.iter().max()?;
    let from = filled.iter().position(|n| *n > 1 && *n * 2 >= most)?;
    let pasted = Pasted::of(rows[from..].iter().cloned(), from).filter(|pasted| pasted.lines.len() > 1)?;
    // Words over numbers and dates are headings, also in a language SAM has no words for.
    let words = |line: &crate::pasted_rows::Line| line.cells.iter().filter(|cell| !cell.is_empty()).all(|cell| !cell.chars().any(|c| c.is_ascii_digit()));
    let below = words(&pasted.lines[0]) && pasted.lines.iter().skip(1).any(|line| !words(line));
    let reading = if below { pasted.told_below(false) } else { pasted.told(false) };
    Some((pasted, reading))
}

/// The rows as a person said they are to be read.
fn as_said(rows: &[Vec<String>], columns: &Columns) -> Result<(Pasted, Reading)> {
    columns.check()?;
    let mut pasted = rows.get(columns.from..).and_then(|rows| Pasted::of(rows.iter().cloned(), columns.from)).ok_or("There are no rows from there on.")?;
    // A column nobody saw, because the first rows leave it empty, is not used.
    let mut kinds = columns.kinds.clone();
    if kinds.len() > pasted.columns { for line in &mut pasted.lines { line.cells.resize(kinds.len(), String::new()); } pasted.columns = kinds.len(); }
    kinds.resize(pasted.columns, Kind::Unused);
    // Dates that say themselves which way they are written are believed first: what was said was perhaps said about another file.
    let day_first = pasted.day_first(&kinds, columns.headings).unwrap_or(columns.day_first);
    Ok((pasted, Reading { kinds, headings: columns.headings, unit: columns.unit, day_first }))
}

pub(crate) struct Sheet {
    pub session: Session,
    /// The sheet's own dates of each activity, as whole working days.
    pub there: BTreeMap<String, (String, String)>,
    /// Cells that could not be read, named by row; the activity is there without them.
    pub unread: Vec<String>,
}

/// `name`: the file's, for a project that has no other. `said`: what a person said about this file; `remembered`: about others before it.
pub(crate) fn read(name: &str, bytes: &[u8], said: Option<&Columns>, remembered: &Remembered) -> Result<Sheet> {
    let sheets = sheets(name, bytes)?;
    // What a sheet's columns hold: `kinds` all of them, the reading only what the dates are worked out from.
    let took = |sheet: &str, (pasted, mut reading): (Pasted, Reading), kinds: Vec<Kind>| { reading.kinds = used(reading.kinds); (sheet.to_owned(), pasted, reading, kinds) };
    let best = if let Some(columns) = said {
        let (sheet, rows) = sheets.iter().find(|(sheet, _)| *sheet == columns.sheet).ok_or("The sheet is no longer in this file.")?;
        let table = as_said(rows, columns)?;
        let kinds = table.1.kinds.clone();
        Some(took(sheet, table, kinds))
    } else {
        // The sheet with the most activities is the schedule; the others are lists, prices, or an older one.
        sheets.iter().filter_map(|(sheet, rows)| {
            let known = (!remembered.is_empty()).then(|| rows.iter().take(HEADINGS_WITHIN * 2).enumerate().find_map(|(from, row)| Some(Columns { from, ..remembered.get(&headings_key(row)?)?.clone() }))).flatten();
            let table = match known { Some(columns) => as_said(rows, &columns).ok().map(|t| { let kinds = t.1.kinds.clone(); (t, kinds) }), None => table(rows).map(|mut t| { if let Some(first) = way(&t.0, &t.1) { t.1.day_first = first; } let kinds = t.1.kinds.clone(); (t, kinds) }) };
            table.map(|(t, kinds)| took(sheet, t, kinds))
        }).max_by_key(|(_, pasted, ..)| pasted.lines.len())
    };
    let Some((sheet, pasted, reading, kinds)) = best else { return Err(NOT_ONE.into()) };
    let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem).trim();
    let title = if stem.is_empty() { sheet.as_str() } else { stem };
    let dates = pasted.dates(&kinds, &reading);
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
fn table(rows: &[Vec<String>]) -> Option<(Pasted, Reading)> {
    (0..rows.len().min(HEADINGS_WITHIN)).find_map(|from| {
        let pasted = Pasted::of(rows[from..].iter().cloned(), from)?;
        // The first row looked at has to be the headings themselves.
        if pasted.lines.first()?.at != from { return None; }
        let mut reading = pasted.told(false);
        if let Some(first) = pasted.days_first() { reading.day_first = first; }
        (reading.headings && pasted.is_schedule()).then_some((pasted, reading))
    })
}

/// A day Excel keeps as a number, as a date people read.
fn plain(cell: String) -> String {
    let Some(serial) = cell.strip_prefix("excel-date:").and_then(|n| n.parse::<f64>().ok()) else { return cell };
    if !(1. ..=200_000.).contains(&serial) { return String::new(); }
    NaiveDate::from_ymd_opt(1899, 12, 30).and_then(|day| day.checked_add_days(chrono::Days::new(serial as u64))).map_or(String::new(), |day| day.to_string())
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
