//! r11 dbcal: the calendars, user-defined fields (UDFTYPE / UDFVALUE) and the project, resource and role code
//! dictionaries (PCATTYPE / PCATVAL / PROJPCAT, RCATTYPE / RCATVAL / RSRCRCAT, ROLECATTYPE / ROLECATVAL / ROLERCAT) that
//! an user creates, changes and deletes. They are core tables (`CORE_TABLES`), so they go through the gated
//! writer only: keys from NEXTKEY or the composite key, parents checked, defaults for a new row, delete dependents
//! refused unless the plan deletes them too, and a NOT NULL column with no value refused by name.
//!
//! Sources: The 22.12 release and 25.12 standalone SQLite databases (evidence h2-dynver-db-20261122\orig: columns, NEXTKEY names
//! `calendar_clndr_id`, `udftype_udf_type_id`, `pcattype_proj_catg_type_id`,..., the 39 calendars and 93 field types and
//! the values a new row takes (PROOF-STEPS in evidence run11-dbmatrix, section run 11 dbcal).

use super::{Change, Operation, Plan, Row, RowPlan, Schema, key, live};

/// The standard CalendarData text: the week (day 1 is Sunday), its shifts and the dated exceptions. `week[0]` is Sunday.
/// A shift is `[start, finish]` as the standard behaviour writes it (`HH:MM`, midnight as `00:00`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarData {
    pub week: [Vec<[String; 2]>; 7],
    /// `(day serial from 1899-12-30, shifts)`; no shifts is a nonworking day.
    pub exceptions: Vec<(i64, Vec<[String; 2]>)>,
    /// The standard `VIEW(ShowTotal|Y/N)` node.
    pub show_total: Option<bool>,
    /// The 25.12 release and the 2009 calendars write VIEW before Exceptions; the 22.12 sample's older ones write it after.
    pub view_first: bool,
}

impl CalendarData {
    /// The standard default week: Monday to Friday 08:00-16:00 (what the standard behaviour gives a new calendar).
    pub fn standard() -> Self {
        let day = || vec![["08:00".to_owned(), "16:00".to_owned()]];
        CalendarData {
            week: [vec![], day(), day(), day(), day(), day(), vec![]],
            exceptions: Vec::new(),
            show_total: Some(true),
            view_first: true,
        }
    }

    /// The text the standard behaviour stores: the exact inverse of `parse`.
    pub fn encode(&self) -> String {
        fn shifts(list: &[[String; 2]]) -> String {
            list.iter().enumerate().map(|(i, [start, finish])| format!("(0||{i}(s|{start}|f|{finish})())")).collect()
        }
        let days: String = self.week.iter().enumerate().map(|(i, list)| format!("(0||{}()({}))", i + 1, shifts(list))).collect();
        let exceptions: String =
            self.exceptions.iter().enumerate().map(|(i, (day, list))| format!("(0||{i}(d|{day})({}))", shifts(list))).collect();
        let view = self.show_total.map(|on| format!("(0||VIEW(ShowTotal|{})())", if on { "Y" } else { "N" })).unwrap_or_default();
        let exceptions = format!("(0||Exceptions()({exceptions}))");
        let tail = if self.view_first { format!("{view}{exceptions}") } else { format!("{exceptions}{view}") };
        format!("(0||CalendarData()((0||DaysOfWeek()({days})){tail}))")
    }

    /// Reads the standard text. Both shift property orders, a one-digit hour, whitespace between nodes and the closing parenthesis
    /// The 25.12 release itself leaves after the root are accepted (as the importer does); nothing else is.
    pub fn parse(text: &str) -> Result<Self, String> {
        struct Node<'a> {
            name: &'a str,
            props: &'a str,
            children: Vec<Node<'a>>,
        }
        fn skip(rest: &mut &str) {
            *rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{7f}');
        }
        fn take<'a>(rest: &mut &'a str, text: &str) -> Result<(), String> {
            *rest = rest.strip_prefix(text).ok_or("CalendarData: unsupported syntax")?;
            Ok(())
        }
        fn until<'a>(rest: &mut &'a str, stop: char) -> Result<&'a str, String> {
            let (head, tail) = rest.split_once(stop).ok_or("CalendarData: truncated")?;
            *rest = tail;
            Ok(head)
        }
        fn node<'a>(rest: &mut &'a str, depth: usize, count: &mut usize) -> Result<Node<'a>, String> {
            *count += 1;
            if depth > 8 || *count > 100_000 {
                return Err("CalendarData exceeds the bounded weekly profile".into());
            }
            skip(rest);
            take(rest, "(0||")?;
            let name = until(rest, '(')?;
            let props = until(rest, ')')?;
            take(rest, "(")?;
            let mut children = Vec::new();
            skip(rest);
            while rest.starts_with('(') {
                children.push(node(rest, depth + 1, count)?);
                skip(rest);
            }
            take(rest, "))")?;
            Ok(Node { name, props, children })
        }
        fn clock(text: &str) -> Result<String, String> {
            let padded = if text.len() == 4 && text.as_bytes()[1] == b':' { format!("0{text}") } else { text.to_owned() };
            let b = padded.as_bytes();
            let valid = b.len() == 5
                && b[2] == b':'
                && b[..2].iter().chain(&b[3..]).all(u8::is_ascii_digit)
                && padded[..2].parse::<u32>().is_ok_and(|h| h < 24)
                && padded[3..].parse::<u32>().is_ok_and(|m| m < 60);
            if valid { Ok(padded) } else { Err(format!("CalendarData: {text:?} is not a time HH:MM")) }
        }
        fn shifts(nodes: &[Node<'_>]) -> Result<Vec<[String; 2]>, String> {
            let mut list = Vec::new();
            for (i, shift) in nodes.iter().enumerate() {
                if shift.name != i.to_string() || !shift.children.is_empty() {
                    return Err("CalendarData: unsupported shift structure".into());
                }
                let parts: Vec<&str> = shift.props.split('|').collect();
                let (start, finish) = match parts.as_slice() {
                    ["s", start, "f", finish] | ["f", finish, "s", start] => (clock(start)?, clock(finish)?),
                    _ => return Err("CalendarData: unsupported shift properties".into()),
                };
                list.push([start, finish]);
            }
            Ok(list)
        }
        let mut rest = text;
        let mut count = 0;
        let root = node(&mut rest, 0, &mut count)?;
        skip(&mut rest);
        if !rest.chars().all(|c| c == ')' || c.is_whitespace()) {
            return Err("CalendarData: text after the root".into());
        }
        if root.name != "CalendarData" || !root.props.is_empty() {
            return Err("CalendarData: the root must be CalendarData".into());
        }
        let mut week: [Vec<[String; 2]>; 7] = Default::default();
        let mut exceptions = Vec::new();
        let mut show_total = None;
        let (mut weeks, mut views, mut lists, mut order) = (0, 0, 0, Vec::new());
        for child in &root.children {
            match child.name {
                "DaysOfWeek" if child.props.is_empty() => {
                    weeks += 1;
                    if child.children.len() != 7 {
                        return Err("CalendarData: all seven days of the week are required".into());
                    }
                    let mut seen = [false; 7];
                    for day in &child.children {
                        let number: usize = day.name.parse().map_err(|_| "CalendarData: invalid weekday")?;
                        if !(1..=7).contains(&number) || seen[number - 1] || !day.props.is_empty() {
                            return Err("CalendarData: duplicate or invalid weekday".into());
                        }
                        seen[number - 1] = true;
                        week[number - 1] = shifts(&day.children)?;
                    }
                }
                "Exceptions" if child.props.is_empty() => {
                    lists += 1;
                    order.push('e');
                    for item in &child.children {
                        if item.name.is_empty() || !item.name.bytes().all(|b| b.is_ascii_digit()) {
                            return Err("CalendarData: exceptions must be numbered".into());
                        }
                        let serial = item.props.strip_prefix("d|").ok_or("CalendarData: an exception names its day")?;
                        let day: i64 = serial.parse().map_err(|_| "CalendarData: invalid exception day")?;
                        if day.to_string() != serial {
                            return Err("CalendarData: the exception day must be a plain whole number".into());
                        }
                        exceptions.push((day, shifts(&item.children)?));
                    }
                }
                "VIEW" if child.children.is_empty() => {
                    views += 1;
                    order.push('v');
                    show_total = Some(match child.props {
                        "ShowTotal|Y" => true,
                        "ShowTotal|N" => false,
                        _ => return Err("CalendarData: unsupported VIEW".into()),
                    });
                }
                _ => return Err(format!("CalendarData: unsupported node {:?}", child.name)),
            }
        }
        if weeks != 1 || views > 1 || lists != 1 {
            return Err("CalendarData needs one DaysOfWeek, one Exceptions and at most one VIEW".into());
        }
        // The VIEW node lists before Exceptions in the 25.12 release; a calendar without a VIEW node keeps that form.
        let view_first = order.first() != Some(&'e');
        Ok(CalendarData { week, exceptions, show_total, view_first })
    }

    /// What SAM refuses to write although the standard text can say it: shifts that overlap or run backwards, a shift ending at
    /// 24:00 (the 25.12 release does not read it; it writes midnight as 00:00), a repeated exception day, a day outside 1900-2200.
    pub fn check(&self) -> Result<(), String> {
        fn ordered(list: &[[String; 2]]) -> Result<(), String> {
            let mut previous = "";
            for [start, finish] in list {
                if finish == "24:00" {
                    return Err("a shift ends at 24:00, which is not read (midnight is written as 00:00)".into());
                }
                let end = if finish == "00:00" { "24:00" } else { finish.as_str() };
                if start.as_str() >= end || start.as_str() < previous {
                    return Err("calendar shifts must be in order, not overlap and each start before it ends".into());
                }
                previous = end;
            }
            Ok(())
        }
        for list in &self.week {
            ordered(list)?;
        }
        let mut days = std::collections::BTreeSet::new();
        for (day, list) in &self.exceptions {
            // 1900-01-01 is serial 2 and 2200-12-31 is 109 574 (counts days from 1899-12-30).
            if !(2..=109_574).contains(day) {
                return Err(format!("calendar exception day {day} is outside the years 1900 to 2200"));
            }
            if !days.insert(*day) {
                return Err(format!("calendar exception day {day} repeats"));
            }
            ordered(list)?;
        }
        Ok(())
    }
}

/// A calendar's default time-period hours (Calendar > Time periods of a new calendar: 8, 40, 172 and 2000).
pub const DEFAULT_HOURS: [(&str, &str); 4] =
    [("day_hr_cnt", "8"), ("week_hr_cnt", "40"), ("month_hr_cnt", "172"), ("year_hr_cnt", "2000")];

/// The UDF subject areas of the standard behaviour (UDFTYPE.table_name) with the table and key column of their subject rows.
const SUBJECTS: &[(&str, &str)] = &[
    ("PROJECT", "proj_id"),
    ("PROJWBS", "wbs_id"),
    ("TASK", "task_id"),
    ("TASKRSRC", "taskrsrc_id"),
    ("RSRC", "rsrc_id"),
    ("PROJISSU", "issue_id"),
    ("PROJRISK", "risk_id"),
    ("TASKPROC", "proc_id"),
    ("PROJCOST", "cost_item_id"),
    ("DOCUMENT", "doc_id"),
];

/// The standard field data types (UDFTYPE.logical_data_type) with the UDFVALUE column each one stores in.
const FIELD_TYPES: &[(&str, &str)] = &[
    ("FT_TEXT", "udf_text"),
    ("FT_START_DATE", "udf_date"),
    ("FT_END_DATE", "udf_date"),
    ("FT_MONEY", "udf_number"),
    ("FT_FLOAT_2_DECIMALS", "udf_number"),
    ("FT_INT", "udf_number"),
    ("FT_STATICTYPE", "udf_text"),
    ("FT_CODE", "udf_code_id"),
];

/// One project, resource or role code family: type, value and assignment tables.
struct Family {
    ty: &'static str,
    ty_id: &'static str,
    ty_name: &'static str,
    ty_len: &'static str,
    ty_name_max: usize,
    val: &'static str,
    val_id: &'static str,
    val_short: &'static str,
    val_name: &'static str,
    val_parent: &'static str,
    short_max: usize,
    asg: &'static str,
    subject: &'static str,
    subject_id: &'static str,
}

const FAMILIES: &[Family] = &[
    Family {
        ty: "PCATTYPE", ty_id: "proj_catg_type_id", ty_name: "proj_catg_type", ty_len: "proj_catg_short_len", ty_name_max: 60,
        val: "PCATVAL", val_id: "proj_catg_id", val_short: "proj_catg_short_name", val_name: "proj_catg_name", val_parent: "parent_proj_catg_id",
        short_max: 60, asg: "PROJPCAT", subject: "PROJECT", subject_id: "proj_id",
    },
    Family {
        ty: "RCATTYPE", ty_id: "rsrc_catg_type_id", ty_name: "rsrc_catg_type", ty_len: "rsrc_catg_short_len", ty_name_max: 40,
        val: "RCATVAL", val_id: "rsrc_catg_id", val_short: "rsrc_catg_short_name", val_name: "rsrc_catg_name", val_parent: "parent_rsrc_catg_id",
        short_max: 32, asg: "RSRCRCAT", subject: "RSRC", subject_id: "rsrc_id",
    },
    Family {
        ty: "ROLECATTYPE", ty_id: "role_catg_type_id", ty_name: "role_catg_type", ty_len: "role_catg_short_len", ty_name_max: 40,
        val: "ROLECATVAL", val_id: "role_catg_id", val_short: "role_catg_short_name", val_name: "role_catg_name", val_parent: "parent_role_catg_id",
        short_max: 32, asg: "ROLERCAT", subject: "ROLES", subject_id: "role_id",
    },
];

enum Part {
    Type,
    Value,
    Assignment,
}

fn family(table: &str) -> Option<(&'static Family, Part)> {
    FAMILIES.iter().find_map(|f| match table {
        t if t == f.ty => Some((f, Part::Type)),
        t if t == f.val => Some((f, Part::Value)),
        t if t == f.asg => Some((f, Part::Assignment)),
        _ => None,
    })
}

/// Tables this module's checks and defaults cover.
pub(super) fn owns(table: &str) -> bool {
    matches!(table, "CALENDAR" | "UDFTYPE" | "UDFVALUE") || family(table).is_some()
}

/// The (child, column) pairs of a deleted dictionary row, for `DEPENDENTS`.
pub(super) const DEPENDENTS: &[(&str, &str, &str, &str)] = &[
    ("CALENDAR", "clndr_id", "TASK", "clndr_id"),
    ("CALENDAR", "clndr_id", "RSRC", "clndr_id"),
    ("CALENDAR", "clndr_id", "PROJECT", "clndr_id"),
    ("CALENDAR", "clndr_id", "CALENDAR", "base_clndr_id"),
    ("UDFTYPE", "udf_type_id", "UDFVALUE", "udf_type_id"),
    ("UDFTYPE", "udf_type_id", "UDFCODE", "udf_type_id"),
    ("UDFCODE", "udf_code_id", "UDFVALUE", "udf_code_id"),
    ("PCATTYPE", "proj_catg_type_id", "PCATVAL", "proj_catg_type_id"),
    ("PCATTYPE", "proj_catg_type_id", "PROJPCAT", "proj_catg_type_id"),
    ("PCATVAL", "proj_catg_id", "PCATVAL", "parent_proj_catg_id"),
    ("PCATVAL", "proj_catg_id", "PROJPCAT", "proj_catg_id"),
    ("RCATTYPE", "rsrc_catg_type_id", "RCATVAL", "rsrc_catg_type_id"),
    ("RCATTYPE", "rsrc_catg_type_id", "RSRCRCAT", "rsrc_catg_type_id"),
    ("RCATVAL", "rsrc_catg_id", "RCATVAL", "parent_rsrc_catg_id"),
    ("RCATVAL", "rsrc_catg_id", "RSRCRCAT", "rsrc_catg_id"),
    ("ROLECATTYPE", "role_catg_type_id", "ROLECATVAL", "role_catg_type_id"),
    ("ROLECATTYPE", "role_catg_type_id", "ROLERCAT", "role_catg_type_id"),
    ("ROLECATVAL", "role_catg_id", "ROLECATVAL", "parent_role_catg_id"),
    ("ROLECATVAL", "role_catg_id", "ROLERCAT", "role_catg_id"),
    // A resource or role deleted while it holds code assignments leaves rows with no owner.
    ("RSRC", "rsrc_id", "RSRCRCAT", "rsrc_id"),
    ("ROLES", "role_id", "ROLERCAT", "role_id"),
    ("PROJECT", "proj_id", "PROJPCAT", "proj_id"),
];

fn cell<'a>(row: &'a Row, column: &str) -> Option<&'a str> {
    row.get(column).and_then(Option::as_deref).filter(|v| !v.is_empty())
}

/// A live row this plan inserts earlier, else a live stored row.
fn find(schema: &mut Schema<'_>, rows: &[RowPlan], table: &str, column: &str, id: &str) -> Result<Option<Row>, String> {
    if let Some(row) = rows
.iter()
.filter(|r| r.table == table && r.operation == Operation::Insert)
.filter_map(|r| r.after.as_ref())
.find(|after| cell(after, column) == Some(id))
    {
        return Ok(Some(row.clone()));
    }
    if !schema.visible(table) {
        return Ok(None);
    }
    Ok(schema.select(table, &key([(column, id)]))?.into_iter().find(live))
}

fn number(row: &Row, column: &str) -> Option<f64> {
    cell(row, column)?.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// The row a change targets as it will read after the change: the stored row (update, delete) with the plan's values on
/// top, or the plan's values (insert).
fn merged(schema: &mut Schema<'_>, change: &Change, values: &Row) -> Result<Row, String> {
    let mut row = if change.operation == Operation::Insert {
        Row::new()
    } else {
        schema.select(&change.table, &change.key)?.into_iter().next().unwrap_or_default()
    };
    row.extend(values.clone());
    Ok(row)
}

fn text_limit(table: &str, column: &str, value: Option<&str>, max: usize, blank_ok: bool) -> Result<(), String> {
    let Some(value) = value else { return Ok(()) };
    if value.chars().count() > max {
        return Err(format!("{table}.{column} holds at most {max} characters"));
    }
    if !blank_ok && value.trim().is_empty() {
        return Err(format!("{table}.{column} cannot be blank"));
    }
    Ok(())
}

/// Columns of a new row the standard behaviour fills itself. Only the ones the database requires, or `COMPAT_WRITES` lists, are used.
pub(super) fn defaults(
    schema: &mut Schema<'_>,
    rows: &[RowPlan],
    plan: &Plan,
    table: &str,
    values: &Row,
    key_value: &str,
) -> Result<Row, String> {
    let mut out = Row::new();
    let mut put = |name: &str, value: String| {
        out.insert(name.to_owned(), Some(value));
    };
    match table {
        "CALENDAR" => {
            put("default_flag", "N".into());
            put("clndr_type", if cell(values, "proj_id").is_some() { "CA_Project" } else { "CA_Base" }.into());
            put("rsrc_private", "N".into());
            for (name, value) in DEFAULT_HOURS {
                put(name, value.into());
            }
            put("last_chng_date", plan.stamp.clone());
            put("clndr_data", CalendarData::standard().encode());
        }
        "UDFTYPE" => {
            put("udf_type_name", format!("user_field_{key_value}"));
            put("super_flag", "N".into());
        }
        "UDFVALUE" => {
            let subject = cell(values, "udf_type_id")
.map(|id| find(schema, rows, "UDFTYPE", "udf_type_id", id))
.transpose()?
.flatten()
.and_then(|ty| cell(&ty, "table_name").map(str::to_owned));
            if let (Some(table), Some(id)) = (subject, cell(values, "fk_id")) {
                if table == "PROJECT" {
                    put("proj_id", id.to_owned());
                } else if let Some((_, column)) = SUBJECTS.iter().find(|(t, _)| *t == table)
                    && let Some(row) = find(schema, rows, &table, column, id)?
                    && let Some(project) = cell(&row, "proj_id")
                {
                    put("proj_id", project.to_owned());
                }
            }
        }
        _ => {
            if let Some((f, part)) = family(table) {
                match part {
                    Part::Type => {
                        let mut last = 0;
                        for flag in ["N", "Y"] {
                            for row in schema.select(f.ty, &key([("super_flag", flag)]))?.iter().filter(|r| live(r)) {
                                last = last.max(cell(row, "seq_num").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0));
                            }
                        }
                        put("seq_num", (last + 1).to_string());
                        put("super_flag", "N".into());
                        // The length of a new code type: 20 is the commonest in the standard databases (unverified against a capture).
                        put(f.ty_len, "20".into());
                    }
                    Part::Value => {
                        if let Some(ty) = cell(values, f.ty_id) {
                            let parent = cell(values, f.val_parent).map(str::to_owned);
                            let mut last = 0;
                            for row in schema.select(f.val, &key([(f.ty_id, ty)]))?.iter().filter(|r| live(r)) {
                                if cell(row, f.val_parent).map(str::to_owned) == parent {
                                    last = last.max(cell(row, "seq_num").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0));
                                }
                            }
                            put("seq_num", (last + 1).to_string());
                        }
                        if let Some(short) = cell(values, f.val_short) {
                            put(f.val_name, short.to_owned());
                        }
                    }
                    Part::Assignment => {}
                }
            }
        }
    }
    Ok(out)
}

/// An update of a calendar's definition stamps `last_chng_date` as expected.
pub(super) fn touch(table: &str, change: &Change, values: &mut Row, plan: &Plan) {
    if table == "CALENDAR" && change.operation == Operation::Update && !values.contains_key("last_chng_date") {
        values.insert("last_chng_date".into(), Some(plan.stamp.clone()));
    }
}

/// Every check of a dictionary row: allowed values, parents of the right kind, uniqueness, the standard subject rules.
pub(super) fn check(schema: &mut Schema<'_>, change: &Change, values: &Row, rows: &[RowPlan], plan: &Plan) -> Result<(), String> {
    match change.table.as_str() {
        "CALENDAR" => calendar(schema, change, values, rows, plan),
        "UDFTYPE" => udf_type(schema, change, values),
        "UDFVALUE" => udf_value(schema, change, values, rows),
        other => match family(other) {
            Some((f, Part::Type)) => code_type(schema, f, change, values),
            Some((f, Part::Value)) => code_value(schema, f, change, values, rows),
            Some((f, Part::Assignment)) => code_assignment(schema, f, change, values, rows),
            None => Ok(()),
        },
    }
}

fn calendar(schema: &mut Schema<'_>, change: &Change, values: &Row, rows: &[RowPlan], plan: &Plan) -> Result<(), String> {
    let current = merged(schema, change, values)?;
    if change.operation == Operation::Delete {
        if cell(&current, "default_flag") == Some("Y") {
            return Err("CALENDAR: the default global calendar cannot be deleted. Make another calendar the default first. Nothing was written.".into());
        }
        return Ok(());
    }
    let kind = cell(&current, "clndr_type").unwrap_or("CA_Base");
    if !["CA_Base", "CA_Project", "CA_Rsrc"].contains(&kind) {
        return Err("CALENDAR.clndr_type takes one of CA_Base, CA_Project, CA_Rsrc".into());
    }
    let project = cell(&current, "proj_id");
    match (kind, project) {
        ("CA_Project", None) => return Err("CALENDAR: a project calendar names its project (proj_id). Nothing was written.".into()),
        ("CA_Base" | "CA_Rsrc", Some(_)) => {
            return Err(format!("CALENDAR: a {} calendar belongs to no project (proj_id stays empty). Nothing was written.", if kind == "CA_Base" { "global" } else { "resource" }));
        }
        _ => {}
    }
    text_limit("CALENDAR", "clndr_name", cell(&current, "clndr_name"), 255, false)?;
    if cell(&current, "rsrc_private") == Some("Y") && kind != "CA_Rsrc" {
        return Err("CALENDAR.rsrc_private Y is for a resource calendar. Nothing was written.".into());
    }
    if let Some(base) = cell(&current, "base_clndr_id") {
        if kind == "CA_Base" {
            return Err("CALENDAR: a global calendar has no base calendar. Nothing was written.".into());
        }
        if change.operation == Operation::Update && change.key.get("clndr_id").and_then(Option::as_deref) == Some(base) {
            return Err("CALENDAR: a calendar cannot be its own base calendar. Nothing was written.".into());
        }
        let row = find(schema, rows, "CALENDAR", "clndr_id", base)?;
        if row.as_ref().and_then(|r| cell(r, "clndr_type").or(Some("CA_Base"))) != Some("CA_Base") {
            return Err(format!("CALENDAR.base_clndr_id {base} names no live global calendar. Nothing was written."));
        }
    }
    for (column, max) in [("day_hr_cnt", 24.0), ("week_hr_cnt", 168.0), ("month_hr_cnt", 744.0), ("year_hr_cnt", 8784.0)] {
        if let Some(hours) = number(&current, column)
            && !(hours > 0.0 && hours <= max)
        {
            return Err(format!("CALENDAR.{column} takes hours above 0 and up to {max}"));
        }
    }
    if let Some(text) = cell(&current, "clndr_data").filter(|_| values.contains_key("clndr_data")) {
        CalendarData::parse(text)
.and_then(|data| data.check())
.map_err(|reason| format!("CALENDAR.clndr_data: {reason}. Nothing was written."))?;
    }
    // One name per kind and owner (the standard Calendar window refuses a repeated name; unverified for resource calendars).
    if let Some(name) = cell(&current, "clndr_name").filter(|_| change.operation == Operation::Insert || values.contains_key("clndr_name")) {
        let own = if change.operation == Operation::Insert { None } else { change.key.get("clndr_id").cloned().flatten() };
        for other in schema.select("CALENDAR", &key([("clndr_name", name)]))?.iter().filter(|r| live(r)) {
            if cell(other, "clndr_id") != own.as_deref() && cell(other, "clndr_type").unwrap_or("CA_Base") == kind && cell(other, "proj_id") == project {
                return Err(format!("CALENDAR: there is already a calendar named {name:?} of this kind. Nothing was written."));
            }
        }
    }
    // Only one default global calendar: a second one is refused unless the plan clears the first in the same plan.
    if cell(&current, "default_flag") == Some("Y") {
        if kind != "CA_Base" {
            return Err("CALENDAR.default_flag Y is for a global calendar. Nothing was written.".into());
        }
        let own = if change.operation == Operation::Insert { None } else { change.key.get("clndr_id").cloned().flatten() };
        for other in schema.select("CALENDAR", &key([("default_flag", "Y")]))?.iter().filter(|r| live(r)) {
            let id = cell(other, "clndr_id").map(str::to_owned);
            if id == own {
                continue;
            }
            let cleared = plan.changes.iter().any(|c| {
                c.table == "CALENDAR"
                    && c.operation != Operation::Insert
                    && c.key.get("clndr_id").cloned().flatten() == id
                    && (c.operation == Operation::Delete || c.values.get("default_flag").is_some_and(|v| v.as_deref() == Some("N")))
            });
            if !cleared {
                return Err(format!(
                    "CALENDAR: calendar {} is already the default global calendar. Set its default_flag to N in the same plan. Nothing was written.",
                    id.unwrap_or_default()
));
            }
        }
    }
    Ok(())
}

fn udf_type(schema: &mut Schema<'_>, change: &Change, values: &Row) -> Result<(), String> {
    if change.operation == Operation::Delete {
        return Ok(());
    }
    let current = merged(schema, change, values)?;
    let subject = cell(&current, "table_name").unwrap_or_default();
    if !SUBJECTS.iter().any(|(t, _)| *t == subject) {
        return Err(format!("UDFTYPE.table_name takes one of {}", SUBJECTS.iter().map(|(t, _)| *t).collect::<Vec<_>>().join(", ")));
    }
    let data_type = cell(&current, "logical_data_type").unwrap_or_default();
    if !FIELD_TYPES.iter().any(|(t, _)| *t == data_type) {
        return Err(format!("UDFTYPE.logical_data_type takes one of {}", FIELD_TYPES.iter().map(|(t, _)| *t).collect::<Vec<_>>().join(", ")));
    }
    text_limit("UDFTYPE", "udf_type_name", cell(&current, "udf_type_name"), 32, false)?;
    text_limit("UDFTYPE", "udf_type_label", cell(&current, "udf_type_label"), 40, false)?;
    for column in ["indicator_expression", "summary_indicator_expression", "formula"] {
        text_limit("UDFTYPE", column, cell(&current, column), 4000, true)?;
    }
    let own = if change.operation == Operation::Insert { None } else { change.key.get("udf_type_id").cloned().flatten() };
    if change.operation == Operation::Insert || values.contains_key("udf_type_label") || values.contains_key("table_name") {
        let label = cell(&current, "udf_type_label").unwrap_or_default();
        for other in schema.select("UDFTYPE", &key([("table_name", subject)]))?.iter().filter(|r| live(r)) {
            if cell(other, "udf_type_id") != own.as_deref() && cell(other, "udf_type_label") == Some(label) {
                return Err(format!("UDFTYPE: this subject area already has a field titled {label:?}. Nothing was written."));
            }
        }
    }
    if let (Some(id), true) = (own.as_deref(), ["table_name", "logical_data_type"].iter().any(|c| values.contains_key(*c))) {
        let used = schema.select("UDFVALUE", &key([("udf_type_id", id)]))?.iter().filter(|r| live(r)).count();
        if used > 0 {
            return Err(format!("UDFTYPE: field {id} holds {used} value(s), so its subject area and data type cannot change. Delete the values in the same plan first. Nothing was written."));
        }
    }
    Ok(())
}

fn udf_value(schema: &mut Schema<'_>, change: &Change, values: &Row, rows: &[RowPlan]) -> Result<(), String> {
    let current = merged(schema, change, values)?;
    let type_id = cell(&current, "udf_type_id").ok_or("UDFVALUE: name the field (udf_type_id). Nothing was written.")?;
    let ty = find(schema, rows, "UDFTYPE", "udf_type_id", type_id)?
.ok_or_else(|| format!("UDFVALUE.udf_type_id {type_id} names no live UDFTYPE row. Nothing was written."))?;
    if change.operation == Operation::Delete {
        return Ok(());
    }
    let subject = cell(&ty, "table_name").unwrap_or_default();
    let (_, subject_key) = SUBJECTS
.iter()
.find(|(t, _)| *t == subject)
.ok_or_else(|| format!("UDFVALUE: field {type_id} names the unknown subject area {subject:?}. Nothing was written."))?;
    let fk = cell(&current, "fk_id").ok_or("UDFVALUE: name the row the value belongs to (fk_id). Nothing was written.")?;
    let owner = find(schema, rows, subject, subject_key, fk)?
.ok_or_else(|| format!("UDFVALUE.fk_id {fk} names no live {subject} row. Nothing was written."))?;
    let project = if subject == "PROJECT" { Some(fk) } else { cell(&owner, "proj_id") };
    if let (Some(given), Some(expected)) = (cell(&current, "proj_id"), project)
        && given != expected
    {
        return Err(format!("UDFVALUE.proj_id {given} is not the project {expected} of the {subject} row. Nothing was written."));
    }
    if cell(&ty, "formula").is_some() {
        return Err(format!("UDFVALUE: field {type_id} is calculated by a formula, which the database evaluates itself. Nothing was written."));
    }
    let data_type = cell(&ty, "logical_data_type").unwrap_or_default();
    let (_, column) = FIELD_TYPES
.iter()
.find(|(t, _)| *t == data_type)
.ok_or_else(|| format!("UDFVALUE: field {type_id} has the unknown data type {data_type:?}. Nothing was written."))?;
    for other in ["udf_text", "udf_number", "udf_date", "udf_code_id"].into_iter().filter(|c| c != column) {
        if cell(&current, other).is_some() {
            return Err(format!("UDFVALUE: a {data_type} field stores its value in {column}, not {other}. Nothing was written."));
        }
    }
    if cell(&current, column).is_none() {
        return Err(format!("UDFVALUE: a {data_type} field needs {column}. Nothing was written."));
    }
    match *column {
        "udf_text" => text_limit("UDFVALUE", "udf_text", cell(&current, "udf_text"), 255, true)?,
        "udf_number" => {
            let n = number(&current, "udf_number").ok_or("UDFVALUE.udf_number takes a number. Nothing was written.")?;
            if data_type == "FT_INT" && (n.fract() != 0.0 || n.abs() > f64::from(i32::MAX)) {
                return Err("UDFVALUE.udf_number of an Integer field takes a whole number of 32 bits. Nothing was written.".into());
            }
        }
        "udf_code_id" => {
            let code = cell(&current, "udf_code_id").unwrap_or_default();
            let row = find(schema, rows, "UDFCODE", "udf_code_id", code)?;
            if row.as_ref().and_then(|r| cell(r, "udf_type_id")) != Some(type_id) {
                return Err(format!("UDFVALUE.udf_code_id {code} is not a value of field {type_id}. Nothing was written."));
            }
        }
        _ => {}
    }
    Ok(())
}

fn code_type(schema: &mut Schema<'_>, f: &Family, change: &Change, values: &Row) -> Result<(), String> {
    if change.operation == Operation::Delete {
        return Ok(());
    }
    let current = merged(schema, change, values)?;
    text_limit(f.ty, f.ty_name, cell(&current, f.ty_name), f.ty_name_max, false)?;
    if let Some(length) = cell(&current, f.ty_len) {
        match length.trim().parse::<usize>() {
            Ok(n) if (1..=f.short_max).contains(&n) => {}
            _ => return Err(format!("{}.{} takes a length from 1 to {}", f.ty, f.ty_len, f.short_max)),
        }
    }
    let own = if change.operation == Operation::Insert { None } else { change.key.get(f.ty_id).cloned().flatten() };
    if change.operation == Operation::Insert || values.contains_key(f.ty_name) {
        let name = cell(&current, f.ty_name).unwrap_or_default();
        for flag in ["N", "Y"] {
            for other in schema.select(f.ty, &key([("super_flag", flag)]))?.iter().filter(|r| live(r)) {
                if cell(other, f.ty_id) != own.as_deref() && cell(other, f.ty_name) == Some(name) {
                    return Err(format!("{}: there is already a code type named {name:?}. Nothing was written.", f.ty));
                }
            }
        }
    }
    if let (Some(id), Some(length)) = (own.as_deref(), values.get(f.ty_len).and_then(Option::as_deref).and_then(|v| v.trim().parse::<usize>().ok())) {
        let longer = schema
.select(f.val, &key([(f.ty_id, id)]))?
.iter()
.filter(|r| live(r))
.filter(|r| cell(r, f.val_short).is_some_and(|s| s.chars().count() > length))
.count();
        if longer > 0 {
            return Err(format!("{}: {longer} code value(s) of type {id} are longer than {length} characters. Nothing was written.", f.ty));
        }
    }
    Ok(())
}

fn code_value(schema: &mut Schema<'_>, f: &Family, change: &Change, values: &Row, rows: &[RowPlan]) -> Result<(), String> {
    if change.operation == Operation::Delete {
        return Ok(());
    }
    let current = merged(schema, change, values)?;
    let own = if change.operation == Operation::Insert { None } else { change.key.get(f.val_id).cloned().flatten() };
    let type_id = cell(&current, f.ty_id).ok_or_else(|| format!("{}: name the code type ({}). Nothing was written.", f.val, f.ty_id))?;
    if change.operation == Operation::Update && values.contains_key(f.ty_id) {
        let stored = schema.select(f.val, &change.key)?.into_iter().next().unwrap_or_default();
        if cell(&stored, f.ty_id) != Some(type_id) {
            return Err(format!("{}.{} cannot change: a code value stays in its type. Nothing was written.", f.val, f.ty_id));
        }
    }
    let ty = find(schema, rows, f.ty, f.ty_id, type_id)?
.ok_or_else(|| format!("{}.{} {type_id} names no live {} row. Nothing was written.", f.val, f.ty_id, f.ty))?;
    let short = cell(&current, f.val_short).unwrap_or_default();
    let limit = cell(&ty, f.ty_len).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(f.short_max).min(f.short_max);
    text_limit(f.val, f.val_short, Some(short), limit, false)?;
    text_limit(f.val, f.val_name, cell(&current, f.val_name), 100, true)?;
    if let Some(parent) = cell(&current, f.val_parent) {
        if own.as_deref() == Some(parent) {
            return Err(format!("{}: a code value cannot be its own parent. Nothing was written.", f.val));
        }
        let row = find(schema, rows, f.val, f.val_id, parent)?;
        if row.as_ref().and_then(|r| cell(r, f.ty_id)) != Some(type_id) {
            return Err(format!("{}.{} {parent} is not a value of code type {type_id}. Nothing was written.", f.val, f.val_parent));
        }
        // No loop: walk up the stored parents.
        let mut next = row.and_then(|r| cell(&r, f.val_parent).map(str::to_owned));
        for _ in 0..200 {
            let Some(id) = next else { break };
            if own.as_deref() == Some(id.as_str()) {
                return Err(format!("{}: this parent would make the code value its own ancestor. Nothing was written.", f.val));
            }
            next = find(schema, rows, f.val, f.val_id, &id)?.and_then(|r| cell(&r, f.val_parent).map(str::to_owned));
        }
    }
    if change.operation == Operation::Insert || values.contains_key(f.val_short) || values.contains_key(f.val_parent) {
        for other in schema.select(f.val, &key([(f.ty_id, type_id)]))?.iter().filter(|r| live(r)) {
            if cell(other, f.val_id) != own.as_deref() && cell(other, f.val_short) == Some(short) && cell(other, f.val_parent) == cell(&current, f.val_parent) {
                return Err(format!("{}: code type {type_id} already has a value {short:?} under this parent. Nothing was written.", f.val));
            }
        }
    }
    Ok(())
}

fn code_assignment(schema: &mut Schema<'_>, f: &Family, change: &Change, values: &Row, rows: &[RowPlan]) -> Result<(), String> {
    if change.operation == Operation::Delete {
        return Ok(());
    }
    let current = merged(schema, change, values)?;
    let mut with_key = current.clone();
    for (name, value) in &change.key {
        with_key.entry(name.clone()).or_insert_with(|| value.clone());
    }
    let subject = cell(&with_key, f.subject_id).ok_or_else(|| format!("{}: name the {} ({}). Nothing was written.", f.asg, f.subject, f.subject_id))?;
    if find(schema, rows, f.subject, f.subject_id, subject)?.is_none() {
        return Err(format!("{}.{} {subject} names no live {} row. Nothing was written.", f.asg, f.subject_id, f.subject));
    }
    let type_id = cell(&with_key, f.ty_id).ok_or_else(|| format!("{}: name the code type ({}). Nothing was written.", f.asg, f.ty_id))?;
    if find(schema, rows, f.ty, f.ty_id, type_id)?.is_none() {
        return Err(format!("{}.{} {type_id} names no live {} row. Nothing was written.", f.asg, f.ty_id, f.ty));
    }
    let value = cell(&with_key, f.val_id).ok_or_else(|| format!("{}: name the code value ({}). Nothing was written.", f.asg, f.val_id))?;
    let row = find(schema, rows, f.val, f.val_id, value)?;
    if row.as_ref().and_then(|r| cell(r, f.ty_id)) != Some(type_id) {
        return Err(format!("{}.{} {value} is not a value of code type {type_id}. Nothing was written.", f.asg, f.val_id));
    }
    Ok(())
}
