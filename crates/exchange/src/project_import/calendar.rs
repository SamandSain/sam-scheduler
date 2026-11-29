//! CalendarData: the week (days 1=Sunday..7=Saturday), its shifts and
//! dated exceptions. Empty CalendarData is the standard default week, Monday to Friday
//! 08:00-16:00 (the 22.12 release scheduled P03-P06 and P08 that way).
use chrono::{Datelike, NaiveDate, NaiveTime, TimeDelta};
use sam_domain::schedule::DatedCalendarOverride;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
struct Node<'a> {
    name: &'a str,
    props: &'a str,
    children: Vec<Node<'a>>,
}
struct Parser<'a> {
    rest: &'a str,
    count: usize,
    del_separators: usize,
}
fn is_separator(c: char) -> bool {
    c.is_whitespace() || c == '\u{7f}'
}

impl<'a> Parser<'a> {
    fn skip_separators(&mut self) {
        let trimmed = self.rest.trim_start_matches(is_separator);
        self.del_separators += self.rest[..self.rest.len() - trimmed.len()].bytes().filter(|b| *b == 0x7f).count();
        self.rest = trimmed;
    }

    fn take(&mut self, prefix: &str) -> Result<(), String> {
        self.rest = self
.rest
.strip_prefix(prefix)
.ok_or("Unsupported CalendarData syntax")?;
        Ok(())
    }
    fn until(&mut self, delimiter: char) -> Result<&'a str, String> {
        let (value, rest) = self
.rest
.split_once(delimiter)
.ok_or("Truncated CalendarData")?;
        self.rest = rest;
        Ok(value)
    }
    fn node(&mut self, depth: usize) -> Result<Node<'a>, String> {
        self.count += 1;
        if depth > 8 || self.count > 100_000 {
            return Err("CalendarData exceeds the bounded weekly profile".into());
        }
        self.skip_separators();
        self.take("(0||")?;
        let name = self.until('(')?;
        let props = self.until(')')?;
        self.take("(")?;
        let mut children = vec![];
        self.skip_separators();
        while self.rest.starts_with('(') {
            children.push(self.node(depth + 1)?);
            self.skip_separators();
        }
        self.take("))")?;
        Ok(Node {
            name,
            props,
            children,
        })
    }
}
pub struct ParsedCalendar {
    pub weekdays: Vec<u32>,
    pub intervals: Vec<[String; 2]>,
    /// ISO weekdays whose shifts differ from `intervals`.
    pub weekday_intervals: BTreeMap<u32, Vec<[String; 2]>>,
    pub exceptions: Vec<Value>,
    pub notes: Vec<String>,
}
pub fn weekly(text: &str) -> Result<ParsedCalendar, String> {
    if text.trim().is_empty() {
        let day = vec![["08:00".to_owned(), "16:00".to_owned()]];
        return Ok(ParsedCalendar {
            weekdays: vec![1, 2, 3, 4, 5],
            intervals: day,
            weekday_intervals: BTreeMap::new(),
            exceptions: vec![],
            notes: vec!["blank CalendarData read as a Monday to Friday 08:00–16:00 workweek".into()],
        });
    }
    let mut parser = Parser {
        rest: text,
        count: 0,
        del_separators: 0,
    };
    let root = parser.node(0)?;
    parser.skip_separators();
    // The 25.12 release reads a calendar whose text ends with one closing parenthesis too many (rdrule RT-01: all twelve calendars
    // of the probe end `Exceptions)))))`, scheduled its 00:00-00:00 days as 24 hours and wrote the text back as it
    // was); it ignores what follows the root's close, so closing parentheses after the root are dropped, anything else
    // is still refused.
    let trailing_parens = parser.rest.chars().filter(|c| *c == ')').count();
    if parser.rest.chars().all(|c| c == ')' || is_separator(c)) {
        parser.rest = "";
    }
    if !parser.rest.is_empty()
        || !matches!(root.name, "CalendarData" | "")
        || !root.props.is_empty()
        || root.children.iter().any(|c| !["DaysOfWeek", "Exceptions", "VIEW"].contains(&c.name))
        || root.children.iter().filter(|c| c.name == "DaysOfWeek").count() != 1
        || root.children.iter().filter(|c| c.name == "Exceptions").count() > 1
        || root.children.iter().any(|c| c.name == "VIEW" && (!["ShowTotal|N", "ShowTotal|Y"].contains(&c.props) || !c.children.is_empty()))
    {
        return Err("Unsupported CalendarData root".into());
    }
    let week = root
.children
.iter()
.find(|c| c.name == "DaysOfWeek")
.ok_or("Missing DaysOfWeek")?;
    let none = Node { name: "Exceptions", props: "", children: vec![] };
    let exceptions = root.children.iter().find(|c| c.name == "Exceptions").unwrap_or(&none);
    if !week.props.is_empty() || week.children.len() != 7 || !exceptions.props.is_empty() {
        return Err("CalendarData requires all seven days of the week".into());
    }
    let mut dated = Vec::new();
    let mut dates = BTreeMap::new();
    let mut repeated = 0;
    let mut reversed = 0;
    let mut midnight = 0;
    let mut short_hours = 0;
    for child in exceptions.children.iter() {
        // The 25.12 release itself writes every exception numbered 0, so the number is only checked to be a
        // plain nonnegative integer, not to run in order.
        if child.name.is_empty() || !child.name.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Calendar exceptions must be numbered".into());
        }
        let serial = child.props.strip_prefix("d|").ok_or("Invalid exception property")?;
        if serial.is_empty() || !serial.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Exception day must be a canonical nonnegative integer".into());
        }
        let number: i64 = serial.parse().map_err(|_| "Exception day overflow")?;
        if number.to_string() != serial {
            return Err("Exception day must be canonical".into());
        }
        let delta = TimeDelta::try_days(number).ok_or("Exception day overflow")?;
        let day = NaiveDate::from_ymd_opt(1899, 12, 30).unwrap()
.checked_add_signed(delta).ok_or("Exception date overflow")?;
        if !(1900..=2200).contains(&day.year()) {
            return Err("Exception date must be in years 1900..2200".into());
        }
        let entry = serde_json::to_value(DatedCalendarOverride::new(
            day.format("%Y-%m-%d").to_string(), shifts(&child.children, &mut reversed, &mut midnight, &mut short_hours)?))
.map_err(|e| e.to_string())?;
        // Use the last serialized occurrence. precedence for conflicting entries is unverified.
        if let Some(position) = dates.get(&day).copied() {
            repeated += 1;
            dated[position] = entry;
        } else {
            dates.insert(day, dated.len());
            dated.push(entry);
        }
    }
    let mut days = BTreeSet::new();
    let mut by_day = BTreeMap::new();
    for day in &week.children {
        let d: u32 = day.name.parse().map_err(|_| "Invalid calendar weekday")?;
        if !(1..=7).contains(&d) || !days.insert(d) || !day.props.is_empty() {
            return Err("Duplicate or invalid calendar weekday".into());
        }
        let intervals = shifts(&day.children, &mut reversed, &mut midnight, &mut short_hours)?;
        if !intervals.is_empty() {
            by_day.insert(if d == 1 { 7 } else { d - 1 }, intervals);
        }
    }
    // The most common day's shifts are the calendar's; other days list their own.
    let mut counts: BTreeMap<&Vec<[String; 2]>, usize> = BTreeMap::new();
    for intervals in by_day.values() {
        *counts.entry(intervals).or_default() += 1;
    }
    let common = by_day
.values()
.max_by_key(|v| counts[v])
.cloned()
.ok_or("Calendar has no working intervals")?;
    let weekday_intervals = by_day
.iter()
.filter(|(_, v)| **v != common)
.map(|(d, v)| (*d, v.clone()))
.collect();
    let mut notes = Vec::new();
    if parser.del_separators > 0 {
        notes.push(format!("read {} DEL (0x7F) byte(s) as CalendarData separators", parser.del_separators));
    }
    if root.name.is_empty() {
        notes.push("read an unnamed root as CalendarData (source handling unverified)".into());
    }
    if trailing_parens > 0 {
        notes.push(format!("ignored {trailing_parens} closing parenthesis(es) after the CalendarData root"));
    }
    if reversed > 0 {
        notes.push(format!("read finish-before-start properties by name in {reversed} shift(s)"));
    }
    if midnight > 0 {
        notes.push(format!("read midnight finish as 24:00 in {midnight} shift(s)"));
    }
    if short_hours > 0 {
        notes.push(format!("read {short_hours} time(s) written with a one-digit hour (7:00) as HH:MM"));
    }
    if repeated > 0 {
        notes.push(format!("used the last serialized entry for {repeated} repeated exception occurrence(s) (the original precedence unverified)"));
    }
    Ok(ParsedCalendar {
        weekdays: by_day.keys().copied().collect(),
        intervals: common,
        weekday_intervals,
        exceptions: dated,
        notes,
    })
}
/// The refusal of a shift written to 24:00; the importer takes the standard default calendar in its place (`project_import`).
pub(crate) const LITERAL_24: &str = "a shift ends at 24:00, which is not read (midnight is written as 00:00)";
fn shifts(children: &[Node<'_>], reversed: &mut usize, midnight: &mut usize, short_hours: &mut usize) -> Result<Vec<[String; 2]>, String> {
    let mut intervals = vec![];
    // A time with a one-digit hour (7:00) is the standard text in older calendars: a real the 19.12 release file holds
    // `s|7:00` in a Global calendar's exception, beside 07:00 everywhere else. Read as 07:00.
    let mut padded = |clock: &str| -> String {
        let bytes = clock.as_bytes();
        if bytes.len() == 4 && bytes[0].is_ascii_digit() && bytes[1] == b':' && bytes[2..].iter().all(u8::is_ascii_digit) {
            *short_hours += 1;
            format!("0{clock}")
        } else {
            clock.to_owned()
        }
    };
    for (i, shift) in children.iter().enumerate() {
        if shift.name != i.to_string() || !shift.children.is_empty() {
            return Err("Unsupported calendar shift structure".into());
        }
        let values: Vec<_> = shift.props.split('|').collect();
        let (start, finish) = match values.as_slice() {
            ["s", start, "f", finish] => (*start, *finish),
            ["f", finish, "s", start] => {
                *reversed += 1;
                (*start, *finish)
            }
            _ => return Err("Unsupported calendar shift properties".into()),
        };
        let (start, finish) = (padded(start), padded(finish));
        // The 25.12 release does not read a shift that ends at 24:00 (rdrule RT-01: a calendar of 00:00 to 24:00 days scheduled as the
        // default 8-hour day from 08:00; the same calendar written 00:00 to 00:00 worked 24 hours).
        if finish == "24:00" {
            return Err(LITERAL_24.into());
        }
        // The standard behaviour writes a shift ending at midnight as 00:00 (00:00-00:00 is a full day).
        let finish = if finish == "00:00" {
            *midnight += 1;
            "24:00".to_owned()
        } else {
            finish
        };
        intervals.push([start, finish]);
    }
    intervals.sort();
    // Validate even entries later superseded by a repeated date.
    let valid_clock = |clock: &str| {
        NaiveTime::parse_from_str(clock, "%H:%M").is_ok_and(|t| t.format("%H:%M").to_string() == clock)
    };
    let mut prior_finish = "";
    for [start, finish] in &intervals {
        if !valid_clock(start) || !(finish == "24:00" || valid_clock(finish))
            || start >= finish || start.as_str() < prior_finish
        {
            return Err("Calendar shifts must use HH:MM and be nonoverlapping within one day".into());
        }
        prior_finish = finish;
    }
    Ok(intervals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn del_unnamed_root_and_duplicate_dates_follow_the_reported_rules() {
        let week = "(0||DaysOfWeek()((0||1()())(0||2()((0||0(f|16:00|s|08:00)())))(0||3()())(0||4()())(0||5()())(0||6()())(0||7()())))";
        let open = "(0||0(f|12:00|s|08:00)())";
        for (first, last) in [("", open), (open, "")] {
            let calendar = weekly(&format!("(0||()(\x7f{week}(0||Exceptions()((0||0(d|39083)({first}))(0||1(d|39083)({last}))))))")).unwrap();
            assert_eq!(calendar.intervals, [["08:00", "16:00"]]);
            assert_eq!(calendar.exceptions.len(), 1);
            let override_ = DatedCalendarOverride::read(&calendar.exceptions[0]).unwrap();
            assert_eq!(override_.date, "2007-01-01");
            assert_eq!(override_.work_intervals.is_empty(), last.is_empty());
            for rule in ["DEL", "unnamed root", "finish-before-start", "last serialized entry"] {
                assert!(calendar.notes.iter().any(|note| note.contains(rule)), "{rule}");
            }
        }
        assert!(weekly(&format!("(0||()(\x7f{week}(0||Exceptions()((0||0(d|39083)((0||0(s|08:99|f|12:00)())))(0||1(d|39083)())))))")).is_err());
    }
    #[test]
    fn compat_whitespace_view_and_multiple_dated_shifts() {
        let data = "(0||CalendarData()( (0||DaysOfWeek()( (0||1()()) (0||2()((0||0(s|08:00|f|16:00)()))) (0||3()((0||0(s|08:00|f|16:00)()))) (0||4()((0||0(s|08:00|f|16:00)()))) (0||5()((0||0(s|08:00|f|16:00)()))) (0||6()((0||0(s|08:00|f|16:00)()))) (0||7()()) )) (0||VIEW(ShowTotal|N)()) (0||Exceptions()((0||0(d|45803)())(0||1(d|45804)((0||0(s|08:00|f|12:00)()))))) ))";
        let calendar = weekly(data).unwrap();
        assert_eq!(calendar.weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(calendar.exceptions.len(), 2);
        let working = DatedCalendarOverride::read(&calendar.exceptions[1]).unwrap();
        assert_eq!(working.work_intervals, vec![["08:00", "12:00"]]);
    }
    #[test]
    fn a_one_digit_hour_reads_as_hh_mm() {
        let shift = |start: &str| format!("(0||0(f|17:00|s|{start})())");
        let workday = |d: u32| format!("(0||{d}()({}))", shift("07:00"));
        let week: String = (1..=7).map(|d| if (2..=6).contains(&d) { workday(d) } else { format!("(0||{d}()())") }).collect();
        let data = format!("(0||CalendarData()((0||DaysOfWeek()({week}))(0||Exceptions()((0||0(d|43574)({}))))))", shift("7:00"));
        let calendar = weekly(&data).unwrap();
        let day = DatedCalendarOverride::read(&calendar.exceptions[0]).unwrap();
        assert_eq!(day.work_intervals, vec![["07:00", "17:00"]]);
        assert!(calendar.notes.iter().any(|note| note.contains("one-digit hour")), "{:?}", calendar.notes);
        // Anything else that is not HH:MM is still refused.
        assert!(weekly(&data.replace("s|7:00", "s|7:0")).is_err());
    }
    #[test]
    fn compat_weekday_shifts_full_days_and_empty_default() {
        let data = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|07:00|f|12:00)())(0||1(s|13:00|f|17:30)())))(0||3()((0||0(s|07:00|f|12:00)())(0||1(s|13:00|f|17:30)())))(0||4()((0||0(s|07:00|f|12:00)())(0||1(s|13:00|f|17:30)())))(0||5()((0||0(s|07:00|f|12:00)())(0||1(s|13:00|f|17:30)())))(0||6()((0||0(s|07:00|f|11:00)())))(0||7()((0||0(s|00:00|f|00:00)())))))(0||Exceptions()())))";
        let calendar = weekly(data).unwrap();
        assert_eq!(calendar.weekdays, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(calendar.intervals, vec![["07:00", "12:00"], ["13:00", "17:30"]]);
        assert_eq!(calendar.weekday_intervals[&5], vec![["07:00", "11:00"]]);
        assert_eq!(calendar.weekday_intervals[&6], vec![["00:00", "24:00"]]);
        let default = weekly("").unwrap();
        assert_eq!(default.weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(default.intervals, vec![["08:00", "16:00"]]);
    }
    /// The 25.12 release probe RT-01 (rdrule): the calendar text of every probe calendar ends with a closing parenthesis too many
    /// and the standard behaviour still scheduled its 00:00-00:00 days as 24 hours.
    fn every_day(finish: &str) -> String {
        let day = |d: u32| format!("(0||{d}()((0||0(s|00:00|f|{finish})())))");
        let week: String = (1..=7).map(day).collect();
        format!("(0||CalendarData()((0||DaysOfWeek()({week}))(0||Exceptions()())))")
    }
    #[test]
    fn a_closing_parenthesis_after_the_root_is_ignored_and_midnight_is_a_full_day() {
        let calendar = weekly(&format!("{})", every_day("00:00"))).unwrap();
        assert_eq!(calendar.weekdays, vec![1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(calendar.intervals, vec![["00:00", "24:00"]]);
        assert!(calendar.notes.iter().any(|note| note.contains("closing parenthesis")), "{:?}", calendar.notes);
        // Anything else after the root is still refused.
        assert!(weekly(&format!("{})x", every_day("00:00"))).is_err());
        assert!(weekly(&format!("{}(", every_day("00:00"))).is_err());
    }
    #[test]
    fn a_shift_written_to_24_00_is_unreadable_to_compat_and_refused_for_the_importer_stand_in() {
        // RT-01 (the 25.12 release): "00:00 to 24:00" days scheduled as the default Monday to Friday 08:00 to 16:00 week.
        assert_eq!(weekly(&every_day("24:00")).err().as_deref(), Some(LITERAL_24));
        assert!(weekly(&every_day("00:00")).is_ok());
    }
}
