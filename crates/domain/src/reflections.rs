//! Reflections (CONTROLS-005, headless). A reflection is a working copy of one local project,
//! kept in `ProjectState.reflections` beside the source document. Records of five kinds are
//! matched between the source and the copy by identity: each record present when the
//! reflection was created gets a token (its ID at creation), and each side keeps the current
//! ID of every token, or null once that record is deleted. A record added later, even under
//! a deleted record's ID, has no token and is never matched to it.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const KIND: &str = "sam_reflection_v1";
/// Tracked record kinds. Code values are tracked so that a deleted and re-added value is
/// never taken for the original. Code types, activity field definitions (UDFs) and calendars
/// are tracked from CONTROLS-005 part 2.
// "expense" since B11 REFLECT-4.
pub const TRACKED: [&str; 9] = ["activity", "wbs", "resource", "code_value", "issue", "code_type", "udf", "calendar", "expense"];
pub const SCOPE: &str = "Headless reflection of one local SAM project: one working copy stored beside the source, edited with activity (ID, name, WBS, original duration, type, status, actual dates, remaining duration, constraint, add, delete, renumber), relationship (add, delete, type, lag), WBS (name, parent, add, delete), resource (name, type, add, delete), activity code assignment and issue commands, compared field by field with the source since creation, and merged by explicitly selected changes with an explicit rule for every conflict. Records are matched by identity, never by ID text. Part 2 adds project code types and values (name, description, parent, color; type name and length), activity field definitions and values (UDFs), and calendars (week, shifts, exceptions, conversions, type, base) with each activity's calendar. Secure code types are never edited or merged. No costs, steps, notes, resource assignments, resource calendars, code value order or other fields are edited or merged; An imported source project is reflected as its file types it (r7-adoptC).";

/// Token -> current ID (None once deleted), per tracked kind.
pub type IdMap = BTreeMap<String, BTreeMap<String, Option<String>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Open,
    Merged,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reflection {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub status: Status,
    /// The saved source revision the reflection was created from.
    pub created_from_revision: i64,
    /// Tracked records at creation, keyed by kind then token, references as tokens.
    pub base: Value,
    pub source_ids: IdMap,
    pub reflection_ids: IdMap,
    /// The working copy.
    pub document: ProjectDocument,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeRecord>,
}

/// What a merge changed, and the exact source values it replaced, for Undo merge.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeRecord {
    pub rows: Vec<Value>,
    pub before_document: ProjectDocument,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub before_planned_finishes: BTreeMap<String, String>,
    pub before_source_ids: IdMap,
    /// SHA-256 of the source document and planned-finish map the merge produced.
    pub after_sha256: String,
}

fn recognized(value: &Value) -> bool {
    value.get("kind").and_then(Value::as_str) == Some(KIND)
}

fn hex64(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn valid_id(id: &str) -> Result<(), String> {
    crate::expenses::identity(id).map_err(|_| "Reflection IDs require 1-40 ASCII letters, digits, dots, underscores or hyphens".to_string())
}

pub fn valid_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 256 || name.trim() != name || name.chars().any(char::is_control) {
        return Err("Reflection names require 1-256 bytes without outer whitespace or control characters".into());
    }
    Ok(())
}

fn valid_map(map: &IdMap) -> bool {
    map.keys().all(|kind| TRACKED.contains(&kind.as_str()))
        && map.values().flat_map(|tokens| tokens.iter()).all(|(token, id)| !token.is_empty() && id.as_ref().is_none_or(|id| !id.is_empty()))
}

fn same_tokens(a: &IdMap, b: &IdMap) -> bool {
    a.len() == b.len() && a.iter().all(|(kind, tokens)| b.get(kind).is_some_and(|other| tokens.keys().eq(other.keys())))
}

impl Reflection {
    pub fn read(value: &Value) -> Result<Self, String> {
        let row: Self = serde_json::from_value(value.clone()).map_err(|_| "Reflection record is malformed".to_string())?;
        row.validate()?;
        Ok(row)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.kind != KIND {
            return Err("Reflection record has an unsupported kind".into());
        }
        valid_id(&self.id)?;
        valid_name(&self.name)?;
        if self.created_from_revision < 0 || !self.base.is_object() {
            return Err("Reflection record has an invalid source identity".into());
        }
        if !valid_map(&self.source_ids) || !valid_map(&self.reflection_ids) || !same_tokens(&self.source_ids, &self.reflection_ids) {
            return Err("Reflection identity ledger is malformed".into());
        }
        match (&self.status, &self.merge) {
            (Status::Open, None) => {}
            (Status::Merged, Some(merge)) => {
                if !hex64(&merge.after_sha256) || !valid_map(&merge.before_source_ids) || !same_tokens(&merge.before_source_ids, &self.source_ids) {
                    return Err("Reflection merge record is malformed".into());
                }
            }
            _ => return Err("Reflection status and merge record disagree".into()),
        }
        Ok(())
    }

    pub fn write(&self) -> Result<Value, String> {
        self.validate()?;
        serde_json::to_value(self).map_err(|e| e.to_string())
    }
}

/// Loading accepts at most one record. A recognized record must be intact; a record this
/// build does not recognize is kept unchanged but blocks reflection work.
pub fn validate_state(records: &[Value]) -> Result<(), String> {
    if records.len() > 1 {
        return Err("A project holds at most one reflection".into());
    }
    for value in records {
        if recognized(value) {
            Reflection::read(value)?;
        } else if !value.is_object() {
            return Err("Reflection record is malformed".into());
        }
    }
    Ok(())
}

/// The reflection this build can work with, or None when there is none.
pub fn edit_state(records: &[Value]) -> Result<Option<Reflection>, String> {
    validate_state(records)?;
    match records.first() {
        None => Ok(None),
        Some(value) if recognized(value) => Reflection::read(value).map(Some),
        Some(_) => Err("This project holds a reflection record this build does not recognize; it is kept unchanged and reflection work is refused".into()),
    }
}

pub const ADMISSION_REFUSED: &str = "Reflections enter a project only through the reviewed reflection workflow; this seed or migration carries one, so nothing was written";
pub const RECOVERY_REFUSED: &str = "Recovery would change the reflection; use the reviewed reflection workflow. Nothing was changed";

/// Server seed and migration create admit a whole project state from outside the reviewed
/// workflow, so they refuse any incoming reflection record.
pub fn require_reviewed_admission(records: &[Value]) -> Result<(), String> {
    if records.is_empty() { Ok(()) } else { Err(ADMISSION_REFUSED.into()) }
}

/// Revision recovery proceeds only when it leaves the reflection exactly as the current head
/// holds it. `current` is None when the head cannot be verified, and then only a revision
/// without a reflection can be recovered.
pub fn require_unchanged_by_recovery(current: Option<&[Value]>, incoming: &[Value]) -> Result<(), String> {
    let unchanged = match current {
        Some(head) => head == incoming,
        None => incoming.is_empty(),
    };
    if unchanged { Ok(()) } else { Err(RECOVERY_REFUSED.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn records_are_strict_and_unknown_records_block() {
        assert!(validate_state(&[]).is_ok());
        let future = json!({"kind": "sam_reflection_v9", "anything": true});
        assert!(validate_state(std::slice::from_ref(&future)).is_ok());
        assert!(edit_state(&[future.clone()]).unwrap_err().contains("does not recognize"));
        assert!(validate_state(&[future.clone(), future.clone()]).is_err());
        assert!(validate_state(&[json!({"kind": KIND})]).unwrap_err().contains("malformed"));
        assert!(require_reviewed_admission(&[]).is_ok());
        assert!(require_reviewed_admission(std::slice::from_ref(&future)).is_err());
        assert!(require_unchanged_by_recovery(Some(std::slice::from_ref(&future)), std::slice::from_ref(&future)).is_ok());
        assert!(require_unchanged_by_recovery(Some(&[]), std::slice::from_ref(&future)).is_err());
        assert!(require_unchanged_by_recovery(None, &[]).is_ok());
        assert!(valid_id("R-1").is_ok() && valid_id("R 1").is_err() && valid_id(&"R".repeat(41)).is_err());
        assert!(valid_name(&"n".repeat(256)).is_ok() && valid_name(&"n".repeat(257)).is_err() && valid_name(" n").is_err());
    }
}
