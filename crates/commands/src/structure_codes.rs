//! Reviewed project, resource and role codes: one Request, Preview and Commit shared by
//! SQLite and Axum/PostgreSQL. A batch is one Session command, so it applies atomically
//! and Session undo/redo treat it as one step; a committed batch keeps the earlier codes
//! for durable undo of the latest reviewed change.
use crate::{Command, Result, Session, lan::ProjectRevision};
use sam_domain::{
    activity_codes::CodeValue,
    structure_codes::{self as sc, Assignment, CodeType, Codes, Subject, Undo},
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};
use sam_domain::enterprise_codes;
use serde_json::{Value, json};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveCodeType {
        subject: Subject,
        id: String,
        name: String,
        max_length: u16,
        replace: bool,
        /// Secure code type (ADMINISTRATION-002 part 2): absent keeps the current setting (not secure for a new type).
        #[serde(default)]
        secure: Option<bool>,
    },
    RemoveCodeType { subject: Subject, id: String },
    SaveCodeValue { subject: Subject, code_id: String, value: CodeValue, replace: bool },
    SetCodeValueParent {
        subject: Subject,
        code_id: String,
        id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        parent_id: Option<String>,
    },
    RemoveCodeValue { subject: Subject, code_id: String, id: String },
    /// Move a code type one place up or down among its subject's types (CODES-3).
    MoveCodeType { subject: Subject, id: String, direction: sam_domain::activity_codes::Direction },
    /// Move a value one place up or down among the values that share its parent (CODES-3).
    MoveCodeValue { subject: Subject, code_id: String, id: String, direction: sam_domain::activity_codes::Direction },
    AssignCode { subject: Subject, subject_id: String, code_id: String, value_id: String, replace: bool },
    ClearCode { subject: Subject, subject_id: String, code_id: String },
    SetCodeDefault { subject: Subject, code_id: String, value_id: Option<String> },
    ApplyCodeDefaults { subject: Subject, subject_id: String },
    /// Put the named values first in the supplied order, leaving other values in their current order.
    OrderCodeValues { subject: Subject, code_id: String, value_ids: Vec<String> },
    /// Copy an enterprise code type (name, maximum length, secure mark and every value with its parent) into
    /// this project, replacing the project's own type of the same ID. Resolved by `stage_with` against the
    /// enterprise dictionary into the ordinary changes above; it never reaches `apply`.
    UseEnterpriseCodeType {
        subject: Subject,
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_dictionary_revision: Option<i64>,
    },
    UndoLatest,
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub codes_report: Value,
    pub preview_sha256: String,
}

/// XER-PROFILES-2 (B31): the reviewed codes request that brings a file's project, resource and role code types,
/// values and this project's assignments (PROJPCAT, RSRCRCAT, ROLERCAT) into the project. Types and values the file
/// names replace the project's own of the same subject and ID; assignments replace the subject's value of that type.
/// Stage, preview and commit it as any reviewed codes request. The second value lists what was renamed or skipped.
pub fn request_from_xer(
    doc: &sam_domain::workspace::ProjectDocument,
    xer: &sam_exchange::XerDocument,
    expected_revision: i64,
) -> Result<(Request, Vec<String>)> {
    let imported = sam_exchange::enterprise_codes_xer::read(xer)?;
    let resources: std::collections::BTreeSet<String> = doc.resource_directory.iter().map(|r| r.id.clone()).collect();
    let roles: std::collections::BTreeSet<String> = sam_domain::structure_codes::role_ids(doc).into_iter().map(str::to_string).collect();
    let (assignments, skipped) = sam_exchange::structure_codes_xer::assignments(xer, &imported, &doc.input.project.id, &resources, &roles)?;
    let current = sam_domain::structure_codes::Codes::read(doc)?;
    let mut changes = vec![];
    for t in imported.types.iter().filter(|t| t.subject != Subject::Assignment) {
        let existing = current.code_type(t.subject, &t.id);
        changes.push(Change::SaveCodeType {
            subject: t.subject, id: t.id.clone(), name: t.name.clone(), max_length: t.max_length,
            replace: existing.is_some(), secure: Some(t.secure),
        });
        for v in &t.values {
            let replace = existing.is_some_and(|e| e.values.iter().any(|old| old.id == v.id));
            changes.push(Change::SaveCodeValue { subject: t.subject, code_id: t.id.clone(), value: v.clone(), replace });
            if replace && v.parent_id.is_none() {
                changes.push(Change::SetCodeValueParent { subject: t.subject, code_id: t.id.clone(), id: v.id.clone(), parent_id: None });
            }
        }
        changes.push(order_values(t));
    }
    for a in assignments {
        let replace = current.assignments.iter().any(|row| row.subject == a.subject && row.subject_id == a.subject_id && row.code_id == a.code_id);
        changes.push(Change::AssignCode { subject: a.subject, subject_id: a.subject_id, code_id: a.code_id, value_id: a.value_id, replace });
    }
    if changes.is_empty() {
        return Err("The file holds no project, resource or role codes".into());
    }
    let mut notes = imported.warnings;
    notes.extend(skipped);
    Ok((Request { expected_revision, changes }, notes))
}

pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session> {
    stage_with(current, r, None)
}

fn order_values(code: &CodeType) -> Change {
    Change::OrderCodeValues {
        subject: code.subject,
        code_id: code.id.clone(),
        value_ids: code.values.iter().map(|value| value.id.clone()).collect(),
    }
}

/// The ordinary changes that make this project's code type equal the enterprise type: save the type, save
/// every value, give each its enterprise parent, then remove the project-only values (children first). A value
/// that is still assigned, or a type that no longer fits, refuses at the codes validation as for any change.
fn expand_enterprise(doc: &ProjectDocument, dictionary: &enterprise_codes::Saved, subject: Subject, id: &str) -> Result<Vec<Change>> {
    let source = dictionary
.code_type(subject, id)
.ok_or_else(|| format!("The enterprise dictionary has no {} code type {id}", subject.label()))?;
    let own = Codes::read(doc)?;
    let existing = own.code_type(subject, id);
    let mut changes = vec![Change::SaveCodeType {
        subject, id: id.into(), name: source.name.clone(), max_length: source.max_length,
        replace: existing.is_some(), secure: Some(source.secure),
    }];
    for value in &source.values {
        let replace = existing.is_some_and(|row| row.values.iter().any(|v| v.id == value.id));
        let mut copy = value.clone();
        copy.parent_id = None;
        changes.push(Change::SaveCodeValue { subject, code_id: id.into(), value: copy, replace });
    }
    changes.push(Change::SetCodeDefault { subject, code_id: id.into(), value_id: source.default_value_id.clone() });
    for value in &source.values {
        if value.parent_id.is_some() || existing.is_some() {
            changes.push(Change::SetCodeValueParent { subject, code_id: id.into(), id: value.id.clone(), parent_id: value.parent_id.clone() });
        }
    }
    if let Some(row) = existing {
        let mut gone: Vec<&CodeValue> = row.values.iter().filter(|v| !source.values.iter().any(|s| s.id == v.id)).collect();
        while !gone.is_empty() {
            let leaf = gone
.iter()
.position(|v| !gone.iter().any(|other| other.parent_id.as_deref() == Some(v.id.as_str())))
.ok_or("Project code values form a cycle")?;
            let value = gone.remove(leaf);
            changes.push(Change::RemoveCodeValue { subject, code_id: id.into(), id: value.id.clone() });
        }
    }
    changes.push(order_values(source));
    Ok(changes)
}

/// The ordinary changes that copy the enterprise type `id` of `subject` into this project (the desktop's Copy to
/// this project): the same expansion the reviewed codes Preview makes for `use_enterprise_code_type`, for a caller
/// that stages ordinary changes itself. Read-only; a missing type refuses in words.
pub fn enterprise_copy_changes(doc: &ProjectDocument, dictionary: &enterprise_codes::Saved, subject: Subject, id: &str) -> Result<Vec<Change>> {
    expand_enterprise(doc, dictionary, subject, id)
}

/// Why the request needs the access item edit_secure_codes beyond what the project's own records show: it
/// copies an enterprise code type that is marked secure.
pub fn enterprise_secure_reason(dictionary: &enterprise_codes::Saved, request: &Request) -> Option<String> {
    request.changes.iter().find_map(|change| match change {
        Change::UseEnterpriseCodeType { subject, id, .. } if dictionary.code_type(*subject, id).is_some_and(|row| row.secure) => {
            Some(format!("it copies the secure enterprise {} code type {id}", subject.label()))
        }
        _ => None,
    })
}

/// `stage`, resolving `use_enterprise_code_type` changes against the enterprise dictionary read in the same
/// step (a request that uses one without a dictionary refuses). Each use is expanded against the project as the
/// earlier changes of the same request leave it.
pub fn stage_with(current: ProjectRevision, r: &Request, dictionary: Option<&enterprise_codes::Saved>) -> Result<Session> {
    let mut r = r.clone();
    if r.changes.iter().any(|change| matches!(change, Change::UseEnterpriseCodeType { .. })) {
        let dictionary = dictionary.ok_or("The enterprise code dictionary is unavailable here")?;
        if r.changes.iter().any(|change| matches!(change, Change::UndoLatest)) {
            return Err("Undo the latest reviewed code change on its own".into());
        }
        let mut doc = current.state.document.clone();
        let mut expanded = vec![];
        for change in std::mem::take(&mut r.changes) {
            let steps = match change {
                Change::UseEnterpriseCodeType { subject, id, expected_dictionary_revision } => {
                    if expected_dictionary_revision.is_some_and(|revision| dictionary.revision != revision) {
                        return Err("The enterprise dictionary changed. Reload it and review the copy again.".into());
                    }
                    expand_enterprise(&doc, dictionary, subject, &id)?
                }
                other => vec![other],
            };
            let mut codes = Codes::read(&doc)?;
            for step in steps.iter().cloned() {
                apply_one(&doc, &mut codes, step)?;
            }
            doc.structure_codes = codes.records()?;
            expanded.extend(steps);
        }
        r.changes = expanded;
    }
    let r = &r;
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one code change; use codes-report for a read-only view".into());
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before code editing".into());
    }
    s.execute(Command::EditStructureCodes { changes: r.changes.clone() })?;
    Ok(s)
}

fn subject_name(doc: &ProjectDocument, subject: Subject, id: &str) -> Value {
    match subject {
        Subject::Project => json!(doc.name),
        Subject::Resource => doc.resource_directory.iter().find(|r| r.id == id).map_or(Value::Null, |r| json!(r.name)),
        Subject::Role => doc
.resource_details
.iter()
.find(|r| r.get("kind").and_then(Value::as_str) == Some("sam_resource_role_v1") && r.get("id").and_then(Value::as_str) == Some(id))
.and_then(|r| r.get("name").cloned())
.unwrap_or(Value::Null),
        Subject::Assignment => match sam_domain::assignment_codes::split(id) {
            Some((activity_id, resource_id)) => json!(format!(
                "{activity_id} / {}",
                doc.resource_directory.iter().find(|r| r.id == resource_id).map_or(resource_id, |r| r.name.as_str())
)),
            None => Value::Null,
        },
    }
}

/// Root-first value IDs from the top of the hierarchy down to `id`.
fn path(code: &CodeType, id: &str) -> Vec<String> {
    let mut path = vec![];
    let mut cursor = Some(id.to_owned());
    while let Some(value) = cursor.and_then(|id| code.values.iter().find(|v| v.id == id)) {
        if path.contains(&value.id) || path.len() > code.values.len() {
            break;
        }
        path.push(value.id.clone());
        cursor = value.parent_id.clone();
    }
    path.reverse();
    path
}

/// Read-only view of the code types (with each value's hierarchy path), the assignments with
/// current names, and what Undo would restore.
pub fn report(s: &Session) -> Result<Value> {
    // An imported project shows the project codes its file holds.
    let shown = crate::resource_copy::view_document(s.document());
    let doc: &ProjectDocument = &shown;
    let codes = match Codes::read(doc) {
        Ok(codes) => codes,
        Err(error) => return Ok(json!({"scope": sc::SCOPE, "unavailable": error, "records_retained": doc.structure_codes.len()})),
    };
    let types: Vec<Value> = codes
.types
.iter()
.map(|code| {
            let values: Vec<Value> = code
.values
.iter()
.map(|v| {
                    // 1-based place among the values that share its parent (CODES-3 order).
                    let position = code.values.iter().filter(|o| o.parent_id == v.parent_id).position(|o| o.id == v.id).map_or(0, |p| p + 1);
                    json!({"id": v.id, "name": v.name, "description": v.description, "parent_id": v.parent_id, "path": path(code, &v.id), "position": position})
                })
.collect();
            {
            let position = codes.types.iter().filter(|t| t.subject == code.subject).position(|t| t.id == code.id).map_or(0, |p| p + 1);
            let mut row = json!({"subject": code.subject, "id": code.id, "name": code.name, "max_length": code.max_length, "position": position, "values": values});
            if code.secure {
                row["secure"] = json!(true);
            }
            if let Some(id) = &code.default_value_id {
                row["default_value_id"] = json!(id);
            }
            row
        }
        })
.collect();
    let assignments: Vec<Value> = codes
.assignments
.iter()
.map(|a| {
            let code = codes.code_type(a.subject, &a.code_id);
            let value = code.and_then(|c| c.values.iter().find(|v| v.id == a.value_id));
            json!({
                "subject": a.subject, "subject_id": a.subject_id, "subject_name": subject_name(doc, a.subject, &a.subject_id),
                "code_id": a.code_id, "code_name": code.map(|c| &c.name), "value_id": a.value_id,
                "value_name": value.map(|v| &v.name), "value_path": code.map(|c| path(c, &a.value_id)),
            })
        })
.collect();
    let undo = match &codes.undo {
        None => json!({"available": false}),
        Some(undo) => json!({
            "available": codes.current_sha256()? == undo.after_sha256,
            "restores": undo.before.records()?,
        }),
    };
    let assignment_rows = assignment_rows(doc, &codes);
    Ok(json!({
        "scope": sc::SCOPE,
        "limits": {"code_types_per_subject": sc::MAX_CODE_TYPES_PER_SUBJECT, "values_per_project": sc::MAX_VALUES},
        "project_id": doc.input.project.id,
        "code_types": types,
        "assignments": assignments,
        "assignment_codes": assignment_rows,
        "undo": undo,
    }))
}

/// Every local resource assignment with its assignment code values (names and value paths), in activity order.
/// Empty when the project has no assignment code type, so a project without them reports as before.
fn assignment_rows(doc: &ProjectDocument, codes: &Codes) -> Vec<Value> {
    if !codes.types.iter().any(|t| t.subject == Subject::Assignment) {
        return vec![];
    }
    sam_domain::assignment_codes::view(doc, codes)
.into_iter()
.map(|row| {
            let values: Vec<Value> = row
.values
.iter()
.map(|(code_id, value_id)| {
                    let code = codes.code_type(Subject::Assignment, code_id);
                    let value = code.and_then(|c| c.values.iter().find(|v| &v.id == value_id));
                    json!({"code_id": code_id, "code_name": code.map(|c| &c.name), "value_id": value_id,
                        "value_name": value.map(|v| &v.name), "value_path": code.map(|c| path(c, value_id))})
                })
.collect();
            json!({"activity_id": row.activity_id, "resource_id": row.resource_id, "values": values})
        })
.collect()
}

pub fn preview(s: &Session) -> Result<Preview> {
    preview_with_dictionary(s, None)
}

pub fn preview_with_dictionary(s: &Session, dictionary_revision: Option<i64>) -> Result<Preview> {
    let mut codes_report = report(s)?;
    if let Some(revision) = dictionary_revision {
        codes_report["enterprise_dictionary_revision"] = json!(revision);
    }
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(s.revision(), s.state(), &codes_report)).map_err(|e| e.to_string())?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, codes_report, preview_sha256 })
}

fn code_mut<'a>(codes: &'a mut Codes, subject: Subject, id: &str) -> Result<&'a mut CodeType> {
    codes
.types
.iter_mut()
.find(|row| row.subject == subject && row.id == id)
.ok_or_else(|| format!("Unknown {} code type {id}", subject.label()))
}

fn apply_one(doc: &ProjectDocument, codes: &mut Codes, change: Change) -> Result<()> {
    match change {
        Change::SaveCodeType { subject, id, name, max_length, replace, secure } => {
            let index = codes.types.iter().position(|row| row.subject == subject && row.id == id);
            if index.is_some() != replace {
                return Err("Choose a new code type ID or explicitly replace an existing code type".into());
            }
            match index {
                Some(i) => {
                    codes.types[i].name = name;
                    codes.types[i].max_length = max_length;
                    if let Some(flag) = secure {
                        codes.types[i].secure = flag;
                    }
                }
                None => codes.types.push(CodeType { subject, id, name, max_length, values: vec![], secure: secure.unwrap_or(false), default_value_id: None }),
            }
        }
        Change::RemoveCodeType { subject, id } => {
            let i = codes
.types
.iter()
.position(|row| row.subject == subject && row.id == id)
.ok_or_else(|| format!("Unknown {} code type {id}", subject.label()))?;
            if !codes.types[i].values.is_empty() {
                return Err("Remove this code type's values explicitly before removing the code type".into());
            }
            codes.types.remove(i);
        }
        Change::SaveCodeValue { subject, code_id, mut value, replace } => {
            let code = code_mut(codes, subject, &code_id)?;
            let i = code.values.iter().position(|v| v.id == value.id);
            if i.is_some() != replace {
                return Err("Choose a new value ID or explicitly replace an existing value".into());
            }
            match i {
                Some(i) => {
                    if value.parent_id.is_none() {
                        value.parent_id.clone_from(&code.values[i].parent_id);
                    }
                    code.values[i] = value;
                }
                None => code.values.push(value),
            }
        }
        Change::SetCodeValueParent { subject, code_id, id, parent_id } => {
            let code = code_mut(codes, subject, &code_id)?;
            let value = code.values.iter_mut().find(|v| v.id == id).ok_or_else(|| format!("Unknown value {id}"))?;
            value.parent_id = parent_id;
        }
        Change::RemoveCodeValue { subject, code_id, id } => {
            if codes.assignments.iter().any(|a| a.subject == subject && a.code_id == code_id && a.value_id == id) {
                return Err("Clear or replace the assignments of this code value before removing it".into());
            }
            let code = code_mut(codes, subject, &code_id)?;
            let i = code.values.iter().position(|v| v.id == id).ok_or_else(|| format!("Unknown value {id}"))?;
            if code.values.iter().any(|v| v.parent_id.as_deref() == Some(id.as_str())) {
                return Err("Move or remove child code values before removing their parent".into());
            }
            code.values.remove(i);
        }
        Change::MoveCodeType { subject, id, direction } => sc::move_type(&mut codes.types, subject, &id, direction)?,
        Change::MoveCodeValue { subject, code_id, id, direction } => sc::move_value(code_mut(codes, subject, &code_id)?, &id, direction)?,
        Change::SetCodeDefault { subject, code_id, value_id } => {
            code_mut(codes, subject, &code_id)?.default_value_id = value_id;
        }
        Change::ApplyCodeDefaults { subject, subject_id } => {
            if subject == Subject::Assignment || !sc::subject_exists(doc, subject, &subject_id) {
                return Err(format!("Choose an existing {} to apply code defaults", subject.label()));
            }
            let assigned: std::collections::BTreeSet<_> = codes.assignments.iter()
.filter(|row| row.subject == subject && row.subject_id == subject_id)
.map(|row| row.code_id.as_str()).collect();
            let defaults: Vec<_> = codes.types.iter()
.filter(|row| row.subject == subject && !assigned.contains(row.id.as_str()))
.filter_map(|row| Some(Assignment {
                    subject, subject_id: subject_id.clone(), code_id: row.id.clone(), value_id: row.default_value_id.clone()?,
                })).collect();
            codes.assignments.extend(defaults);
        }
        Change::OrderCodeValues { subject, code_id, value_ids } => {
            let code = code_mut(codes, subject, &code_id)?;
            let mut positions = std::collections::BTreeMap::new();
            for (index, id) in value_ids.iter().enumerate() {
                if positions.insert(id.as_str(), index).is_some() || !code.values.iter().any(|value| &value.id == id) {
                    return Err(format!("Unknown or repeated value {id} in code order for {code_id}"));
                }
            }
            code.values.sort_by_key(|value| positions.get(value.id.as_str()).copied().unwrap_or(usize::MAX));
        }
        Change::AssignCode { subject, subject_id, code_id, value_id, replace } => {
            if !sc::subject_exists(doc, subject, &subject_id) {
                return Err(match subject {
                    Subject::Project => "Project code assignment must name this project's ID".into(),
                    Subject::Assignment => format!("Unknown assignment {subject_id}; name it as <activity ID>/<resource ID> for a local resource assignment"),
                    _ => format!("Unknown {} {subject_id}", subject.label()),
                });
            }
            let index = codes
.assignments
.iter()
.position(|a| a.subject == subject && a.subject_id == subject_id && a.code_id == code_id);
            if index.is_some() != replace {
                return Err(format!(
                    "Assign a new {}/code type pair or explicitly replace its existing value",
                    subject.label()
));
            }
            let row = Assignment { subject, subject_id, code_id, value_id };
            match index {
                Some(i) => codes.assignments[i] = row,
                None => codes.assignments.push(row),
            }
        }
        Change::ClearCode { subject, subject_id, code_id } => {
            let i = codes
.assignments
.iter()
.position(|a| a.subject == subject && a.subject_id == subject_id && a.code_id == code_id)
.ok_or_else(|| format!("No {} code value for this exact {}/code type pair", subject.label(), subject.label()))?;
            codes.assignments.remove(i);
        }
        Change::UseEnterpriseCodeType { .. } => {
            return Err("Copy an enterprise code type through the reviewed codes Preview, which reads the enterprise dictionary".into())
        }
        Change::UndoLatest => return Err("Undo the latest reviewed code change on its own".into()),
    }
    Ok(())
}

/// Apply one reviewed batch, or undo the latest one. Full document validation follows in
/// the Session command, so a batch that leaves an invalid state changes nothing.
pub fn apply(doc: &mut ProjectDocument, changes: Vec<Change>) -> Result<()> {
    let mut codes = Codes::read(doc)?;
    sc::validate_codes(doc, &codes)?;
    if matches!(changes.as_slice(), [Change::UndoLatest]) {
        let undo = codes.undo.take().ok_or("No reviewed code change to undo")?;
        if codes.current_sha256()? != undo.after_sha256 {
            return Err("Codes changed since the latest reviewed change; Undo is unavailable".into());
        }
        // A resource or role deleted and added again, or edited, is not the stored record the
        // earlier assignment named: refuse rather than attach the value to it silently.
        if sc::assigned_identities(doc, &undo.before) != undo.subjects {
            return Err("Undo cannot restore the earlier codes: a resource or role they name was removed, replaced or edited since the latest reviewed change".into());
        }
        sc::validate_codes(doc, &undo.before)
.map_err(|error| format!("Undo cannot restore the earlier codes: {error}"))?;
        doc.structure_codes = undo.before.records()?;
        return Ok(());
    }
    let before = Codes { types: codes.types.clone(), assignments: codes.assignments.clone(), undo: None };
    for change in changes {
        apply_one(doc, &mut codes, change)?;
    }
    if codes.types == before.types && codes.assignments == before.assignments {
        return Ok(());
    }
    // them before this edit), and the export writes the changed rows.
    sc::validate_codes(doc, &codes)?;
    let subjects = sc::assigned_identities(doc, &before);
    codes.undo = Some(Box::new(Undo { after_sha256: codes.current_sha256()?, before, subjects }));
    doc.structure_codes = codes.records()?;
    Ok(())
}

/// How each enterprise code type compares with this project's own: `not_used`, `same` or `differs`, plus the
/// project's types the enterprise dictionary does not have (`project_only`). Read-only.
pub fn enterprise_comparison(doc: &ProjectDocument, dictionary: &enterprise_codes::Saved) -> Result<Value> {
    let own = Codes::read(doc)?;
    let mut rows: Vec<Value> = dictionary
.types
.iter()
.map(|source| {
            let state = match own.code_type(source.subject, &source.id) {
                None => "not_used",
                Some(row) if row == source => "same",
                Some(_) => "differs",
            };
            json!({"subject": source.subject, "id": source.id, "name": source.name, "state": state})
        })
.collect();
    rows.extend(own.types.iter().filter(|row| dictionary.code_type(row.subject, &row.id).is_none()).map(|row| {
        json!({"subject": row.subject, "id": row.id, "name": row.name, "state": "project_only"})
    }));
    Ok(json!({"revision": dictionary.revision, "types": rows}))
}

/// `report`, plus how the project's code types compare with the enterprise dictionary.
pub fn report_with_enterprise(s: &Session, dictionary: &enterprise_codes::Saved) -> Result<Value> {
    let mut value = report(s)?;
    if value.get("unavailable").is_none() {
        value["enterprise"] = enterprise_comparison(s.document(), dictionary)?;
    }
    Ok(value)
}

/// The reviewed enterprise dictionary workflow (Preview names every change, Commit saves only the same Preview),
/// shared by SQLite and the shared server. Same shape as the currency dictionary.
pub mod enterprise {
    use crate::lan::PreviewCommit;
    use sam_domain::enterprise_codes::{Change, Saved};
    #[cfg(feature = "local-store")]
    use sam_storage::Workspace;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    pub struct Request {
        pub change: Change,
    }

    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
    pub struct Preview {
        pub before: Saved,
        pub after: Saved,
        pub lines: Vec<String>,
        pub preview_sha256: String,
    }

    /// Bind the request and the exact before and after (object keys sorted).
    pub fn identity(request: &Request, before: &Saved, after: &Saved) -> Result<String, String> {
        let mut input = serde_json::to_value(("sam-enterprise-codes-preview-v1", request, before, after)).map_err(|e| e.to_string())?;
        input.sort_all_objects();
        Ok(sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?))
    }

    #[cfg(feature = "local-store")]
    pub fn read(workspace: &Workspace) -> Result<Saved, String> {
        workspace.enterprise_codes()
    }

    /// Review a request against the given saved dictionary (no storage access, nothing saved).
    pub fn preview_against(before: &Saved, request: &Request) -> Result<Preview, String> {
        let plan = before.plan(&request.change)?;
        let preview_sha256 = identity(request, before, &plan.after)?;
        Ok(Preview { before: before.clone(), after: plan.after, lines: plan.lines, preview_sha256 })
    }

    #[cfg(feature = "local-store")]
    pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
        preview_against(&workspace.enterprise_codes()?, request)
    }

    /// Save the reviewed change; if the recomputed Preview differs from the approved one nothing is saved.
    #[cfg(feature = "local-store")]
    pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<Saved, String> {
        let current = preview(workspace, &commit.request)?;
        if current.preview_sha256 != commit.preview_sha256 {
            return Err("The enterprise code dictionary changed since this Preview. Review the change again. Nothing was saved.".into());
        }
        workspace.apply_enterprise_codes(commit.request.change)
    }
}
