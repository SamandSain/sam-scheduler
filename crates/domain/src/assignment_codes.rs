//! Assignment codes (STRUCTURE-019): global code types and values assigned to a resource or role assignment
//! on an activity. The dictionaries and the assigned values live with the other project, resource and role
//! codes (`structure_codes`, subject `assignment`); this module names an assignment, checks that it exists,
//! and answers the two questions the standard Resource Assignments window asks of an assignment code: which
//! assignments carry a value (filter) and how assignments fall into the values of one code type (group).
//!
//! An assignment is one resource's local hour assignment on one activity. Its subject ID is
//! `<activity ID>/<resource ID>`. A resource ID never holds a slash, so the last slash separates the two
//! even when an activity ID holds one.
use crate::{
    assignments::ResourceAssignment,
    structure_codes::{Codes, Subject},
    workspace::ProjectDocument,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The subject ID of the assignment of `resource_id` on `activity_id`.
pub fn key(activity_id: &str, resource_id: &str) -> String {
    format!("{activity_id}/{resource_id}")
}

/// The activity ID and resource ID a subject ID names.
pub fn split(key: &str) -> Option<(&str, &str)> {
    key.rsplit_once('/').filter(|(activity, resource)| !activity.is_empty() && !resource.is_empty())
}

/// Whether the project has the assignment the subject ID names.
pub fn exists(doc: &ProjectDocument, key: &str) -> bool {
    let Some((activity_id, resource_id)) = split(key) else { return false };
    doc.input.activities.iter().filter(|a| a.id == activity_id).any(|a| {
        a.resources
.iter()
.filter(|v| ResourceAssignment::recognized(v))
.any(|v| ResourceAssignment::read(v).is_ok_and(|row| row.resource_id == resource_id))
    })
}

/// SAM keeps no identity for an assignment beyond its activity and resource, so Undo compares those two IDs
/// and that the assignment still exists. Its hours are not part of the identity.
pub fn identity(doc: &ProjectDocument, key: &str) -> Option<Value> {
    let (activity_id, resource_id) = split(key)?;
    exists(doc, key).then(|| {
        json!({"subject": Subject::Assignment, "id": key, "record": {"activity_id": activity_id, "resource_id": resource_id}})
    })
}

/// One assignment with the assignment code values it holds, as (code type ID, value ID) in code type order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub activity_id: String,
    pub resource_id: String,
    pub values: Vec<(String, String)>,
}

/// Every local assignment of the project, in activity order then assignment order, with its code values.
pub fn view(doc: &ProjectDocument, codes: &Codes) -> Vec<Row> {
    let mut rows = vec![];
    for activity in &doc.input.activities {
        for value in activity.resources.iter().filter(|v| ResourceAssignment::recognized(v)) {
            let Ok(assigned) = ResourceAssignment::read(value) else { continue };
            let subject_id = key(&activity.id, &assigned.resource_id);
            let values = codes
.types
.iter()
.filter(|t| t.subject == Subject::Assignment)
.filter_map(|t| {
                    codes
.assignments
.iter()
.find(|a| a.subject == Subject::Assignment && a.subject_id == subject_id && a.code_id == t.id)
.map(|a| (t.id.clone(), a.value_id.clone()))
                })
.collect();
            rows.push(Row { activity_id: activity.id.clone(), resource_id: assigned.resource_id, values });
        }
    }
    rows
}

/// Whether `value_id` is `ancestor_id` or lies below it in the code type's value hierarchy.
fn within(codes: &Codes, code_id: &str, value_id: &str, ancestor_id: &str) -> bool {
    let Some(code) = codes.code_type(Subject::Assignment, code_id) else { return false };
    let mut cursor = Some(value_id);
    let mut steps = 0;
    while let Some(id) = cursor {
        if id == ancestor_id {
            return true;
        }
        steps += 1;
        if steps > code.values.len() {
            return false;
        }
        cursor = code.values.iter().find(|v| v.id == id).and_then(|v| v.parent_id.as_deref());
    }
    false
}

/// The assignments that hold `value_id` of `code_id`, or a value below it when `include_children`.
pub fn filter<'a>(rows: &'a [Row], codes: &Codes, code_id: &str, value_id: &str, include_children: bool) -> Vec<&'a Row> {
    rows.iter()
.filter(|row| {
            row.values.iter().any(|(code, value)| {
                code == code_id && (value == value_id || (include_children && within(codes, code_id, value, value_id)))
            })
        })
.collect()
}

/// The assignments grouped by their value of `code_id`: one entry per value that is held, in the code type's
/// value order, then the assignments with no value last (`None`).
pub fn group<'a>(rows: &'a [Row], codes: &Codes, code_id: &str) -> Vec<(Option<String>, Vec<&'a Row>)> {
    let mut by_value: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    let mut none = vec![];
    for row in rows {
        match row.values.iter().find(|(code, _)| code == code_id) {
            Some((_, value)) => by_value.entry(value.as_str()).or_default().push(row),
            None => none.push(row),
        }
    }
    let mut groups = vec![];
    if let Some(code) = codes.code_type(Subject::Assignment, code_id) {
        for value in &code.values {
            if let Some(rows) = by_value.remove(value.id.as_str()) {
                groups.push((Some(value.id.clone()), rows));
            }
        }
    }
    if !none.is_empty() {
        groups.push((None, none));
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_splits_at_the_last_slash() {
        assert_eq!(split(&key("A/1", "RES1")), Some(("A/1", "RES1")));
        assert_eq!(split("A1"), None);
        assert_eq!(split("/R"), None);
        assert_eq!(split("A/"), None);
    }
}
