//! What a layout with `TableLook::task_list` and `GanttSettings::task_bars` shows differently: the table and the chart as Microsoft
//! Project has them (sam_domain::task_sheet, measured on Project 2024). Texts, order, signs and lines as plain data, one source for
//! the screen (gantt.rs), the browser and the printout (print.rs).
use crate::gantt::Row;
use crate::lang::{day, trs};
use chrono::{Datelike, NaiveDateTime};
use sam_domain::layouts::ActivityColumn as C;
use std::collections::BTreeMap;

// ---- Dates ----------------------------------------------------------------------------------

/// A day as the computer writes it in short: the order of year, month and day, the sign between them, and whether 1 is "01". The year
/// has two digits, as Project shows it whatever the computer's own format says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortDay {
    pub order: [char; 3],
    pub by: char,
    pub zeros: bool,
}

impl ShortDay {
    /// The way of a region ("en-CA", "de_AT", "fr"); of a region SAM does not know, that of its language.
    pub fn of(locale: &str) -> Self {
        let locale = locale.replace('_', "-").to_ascii_lowercase();
        let language = locale.split('-').next().unwrap_or_default();
        let is = |list: &[&str]| list.iter().any(|one| *one == locale || *one == language);
        let (ymd, dmy, mdy) = (['y', 'm', 'd'], ['d', 'm', 'y'], ['m', 'd', 'y']);
        let new = |order, by, zeros| Self { order, by, zeros };
        if is(&["en-us", "en-ph", "es-us"]) || locale == "en" || locale.is_empty() {
            new(mdy, '/', false)
        } else if is(&["en-ca", "fr-ca", "sv", "lt", "ko", "en-se"]) {
            new(ymd, '-', true)
        } else if is(&["zh", "ja", "fa", "en-za"]) {
            new(ymd, '/', true)
        } else if is(&["hu"]) {
            new(ymd, '.', true)
        } else if is(&["nl", "da", "en-in", "hi", "es-cl", "pt-pt-x"]) && !is(&["nl-be"]) {
            new(dmy, '-', true)
        } else if is(&["de", "pl", "ru", "uk", "tr", "ro", "bg", "nb", "no", "nn", "et", "lv", "sr", "hr", "sl", "kk", "fr-ch", "it-ch"]) {
            new(dmy, '.', true)
        } else if is(&["cs", "sk", "fi"]) {
            new(dmy, '.', false)
        } else {
            new(dmy, '/', true)
        }
    }

    fn text(self, day: chrono::NaiveDate, year: bool) -> String {
        let two = |n: u32| if self.zeros { format!("{n:02}") } else { n.to_string() };
        self.order
.iter()
.filter(|part| year || **part != 'y')
.map(|part| match part {
                'y' => format!("{:02}", day.year().rem_euclid(100)),
                'm' => two(day.month()),
                _ => two(day.day()),
            })
.collect::<Vec<_>>()
.join(&self.by.to_string())
    }
}

#[cfg(not(any(test, feature = "test-state")))]
static SHORT: std::sync::RwLock<Option<ShortDay>> = std::sync::RwLock::new(None);
#[cfg(any(test, feature = "test-state"))]
thread_local! {
    static SHORT: std::cell::Cell<Option<ShortDay>> = const { std::cell::Cell::new(None) };
}

/// The computer's own region, said once at the start (the browser says its language).
pub fn set_region(locale: &str) {
    let own = Some(ShortDay::of(locale));
    #[cfg(not(any(test, feature = "test-state")))]
    { *SHORT.write().unwrap_or_else(std::sync::PoisonError::into_inner) = own; }
    #[cfg(any(test, feature = "test-state"))]
    SHORT.with(|s| s.set(own));
}

fn short() -> ShortDay {
    #[cfg(not(any(test, feature = "test-state")))]
    let own = *SHORT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    #[cfg(any(test, feature = "test-state"))]
    let own = SHORT.with(std::cell::Cell::get);
    own.unwrap_or_else(|| ShortDay::of(""))
}

fn when(stored: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(stored, "%Y-%m-%d %H:%M").ok()
}

/// A stored date with its weekday: "Wed 13-08-28". Nothing for no date.
pub fn weekday_date(stored: &str) -> String {
    when(stored).map(|t| day(format!("{} {}", t.format("%a"), short().text(t.date(), true)))).unwrap_or_default()
}

/// Day and month alone, beside a milestone: "09-25".
pub fn month_day(stored: &str) -> String {
    when(stored).map(|t| short().text(t.date(), false)).unwrap_or_default()
}

// ---- Durations, links, names ----------------------------------------------------------------

/// "20 days", "1 day", "2.5 days": decimal hours in days of `span` (the activity's calendar), or of eight hours.
pub fn days_text(hours: &str, span: Option<[i64; 4]>) -> String {
    let Ok(minutes) = sam_domain::work_time::parse_minutes(hours.trim()) else { return hours.to_owned() };
    let per_day = span.map(|s| s[0]).filter(|m| *m > 0).unwrap_or(480);
    let hundredths = (minutes * 100 + per_day.signum() * per_day / 2).div_euclid(per_day);
    let (whole, part) = (hundredths / 100, (hundredths % 100).abs());
    let sign = if hundredths < 0 && whole == 0 { "-" } else { "" };
    let number = match part {
        0 => whole.to_string(),
        p if p % 10 == 0 => format!("{sign}{whole}.{}", p / 10),
        p => format!("{sign}{whole}.{p:02}"),
    };
    if number == "1" { trs("1 day".to_owned()) } else { trs(format!("{number} days")) }
}

/// Links as Project writes them: "2,3SS+2 days" for "2, 3SS+2d".
pub fn links_text(cell: &str) -> String {
    cell.split(", ").map(link_text).collect::<Vec<_>>().join(",")
}

fn link_text(one: &str) -> String {
    let Some(at) = one.rfind(['+', '-']) else { return one.to_owned() };
    let (who, lag) = one.split_at(at);
    let digits = lag[1..].find(|c: char| !c.is_ascii_digit() && c != '.').map_or(lag.len(), |n| n + 1);
    let (number, unit) = lag.split_at(digits);
    // An ID may have a hyphen of its own ("A-10"): only a number with a unit after it is a lag.
    if number.len() < 2 { return one.to_owned(); }
    let one_only = &number[1..] == "1";
    let word = match (unit, one_only) {
        ("d", true) => " day",
        ("d", false) => " days",
        ("h", true) => " hr",
        ("h", false) => " hrs",
        ("min", true) => " min",
        ("min", false) => " mins",
        _ => return one.to_owned(),
    };
    format!("{who}{number}{word}")
}

/// A list of resources without the spaces between: "General contractor[50%],Architect[50%]".
pub fn names_text(cell: &str) -> String {
    cell.replace(", ", ",").replace("; ", ";")
}

/// A cell of the table in Project's words; nothing for a column that reads as everywhere else.
pub fn cell_text(column: C, value: &str, span: Option<[i64; 4]>) -> Option<String> {
    Some(match column {
        _ if value.trim().is_empty() => String::new(),
        C::OriginalDurationHours | C::RemainingDurationHours | C::TotalFloatHours | C::FreeFloatHours => days_text(value, span),
        C::Start | C::Finish | C::ActualStart | C::ActualFinish | C::EarlyStart | C::EarlyFinish | C::LateStart | C::LateFinish | C::ExpectedFinish
        | C::PrimaryConstraintDate | C::SecondaryConstraintDate => weekday_date(value),
        C::Predecessors | C::Successors => links_text(value),
        C::Resources => names_text(value),
        _ => return None,
    })
}

// ---- The outline ----------------------------------------------------------------------------

/// The rows in the order of the outline, and the number of each summary. A Microsoft Project file mixes tasks and summaries under one
/// heading in any order, and its row numbers are SAM's Activity IDs; SAM's own order lists the activities of a WBS element before the
/// elements inside it. Where every ID is such a number the rows go back to the file's order and each summary gets the number before its
/// first row, as it had there. Other projects keep SAM's order, and their summaries have no number.
pub fn outline(items: Vec<Row>) -> (Vec<Row>, BTreeMap<String, String>) {
    let number = |row: &Row| row.id.parse::<u64>().ok();
    if items.iter().all(|r| r.group) || items.iter().any(|r| !r.group && number(r).is_none()) {
        return (items, BTreeMap::new());
    }
    // The lowest number at or under each row: what a summary is placed by.
    let mut first = vec![u64::MAX; items.len()];
    let mut above: Vec<usize> = Vec::new();
    for i in 0..items.len() {
        while above.last().is_some_and(|&p| items[p].depth >= items[i].depth) { above.pop(); }
        if let Some(n) = number(&items[i]).filter(|_| !items[i].group) {
            first[i] = n;
            for &p in &above { first[p] = first[p].min(n); }
        }
        if items[i].group { above.push(i); }
    }
    fn place(from: usize, to: usize, items: &[Row], first: &[u64], order: &mut Vec<usize>) {
        // The rows directly under one heading, each with everything under it.
        let mut parts: Vec<(u64, usize, usize)> = Vec::new();
        let mut at = from;
        while at < to {
            let end = (at + 1..to).find(|&k| items[k].depth <= items[at].depth).unwrap_or(to);
            parts.push((first[at], at, end));
            at = end;
        }
        parts.sort_by_key(|p| p.0);
        for (_, start, end) in parts {
            order.push(start);
            place(start + 1, end, items, first, order);
        }
    }
    let mut order = Vec::with_capacity(items.len());
    place(0, items.len(), &items, &first, &mut order);
    let mut numbers = BTreeMap::new();
    let mut next: Option<u64> = None;
    for &i in order.iter().rev() {
        let row = &items[i];
        next = if row.group { next.and_then(|n| n.checked_sub(1)) } else { number(row) };
        if let (true, Some(n)) = (row.group, next) { numbers.insert(row.id.clone(), n.to_string()); }
    }
    let mut taken: Vec<Option<Row>> = items.into_iter().map(Some).collect();
    (order.into_iter().filter_map(|i| taken[i].take()).collect(), numbers)
}

// ---- Signs ----------------------------------------------------------------------------------

/// One filled part of a sign: its corners in a square of one by one, and its colour.
pub type Part = (Vec<[f32; 2]>, [u8; 3]);

fn block(x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 3]) -> Part {
    (vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], color)
}

const BLUE: [u8; 3] = [0x2B, 0x57, 0x9A];
const TASK: [u8; 3] = [0x4A, 0x7D, 0xB8];
const GREY: [u8; 3] = [0x7F, 0x7F, 0x7F];
const TEAL: [u8; 3] = [0x2B, 0xA3, 0xAD];

/// The signs a cell of the columns Indicators and Task Mode shows, left to right, from its words. Every part is convex.
pub fn signs(column: C, cell: &str) -> Vec<Vec<Part>> {
    match column {
        C::TaskMode if cell == "Manually Scheduled" => vec![vec![
            block(0.34, 0.08, 0.76, 0.2, TEAL),
            block(0.43, 0.2, 0.67, 0.5, TEAL),
            block(0.28, 0.5, 0.82, 0.61, TEAL),
            block(0.52, 0.61, 0.58, 0.94, GREY),
        ]],
        C::TaskMode if !cell.is_empty() => vec![vec![
            block(0.02, 0.24, 0.72, 0.56, TASK),
            block(0.5, 0.68, 0.8, 0.76, GREY),
            (vec![[0.76, 0.56], [1., 0.72], [0.76, 0.88]], GREY),
        ]],
        C::Indicators => cell.split(", ").filter(|word| !word.is_empty()).map(|word| match word {
            "Finished" => vec![
                (vec![[0.06, 0.54], [0.2, 0.4], [0.46, 0.66], [0.42, 0.88]], BLUE),
                (vec![[0.42, 0.88], [0.36, 0.64], [0.82, 0.12], [0.96, 0.25]], BLUE),
            ],
            "Note" => vec![
                block(0.1, 0.1, 0.9, 0.9, [0xE3, 0xB5, 0x2C]),
                block(0.16, 0.16, 0.84, 0.84, [0xFB, 0xE3, 0x8E]),
                block(0.28, 0.34, 0.72, 0.41, GREY),
                block(0.28, 0.54, 0.6, 0.61, GREY),
            ],
            // Tied to a date.
            _ => {
                let mut parts = vec![block(0.08, 0.12, 0.92, 0.9, BLUE), block(0.14, 0.34, 0.86, 0.84, [0xFF, 0xFF, 0xFF])];
                for (x, y) in [(0.24, 0.44), (0.46, 0.44), (0.68, 0.44), (0.24, 0.64), (0.46, 0.64)] {
                    parts.push(block(x, y, x + 0.12, y + 0.1, TASK));
                }
                parts
            }
        }).collect(),
        _ => Vec::new(),
    }
}

/// Project's blue "i" over the column of the indicators: the disc's colour and the letter's two parts.
pub fn information() -> ([u8; 3], [Part; 2]) {
    ([0x3E, 0x7B, 0xC0], [block(0.44, 0.22, 0.56, 0.34, [255, 255, 255]), block(0.44, 0.42, 0.56, 0.78, [255, 255, 255])])
}

// ---- Links ----------------------------------------------------------------------------------

/// Which ends a link joins: from the finish (else the start) of the one before, to the start (else the finish) of the one after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ends {
    pub from_finish: bool,
    pub to_start: bool,
}

impl Default for Ends {
    fn default() -> Self { Self { from_finish: true, to_start: true } }
}

impl Ends {
    pub fn of(kind: &str) -> Self {
        Self { from_finish: kind.starts_with('F'), to_start: kind.ends_with('S') }
    }
}

/// A link as a line and an arrowhead (three corners). `from` and `to` are the two ends at their bars' middles; `half` is half the height
/// of a bar, `arrow` the arrowhead's length.
pub struct Drawn {
    pub line: Vec<[f32; 2]>,
    pub head: [[f32; 2]; 3],
}

/// Project's way: out of the one bar at its middle, down (or up) onto the edge of the other, never into its side unless the link ends at
/// a finish.
pub fn drop_link(from: [f32; 2], to: [f32; 2], ends: Ends, row: f32, half: f32, arrow: f32) -> Drawn {
    let out = if ends.from_finish { 1. } else { -1. };
    let down = if to[1] >= from[1] { 1. } else { -1. };
    if !ends.to_start {
        // Into the finish from the right.
        let side = if ends.from_finish { from[0].max(to[0]) + 8. } else { to[0] + 8. };
        let mut line = vec![from];
        if ends.from_finish {
            line.extend([[side, from[1]], [side, to[1]]]);
        } else {
            let (back, between) = (from[0] - 6., from[1] + down * row / 2.);
            line.extend([[back, from[1]], [back, between], [side, between], [side, to[1]]]);
        }
        line.push([to[0] + arrow, to[1]]);
        return Drawn { line, head: [[to[0], to[1]], [to[0] + arrow, to[1] - arrow * 0.75], [to[0] + arrow, to[1] + arrow * 0.75]] };
    }
    if !ends.from_finish {
        // From start to start: round the left of both.
        let side = from[0].min(to[0]) - 8.;
        let line = vec![from, [side, from[1]], [side, to[1]], [to[0] - arrow, to[1]]];
        return Drawn { line, head: [[to[0], to[1]], [to[0] - arrow, to[1] - arrow * 0.75], [to[0] - arrow, to[1] + arrow * 0.75]] };
    }
    let x = to[0] + 3.;
    let edge = to[1] - down * half;
    let end = [x, edge - down * arrow];
    let line = if x >= from[0] + 1. {
        vec![from, [x, from[1]], end]
    } else {
        // The next one starts before this one ends: out, half a row on, back, and down onto it.
        let (side, between) = (from[0] + out * 6., from[1] + down * row / 2.);
        vec![from, [side, from[1]], [side, between], [x, between], end]
    };
    Drawn { line, head: [[x, edge], [x - arrow * 0.75, edge - down * arrow], [x + arrow * 0.75, edge - down * arrow]] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gantt::FloatValue;

    fn row(id: &str, group: bool, depth: usize) -> Row {
        Row {
            estimates: Default::default(), id: id.into(), name: id.into(), duration: String::new(), start: String::new(), finish: String::new(), group, depth,
            critical: false, milestone: false, actual_start: false, actual_finish: false, remaining_start: String::new(), total_float: FloatValue::NotCalculated,
        }
    }

    #[test]
    fn dates_read_as_the_region_writes_them() {
        set_region("en-CA");
        assert_eq!((weekday_date("2013-08-28 08:00").as_str(), month_day("2013-09-25 17:00").as_str()), ("Wed 13-08-28", "09-25"));
        set_region("en_US");
        assert_eq!((weekday_date("2013-08-28 08:00").as_str(), month_day("2013-09-05 17:00").as_str()), ("Wed 8/28/13", "9/5"));
        set_region("de-AT");
        assert_eq!(weekday_date("2013-09-05 08:00"), "Thu 05.09.13");
        set_region("en-GB");
        assert_eq!(weekday_date("2013-09-05 08:00"), "Thu 05/09/13");
        assert_eq!((weekday_date(""), month_day("soon")), (String::new(), String::new()));
    }

    #[test]
    fn durations_links_and_names_read_as_project_writes_them() {
        for (hours, text) in [("160", "20 days"), ("8", "1 day"), ("0", "0 days"), ("20", "2.5 days"), ("6", "0.75 days"), ("1216", "152 days"), ("-4", "-0.5 days")] {
            assert_eq!(days_text(hours, None), text, "{hours}");
        }
        assert_eq!(days_text("20", Some([600, 3000, 0, 0])), "2 days", "days of ten hours");
        assert_eq!(links_text("2, 3SS+2d, 14FF-1d, 7FS+4h"), "2,3SS+2 days,14FF-1 day,7FS+4 hrs");
        assert_eq!(links_text("A-10, B-2SS"), "A-10,B-2SS", "a hyphen of the ID's own");
        assert_eq!(names_text("General contractor[50%], Architect[50%]"), "General contractor[50%],Architect[50%]");
    }

    #[test]
    fn a_file_with_tasks_and_summaries_mixed_comes_back_in_its_own_order() {
        // 0 project / 1 Permits (2, 3) / 4 a task / 5 Building / 6 Walls (7) / 8: SAM lists 4 first, then 1, then 8 before 6.
        let rows = vec![row("P", true, 0), row("4", false, 1), row("W1", true, 1), row("2", false, 2), row("3", false, 2), row("W5", true, 1), row("8", false, 2), row("W6", true, 2), row("7", false, 3)];
        let (rows, numbers) = outline(rows);
        assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["P", "W1", "2", "3", "4", "W5", "W6", "7", "8"]);
        assert_eq!(["P", "W1", "W5", "W6"].map(|w| numbers[w].as_str()), ["0", "1", "5", "6"]);
    }

    #[test]
    fn a_project_with_other_ids_keeps_its_order_and_gives_no_numbers() {
        let rows = vec![row("P", true, 0), row("A20", false, 1), row("W1", true, 1), row("A10", false, 2)];
        let (rows, numbers) = outline(rows);
        assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["P", "A20", "W1", "A10"]);
        assert!(numbers.is_empty());
        assert!(outline(vec![row("P", true, 0)]).1.is_empty(), "no activity yet");
    }

    #[test]
    fn a_link_falls_onto_the_next_bar_and_goes_round_where_that_one_starts_earlier() {
        let on = drop_link([100., 11.], [100., 33.], Ends::default(), 22., 5., 5.);
        assert_eq!(on.line, [[100., 11.], [103., 11.], [103., 23.]]);
        assert_eq!(on.head[0], [103., 28.], "the arrow stands on the bar's upper edge");
        let round = drop_link([100., 11.], [60., 33.], Ends::default(), 22., 5., 5.);
        assert_eq!(round.line, [[100., 11.], [106., 11.], [106., 22.], [63., 22.], [63., 23.]]);
        let up = drop_link([100., 33.], [120., 11.], Ends::default(), 22., 5., 5.);
        assert_eq!(up.head[0], [123., 16.], "from below, onto its lower edge");
        assert_eq!(Ends::of("SS"), Ends { from_finish: false, to_start: true });
        let both_starts = drop_link([100., 11.], [80., 33.], Ends::of("SS"), 22., 5., 5.);
        assert_eq!((both_starts.line[1][0], both_starts.head[0]), (72., [80., 33.]));
        assert_eq!(drop_link([100., 11.], [80., 33.], Ends::of("FF"), 22., 5., 5.).head[0], [80., 33.]);
    }

    #[test]
    fn every_sign_is_drawn_from_its_words() {
        assert_eq!(signs(C::Indicators, "Finished, Finish On or Before, Note").len(), 3);
        assert!(signs(C::Indicators, "").is_empty() && signs(C::TaskMode, "").is_empty());
        assert_ne!(signs(C::TaskMode, "Auto Scheduled"), signs(C::TaskMode, "Manually Scheduled"));
        for sign in signs(C::Indicators, "Finished, Start On, Note").into_iter().chain(signs(C::TaskMode, "Auto Scheduled")) {
            assert!(sign.iter().flat_map(|(points, _)| points).all(|p| p.iter().all(|v| (0. ..=1.).contains(v))));
        }
    }
}
