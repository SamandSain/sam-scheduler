//! SAM's Global Change expressions: the value of an `expression` assignment.
//!
//! This is SAM's own specification. The function names SubString, LeftString, RightString and
//! DayOfWeek come from the 22.12 release help (global_change_functions.htm), which names them
//! and gives only a one-line description of each; everything else here (operators, weekday
//! numbering, blank-value and date arithmetic rules) is SAM's and is not claimed to match the expected result.
//!
//! Grammar (lowest precedence first): `a || b` text concatenation; `a + b`, `a - b`;
//! `a * b`, `a / b`; unary minus; a field reference `[field]`, a text literal `"text"`, a
//! decimal number, `(expr)` or a function call. Numbers are exact decimals with at most six
//! decimals; a result that is not exact refuses instead of rounding.
use crate::global_change::Field;
use chrono::{Datelike, Duration, NaiveDateTime, Timelike};

pub const MAX_LENGTH: usize = 1024;
pub const MAX_NODES: usize = 64;
pub const MAX_DEPTH: usize = 16;
const SCALE: i128 = 1_000_000;
const DATE_FORMAT: &str = "%Y-%m-%d %H:%M";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function { SubString, LeftString, RightString, DayOfWeek }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arithmetic { Add, Subtract, Multiply, Divide }

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Text(String),
    Number(i128),
    Field(Field),
    Negate(Box<Node>),
    Concat(Box<Node>, Box<Node>),
    Arithmetic(Arithmetic, Box<Node>, Box<Node>),
    Call(Function, Vec<Node>),
}

/// A typed value. Blank is a field with no value (no code, no Text row, no date).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Blank,
    Text(String),
    /// Micro-units: 1.5 is 1_500_000.
    Number(i128),
    Date(NaiveDateTime),
}

#[derive(Clone, Debug, PartialEq)]
enum Token { Field(String), Text(String), Number(i128), Name(String), Concat, Plus, Minus, Star, Slash, Open, Close, Comma }

fn lex(text: &str) -> Result<Vec<Token>, String> {
    if text.len() > MAX_LENGTH || text.chars().any(char::is_control) {
        return Err(format!("Expressions take at most {MAX_LENGTH} bytes without control characters"));
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' => i += 1,
            '[' | '"' => {
                let close = if c == '[' { ']' } else { '"' };
                let end = chars[i + 1..].iter().position(|x| *x == close).ok_or_else(|| format!("Missing closing {close} in expression"))? + i + 1;
                let body: String = chars[i + 1..end].iter().collect();
                out.push(if c == '[' { Token::Field(body) } else { Token::Text(body) });
                i = end + 1;
            }
            '|' if chars.get(i + 1) == Some(&'|') => { out.push(Token::Concat); i += 2; }
            '+' => { out.push(Token::Plus); i += 1; }
            '-' => { out.push(Token::Minus); i += 1; }
            '*' => { out.push(Token::Star); i += 1; }
            '/' => { out.push(Token::Slash); i += 1; }
            '(' => { out.push(Token::Open); i += 1; }
            ')' => { out.push(Token::Close); i += 1; }
            ',' => { out.push(Token::Comma); i += 1; }
            d if d.is_ascii_digit() => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') { i += 1; }
                let word: String = chars[start..i].iter().collect();
                out.push(Token::Number(parse_number(&word)?));
            }
            a if a.is_ascii_alphabetic() => {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphanumeric() { i += 1; }
                out.push(Token::Name(chars[start..i].iter().collect()));
            }
            other => return Err(format!("Unexpected character {other:?} in expression")),
        }
    }
    Ok(out)
}

/// Exact decimal with at most six decimals and at most 12 whole digits, in micro-units.
pub fn parse_number(text: &str) -> Result<i128, String> {
    let bad = || format!("Number {:?} must be a decimal with at most six decimals and twelve whole digits", text.chars().take(32).collect::<String>());
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() || whole.len() > 12 || fraction.len() > 6 || text.ends_with('.') || !whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 6 { padded.push('0'); }
    Ok(whole.parse::<i128>().map_err(|_| bad())? * SCALE + padded.parse::<i128>().map_err(|_| bad())?)
}

pub fn format_number(n: i128) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let n = n.abs();
    let (whole, fraction) = (n / SCALE, n % SCALE);
    if fraction == 0 {
        return format!("{sign}{whole}");
    }
    let fraction = format!("{fraction:06}");
    format!("{sign}{whole}.{}", fraction.trim_end_matches('0'))
}

pub fn parse_date(text: &str) -> Result<NaiveDateTime, String> {
    let d = NaiveDateTime::parse_from_str(text, DATE_FORMAT).map_err(|_| format!("Invalid date {text:?}; use YYYY-MM-DD HH:MM"))?;
    check_date(d)?;
    if d.format(DATE_FORMAT).to_string() != text {
        return Err(format!("Invalid date {text:?}; use YYYY-MM-DD HH:MM"));
    }
    Ok(d)
}

pub fn format_date(d: NaiveDateTime) -> String {
    d.format(DATE_FORMAT).to_string()
}

fn check_date(d: NaiveDateTime) -> Result<(), String> {
    if d.minute() != 0 || !(1900..=2200).contains(&d.year()) {
        return Err("Dates must be whole-hour minute dates (YYYY-MM-DD HH:MM) in years 1900..2200".into());
    }
    Ok(())
}

struct Parser { tokens: Vec<Token>, at: usize, nodes: usize }

impl Parser {
    fn peek(&self) -> Option<&Token> { self.tokens.get(self.at) }
    fn take(&mut self) -> Option<Token> { let t = self.tokens.get(self.at).cloned(); self.at += 1; t }
    fn node(&mut self) -> Result<(), String> {
        self.nodes += 1;
        if self.nodes > MAX_NODES { return Err(format!("An expression takes at most {MAX_NODES} elements")); }
        Ok(())
    }
    fn concat(&mut self, depth: usize) -> Result<Node, String> {
        let mut left = self.sum(depth)?;
        while self.peek() == Some(&Token::Concat) {
            self.take();
            let right = self.sum(depth)?;
            self.node()?;
            left = Node::Concat(Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn sum(&mut self, depth: usize) -> Result<Node, String> {
        let mut left = self.product(depth)?;
        while let Some(op) = match self.peek() { Some(Token::Plus) => Some(Arithmetic::Add), Some(Token::Minus) => Some(Arithmetic::Subtract), _ => None } {
            self.take();
            let right = self.product(depth)?;
            self.node()?;
            left = Node::Arithmetic(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn product(&mut self, depth: usize) -> Result<Node, String> {
        let mut left = self.unary(depth)?;
        while let Some(op) = match self.peek() { Some(Token::Star) => Some(Arithmetic::Multiply), Some(Token::Slash) => Some(Arithmetic::Divide), _ => None } {
            self.take();
            let right = self.unary(depth)?;
            self.node()?;
            left = Node::Arithmetic(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn unary(&mut self, depth: usize) -> Result<Node, String> {
        if depth > MAX_DEPTH { return Err(format!("An expression nests at most {MAX_DEPTH} levels")); }
        self.node()?;
        match self.take() {
            Some(Token::Minus) => Ok(Node::Negate(Box::new(self.unary(depth + 1)?))),
            Some(Token::Text(t)) => Ok(Node::Text(t)),
            Some(Token::Number(n)) => Ok(Node::Number(n)),
            Some(Token::Field(name)) => Ok(Node::Field(Field::parse(&name)?)),
            Some(Token::Open) => {
                let inner = self.concat(depth + 1)?;
                match self.take() { Some(Token::Close) => Ok(inner), _ => Err("Missing ) in expression".into()) }
            }
            Some(Token::Name(name)) => {
                let (function, arity) = match name.to_ascii_lowercase().as_str() {
                    "substring" => (Function::SubString, 3),
                    "leftstring" => (Function::LeftString, 2),
                    "rightstring" => (Function::RightString, 2),
                    "dayofweek" => (Function::DayOfWeek, 1),
                    _ => return Err(format!("Unknown function {name}; use SubString, LeftString, RightString or DayOfWeek")),
                };
                if self.take() != Some(Token::Open) { return Err(format!("{name} needs ( after it")); }
                let mut args = vec![self.concat(depth + 1)?];
                while self.peek() == Some(&Token::Comma) {
                    self.take();
                    args.push(self.concat(depth + 1)?);
                }
                if self.take() != Some(Token::Close) { return Err(format!("Missing ) after the arguments of {name}")); }
                if args.len() != arity { return Err(format!("{name} takes {arity} arguments, not {}", args.len())); }
                Ok(Node::Call(function, args))
            }
            _ => Err("Expression is incomplete or has a misplaced operator".into()),
        }
    }
}

/// Parse an expression. Checks syntax, function arity and that every `[field]` is a field SAM
/// knows; it does not check that a named code, Text field or value exists in a project.
pub fn parse(text: &str) -> Result<Node, String> {
    let mut parser = Parser { tokens: lex(text)?, at: 0, nodes: 0 };
    let node = parser.concat(0)?;
    if parser.at < parser.tokens.len() {
        return Err("Unexpected text after the end of the expression".into());
    }
    Ok(node)
}

/// Every field an expression reads, in order of appearance.
pub fn reads(node: &Node, out: &mut Vec<Field>) {
    match node {
        Node::Field(f) => out.push(f.clone()),
        Node::Negate(n) => reads(n, out),
        Node::Concat(a, b) | Node::Arithmetic(_, a, b) => { reads(a, out); reads(b, out); }
        Node::Call(_, args) => args.iter().for_each(|a| reads(a, out)),
        Node::Text(_) | Node::Number(_) => {}
    }
}

fn text_of(v: &Value) -> String {
    match v {
        Value::Blank => String::new(),
        Value::Text(t) => t.clone(),
        Value::Number(n) => format_number(*n),
        Value::Date(d) => format_date(*d),
    }
}

fn number(v: &Value, what: &str) -> Result<i128, String> {
    match v {
        Value::Number(n) => Ok(*n),
        Value::Blank => Err(format!("{what} is blank; arithmetic does not accept blank values")),
        _ => Err(format!("{what} is not a number")),
    }
}

fn count(v: &Value, what: &str) -> Result<usize, String> {
    let n = number(v, what)?;
    if n < 0 || n % SCALE != 0 || n / SCALE > 100_000 {
        return Err(format!("{what} must be a whole number from 0 to 100000"));
    }
    Ok((n / SCALE) as usize)
}

fn date_plus_days(d: NaiveDateTime, days: i128, sign: i128) -> Result<NaiveDateTime, String> {
    let seconds = days.checked_mul(86_400).ok_or("Date arithmetic is out of range")?;
    if seconds % SCALE != 0 {
        return Err("Date arithmetic must add a whole number of seconds".into());
    }
    let seconds = i64::try_from(seconds / SCALE * sign).map_err(|_| "Date arithmetic is out of range".to_string())?;
    let result = d.checked_add_signed(Duration::try_seconds(seconds).ok_or("Date arithmetic is out of range")?).ok_or("Date arithmetic is out of range")?;
    check_date(result)?;
    Ok(result)
}

/// SAM's weekday numbering: Monday is 1 and Sunday is 7. The standard help names DayOfWeek but not
pub fn weekday_number(d: NaiveDateTime) -> i128 {
    i128::from(d.weekday().number_from_monday())
}

/// Evaluate an expression. `read` returns the activity's starting value of a field.
pub fn eval(node: &Node, read: &dyn Fn(&Field) -> Result<Value, String>) -> Result<Value, String> {
    Ok(match node {
        Node::Text(t) => Value::Text(t.clone()),
        Node::Number(n) => Value::Number(*n),
        Node::Field(f) => read(f)?,
        Node::Negate(n) => Value::Number(-number(&eval(n, read)?, "The value after -")?),
        Node::Concat(a, b) => Value::Text(text_of(&eval(a, read)?) + &text_of(&eval(b, read)?)),
        Node::Arithmetic(op, a, b) => {
            let (left, right) = (eval(a, read)?, eval(b, read)?);
            match (op, &left, &right) {
                (Arithmetic::Add, Value::Date(d), r) => Value::Date(date_plus_days(*d, number(r, "The days added to a date")?, 1)?),
                (Arithmetic::Subtract, Value::Date(d), Value::Date(e)) => {
                    let seconds = i128::from((*d - *e).num_seconds());
                    let micro = seconds * SCALE;
                    if micro % 86_400 != 0 {
                        return Err("The difference of the two dates is not an exact decimal number of days".into());
                    }
                    Value::Number(micro / 86_400)
                }
                (Arithmetic::Subtract, Value::Date(d), r) => Value::Date(date_plus_days(*d, number(r, "The days taken from a date")?, -1)?),
                (_, l, r) => {
                    let (l, r) = (number(l, "The left value")?, number(r, "The right value")?);
                    Value::Number(match op {
                        Arithmetic::Add => l.checked_add(r),
                        Arithmetic::Subtract => l.checked_sub(r),
                        Arithmetic::Multiply => {
                            let product = l.checked_mul(r).ok_or("Arithmetic is out of range")?;
                            if product % SCALE != 0 { return Err("The product is not an exact decimal with six decimals".into()); }
                            Some(product / SCALE)
                        }
                        Arithmetic::Divide => {
                            if r == 0 { return Err("Division by zero".into()); }
                            let top = l.checked_mul(SCALE).ok_or("Arithmetic is out of range")?;
                            if top % r != 0 { return Err("The quotient is not an exact decimal with six decimals".into()); }
                            Some(top / r)
                        }
                    }.ok_or("Arithmetic is out of range")?)
                }
            }
        }
        Node::Call(function, args) => {
            let values = args.iter().map(|a| eval(a, read)).collect::<Result<Vec<_>, _>>()?;
            match function {
                Function::DayOfWeek => match &values[0] {
                    Value::Date(d) => Value::Number(weekday_number(*d) * SCALE),
                    Value::Blank => return Err("DayOfWeek of a blank date".into()),
                    _ => return Err("DayOfWeek takes a date".into()),
                },
                Function::LeftString => {
                    let (text, n) = (text_of(&values[0]), count(&values[1], "LeftString count")?);
                    Value::Text(text.chars().take(n).collect())
                }
                Function::RightString => {
                    let (text, n) = (text_of(&values[0]), count(&values[1], "RightString count")?);
                    let length = text.chars().count();
                    Value::Text(text.chars().skip(length.saturating_sub(n)).collect())
                }
                Function::SubString => {
                    let (text, start, n) = (text_of(&values[0]), count(&values[1], "SubString position")?, count(&values[2], "SubString length")?);
                    if start == 0 { return Err("SubString positions start at 1".into()); }
                    Value::Text(text.chars().skip(start - 1).take(n).collect())
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(text: &str) -> Result<Value, String> {
        eval(&parse(text)?, &|f| match f {
            Field::ActivityName => Ok(Value::Text("Pour slab".into())),
            Field::OriginalDurationHours => Ok(Value::Number(8 * SCALE)),
            _ => Ok(Value::Blank),
        })
    }
    #[test]
    fn numbers_text_and_functions() {
        assert_eq!(run("[original_duration_hours] * 1.5 + 2").unwrap(), Value::Number(14 * SCALE));
        assert_eq!(run("LeftString([activity_name], 4) || \"-\" || RightString([activity_name], 4)").unwrap(), Value::Text("Pour-slab".into()));
        assert_eq!(run("SubString([activity_name], 6, 99)").unwrap(), Value::Text("slab".into()));
        assert_eq!(run("1 / 3").is_err(), true);
        assert_eq!(run("DayOfWeek(1)").is_err(), true);
        assert_eq!(run("\"a\" || [text_field:X]").unwrap(), Value::Text("a".into()));
        assert!(run("[text_field:X] + 1").is_err());
        assert!(parse("Nope(1)").is_err());
    }
    #[test]
    fn dates() {
        assert_eq!(weekday_number(parse_date("2027-01-04 08:00").unwrap()), 1);
        let d = parse_date("2027-01-04 08:00").unwrap();
        assert_eq!(format_date(date_plus_days(d, 7 * SCALE, 1).unwrap()), "2027-01-11 08:00");
        assert!(date_plus_days(d, SCALE / 2 + 1, 1).is_err());
    }
}
