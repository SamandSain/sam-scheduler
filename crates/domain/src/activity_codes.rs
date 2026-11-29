//! Original local project code directory and assignments. No mapping.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const SCOPE: &str = "Local project code definitions, value hierarchies and activity assignments. Parent links, the order of values among their siblings and an optional #RRGGBB color per value are edited through the reviewed route. Global/EPS codes and source exchange remain open.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssignmentKind {
    #[serde(rename = "sam_activity_code_assignment_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeAssignment {
    pub kind: AssignmentKind,
    pub activity_id: String,
    pub code_id: String,
    pub value_id: String,
}
impl CodeAssignment {
    pub fn read(value: &Value) -> Result<Self, String> {
        serde_json::from_value(value.clone())
.map_err(|_| "Unknown or malformed activity code assignment; original retained".into())
    }
    pub fn recognized(value: &Value) -> bool {
        value.get("kind").and_then(Value::as_str) == Some("sam_activity_code_assignment_v1")
    }
}

pub fn validate_assignments(
    doc: &ProjectDocument,
    codes: &[ActivityCode],
    rows: &[CodeAssignment],
) -> Result<(), String> {
    let mut keys = BTreeSet::new();
    for row in rows {
        if !doc.input.activities.iter().any(|a| a.id == row.activity_id) {
            return Err("Activity code assignment references unknown Activity ID".into());
        }
        let code = codes
.iter()
.find(|c| c.id == row.code_id)
.ok_or("Activity code assignment references unknown Code ID")?;
        if !code.values.iter().any(|v| v.id == row.value_id) {
            return Err("Activity code assignment references unknown Value ID within code".into());
        }
        if !keys.insert((&row.activity_id, &row.code_id)) {
            return Err("Only one value per activity and code is allowed".into());
        }
    }
    Ok(())
}

pub fn edit_assignments(doc: &ProjectDocument) -> Result<Vec<CodeAssignment>, String> {
    edit_document(doc)?;
    doc.activity_code_assignments
.iter()
.map(CodeAssignment::read)
.collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeKind {
    #[serde(rename = "sam_project_activity_code_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeValue {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// `#RRGGBB` with uppercase hex digits, or none. Absent in every older saved project, so
    /// a value without a color serializes exactly as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Which way a value moves among the values that share its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
}

/// Move a value one place among siblings, preserving parent links and other values' order.
pub fn move_value(values: &mut [CodeValue], id: &str, direction: Direction) -> Result<(), String> {
    let at = values.iter().position(|value| value.id == id).ok_or("Unknown Value ID")?;
    let parent = &values[at].parent_id;
    let other = match direction {
        Direction::Up => (0..at).rev().find(|&i| &values[i].parent_id == parent)
.ok_or_else(|| format!("Value {id} is already first among its siblings"))?,
        Direction::Down => (at + 1..values.len()).find(|&i| &values[i].parent_id == parent)
.ok_or_else(|| format!("Value {id} is already last among its siblings"))?,
    };
    values.swap(at, other);
    Ok(())
}

/// A value color is exactly `#` and six uppercase hexadecimal digits, so equal colors compare equal.
pub fn valid_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color[1..].bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityCode {
    pub kind: CodeKind,
    pub id: String,
    pub name: String,
    pub max_length: u16,
    pub values: Vec<CodeValue>,
    /// A secure code type (SAM-only, shared server): only a profile with the access item edit_secure_codes may
    /// change its definition or values, or mark or unmark it. Absent in every older saved project and in a type
    /// that is not secure, so such a definition serializes exactly as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secure: bool,
    /// The standard Global or EPS scope of a code type the project took from the workspace's Global or EPS list so its
    /// activities can carry that type's values. A project keeps its own copy of
    /// every workspace entry it uses, so export and scheduling never read the workspace; the scope tells the XER and the standard behaviour
    /// XML writers to write the type as the standard Global or EPS type. Absent in the project's own (Project scope) types, in
    /// the definitions of the workspace and company lists, and in every older file, so such a definition serializes
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<crate::global_dictionaries::CodeScope>,
}
fn identity(id: &str) -> Result<(), String> {
    crate::expenses::identity(id).map_err(|_| {
        "Code/value IDs require 1-40 ASCII letters, digits, dots, underscores or hyphens".into()
    })
}
fn text(value: &str, max_bytes: usize, empty: bool) -> Result<(), String> {
    if (!empty && value.is_empty())
        || value.trim() != value
        || value.len() > max_bytes
        || value.chars().any(char::is_control)
    {
        return Err(format!(
            "Code text requires {}..{max_bytes} bytes without outer whitespace or control characters",
            if empty { 0 } else { 1 }
));
    }
    Ok(())
}
impl ActivityCode {
    pub fn read(value: &Value) -> Result<Self, String> {
        serde_json::from_value(value.clone())
.map_err(|_| "Unknown or malformed activity code; original retained".into())
    }
    pub fn recognized(value: &Value) -> bool {
        value.get("kind").and_then(Value::as_str) == Some("sam_project_activity_code_v1")
    }
}
pub fn validate_rows(rows: &[ActivityCode]) -> Result<(), String> {
    for row in rows {
        if let Some(scope) = &row.scope {
            scope.validate(&row.id)?;
        }
    }
    validate_dictionary(
        "activity code",
        rows.iter().map(|row| (row.id.as_str(), row.name.as_str(), row.max_length, row.values.as_slice())),
)
}

/// One code dictionary: definition IDs, names, maximum value length, values and their
/// parent hierarchy. Shared by activity codes and the project, resource and role codes.
pub fn validate_dictionary<'a>(
    label: &str,
    rows: impl IntoIterator<Item = (&'a str, &'a str, u16, &'a [CodeValue])>,
) -> Result<(), String> {
    let (mut ids, mut names) = (BTreeSet::new(), BTreeSet::new());
    for (id, name, max_length, values) in rows {
        identity(id)?;
        text(name, 256, false)?;
        if !(1..=255).contains(&max_length) {
            return Err("Local maximum code length must be 1..255 Unicode characters".into());
        }
        if !ids.insert(id.to_ascii_lowercase()) || !names.insert(name.to_lowercase()) {
            return Err(format!("Duplicate {label} ID or name (ignoring case)"));
        }
        let (mut value_ids, mut value_names) = (BTreeSet::new(), BTreeSet::new());
        for value in values {
            identity(&value.id)?;
            text(&value.name, 1020, false)?;
            text(&value.description, 2048, true)?;
            if value.color.as_deref().is_some_and(|c| !valid_color(c)) {
                return Err(format!(
                    "Code {id}: value {} has a color that is not #RRGGBB with uppercase hexadecimal digits",
                    value.id
));
            }
            if value.name.chars().count() > usize::from(max_length) {
                return Err(format!(
                    "Code {}: value {} exceeds maximum length {}",
                    id, value.id, max_length
));
            }
            if !value_ids.insert(value.id.to_ascii_lowercase())
                || !value_names.insert(value.name.to_lowercase())
            {
                return Err(format!(
                    "Code {}: duplicate value ID or name (ignoring case)",
                    id
));
            }
        }
        validate_parents(id, values)?;
    }
    Ok(())
}

fn validate_parents(code_id: &str, values: &[CodeValue]) -> Result<(), String> {
    let parents: BTreeMap<_, _> = values.iter()
.map(|value| (value.id.as_str(), value.parent_id.as_deref()))
.collect();
    let mut checked = BTreeSet::new();
    for value in values {
        let mut cursor = value.id.as_str();
        let mut path = BTreeSet::new();
        while !checked.contains(cursor) {
            if !path.insert(cursor) {
                return Err(format!("Code {code_id} has a parent cycle at value {cursor}"));
            }
            match parents.get(cursor) {
                Some(Some(parent)) => cursor = parent,
                Some(None) => break,
                None => return Err(format!("Code {code_id} has an unknown parent value {cursor}")),
            }
        }
        checked.extend(path);
    }
    Ok(())
}
pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    let known = doc
.activity_code_directory
.iter()
.filter(|v| ActivityCode::recognized(v))
.map(ActivityCode::read)
.collect::<Result<Vec<_>, _>>()?;
    validate_rows(&known)?;
    let assignments = doc
.activity_code_assignments
.iter()
.filter(|v| CodeAssignment::recognized(v))
.map(CodeAssignment::read)
.collect::<Result<Vec<_>, _>>()?;
    validate_assignments(doc, &known, &assignments)
}
pub fn edit_document(doc: &ProjectDocument) -> Result<Vec<ActivityCode>, String> {
    validate_document(doc)?;
    for row in &doc.activity_code_assignments {
        CodeAssignment::read(row)?;
    }
    doc.activity_code_directory
.iter()
.map(ActivityCode::read)
.collect()
}
