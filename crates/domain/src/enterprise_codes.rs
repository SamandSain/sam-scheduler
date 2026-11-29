//! The enterprise code dictionary: project, resource and role code types and their value hierarchies kept once
//! for every project of a SAM workspace or SAM's shared server (STRUCTURE-005/006/007, part 1 of 3). It is one
//! revisioned document edited only by a whole-dictionary Change that a Preview names line by line. A project
//! takes a code type from it by copying it into its own `structure_codes` through the reviewed codes workflow
//! (`use_enterprise_code_type`); the project keeps working if the enterprise type later changes or goes away.
//! SAM's own design: The standard Enterprise > Project/Resource/Role Codes dialogs are the model for what is kept, with no
//! sign-in, EPPM or Unifier behind it.
use crate::{activity_codes, structure_codes::{CodeType, MAX_CODE_TYPES_PER_SUBJECT, Subject}};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCOPE: &str = "Reviewed SAM enterprise code dictionary with ordered hierarchy, secure marks and optional defaults for project, resource and role codes. Shared administrators publish and withdraw types. Projects recall independent copies through the reviewed codes workflow.";
/// Values across every code type of the enterprise dictionary.
pub const MAX_VALUES: usize = 5000;

/// The saved dictionary; revision 0 is the empty dictionary that was never saved.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    pub revision: i64,
    pub types: Vec<CodeType>,
}

/// The complete new dictionary, saved only if the saved revision is still `expected_revision`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    pub types: Vec<CodeType>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub after: Saved,
    pub lines: Vec<String>,
}

/// The same limits and rules as a project's own code dictionaries, plus the enterprise value ceiling.
pub fn validate_types(types: &[CodeType]) -> Result<(), String> {
    for code in types {
        code.validate_default()?;
    }
    for subject in Subject::ALL {
        let rows: Vec<&CodeType> = types.iter().filter(|row| row.subject == subject).collect();
        if rows.len() > MAX_CODE_TYPES_PER_SUBJECT {
            return Err(format!("The enterprise dictionary keeps at most {MAX_CODE_TYPES_PER_SUBJECT} {} code types", subject.label()));
        }
        if rows.iter().flat_map(|row| &row.values).any(|value| value.color.is_some()) {
            return Err(format!("{} code values have no colors in this profile", subject.label()));
        }
        activity_codes::validate_dictionary(
            &format!("enterprise {} code", subject.label()),
            rows.iter().map(|row| (row.id.as_str(), row.name.as_str(), row.max_length, row.values.as_slice())),
)?;
    }
    let values: usize = types.iter().map(|row| row.values.len()).sum();
    if values > MAX_VALUES {
        return Err(format!("The enterprise dictionary keeps at most {MAX_VALUES} code values in total"));
    }
    Ok(())
}

fn key(row: &CodeType) -> (Subject, &str) {
    (row.subject, row.id.as_str())
}

/// Plain-words differences from `before` to `after`, in subject then ID order.
pub fn differences(before: &[CodeType], after: &[CodeType]) -> Vec<String> {
    let old: BTreeMap<_, _> = before.iter().map(|row| (key(row), row)).collect();
    let new: BTreeMap<_, _> = after.iter().map(|row| (key(row), row)).collect();
    let mut lines = vec![];
    for (k, row) in &new {
        let label = format!("{} code type {}", k.0.label(), k.1);
        let Some(was) = old.get(k) else {
            lines.push(format!("Add {label} \"{}\" (maximum {} characters{}) with {} values", row.name, row.max_length, if row.secure { ", secure" } else { "" }, row.values.len()));
            if let Some(id) = &row.default_value_id {
                lines.push(format!("Set {id} as the default of {label}"));
            }
            for value in &row.values {
                lines.push(format!("Add value {} {:?} to {label}, parent {}, description {:?}", value.id, value.name, value.parent_id.as_deref().unwrap_or("(root)"), value.description));
            }
            continue;
        };
        if was.name != row.name {
            lines.push(format!("Rename {label} from \"{}\" to \"{}\"", was.name, row.name));
        }
        if was.max_length != row.max_length {
            lines.push(format!("Change the maximum length of {label} from {} to {}", was.max_length, row.max_length));
        }
        if was.secure != row.secure {
            lines.push(format!("{} {label}", if row.secure { "Mark secure" } else { "Lift the secure mark of" }));
        }
        if was.default_value_id != row.default_value_id {
            lines.push(format!("Change the default of {label} from {} to {}", was.default_value_id.as_deref().unwrap_or("(none)"), row.default_value_id.as_deref().unwrap_or("(none)")));
        }
        let old_values: BTreeMap<_, _> = was.values.iter().map(|v| (v.id.as_str(), v)).collect();
        let new_values: BTreeMap<_, _> = row.values.iter().map(|v| (v.id.as_str(), v)).collect();
        for (id, value) in &new_values {
            match old_values.get(id) {
                None => lines.push(format!("Add value {id} \"{}\" to {label}", value.name)),
                Some(old) if old != value => lines.push(format!("Change value {id} of {label}")),
                Some(_) => {}
            }
        }
        for id in old_values.keys().filter(|id| !new_values.contains_key(*id)) {
            lines.push(format!("Remove value {id} from {label}"));
        }
        if was.values.iter().map(|v| &v.id).ne(row.values.iter().map(|v| &v.id)) {
            let order: Vec<_> = row.values.iter().map(|v| v.id.as_str()).collect();
            lines.push(format!("Value order of {label}: {}", order.join(", ")));
        }
    }
    for (k, row) in &old {
        if !new.contains_key(k) {
            lines.push(format!("Remove {} code type {} \"{}\" and its {} values", k.0.label(), k.1, row.name, row.values.len()));
        }
    }
    for subject in Subject::ALL {
        let order = |types: &[CodeType]| -> Vec<String> {
            types.iter().filter(|t| t.subject == subject).map(|t| t.id.clone()).collect()
        };
        if order(before) != order(after) {
            lines.push(format!("{} code type order: {}", subject.label(), order(after).join(", ")));
        }
    }
    lines
}

impl Saved {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 {
            return Err("The enterprise code dictionary has an invalid revision".into());
        }
        validate_types(&self.types)
    }

    pub fn code_type(&self, subject: Subject, id: &str) -> Option<&CodeType> {
        self.types.iter().find(|row| row.subject == subject && row.id == id)
    }

    pub fn plan(&self, change: &Change) -> Result<Plan, String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "The enterprise code dictionary is now at revision {}, not {}. Review it again.", self.revision, change.expected_revision
));
        }
        validate_types(&change.types)?;
        let lines = differences(&self.types, &change.types);
        if lines.is_empty() {
            return Err("The enterprise code dictionary already holds exactly these code types and values.".into());
        }
        Ok(Plan { after: Saved { revision: self.revision + 1, types: change.types.clone() }, lines })
    }
}
