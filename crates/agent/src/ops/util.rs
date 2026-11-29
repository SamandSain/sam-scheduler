//! Small helpers the operations share.
use crate::error::{AgentError, Code};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// Rows a list returns when the request names no limit, and the most it may ask for.
pub(crate) const DEFAULT_LIMIT: usize = 200;
pub(crate) const MAX_LIMIT: usize = 1000;

/// The operation's own request fields as its typed request (unknown fields refused by the type).
pub(crate) fn parse<T: DeserializeOwned>(request: &Value) -> Result<T, AgentError> {
    serde_json::from_value(request.clone()).map_err(|e| AgentError::invalid(e.to_string()))
}

pub(crate) fn to_json(value: &impl serde::Serialize) -> Result<Value, AgentError> {
    serde_json::to_value(value).map_err(|e| AgentError::new(Code::Internal, e.to_string()))
}

/// One page of `rows`: `offset` rows skipped, at most `limit` (default DEFAULT_LIMIT, at most MAX_LIMIT) kept.
pub(crate) fn page<T>(rows: Vec<T>, offset: usize, limit: Option<usize>) -> (usize, Vec<T>) {
    let total = rows.len();
    let limit = limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
    (total, rows.into_iter().skip(offset).take(limit).collect())
}

/// Keeps only the named top-level fields of each row (and always `keep`).
pub(crate) fn select(row: Value, fields: Option<&[String]>, keep: &[&str]) -> Value {
    let (Some(fields), Value::Object(object)) = (fields, &row) else { return row };
    let chosen: Map<String, Value> = object.iter()
.filter(|(name, _)| keep.contains(&name.as_str()) || fields.iter().any(|field| field == *name))
.map(|(name, value)| (name.clone(), value.clone()))
.collect();
    Value::Object(chosen)
}

/// The paging fields every list takes.
pub(crate) fn paging_properties() -> Vec<(&'static str, Value)> {
    use crate::schema::*;
    vec![
        ("offset", bounded_integer("Rows to skip (default 0).", 0, i64::MAX)),
        ("limit", bounded_integer("Rows to return (default 200, at most 1000).", 1, MAX_LIMIT as i64)),
    ]
}
