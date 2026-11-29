//! The custom-field tables of the standard IPMDAR Schedule Performance Dataset. The standard behaviour writes the
//! activity codes and activity fields as TaskCustomFieldDefinitions / Values, the project codes and project fields
//! as ProjectCustom..., the resource codes and resource fields as ResourceCustom..., each type or field numbered
//! FIELD_01.. in order (codes first, then fields), with Comments naming what it is: "Unsecure Code", "Secure Code",
//! "UdfText", "UdfNumber" or "UdfDate". Integer and Cost fields are
//! "UdfNumber" like Number (capops4 capture). The standard behaviour offers no Indicator field in the IPMDAR template
//! (capops7 capture, ROW91), so Indicator fields are left out without a notice; fields past FIELD_10 are left out and
//! named in a notice.
use crate::ipmdar::{CUSTOM, Rec, norm, put};
use sam_domain::{
    activity_codes::{ActivityCode, CodeAssignment},
    activity_udf::{self, FieldValue},
    structure_codes::{Codes, Subject as CodeSubject},
    subject_udf::{DataType, Fields, Subject as UdfSubject},
    workspace::ProjectDocument,
};
use serde_json::Value;
use std::collections::BTreeSet;

pub(crate) type Table = (&'static str, Vec<Rec>);

/// One numbered field: what it is called, what the standard behaviour says it is, and its values (owner ID, text).
struct Numbered {
    name: String,
    comment: &'static str,
    values: Vec<(String, String)>,
}

fn value_text(value: &Value) -> Option<String> {
    for key in ["text", "integer", "number", "value"] {
        match value.get(key) {
            Some(Value::String(s)) => return Some(s.clone()),
            Some(Value::Number(n)) => return Some(n.to_string()),
            _ => {}
        }
    }
    None
}
fn udf_comment(t: DataType) -> Option<&'static str> {
    match t {
        DataType::Text => Some("UdfText"),
        DataType::Number | DataType::Integer | DataType::Cost => Some("UdfNumber"),
        DataType::StartDate | DataType::FinishDate => Some("UdfDate"),
        DataType::Indicator => None,
    }
}
fn activity_type_comment(t: &activity_udf::DataType) -> Option<&'static str> {
    use activity_udf::DataType as D;
    match t {
        D::Text => Some("UdfText"),
        D::Number | D::Integer | D::Cost => Some("UdfNumber"),
        D::StartDate | D::FinishDate => Some("UdfDate"),
        _ => None,
    }
}
/// The standard behaviour writes a code value by its description ("Zone A level 1"), not its short name ("ZA1"); a value without a
/// description keeps its short name.
fn code_value_text(v: &sam_domain::activity_codes::CodeValue) -> String {
    [&v.description, &v.name, &v.id].into_iter().find(|t| !t.trim().is_empty()).cloned().unwrap_or_default()
}
fn code_comment(secure: bool) -> &'static str {
    if secure { "Secure Code" } else { "Unsecure Code" }
}

fn tables(prefix: &'static str, fields: Vec<Numbered>, owner_key: Option<&'static str>, notices: &mut Vec<String>, out: &mut Vec<Table>) {
    if fields.len() > CUSTOM.len() {
        notices.push(format!("{prefix} custom fields: {} of {} written; IPMDAR numbers FIELD_01 to FIELD_10 only.", CUSTOM.len(), fields.len()));
    }
    let (mut defs, mut values) = (Vec::new(), Vec::new());
    for (n, f) in fields.into_iter().take(CUSTOM.len()).enumerate() {
        let id = CUSTOM[n];
        let mut d = Rec::new();
        put(&mut d, "CustomFieldID", id);
        put(&mut d, "Name", norm(&f.name));
        put(&mut d, "Comments", f.comment);
        defs.push(d);
        for (owner, text) in f.values {
            // The standard behaviour writes a date as the day alone and a number without trailing zeros (250.5, 5; evidence zip).
            let text = match f.comment {
                "UdfDate" => text.split(' ').next().unwrap_or_default().to_owned(),
                "UdfNumber" if text.contains('.') => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
                _ => text,
            };
            let text = norm(&text);
            if text.is_empty() {
                continue;
            }
            let mut v = Rec::new();
            put(&mut v, "CustomFieldID", id);
            if let Some(key) = owner_key {
                put(&mut v, key, owner);
            }
            put(&mut v, "Value", text);
            values.push(v);
        }
    }
    let def_name: &'static str = match prefix {
        "Project" => "ProjectCustomFieldDefinitions",
        "Task" => "TaskCustomFieldDefinitions",
        _ => "ResourceCustomFieldDefinitions",
    };
    let val_name: &'static str = match prefix {
        "Project" => "ProjectCustomFieldValues",
        "Task" => "TaskCustomFieldValues",
        _ => "ResourceCustomFieldValues",
    };
    if let Some(key) = owner_key {
        values.sort_by(|a, b| {
            let k = |r: &Rec| (r.get(key).and_then(Value::as_str).unwrap_or_default().to_owned(), r.get("CustomFieldID").and_then(Value::as_str).unwrap_or_default().to_owned());
            k(a).cmp(&k(b))
        });
    }
    if !defs.is_empty() {
        out.push((def_name, defs));
    }
    if !values.is_empty() {
        out.push((val_name, values));
    }
}

/// The six custom-field tables for the project, its activities and its resources. `resources` are the resource IDs
/// the dataset lists; a value of any other resource is left out (it would break the resource key).
pub(crate) fn custom_fields(doc: &ProjectDocument, resources: &BTreeSet<String>, notices: &mut Vec<String>) -> Result<Vec<Table>, String> {
    let mut out: Vec<Table> = Vec::new();
    let activities: BTreeSet<&str> = doc.input.activities.iter().map(|a| a.id.as_str()).collect();
    let code_types: Vec<ActivityCode> = doc.activity_code_directory.iter().filter(|v| ActivityCode::recognized(v)).map(ActivityCode::read).collect::<Result<_, _>>()?;
    let code_values: Vec<CodeAssignment> = doc.activity_code_assignments.iter().filter(|v| CodeAssignment::recognized(v)).map(CodeAssignment::read).collect::<Result<_, _>>()?;
    let fields = doc.activity_udf_definitions.iter().filter(|v| activity_udf::Definition::recognized(v)).map(activity_udf::Definition::read).collect::<Result<Vec<_>, _>>()?;
    let field_values: Vec<FieldValue> = doc.activity_udf_values.iter().filter(|v| FieldValue::recognized(v)).map(FieldValue::read).collect::<Result<_, _>>()?;

    // Activities: codes, then fields.
    let mut task: Vec<Numbered> = Vec::new();
    for c in &code_types {
        let values = code_values
.iter()
.filter(|a| a.code_id == c.id && activities.contains(a.activity_id.as_str()))
.map(|a| (a.activity_id.clone(), c.values.iter().find(|v| v.id == a.value_id).map_or(a.value_id.clone(), code_value_text)))
.collect();
        task.push(Numbered { name: c.name.clone(), comment: code_comment(c.secure), values });
    }
    for d in &fields {
        let Some(comment) = activity_type_comment(&d.data_type) else {
            // The standard behaviour offers no Indicator field in the IPMDAR template and writes no definition for one (capops7 capture,
            // ROW91): it is left out, and the standard behaviour says nothing about it.
            continue;
        };
        let values = field_values
.iter()
.filter(|v| v.field_id() == d.id && activities.contains(v.activity_id()))
.filter_map(|v| serde_json::to_value(v).ok().and_then(|j| value_text(&j)).map(|t| (v.activity_id().to_owned(), t)))
.collect();
        task.push(Numbered { name: d.name.clone(), comment, values });
    }
    tables("Task", task, Some("TaskID"), notices, &mut out);

    // Project and resource: structure codes, then subject fields.
    let codes = Codes::read(doc).ok();
    let udfs = Fields::read(doc).ok();
    for (prefix, code_subject, udf_subject, owner_key) in
        [("Project", CodeSubject::Project, UdfSubject::Project, None), ("Resource", CodeSubject::Resource, UdfSubject::Resource, Some("ResourceID"))]
    {
        let mut numbered: Vec<Numbered> = Vec::new();
        let keep = |owner: &str| owner_key.is_none() || resources.contains(owner);
        for t in codes.iter().flat_map(|c| c.types.iter()).filter(|t| t.subject == code_subject) {
            let values = codes
.iter()
.flat_map(|c| c.assignments.iter())
.filter(|a| a.subject == code_subject && a.code_id == t.id && keep(&a.subject_id))
.map(|a| (a.subject_id.clone(), t.values.iter().find(|v| v.id == a.value_id).map_or(a.value_id.clone(), code_value_text)))
.collect();
            numbered.push(Numbered { name: t.name.clone(), comment: code_comment(t.secure), values });
        }
        for d in udfs.iter().flat_map(|u| u.definitions.iter()).filter(|d| d.subject == udf_subject) {
            let Some(comment) = udf_comment(d.data_type) else {
                // Left out without a notice, as the standard behaviour does (see above).
                continue;
            };
            let values = udfs.iter().flat_map(|u| u.values.iter()).filter(|v| v.subject == udf_subject && v.field_id == d.id && keep(&v.subject_id)).map(|v| (v.subject_id.clone(), v.value.clone())).collect();
            numbered.push(Numbered { name: d.name.clone(), comment, values });
        }
        tables(prefix, numbered, owner_key, notices, &mut out);
    }
    Ok(out)
}
