//! Project, resource, role and assignment code dictionaries, value hierarchies and exact assignments,
//! kept in a native SAM project document. Dictionary validation is the activity code
//! validation (`activity_codes::validate_dictionary`); only the subjects differ.
use crate::{activity_codes::{self, CodeValue}, workspace::ProjectDocument};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeSet;

pub const SCOPE: &str = "Reviewed project, resource, role and assignment code dictionaries with ordered values and exact assignments. Project, resource and role codes can have a SAM default applied explicitly to an unassigned subject through review. Defaults are stored in the SAM project or enterprise dictionary. Retained source schedule is outside this editing profile.";
/// Code types per subject (project, resource or role).
pub const MAX_CODE_TYPES_PER_SUBJECT: usize = 32;
/// Values across every project, resource and role code type of one project.
pub const MAX_VALUES: usize = 1000;

pub const TYPE_KIND: &str = "sam_structure_code_type_v1";
pub const ASSIGNMENT_KIND: &str = "sam_structure_code_assignment_v1";
pub const UNDO_KIND: &str = "sam_structure_code_undo_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    Project,
    Resource,
    Role,
    /// A local resource assignment on an activity; the subject ID is `<activity ID>/<resource ID>`.
    Assignment,
}
impl Subject {
    pub const ALL: [Subject; 4] = [Subject::Project, Subject::Resource, Subject::Role, Subject::Assignment];
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Resource => "resource",
            Self::Role => "role",
            Self::Assignment => "assignment",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeType {
    pub subject: Subject,
    pub id: String,
    pub name: String,
    pub max_length: u16,
    pub values: Vec<CodeValue>,
    /// A secure code type: only a profile with the access item edit_secure_codes may change its values or
    /// assignments, or its secure setting (ADMINISTRATION-002 part 2, SAM-only). Absent means not secure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secure: bool,
    /// A SAM default is an existing value ID, copied only by an explicit reviewed assignment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value_id: Option<String>,
}

impl CodeType {
    pub(crate) fn validate_default(&self) -> Result<(), String> {
        if let Some(id) = &self.default_value_id {
            if self.subject == Subject::Assignment || !self.values.iter().any(|v| &v.id == id) {
                return Err(format!("Invalid default value {id} for {} code type {}", self.subject.label(), self.id));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub subject: Subject,
    /// The project ID for project codes, a project Resource ID or a project Role ID, or
    /// `<activity ID>/<resource ID>` for an assignment code.
    pub subject_id: String,
    pub code_id: String,
    pub value_id: String,
}

/// Everything the reviewed codes workflow edits, plus the state before its latest change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Codes {
    pub types: Vec<CodeType>,
    pub assignments: Vec<Assignment>,
    pub undo: Option<Box<Undo>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undo {
    /// Code types and assignments exactly as they were before the latest reviewed change.
    pub before: Codes,
    /// Code types and assignments that change produced; Undo requires them unchanged.
    pub after_sha256: String,
    /// Stored record of every resource and role the restored assignments name, as it was when
    /// the change was committed. Undo refuses when one was removed, replaced or edited since.
    pub subjects: Vec<Value>,
}

fn tagged<T: Serialize>(kind: &str, row: &T) -> Result<Value, String> {
    let mut value = serde_json::to_value(row).map_err(|e| e.to_string())?;
    value
.as_object_mut()
.ok_or("Code record is not an object")?
.insert("kind".into(), kind.into());
    Ok(value)
}
fn untagged<T: DeserializeOwned>(value: &Value) -> Result<T, String> {
    let mut object = value.as_object().cloned().ok_or(MALFORMED)?;
    object.remove("kind");
    serde_json::from_value(Value::Object(object)).map_err(|_| MALFORMED.into())
}

const MALFORMED: &str = "Malformed project, resource or role code record; original retained";
pub const UNRECOGNIZED: &str = "Unrecognized project, resource or role code records are retained; code editing, resource deletes and role removals are unavailable";

pub fn recognized(value: &Value) -> bool {
    matches!(
        value.get("kind").and_then(Value::as_str),
        Some(TYPE_KIND | ASSIGNMENT_KIND | UNDO_KIND)
)
}

impl Codes {
    fn read_rows(rows: &[Value], allow_undo: bool) -> Result<Self, String> {
        let mut codes = Codes::default();
        for row in rows {
            match row.get("kind").and_then(Value::as_str) {
                Some(TYPE_KIND) => codes.types.push(untagged(row)?),
                Some(ASSIGNMENT_KIND) => codes.assignments.push(untagged(row)?),
                Some(UNDO_KIND) if allow_undo => {
                    if codes.undo.is_some() {
                        return Err("A project keeps at most one code undo record".into());
                    }
                    let object = row.as_object().ok_or(MALFORMED)?;
                    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
                    if keys != BTreeSet::from(["kind", "before", "after_sha256", "subjects"]) {
                        return Err(MALFORMED.into());
                    }
                    let before = object["before"].as_array().ok_or(MALFORMED)?;
                    let after_sha256 = object["after_sha256"].as_str().ok_or(MALFORMED)?;
                    let subjects = object["subjects"].as_array().ok_or(MALFORMED)?;
                    codes.undo = Some(Box::new(Undo {
                        before: Codes::read_rows(before, false)?,
                        after_sha256: after_sha256.into(),
                        subjects: subjects.clone(),
                    }));
                }
                Some(UNDO_KIND) => return Err(MALFORMED.into()),
                _ => return Err(UNRECOGNIZED.into()),
            }
        }
        Ok(codes)
    }
    /// All records, refusing any unrecognized record (it is retained, never rewritten).
    pub fn read(doc: &ProjectDocument) -> Result<Self, String> {
        Self::read_rows(&doc.structure_codes, true)
    }
    /// Stored order: code types, then assignments, then the undo record.
    pub fn records(&self) -> Result<Vec<Value>, String> {
        let mut rows = self
.types
.iter()
.map(|row| tagged(TYPE_KIND, row))
.chain(self.assignments.iter().map(|row| tagged(ASSIGNMENT_KIND, row)))
.collect::<Result<Vec<_>, _>>()?;
        if let Some(undo) = &self.undo {
            rows.push(serde_json::json!({
                "kind": UNDO_KIND,
                "before": undo.before.records()?,
                "after_sha256": undo.after_sha256,
                "subjects": undo.subjects,
            }));
        }
        Ok(rows)
    }
    /// Identity of the editable state (types and assignments, without the undo record).
    pub fn current_sha256(&self) -> Result<String, String> {
        let current = Codes { types: self.types.clone(), assignments: self.assignments.clone(), undo: None };
        Ok(crate::sha256(&serde_json::to_vec(&current.records()?).map_err(|e| e.to_string())?))
    }
    pub fn code_type(&self, subject: Subject, id: &str) -> Option<&CodeType> {
        self.types.iter().find(|row| row.subject == subject && row.id == id)
    }
}

/// Move a code type one place up or down among the code types of its subject (CODES-3). The stored order is the
/// order the dialogs list and the XER's seq_num.
pub fn move_type(types: &mut [CodeType], subject: Subject, id: &str, direction: activity_codes::Direction) -> Result<(), String> {
    let same: Vec<usize> = (0..types.len()).filter(|&i| types[i].subject == subject).collect();
    let place = same
.iter()
.position(|&i| types[i].id == id)
.ok_or_else(|| format!("Unknown {} code type {id}", subject.label()))?;
    let other = match direction {
        activity_codes::Direction::Up if place > 0 => same[place - 1],
        activity_codes::Direction::Down if place + 1 < same.len() => same[place + 1],
        activity_codes::Direction::Up => return Err(format!("Code type {id} is already first")),
        activity_codes::Direction::Down => return Err(format!("Code type {id} is already last")),
    };
    types.swap(same[place], other);
    Ok(())
}

/// Move a code value one place up or down among the values that share its parent (CODES-3).
pub fn move_value(code: &mut CodeType, id: &str, direction: activity_codes::Direction) -> Result<(), String> {
    let at = code.values.iter().position(|v| v.id == id).ok_or_else(|| format!("Unknown value {id}"))?;
    let parent = code.values[at].parent_id.clone();
    let siblings: Vec<usize> = (0..code.values.len()).filter(|&i| code.values[i].parent_id == parent).collect();
    let place = siblings.iter().position(|&i| i == at).ok_or_else(|| format!("Unknown value {id}"))?;
    let other = match direction {
        activity_codes::Direction::Up if place > 0 => siblings[place - 1],
        activity_codes::Direction::Down if place + 1 < siblings.len() => siblings[place + 1],
        activity_codes::Direction::Up => return Err(format!("Value {id} is already first among its siblings")),
        activity_codes::Direction::Down => return Err(format!("Value {id} is already last among its siblings")),
    };
    code.values.swap(at, other);
    Ok(())
}

/// Project role IDs, read from the recognized role records of the resource details.
pub fn role_ids(doc: &ProjectDocument) -> BTreeSet<&str> {
    doc.resource_details
.iter()
.filter(|row| row.get("kind").and_then(Value::as_str) == Some("sam_resource_role_v1"))
.filter_map(|row| row.get("id").and_then(Value::as_str))
.collect()
}

/// The stored record of a resource (its resource directory entry) or role (its role record).
/// SAM has no identity for these beyond the stored record, so Undo compares whole records.
/// None when the project has no such resource or role.
pub fn subject_identity(doc: &ProjectDocument, subject: Subject, id: &str) -> Option<Value> {
    match subject {
        Subject::Project => (doc.input.project.id == id).then(|| serde_json::json!({"subject": subject, "id": id})),
        Subject::Resource => doc.resource_directory.iter().find(|row| row.id == id).map(|row| {
            serde_json::json!({"subject": subject, "id": id, "record": row})
        }),
        Subject::Role => doc
.resource_details
.iter()
.find(|row| row.get("kind").and_then(Value::as_str) == Some("sam_resource_role_v1") && row.get("id").and_then(Value::as_str) == Some(id))
.map(|row| serde_json::json!({"subject": subject, "id": id, "record": row})),
        Subject::Assignment => crate::assignment_codes::identity(doc, id),
    }
}

/// Identities of the resources and roles that `codes` assigns values to, in assignment order.
pub fn assigned_identities(doc: &ProjectDocument, codes: &Codes) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    codes
.assignments
.iter()
.filter(|row| row.subject != Subject::Project && seen.insert((row.subject, row.subject_id.as_str())))
.filter_map(|row| subject_identity(doc, row.subject, &row.subject_id))
.collect()
}

pub fn subject_exists(doc: &ProjectDocument, subject: Subject, id: &str) -> bool {
    match subject {
        Subject::Project => doc.input.project.id == id,
        Subject::Resource => doc.resource_directory.iter().any(|row| row.id == id),
        Subject::Role => role_ids(doc).contains(id),
        Subject::Assignment => crate::assignment_codes::exists(doc, id),
    }
}

/// Dictionaries, limits and exact assignment references against this project.
pub fn validate_codes(doc: &ProjectDocument, codes: &Codes) -> Result<(), String> {
    for code in &codes.types {
        code.validate_default()?;
    }
    for subject in Subject::ALL {
        let rows: Vec<&CodeType> = codes.types.iter().filter(|row| row.subject == subject).collect();
        if rows.len() > MAX_CODE_TYPES_PER_SUBJECT {
            return Err(format!(
                "A project keeps at most {MAX_CODE_TYPES_PER_SUBJECT} {} code types",
                subject.label()
));
        }
        if rows.iter().flat_map(|row| &row.values).any(|value| value.color.is_some()) {
            return Err(format!("{} code values have no colors in this profile", subject.label()));
        }
        activity_codes::validate_dictionary(
            &format!("{} code", subject.label()),
            rows.iter().map(|row| (row.id.as_str(), row.name.as_str(), row.max_length, row.values.as_slice())),
)?;
    }
    let values: usize = codes.types.iter().map(|row| row.values.len()).sum();
    if values > MAX_VALUES {
        return Err(format!(
            "A project keeps at most {MAX_VALUES} project, resource and role code values in total"
));
    }
    let mut keys = BTreeSet::new();
    for row in &codes.assignments {
        let label = row.subject.label();
        if !subject_exists(doc, row.subject, &row.subject_id) {
            return Err(match row.subject {
                Subject::Project => "Project code assignment must name this project's ID".into(),
                Subject::Resource => format!("Resource code assignment references unknown Resource ID {}", row.subject_id),
                Subject::Role => format!("Role code assignment references unknown Role ID {}", row.subject_id),
                Subject::Assignment => format!("Assignment code value references an assignment that does not exist ({}); clear its assignment code values through the reviewed codes workflow before removing the assignment or its activity", row.subject_id),
            });
        }
        let code = codes
.code_type(row.subject, &row.code_id)
.ok_or_else(|| format!("{label} code assignment references unknown code type {}", row.code_id))?;
        if !code.values.iter().any(|value| value.id == row.value_id) {
            return Err(format!(
                "{label} code assignment references unknown value {} of code type {}",
                row.value_id, row.code_id
));
        }
        if !keys.insert((row.subject, &row.subject_id, &row.code_id)) {
            return Err(format!("Only one value per {label} and code type is allowed"));
        }
    }
    Ok(())
}

pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    if doc.structure_codes.is_empty() {
        return Ok(());
    }
    if doc.structure_codes.iter().any(|row| !recognized(row)) {
        // Unrecognized records stay opaque; the recognized ones must still be valid.
        let known: Vec<Value> = doc.structure_codes.iter().filter(|row| recognized(row)).cloned().collect();
        return validate_codes(doc, &Codes::read_rows(&known, true)?);
    }
    let codes = Codes::read(doc)?;
    if let Some(undo) = &codes.undo {
        // References of the earlier state are checked again when Undo restores it.
        if undo.after_sha256.len() != 64 || !undo.after_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(MALFORMED.into());
        }
    }
    validate_codes(doc, &codes)
}

fn require_unreferenced(doc: &ProjectDocument, subject: Subject, id: &str, message: &str) -> Result<(), String> {
    if doc.structure_codes.is_empty() {
        return Ok(());
    }
    let codes = Codes::read(doc)?;
    if codes.assignments.iter().any(|row| row.subject == subject && row.subject_id == id) {
        return Err(message.into());
    }
    Ok(())
}
/// Deleting a resource that holds resource code values is refused, not cascaded.
pub fn require_resource_unreferenced(doc: &ProjectDocument, id: &str) -> Result<(), String> {
    require_unreferenced(doc, Subject::Resource, id, "Clear this resource's resource code values through the reviewed codes workflow before deleting it")
}
/// Removing a role that holds role code values is refused, not cascaded.
pub fn require_role_unreferenced(doc: &ProjectDocument, id: &str) -> Result<(), String> {
    require_unreferenced(doc, Subject::Role, id, "Clear this role's role code values through the reviewed codes workflow before removing it")
}

pub const ADMISSION_REFUSED: &str = "Project, resource and role codes enter a project only through the reviewed codes workflow; this import, seed or baseline restore carries them, so nothing was written";
pub const RECOVERY_REFUSED: &str = "Recovery would change project, resource or role codes; use the reviewed codes workflow. Nothing was changed";

/// Import, server seed, migration create and baseline restore create a project outside the
/// reviewed codes workflow, so they refuse any incoming code record.
pub fn require_reviewed_admission(doc: &ProjectDocument) -> Result<(), String> {
    if doc.structure_codes.is_empty() { Ok(()) } else { Err(ADMISSION_REFUSED.into()) }
}

/// Revision recovery proceeds only when it leaves the code records exactly as the head
/// holds them. `current` is None when the head cannot be read; then only a revision
/// without code records can be recovered.
pub fn require_unchanged_by_recovery(current: Option<&[Value]>, incoming: &ProjectDocument) -> Result<(), String> {
    let unchanged = match current {
        Some(head) => head == incoming.structure_codes.as_slice(),
        None => incoming.structure_codes.is_empty(),
    };
    if unchanged { Ok(()) } else { Err(RECOVERY_REFUSED.into()) }
}
