//! Rows copied in Excel, or in any other table, as new activities (Edit > Paste; drawn on design\next-ideas, "go everything" of
//! 25 Dec 2026): which column is what, how long each activity takes, and what comes before what. Nothing is changed here. `plan`
//! says what would be added, and `Plan::change` is one change of the activity network, so a paste is one step to undo and reaches
//! a shared server as one preview.
use crate::{Result, activity_network::Change, editing_batches::{Before, NewActivity}};
use chrono::{Days, NaiveDate};
use sam_domain::{schedule::{Calendar, Hours, SignedHours}, workspace::ProjectDocument};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most rows one paste adds, so a whole sheet marked by mistake does not become a project.
pub const MOST_ROWS: usize = 2_000;
pub(crate) const MOST_COLUMNS: usize = 60;
const DAY: &str = "%Y-%m-%d";

/// What a column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind { Unused, Number, Id, Name, Duration, Predecessors, Start, Finish }

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Name, Kind::Id, Kind::Duration, Kind::Predecessors, Kind::Start, Kind::Finish, Kind::Number, Kind::Unused];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Unused => "Not used", Kind::Number => "Row number", Kind::Id => "Activity ID", Kind::Name => "Activity Name",
            Kind::Duration => "Duration", Kind::Predecessors => "Predecessors", Kind::Start => "Start", Kind::Finish => "Finish",
        }
    }
}

/// What a plain number in the Duration column counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit { Hours, Days, Weeks }

/// One copied row that holds something. `at` is its place in what was copied, empty rows counted, because people name rows by
/// the numbers beside the sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line { pub at: usize, pub cells: Vec<String> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pasted { pub lines: Vec<Line>, pub columns: usize }

/// How the rows are read. SAM proposes it (`Pasted::guess`) and the person can change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading { pub kinds: Vec<Kind>, pub headings: bool, pub unit: Unit, pub day_first: bool }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link { pub from: String, pub kind: &'static str, pub lag: SignedHours }

/// One activity to add. `problems` names the column of a cell that could not be read, and why; the activity is added without it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    pub id: String,
    pub name: String,
    pub duration: Hours,
    /// The row says no duration, so it takes the project's usual one.
    pub usual: bool,
    pub links: Vec<Link>,
    pub start: Option<String>,
    /// Why the row does not keep the Activity ID it brought.
    pub renumbered: Option<String>,
    pub problems: Vec<(usize, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan { pub rows: Vec<Row>, /** Rows that hold something but no name. */ pub nameless: usize }

impl Pasted {
    /// The rows of a copied text. None when it is one cell, or no table at all.
    pub fn read(text: &str) -> Option<Self> { Self::of(split(text), 0) }

    /// The rows of a sheet, the first of which stands at `first` there.
    pub(crate) fn of(rows: impl IntoIterator<Item = Vec<String>>, first: usize) -> Option<Self> {
        let mut lines: Vec<Line> = rows.into_iter().enumerate()
.map(|(at, cells)| Line { at: first + at, cells: cells.iter().take(MOST_COLUMNS).map(|cell| cell.split_whitespace().collect::<Vec<_>>().join(" ")).collect() })
.filter(|line| line.cells.iter().any(|cell| !cell.is_empty())).collect();
        let columns = lines.iter().map(|line| line.cells.iter().rposition(|cell| !cell.is_empty()).map_or(0, |n| n + 1)).max()?;
        for line in &mut lines { line.cells.resize(columns, String::new()); }
        (lines.len() > 1 || columns > 1).then_some(Self { lines, columns })
    }

    fn column(&self, n: usize, headings: bool) -> impl Iterator<Item = &str> { self.lines.iter().skip(usize::from(headings)).map(move |line| line.cells[n].as_str()) }

    /// What SAM takes the columns for: by their headings, and where there are none by what stands in them. `day_first` is how the
    /// person writes dates, for the ones that could be read both ways.
    pub fn guess(&self, day_first: bool) -> Reading {
        let all = self.told(day_first);
        Reading { kinds: used(all.kinds), ..all }
    }

    /// `guess`, with the dates SAM has no use for too: what a person starts from who says it themselves.
    pub(crate) fn told(&self, day_first: bool) -> Reading {
        let named: Vec<Option<(Kind, Option<Unit>)>> = self.lines[0].cells.iter().map(|cell| heading(cell)).collect();
        // One word that is a heading somewhere can also be an activity's name, so a row of headings has two, or is all there is.
        let filled = self.lines[0].cells.iter().filter(|cell| !cell.is_empty()).count();
        let known = named.iter().flatten().count();
        let headings = self.lines.len() > 1 && (known > 1 || known == 1 && filled == 1);
        let mut kinds = vec![Kind::Unused; self.columns];
        let mut unit = None;
        if headings {
            for (n, found) in named.iter().enumerate() {
                let Some((kind, says)) = *found else { continue };
                if kinds.contains(&kind) { continue; }
                kinds[n] = kind;
                if kind == Kind::Duration { unit = says; }
            }
            // A column headed "ID" with 1, 2, 3 numbers the rows; those are no Activity IDs.
            if let Some(n) = kinds.iter().position(|kind| *kind == Kind::Id) && counts(self.column(n, true)) { kinds[n] = Kind::Number; }
        }
        let free = |kinds: &[Kind], kind: Kind| !kinds.contains(&kind);
        let open = |kinds: &[Kind]| (0..self.columns).filter(|n| kinds[*n] == Kind::Unused && !(headings && named[*n].is_some())).collect::<Vec<_>>();
        let share = |n: usize, fits: &dyn Fn(&str) -> bool| {
            let (mut all, mut good) = (0, 0);
            for cell in self.column(n, headings).filter(|cell| !cell.is_empty()) { all += 1; good += usize::from(fits(cell)); }
            all > 0 && good * 10 >= all * 6
        };
        if !headings {
            if let Some(n) = open(&kinds).into_iter().next().filter(|n| self.columns > 1 && counts(self.column(*n, false))) { kinds[n] = Kind::Number; }
            for n in open(&kinds) {
                if share(n, &|cell| day(cell, day_first).is_some()) {
                    if free(&kinds, Kind::Start) { kinds[n] = Kind::Start } else if free(&kinds, Kind::Finish) { kinds[n] = Kind::Finish }
                }
            }
        }
        if free(&kinds, Kind::Name) {
            // The name is the column with the longest texts that are neither numbers nor dates nor durations.
            let letters = |n: usize| self.column(n, headings).filter(|cell| cell.chars().any(char::is_alphabetic) && span(cell, 1., 1., 1., 1.).is_none()).map(|cell| cell.chars().count()).sum::<usize>();
            if let Some(n) = open(&kinds).into_iter().filter(|n| letters(*n) > 0).max_by_key(|n| (letters(*n), std::cmp::Reverse(*n))) { kinds[n] = Kind::Name; }
        }
        if !headings {
            let numbers: Vec<usize> = open(&kinds).into_iter().filter(|n| share(*n, &|cell| span(cell, 1., 1., 1., 1.).is_some())).collect();
            let backward = |n: usize| self.column(n, false).next().is_some_and(str::is_empty) && share(n, &|cell| cell.split([',', ';']).all(looks_linked));
            let before = numbers.iter().copied().find(|n| backward(*n)).or_else(|| (numbers.len() > 1).then(|| numbers[numbers.len() - 1]).filter(|n| share(*n, &|cell| cell.split([',', ';']).all(looks_linked))))
.or_else(|| open(&kinds).into_iter().find(|n| !numbers.contains(n) && share(*n, &|cell| cell.split([',', ';']).all(looks_linked))));
            if let Some(n) = before { kinds[n] = Kind::Predecessors; }
            if let Some(n) = numbers.into_iter().find(|n| Some(*n) != before) { kinds[n] = Kind::Duration; }
            for n in open(&kinds) {
                let cells: Vec<&str> = self.column(n, false).collect();
                let each: BTreeSet<&str> = cells.iter().copied().collect();
                if free(&kinds, Kind::Id) && each.len() == cells.len() && cells.iter().all(|cell| (1..=20).contains(&cell.chars().count()) && !cell.contains(' ') && cell.chars().any(|c| c.is_ascii_digit())) { kinds[n] = Kind::Id; }
            }
        }
        let unit = unit.unwrap_or(Unit::Days);
        let day_first = self.day_first(&kinds, headings).unwrap_or(day_first);
        Reading { kinds, headings, unit, day_first }
    }

    /// Rows under headings SAM has few words for or none: a word it knows counts, and for the other columns what stands in them. A column that
    /// numbers the rows is no duration.
    pub(crate) fn told_below(&self, day_first: bool) -> Reading {
        let below = Self { lines: self.lines[1..].to_vec(), columns: self.columns };
        let mut reading = below.told(day_first);
        let long = reading.kinds.contains(&Kind::Duration);
        for (n, cell) in self.lines[0].cells.iter().enumerate() {
            let Some((kind, unit)) = heading(cell) else { continue };
            for other in &mut reading.kinds { if *other == kind { *other = Kind::Unused; } }
            reading.kinds[n] = kind;
            if let Some(unit) = unit { reading.unit = unit; }
        }
        if let Some(n) = reading.kinds.iter().position(|kind| *kind == Kind::Duration) && !reading.kinds.contains(&Kind::Number) && counts(below.column(n, false)) { reading.kinds[n] = Kind::Number; }
        if long && !reading.kinds.contains(&Kind::Duration) {
            let numbers = |n: usize| { let mut cells = below.column(n, false).filter(|cell| !cell.is_empty()).peekable(); cells.peek().is_some() && cells.all(|cell| span(cell, 1., 1., 1., 1.).is_some()) };
            if let Some(n) = (0..self.columns).find(|n| matches!(reading.kinds[*n], Kind::Unused | Kind::Id) && heading(&self.lines[0].cells[*n]).is_none() && numbers(*n)) { reading.kinds[n] = Kind::Duration; }
        }
        reading.headings = true;
        reading
    }

    /// What the headings say each column is, all of them, the ones `guess` has no use for too.
    fn headed(&self) -> Vec<Kind> {
        let mut kinds: Vec<Kind> = Vec::with_capacity(self.columns);
        for cell in &self.lines[0].cells { let kind = heading(cell).map_or(Kind::Unused, |(kind, _)| kind); kinds.push(if kinds.contains(&kind) { Kind::Unused } else { kind }); }
        kinds
    }

    /// Whether the headings are those of a schedule: what is done, and when or for how long and after what. A price list has names and days
    /// too, but nothing that comes before anything.
    pub(crate) fn is_schedule(&self) -> bool {
        let kinds = self.headed();
        let has = |kind: Kind| kinds.contains(&kind);
        has(Kind::Name) && (has(Kind::Start) && has(Kind::Finish) || has(Kind::Duration) && (has(Kind::Predecessors) || has(Kind::Start) || has(Kind::Finish)))
    }

    /// Whether dates here have the day first, as the dates say themselves.
    pub(crate) fn days_first(&self) -> Option<bool> { self.day_first(&self.headed(), true) }

    /// The dates each row has in the columns that hold them (`told`), by its place, whether or not they were used.
    pub(crate) fn dates(&self, kinds: &[Kind], reading: &Reading) -> Vec<(usize, Option<NaiveDate>, Option<NaiveDate>)> {
        let [start, finish] = [Kind::Start, Kind::Finish].map(|kind| kinds.iter().position(|k| *k == kind));
        self.lines.iter().skip(usize::from(reading.headings)).map(|line| { let of = |column: Option<usize>| column.and_then(|n| day(&line.cells[n], reading.day_first)); (line.at, of(start), of(finish)) }).collect()
    }

    /// Whether the dates say themselves which number is the day: one of them is over twelve.
    pub(crate) fn day_first(&self, kinds: &[Kind], headings: bool) -> Option<bool> {
        kinds.iter().enumerate().filter(|(_, kind)| matches!(kind, Kind::Start | Kind::Finish)).find_map(|(n, _)| self.days(n, headings).1)
    }

    /// Which way dates are meant that can all be read both ways: the way in which each start fits what comes before it and each row its own
    /// length, and where nothing tells that, the way in which they lie closer together. The other way moves work by months. None: both fit alike.
    pub(crate) fn day_first_by_fit(&self, doc: &ProjectDocument, reading: &Reading) -> Option<bool> {
        const DAY_MINUTES: i64 = 480;
        let [day, month] = [true, false].map(|day_first| {
            let reading = Reading { day_first, ..reading.clone() };
            let dates: HashMap<usize, (Option<NaiveDate>, Option<NaiveDate>)> = self.dates(&reading.kinds, &reading).into_iter().map(|(line, start, finish)| (line, (start, finish))).collect();
            let all = || dates.values().flat_map(|(start, finish)| [*start, *finish]).flatten();
            let span = (all().max()? - all().min()?).num_days();
            let (mut told, mut misfit) = (0, 0);
            let calendar = &doc.input.calendar;
            // The work between two days against what it should be; a day that lies before the one it follows is as wrong as it is early.
            let mut hold = |from: NaiveDate, until: NaiveDate, should: i64| {
                told += 1;
                misfit += if until < from { (from - until).num_days() * DAY_MINUTES + should } else { (working(calendar, from, until).unwrap_or(0) - should).abs() };
            };
            let plan = self.plan(doc, &reading).ok()?;
            let rows: HashMap<&str, &Row> = plan.rows.iter().map(|row| (row.id.as_str(), row)).collect();
            for row in &plan.rows {
                let Some((Some(start), finish)) = dates.get(&row.line).copied() else { continue };
                let length = i64::from(row.duration.minutes());
                if let Some(finish) = finish && !row.usual && reading.kinds.contains(&Kind::Duration) { hold(start, finish, length); }
                for link in row.links.iter().filter(|link| link.kind == "FS" && link.lag.minutes() == 0) {
                    let Some(before) = rows.get(link.from.as_str()).filter(|before| !before.usual) else { continue };
                    let (Some((Some(from), _)), Some(eve)) = (dates.get(&before.line).copied(), start.pred_opt()) else { continue };
                    hold(from, eve, i64::from(before.duration.minutes()));
                }
            }
            Some((told, misfit, span))
        });
        let (day, month) = (day?, month?);
        if day.0.max(month.0) > 0 && day.1 != month.1 { return Some(day.1 < month.1); }
        (day.2 != month.2).then_some(day.2 < month.2)
    }

    /// The dates of a column: one that can be read both ways, and whether the day stands first, where one of them says so.
    pub(crate) fn days(&self, n: usize, headings: bool) -> (Option<&str>, Option<bool>) {
        let mut either = None;
        for cell in self.column(n, headings) {
            let parts = date_parts(cell);
            let [Ok(a), Ok(b), Ok(_)] = [0, 1, 2].map(|n| parts.get(n).map_or(Err(()), |part| part.parse::<u32>().map_err(|_| ()))) else { continue };
            if a > 31 { continue; }
            if a > 12 { return (either, Some(true)); }
            if b > 12 { return (either, Some(false)); }
            if cell.contains('.') { return (either, Some(true)); }
            if a != b && either.is_none() { either = Some(cell); }
        }
        (either, None)
    }

    /// The activities these rows would add to `doc`, read as `reading` says.
    pub fn plan(&self, doc: &ProjectDocument, reading: &Reading) -> Result<Plan> {
        let at = |kind: Kind| reading.kinds.iter().position(|k| *k == kind);
        let Some(names) = at(Kind::Name) else { return Err("Say which column holds the activity names.".into()) };
        let lines: Vec<&Line> = self.lines.iter().skip(usize::from(reading.headings)).collect();
        let holds = |line: &Line| reading.kinds.iter().zip(&line.cells).any(|(kind, cell)| !matches!(kind, Kind::Unused | Kind::Number) && !cell.is_empty());
        let nameless = lines.iter().filter(|line| line.cells[names].is_empty() && holds(line)).count();
        let lines: Vec<&Line> = lines.into_iter().filter(|line| !line.cells[names].is_empty()).collect();
        if lines.is_empty() { return Err("There are no activity names in these rows.".into()); }
        if lines.len() > MOST_ROWS { return Err(format!("These are {} rows. One paste adds at most {MOST_ROWS}.", lines.len())); }
        let calendar = &doc.input.calendar;
        let usual = Hours::from_whole(sam_domain::project_record::effective(doc).defaults.duration_hours);
        let mut rows: Vec<Row> = Vec::with_capacity(lines.len());
        let mut ids = Ids::new(doc)?;
        // The IDs the rows bring are taken first, so a new one never takes the next row's.
        let mut brought: Vec<Option<std::result::Result<String, String>>> = lines.iter().map(|line| at(Kind::Id).map(|n| line.cells[n].as_str()).filter(|cell| !cell.is_empty()).map(|cell| ids.take(cell))).collect();
        for (n, line) in lines.iter().enumerate() {
            let (mut problems, mut renumbered) = (Vec::new(), None);
            let id = match brought[n].take() {
                Some(Ok(id)) => id,
                Some(Err(why)) => { renumbered = Some(why); ids.next()? }
                None => ids.next()?,
            };
            let mut given = None;
            if let Some(col) = at(Kind::Duration) && !line.cells[col].is_empty() {
                match reading.unit.minutes(&line.cells[col], calendar) {
                    Some(minutes) => given = Some(minutes),
                    None => problems.push((col, format!("{} is not a duration.", line.cells[col]))),
                }
            }
            let dates = [Kind::Start, Kind::Finish].map(|kind| at(kind).filter(|col| !line.cells[*col].is_empty()).and_then(|col| {
                let found = day(&line.cells[col], reading.day_first);
                if found.is_none() { problems.push((col, format!("{} is not a date.", line.cells[col]))); }
                found
            }));
            if at(Kind::Duration).is_none() && let [Some(start), Some(finish)] = dates {
                match working(calendar, start, finish) {
                    Some(minutes) => given = Some(minutes),
                    None => problems.push((at(Kind::Finish).unwrap_or_default(), "There is no working time between Start and Finish.".to_owned())),
                }
            }
            let duration = given.and_then(|minutes| minutes.try_into().ok()).map_or(usual, Hours::from_minutes);
            // Without links the start date is what holds the activity in its place.
            let start = dates[0].map(|start| format!("{} {}", start.format(DAY), doc.input.project.planned_start.get(11..16).unwrap_or("08:00"))).filter(|start| *start > doc.input.project.data_date);
            rows.push(Row { line: line.at, id, name: line.cells[names].clone(), duration, usual: given.is_none(), links: Vec::new(), start, renumbered, problems });
        }
        if let Some(col) = at(Kind::Predecessors) { self.link(doc, reading, &lines, col, at(Kind::Number), &mut rows); }
        for row in &mut rows { if !row.links.is_empty() { row.start = None; } }
        Ok(Plan { rows, nameless })
    }

    fn link(&self, doc: &ProjectDocument, reading: &Reading, lines: &[&Line], col: usize, number: Option<usize>, rows: &mut [Row]) {
        let mut by_id: HashMap<String, usize> = rows.iter().enumerate().map(|(n, row)| (row.id.to_uppercase(), n)).collect();
        // An ID that was taken already has a new one here; the rows still name it by the old one.
        if let Some(n) = reading.kinds.iter().position(|kind| *kind == Kind::Id) {
            for (row, line) in lines.iter().enumerate() { by_id.entry(line.cells[n].to_uppercase()).or_insert(row); }
        }
        by_id.remove("");
        let by_number: Option<HashMap<&str, usize>> = number.map(|n| lines.iter().enumerate().map(|(row, line)| (line.cells[n].as_str(), row)).collect());
        let there: HashMap<String, &String> = doc.activity_names.keys().map(|id| (id.to_uppercase(), id)).collect();
        let at: BTreeMap<usize, usize> = lines.iter().enumerate().map(|(row, line)| (line.at, row)).collect();
        let shift = if by_number.is_some() { 1 } else { self.shift(lines, col, &at, |name| by_id.contains_key(name) || there.contains_key(name)) };
        for (n, line) in lines.iter().enumerate() {
            for part in line.cells[col].split([',', ';']).map(str::trim).filter(|part| !part.is_empty()) {
                let find = |name: &str| -> Option<Found> {
                    let upper = name.to_uppercase();
                    if let Some(row) = by_number.as_ref().and_then(|numbers| numbers.get(name)).or_else(|| by_id.get(&upper)) { return Some(Found::Row(*row)); }
                    if let Some(id) = there.get(&upper) { return Some(Found::Here((*id).clone())); }
                    if by_number.is_some() { return None; }
                    name.parse::<usize>().ok()?.checked_sub(shift).and_then(|place| at.get(&place)).map(|row| Found::Row(*row))
                };
                let found = tie(part, find, |lag| reading.unit.lag(lag, &doc.input.calendar));
                let (from, kind, lag) = match found {
                    Tie::Is(Found::Row(row), _, _) if row == n => { rows[n].problems.push((col, format!("{part} is this row itself."))); continue; }
                    Tie::Is(Found::Row(row), kind, lag) => (rows[row].id.clone(), kind, lag),
                    Tie::Is(Found::Here(id), kind, lag) => (id, kind, lag),
                    Tie::Lag => { rows[n].problems.push((col, format!("The lag in {part} could not be read."))); continue; }
                    Tie::Nobody => { rows[n].problems.push((col, format!("{part} is no row here and no activity of the project."))); continue; }
                };
                if !rows[n].links.iter().any(|link| link.from == from) { rows[n].links.push(Link { from, kind, lag }); }
            }
        }
    }

    /// What the first copied row is called. A sheet's first row is 1, but the copied rows may stand further down, or their
    /// headings may not have been counted: the numbering under which the links make sense, each naming a row above its own.
    fn shift(&self, lines: &[&Line], col: usize, at: &BTreeMap<usize, usize>, known: impl Fn(&str) -> bool) -> usize {
        let mut names: Vec<(usize, usize)> = Vec::new();
        for line in lines {
            for part in line.cells[col].split([',', ';']).map(str::trim) {
                let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
                if !known(&part.to_uppercase()) && !known(&digits) && let Ok(number) = digits.parse() { names.push((line.at, number)); }
            }
        }
        let bad = |shift: usize| names.iter().filter(|(own, number)| !number.checked_sub(shift).is_some_and(|place| place < *own && at.contains_key(&place))).count();
        if names.is_empty() || bad(1) == 0 { return 1; }
        let most = names.iter().map(|(_, number)| *number).max().unwrap_or(1);
        // 1 is what the sheet says itself, then 0 (headings not counted), then the places further down, nearest first.
        [1, 0].into_iter().chain(2..=most).min_by_key(|shift| bad(*shift)).unwrap_or(1)
    }
}

impl Plan {
    /// The change that adds these rows under `wbs`.
    pub fn change(&self, wbs: &str) -> Change {
        Change::AddActivities { wbs: wbs.to_owned(), rows: self.rows.iter().map(|row| NewActivity {
            id: row.id.clone(), name: row.name.clone(), duration_hours: row.duration,
            // Nothing to do and no time: a moment. One that waits for something is reached when that is finished.
            activity_type: (row.duration.minutes() == 0).then(|| if row.links.is_empty() { "start_milestone" } else { "finish_milestone" }.to_owned()),
            predecessors: row.links.iter().map(|link| Before { id: link.from.clone(), relationship_type: link.kind.to_owned(), lag_hours: link.lag }).collect(),
            start: row.start.clone(),
        }).collect() }
    }

    pub fn links(&self) -> usize { self.rows.iter().map(|row| row.links.len()).sum() }
    pub fn renumbered(&self) -> usize { self.rows.iter().filter(|row| row.renumbered.is_some()).count() }
    pub fn unread(&self) -> usize { self.rows.iter().map(|row| row.problems.len()).sum() }
}

/// Dates follow from durations and links. They are used only where those are missing.
pub(crate) fn used(mut kinds: Vec<Kind>) -> Vec<Kind> {
    let (long, linked) = (kinds.contains(&Kind::Duration), kinds.contains(&Kind::Predecessors));
    let whole = kinds.contains(&Kind::Start) && kinds.contains(&Kind::Finish);
    for kind in &mut kinds {
        if *kind == Kind::Finish && (long || !whole) || *kind == Kind::Start && linked && (long || !whole) { *kind = Kind::Unused; }
    }
    kinds
}

/// New Activity IDs in the project's own sequence, and the ones the rows bring.
struct Ids { used: BTreeSet<String>, prefix: String, width: usize, value: u64, step: u64 }

impl Ids {
    fn new(doc: &ProjectDocument) -> Result<Self> {
        let numbering = crate::activity_numbering_defaults(doc)?;
        let (suffix, value, step) = numbering.validated_parts()?;
        Ok(Self { used: doc.activity_names.keys().map(|id| id.to_uppercase()).collect(), width: suffix.len(), prefix: numbering.prefix.clone(), value, step })
    }

    fn take(&mut self, id: &str) -> std::result::Result<String, String> {
        crate::project_identity(id)?;
        if self.used.insert(id.to_uppercase()) { Ok(id.to_owned()) } else { Err(format!("Activity ID {id} is taken, so this row gets a new one.")) }
    }

    fn next(&mut self) -> Result<String> {
        loop {
            let id = format!("{}{:0width$}", self.prefix, self.value, width = self.width);
            self.value = self.value.checked_add(self.step).ok_or("Activity ID suffix is out of range")?;
            if self.used.insert(id.to_uppercase()) { crate::project_identity(&id)?; return Ok(id); }
        }
    }
}

/// The cells of a copied table: tabs between cells, a line for each row. A cell with a tab or a line break inside stands in
/// quotation marks, its own ones doubled.
fn split(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut rest) = (Vec::new(), Vec::new(), text.trim_end_matches(['\r', '\n', '\0']));
    loop {
        let quoted = rest.strip_prefix('"').and_then(|inside| {
            let (mut cell, mut left) = (String::new(), inside);
            loop {
                let end = left.find('"')?;
                cell.push_str(&left[..end]);
                left = &left[end + 1..];
                match left.strip_prefix('"') { Some(more) => { cell.push('"'); left = more; } None => break }
            }
            (left.is_empty() || left.starts_with(['\t', '\r', '\n'])).then_some((cell, left))
        });
        let (cell, left) = quoted.unwrap_or_else(|| { let end = rest.find(['\t', '\r', '\n']).unwrap_or(rest.len()); (rest[..end].to_owned(), &rest[end..]) });
        row.push(cell);
        if let Some(next) = left.strip_prefix('\t') { rest = next; continue; }
        rows.push(std::mem::take(&mut row));
        match left.strip_prefix("\r\n").or_else(|| left.strip_prefix(['\r', '\n'])) { Some(next) => rest = next, None => return rows }
    }
}

/// Whether the cells count the rows: 1, 2, 3, or 5, 6, 7. An empty cell between is a row that was not numbered.
fn counts<'a>(cells: impl Iterator<Item = &'a str>) -> bool {
    let numbers: Option<Vec<u32>> = cells.filter(|cell| !cell.is_empty()).map(|cell| cell.parse().ok()).collect();
    numbers.is_some_and(|numbers| numbers.len() > 1 && numbers.windows(2).all(|pair| pair[1] == pair[0].saturating_add(1)))
}

/// "3", "A1020", "3FS+2d": something that could name the row before.
fn looks_linked(part: &str) -> bool {
    let part = part.trim();
    !part.is_empty() && part.len() <= 30 && part.chars().any(|c| c.is_ascii_digit()) && part.chars().filter(|c| c.is_whitespace()).count() <= 2 && !part.contains(['/', ':'])
        && !(part.contains('.') && part.chars().filter(|c| *c == '.').count() > 1)
}

pub(crate) enum Found { Row(usize), Here(String) }
pub(crate) enum Tie { Is(Found, &'static str, SignedHours), Lag, Nobody }

/// How people write the four kinds of relationship: SAM's own letters, then the ones planning programs use in German, French,
/// Spanish, Portuguese, Italian, Dutch, Polish and Russian (Ende-Anfang, Fin à Début,...). No two languages use one pair for
/// different kinds.
const TIES: [(&str, &str); 36] = [
    ("FS", "FS"), ("SS", "SS"), ("FF", "FF"), ("SF", "SF"),
    ("EA", "FS"), ("AA", "SS"), ("EE", "FF"), ("AE", "SF"), ("FD", "FS"), ("DD", "SS"), ("DF", "SF"),
    ("FC", "FS"), ("CC", "SS"), ("CF", "SF"), ("TI", "FS"), ("II", "SS"), ("TT", "FF"), ("IT", "SF"), ("FI", "FS"), ("IF", "SF"),
    ("EB", "FS"), ("BB", "SS"), ("BE", "SF"), ("ZR", "FS"), ("RR", "SS"), ("ZZ", "FF"), ("RZ", "SF"),
    ("ОН", "FS"), ("НН", "SS"), ("ОО", "FF"), ("НО", "SF"),
    ("F-S", "FS"), ("S-S", "SS"), ("F-F", "FF"), ("S-F", "SF"), ("FTS", "FS"),
];

/// "12", "12FS+3 days", "A1020 SS-1w": who comes before, how they are tied, and the lag. An ID may hold any of these letters, so
/// the longest beginning that names somebody is taken.
pub(crate) fn tie(part: &str, find: impl Fn(&str) -> Option<Found>, lag: impl Fn(&str) -> Option<SignedHours>) -> Tie {
    const NONE: SignedHours = SignedHours::from_minutes(0);
    if let Some(found) = find(part) { return Tie::Is(found, "FS", NONE); }
    let mut unread = false;
    for (end, _) in part.char_indices().rev() {
        let (name, rest) = (part[..end].trim_end(), part[end..].trim_start());
        if name.is_empty() || rest.is_empty() { continue; }
        let upper = rest.to_uppercase();
        let (kind, after) = match TIES.iter().find(|(word, _)| upper.starts_with(word)) {
            Some((word, kind)) => (*kind, rest.chars().skip(word.chars().count()).collect::<String>()),
            None if rest.starts_with(['+', '-', '\u{2212}', '\u{2013}']) => ("FS", rest.to_owned()),
            None => continue,
        };
        let after = after.trim();
        if !(after.is_empty() || after.starts_with(['+', '-', '\u{2212}', '\u{2013}'])) { continue; }
        let Some(found) = find(name) else { continue };
        if after.is_empty() { return Tie::Is(found, kind, NONE); }
        match lag(after) { Some(lag) => return Tie::Is(found, kind, lag), None => unread = true }
    }
    if unread { Tie::Lag } else { Tie::Nobody }
}

impl Unit {
    /// Minutes of work in "5", "5 days", "1.5 wks", "40h"; a plain number counts this unit.
    fn minutes(self, text: &str, calendar: &Calendar) -> Option<i64> {
        let [day, week, month] = [calendar.hours_per_day, calendar.hours_per_week, calendar.hours_per_month].map(|hours| f64::from(hours.minutes()));
        let minutes = span(text, day, week, month, match self { Unit::Hours => 60., Unit::Days => day, Unit::Weeks => week })?;
        (0. ..=60. * 87_840.).contains(&minutes).then(|| minutes.round() as i64)
    }

    pub(crate) fn lag(self, text: &str, calendar: &Calendar) -> Option<SignedHours> {
        let mut rest = text.chars();
        let sign = match rest.next()? { '+' => 1, _ => -1 };
        self.minutes(rest.as_str().trim(), calendar).and_then(|minutes: i64| (sign * minutes).try_into().ok()).map(SignedHours::from_minutes)
    }
}

/// A length of time in minutes, given what a day, a week, a month and a plain number count: "3", "2,5 Tage", "1w 2d", "5 days?".
fn span(text: &str, day: f64, week: f64, month: f64, plain: f64) -> Option<f64> {
    let text = text.trim().trim_end_matches('?').trim().to_lowercase();
    let (mut rest, mut total, mut parts) = (text.as_str(), 0., 0);
    while !rest.is_empty() {
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(rest.len());
        let amount = number(&rest[..end])?;
        rest = rest[end..].trim_start();
        let end = rest.find(|c: char| !(c.is_alphabetic() || c == '.')).unwrap_or(rest.len());
        let word = rest[..end].trim_matches('.');
        rest = rest[end..].trim_start();
        total += amount * if word.is_empty() { if parts > 0 || !rest.is_empty() { return None; } plain } else { word_minutes(word, day, week, month)? };
        parts += 1;
    }
    (parts > 0).then_some(total)
}

/// "5", "2.5", "2,5", "1,000": a comma before exactly three digits parts thousands, any other is the decimal sign.
fn number(text: &str) -> Option<f64> {
    if text.is_empty() { return None; }
    let plain = match text.rsplit_once(',') {
        None => text.to_owned(),
        Some((whole, last)) if text.contains('.') || last.len() == 3 && !whole.is_empty() && !whole.starts_with('0') => text.replace(',', ""),
        Some((whole, last)) if !whole.contains(',') => format!("{whole}.{last}"),
        Some(_) => return None,
    };
    plain.parse().ok()
}

/// How many minutes a word for a length of time counts, in the languages SAM speaks.
fn word_minutes(word: &str, day: f64, week: f64, month: f64) -> Option<f64> {
    const WEEKS: &[&str] = &["week", "wk", "woch", "weke", "sem", "sett", "tyg", "нед", "hafta", "minggu", "mgg", "周", "週", "주", "星期"];
    const MONTHS: &[&str] = &["mo", "mes", "mês", "maand", "mies", "мес", "ay", "bulan", "bln", "个月", "個月", "ヶ月", "か月", "月", "개월", "월"];
    const HOURS: &[&str] = &["hour", "hr", "std", "stund", "heur", "hora", "ora", "ore", "uur", "uren", "godz", "час", "saat", "jam", "小时", "小時", "時間", "시간"];
    const DAYS: &[&str] = &["day", "tag", "jour", "dia", "día", "giorn", "dag", "dni", "dzi", "дн", "ден", "gün", "hari", "天", "日", "工作日", "일"];
    const MINUTES: &[&str] = &["min", "мин", "dakika", "menit", "分", "분"];
    // An "e" before English words means time that runs on at night; SAM counts working time, so it is read as that.
    let word = word.strip_prefix('e').filter(|rest| ["d", "day", "days", "h", "hr", "hrs", "w", "wk", "wks"].contains(rest)).unwrap_or(word);
    match word {
        "d" | "t" | "j" | "g" | "gg" | "д" => return Some(day),
        "h" | "ч" | "u" => return Some(60.),
        "w" | "wo" | "s" | "н" => return Some(week),
        "m" => return Some(1.),
        _ => {}
    }
    let is = |words: &[&str]| words.iter().any(|start| word.starts_with(start));
    if is(WEEKS) { Some(week) } else if is(HOURS) { Some(60.) } else if is(DAYS) { Some(day) } else if is(MONTHS) { Some(month) } else if is(MINUTES) { Some(1.) } else { None }
}

/// The parts of a written date without the name of the day and the time of day.
fn date_parts(text: &str) -> Vec<String> {
    let text: String = text.split_whitespace().filter(|word| !word.contains(':') && !["am", "pm", "a.m.", "p.m."].contains(&word.to_lowercase().as_str())).collect::<Vec<_>>().join(" ");
    let mut parts: Vec<String> = text.split(|c: char| !c.is_alphanumeric() || "年月日년월일".contains(c)).filter(|part| !part.is_empty()).map(str::to_lowercase).collect();
    if parts.len() > 3 && parts[0].chars().all(char::is_alphabetic) { parts.remove(0); }
    parts
}

/// "2027-01-04", "4-Jan-27", "Mon 1/4/27", "04.01.2027 08:00", "Jan 4, 2027".
fn day(text: &str, day_first: bool) -> Option<NaiveDate> {
    let parts = date_parts(text);
    let [a, b, c] = parts.as_slice() else { return None };
    let number = |part: &str| (part.len() <= 4).then(|| part.parse::<u32>().ok()).flatten();
    let year = |part: &str| number(part).and_then(|year| match part.len() { 4 => Some(year), 2 => Some(2000 + year), _ => None }).and_then(|year| i32::try_from(year).ok());
    let (y, m, d) = if a.len() == 4 { (year(a)?, number(b).or_else(|| month(b))?, number(c)?) }
        else if let Some(m) = month(b) { (year(c)?, m, number(a)?) }
        else if let Some(m) = month(a) { (year(c)?, m, number(b)?) }
        else if day_first { (year(c)?, number(b)?, number(a)?) } else { (year(c)?, number(a)?, number(b)?) };
    NaiveDate::from_ymd_opt(y, m, d)
}

/// The month a word names, by how it begins, in the languages SAM speaks with letters.
fn month(word: &str) -> Option<u32> {
    const MONTHS: [&[&str]; 12] = [
        &["jan", "ene", "gen", "sty", "oca", "янв"], &["feb", "fév", "fev", "lut", "şub", "sub", "фев"], &["mar", "mär", "mrz", "mrt", "maa", "мар"],
        &["apr", "avr", "abr", "kwi", "nis", "апр"], &["may", "mai", "maj", "mag", "mei", "май", "мая"], &["jun", "juin", "giu", "cze", "haz", "июн"],
        &["jul", "juil", "lug", "lip", "tem", "июл"], &["aug", "aoû", "aou", "ago", "sie", "ağu", "agu", "авг"], &["sep", "set", "wrz", "eyl", "сен"],
        &["oct", "okt", "out", "ott", "paź", "paz", "eki", "окт"], &["nov", "lis", "kas", "ноя"], &["dec", "dez", "dic", "déc", "gru", "ara", "des", "дек"],
    ];
    if !word.chars().next()?.is_alphabetic() { return None; }
    (1..).zip(MONTHS).find(|(_, starts)| starts.iter().any(|start| word.starts_with(start))).map(|(number, _)| number)
}

/// The working minutes from the morning of `start` to the evening of `finish`; None when there are none.
fn working(calendar: &Calendar, start: NaiveDate, finish: NaiveDate) -> Option<i64> {
    if finish < start { return None; }
    let after = finish.checked_add_days(Days::new(1))?;
    let hours = sam_engine::working_hours_between(calendar, &format!("{} 00:00", start.format(DAY)), &format!("{} 00:00", after.format(DAY))).ok()?;
    (hours > 0).then_some(hours * 60)
}

/// What a heading says its column holds, in the languages SAM speaks, and the unit it names ("Duration (hours)").
fn heading(cell: &str) -> Option<(Kind, Option<Unit>)> {
    const NAMES: &[(Kind, &[&str])] = &[
        (Kind::Name, &["activity name", "task name", "name", "activity", "task", "description", "activity description", "task description", "item", "work item", "scope",
            "vorgangsname", "vorgang", "bezeichnung", "beschreibung", "aufgabe", "nombre", "nombre de tarea", "nombre de la tarea", "nombre de la actividad", "actividad", "tarea", "descripción", "partida",
            "nom", "nom de la tâche", "nom de l'activité", "tâche", "activité", "désignation", "nome", "nome da tarefa", "nome da atividade", "atividade", "tarefa", "descrição",
            "nome attività", "attività", "descrizione", "naam", "taaknaam", "taak", "activiteit", "omschrijving", "nazwa", "nazwa zadania", "zadanie", "czynność", "nazwa czynności", "opis",
            "название", "название задачи", "наименование", "наименование работ", "работа", "задача", "описание", "ad", "adı", "görev adı", "görev", "faaliyet", "faaliyet adı", "aktivite", "iş kalemi", "açıklama",
            "nama", "nama tugas", "nama kegiatan", "kegiatan", "aktivitas", "tugas", "uraian", "uraian pekerjaan", "pekerjaan", "名称", "任务名称", "作业名称", "工作名称", "作业", "任务", "名前", "作業名", "タスク名", "アクティビティ名", "이름", "작업 이름", "작업명", "활동명", "공종"]),
        (Kind::Id, &["id", "activity id", "task id", "code", "activity code", "wbs", "vorgangs-id", "vorgangsnummer", "código", "code activité", "id attività", "id atividade", "id zadania", "kod", "код", "id задачи", "faaliyet no", "faaliyet kodu", "kode", "编号", "作业代码", "作業id", "작업 id"]),
        (Kind::Number, &["#", "no", "no.", "nr", "nr.", "n°", "nº", "number", "row", "item no", "item no.", "s.no", "s. no.", "sl. no.", "lp", "lp.", "№", "п/п", "№ п/п", "sıra", "sıra no", "序号", "番号", "번호"]),
        (Kind::Duration, &["duration", "original duration", "dur", "dur.", "days", "day", "hours", "weeks", "dauer", "tage", "duración", "días", "durée", "jours", "duração", "dias", "durata", "giorni", "duur", "dagen", "czas trwania", "dni", "длительность", "продолжительность", "дни", "süre", "gün", "durasi", "hari", "工期", "期间", "持续时间", "天数", "期間", "日数", "기간", "일수"]),
        (Kind::Predecessors, &["predecessors", "predecessor", "pred", "pred.", "preds", "depends on", "dependency", "dependencies", "after", "vorgänger", "predecesoras", "predecesora", "predecesor", "prédécesseurs", "prédécesseur", "predecessoras", "predecessora", "predecessori", "predecessore",
            "voorafgaande taken", "voorganger", "voorgangers", "poprzednicy", "poprzednik", "poprzedniki", "предшественники", "предшественник", "öncüller", "öncül", "pendahulu", "前置任务", "紧前作业", "前置作业", "先行作業", "先行タスク", "선행 작업", "선행작업"]),
        (Kind::Start, &["start", "start date", "planned start", "begin", "anfang", "beginn", "comienzo", "inicio", "fecha de inicio", "début", "date de début", "início", "data de início", "inizio", "data inizio", "startdatum", "rozpoczęcie", "początek", "data rozpoczęcia", "начало", "дата начала", "başlangıç", "başlangıç tarihi", "mulai", "tanggal mulai", "开始时间", "开始", "开始日期", "開始", "開始日", "시작", "시작일", "시작 날짜"]),
        (Kind::Finish, &["finish", "finish date", "end", "end date", "planned finish", "ende", "enddatum", "fin", "fecha de fin", "date de fin", "término", "fim", "data de término", "fine", "data fine", "einde", "einddatum", "zakończenie", "koniec", "data zakończenia", "окончание", "дата окончания", "конец", "bitiş", "bitiş tarihi", "selesai", "tanggal selesai", "完成时间", "完成", "结束日期", "終了", "終了日", "완료", "종료일", "마침 날짜"]),
    ];
    let whole = cell.trim().trim_end_matches(':').to_lowercase();
    let (word, note) = match whole.split_once(['(', '[']) { Some((word, note)) => (word.trim(), note.trim_end_matches([')', ']'])), None => (whole.as_str(), "") };
    let (kind, _) = NAMES.iter().find(|(_, words)| words.contains(&word) || words.contains(&whole.as_str()))?;
    // "Duration (h)" and "Hours" say what a plain number counts.
    let says = if note.is_empty() { word } else { note };
    let unit = (*kind == Kind::Duration).then(|| word_minutes(says.trim(), 2., 3., 4.)).flatten().and_then(|minutes| match minutes as u32 { 60 => Some(Unit::Hours), 2 => Some(Unit::Days), 3 => Some(Unit::Weeks), _ => None });
    Some((*kind, unit))
}

#[cfg(test)]
mod tests;
