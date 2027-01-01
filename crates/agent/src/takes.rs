//! What a change takes: its fields, of what kind, and which of them may be left out.
//!
//! Nothing of it is written by hand. The change's own reader (serde, unknown fields refused) is given a field nobody has and values of the
//! wrong kind, and its refusals name what it does take. So these words cannot say something else than the program reads, and a new field of a
//! command is named the day it is added. An agent finds them in the operation's description and beside every refusal, before it has to guess.
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

/// Reads a value and says why it is refused; None when it is taken.
type Reader<'a> = &'a dyn Fn(Value) -> Option<String>;

/// A field, and a choice, that no command has.
const NOBODYS: &str = "?";
/// Objects inside objects are followed this far; what lies deeper is said as "{...}". Lists in lists go a little further.
const DEEPEST: usize = 3;
const DEEPEST_LIST: usize = 6;

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Text,
    Number,
    YesNo,
    OneOf(Vec<String>),
    /// A list, and how many it always holds when that is fixed.
    List(Box<Kind>, Option<usize>),
    /// Fields by name; the last value is whether the field may be left out.
    Object(Vec<(String, Kind, bool)>),
    /// An object whose other fields depend on this one.
    Chosen(String, Vec<String>),
    /// An object whose names are free, or one that lies too deep to be told here.
    Open,
    Any,
}

/// The names between backquotes after "expected": "unknown field `?`, expected one of `a`, `b`".
fn expected(refusal: &str, what: &str) -> Option<Vec<String>> {
    let rest = refusal.strip_prefix(what)?;
    Some(rest.split('`').skip(1).step_by(2).map(str::to_owned).collect())
}

fn missing(refusal: &str) -> Option<&str> { refusal.strip_prefix("missing field `")?.split('`').next() }

fn kind(read: Reader<'_>, depth: usize) -> Kind {
    let Some(refusal) = read(json!({NOBODYS: null})) else { return Kind::Any };
    refused_kind(read, &refusal, depth).unwrap_or_else(|| offered_kind(read))
}

/// A reader of its own words ("hours, to the minute") does not say what it is of: it is offered one value of every kind.
fn offered_kind(read: Reader<'_>) -> Kind {
    let takes = |value: Value| read(value).is_none_or(|no| missing(&no).is_some());
    if takes(json!(8)) { Kind::Number } else if takes(json!("x")) { Kind::Text } else if takes(json!(true)) { Kind::YesNo } else if takes(json!({})) { Kind::Open }
    else if takes(json!([])) { Kind::List(Box::new(Kind::Any), None) } else { Kind::Any }
}

/// The kind as the refusal of an object with a field nobody has tells it.
fn refused_kind(read: Reader<'_>, refusal: &str, depth: usize) -> Option<Kind> {
    if let Some(names) = expected(refusal, "unknown field `?`") {
        return Some(if depth >= DEEPEST { Kind::Open } else { Kind::Object(fields(read, names, depth)) });
    }
    if let Some(names) = expected(refusal, "unknown variant `?`") { return Some(Kind::OneOf(names)); }
    if let Some(name) = missing(refusal) {
        let choices = read(json!({name: NOBODYS})).and_then(|no| expected(&no, "unknown variant `?`"))?;
        return Some(Kind::Chosen(name.to_owned(), choices));
    }
    let wanted = refusal.strip_prefix("invalid type: map, expected ")?;
    let fixed = wanted.strip_prefix("an array of length ").or_else(|| wanted.strip_prefix("a tuple of size ")).and_then(|n| n.parse().ok());
    match wanted {
        "a boolean" => Some(Kind::YesNo),
        "a string" | "string" | "str" => Some(Kind::Text),
        "f64" | "f32" | "i64" | "i32" | "i16" | "i8" | "u64" | "u32" | "u16" | "u8" | "usize" | "isize" => Some(Kind::Number),
        _ if fixed.is_some() || wanted == "a sequence" => Some(if depth >= DEEPEST_LIST { Kind::List(Box::new(Kind::Any), fixed) } else {
            Kind::List(Box::new(kind(&|value| read(json!([value])), depth + 1)), fixed)
        }),
        _ => None,
    }
}

/// The kind of every named field, and which may be left out: the reader is given nothing, then each time the field it misses.
fn fields(read: Reader<'_>, names: Vec<String>, depth: usize) -> Vec<(String, Kind, bool)> {
    // A field was taken when the reader goes on to miss one beside it.
    let of = |name: &str| kind(&|value| read(json!({name: value})).filter(|no| missing(no).is_none_or(|other| !names.iter().any(|n| n == other))), depth + 1);
    let mut all: Vec<_> = names.iter().map(|name| (name.clone(), of(name), false)).collect();
    let (mut given, mut taken) = (Map::new(), false);
    while given.len() <= all.len() {
        let Some(refusal) = read(Value::Object(given.clone())) else { taken = true; break };
        let Some((name, of, _)) = missing(&refusal).and_then(|name| all.iter().find(|(n, ..)| n == name)) else { break };
        if given.insert(name.clone(), sample(of)).is_some() { break; }
    }
    // Only a reader that took the rest has told which ones it can do without.
    if taken { for (name, _, spare) in &mut all { *spare = !given.contains_key(name); } }
    // What must be there stands first.
    all.sort_by_key(|(_, _, spare)| *spare);
    all
}

fn sample(of: &Kind) -> Value {
    match of {
        Kind::Text => json!("x"),
        Kind::Number => json!(1),
        Kind::YesNo => json!(false),
        Kind::OneOf(names) => json!(names.first()),
        Kind::List(inner, Some(n)) => Value::Array(vec![sample(inner); *n]),
        Kind::List(_, None) => json!([]),
        Kind::Object(fields) => Value::Object(fields.iter().filter(|(_, _, spare)| !spare).map(|(name, of, _)| (name.clone(), sample(of))).collect()),
        Kind::Chosen(name, choices) => json!({name.as_str(): choices.first()}),
        Kind::Open => json!({}),
        Kind::Any => Value::Null,
    }
}

fn said(of: &Kind) -> String {
    match of {
        Kind::Text => "text".into(),
        Kind::Number => "number".into(),
        Kind::YesNo => "true|false".into(),
        Kind::OneOf(names) => names.join("|"),
        Kind::List(inner, Some(n)) if *n <= 3 => format!("[{}]", vec![said(inner); *n].join(", ")),
        Kind::List(inner, _) => format!("[{}, ...]", said(inner)),
        Kind::Object(fields) if fields.is_empty() => "{}".into(),
        Kind::Object(fields) => format!("{{{}}}", fields.iter().map(|(name, of, spare)| format!("{name}{}: {}", if *spare { "?" } else { "" }, said(of))).collect::<Vec<_>>().join(", ")),
        Kind::Chosen(name, choices) => format!("{{{name}: {}, and what that one takes}}", choices.join("|")),
        Kind::Open => "{...}".into(),
        Kind::Any => "any".into(),
    }
}

/// What one command takes, as `add_wbs {id: text, name: text, parent?: text}`. None for a command this reader does not have.
fn command(read: Reader<'_>, name: &str) -> Option<String> {
    let with = |value: Value| {
        let mut change = value.as_object().cloned().unwrap_or_default();
        change.insert("command".into(), json!(name));
        read(Value::Object(change))
    };
    match kind(&with, 0) {
        Kind::Object(fields) => Some(format!("{name} {}", said(&Kind::Object(fields.into_iter().filter(|(field, ..)| field != "command").collect())))),
        // "unknown variant" is a command nobody has; one without fields of its own takes its bare name.
        _ => with(json!({})).is_none().then(|| format!("{name} {{}}")),
    }
}

fn reader<T: DeserializeOwned>(value: Value) -> Option<String> { serde_json::from_value::<T>(value).err().map(|e| e.to_string()) }

/// One change of a family's request: the request with nothing but this change.
fn one_change<T: DeserializeOwned>(change: Value) -> Option<String> { reader::<T>(json!({"expected_revision": 1, "changes": [change]})) }

fn beside(read: Reader<'_>, change: &Value) -> String {
    change.get("command").and_then(Value::as_str).and_then(|name| command(read, name)).map_or_else(String::new, |takes| format!(". It is: {takes}"))
}

/// What stands beside the refusal of a change of type `T`: ". It is: add_wbs {...}", or nothing when there is no such command.
pub(crate) fn instead<T: DeserializeOwned>(change: &Value) -> String { beside(&reader::<T>, change) }

/// The same for a whole request with `changes`: the first change that is refused, by its place, and what it takes.
pub(crate) fn instead_in<T: DeserializeOwned>(request: &Value) -> Option<String> {
    let changes = request.get("changes")?.as_array()?;
    let (index, change, refusal) = changes.iter().enumerate().find_map(|(index, change)| one_change::<T>(change.clone()).map(|refusal| (index, change, refusal)))?;
    Some(format!("changes[{index}]: {refusal}{}", beside(&one_change::<T>, change)))
}

/// Every command of a family's request with what it takes, for the operation's description.
pub(crate) fn commands<T: DeserializeOwned>() -> String { commands_with::<T>("") }

/// Those whose name holds `part`: a family that shares another one's reader names only its own, so that the tool list stays short.
pub(crate) fn commands_with<T: DeserializeOwned>(part: &str) -> String {
    let names = one_change::<T>(json!({"command": NOBODYS})).and_then(|no| expected(&no, "unknown variant `?`")).unwrap_or_default();
    names.iter().filter(|name| name.contains(part)).filter_map(|name| command(&one_change::<T>, name)).collect::<Vec<_>>().join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_calendar_is_named_with_all_its_fields() {
        let all = commands::<sam_commands::calendars::Request>();
        println!("{all}");
        let add = all.split(" | ").find(|c| c.starts_with("add_calendar ")).expect("add_calendar is there");
        for field in ["calendar: {id: text", "working_weekdays: [number, ...]", "work_intervals: [[text, text], ...]", "hours_per_day: number", "calendar_type?: global", "personal?: true|false", "exceptions: [any, ...]"] {
            assert!(add.contains(field), "{field} in {add}");
        }
        assert!(all.contains("copy_calendar {source_id: text, new_id: text}"), "{all}");
    }

    #[test]
    fn a_refused_change_says_which_one_and_what_it_takes() {
        let request = json!({"expected_revision": 1, "changes": [{"command": "delete_calendar", "id": "A"}, {"command": "copy_calendar", "from": "A"}]});
        let told = instead_in::<sam_commands::calendars::Request>(&request).unwrap();
        println!("{told}");
        assert!(told.contains("copy_calendar {source_id: text, new_id: text}") || told.starts_with("changes[0]"), "{told}");
        assert_eq!(instead::<sam_commands::Command>(&json!({"command": "no_such_command"})), "");
        assert!(instead::<sam_commands::Command>(&json!({"command": "add_relationship"})).contains("predecessor: text"));
    }

    /// Every command of the program can be asked, and none of the answers grows without end.
    #[test]
    fn every_command_says_what_it_takes() {
        let names = reader::<sam_commands::Command>(json!({"command": NOBODYS})).and_then(|no| expected(&no, "unknown variant `?`")).unwrap();
        assert!(names.len() > 100, "{}", names.len());
        let mut longest = (0, String::new());
        for name in &names {
            let takes = command(&reader::<sam_commands::Command>, name).unwrap_or_else(|| panic!("{name} says nothing"));
            if takes.len() > longest.0 { longest = (takes.len(), takes); }
        }
        println!("{} commands, the longest {}: {}", names.len(), longest.0, longest.1);
        assert!(longest.0 < 6000);
    }
}
