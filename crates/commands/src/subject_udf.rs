//! Reviewed user-defined fields of every subject area except Activities (projects, WBS,
//! resources, resource assignments, activity steps, step templates, issues, risks, expenses and
//! work products and documents): one Request, Preview and Commit
//! shared by SQLite and Axum/PostgreSQL. A batch is one Session command, so it applies
//! atomically; a committed batch keeps the earlier fields for durable undo of the latest
//! reviewed change while the project is still at the revision that change saved.
use crate::{Command, Result, Session, lan::ProjectRevision};
use sam_domain::{
    subject_udf::{self as su, DataType, Definition, FieldValue, Fields, Subject, Undo},
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};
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
    SaveField { subject: Subject, id: String, name: String, data_type: DataType, replace: bool },
    RemoveField { subject: Subject, id: String },
    SetValue { subject: Subject, subject_id: String, field_id: String, value: String, replace: bool },
    ClearValue { subject: Subject, subject_id: String, field_id: String },
    SetDefault { subject: Subject, field_id: String, value: Option<String> },
    ApplyDefault { subject: Subject, subject_id: String, field_id: String },
    UndoLatest,
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub udf_report: Value,
    pub preview_sha256: String,
}

pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one field change; use udf-report for a read-only view".into());
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before field editing".into());
    }
    s.execute(Command::EditSubjectUdfs { changes: r.changes.clone(), revision: current.revision })?;
    Ok(s)
}

fn subject_name(doc: &ProjectDocument, subject: Subject, id: &str) -> Value {
    su::subjects(doc, subject).into_iter().find(|(key, _)| key == id).map_or(Value::Null, |(_, name)| json!(name))
}

/// Why Undo is or is not available on this state at this revision.
fn undo_state(fields: &Fields, revision: i64) -> Result<std::result::Result<&Undo, &'static str>> {
    let Some(undo) = &fields.undo else { return Ok(Err("No reviewed field change to undo")) };
    if undo.revision != revision {
        return Ok(Err("The project was saved again after the latest reviewed field change; Undo is unavailable"));
    }
    if fields.current_sha256()? != undo.after_sha256 {
        return Ok(Err("Fields changed since the latest reviewed change; Undo is unavailable"));
    }
    Ok(Ok(undo))
}

/// Read-only view of the field definitions, the values with current subject and field names,
/// and what Undo would restore.
pub fn report(s: &Session) -> Result<Value> {
    // An imported project shows the project and WBS fields its file holds.
    let shown = crate::resource_copy::view_document(s.document());
    let doc: &ProjectDocument = &shown;
    // A staged change is saved as the next revision, so its Preview reports Undo as the saved
    // project will; a project read from a store is reported at its own revision.
    let revision = if s.dirty() { s.revision().checked_add(1).ok_or("Project revisions exhausted")? } else { s.revision() };
    let fields = match Fields::read(doc) {
        Ok(fields) => fields,
        Err(error) => return Ok(json!({"scope": su::SCOPE, "unavailable": error, "records_retained": doc.subject_udfs.len()})),
    };
    let definitions: Vec<Value> = fields
.definitions
.iter()
.map(|d| {
            let count = fields.values.iter().filter(|v| v.subject == d.subject && v.field_id == d.id).count();
            let mut row = json!({"subject": d.subject, "id": d.id, "name": d.name, "data_type": d.data_type, "values": count});
            if let Some(default) = &d.default_value {
                row["default_value"] = json!(default);
            }
            row
        })
.collect();
    let values: Vec<Value> = fields
.values
.iter()
.map(|v| {
            let definition = fields.definition(v.subject, &v.field_id);
            json!({
                "subject": v.subject, "subject_id": v.subject_id, "subject_name": subject_name(doc, v.subject, &v.subject_id),
                "field_id": v.field_id, "field_name": definition.map(|d| &d.name),
                "data_type": definition.map(|d| d.data_type), "value": v.value,
            })
        })
.collect();
    let undo = match undo_state(&fields, revision)? {
        Ok(undo) => json!({"available": true, "revision": undo.revision, "restores": undo.before.records()?}),
        Err(reason) if fields.undo.is_some() => json!({"available": false, "reason": reason}),
        Err(_) => json!({"available": false}),
    };
    Ok(json!({
        "scope": su::SCOPE,
        "limits": {"fields_per_subject": su::MAX_FIELDS_PER_SUBJECT, "values_per_project": su::MAX_VALUES, "text_characters": su::MAX_TEXT_CHARS},
        "project_id": doc.input.project.id,
        "revision": revision,
        "fields": definitions,
        "values": values,
        "undo": undo,
    }))
}

pub fn preview(s: &Session) -> Result<Preview> {
    let udf_report = report(s)?;
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(s.revision(), s.state(), &udf_report)).map_err(|e| e.to_string())?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, udf_report, preview_sha256 })
}

fn apply_one(doc: &ProjectDocument, fields: &mut Fields, change: Change) -> Result<()> {
    match change {
        Change::SaveField { subject, id, name, data_type, replace } => {
            let index = fields.definitions.iter().position(|d| d.subject == subject && d.id == id);
            if index.is_some() != replace {
                return Err(format!("Choose a new {} field ID or explicitly replace an existing field", subject.label()));
            }
            match index {
                Some(i) if fields.definitions[i].data_type != data_type => {
                    return Err("Existing field types stay fixed; clear its values and remove the field before creating it with another type".into());
                }
                Some(i) => fields.definitions[i].name = name,
                None => fields.definitions.push(Definition { subject, id, name, data_type, default_value: None }),
            }
        }
        Change::RemoveField { subject, id } => {
            let i = fields
.definitions
.iter()
.position(|d| d.subject == subject && d.id == id)
.ok_or_else(|| format!("Unknown {} field {id}", subject.label()))?;
            if fields.values.iter().any(|v| v.subject == subject && v.field_id == id) {
                return Err("Clear every value of this field before removing it".into());
            }
            fields.definitions.remove(i);
        }
        Change::SetValue { subject, subject_id, field_id, value, replace } => {
            if !su::subject_exists(doc, subject, &subject_id) {
                return Err(su::unknown_subject(doc, subject, &subject_id));
            }
            let definition = fields
.definition(subject, &field_id)
.ok_or_else(|| format!("Unknown {} field {field_id}", subject.label()))?;
            su::check_value(definition.data_type, &value)?;
            let index = fields
.values
.iter()
.position(|v| v.subject == subject && v.subject_id == subject_id && v.field_id == field_id);
            if index.is_some() != replace {
                return Err(format!("Set a new {}/field pair or explicitly replace its existing value", subject.label()));
            }
            let row = FieldValue { subject, subject_id, field_id, value };
            match index {
                Some(i) => fields.values[i] = row,
                None => fields.values.push(row),
            }
        }
        Change::ClearValue { subject, subject_id, field_id } => {
            let i = fields
.values
.iter()
.position(|v| v.subject == subject && v.subject_id == subject_id && v.field_id == field_id)
.ok_or_else(|| format!("No {} field value for this exact {}/field pair", subject.label(), subject.label()))?;
            fields.values.remove(i);
        }
        Change::SetDefault { subject, field_id, value } => {
            let definition = fields.definitions.iter_mut().find(|row| row.subject == subject && row.id == field_id)
.ok_or_else(|| format!("Unknown {} field {field_id}", subject.label()))?;
            if let Some(value) = &value {
                su::check_default(definition.data_type, value)?;
            }
            definition.default_value = value;
        }
        Change::ApplyDefault { subject, subject_id, field_id } => {
            let value = fields.definition(subject, &field_id).and_then(|row| row.default_value.clone())
.ok_or_else(|| format!("No default for {} field {field_id}", subject.label()))?;
            apply_one(doc, fields, Change::SetValue { subject, subject_id, field_id, value, replace: false })?;
        }
        Change::UndoLatest => return Err("Undo the latest reviewed field change on its own".into()),
    }
    Ok(())
}

/// Apply one reviewed batch staged on `revision`, or undo the latest one. Full document
/// validation follows in the Session command, so a batch that leaves an invalid state
/// changes nothing.
pub fn apply(doc: &mut ProjectDocument, changes: Vec<Change>, revision: i64) -> Result<()> {
    let imported = doc.source_xer.is_some();
    let mut fields = Fields::read(doc)?;
    su::validate_fields(doc, &fields)?;
    if matches!(changes.as_slice(), [Change::UndoLatest]) {
        let undo = undo_state(&fields, revision)?.map_err(str::to_owned)?;
        let before = undo.before.clone();
        su::validate_fields(doc, &before).map_err(|error| format!("Undo cannot restore the earlier fields: {error}"))?;
        doc.subject_udfs = before.records()?;
        return Ok(());
    }
    let before = Fields { definitions: fields.definitions.clone(), values: fields.values.clone(), undo: None };
    for change in changes {
        apply_one(doc, &mut fields, change)?;
    }
    if fields.definitions == before.definitions && fields.values == before.values {
        return Ok(());
    }
    // before this edit); the export writes new fields and values and the changed cells of the file's own rows. Assignment,
    // step and other subjects' fields are not typed from the file, so a change to them is not written back.
    if imported
        && (fields.definitions.iter().any(|d| !matches!(d.subject, Subject::Project | Subject::Wbs | Subject::Resource | Subject::Assignment))
            || fields.values.iter().any(|v| !matches!(v.subject, Subject::Project | Subject::Wbs | Subject::Resource | Subject::Assignment)))
    {
        return Err("On an imported source project only project, WBS, resource and assignment fields are written back into its XER so far; the fields of other subjects are not, so nothing was changed.".into());
    }
    su::validate_fields(doc, &fields)?;
    let produced = revision.checked_add(1).ok_or("Project revisions exhausted")?;
    fields.undo = Some(Box::new(Undo { after_sha256: fields.current_sha256()?, before, revision: produced }));
    doc.subject_udfs = fields.records()?;
    Ok(())
}
