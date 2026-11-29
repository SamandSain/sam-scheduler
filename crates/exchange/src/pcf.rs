//! Global Change specification files (.pcf) in the standard grammar: one line per
//! specification, `(0||((0||area(gchange_name|...))(0||Filter(...)(...))(0||Else(...))(0||Then(...))))`,
//! CRLF at its end. Written and read for the fields, tests and changes the eleven the 25.12 release files show (see the
//! grammar notes below); anything else is refused by name, never written in a guessed form. The earlier SAM-PCF 1
//! file (a header, a JSON body and a SHA-256 line) is still read. Pure functions: nothing here touches a project; the caller stages the plan through the
//! ordinary Global Change commands so preview, privilege and undo stay the shared ones.
use sam_domain::global_change::{Assignment, AssignmentOperator, Condition, ConditionOperator, MatchMode, Rule, Subject};
use sam_domain::sha256;
use serde::{Deserialize, Serialize};

pub const HEADER: &str = "SAM-PCF 1";
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_RULES: usize = 200;
const SUM: &str = "SHA256 ";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    rules: Vec<Rule>,
}

/// What to do when an incoming rule ID already exists in the project (compared ignoring case).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collision {
    /// Refuse the whole import, naming every colliding ID.
    Refuse,
    /// Replace the project's rule of that ID.
    Replace,
    /// Keep the project's rule and leave the incoming one out.
    Skip,
    /// Import the incoming rule under a new ID (`ID-2`, `ID-3`,...).
    Rename,
}
impl Collision {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "refuse" => Ok(Self::Refuse),
            "replace" => Ok(Self::Replace),
            "skip" => Ok(Self::Skip),
            "rename" => Ok(Self::Rename),
            _ => Err("Name collisions are handled as refuse, replace, skip or rename".into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Add,
    Replace,
    Skip,
    /// Added under a new ID; holds the file's original ID.
    Renamed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub rule: Rule,
    pub action: Action,
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn check_set(rules: &[Rule]) -> Result<(), String> {
    if rules.len() > MAX_RULES {
        return Err(format!("A specification file holds at most {MAX_RULES} rules"));
    }
    for (i, rule) in rules.iter().enumerate() {
        rule.validate().map_err(|e| format!("Rule {} ({}): {e}", i + 1, rule.id))?;
        if rules[..i].iter().any(|r| same(&r.id, &rule.id)) {
            return Err(format!("Rule ID {} appears more than once in the file", rule.id));
        }
    }
    Ok(())
}

/// Write the rules as the standard behaviour writes a Global Change specification: one line per rule, each line the file the standard behaviour writes for
/// that rule alone (CRLF at its end). Refuses an empty list, an invalid rule, and anything the standard grammar has not
/// been captured for, naming it (the field, operator or area), so nothing is written in a form the standard behaviour would not read.
pub fn export(rules: &[Rule]) -> Result<String, String> {
    if rules.is_empty() {
        return Err("The project has no global change rules to export".into());
    }
    check_set(rules)?;
    let mut out = String::new();
    for rule in rules {
        out.push_str(&compat_line(rule).map_err(|e| format!("Rule {}: {e}", rule.id))?);
        out.push_str("\r\n");
    }
    if out.len() > MAX_BYTES {
        return Err("The specification is too large to export".into());
    }
    Ok(out)
}

/// Read a specification file: The standard form (one specification per line), or the earlier SAM-PCF 1 file. Header,
/// size, rule count, unique IDs and every rule's own validation are checked. Nothing is repaired.
pub fn parse(text: &str) -> Result<Vec<Rule>, String> {
    if text.len() > MAX_BYTES {
        return Err("The specification file is larger than 2 MiB".into());
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.starts_with(HEADER) {
        return parse_legacy(text);
    }
    let mut rules = Vec::new();
    for line in text.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()) {
        rules.push(read_compat_line(line)?);
    }
    if rules.is_empty() {
        return Err("The specification file holds no rules".into());
    }
    check_set(&rules)?;
    Ok(rules)
}

// ---------------------------------------------------------------------------------------------
// The standard grammar
//
//   (0||(  (0||area(gchange_name|NAME|table_name|TABLE))
//            (0||Filter(table_name|TABLE|source_field|bool_and)( (0||Item1(table_name|TABLE|source_field|COL|op|OP|arg1|A|arg2|B))... ))
//            (0||Then( (0||Item1(destination_field|COL|globalchange_field|LABEL|param_val1|P1|op|OP|param_val2|P2))... ))
//            (0||Else(...same item form... )) ))
//
// Then is written before Else (the standard export capops4_text_tests.pcf; the first eleven files had Else first and are
// still read; the reader takes the groups in any order). An empty filter is one Item1 with every value empty. A set is an item without op.
// ---------------------------------------------------------------------------------------------

/// One field the standard file names: SAM's field, the standard column, the label its Global Change window shows (when captured).
struct CompatField {
    sam: &'static str,
    column: &'static str,
    label: Option<&'static str>,
    kind: Kind,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Status,
    Date,
    /// An object ID (resource, role): The standard behaviour stores a number SAM has no counterpart for.
    ObjectId,
}
const FIELDS: &[CompatField] = &[
    CompatField { sam: "status", column: "status_code", label: None, kind: Kind::Status },
    CompatField { sam: "original_duration_hours", column: "target_drtn_hr_cnt", label: Some("Planned Duration"), kind: Kind::Text },
    CompatField { sam: "remaining_duration_hours", column: "remain_drtn_hr_cnt", label: Some("Remaining Duration"), kind: Kind::Text },
    CompatField { sam: "actual_duration_hours", column: "act_drtn_hr_cnt", label: Some("Actual Duration"), kind: Kind::Text },
    CompatField { sam: "activity_name", column: "task_name", label: Some("Activity Name"), kind: Kind::Text },
    CompatField { sam: "activity_id", column: "task_code", label: Some("Activity ID"), kind: Kind::Text },
    CompatField { sam: "assignment:planned_cost", column: "target_cost", label: Some("Planned Cost"), kind: Kind::Text },
    CompatField { sam: "assignment:resource_id", column: "rsrc_id", label: Some("Resource ID Name"), kind: Kind::ObjectId },
    CompatField { sam: "assignment:role_id", column: "role_id", label: None, kind: Kind::ObjectId },
    CompatField { sam: "assignment:start", column: "start_date", label: None, kind: Kind::Date },
];
const STATUS: &[(&str, &str)] = &[("not_started", "TK_NotStart"), ("in_progress", "TK_Active"), ("completed", "TK_Complete")];

fn by_sam(field: &str) -> Result<&'static CompatField, String> {
    FIELDS.iter().find(|f| f.sam == field).ok_or_else(|| format!("The file form for the field {field} has not been captured, so it cannot be written"))
}
fn by_column(column: &str) -> Result<&'static CompatField, String> {
    FIELDS.iter().find(|f| f.column == column).ok_or_else(|| format!("The source column {column} is not one SAM's Global Change reads or writes (its form has not been captured)"))
}
fn table_of(subject: Subject) -> Result<&'static str, String> {
    match subject {
        Subject::Activity => Ok("TASK"),
        Subject::Assignment => Ok("TASKRSRC"),
        Subject::Expense => Err("The file form for expense global changes has not been captured, so it cannot be written".into()),
    }
}
fn plain(text: &str) -> Result<&str, String> {
    if text.contains(['|', '(', ')', '\r', '\n']) {
        return Err(format!("{text:?} holds a character the file form has no escape for (a bar, a bracket or a line break)"));
    }
    Ok(text)
}
const EPOCH: (i32, u32, u32) = (1899, 12, 30);
fn serial_of(text: &str) -> Result<String, String> {
    let at = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.or_else(|_| chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").map(|d| d.and_hms_opt(0, 0, 0).expect("midnight")))
.map_err(|_| format!("{text:?} is not a date"))?;
    let epoch = chrono::NaiveDate::from_ymd_opt(EPOCH.0, EPOCH.1, EPOCH.2).expect("epoch");
    let days = at.date().signed_duration_since(epoch).num_days();
    let minutes = chrono::Timelike::hour(&at) * 60 + chrono::Timelike::minute(&at);
    if minutes == 0 {
        return Ok(days.to_string());
    }
    // A time of day is the fraction of a day (the form is not captured for a time of day).
    let fraction = format!("{:.10}", f64::from(minutes) / 1440.0);
    Ok(format!("{days}{}", fraction.trim_start_matches('0').trim_end_matches('0')))
}
fn date_of(serial: &str) -> Result<String, String> {
    let n: f64 = serial.trim().parse().map_err(|_| format!("{serial:?} is not a source date number"))?;
    let epoch = chrono::NaiveDate::from_ymd_opt(EPOCH.0, EPOCH.1, EPOCH.2).expect("epoch");
    let minutes = (n.fract() * 1440.0).round() as i64;
    let at = epoch
.and_hms_opt(0, 0, 0)
.and_then(|e| e.checked_add_signed(chrono::Duration::days(n.trunc() as i64) + chrono::Duration::minutes(minutes)))
.ok_or_else(|| format!("{serial:?} is not a source date number"))?;
    Ok(at.format("%Y-%m-%d %H:%M").to_string())
}
fn to_compat(field: &CompatField, value: &str) -> Result<String, String> {
    match field.kind {
        Kind::Status => STATUS.iter().find(|(s, _)| *s == value).map(|(_, p)| (*p).to_owned()).ok_or_else(|| format!("{value:?} is not a status SAM knows")),
        Kind::Date => if value.is_empty() { Ok(String::new()) } else { serial_of(value) },
        Kind::Text | Kind::ObjectId => plain(value).map(str::to_owned),
    }
}
fn from_compat(field: &CompatField, value: &str) -> Result<String, String> {
    match field.kind {
        Kind::Status => STATUS.iter().find(|(_, p)| *p == value).map(|(s, _)| (*s).to_owned()).ok_or_else(|| format!("{value:?} is not a valid status code SAM knows")),
        Kind::Date => if value.is_empty() { Ok(String::new()) } else { date_of(value) },
        // The standard behaviour stores the number of the resource or role; SAM holds none of the standard object numbers, so it stays blank
        // (as in the delivered global changes) until the planner chooses one.
        Kind::ObjectId if !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()) => Ok(String::new()),
        Kind::ObjectId | Kind::Text => Ok(value.to_owned()),
    }
}

/// Duration columns, whose range ends the standard behaviour writes as [QT_Day=n].
const DURATION_COLUMNS: [&str; 3] = ["target_drtn_hr_cnt", "remain_drtn_hr_cnt", "act_drtn_hr_cnt"];
/// SAM holds hours; the standard token is days. UNCERTAIN: a day is taken as 8 hours (the standard default day), the capture does not
/// say which calendar's day the number counts.
const HOURS_PER_DAY: f64 = 8.0;
fn days_of(hours: &str) -> Result<String, String> {
    let h: f64 = hours.trim().parse().map_err(|_| format!("{hours:?} is not a duration in hours"))?;
    Ok(format!("[QT_Day={}]", h / HOURS_PER_DAY))
}
fn hours_of(token: &str) -> Result<String, String> {
    let days = token.strip_prefix("[QT_Day=").and_then(|t| t.strip_suffix(']')).and_then(|t| t.parse::<f64>().ok()).ok_or_else(|| format!("{token:?} is not a valid day quantity (its other forms have not been captured)"))?;
    Ok((days * HOURS_PER_DAY).to_string())
}

fn condition_item(n: usize, table: &str, c: &Condition) -> Result<String, String> {
    let field = by_sam(&c.field)?;
    let op = match c.operator {
        ConditionOperator::Equals => "=",
        ConditionOperator::GreaterThan => ">",
        ConditionOperator::NotEquals => "<>",
        ConditionOperator::Contains => "contains",
        ConditionOperator::StartsWith => "startswith",
        ConditionOperator::EndsWith => "endswith",
        ConditionOperator::NotContains => "notcontains",
        ConditionOperator::Between => "between",
        other => return Err(format!("The file form for the test {other:?} has not been captured, so it cannot be written")),
    };
    if c.operator == ConditionOperator::Between {
        // A range on a duration: The standard behaviour writes each end as [QT_Day=n], the number of days (capops4_tests_two.pcf).
        let (Some(low), Some(high)) = (c.value.as_deref(), c.high_value.as_deref()) else { return Err("a range needs both ends".into()) };
        if !DURATION_COLUMNS.contains(&field.column) {
            return Err(format!("The file form for a range on {} has not been captured, so it cannot be written", c.field));
        }
        return Ok(format!("(0||Item{n}(table_name|{table}|source_field|{}|op|between|arg1|{}|arg2|{})())", field.column, days_of(low)?, days_of(high)?));
    }
    if c.high_value.is_some() {
        return Err("The file form for a second value (a range) has not been captured, so it cannot be written".into());
    }
    let value = to_compat(field, c.value.as_deref().unwrap_or(""))?;
    Ok(format!("(0||Item{n}(table_name|{table}|source_field|{}|op|{op}|arg1|{value}|arg2|)())", field.column))
}
fn action_item(n: usize, a: &Assignment) -> Result<String, String> {
    let field = by_sam(&a.field)?;
    let label = field.label.ok_or_else(|| format!("The window label for the field {} has not been captured, so it cannot be written", a.field))?;
    let value = a.value.as_deref().unwrap_or("");
    let head = format!("(0||Item{n}(destination_field|{}|globalchange_field|{label}|", field.column);
    match a.operator {
        AssignmentOperator::Set => Ok(format!("{head}param_val1|{})())", to_compat(field, value)?)),
        AssignmentOperator::Expression if arithmetic_of(&a.field, value).is_some() => {
            let (symbol, other) = arithmetic_of(&a.field, value).expect("checked");
            Ok(format!("{head}param_val1|{}|op|{symbol}|param_val2|{})())", field.column, by_sam(other)?.column))
        }
        // A value copied from another field: The standard behaviour writes that field's column name as the value, with no operator.
        AssignmentOperator::Expression if value.starts_with('[') && value.ends_with(']') && !value.contains(" || ") => {
            let source = by_sam(&value[1..value.len() - 1])?;
            Ok(format!("{head}param_val1|{})())", source.column))
        }
        // Arithmetic as the standard behaviour writes it (capops7, ROW89): the operator is the symbol - + * /, the first operand is the field
        // itself and the second another field's column name. A typed number is the second operand of * and / (the standard
        // Increase Durations and Increase Cost files hold one); the standard form for a typed amount added or subtracted has not
        // been captured.
        AssignmentOperator::Multiply | AssignmentOperator::Divide => {
            let symbol = if a.operator == AssignmentOperator::Multiply { '*' } else { '/' };
            Ok(format!("{head}param_val1|{}|op|{symbol}|param_val2|{})())", field.column, plain(value)?))
        }
        AssignmentOperator::Expression => {
            let (left, right) = value.split_once(" || ").ok_or("The file form holds two joined values (text || text) only")?;
            let quoted = |t: &str| -> Result<String, String> {
                let inner = t.strip_prefix('"').and_then(|t| t.strip_suffix('"')).filter(|i| !i.contains('"')).ok_or("The file form holds quoted text on each side of the join only")?;
                plain(inner).map(str::to_owned)
            };
            Ok(format!("{head}param_val1|{}|op|&|param_val2|{})())", quoted(left)?, quoted(right)?))
        }
        other => Err(format!("The file form for the change {other:?} has not been captured, so it cannot be written")),
    }
}
/// An expression `[field] op [other]` over the assigned field itself and one other field, op one of + - * / (the form
/// The standard file holds as `param_val1 op param_val2`): the operator and the other field's SAM name.
fn arithmetic_of<'a>(destination: &str, value: &'a str) -> Option<(char, &'a str)> {
    let rest = value.strip_prefix('[')?;
    let (first, rest) = rest.split_once("] ")?;
    let mut chars = rest.chars();
    let symbol = chars.next().filter(|c| matches!(c, '+' | '-' | '*' | '/'))?;
    let other = chars.as_str().strip_prefix(" [")?.strip_suffix(']')?;
    (first == destination && !other.contains(['[', ']', ' ']) && by_sam(other).is_ok()).then_some((symbol, other))
}
fn items<T>(list: &[T], one: impl Fn(usize, &T) -> Result<String, String>) -> Result<String, String> {
    list.iter().enumerate().map(|(i, x)| one(i + 1, x)).collect()
}

fn compat_line(rule: &Rule) -> Result<String, String> {
    if !rule.groups.is_empty() {
        return Err("The file form for nested If groups has not been captured, so it cannot be written".into());
    }
    let table = table_of(rule.subject)?;
    let name = plain(&rule.name)?;
    let filter = if rule.conditions.is_empty() {
        format!("(0||Item1(table_name|{table}|source_field||op||arg1||arg2|)())")
    } else {
        items(&rule.conditions, |n, c| condition_item(n, table, c))?
    };
    let mode = match rule.match_mode {
        MatchMode::All => "bool_and",
        MatchMode::Any => "bool_or",
    };
    Ok(format!(
        "(0||()((0||area(gchange_name|{name}|table_name|{table})())(0||Filter(table_name|{table}|source_field|{mode})({filter}))(0||Then()({}))(0||Else()({}))))",
        items(&rule.then, action_item)?,
        items(&rule.otherwise, action_item)?
))
}

/// One parsed node: `(0||NAME(params)(children))`.
struct Node {
    name: String,
    params: Vec<(String, String)>,
    children: Vec<Node>,
}
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.text[self.at..].starts_with(token.as_bytes()) {
            self.at += token.len();
            Ok(())
        } else {
            Err(format!("Not a source global change file: expected {token:?} at position {}", self.at + 1))
        }
    }
    fn until(&mut self, stop: u8) -> Result<String, String> {
        let from = self.at;
        while self.at < self.text.len() && self.text[self.at] != stop {
            self.at += 1;
        }
        if self.at >= self.text.len() {
            return Err("Not a source global change file: it ends inside a group".into());
        }
        String::from_utf8(self.text[from..self.at].to_vec()).map_err(|_| "The file is not text".to_owned())
    }
    fn node(&mut self, depth: usize) -> Result<Node, String> {
        if depth > 8 {
            return Err("Not a source global change file: groups nest too deeply".into());
        }
        self.expect("(0||")?;
        let name = self.until(b'(')?;
        self.expect("(")?;
        let params_text = self.until(b')')?;
        self.expect(")")?;
        let parts: Vec<&str> = if params_text.is_empty() { vec![] } else { params_text.split('|').collect() };
        if parts.len() % 2 != 0 {
            return Err(format!("Not a source global change file: {name} holds a name without a value"));
        }
        let params = parts.chunks(2).map(|p| (p[0].to_owned(), p[1].to_owned())).collect();
        self.expect("(")?;
        let mut children = Vec::new();
        while self.text.get(self.at) == Some(&b'(') {
            children.push(self.node(depth + 1)?);
        }
        self.expect(")")?;
        self.expect(")")?;
        Ok(Node { name, params, children })
    }
}
fn param<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    node.params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn read_compat_line(line: &str) -> Result<Rule, String> {
    let mut reader = Reader { text: line.trim().as_bytes(), at: 0 };
    // The top group: `(0||(` children `))`.
    let top = reader.node(0)?;
    if reader.at != reader.text.len() {
        return Err("Not a source global change file: text follows the specification".into());
    }
    let child = |name: &str| top.children.iter().find(|c| c.name == name).ok_or_else(|| format!("Not a source global change file: it has no {name} group"));
    let area = child("area")?;
    let name = param(area, "gchange_name").filter(|n| !n.is_empty()).ok_or("The file names no global change (gchange_name)")?.to_owned();
    let subject = match param(area, "table_name") {
        Some("TASK") => Subject::Activity,
        Some("TASKRSRC") => Subject::Assignment,
        other => return Err(format!("The table {} is not one SAM reads global changes for (its form has not been captured)", other.unwrap_or("(none)"))),
    };
    let filter = child("Filter")?;
    let match_mode = match param(filter, "source_field") {
        Some("bool_and") => MatchMode::All,
        Some("bool_or") => MatchMode::Any,
        other => return Err(format!("The filter joins its tests with {}, which SAM does not read", other.unwrap_or("(nothing)"))),
    };
    let mut conditions = Vec::new();
    for item in &filter.children {
        let column = param(item, "source_field").unwrap_or_default();
        if column.is_empty() {
            continue; // The standard behaviour writes one empty test for a global change with no If row.
        }
        let field = by_column(column)?;
        let operator = match param(item, "op") {
            Some("=") => ConditionOperator::Equals,
            Some(">") => ConditionOperator::GreaterThan,
            Some("<>") => ConditionOperator::NotEquals,
            Some("contains") => ConditionOperator::Contains,
            Some("startswith") => ConditionOperator::StartsWith,
            Some("endswith") => ConditionOperator::EndsWith,
            Some("notcontains") => ConditionOperator::NotContains,
            Some("between") => ConditionOperator::Between,
            other => return Err(format!("The test {} on {column} is not one SAM reads (its form has not been captured)", other.unwrap_or("(none)"))),
        };
        if operator == ConditionOperator::Between {
            if !DURATION_COLUMNS.contains(&column) {
                return Err(format!("The range on {column} is not one SAM reads (its form has not been captured)"));
            }
            let (low, high) = (hours_of(param(item, "arg1").unwrap_or_default())?, hours_of(param(item, "arg2").unwrap_or_default())?);
            conditions.push(Condition { field: field.sam.into(), operator, value: Some(low), high_value: Some(high) });
            continue;
        }
        if param(item, "arg2").is_some_and(|v| !v.is_empty()) {
            return Err(format!("The test on {column} holds a second value, which SAM does not read (its form has not been captured)"));
        }
        let value = from_compat(field, param(item, "arg1").unwrap_or_default())?;
        conditions.push(Condition { field: field.sam.into(), operator, value: Some(value), high_value: None });
    }
    let actions = |group: &str| -> Result<Vec<Assignment>, String> {
        let mut out = Vec::new();
        for item in &child(group)?.children {
            let column = param(item, "destination_field").unwrap_or_default();
            if column.is_empty() {
                continue;
            }
            let field = by_column(column)?;
            let first = param(item, "param_val1").unwrap_or_default();
            let (operator, value) = match param(item, "op") {
                // A value that is another known field's column name copies that field (the standard file has no other mark).
                None if field.kind == Kind::Text && first != column && by_column(first).is_ok_and(|f| f.kind == Kind::Text) => {
                    (AssignmentOperator::Expression, format!("[{}]", by_column(first)?.sam))
                }
                None => (AssignmentOperator::Set, from_compat(field, first)?),
                // The standard arithmetic over the field itself (capops7, ROW89): the second operand is another field's column
                // name (SAM's expression over the two fields) or, for * and /, a typed number.
                Some(symbol @ ("+" | "-" | "*" | "/")) if first == column => {
                    let second = param(item, "param_val2").unwrap_or_default();
                    match (by_column(second), symbol) {
                        (Ok(other), _) => (AssignmentOperator::Expression, format!("[{}] {symbol} [{}]", field.sam, other.sam)),
                        (Err(_), "*") => (AssignmentOperator::Multiply, second.to_owned()),
                        (Err(_), "/") => (AssignmentOperator::Divide, second.to_owned()),
                        (Err(_), _) => return Err(format!("The change {symbol} {second:?} on {column} is not one SAM reads (a typed amount added or subtracted has not been captured)")),
                    }
                }
                Some("&") => {
                    let second = param(item, "param_val2").unwrap_or_default();
                    if first.contains('"') || second.contains('"') {
                        return Err("A joined text holds a quotation mark, which SAM's expression cannot carry".into());
                    }
                    (AssignmentOperator::Expression, format!("\"{first}\" || \"{second}\""))
                }
                Some(op) => return Err(format!("The change {op} on {column} is not one SAM reads (its form has not been captured)")),
            };
            out.push(Assignment { field: field.sam.into(), operator, value: Some(value) });
        }
        Ok(out)
    };
    let (then, otherwise) = (actions("Then")?, actions("Else")?);
    Ok(Rule { id: id_of(&name), name, subject, match_mode, conditions, groups: vec![], then, otherwise })
}

/// SAM's rule ID for a name (IDs take no spaces): spaces become hyphens, % becomes pct, other characters the standard behaviour allows
/// and SAM's IDs do not are dropped ("Modify Activity Id's" is Modify-Activity-Ids), at most 40 characters.
fn id_of(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars() {
        match c {
            ' ' => id.push('-'),
            '%' => id.push_str("pct"),
            c if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') => id.push(c),
            _ => {}
        }
    }
    let id: String = id.chars().take(40).collect();
    if id.is_empty() { "Global-Change".into() } else { id }
}

fn parse_legacy(text: &str) -> Result<Vec<Rule>, String> {
    let text = text.replace("\r\n", "\n");
    let rest = text
.strip_prefix(HEADER)
.and_then(|r| r.strip_prefix('\n'))
.ok_or("This is not a global change specification file")?;
    let rest = rest.strip_suffix('\n').unwrap_or(rest);
    let (body, sum) = rest.rsplit_once('\n').ok_or("The specification file has no checksum line")?;
    let sum = sum.strip_prefix(SUM).ok_or("The specification file has no checksum line")?;
    if sha256(body.as_bytes()) != sum {
        return Err("The specification file does not match its checksum; it was changed or damaged".into());
    }
    let parsed: Body = serde_json::from_str(body).map_err(|e| format!("The specification file body is not valid: {e}"))?;
    if parsed.rules.is_empty() {
        return Err("The specification file holds no rules".into());
    }
    check_set(&parsed.rules)?;
    Ok(parsed.rules)
}

fn renamed(existing: &[Rule], taken: &[String], id: &str) -> Result<String, String> {
    for n in 2..=MAX_RULES * 2 + 2 {
        let suffix = format!("-{n}");
        let keep = 40usize.saturating_sub(suffix.len());
        let base: String = id.chars().take(keep).collect();
        let candidate = format!("{base}{suffix}");
        if !existing.iter().any(|r| same(&r.id, &candidate)) && !taken.iter().any(|t| same(t, &candidate)) {
            return Ok(candidate);
        }
    }
    Err(format!("No free ID could be found for rule {id}"))
}

/// Decide each incoming rule's fate against the project's existing rules, in file order.
/// The result lists every incoming rule once, with its action. Rename also checks the IDs that
/// later file rules and earlier renames will use, so no two rules end up sharing an ID.
pub fn plan(existing: &[Rule], incoming: Vec<Rule>, policy: Collision) -> Result<Vec<Item>, String> {
    let collisions: Vec<&str> = incoming.iter().filter(|r| existing.iter().any(|e| same(&e.id, &r.id))).map(|r| r.id.as_str()).collect();
    if policy == Collision::Refuse && !collisions.is_empty() {
        return Err(format!("These rule IDs already exist in the project: {}", collisions.join(", ")));
    }
    let mut taken: Vec<String> = incoming.iter().filter(|r| !existing.iter().any(|e| same(&e.id, &r.id))).map(|r| r.id.clone()).collect();
    let mut items = vec![];
    for mut rule in incoming {
        let exists = existing.iter().any(|e| same(&e.id, &rule.id));
        let action = match (exists, policy) {
            (false, _) => Action::Add,
            (true, Collision::Replace) => Action::Replace,
            (true, Collision::Skip) => Action::Skip,
            (true, _) => {
                let original = std::mem::take(&mut rule.id);
                rule.id = renamed(existing, &taken, &original)?;
                taken.push(rule.id.clone());
                Action::Renamed(original)
            }
        };
        items.push(Item { rule, action });
    }
    let added = items.iter().filter(|i| matches!(i.action, Action::Add | Action::Renamed(_))).count();
    if existing.len() + added > MAX_RULES {
        return Err(format!("A project keeps at most {MAX_RULES} rules; this import would exceed that"));
    }
    if items.iter().all(|i| i.action == Action::Skip) {
        return Err("Every rule in the file already exists in the project; nothing would change".into());
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::global_change::{Assignment, AssignmentOperator, Condition, ConditionOperator, MatchMode};

    /// The 25.12 release's own files, exactly as expected.
    const INCREASE_DURATIONS: &str = "(0||()((0||area(gchange_name|Increase Durations|table_name|TASK)())(0||Filter(table_name|TASK|source_field|bool_or)((0||Item1(table_name|TASK|source_field|status_code|op|=|arg1|TK_NotStart|arg2|)())))(0||Then()((0||Item1(destination_field|target_drtn_hr_cnt|globalchange_field|Planned Duration|param_val1|target_drtn_hr_cnt|op|*|param_val2|2)())))(0||Else()((0||Item1(destination_field|remain_drtn_hr_cnt|globalchange_field|Remaining Duration|param_val1|remain_drtn_hr_cnt|op|*|param_val2|2)())))))\r\n";
    const MODIFY_ACTIVITY_IDS: &str = "(0||()((0||area(gchange_name|Modify Activity Id's|table_name|TASK)())(0||Filter(table_name|TASK|source_field|bool_and)((0||Item1(table_name|TASK|source_field||op||arg1||arg2|)())))(0||Then()((0||Item1(destination_field|task_code|globalchange_field|Activity ID|param_val1|OB|op|&|param_val2|user_text8)())))(0||Else()())))\r\n";
    const ENTER_APPROVED_CHANGES: &str = "(0||()((0||area(gchange_name|Enter Approved Changes|table_name|TASK)())(0||Filter(table_name|TASK|source_field|bool_and)((0||Item1(table_name|TASK|source_field||op||arg1||arg2|)())))(0||Then()())(0||Else()())))\r\n";
    const STORE_BUDGET_COST_RESOURCE: &str = "(0||()((0||area(gchange_name|Store Budget Cost for Resource Assgnmnt|table_name|TASKRSRC)())(0||Filter(table_name|TASKRSRC|source_field|bool_and)((0||Item1(table_name|TASKRSRC|source_field||op||arg1||arg2|)())))(0||Then()())(0||Else()())))\r\n";
    /// The two files that name object numbers (321, 1293, 1187): SAM holds none, so they read as blank IDs.
    const ASSIGN_RESOURCES_TO_ROLES: &str = "(0||()((0||area(gchange_name|Assign Resources to Roles|table_name|TASKRSRC)())(0||Filter(table_name|TASKRSRC|source_field|bool_and)((0||Item1(table_name|TASKRSRC|source_field|role_id|op|=|arg1|321|arg2|)())(0||Item2(table_name|TASKRSRC|source_field|start_date|op|>|arg1|37564|arg2|)())))(0||Then()((0||Item1(destination_field|rsrc_id|globalchange_field|Resource ID Name|param_val1|1293)())))(0||Else()())))\r\n";
    const INCREASE_COST: &str = "(0||()((0||area(gchange_name|Increase Cost by 10% for Resource|table_name|TASKRSRC)())(0||Filter(table_name|TASKRSRC|source_field|bool_and)((0||Item1(table_name|TASKRSRC|source_field|rsrc_id|op|=|arg1|1187|arg2|)())(0||Item2(table_name|TASKRSRC|source_field|remain_drtn_hr_cnt|op|>|arg1|0|arg2|)())))(0||Then()((0||Item1(destination_field|target_cost|globalchange_field|Planned Cost|param_val1|target_cost|op|*|param_val2|1.1)())))(0||Else()())))\r\n";

    fn delivered(name: &str) -> Rule {
        sam_domain::global_change_delivered::delivered_rules().into_iter().find(|r| r.name == name).expect("delivered rule")
    }

    /// Contract (CONTROLS-016): SAM writes the standard file byte for byte, for the delivered global changes the standard behaviour writes
    /// without object numbers.
    #[test]
    fn the_delivered_global_changes_export_as_compat_wrote_them() {
        for (name, compat) in [
            ("Increase Durations", INCREASE_DURATIONS),
            ("Modify Activity Id's", MODIFY_ACTIVITY_IDS),
            ("Enter Approved Changes", ENTER_APPROVED_CHANGES),
            ("Store Budget Cost for Resource Assgnmnt", STORE_BUDGET_COST_RESOURCE),
        ] {
            assert_eq!(export(&[delivered(name)]).unwrap(), compat, "{name}");
        }
    }

    /// Contract: The standard files read as the delivered global changes SAM seeds, object numbers becoming blank IDs.
    #[test]
    fn compat_files_read_as_the_delivered_global_changes() {
        for (name, compat) in [
            ("Increase Durations", INCREASE_DURATIONS),
            ("Modify Activity Id's", MODIFY_ACTIVITY_IDS),
            ("Enter Approved Changes", ENTER_APPROVED_CHANGES),
            ("Store Budget Cost for Resource Assgnmnt", STORE_BUDGET_COST_RESOURCE),
            ("Assign Resources to Roles", ASSIGN_RESOURCES_TO_ROLES),
            ("Increase Cost by 10% for Resource", INCREASE_COST),
        ] {
            assert_eq!(parse(compat).unwrap(), vec![delivered(name)], "{name}");
        }
    }

    /// Contract: the date the standard behaviour stores as 37564 is 2002, and a file with one line per rule reads back in order.
    #[test]
    fn dates_are_compat_day_numbers_and_a_file_holds_one_line_per_rule() {
        assert_eq!(serial_of("2002-11-04 00:00").unwrap(), "37564");
        assert_eq!(date_of("37564").unwrap(), "2002-11-04 00:00");
        let both = format!("{INCREASE_DURATIONS}{MODIFY_ACTIVITY_IDS}");
        let rules = parse(&both).unwrap();
        assert_eq!(rules.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["Increase-Durations", "Modify-Activity-Ids"]);
        assert_eq!(export(&rules).unwrap(), both);
    }

    /// The standard file of Activity Name tests: contains, startswith,
    /// endswith and <>, joined by bool_and, then Activity Name set from the value rev_fdbk_flag, Then before Else.
    const TEXT_TESTS: &str = "(0||()((0||area(gchange_name|capops4 text tests|table_name|TASK)())(0||Filter(table_name|TASK|source_field|bool_and)((0||Item1(table_name|TASK|source_field|task_name|op|contains|arg1|Work|arg2|)())(0||Item2(table_name|TASK|source_field|task_name|op|startswith|arg1|Wor|arg2|)())(0||Item3(table_name|TASK|source_field|task_name|op|endswith|arg1|1|arg2|)())(0||Item4(table_name|TASK|source_field|task_name|op|<>|arg1|Work 1|arg2|)())))(0||Then()((0||Item1(destination_field|task_name|globalchange_field|Activity Name|param_val1|rev_fdbk_flag)())))(0||Else()())))\r\n";
    #[test]
    fn text_tests_and_a_copied_field_follow_reference_file() {
        let rules = parse(TEXT_TESTS).unwrap();
        assert_eq!(rules[0].conditions.iter().map(|c| c.operator).collect::<Vec<_>>(), [ConditionOperator::Contains, ConditionOperator::StartsWith, ConditionOperator::EndsWith, ConditionOperator::NotEquals]);
        assert_eq!(export(&rules).unwrap(), TEXT_TESTS);
        // A value that names another field SAM holds copies that field.
        let copied = parse(&TEXT_TESTS.replace("rev_fdbk_flag", "task_code")).unwrap();
        assert_eq!(copied[0].then[0].operator, AssignmentOperator::Expression);
        assert_eq!(copied[0].then[0].value.as_deref(), Some("[activity_id]"));
        assert_eq!(export(&copied).unwrap(), TEXT_TESTS.replace("rev_fdbk_flag", "task_code"));
    }

    /// The standard capops4_tests_two.pcf: equals, notcontains, a duration range written as [QT_Day=n] ends, a status test (the standard file has an empty Then, read and written back unchanged).
    #[test]
    fn a_name_test_a_duration_range_and_a_status_test_follow_reference_file() {
        let compat = "(0||()((0||area(gchange_name|capops4 tests two|table_name|TASK)())(0||Filter(table_name|TASK|source_field|bool_and)((0||Item1(table_name|TASK|source_field|task_name|op|=|arg1|Work 2|arg2|)())(0||Item2(table_name|TASK|source_field|task_name|op|notcontains|arg1|Zzz|arg2|)())(0||Item3(table_name|TASK|source_field|target_drtn_hr_cnt|op|between|arg1|[QT_Day=8]|arg2|[QT_Day=80])())(0||Item4(table_name|TASK|source_field|status_code|op|=|arg1|TK_Active|arg2|)())))(0||Then()())(0||Else()())))\r\n";
        let rules = parse(compat).unwrap();
        assert!(rules[0].then.is_empty() && rules[0].otherwise.is_empty(), "the empty Then reads as no change");
        assert_eq!(rules[0].conditions[2].operator, ConditionOperator::Between);
        assert_eq!((rules[0].conditions[2].value.as_deref(), rules[0].conditions[2].high_value.as_deref()), (Some("64"), Some("640")));
        assert_eq!(export(&rules).unwrap(), compat);
    }

    /// The 25.12 release's own export of arithmetic Then rows: the
    /// operators are the symbols - + * /, the operands field names.
    const ARITHMETIC: &str = "(0||()((0||area(gchange_name|capops7 ops num|table_name|TASK)())(0||Filter(table_name|TASK|source_field|bool_and)((0||Item1(table_name|TASK|source_field|task_name|op|contains|arg1|Work|arg2|)())))(0||Then()((0||Item1(destination_field|target_drtn_hr_cnt|globalchange_field|Planned Duration|param_val1|target_drtn_hr_cnt|op|-|param_val2|remain_drtn_hr_cnt)())(0||Item2(destination_field|target_drtn_hr_cnt|globalchange_field|Planned Duration|param_val1|target_drtn_hr_cnt|op|+|param_val2|act_drtn_hr_cnt)())(0||Item3(destination_field|target_drtn_hr_cnt|globalchange_field|Planned Duration|param_val1|target_drtn_hr_cnt|op|*|param_val2|remain_drtn_hr_cnt)())(0||Item4(destination_field|target_drtn_hr_cnt|globalchange_field|Planned Duration|param_val1|target_drtn_hr_cnt|op|/|param_val2|act_drtn_hr_cnt)())))(0||Else()())))\r\n";

    #[test]
    fn reference_arithmetic_rows_read_and_write_as_compat_wrote_them() {
        let rules = parse(ARITHMETIC).unwrap();
        let then = &rules[0].then;
        assert_eq!(then.len(), 4);
        assert!(then.iter().all(|a| a.field == "original_duration_hours" && a.operator == AssignmentOperator::Expression));
        assert_eq!(
            then.iter().map(|a| a.value.clone().unwrap()).collect::<Vec<_>>(),
            [
                "[original_duration_hours] - [remaining_duration_hours]",
                "[original_duration_hours] + [actual_duration_hours]",
                "[original_duration_hours] * [remaining_duration_hours]",
                "[original_duration_hours] / [actual_duration_hours]",
            ]
);
        // SAM writes the file back as expected, except for the label stored when its rule was built (the label
        // is read by neither side; compared here with the label SAM writes).
        assert_eq!(export(&rules).unwrap(), ARITHMETIC);
        // A typed number as the second operand of * and / (the standard Increase Durations holds one for *).
        let mut typed = delivered("Increase Durations");
        typed.then[0] = Assignment { field: "original_duration_hours".into(), operator: AssignmentOperator::Divide, value: Some("2".into()) };
        let line = export(&[typed]).unwrap();
        assert!(line.contains("param_val1|target_drtn_hr_cnt|op|/|param_val2|2"), "{line}");
        assert_eq!(parse(&line).unwrap()[0].then[0].operator, AssignmentOperator::Divide);
    }

    #[test]
    fn what_compat_writes_that_sam_cannot_hold_is_refused_by_name() {
        assert!(parse("PCF\nx").unwrap_err().contains("Not a source global change file"));
        assert!(parse(&INCREASE_DURATIONS.replace("TASK)()", "PROJECT)()")).unwrap_err().contains("PROJECT"));
        // A typed amount added to or subtracted from a duration: The standard form for it has not been captured.
        assert!(parse(&INCREASE_DURATIONS.replace("|op|*|param_val2|2", "|op|+|param_val2|2")).unwrap_err().contains("+"));
        let mut unmapped = delivered("Increase Durations");
        unmapped.then[0].field = "calendar_id".into();
        assert!(export(&[unmapped]).unwrap_err().contains("calendar_id"));
        assert!(export(&[]).is_err());
    }

    fn rule(id: &str, then: &[&str]) -> Rule {
        Rule {
            id: id.into(),
            name: format!("Rule {id}"),
            subject: Default::default(),
            match_mode: MatchMode::All,
            conditions: vec![Condition { field: "activity_name".into(), operator: ConditionOperator::Contains, value: Some("x".into()), high_value: None }],
            groups: vec![],
            then: then
.iter()
.map(|f| Assignment { field: (*f).into(), operator: AssignmentOperator::Set, value: Some("v".into()) })
.collect(),
            otherwise: vec![],
        }
    }

    #[test]
    fn duplicate_ids_in_a_file_are_refused_ignoring_case() {
        assert!(export(&[rule("a", &["activity_name"]), rule("A", &["activity_name"])]).unwrap_err().contains("more than once"));
    }

    #[test]
    fn collision_policies() {
        let existing = vec![rule("a", &["activity_name"]), rule("b", &["activity_name"])];
        let incoming = vec![rule("A", &["calendar_id"]), rule("c", &["calendar_id"])];
        let err = plan(&existing, incoming.clone(), Collision::Refuse).unwrap_err();
        assert!(err.contains('A'));
        let p = plan(&existing, incoming.clone(), Collision::Replace).unwrap();
        assert_eq!(p[0].action, Action::Replace);
        assert_eq!(p[1].action, Action::Add);
        let p = plan(&existing, incoming.clone(), Collision::Skip).unwrap();
        assert_eq!(p[0].action, Action::Skip);
        let p = plan(&existing, incoming, Collision::Rename).unwrap();
        assert_eq!(p[0].action, Action::Renamed("A".into()));
        assert_eq!(p[0].rule.id, "A-2");
        assert_eq!(p[1].rule.id, "c");
    }

    #[test]
    fn rename_avoids_ids_used_by_the_project_and_the_file() {
        let existing = vec![rule("a", &["activity_name"]), rule("a-2", &["activity_name"])];
        let incoming = vec![rule("a", &["calendar_id"]), rule("a-3", &["calendar_id"])];
        let p = plan(&existing, incoming, Collision::Rename).unwrap();
        assert_eq!(p[0].rule.id, "a-4");
        assert_eq!(p[1].rule.id, "a-3");
        let long = "x".repeat(40);
        let p = plan(&[rule(&long, &["activity_name"])], vec![rule(&long, &["calendar_id"])], Collision::Rename).unwrap();
        assert_eq!(p[0].rule.id.len(), 40);
        assert!(p[0].rule.id.ends_with("-2"));
    }

    #[test]
    fn nothing_to_change_is_refused() {
        let existing = vec![rule("a", &["activity_name"])];
        assert!(plan(&existing, vec![rule("a", &["calendar_id"])], Collision::Skip).unwrap_err().contains("nothing would change"));
    }
}
