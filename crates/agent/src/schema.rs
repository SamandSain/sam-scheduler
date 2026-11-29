//! JSON Schema for operation requests: small builders, and a validator for the subset the registry uses.
//!
//! Schemas are written by hand (no schema crate: the dependency lists change only through a dependency bundle), and
//! every request is checked against its operation's schema before the operation sees it, so a schema can never say
//! less than the operation accepts. The typed parse that follows (serde, unknown fields refused) is the second check.
//!
//! Supported keywords: type (one name or a list), properties, required, additionalProperties (true or false),
//! items, minItems, maxItems, enum, minimum, maximum, minLength, description, default, examples.
use serde_json::{Map, Value, json};

/// An object with exactly these properties (unknown properties are refused).
pub fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// An object that may also carry properties the schema does not list (the typed parse checks those).
pub fn open_object(properties: Value, required: &[&str], description: &str) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "description": description})
}

pub fn string(description: &str) -> Value {
    json!({"type": "string", "minLength": 1, "description": description})
}

pub fn integer(description: &str) -> Value {
    json!({"type": "integer", "description": description})
}

pub fn bounded_integer(description: &str, minimum: i64, maximum: i64) -> Value {
    json!({"type": "integer", "minimum": minimum, "maximum": maximum, "description": description})
}

pub fn number(description: &str) -> Value {
    json!({"type": "number", "description": description})
}

pub fn boolean(description: &str) -> Value {
    json!({"type": "boolean", "description": description})
}

pub fn one_of(values: &[&str], description: &str) -> Value {
    json!({"type": "string", "enum": values, "description": description})
}

pub fn array(items: Value, description: &str) -> Value {
    json!({"type": "array", "items": items, "description": description})
}

pub fn bounded_array(items: Value, min: usize, max: usize, description: &str) -> Value {
    json!({"type": "array", "items": items, "minItems": min, "maxItems": max, "description": description})
}

/// Adds properties (and their required names) to an object schema; an operation's own property of the same name wins.
pub(crate) fn extend(schema: &mut Value, properties: &[(&str, Value)], required: &[&str]) {
    let Some(object) = schema.as_object_mut() else { return };
    let listed = object.entry("properties").or_insert_with(|| Value::Object(Map::new()));
    if let Some(listed) = listed.as_object_mut() {
        for (name, property) in properties {
            listed.entry(name.to_string()).or_insert_with(|| property.clone());
        }
    }
    let names = object.entry("required").or_insert_with(|| Value::Array(vec![]));
    if let Some(names) = names.as_array_mut() {
        for name in required {
            if !names.iter().any(|n| n == name) {
                names.push(Value::String((*name).to_owned()));
            }
        }
    }
}

/// Adds fields to an example request; the operation's own fields win.
pub(crate) fn extend_example(example: &mut Value, fields: &[(&str, Value)]) {
    if let Some(object) = example.as_object_mut() {
        for (name, value) in fields {
            object.entry(name.to_string()).or_insert_with(|| value.clone());
        }
    }
}

/// Checks `value` against `schema`; the error names the first place that does not match.
pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    check(schema, value, "request")
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn type_matches(expected: &str, value: &Value) -> bool {
    let actual = type_name(value);
    expected == actual || (expected == "number" && actual == "integer")
}

fn check(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let Some(schema) = schema.as_object() else { return Ok(()) };
    match schema.get("type") {
        Some(Value::String(expected)) if !type_matches(expected, value) => {
            return Err(format!("{at} must be {} (found {})", article(expected), type_name(value)));
        }
        Some(Value::Array(expected)) if !expected.iter().filter_map(Value::as_str).any(|t| type_matches(t, value)) => {
            let names: Vec<_> = expected.iter().filter_map(Value::as_str).collect();
            return Err(format!("{at} must be one of the types {} (found {})", names.join(", "), type_name(value)));
        }
        _ => {}
    }
    if let Some(Value::Array(allowed)) = schema.get("enum") {
        if !allowed.contains(value) {
            let shown: Vec<_> = allowed.iter().map(Value::to_string).collect();
            return Err(format!("{at} must be one of {}", shown.join(", ")));
        }
    }
    match value {
        Value::Object(fields) => {
            let properties = schema.get("properties").and_then(Value::as_object);
            if let Some(Value::Array(required)) = schema.get("required") {
                for name in required.iter().filter_map(Value::as_str) {
                    // r19: a required field that the schema types as nullable (calendars.global_change's `calendar`, null deletes) is
                    // present when it is null; every other null still counts as missing.
                    let nullable = properties.and_then(|p| p.get(name)).and_then(|p| p.get("type")).is_some_and(|t| match t {
                        Value::Array(types) => types.iter().any(|x| x.as_str() == Some("null")),
                        other => other.as_str() == Some("null"),
                    });
                    if fields.get(name).is_none_or(|v| v.is_null() && !nullable) {
                        return Err(format!("{at} needs {name}"));
                    }
                }
            }
            for (name, field) in fields {
                match properties.and_then(|p| p.get(name)) {
                    Some(property) => check(property, field, &format!("{at}.{name}"))?,
                    None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => {
                        let known: Vec<_> = properties.map(|p| p.keys().map(String::as_str).collect()).unwrap_or_default();
                        return Err(format!("{at} has an unknown field {name}; the fields are {}", known.join(", ")));
                    }
                    None => {}
                }
            }
        }
        Value::Array(items) => {
            if let Some(min) = schema.get("minItems").and_then(Value::as_u64) {
                if (items.len() as u64) < min {
                    return Err(format!("{at} needs at least {min} item(s)"));
                }
            }
            if let Some(max) = schema.get("maxItems").and_then(Value::as_u64) {
                if items.len() as u64 > max {
                    return Err(format!("{at} takes at most {max} items"));
                }
            }
            if let Some(item) = schema.get("items") {
                for (index, element) in items.iter().enumerate() {
                    check(item, element, &format!("{at}[{index}]"))?;
                }
            }
        }
        Value::Number(n) => {
            if let (Some(min), Some(v)) = (schema.get("minimum").and_then(Value::as_f64), n.as_f64()) {
                if v < min {
                    return Err(format!("{at} must be at least {min}"));
                }
            }
            if let (Some(max), Some(v)) = (schema.get("maximum").and_then(Value::as_f64), n.as_f64()) {
                if v > max {
                    return Err(format!("{at} must be at most {max}"));
                }
            }
        }
        Value::String(text) => {
            if let Some(min) = schema.get("minLength").and_then(Value::as_u64) {
                if (text.chars().count() as u64) < min {
                    return Err(format!("{at} must not be empty"));
                }
            }
        }
        Value::Null | Value::Bool(_) => {}
    }
    Ok(())
}

fn article(name: &str) -> String {
    match name {
        "integer" | "array" | "object" => format!("an {name}"),
        _ => format!("a {name}"),
    }
}

/// Words that never appear as a request field: sign-in happens once in a console, and agents use only the saved,
/// encrypted session.
pub(crate) fn secret_field(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("password") || name.contains("secret") || name.contains("credential")
        || name == "token" || (name.ends_with("_token") && name != "preview_token") || name == "api_key"
}

/// The first field anywhere in `value` whose name is a secret's.
pub(crate) fn find_secret(value: &Value) -> Option<String> {
    match value {
        Value::Object(fields) => fields.iter().find_map(|(name, field)| {
            if secret_field(name) { Some(name.clone()) } else { find_secret(field) }
        }),
        Value::Array(items) => items.iter().find_map(find_secret),
        _ => None,
    }
}

/// The first property name anywhere in a schema that is a secret's.
pub(crate) fn schema_secret(schema: &Value) -> Option<String> {
    let object = schema.as_object()?;
    if let Some(properties) = object.get("properties").and_then(Value::as_object) {
        for (name, property) in properties {
            if secret_field(name) {
                return Some(name.clone());
            }
            if let Some(found) = schema_secret(property) {
                return Some(found);
            }
        }
    }
    object.get("items").and_then(schema_secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_validator_names_the_first_mismatch() {
        let schema = object(json!({"project": string("ID"), "limit": bounded_integer("rows", 1, 10),
            "ids": bounded_array(string("ID"), 1, 3, "IDs")}), &["project"]);
        assert!(validate(&schema, &json!({"project": "P"})).is_ok());
        assert_eq!(validate(&schema, &json!({})).unwrap_err(), "request needs project");
        assert!(validate(&schema, &json!({"project": "P", "other": 1})).unwrap_err().contains("unknown field other"));
        assert!(validate(&schema, &json!({"project": "P", "limit": 11})).unwrap_err().contains("at most 10"));
        assert!(validate(&schema, &json!({"project": "P", "ids": []})).unwrap_err().contains("at least 1"));
        assert!(validate(&schema, &json!({"project": 3})).unwrap_err().contains("must be a string"));
    }

    #[test]
    fn secrets_are_found_at_any_depth() {
        assert_eq!(find_secret(&json!({"a": [{"Password": "x"}]})), Some("Password".into()));
        assert_eq!(find_secret(&json!({"session_token": "x"})), Some("session_token".into()));
        assert_eq!(find_secret(&json!({"preview_token": "x", "name": "y"})), None);
    }
}
