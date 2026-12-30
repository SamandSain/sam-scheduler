//! Writes an.mpp file, Microsoft Project's own format as of 2010, from the XML SAM exports. No Microsoft Project is needed.
//!
//! An.mpp is a container of tables. Each table has rows of a fixed length and values of any length beside them, and the file itself holds
//! a map that says where each field lies (`Map`). A row's marks say which of its values count: value number n of the map has mark number n,
//! and a value without its mark is passed over. The frame (views, tables, filters and the maps) is an empty project of Microsoft Project
//! 2024 (`blank.mpp.zip`), with nothing in it about anybody. How each part was learned and checked: evidence r138-project, NOTES.md.
use super::{Result, merge::Node, more::{self, Kind}};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use std::{collections::{BTreeMap, HashMap}, io::{Cursor, Read, Write}};

const BLANK: &[u8] = include_bytes!("blank.mpp.zip");
/// The folder of the project's data.
const DIR: &str = "/   114";

include!("mpp_rows.rs");

// Kinds of a field in the map.
const SHORT: u16 = 2;
const LONG: u16 = 3;
const NUMBERS: [u16; 3] = [5, 101, 102];

fn bad(what: &str) -> String { format!("SAM's empty .mpp is damaged ({what}). Nothing was written.") }
fn hex(text: &str, len: usize) -> Vec<u8> {
    let mut out: Vec<u8> = text.as_bytes().chunks(2).map(|c| c.iter().fold(0, |n, b| n * 16 + (*b as char).to_digit(16).unwrap_or(0) as u8)).collect();
    // A last zero of an odd length was cut with the rest.
    if text.len() % 2 == 1 { if let Some(last) = out.last_mut() { *last *= 16; } }
    out.resize(len, 0);
    out
}
fn word(b: &[u8], at: usize) -> u32 { b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) }
fn half(b: &[u8], at: usize) -> u16 { b.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]])) }
fn put(b: &mut [u8], at: usize, x: &[u8]) { if let Some(to) = b.get_mut(at..at + x.len()) { to.copy_from_slice(x); } }
fn epoch() -> NaiveDate { NaiveDate::from_ymd_opt(1983, 12, 31).expect("a date") }
/// Four bytes: tenths of a minute of the day, days since the end of 1983. None is no date.
fn date(at: Option<NaiveDateTime>) -> [u8; 4] {
    let Some(at) = at else { return [0xFF; 4] };
    let days = (at.date() - epoch()).num_days();
    if !(0..65_535).contains(&days) { return [0xFF; 4]; }
    let tenths = (at.hour() * 600 + at.minute() * 10 + at.second() / 6) as u16;
    let (t, d) = (tenths.to_le_bytes(), (days as u16).to_le_bytes());
    [t[0], t[1], d[0], d[1]]
}
fn unicode(text: &str) -> Vec<u8> { text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() }

/// One value on its way into a row.
enum V { Number(f64), Text(String), Date(Option<NaiveDateTime>), Bytes(Vec<u8>) }
impl V {
    fn bytes(&self, kind: u16) -> Vec<u8> {
        match self {
            Self::Number(n) => match kind { SHORT => (n.round() as i16).to_le_bytes().to_vec(), LONG => (n.round() as i32).to_le_bytes().to_vec(), k if NUMBERS.contains(&k) => n.to_le_bytes().to_vec(), _ => n.to_le_bytes().to_vec() },
            Self::Text(t) => unicode(t),
            Self::Date(at) => date(*at).to_vec(),
            Self::Bytes(b) => b.clone(),
        }
    }
}
struct Field { kind: u16, block: usize, at: usize, variable: bool, mark: usize }
/// Where the fields of a table lie, by their number.
struct Map { fields: HashMap<u16, Field>, first: usize }
impl Map {
    fn read(data: &[u8], first: usize) -> Self {
        let (mut fields, mut block, mut last) = (HashMap::new(), 0, 0);
        for (mark, e) in data.chunks_exact(28).enumerate() {
            let (at, kind) = (half(e, 4), half(e, 20));
            let flag = matches!(kind, 0x0B | 0x64);
            let variable = !flag && at == 0xFFFF;
            if !flag && !variable {
                if at < last { block += 1; }
                last = at;
            }
            fields.entry(half(e, 12)).or_insert(Field { kind, block, at: usize::from(at), variable, mark });
        }
        Self { fields, first }
    }
}
struct Table {
    name: &'static str,
    class: u16,
    map: Map,
    heads: [Vec<u8>; 3],
    rows: Vec<[Vec<u8>; 4]>,
    values: BTreeMap<(u32, u16), Vec<u8>>,
}
impl Table {
    fn set(&self, row: &mut [Vec<u8>; 4], values: &[(u16, V)]) {
        for (field, value) in values {
            let Some(f) = self.map.fields.get(field).filter(|f| !f.variable && f.at != 0xFFFF) else { continue };
            let bytes = value.bytes(f.kind);
            put(&mut row[if f.block == 0 { 1 } else { 3 }], f.at, &bytes);
        }
    }
    /// The mark of a flag or a value.
    fn mark(&self, row: &mut [Vec<u8>; 4], field: u16, on: bool) {
        let Some(f) = self.map.fields.get(&field) else { return };
        let (meta, n) = if f.mark < self.map.first { (0, f.mark) } else { (2, f.mark - self.map.first) };
        let n = n + 64;
        if let Some(b) = row[meta].get_mut(n / 8) { if on { *b |= 1 << (n % 8); } else { *b &= !(1 << (n % 8)); } }
    }
    fn add(&mut self, mut row: [Vec<u8>; 4], uid: u32, variable: Vec<(u16, V)>) {
        let mut count = 0u16;
        // A mark without a value stands for an empty one, such as a baseline in 1983.
        for (field, _) in self.map.fields.iter().filter(|(_, f)| f.variable) { self.mark(&mut row, *field, false); }
        for (field, value) in variable {
            let Some(f) = self.map.fields.get(&field) else { continue };
            self.values.insert((uid, field), value.bytes(f.kind));
            self.mark(&mut row, field, true);
            count += 1;
        }
        put(&mut row[0], 2, &count.to_le_bytes());
        self.rows.push(row);
    }
}
fn heads(meta: &[u8], meta2: &[u8], values: &[u8]) -> [Vec<u8>; 3] {
    [meta.get(..16).unwrap_or_default().to_vec(), meta2.get(..16).unwrap_or_default().to_vec(), values.get(..24).unwrap_or_default().to_vec()]
}

/// The shifts of a day in minutes.
type Day = Vec<(i64, i64)>;
#[derive(Clone)]
struct Work { days: [Day; 7], dated: HashMap<NaiveDate, Day> }
impl Work {
    fn usual() -> Self {
        Self { days: std::array::from_fn(|n| if (1..=5).contains(&n) { vec![(480, 720), (780, 1_020)] } else { Vec::new() }), dated: HashMap::new() }
    }
    fn on(&self, day: NaiveDate) -> &Day { self.dated.get(&day).unwrap_or(&self.days[day.weekday().num_days_from_sunday() as usize]) }
    fn shifts(&self, day: NaiveDate) -> impl Iterator<Item = (NaiveDateTime, NaiveDateTime)> + '_ {
        let midnight = day.and_time(NaiveTime::MIN);
        self.on(day).iter().map(move |(f, t)| (midnight + Duration::minutes(*f), midnight + Duration::minutes(*t)))
    }
    fn between(&self, from: NaiveDateTime, to: NaiveDateTime) -> f64 {
        let (mut day, mut total) = (from.date(), 0.);
        for _ in 0..40_000 {
            if day > to.date() { break; }
            total += self.shifts(day).map(|(f, t)| (t.min(to) - f.max(from)).num_seconds().max(0) as f64 / 60.).sum::<f64>();
            let Some(next) = day.succ_opt() else { break };
            day = next;
        }
        total
    }
    /// Where `minutes` of work after `from` end, and where the work after that begins.
    fn after(&self, from: NaiveDateTime, minutes: f64) -> (NaiveDateTime, NaiveDateTime) {
        let (mut day, mut left, mut stop) = (from.date(), minutes, None);
        for _ in 0..9_000 {
            for (f, t) in self.shifts(day) {
                let f = f.max(from);
                if t <= f { continue; }
                if let Some(stop) = stop { return (stop, f); }
                let here = (t - f).num_seconds() as f64 / 60.;
                if left <= here {
                    let at = f + Duration::seconds((left * 60.).round() as i64);
                    if at < t { return (at, at); }
                    stop = Some(at);
                }
                left -= here;
            }
            let Some(next) = day.succ_opt() else { break };
            day = next;
        }
        (stop.unwrap_or(from), stop.unwrap_or(from))
    }
    fn both(&self, other: &Self) -> Self {
        let join = |a: &Day, b: &Day| -> Day { a.iter().flat_map(|(f, t)| b.iter().map(move |(g, u)| (*f.max(g), *t.min(u)))).filter(|(f, t)| f < t).collect() };
        Self {
            days: std::array::from_fn(|n| join(&self.days[n], &other.days[n])),
            dated: self.dated.keys().chain(other.dated.keys()).map(|d| (*d, join(self.on(*d), other.on(*d)))).collect(),
        }
    }
}
/// Starts, lengths and running sums of a day's shifts, as a calendar's days and exceptions hold them.
fn shifts(out: &mut [u8], count: usize, total: usize, starts: usize, lengths: usize, sums: usize, day: &Day) {
    let mut sum = 0u32;
    for (n, (f, t)) in day.iter().take(5).enumerate() {
        let length = ((t - f) * 10) as u32;
        sum += length;
        put(out, starts + n * 2, &((f * 10) as u16).to_le_bytes());
        put(out, lengths + n * 4, &length.to_le_bytes());
        put(out, sums + n * 4, &sum.to_le_bytes());
    }
    put(out, count, &(day.len().min(5) as u16).to_le_bytes());
    put(out, total, &sum.to_le_bytes());
}

/// The days a repeating exception stands for.
fn repeated(e: &Node) -> Vec<NaiveDate> {
    let period = |name: &str| e.kid("TimePeriod").map(|p| p.get(name).to_owned()).unwrap_or_default();
    let whole = |name: &str| e.get(name).parse::<u32>().ok();
    let small = |name: &str| e.get(name).parse::<u8>().ok();
    sam_domain::mspdi::Exception {
        name: None, from: period("FromDate"), to: period("ToDate"), entered_by_occurrences: yes(e, "EnteredByOccurrences"), occurrences: whole("Occurrences"), kind: small("Type"), interval: whole("Period"),
        weekdays: small("DaysOfWeek"), month: small("Month"), position: small("MonthPosition"), item: small("MonthItem"), month_day: small("MonthDay"), shifts: Vec::new(),
    }.days().unwrap_or_default()
}

fn number(e: &Node, name: &str) -> f64 { e.get(name).parse().unwrap_or(0.) }
fn number_or(e: &Node, name: &str, other: f64) -> f64 { e.get(name).parse().unwrap_or(other) }
fn time(text: &str) -> Option<NaiveDateTime> { NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%dT%H:%M:%S").ok() }
fn at(e: &Node, name: &str) -> Option<NaiveDateTime> { time(e.get(name)) }
/// `PT8H30M0S` in minutes, parts of a minute kept.
fn minutes(text: &str) -> f64 {
    let (sign, rest) = text.strip_prefix('-').map_or((1., text), |r| (-1., r));
    let (mut total, mut digits) = (0., String::new());
    for c in rest.chars() {
        match c {
            '0'..='9' | '.' => digits.push(c),
            'D' | 'H' | 'M' | 'S' => { total += digits.parse::<f64>().unwrap_or(0.) * match c { 'D' => 1_440., 'H' => 60., 'M' => 1., _ => 1. / 60. }; digits.clear(); }
            _ => digits.clear(),
        }
    }
    sign * total
}
fn work(e: &Node, name: &str) -> f64 { minutes(e.get(name)) * 1_000. }
fn yes(e: &Node, name: &str) -> bool { matches!(e.get(name), "1" | "true") }
/// A note in the format that program keeps it: RTF in plain letters, everything else by its number.
fn rtf(text: &str) -> Vec<u8> {
    let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0\\nouicompat\\deflang1033{\\fonttbl{\\f0\\fswiss\\fprq2\\fcharset0 Segoe UI;}}\r\n\\pard\\f0\\fs20 ");
    for c in text.replace("\r\n", "\n").replace('\r', "\n").chars() {
        match c {
            '\n' => out.push_str("\\par\r\n"),
            '\t' => out.push_str("\\tab "),
            '\\' | '{' | '}' => { out.push('\\'); out.push(c); }
            ' '..='~' => out.push(c),
            _ => { let mut units = [0; 2]; for u in c.encode_utf16(&mut units) { out.push_str(&format!("\\u{}?", *u as i16)); } }
        }
    }
    out.push_str("\\par\r\n}\r\n\0");
    out.into_bytes()
}
/// A web link: its words, its address, a place in it and a tip.
fn link(words: &str, address: &str, place: &str) -> Vec<u8> {
    let mut out = [0x0001_0000u32.to_le_bytes(), 4u32.to_le_bytes()].concat();
    for (n, text) in [words, address, place, ""].iter().enumerate() {
        let text = unicode(text);
        for x in [text.len() as u32, n as u32, 12] { out.extend(x.to_le_bytes()); }
        out.extend(text);
    }
    [(out.len() as u32 + 4).to_le_bytes().to_vec(), out].concat()
}
/// Work in steps: how much so far, at what rate, after how many minutes.
type Steps = Vec<(f64, f64, f64)>;

/// Where an assignment's work stopped and where it goes on, when there is working time between.
fn gap(a: &Node, week: &Work) -> Option<(NaiveDateTime, NaiveDateTime)> {
    let (stop, resume) = (at(a, "Stop")?, at(a, "Resume")?);
    let begun = work(a, "ActualWork") > 0. || !a.get("ActualStart").is_empty();
    (begun && work(a, "RemainingWork") > 0. && resume > stop && week.between(stop, resume) > 0.).then_some((stop, resume))
}
fn doubles(out: &mut Vec<u8>, numbers: &[f64]) { numbers.iter().for_each(|n| out.extend(n.to_le_bytes())); }
/// Field 49, the work that is left.
/// `begun`: how often an even rest is said: not at all before the work starts, once behind a pause, else twice.
fn left(units: f64, steps: &Steps, whole: f64, total: f64, contour: u32, begun: usize) -> Vec<u8> {
    let flat = steps.len() <= 1;
    let (units, whole, begun) = if total == 0. { (0., 0., 0) } else { (units, whole, begun) };
    let end = |m: f64| ((m * 80.).round() as u32).to_le_bytes();
    let mut out = Vec::new();
    out.extend((if flat { 0 } else { steps.len() as u16 }).to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(44u32.to_le_bytes());
    doubles(&mut out, &[160_000. * units, total]);
    out.extend(end(whole));
    for x in [contour, u32::from(flat), 0, 0] { out.extend(x.to_le_bytes()); }
    if flat && begun == 0 { out.extend([0; 28]); return out; }
    let one = vec![(total, 160_000. * units, whole); begun];
    for (so_far, rate, after) in if flat { &one } else { steps } {
        doubles(&mut out, &[*so_far, *rate]);
        out.extend([0; 8]);
        out.extend(end(*after));
    }
    out
}
/// Field 50, the work that is done.
fn done(units: f64, steps: &Steps, total: f64) -> Vec<u8> {
    let end = |m: f64| ((m * 80.).round() as u32).to_le_bytes();
    let mut out = Vec::new();
    out.extend((steps.len() as u16).to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend(36u32.to_le_bytes());
    doubles(&mut out, &[10_000. * units, total]);
    out.extend(steps.last().map_or([0; 4], |s| end(s.2)));
    out.extend([0; 8]);
    for (so_far, rate, after) in steps { doubles(&mut out, &[*so_far, *rate]); out.extend(end(*after)); }
    if steps.is_empty() { out.extend([0; 20]); }
    out
}
/// What a cost resource's assignment is priced by, as that program writes it.
const COST_TABLE: &str = "02000400100000000000000000000000000000000000f03f0200000000000000000000000000000002000000000000000000000000000000c05d000000000000000000000200000000000000000000000000000002000000000000000000000000000000f7750a340000000000000000";

/// A number for a row that is this row's alone: from the file's own GUID where there is one, else made of the project and the row.
struct Guids { seed: String }
impl Guids {
    fn of(&self, what: &str, e: Option<&Node>) -> Vec<u8> {
        let given: String = e.map(|e| e.get("GUID")).unwrap_or_default().chars().filter(char::is_ascii_hexdigit).collect();
        let text = if given.len() == 32 { given } else { sam_domain::sha256(format!("{}|{what}", self.seed).as_bytes()).chars().take(32).collect() };
        let b = hex(&text, 16);
        // The first three parts stand the other way round in the file.
        [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15].iter().map(|n| b[*n]).collect()
    }
}

/// The.mpp of an XML file SAM wrote.
pub(super) fn write(xml: &[u8]) -> Result<Vec<u8>> {
    let x = Node::parse(xml)?;
    let mut file = {
        let mut zip = zip::ZipArchive::new(Cursor::new(BLANK)).map_err(|_| bad("container"))?;
        let mut bytes = Vec::new();
        zip.by_index(0).map_err(|_| bad("container"))?.read_to_end(&mut bytes).map_err(|_| bad("container"))?;
        cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| bad("container"))?
    };
    let mut stream = |name: &str| -> Result<Vec<u8>> {
        let mut out = Vec::new();
        file.open_stream(format!("{DIR}/{name}")).map_err(|_| bad(name))?.read_to_end(&mut out).map_err(|_| bad(name))?;
        Ok(out)
    };
    let settings = stream("Props")?;
    let mut entries: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut from = 16;
    while from + 12 <= settings.len() {
        let size = word(&settings, from) as usize;
        entries.push((word(&settings, from + 4), word(&settings, from + 8), settings.get(from + 12..from + 12 + size).ok_or_else(|| bad("Props"))?.to_vec()));
        from += 12 + size + (size & 1);
    }
    let setting = |key: u32| entries.iter().find(|(k, _, _)| *k == key).map(|(_, _, x)| x.as_slice()).unwrap_or_default();
    let mut table = |name: &'static str, class: u16, map: u32, first: u32, keep: usize, sizes: [usize; 2]| -> Result<Table> {
        let (meta, data, meta2, data2) = (stream(&format!("{name}/FixedMeta"))?, stream(&format!("{name}/FixedData"))?, stream(&format!("{name}/Fixed2Meta"))?, stream(&format!("{name}/Fixed2Data"))?);
        let values = if class == 0 { Vec::new() } else { stream(&format!("{name}/VarMeta"))? };
        // The empty rows the file begins with stay.
        let part = |meta: &[u8], data: &[u8], size: usize, n: usize| {
            let row = |n: usize| meta.get(16 + n * size..16 + (n + 1) * size);
            let from = row(n).map_or(0, |r| word(r, 4) as usize);
            let to = row(n + 1).map_or(data.len(), |r| word(r, 4) as usize);
            (row(n).unwrap_or_default().to_vec(), data.get(from..to).unwrap_or_default().to_vec())
        };
        let rows = (0..keep).map(|n| { let (a, b) = part(&meta, &data, sizes[0], n); let (c, d) = part(&meta2, &data2, sizes[1], n); [a, b, c, d] }).collect();
        Ok(Table { name, class, map: Map::read(setting(map), setting(first).len() / 28), heads: heads(&meta, &meta2, &values), rows, values: BTreeMap::new() })
    };
    let mut tasks = table("TBkndTask", 0x0B40, 0x20014, 0x0300_0014, 3, [47, 96])?;
    let mut resources = table("TBkndRsc", 0x0C40, 0x20015, 0x0300_0015, 3, [37, 51])?;
    let mut assignments = table("TBkndAssn", 0x0F40, 0x20017, 0x0300_0017, 0, [34, 53])?;
    let mut links = table("TBkndCons", 0, 0x20016, 0x0300_0016, 0, [10, 9])?;
    let mut calendars = table("TBkndCal", 0x0D40, 0, 0, 4, [10, 10])?;
    let part = |name: &str| stream(&format!("TBkndOutlCode/{name}"));
    let code_table: Vec<Vec<u8>> = ["FixedMeta", "FixedData", "Fixed2Meta", "Fixed2Data", "VarMeta"].into_iter().map(part).collect::<Result<_>>()?;
    let own_settings = [stream("TBkndTask/Props")?, stream("TBkndRsc/Props")?];

    let list = |name: &str| x.kid(name).map(|l| l.kids().iter().collect::<Vec<_>>()).unwrap_or_default();
    let rows: Vec<&Node> = list("Tasks").into_iter().filter(|t| !yes(t, "IsNull")).collect();
    let crew: Vec<&Node> = list("Resources").into_iter().filter(|r| r.get("UID") != "0" && !r.get("Name").is_empty()).collect();
    let guids = Guids { seed: format!("{}|{}", x.get("Name"), x.get("StartDate")) };
    let task_guid: HashMap<&str, Vec<u8>> = rows.iter().map(|t| (t.get("UID"), guids.of(&format!("task {}", t.get("UID")), Some(t)))).collect();
    let crew_guid: HashMap<&str, Vec<u8>> = crew.iter().map(|r| (r.get("UID"), guids.of(&format!("resource {}", r.get("UID")), Some(r)))).collect();
    let crew_by_uid: HashMap<&str, &Node> = crew.iter().map(|r| (r.get("UID"), *r)).collect();
    let codes = CodeList::read(&x, &guids, code_table.try_into().map_err(|_| bad("codes"))?, &own_settings);
    let kind_of = |r: &Node| if yes(r, "IsCostResource") { 2 } else { r.get("Type").parse().unwrap_or(1) };

    // Calendars: the base ones first, then the resources'.
    let owner: HashMap<&str, &str> = crew.iter().map(|r| (r.get("CalendarUID"), r.get("UID"))).collect();
    let mut all = list("Calendars");
    let is_base = |c: &Node| c.get("IsBaseCalendar") != "0";
    all.sort_by_key(|c| (!is_base(c), c.get("UID").parse::<i64>().unwrap_or(0)));
    let default = x.get("CalendarUID");
    let mut weeks: HashMap<&str, Work> = HashMap::new();
    let mut calendar_guid: HashMap<&str, Vec<u8>> = HashMap::new();
    let mut dated_days = 0u32;
    for c in &all {
        let uid = c.get("UID");
        let base = is_base(c);
        calendar_guid.insert(uid, guids.of(&format!("calendar {uid}"), Some(c)));
        // Midnight as an end is written 00:00. No shift ends before it starts: one that would lasts until midnight.
        let times = |e: &Node| -> Day {
            let clock = |t: &str| Some(t.get(..2)?.parse::<i64>().ok()? * 60 + t.get(3..5)?.parse::<i64>().ok()?);
            let shift = |t: &Node| { let (from, to) = (clock(t.get("FromTime"))?, clock(t.get("ToTime"))?); Some((from, if to == 0 || to < from { 1_440 } else { to })) };
            let mut day: Day = e.kid("WorkingTimes").map(|w| w.kids().iter().filter_map(shift).filter(|(f, t)| f < t).collect()).unwrap_or_default();
            day.sort_unstable();
            day
        };
        let mut own: [Option<Day>; 7] = Default::default();
        let mut exceptions: Vec<(NaiveDate, NaiveDate, Day, &str, &Node)> = Vec::new();
        for d in c.kid("WeekDays").map(Node::kids).unwrap_or_default() {
            let day = if yes(d, "DayWorking") { times(d) } else { Vec::new() };
            match (d.get("DayType").parse::<usize>(), d.kid("TimePeriod")) {
                (Ok(n @ 1..=7), _) => own[n - 1] = Some(day),
                // A dated day the way SAM's own XML has it (Project 2003's form); newer files list it as an exception.
                (Ok(0), Some(period)) => if let (Some(from), Some(to)) = (at(period, "FromDate"), at(period, "ToDate")) { exceptions.push((from.date(), to.date(), day, "", d)); }
                _ => {}
            }
        }
        for e in c.kid("Exceptions").map(Node::kids).unwrap_or_default() {
            let Some(period) = e.kid("TimePeriod") else { continue };
            let (Some(from), Some(to)) = (at(period, "FromDate"), at(period, "ToDate")) else { continue };
            exceptions.push((from.date(), to.date(), if yes(e, "DayWorking") { times(e) } else { Vec::new() }, e.get("Name"), e));
        }
        let up = if base { Work::usual() } else { weeks.get(c.get("BaseCalendarUID")).cloned().unwrap_or_else(Work::usual) };
        let mut week = Work { days: std::array::from_fn(|n| own[n].clone().unwrap_or_else(|| up.days[n].clone())), dated: up.dated.clone() };
        let usual = Work::usual();
        let mut blob: Vec<u8> = Vec::with_capacity(430);
        let mut changed = !exceptions.is_empty();
        for (n, day) in own.iter().enumerate() {
            let mut b = vec![0u8; 60];
            match day.as_ref().filter(|d| !(base && **d == usual.days[n])) {
                Some(day) => { shifts(&mut b, 2, 4, 8, 20, 40, day); changed = true; }
                None => b[0] = 1,
            }
            blob.extend(b);
        }
        // A rule that repeats is written as the days it gives.
        let mut single: Vec<(NaiveDate, NaiveDate, Day, &str)> = Vec::new();
        for (from, to, day, name, e) in exceptions {
            let kind = e.get("Type").parse::<u8>().unwrap_or(1);
            if kind == 1 && e.get("Period").parse::<u32>().unwrap_or(1) <= 1 { single.push((from, to, day, name)); continue; }
            single.extend(repeated(e).into_iter().map(|d| (d, d, day.clone(), name)));
        }
        single.retain(|(from, to, _, _)| from <= to);
        // By date, and each with a number of its own (byte 80): that program takes days with the same number for one.
        single.sort_by_key(|(from, to, _, _)| (*from, *to));
        blob.extend((single.len() as u32).to_le_bytes());
        for (from, to, day, name) in single {
            let mut d = from;
            for _ in 0..4_000 { if d > to { break; } week.dated.insert(d, day.clone()); let Some(next) = d.succ_opt() else { break }; d = next; }
            let name = if name.is_empty() { Vec::new() } else { unicode(name) };
            let mut b = vec![0u8; 92];
            let days = |d: NaiveDate| ((d - epoch()).num_days().clamp(0, 65_534) as u16).to_le_bytes();
            put(&mut b, 0, &days(from));
            put(&mut b, 2, &days(to));
            put(&mut b, 4, &(((to - from).num_days() + 1).min(65_535) as u16).to_le_bytes());
            shifts(&mut b, 14, 16, 20, 32, 52, &day);
            put(&mut b, 72, &1u16.to_le_bytes());
            dated_days += 1;
            put(&mut b, 80, &dated_days.to_le_bytes());
            if !name.is_empty() { put(&mut b, 84, &0x47u32.to_le_bytes()); }
            put(&mut b, 88, &(name.len() as u32).to_le_bytes());
            blob.extend(b);
            let pad = name.len().next_multiple_of(4) - name.len();
            blob.extend(name);
            blob.extend(vec![0; pad]);
        }
        blob.extend([0; 4]);
        weeks.insert(uid, week);
        let mut row = calendar_row(base, changed, if base { 0 } else { c.get("BaseCalendarUID").parse().unwrap_or(1) }, if base { -1 } else { owner.get(uid).and_then(|u| u.parse().ok()).unwrap_or(0) }, uid.parse().unwrap_or(1), &calendar_guid[uid], base && uid == default);
        let mut count = 0u16;
        let number = uid.parse().unwrap_or(1);
        let name = if base { c.get("Name") } else { owner.get(uid).and_then(|u| crew_by_uid.get(u)).map_or("", |r| r.get("Name")) };
        if !name.is_empty() { calendars.values.insert((number, 1), unicode(name)); count += 1; row[0][8] |= 0x80; }
        if !base {
            // Its own number, its resource's and that of the calendar it stands on.
            if let Some(guid) = owner.get(uid).and_then(|u| crew_guid.get(u)) { put(&mut row[3], 16, guid); }
            if let Some(guid) = calendar_guid.get(c.get("BaseCalendarUID")) { put(&mut row[3], 32, guid); }
        }
        if changed { calendars.values.insert((number, 8), blob); count += 1; }
        put(&mut row[0], 2, &count.to_le_bytes());
        calendars.rows.push(row);
    }
    // Work of nobody has a calendar too.
    let spare = all.iter().filter_map(|c| c.get("UID").parse::<u32>().ok()).max().unwrap_or(0) + 1;
    if !owner.values().any(|u| *u == "0") {
        calendars.rows.push(calendar_row(false, false, default.parse().unwrap_or(1), 0, spare, &guids.of("calendar of nobody", None), false));
    }
    let project_week = weeks.get(default).cloned().unwrap_or_else(Work::usual);

    // Tasks and links.
    let given = list("Assignments");
    let mut of_task: HashMap<&str, Vec<&Node>> = HashMap::new();
    for a in &given { of_task.entry(a.get("TaskUID")).or_default().push(a); }
    // The calendar somebody works a task by: the task's own and the crew's together, unless the task says otherwise.
    // One for each pair of calendars: they may hold a thousand dates, and every task asks several times.
    let known_weeks: std::cell::RefCell<HashMap<(String, String), std::rc::Rc<Work>>> = Default::default();
    let week_of = |t: &Node, crew: Option<&Node>| -> std::rc::Rc<Work> {
        let own = weeks.get_key_value(t.get("CalendarUID"));
        let theirs = crew.filter(|r| kind_of(r) == 1).and_then(|r| weeks.get_key_value(r.get("CalendarUID"))).filter(|_| own.is_none() || !yes(t, "IgnoreResourceCalendar"));
        let key = (own.map_or("", |(uid, _)| uid).to_owned(), theirs.map_or("", |(uid, _)| uid).to_owned());
        known_weeks.borrow_mut().entry(key).or_insert_with(|| std::rc::Rc::new(match (own, theirs) {
            (Some((_, own)), Some((_, theirs))) => own.both(theirs),
            (Some((_, week)), None) | (None, Some((_, week))) => week.clone(),
            (None, None) => project_week.clone(),
        })).clone()
    };
    // The rows with a crew, their own or one of a row under them.
    let mut crewed: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut over: Vec<(u32, &str)> = Vec::new();
    for t in &rows {
        let level: u32 = t.get("OutlineLevel").parse().unwrap_or(0);
        while over.last().is_some_and(|(l, _)| *l >= level) { over.pop(); }
        over.push((level, t.get("UID")));
        if of_task.get(t.get("UID")).is_some_and(|mine| mine.iter().any(|a| crew_by_uid.contains_key(a.get("ResourceUID")))) { crewed.extend(over.iter().map(|(_, uid)| *uid)); }
    }
    let mut above: Vec<(u32, &str)> = Vec::new();
    // The number of a row in the outline, "2.1.3": a WBS code is written where it is another.
    let mut outline: Vec<u32> = Vec::new();
    let mut stops: HashMap<&str, (Option<NaiveDateTime>, Option<NaiveDateTime>)> = HashMap::new();
    // Not the time of day: the same project gives the same file.
    let made = at(&x, "StatusDate").or_else(|| at(&x, "StartDate"));
    let mut link_count = 0u32;
    for (n, t) in rows.iter().enumerate() {
        let uid = t.get("UID");
        let level: u32 = t.get("OutlineLevel").parse().unwrap_or(0);
        while above.last().is_some_and(|(l, _)| *l >= level) { above.pop(); }
        let parent = above.last().map(|(_, u)| *u);
        above.push((level, uid));
        outline.resize(level as usize, 0);
        if let Some(place) = outline.last_mut() { *place += 1; }
        let numbered = outline.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
        let (summary, milestone, manual) = (yes(t, "Summary"), yes(t, "Milestone"), yes(t, "Manual"));
        let (lasts, did) = (minutes(t.get("Duration")), minutes(t.get("ActualDuration")));
        let rest = if t.get("RemainingDuration").is_empty() { lasts - did } else { minutes(t.get("RemainingDuration")) };
        let mine = of_task.get(uid).map(Vec::as_slice).unwrap_or_default();
        let (mut stop, mut resume) = (at(t, "Stop"), at(t, "Resume"));
        if let Some(finished) = at(t, "ActualFinish") {
            (stop, resume) = (Some(finished), resume.or(Some(finished)));
        } else if let (Some(begun), true, false) = (at(t, "ActualStart"), did > 0., summary) {
            let first = mine.iter().filter_map(|a| crew_by_uid.get(a.get("ResourceUID"))).find(|r| kind_of(r) == 1);
            let (end, next) = week_of(t, first.copied()).after(begun, did);
            stop = stop.or(Some(end));
            resume = resume.or(Some(next)).max(stop);
        }
        stops.insert(uid, (stop, resume));
        let (whole, did_work) = (work(t, "Work"), work(t, "ActualWork"));
        let percent_work = if t.get("PercentWorkComplete").is_empty() && whole > 0. { (100. * did_work / whole).round() } else { number(t, "PercentWorkComplete") };
        let or = |name: &str, other: &str| at(t, name).or_else(|| at(t, other));
        // Project takes a task's cost from an.mpp as it stands: its fixed cost and what its assignments cost.
        let cost = |name: &str, fixed: f64| if summary || mine.is_empty() { number(t, name) } else { fixed + mine.iter().map(|a| number(a, name)).sum::<f64>() };
        let fixed_left = (number(t, "FixedCost") - mine.iter().fold(number(t, "ActualCost"), |sum, a| sum - number(a, "ActualCost"))).max(0.);
        let costs = [cost("Cost", number(t, "FixedCost")), cost("ActualCost", number(t, "FixedCost") - fixed_left), cost("RemainingCost", fixed_left)];
        let style = &TASKS[if n == 0 { 0 } else if milestone { 2 } else { 1 }];
        let mut row = [hex(style[0], 47), hex(style[1], 202), hex(style[2], 96), hex(style[3], 64)];
        let n_ = V::Number;
        tasks.set(&mut row, &[
            (23, n_(n as f64)), (86, n_(uid.parse().unwrap_or(0.))), (0, n_(whole)), (2, n_(did_work)), (4, n_(if t.get("RemainingWork").is_empty() { whole - did_work } else { work(t, "RemainingWork") })),
            (5, n_(costs[0])), (7, n_(costs[1])), (8, n_(number(t, "FixedCost"))), (10, n_(costs[2])),
            (17, n_(number(t, "ConstraintType"))), (18, V::Date(at(t, "ConstraintDate"))), (20, n_(0.)), (21, n_(number(t, "FreeSlack"))), (25, n_(number_or(t, "Priority", 500.))),
            (28, n_(did * 10.)), (29, n_(lasts * 10.)), (31, n_(rest * 10.)), (32, n_(number(t, "PercentComplete"))), (33, n_(percent_work)),
            (35, V::Date(at(t, "Start"))), (36, V::Date(at(t, "Finish"))), (37, V::Date(or("EarlyStart", "Start"))), (38, V::Date(or("EarlyFinish", "Finish"))), (39, V::Date(or("LateStart", "Start"))), (40, V::Date(or("LateFinish", "Finish"))),
            (41, V::Date(at(t, "ActualStart"))), (42, V::Date(at(t, "ActualFinish"))), (93, V::Date(at(t, "CreateDate").or(made))), (99, V::Date(resume)), (100, V::Date(stop)),
            (128, n_(if summary { 1. } else { number(t, "Type") })), (160, n_(parent.and_then(|p| p.parse().ok()).unwrap_or(-1.))), (181, n_(number_or(t, "DurationFormat", 7.))), (200, n_(number_or(t, "FixedCostAccrual", 3.))),
            (249, n_(f64::from(level))), (387, V::Date(None)), (401, n_(if weeks.contains_key(t.get("CalendarUID")) { number_or(t, "CalendarUID", -1.) } else { -1. })), (437, V::Date(at(t, "Deadline"))),
            (438, n_(number(t, "TotalSlack"))), (439, n_(number(t, "TotalSlack"))),
            (1143, V::Bytes(task_guid[uid].clone())), (1145, n_(n as f64 + 1.)), (1151, V::Bytes(parent.map_or_else(|| vec![0; 16], |p| task_guid[p].clone()))), (1255, V::Date(None)),
        ]);
        if manual {
            let length = if t.get("ManualDuration").is_empty() { lasts } else { minutes(t.get("ManualDuration")) };
            tasks.set(&mut row, &[(1283, V::Date(or("ManualStart", "Start"))), (1284, V::Date(or("ManualFinish", "Finish"))), (1288, n_(length * 10.)), (1289, n_(7.))]);
        }
        // Without mark 456 a pause in the middle of the task is not shown, though the assignments have it. A pause is a time in which nobody works.
        let paused = {
            let pieces = |a: &Node| -> Vec<(NaiveDateTime, NaiveDateTime, bool)> {
                a.kids().iter().filter(|k| k.name() == "TimephasedData" && matches!(k.get("Type"), "1" | "2")).filter_map(|k| Some((at(k, "Start")?, at(k, "Finish")?, work(k, "Value") > 0.))).collect()
            };
            let all: Vec<_> = mine.iter().map(|a| {
                let week = week_of(t, crew_by_uid.get(a.get("ResourceUID")).copied());
                let mut own = pieces(a);
                // SAM's own XML has no spread, only where the work stopped and where it goes on.
                if own.is_empty() && let Some((stop, resume)) = gap(a, &week) && let (Some(start), Some(finish)) = (at(a, "Start"), at(a, "Finish")) {
                    own = vec![(start, stop, true), (stop, resume, false), (resume, finish, true)];
                }
                (week, own)
            }).collect();
            let worked = || all.iter().flat_map(|(_, p)| p).filter(|p| p.2);
            let (first, last) = (worked().map(|p| p.0).min(), worked().map(|p| p.1).max());
            all.iter().any(|(week, own)| own.iter().any(|(f, u, on)| {
                !on && Some(*f) > first && Some(*u) < last && week.between(*f, *u) > 0. && !worked().any(|p| p.0 < *u && p.1 > *f && week.between(p.0.max(*f), p.1.min(*u)) > 0.)
            }))
        };
        let critical = t.get("ActualFinish").is_empty() && number(t, "TotalSlack") <= number(&x, "CriticalSlackLimit") * number_or(&x, "MinutesPerDay", 480.) * 10.;
        let with_crew = crewed.contains(uid);
        // Without 382 that program lets the rest of a paused task begin where its links allow it, not where it does here.
        let held = mine.iter().any(|a| gap(a, &week_of(t, crew_by_uid.get(a.get("ResourceUID")).copied())).is_some());
        // Without the marks for a crew it counts the hours of nobody as work once it calculates the project. Work that is fixed is always
        // driven by effort there.
        // Started, with nothing done yet and the rest later: the pause begins where the task does.
        let paused = paused || !mine.is_empty() && mine.iter().all(|a| work(a, "ActualWork") == 0. && gap(a, &week_of(t, crew_by_uid.get(a.get("ResourceUID")).copied())).is_some());
        for (field, on) in [(377, with_crew), (380, with_crew && !summary), (386, !with_crew && !paused && !summary), (382, held), (19, critical), (456, paused), (24, milestone), (92, summary), (132, yes(t, "EffortDriven") || t.get("Type") == "2" && !summary), (399, yes(t, "IgnoreResourceCalendar")), (1279, t.get("Active") != "0"), (1280, manual)] { tasks.mark(&mut row, field, on); }
        let title = || if x.get("Title").is_empty() { x.get("Name") } else { x.get("Title") };
        let mut v: Vec<(u16, V)> = vec![(14, V::Text(if t.get("Name").is_empty() && n == 0 { title() } else { t.get("Name") }.to_owned()))];
        v.extend([164, 165, 168, 169, 170].map(|f| (f, V::Number(0.))));
        if !t.get("Notes").is_empty() { v.push((15, V::Bytes(rtf(t.get("Notes"))))); }
        if !t.get("Contact").is_empty() { v.push((112, V::Text(t.get("Contact").to_owned()))); }
        if !t.get("Hyperlink").is_empty() || !t.get("HyperlinkAddress").is_empty() { v.push((215, V::Bytes(link(t.get("Hyperlink"), t.get("HyperlinkAddress"), t.get("HyperlinkSubAddress"))))); }
        if let Some(guid) = calendar_guid.get(t.get("CalendarUID")) { v.push((1144, V::Bytes(guid.clone()))); }
        if !t.get("WBS").is_empty() && t.get("WBS") != numbered && n > 0 { v.push((16, V::Text(t.get("WBS").to_owned()))); }
        if number(t, "PhysicalPercentComplete") > 0. { v.push((1119, V::Number(number(t, "PhysicalPercentComplete")))); }
        for b in t.kids().iter().filter(|k| k.name() == "Baseline") {
            let Some([start, finish, length, unit, work_, cost]) = b.get("Number").parse::<usize>().ok().and_then(|n| BASELINES.get(n)) else { continue };
            v.extend([(*start, V::Date(at(b, "Start"))), (*finish, V::Date(at(b, "Finish"))), (*length, V::Number(minutes(b.get("Duration")) * 10.)), (*unit, V::Number(number_or(t, "DurationFormat", 7.))),
                (*work_, V::Number(work(b, "Work"))), (*cost, V::Number(number(b, "Cost")))]);
        }
        for e in t.kids().iter().filter(|k| k.name() == "ExtendedAttribute") {
            let Some((kind, place)) = e.get("FieldID").parse().ok().and_then(more::custom) else { continue };
            let value = e.get("Value");
            let Some(field) = CUSTOM.iter().find(|(k, _)| *k == kind).and_then(|(_, fields)| fields.get(place - 1)).copied() else { continue };
            match kind {
                Kind::Flag => tasks.mark(&mut row, field, yes(e, "Value")),
                _ if value.is_empty() => {}
                Kind::Text => v.push((field, V::Text(value.to_owned()))),
                Kind::Number | Kind::Cost => v.push((field, V::Number(value.parse().unwrap_or(0.)))),
                Kind::Date | Kind::Start | Kind::Finish => v.push((field, V::Date(time(value)))),
                Kind::Duration => { v.push((field, V::Number(minutes(value) * 10.))); v.push((DURATION_UNITS[place - 1], V::Number(7.))); }
                Kind::Code => {}
            }
        }
        for c in t.kids().iter().filter(|k| k.name() == "OutlineCode") {
            if let Some((field, value)) = codes.of(c) { v.push((field, V::Bytes(value))); }
        }
        tasks.add(row, uid.parse().unwrap_or(0), v);
        for l in t.kids().iter().filter(|k| k.name() == "PredecessorLink") {
            let Some(before) = task_guid.get(l.get("PredecessorUID")) else { continue };
            link_count += 1;
            let mut b = Vec::with_capacity(20);
            for x in [link_count, l.get("PredecessorUID").parse().unwrap_or(0), uid.parse().unwrap_or(0)] { b.extend(x.to_le_bytes()); }
            b.extend((number_or(l, "Type", 1.) as u16).to_le_bytes());
            b.extend((number(l, "LinkLag").round() as i32).to_le_bytes());
            b.extend((number_or(l, "LagFormat", 7.) as u16).to_le_bytes());
            links.rows.push([vec![0, 0, 0, 0, 0, 0, 0, 0, 0xDD, 0], b, vec![0, 0, 0, 0, 0, 0, 0, 0, 0x0F], [guids.of(&format!("link {link_count}"), None), before.clone(), task_guid[uid].clone()].concat()]);
        }
    }

    // Assignments; a task without anybody has one of nobody.
    let mut total: HashMap<&str, [f64; 6]> = HashMap::new();
    let known: Vec<(Option<&Node>, &Node, &str)> = {
        let by_uid: HashMap<&str, &Node> = rows.iter().map(|t| (t.get("UID"), *t)).collect();
        let mut out: Vec<(Option<&Node>, &Node, &str)> = given.iter().filter_map(|a| {
            let r = a.get("ResourceUID");
            (r == "-65535" || crew_by_uid.contains_key(r)).then(|| Some((Some(*a), *by_uid.get(a.get("TaskUID"))?, r))).flatten()
        }).collect();
        let taken: std::collections::HashSet<&str> = out.iter().map(|(_, t, _)| t.get("UID")).collect();
        out.extend(rows.iter().filter(|t| !yes(t, "Summary") && t.get("UID") != "0" && !taken.contains(t.get("UID"))).map(|t| (None, *t, "-65535")));
        out
    };
    for (n, (a, t, who)) in known.into_iter().enumerate() {
        let crew = crew_by_uid.get(who).copied();
        let kind = crew.map(&kind_of);
        let labor = kind.is_none_or(|k| k == 1);
        let (lasts, did) = (minutes(t.get("Duration")) * 1_000., minutes(t.get("ActualDuration")) * 1_000.);
        let (whole, act) = a.map_or((lasts, did), |a| (work(a, "Work"), work(a, "ActualWork")));
        let rem = a.filter(|a| !a.get("RemainingWork").is_empty()).map_or(whole - act, |a| work(a, "RemainingWork"));
        let units = a.map_or(1., |a| number_or(a, "Units", 1.));
        let source = a.unwrap_or(t);
        let (start, finish) = (at(source, "Start"), at(source, "Finish"));
        let (task_stop, task_resume) = stops.get(t.get("UID")).copied().unwrap_or_default();
        let stop = a.and_then(|a| at(a, "Stop")).or(if act > 0. { task_stop } else { None }).or(start);
        let resume = a.and_then(|a| at(a, "Resume")).or(if act > 0. { task_resume } else { None }).or(start);
        let week = week_of(t, crew);
        let mut spread: [Vec<(NaiveDateTime, NaiveDateTime, f64)>; 2] = Default::default();
        for s in a.map(Node::kids).unwrap_or_default().iter().filter(|k| k.name() == "TimephasedData") {
            let Some(to) = (match s.get("Type") { "1" => Some(0), "2" => Some(1), _ => None }) else { continue };
            if let (Some(f), Some(u)) = (at(s, "Start"), at(s, "Finish")) { spread[to].push((f, u, work(s, "Value"))); }
        }
        let steps = |rows: &[(NaiveDateTime, NaiveDateTime, f64)], scale: f64| -> (Steps, f64) {
            let (mut out, mut so_far, mut after): (Steps, f64, f64) = (Vec::new(), 0., 0.);
            for (f, t, value) in rows {
                let here = week.between(*f, *t);
                if here <= 0. { continue; }
                so_far += value;
                after += here;
                let rate = value / here / 1_000. * scale;
                match out.last_mut().filter(|l| (l.1 - rate).abs() < scale * 1e-6) { Some(last) => *last = (so_far, rate, after), None => out.push((so_far, rate, after)) }
            }
            (out, after)
        };
        let ((open, open_time), (finished, _)) = if spread.iter().any(|s| !s.is_empty()) { (steps(&spread[0], 160_000.), steps(&spread[1], 10_000.)) } else {
            let (Some(start), Some(finish)) = (start, finish) else { continue };
            let time = week.between(start, finish);
            let share = if act + rem > 0. { act / (act + rem) } else { 0. };
            let (before, behind) = match a.and_then(|a| gap(a, &week)) {
                Some((stop, resume)) => (week.between(start, stop), week.between(resume, finish)),
                None => (time * share, time * (1. - share)),
            };
            let one = |work: f64, time: f64, scale: f64| if work > 0. && time > 0. { vec![(work, work / time / 1_000. * scale, time)] } else { Vec::new() };
            ((one(rem, behind, 160_000.), behind), (one(act, before, 10_000.), before))
        };
        let rate = if open.len() > 1 && labor { units } else { open.first().map_or(units, |s| s.1 / 160_000.) };
        let working: Vec<f64> = open.iter().map(|s| s.1).filter(|r| *r > 0.).collect();
        let paused = open.len() > 1 && working.windows(2).all(|w| (w[0] - w[1]).abs() < 1.);
        let contour = a.map_or(0., |a| number(a, "WorkContour")) as u32;
        let contour = if paused && contour == 8 { 0 } else { contour };
        let style = &ASSIGNMENTS[usize::from(crew.is_some())];
        let mut row = [hex(style[0], 34), hex(style[1], 110), hex(style[2], 53), hex(style[3], 48)];
        let money = |name: &str| V::Number(a.map_or(0., |a| number(a, name)));
        assignments.set(&mut row, &[
            (0, V::Number(n as f64 + 1.)), (1, V::Number(t.get("UID").parse().unwrap_or(0.))), (2, V::Number(who.parse().unwrap_or(-65_535.))), (7, V::Number(if kind == Some(2) { 6. } else { units * 10_000. })),
            (8, V::Number(whole)), (10, V::Number(act)), (11, V::Number(whole)), (12, V::Number(rem)), (20, V::Date(start)), (21, V::Date(finish)), (24, V::Date(resume)), (264, V::Date(stop)),
            (25, V::Number(a.map_or(0., |a| number(a, "Delay")))), (26, money("Cost")), (28, money("ActualCost")), (29, money("RemainingCost")), (80, money("CostRateTable")),
            (636, V::Bytes(guids.of(&format!("assignment {n}"), a))), (637, V::Bytes(task_guid[t.get("UID")].clone())), (638, V::Bytes(crew_guid.get(who).cloned().unwrap_or_else(|| hex("788bcba08c2a6d4300000000000000ff", 16)))),
        ]);
        // Started today counts too, with no work done yet.
        let started = act > 0. || !source.get("ActualStart").is_empty();
        for (field, on) in [(40, paused || contour == 8), (41, started), (42, act > 0. && rem == 0.), (664, t.get("Active") != "0"), (725, yes(t, "Manual")), (773, crew.is_some()), (644, kind == Some(2)), (651, kind == Some(2))] { assignments.mark(&mut row, field, on); }
        let stopped = a.is_some_and(|a| gap(a, &week).is_some());
        let mut v: Vec<(u16, V)> = vec![(49, V::Bytes(left(rate, &open, open_time, rem, contour, if stopped { 1 } else if act <= 0. { 0 } else { 2 })))];
        if started && act <= 0. { v.push((50, V::Bytes(done(0., &Vec::new(), 0.)))); }
        if act > 0. { v.push((50, V::Bytes(done(finished.first().map_or(units, |s| s.1 / 10_000.), &finished, act)))); }
        if let Some(r) = crew { v.push((267, V::Number(number(r, "CostPerUse") * if labor { units } else { 1. }))); }
        if kind == Some(2) { v.push((652, V::Bytes(hex(COST_TABLE, COST_TABLE.len() / 2)))); }
        if let Some(b) = a.and_then(|a| a.kids().iter().find(|k| k.name() == "Baseline" && k.get("Number") == "0")) {
            v.extend([(16, V::Number(work(b, "Work"))), (32, V::Number(number(b, "Cost"))), (146, V::Date(at(b, "Start"))), (147, V::Date(at(b, "Finish")))]);
        }
        assignments.add(row, n as u32 + 1, v);
        if let (Some(r), Some(a)) = (crew, a) {
            let sum = total.entry(r.get("UID")).or_default();
            for (sum, x) in sum.iter_mut().zip([whole, act, rem, number(a, "Cost"), number(a, "ActualCost"), number(a, "RemainingCost")]) { *sum += x; }
        }
    }

    // Resources; the first row is nobody's.
    let mut nobody = [hex(RESOURCES[0][0], 37), hex(RESOURCES[0][1], 172), hex(RESOURCES[0][2], 51), hex(RESOURCES[0][3], 40)];
    resources.set(&mut nobody, &[(0, V::Number(0.)), (27, V::Number(0.)), (56, V::Number(f64::from(spare))), (6, V::Number(0.)), (13, V::Number(0.)), (22, V::Number(0.)), (26, V::Number(0.)), (38, V::Number(0.)), (12, V::Number(0.)), (21, V::Number(0.)),
        (728, V::Bytes(hex(BUILT_IN, 16))), (730, V::Number(1.)), (729, V::Bytes(hex(BUILT_IN, 16)))]);
    resources.add(nobody, 0, Vec::new());
    for (n, r) in crew.iter().enumerate() {
        let (uid, kind) = (r.get("UID"), kind_of(r));
        let style = &RESOURCES[usize::from(kind != 1)];
        let mut row = [hex(style[0], 37), hex(style[1], 172), hex(style[2], 51), hex(style[3], 40)];
        let [whole, act, rem, cost, paid, to_pay] = total.get(uid).copied().unwrap_or_default();
        let own = Some(r.get("CalendarUID")).filter(|c| weeks.contains_key(c));
        let n_ = V::Number;
        resources.set(&mut row, &[
            (0, n_(n as f64 + 1.)), (27, n_(uid.parse().unwrap_or(0.))), (4, n_(number_or(r, "MaxUnits", 1.) * 10_000.)), (6, n_(number(r, "StandardRate"))), (7, n_(number(r, "OvertimeRate"))), (18, n_(number(r, "CostPerUse"))), (19, n_(number_or(r, "AccrueAt", 3.))),
            (13, n_(whole)), (14, n_(act)), (22, n_(rem)), (38, n_(whole)), (12, n_(cost)), (11, n_(paid)), (21, n_(to_pay)), (26, n_(number(r, "PeakUnits") * 10_000.)),
            (56, n_(own.and_then(|c| c.parse().ok()).unwrap_or(-1.))), (70, n_(if kind == 1 { number_or(r, "StandardRateFormat", 2.) } else { 8. })), (71, n_(number_or(r, "OvertimeRateFormat", 2.))), (272, n_(if kind == 1 { 0. } else { 1. })),
            (728, V::Bytes(crew_guid[uid].clone())), (730, n_(n as f64 + 2.)), (729, V::Bytes(own.and_then(|c| calendar_guid.get(c)).cloned().unwrap_or_else(|| crew_guid[uid].clone()))),
        ]);
        if kind == 2 { row[2][8] = 0x3B; }
        let mut v: Vec<(u16, V)> = vec![(1, V::Text(r.get("Name").to_owned())), (2, V::Text(if r.get("Initials").is_empty() { r.get("Name").chars().take(1).collect() } else { r.get("Initials").to_owned() }))];
        for (field, name) in [(3, "Group"), (10, "Code"), (35, "EmailAddress"), (299, "MaterialLabel")] { if !r.get(name).is_empty() { v.push((field, V::Text(r.get(name).to_owned()))); } }
        if !r.get("Notes").is_empty() { v.push((20, V::Bytes(rtf(r.get("Notes"))))); }
        let mut prices: BTreeMap<u16, Vec<&Node>> = BTreeMap::new();
        for p in r.kid("Rates").map(Node::kids).unwrap_or_default() { prices.entry(p.get("RateTable").parse().unwrap_or(0)).or_default().push(p); }
        for (table, mut rows) in prices.into_iter().filter(|(t, _)| *t < 5) {
            rows.sort_by_key(|p| at(p, "RatesFrom"));
            let mut b = Vec::new();
            for x in [rows.len() as u16, 4] { b.extend(x.to_le_bytes()); }
            for x in [16u32, 0, 0] { b.extend(x.to_le_bytes()); }
            for (n, p) in rows.iter().enumerate() {
                let until = rows.get(n + 1).and_then(|next| at(next, "RatesFrom")).map_or(0x340A_75F7, |at| ((at - epoch().and_time(NaiveTime::MIN)).num_seconds() / 6) as u32);
                doubles(&mut b, &[number(p, "StandardRate")]);
                b.extend((number_or(p, "StandardRateFormat", 2.) as u16).to_le_bytes());
                b.extend([0; 6]);
                doubles(&mut b, &[number(p, "OvertimeRate")]);
                b.extend((number_or(p, "OvertimeRateFormat", 2.) as u16).to_le_bytes());
                b.extend([0; 6]);
                doubles(&mut b, &[number(p, "CostPerUse")]);
                b.extend(until.to_le_bytes());
            }
            v.push((61 + table, V::Bytes(b)));
        }
        if let Some(b) = r.kids().iter().find(|k| k.name() == "Baseline" && k.get("Number") == "0") { v.extend([(15, V::Number(work(b, "Work"))), (17, V::Number(number(b, "Cost")))]); }
        for e in r.kids().iter().filter(|k| k.name() == "ExtendedAttribute") {
            let Some((id, (kind, place))) = e.get("FieldID").parse::<i64>().ok().and_then(|id| Some((id, more::resource_custom(id)?))) else { continue };
            let (field, value) = ((id - more::OF_RESOURCES) as u16, e.get("Value"));
            match kind {
                Kind::Flag => resources.mark(&mut row, field, yes(e, "Value")),
                _ if value.is_empty() => {}
                Kind::Text => v.push((field, V::Text(value.to_owned()))),
                Kind::Number | Kind::Cost => v.push((field, V::Number(value.parse().unwrap_or(0.)))),
                Kind::Date | Kind::Start | Kind::Finish => v.push((field, V::Date(time(value)))),
                Kind::Duration => { v.push((field, V::Number(minutes(value) * 10.))); v.push((RESOURCE_DURATION_UNITS[place - 1], V::Number(7.))); }
                Kind::Code => {}
            }
        }
        for c in r.kids().iter().filter(|k| k.name() == "OutlineCode") {
            if let Some((field, value)) = codes.of(c) { v.push((field, V::Bytes(value))); }
        }
        resources.add(row, uid.parse().unwrap_or(0), v);
    }

    // The settings and the sizes of the tables.
    // In the order of their numbers: the same project gives the same file.
    let mut changes: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let mut save = |name: &str, bytes: Vec<u8>| -> Result<()> {
        file.create_stream(format!("{DIR}/{name}")).and_then(|mut s| s.write_all(&bytes)).map_err(|e| format!("The .mpp could not be written: {e}"))
    };
    for (t, key) in [(&tasks, 1u32), (&resources, 2), (&calendars, 3), (&assignments, 4), (&links, 5)] {
        let pack = |meta: usize| -> [Vec<u8>; 2] {
            let (mut data, mut out) = (Vec::new(), Vec::new());
            for row in &t.rows {
                let mut m = row[meta].clone();
                put(&mut m, 4, &(data.len() as u32).to_le_bytes());
                out.extend(m);
                data.extend(&row[meta + 1]);
            }
            let mut head = t.heads[meta / 2].clone();
            put(&mut head, 8, &(t.rows.len() as u32).to_le_bytes());
            put(&mut head, 12, &(data.len() as u32).to_le_bytes());
            [[head, out].concat(), data]
        };
        let ([meta, data], [meta2, data2]) = (pack(0), pack(2));
        for (part, bytes) in [("FixedMeta", meta), ("FixedData", data), ("Fixed2Meta", meta2), ("Fixed2Data", data2)] { save(&format!("{}/{part}", t.name), bytes)?; }
        changes.insert(0x0100_0000 + key, (t.rows.len() as u32).to_le_bytes().to_vec());
        if t.class == 0 { continue; }
        let (mut index, mut data): (Vec<u8>, Vec<u8>) = Default::default();
        for ((uid, field), value) in &t.values {
            index.extend(uid.to_le_bytes());
            index.extend((data.len() as u32).to_le_bytes());
            index.extend(field.to_le_bytes());
            index.extend(t.class.to_le_bytes());
            data.extend((value.len() as u32).to_le_bytes());
            data.extend(value);
        }
        let mut head = t.heads[2].clone();
        put(&mut head, 8, &(t.values.len() as u32).to_le_bytes());
        put(&mut head, 20, &(data.len() as u32).to_le_bytes());
        changes.insert(0x0001_0000 + key, (data.len() as u32).to_le_bytes().to_vec());
        save(&format!("{}/VarMeta", t.name), [head, index].concat())?;
        save(&format!("{}/Var2Data", t.name), data)?;
    }
    for (name, bytes) in codes.streams { save(&name, bytes)?; }
    changes.insert(0x0100_0008, codes.size[0].to_le_bytes().to_vec());
    changes.insert(0x0001_0008, codes.size[1].to_le_bytes().to_vec());
    changes.insert(0x0240_138C, codes.all);
    changes.insert(0x0080_0004, vec![0; 4]);
    let last = rows.iter().filter_map(|t| at(t, "Finish")).max();
    changes.insert(0x0240_0002, date(at(&x, "StartDate").or_else(|| rows.iter().filter_map(|t| at(t, "Start")).min())).to_vec());
    changes.insert(0x0240_0003, date(at(&x, "FinishDate").or(last).max(last)).to_vec());
    changes.insert(0x0240_0045, date(at(&x, "StatusDate")).to_vec());
    let title = if x.get("Title").is_empty() { x.get("Name") } else { x.get("Title") };
    for (key, text) in [(0u32, x.get("Company")), (1, x.get("Manager")), (8, title), (9, x.get("Subject")), (12, x.get("Author")), (0x10, x.get("CurrencySymbol")), (0x13BB, x.get("CurrencyCode")),
        (0x0E, all.iter().find(|c| c.get("UID") == default).map_or("Standard", |c| c.get("Name")))] {
        if !text.is_empty() { changes.insert(0x0240_0000 + key, unicode(text)); }
    }
    for (key, name) in [(0x1D, "MinutesPerDay"), (0x1E, "MinutesPerWeek")] { if number(&x, name) > 0. { changes.insert(0x0240_0000 + key, (number(&x, name) as u32).to_le_bytes().to_vec()); } }
    if number(&x, "DaysPerMonth") > 0. { changes.insert(0x0240_138F, (number(&x, "DaysPerMonth") as u16).to_le_bytes().to_vec()); }
    changes.insert(0x0240_003A, u16::from(yes(&x, "HonorConstraints")).to_le_bytes().to_vec());
    for (key, value) in changes {
        match entries.iter_mut().find(|(k, _, _)| *k == key) { Some(e) => e.2 = value, None => entries.push((key, if value.len() == 2 || value.len() == 4 { value.len() as u32 } else { 0 }, value)) }
    }
    let mut body = Vec::with_capacity(settings.len());
    let count = entries.len() as u16;
    for (key, attribute, value) in entries {
        for x in [value.len() as u32, key, attribute] { body.extend(x.to_le_bytes()); }
        let odd = value.len() & 1;
        body.extend(value);
        body.extend(vec![0; odd]);
    }
    let mut head = settings.get(..16).unwrap_or_default().to_vec();
    let size = (body.len() + 12) as u32;
    put(&mut head, 0, &size.to_le_bytes());
    put(&mut head, 4, &size.to_le_bytes());
    put(&mut head, 12, &count.to_le_bytes());
    save("Props", [head, body].concat())?;
    file.flush().map_err(|e| format!("The .mpp could not be written: {e}"))?;
    Ok(file.into_inner().into_inner())
}

fn calendar_row(base: bool, changed: bool, above: i32, owner: i32, uid: u32, guid: &[u8], default: bool) -> [Vec<u8>; 4] {
    let kind = match (base, changed) { (true, false) => 0x8F, (true, true) => 0xCF, (false, true) => 0x4E, (false, false) => 0x0E };
    [vec![0, 0, 0, 0, 0, 0, 0, 0, kind, 0], [above.to_le_bytes(), owner.to_le_bytes(), uid.to_le_bytes()].concat(), vec![0, 0, 0, 0, 0, 0, 0, 0, if default { 0x1E } else { 0x0E }, 0], [guid.to_vec(), vec![0; 32]].concat()]
}

/// The names of the custom fields, and the outline codes with their values.
struct CodeList {
    streams: Vec<(String, Vec<u8>)>,
    /// Rows and bytes of values of the codes' table.
    size: [u32; 2],
    /// The list of all codes, in the settings.
    all: Vec<u8>,
    /// A value of a code, by the field and the value's number in the XML: this format's field and what a task holds.
    values: HashMap<(i64, String), (u16, Vec<u8>)>,
}
/// Codes have fields of their own in this format, two numbers apart: these for the first of tasks and of resources.
const FIRST_CODE: [u16; 2] = [417, 279];
/// How the numbers of a table's fields begin: tasks, resources.
const OWNER: [u32; 2] = [0x0B40_0000, 0x0C40_0000];
const RESOURCE_DURATION_UNITS: [u16; 10] = [120, 121, 122, 245, 246, 247, 248, 249, 250, 251];
/// Whose field a number in the XML is (tasks 0, resources 1), its kind and its place.
fn owned(field: i64) -> Option<(usize, Kind, usize)> {
    more::custom(field).map(|(k, n)| (0, k, n)).or_else(|| more::resource_custom(field).map(|(k, n)| (1, k, n)))
}
/// The number every file has for nobody, and for the code of resources that is always there (RBS).
const BUILT_IN: &str = "7e8bcba08c2a6d4300000000000000ff";
/// `[length][length][count]` and nothing: an empty list of the table's settings.
const EMPTY_LIST: [u8; 12] = [8, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0];
impl CodeList {
    /// `table`: the table as it is in the empty file, `settings`: the task and the resource table's own settings.
    fn read(x: &Node, guids: &Guids, table: [Vec<u8>; 5], settings: &[Vec<u8>; 2]) -> Self {
        let list = |name: &str| x.kid(name).map(Node::kids).unwrap_or_default();
        let mut names: [Vec<(u32, &str)>; 2] = Default::default();
        let mut field_of: HashMap<String, i64> = HashMap::new();
        for a in list("ExtendedAttributes") {
            let Ok(field) = a.get("FieldID").parse::<i64>() else { continue };
            let Some((whose, kind, place)) = owned(field) else { continue };
            if !a.get("Ltuid").is_empty() { field_of.insert(a.get("Ltuid").to_ascii_uppercase(), field); }
            let own = match (whose, kind) {
                (1, _) => (field - more::OF_RESOURCES) as u16,
                (_, Kind::Code) => FIRST_CODE[0] - 1 + 2 * (place as u16 - 1),
                _ => CUSTOM.iter().find(|(k, _)| *k == kind).map_or(0, |(_, f)| f[place - 1]),
            };
            if !a.get("Alias").is_empty() { names[whose].push((OWNER[whose] + u32::from(own), a.get("Alias"))); }
        }
        for names in &mut names { names.sort_unstable(); names.dedup_by_key(|n| n.0); }
        let [meta, data, meta2, data2, index] = table;
        let (mut meta, mut data, mut meta2, mut data2) = (meta, data, meta2, data2);
        let (mut values_index, mut values_data): (Vec<u8>, Vec<u8>) = (Vec::new(), Vec::new());
        let mut value = |uid: u32, field: u16, bytes: Vec<u8>| {
            values_index.extend(uid.to_le_bytes());
            values_index.extend((values_data.len() as u32).to_le_bytes());
            values_index.extend(field.to_le_bytes());
            values_index.extend(0x1640u16.to_le_bytes());
            values_data.extend((bytes.len() as u32).to_le_bytes());
            values_data.extend(bytes);
        };
        value(0, 23, vec![0; 8]);
        let (mut uid, mut tables, mut uses, mut values): (u32, Vec<u8>, [Vec<u8>; 2], HashMap<(i64, String), (u16, Vec<u8>)>) = Default::default();
        let mut count = [0u32; 2];
        for code in list("OutlineCodes") {
            let Some(field) = code.get("FieldID").parse().ok().or_else(|| field_of.get(&code.get("Guid").to_ascii_uppercase()).copied()) else { continue };
            let Some((whose, Kind::Code, place)) = owned(field) else { continue };
            let rows = code.kid("Values").map(Node::kids).unwrap_or_default();
            if rows.is_empty() { continue; }
            count[whose] += 1;
            let said = ["code", "resource code"][whose];
            let table = guids.of(&format!("{said} {place}"), None);
            let level = |v: &Node| -> u16 {
                let (mut depth, mut above) = (1, v.get("ParentValueID").to_owned());
                while let Some(p) = rows.iter().find(|r| r.get("ValueID") == above).filter(|_| depth < 20) { depth += 1; above = p.get("ParentValueID").to_owned(); }
                depth
            };
            let base = uid;
            let number = |id: &str| rows.iter().position(|r| r.get("ValueID") == id).map_or(0, |n| base + n as u32 + 1);
            let mut deepest = 1;
            for (n, v) in rows.iter().enumerate() {
                uid += 1;
                let (depth, own) = (level(v), guids.of(&format!("{said} {place} value {}", v.get("ValueID")), None));
                deepest = deepest.max(depth);
                let parent = rows.iter().any(|r| r.get("ParentValueID") == v.get("ValueID"));
                meta.extend([0, 0, 2, 0]);
                meta.extend((data.len() as u32).to_le_bytes());
                meta.extend([if parent { 0xDB } else { 0xD3 }, 1]);
                data.extend(uid.to_le_bytes());
                data.extend(uid.to_le_bytes());
                data.extend(depth.to_le_bytes());
                data.extend(number(v.get("ParentValueID")).to_le_bytes());
                meta2.extend([0; 4]);
                meta2.extend((data2.len() as u32).to_le_bytes());
                meta2.extend([0x1F, 0]);
                data2.extend(&own);
                data2.extend([0x15, 0]);
                data2.extend(&table);
                value(uid, 22, unicode(v.get("Value")));
                value(uid, 23, (n as f64 + 1.).to_le_bytes().to_vec());
                let mut held = vec![1, 7];
                held.extend(uid.to_le_bytes());
                held.extend(&own);
                held.extend([0; 4]);
                values.insert((field, v.get("ValueID").to_owned()), (FIRST_CODE[whose] + 2 * (place as u16 - 1), held));
            }
            tables.extend(&table);
            tables.extend(u32::from(deepest).to_le_bytes());
            for _ in 0..deepest { for x in [3u32, u32::from(b'.'), 0] { tables.extend(x.to_le_bytes()); } }
            tables.extend([4, 1, 0, 0, 0, 0]);
            // Which field uses which list of values.
            let own = OWNER[whose] + u32::from(FIRST_CODE[whose] - 1) + 2 * (place as u32 - 1);
            let uses = &mut uses[whose];
            for x in if whose == 0 { [own, 8, 0x0F40_4050 + place as u32 - 1, 7, 0] } else { [own, 8, u32::MAX, 0xFFFF, 0] } { uses.extend(x.to_le_bytes()); }
            uses.extend([0xB7, 0x39, 0, 0, 0xBE, 0x8B, 0xEB, 0x4C, 0x82, 0xC4, 0xFA, 0x8C]);
            uses.extend(own.to_be_bytes());
            uses.extend(&table);
            uses.extend([0; 36]);
        }
        let mut all = (count[0] + count[1] + 1).to_le_bytes().to_vec();
        all.extend(hex(BUILT_IN, 16));
        all.extend([0; 4]);
        all.extend(tables);
        for (m, d) in [(&mut meta, data.len()), (&mut meta2, data2.len())] {
            let rows = ((m.len() - 16) / 10) as u32;
            put(m, 8, &rows.to_le_bytes());
            put(m, 12, &(d as u32).to_le_bytes());
        }
        let size = [((meta.len() - 16) / 10) as u32, values_data.len() as u32];
        let mut head = index.get(..24).unwrap_or_default().to_vec();
        put(&mut head, 8, &((values_index.len() / 12) as u32).to_le_bytes());
        put(&mut head, 20, &(values_data.len() as u32).to_le_bytes());
        let own = |n: usize| {
            let (names, uses) = (&names[n], &uses[n]);
            // The names: a list of fields with the place of each name, then the names, 104 bytes each.
            let mut own: Vec<u8> = Vec::new();
            if names.is_empty() { own.extend(EMPTY_LIST); } else {
                let n = names.len() as u32;
                for x in [8 + n * 112, 8 + n * 112, n] { own.extend(x.to_le_bytes()); }
                for (at, (field, _)) in names.iter().enumerate() { own.extend(field.to_le_bytes()); own.extend((8 + n * 8 + at as u32 * 104).to_le_bytes()); }
                for (_, name) in names { let mut b: Vec<u8> = name.encode_utf16().take(51).flat_map(u16::to_le_bytes).collect(); b.resize(104, 0); own.extend(b); }
            }
            own.extend(EMPTY_LIST);
            own.extend(EMPTY_LIST);
            own.extend(count[n].to_le_bytes());
            own.extend((uses.len() as u32).to_le_bytes());
            own.extend(uses);
            // The table's settings: 16 bytes, for tasks one small entry, then this one.
            let mut out = settings[n].get(..if n == 0 { 16 + 12 + 2 } else { 16 }).unwrap_or_default().to_vec();
            for x in [own.len() as u32, 0x0440_0001, 0] { out.extend(x.to_le_bytes()); }
            out.extend(&own);
            let whole = (out.len() as u32 - 4).to_le_bytes();
            put(&mut out, 0, &whole);
            put(&mut out, 4, &whole);
            out
        };
        let (of_tasks, of_resources) = (own(0), own(1));
        let streams = vec![
            ("TBkndOutlCode/FixedMeta".to_owned(), meta), ("TBkndOutlCode/FixedData".to_owned(), data), ("TBkndOutlCode/Fixed2Meta".to_owned(), meta2), ("TBkndOutlCode/Fixed2Data".to_owned(), data2),
            ("TBkndOutlCode/VarMeta".to_owned(), [head, values_index].concat()), ("TBkndOutlCode/Var2Data".to_owned(), values_data), ("TBkndTask/Props".to_owned(), of_tasks), ("TBkndRsc/Props".to_owned(), of_resources),
        ];
        Self { streams, size, all, values }
    }
    fn of(&self, code: &Node) -> Option<(u16, Vec<u8>)> { self.values.get(&(code.get("FieldID").parse().ok()?, code.get("ValueID").to_owned())).cloned() }
}

/// Start, finish, duration, its unit, work and cost of baselines 0 to 10.
const BASELINES: [[u16; 6]; 11] = [
    [43, 44, 27, 179, 1, 6], [482, 483, 487, 488, 485, 484], [493, 494, 498, 499, 496, 495], [504, 505, 509, 510, 507, 506], [515, 516, 520, 521, 518, 517], [526, 527, 531, 532, 529, 528],
    [544, 545, 549, 550, 547, 546], [555, 556, 560, 561, 558, 557], [566, 567, 571, 572, 569, 568], [577, 578, 582, 583, 580, 579], [588, 589, 593, 594, 591, 590],
];
/// The numbers of the custom fields in this format.
const CUSTOM: [(Kind, &[u16]); 8] = [
    (Kind::Text, &[51, 54, 57, 60, 63, 66, 67, 68, 69, 70, 317, 318, 319, 320, 321, 322, 323, 324, 325, 326, 327, 328, 329, 330, 331, 332, 333, 334, 335, 336]),
    (Kind::Number, &[87, 88, 89, 90, 91, 302, 303, 304, 305, 306, 307, 308, 309, 310, 311, 312, 313, 314, 315, 316]),
    (Kind::Date, &[265, 266, 267, 268, 269, 270, 271, 272, 273, 274]),
    (Kind::Start, &[52, 55, 58, 61, 64, 282, 284, 286, 288, 290]),
    (Kind::Finish, &[53, 56, 59, 62, 65, 283, 285, 287, 289, 291]),
    (Kind::Cost, &[106, 107, 108, 258, 259, 260, 261, 262, 263, 264]),
    (Kind::Duration, &[103, 104, 105, 275, 276, 277, 278, 279, 280, 281]),
    (Kind::Flag, &[72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 292, 293, 294, 295, 296, 297, 298, 299, 300, 301]),
];
const DURATION_UNITS: [u16; 10] = [183, 184, 185, 337, 338, 339, 340, 341, 342, 343];

#[cfg(test)]
mod tests {
    use super::*;

    /// One value of a table, taken out of the file as that program would.
    fn value(mpp: &[u8], table: &str, uid: u32, field: u16) -> Option<Vec<u8>> {
        let mut file = cfb::CompoundFile::open(Cursor::new(mpp.to_vec())).unwrap();
        let mut stream = |name: &str| { let mut out = Vec::new(); file.open_stream(format!("{DIR}/{table}/{name}")).unwrap().read_to_end(&mut out).unwrap(); out };
        let (index, data) = (stream("VarMeta"), stream("Var2Data"));
        let at = index[24..].chunks_exact(12).find(|e| word(e, 0) == uid && half(e, 8) == field).map(|e| word(e, 4) as usize)?;
        Some(data[at + 4..at + 4 + word(&data, at) as usize].to_vec())
    }

    #[test]
    fn special_days_go_by_date_and_each_has_a_number_of_its_own() {
        let day = |date: &str| format!("<WeekDay><DayType>0</DayType><DayWorking>0</DayWorking><TimePeriod><FromDate>{date}T00:00:00</FromDate><ToDate>{date}T00:00:00</ToDate></TimePeriod></WeekDay>");
        let xml = format!("<Project xmlns=\"http://schemas.microsoft.com/project\"><Name>P</Name><StartDate>2027-01-04T08:00:00</StartDate><CalendarUID>1</CalendarUID><Calendars><Calendar><UID>1</UID><Name>Site</Name>\
            <IsBaseCalendar>1</IsBaseCalendar><WeekDays>{}{}</WeekDays></Calendar></Calendars><Tasks><Task><UID>1</UID><ID>1</ID><Name>Dig</Name><OutlineLevel>1</OutlineLevel><Start>2027-01-04T08:00:00</Start>\
            <Finish>2027-01-04T17:00:00</Finish><Duration>PT8H0M0S</Duration></Task></Tasks></Project>", day("2027-10-11"), day("2027-04-02"));
        let mpp = write(xml.as_bytes()).unwrap();
        assert_eq!(mpp, write(xml.as_bytes()).unwrap(), "the same project gives the same file");
        let days = value(&mpp, "TBkndCal", 1, 8).unwrap();
        assert_eq!(word(&days, 420), 2);
        let (first, second) = (&days[424..516], &days[516..608]);
        let since = |y, m, d| (NaiveDate::from_ymd_opt(y, m, d).unwrap() - epoch()).num_days() as u16;
        assert_eq!([half(first, 0), half(second, 0)], [since(2027, 4, 2), since(2027, 10, 11)]);
        assert!(word(first, 80) != 0 && word(first, 80) != word(second, 80));
    }

    #[test]
    fn a_code_and_a_field_of_a_resource_are_in_the_file() {
        let xml = "<Project xmlns=\"http://schemas.microsoft.com/project\"><Name>P</Name><StartDate>2027-01-04T08:00:00</StartDate><OutlineCodes><OutlineCode><FieldID>205521174</FieldID><Values><Value><ValueID>7</ValueID>\
            <ParentValueID>0</ParentValueID><Value>North</Value></Value></Values></OutlineCode></OutlineCodes><ExtendedAttributes><ExtendedAttribute><FieldID>205521174</FieldID><Alias>Trade</Alias></ExtendedAttribute></ExtendedAttributes>\
            <Resources><Resource><UID>1</UID><ID>1</ID><Name>Ann</Name><Type>1</Type><ExtendedAttribute><FieldID>205520904</FieldID><Value>B-12</Value></ExtendedAttribute>\
            <OutlineCode><FieldID>205521174</FieldID><ValueID>7</ValueID></OutlineCode></Resource></Resources></Project>";
        let mpp = write(xml.as_bytes()).unwrap();
        assert_eq!(value(&mpp, "TBkndRsc", 1, 8).unwrap(), unicode("B-12"));
        assert_eq!(value(&mpp, "TBkndRsc", 1, 279).unwrap()[..6], [1, 7, 1, 0, 0, 0]);
        assert_eq!(value(&mpp, "TBkndOutlCode", 1, 22).unwrap(), unicode("North"));
        let (_, read) = super::super::mpp::project(&mpp).unwrap();
        let read = String::from_utf8(read).unwrap();
        for want in ["<Alias>Trade</Alias>", "<FieldID>205520904</FieldID><Value>B-12</Value>", "<OutlineCode><FieldID>205521174</FieldID><ValueID>"] { assert!(read.contains(want), "{want}"); }
    }
}
