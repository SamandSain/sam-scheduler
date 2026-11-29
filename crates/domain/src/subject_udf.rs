//! User-defined fields of every subject area except Activities, kept in a native SAM project
//! document: Projects, WBS, Resources, Resource Assignments, Activity Steps, Activity Step Templates,
//! Issues, Project Risks, Activity Expenses and Work Products and Documents. Field definitions per
//! subject and data type, one exact value per subject and field, and the state before the latest
//! reviewed change for durable undo. Activity fields keep their own records and commands
//! (`activity_udf`); this module never reads or writes them.
use crate::{activity_udf, workspace::ProjectDocument};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeSet;

pub const SCOPE: &str = "User-defined fields of the source subject areas other than Activities, kept in this native SAM project: projects, WBS elements, resources, resource assignments, activity steps, activity step template steps, issues, risks, activity expenses and work products and documents. Definitions per subject with a fixed data type (text, indicator, integer, number, cost, start_date, finish_date) and one exact value per subject and field. Edits run only through the reviewed fields Preview and Commit, with durable undo of the latest reviewed change while the project is still at the revision that change saved. Activity fields keep their own commands; enterprise-wide definitions, formulas, security and retained source schedule are outside this profile.";
/// Field definitions per subject (project, wbs or resource).
pub const MAX_FIELDS_PER_SUBJECT: usize = 64;
/// Values across every project, WBS and resource field of one project.
pub const MAX_VALUES: usize = 1000;
/// Text values: Unicode scalar values, no control characters (the local Activity Text bound).
pub const MAX_TEXT_CHARS: usize = 255;

pub const DEFINITION_KIND: &str = "sam_udf_definition_v1";
pub const VALUE_KIND: &str = "sam_udf_value_v1";
pub const UNDO_KIND: &str = "sam_udf_undo_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum Subject {
    Project,
    Wbs,
    Resource,
    /// A resource assignment, named `<activity ID>/<resource ID>` (as assignment codes name it).
    Assignment,
    /// An activity step (a step or a weighted step), named `<activity ID>/<step ID>`.
    Step,
    /// A step of a step template, named `<template ID>/<step ID>`.
    StepTemplate,
    Issue,
    Risk,
    Expense,
    /// A work product or document, named by its document ID.
    WorkProduct,
}
impl TryFrom<String> for Subject {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "project" => Ok(Self::Project),
            "wbs" => Ok(Self::Wbs),
            "resource" => Ok(Self::Resource),
            "assignment" => Ok(Self::Assignment),
            "step" => Ok(Self::Step),
            "step_template" => Ok(Self::StepTemplate),
            "issue" => Ok(Self::Issue),
            "risk" => Ok(Self::Risk),
            "expense" => Ok(Self::Expense),
            "work_product" => Ok(Self::WorkProduct),
            _ => Err(format!("Field subject must be project, wbs, resource, assignment, step, step_template, issue, risk, expense or work_product, not {value:?}; activity fields keep their own commands")),
        }
    }
}
impl Subject {
    pub const ALL: [Subject; 10] = [
        Subject::Project,
        Subject::Wbs,
        Subject::Resource,
        Subject::Assignment,
        Subject::Step,
        Subject::StepTemplate,
        Subject::Issue,
        Subject::Risk,
        Subject::Expense,
        Subject::WorkProduct,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Wbs => "WBS",
            Self::Resource => "resource",
            Self::Assignment => "resource assignment",
            Self::Step => "activity step",
            Self::StepTemplate => "step template step",
            Self::Issue => "issue",
            Self::Risk => "risk",
            Self::Expense => "expense",
            Self::WorkProduct => "work product",
        }
    }
    /// The subject area name (Enterprise, User Defined Fields).
    pub fn area(self) -> &'static str {
        match self {
            Self::Project => "Projects",
            Self::Wbs => "WBS",
            Self::Resource => "Resources",
            Self::Assignment => "Resource Assignments",
            Self::Step => "Activity Steps",
            Self::StepTemplate => "Activity Step Templates",
            Self::Issue => "Issues",
            Self::Risk => "Project Risks",
            Self::Expense => "Activity Expenses",
            Self::WorkProduct => "Work Products and Documents",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum DataType {
    Text,
    Indicator,
    Integer,
    Number,
    Cost,
    StartDate,
    FinishDate,
}
impl TryFrom<String> for DataType {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "text" => Ok(Self::Text),
            "indicator" => Ok(Self::Indicator),
            "integer" => Ok(Self::Integer),
            "number" => Ok(Self::Number),
            "cost" => Ok(Self::Cost),
            "start_date" => Ok(Self::StartDate),
            "finish_date" => Ok(Self::FinishDate),
            _ => Err(format!("Field type must be text, indicator, integer, number, cost, start_date or finish_date, not {value:?}")),
        }
    }
}

/// Parse a value under its field's data type. Every value is a JSON string; the accepted
/// spelling is the only spelling, so stored values compare exactly.
pub fn check_value(data_type: DataType, value: &str) -> Result<(), String> {
    match data_type {
        DataType::Text => {
            if value.chars().count() > MAX_TEXT_CHARS || value.chars().any(char::is_control) {
                return Err(format!("Text field values allow 0..{MAX_TEXT_CHARS} Unicode characters without control characters"));
            }
        }
        DataType::Indicator => {
            activity_udf::IndicatorColor::try_from(value.to_owned())?;
        }
        DataType::Integer => {
            activity_udf::Integer::try_from(value.to_owned())?;
        }
        DataType::Number => {
            activity_udf::Number::try_from(value.to_owned())?;
        }
        DataType::Cost => crate::udf::check_cost(value)?,
        DataType::StartDate => crate::udf::check_date("Start date", value)?,
        DataType::FinishDate => crate::udf::check_date("Finish date", value)?,
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub subject: Subject,
    pub id: String,
    pub name: String,
    pub data_type: DataType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
}

pub fn check_default(data_type: DataType, value: &str) -> Result<(), String> {
    if data_type == DataType::Cost {
        return Err("Cost fields do not support defaults in this profile.".into());
    }
    check_value(data_type, value)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldValue {
    pub subject: Subject,
    /// The project ID, a non-root WBS ID, a project Resource ID, `<activity>/<resource>` for an
    /// assignment, `<activity>/<step>` for a step, `<template>/<step>` for a template step, or the
    /// issue, risk, expense or document ID.
    pub subject_id: String,
    pub field_id: String,
    pub value: String,
}

/// Everything the reviewed fields workflow edits, plus the state before its latest change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub definitions: Vec<Definition>,
    pub values: Vec<FieldValue>,
    pub undo: Option<Box<Undo>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undo {
    /// Definitions and values exactly as they were before the latest reviewed change.
    pub before: Fields,
    /// Definitions and values that change produced; Undo requires them unchanged.
    pub after_sha256: String,
    /// The project revision that change saved. Undo requires the project still at it, so no
    /// save by any route (a delete and re-add, a rename, a recovery) happened in between.
    pub revision: i64,
}

const MALFORMED: &str = "Malformed project, WBS or resource field record; original retained";
pub const UNRECOGNIZED: &str = "Unrecognized project, WBS or resource field records are retained; field editing, WBS deletes and resource deletes are unavailable";

fn tagged<T: Serialize>(kind: &str, row: &T) -> Result<Value, String> {
    let mut value = serde_json::to_value(row).map_err(|e| e.to_string())?;
    value.as_object_mut().ok_or("Field record is not an object")?.insert("kind".into(), kind.into());
    Ok(value)
}
fn untagged<T: DeserializeOwned>(value: &Value) -> Result<T, String> {
    let mut object = value.as_object().cloned().ok_or(MALFORMED)?;
    object.remove("kind");
    serde_json::from_value(Value::Object(object)).map_err(|_| MALFORMED.into())
}

pub fn recognized(value: &Value) -> bool {
    matches!(value.get("kind").and_then(Value::as_str), Some(DEFINITION_KIND | VALUE_KIND | UNDO_KIND))
}

impl Fields {
    fn read_rows(rows: &[Value], allow_undo: bool) -> Result<Self, String> {
        let mut fields = Fields::default();
        for row in rows {
            match row.get("kind").and_then(Value::as_str) {
                Some(DEFINITION_KIND) => fields.definitions.push(untagged(row)?),
                Some(VALUE_KIND) => fields.values.push(untagged(row)?),
                Some(UNDO_KIND) if allow_undo => {
                    if fields.undo.is_some() {
                        return Err("A project keeps at most one field undo record".into());
                    }
                    let object = row.as_object().ok_or(MALFORMED)?;
                    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
                    if keys != BTreeSet::from(["kind", "before", "after_sha256", "revision"]) {
                        return Err(MALFORMED.into());
                    }
                    let before = object["before"].as_array().ok_or(MALFORMED)?;
                    let after_sha256 = object["after_sha256"].as_str().ok_or(MALFORMED)?;
                    if after_sha256.len() != 64 || !after_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(MALFORMED.into());
                    }
                    let revision = object["revision"].as_i64().filter(|r| *r >= 1).ok_or(MALFORMED)?;
                    fields.undo = Some(Box::new(Undo {
                        before: Fields::read_rows(before, false)?,
                        after_sha256: after_sha256.into(),
                        revision,
                    }));
                }
                Some(UNDO_KIND) => return Err(MALFORMED.into()),
                _ => return Err(UNRECOGNIZED.into()),
            }
        }
        Ok(fields)
    }
    /// All records, refusing any unrecognized record (it is retained, never rewritten).
    pub fn read(doc: &ProjectDocument) -> Result<Self, String> {
        Self::read_rows(&doc.subject_udfs, true)
    }
    /// template stays with its project when the others move to the workspace's Activity Step Templates).
    pub fn step_templates_with_values(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self
.values
.iter()
.filter(|v| v.subject == Subject::StepTemplate)
.filter_map(|v| v.subject_id.rsplit_once('/').map(|(template, _)| template.to_ascii_lowercase()))
.collect();
        if let Some(undo) = &self.undo {
            out.extend(undo.before.step_templates_with_values());
        }
        out
    }
    /// Stored order: definitions, then values, then the undo record.
    pub fn records(&self) -> Result<Vec<Value>, String> {
        let mut rows = self
.definitions
.iter()
.map(|row| tagged(DEFINITION_KIND, row))
.chain(self.values.iter().map(|row| tagged(VALUE_KIND, row)))
.collect::<Result<Vec<_>, _>>()?;
        if let Some(undo) = &self.undo {
            rows.push(serde_json::json!({
                "kind": UNDO_KIND,
                "before": undo.before.records()?,
                "after_sha256": undo.after_sha256,
                "revision": undo.revision,
            }));
        }
        Ok(rows)
    }
    /// Identity of the editable state (definitions and values, without the undo record).
    pub fn current_sha256(&self) -> Result<String, String> {
        let current = Fields { definitions: self.definitions.clone(), values: self.values.clone(), undo: None };
        Ok(crate::sha256(&serde_json::to_vec(&current.records()?).map_err(|e| e.to_string())?))
    }
    pub fn definition(&self, subject: Subject, id: &str) -> Option<&Definition> {
        self.definitions.iter().find(|row| row.subject == subject && row.id == id)
    }
}

fn text_of<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}
fn kind_is(row: &Value, kind: &str) -> bool {
    text_of(row, "kind") == Some(kind)
}

/// Whether the subject a field value names is in this project: the project itself, a WBS element
/// below the project root, a project resource, a local resource assignment, a step or weighted step,
/// a step of a step template, an issue, a risk, an expense, or a work product or document.
pub fn subject_exists(doc: &ProjectDocument, subject: Subject, id: &str) -> bool {
    match subject {
        Subject::Project => doc.input.project.id == id,
        Subject::Wbs => doc.input.wbs.iter().any(|w| w.id == id && w.parent.is_some()),
        Subject::Resource => doc.resource_directory.iter().any(|r| r.id == id),
        Subject::Assignment => crate::assignment_codes::exists(doc, id),
        Subject::Step => {
            let Some((activity, step)) = id.rsplit_once('/') else { return false };
            let same = |row: &Value| text_of(row, "activity_id") == Some(activity) && text_of(row, "id") == Some(step);
            doc.activity_steps.iter().any(same)
                || doc.activity_details.iter().any(|row| kind_is(row, "sam_weighted_step_v1") && same(row))
        }
        Subject::StepTemplate => {
            let Some((template, step)) = id.rsplit_once('/') else { return false };
            doc.activity_details.iter().any(|row| {
                kind_is(row, "sam_step_template_v1")
                    && text_of(row, "id") == Some(template)
                    && row.get("steps").and_then(Value::as_array).is_some_and(|steps| steps.iter().any(|s| text_of(s, "id") == Some(step)))
            })
        }
        Subject::Issue => crate::project_issues::edit_document(doc).is_ok_and(|rows| rows.iter().any(|r| r.id == id)),
        Subject::Risk => crate::risk::risks_of(doc).is_ok_and(|rows| rows.iter().any(|r| r.id == id)),
        Subject::Expense => crate::expenses::recognized_rows(doc).is_ok_and(|rows| rows.iter().any(|r| r.id == id)),
        Subject::WorkProduct => doc.activity_details.iter().any(|row| kind_is(row, "sam_work_product_v1") && text_of(row, "id") == Some(id)),
    }
}

pub fn unknown_subject(doc: &ProjectDocument, subject: Subject, id: &str) -> String {
    match subject {
        Subject::Project => "A project field value must name this project's ID".into(),
        Subject::Wbs if doc.input.wbs.iter().any(|w| w.id == id && w.parent.is_none()) => {
            "WBS field values name a WBS element below the project root; use a project field for the project itself".into()
        }
        Subject::Assignment | Subject::Step | Subject::StepTemplate if !id.contains('/') => format!(
            "A {} field value names {}",
            subject.label(),
            match subject {
                Subject::Assignment => "<activity ID>/<resource ID>",
                Subject::Step => "<activity ID>/<step ID>",
                _ => "<template ID>/<step ID>",
            }
),
        Subject::Wbs | Subject::Resource => format!("Unknown {} {id}", subject.label()),
        _ => format!("Unknown {} {id}; a {} that holds field values keeps them until they are cleared through the reviewed fields workflow, so it cannot be deleted before that", subject.label(), subject.label()),
    }
}

/// The subjects of one area as (subject ID, display name), in project order: the project, WBS
/// elements below the root, resources, resource assignments ("activity: resource"), steps and
/// weighted steps ("activity: step"), template steps ("template: step"), issues, risks, expenses
/// and work products and documents. Records the project cannot read are left out.
pub fn subjects(doc: &ProjectDocument, subject: Subject) -> Vec<(String, String)> {
    let activity = |id: &str| doc.activity_names.get(id).cloned().unwrap_or_else(|| id.to_owned());
    let resource = |id: &str| doc.resource_directory.iter().find(|r| r.id == id).map_or_else(|| id.to_owned(), |r| r.name.clone());
    match subject {
        Subject::Project => vec![(doc.input.project.id.clone(), doc.name.clone())],
        Subject::Wbs => doc
.input
.wbs
.iter()
.filter(|w| w.parent.is_some())
.map(|w| (w.id.clone(), doc.wbs_names.get(&w.id).cloned().unwrap_or_else(|| w.id.clone())))
.collect(),
        Subject::Resource => doc.resource_directory.iter().map(|r| (r.id.clone(), r.name.clone())).collect(),
        Subject::Assignment => {
            let mut out = vec![];
            for a in &doc.input.activities {
                for v in a.resources.iter().filter(|v| crate::assignments::ResourceAssignment::recognized(v)) {
                    if let Ok(row) = crate::assignments::ResourceAssignment::read(v) {
                        out.push((crate::assignment_codes::key(&a.id, &row.resource_id), format!("{}: {}", activity(&a.id), resource(&row.resource_id))));
                    }
                }
            }
            out
        }
        Subject::Step => {
            let mut out = vec![];
            let mut push = |row: &Value| {
                if let (Some(a), Some(id), Some(name)) = (text_of(row, "activity_id"), text_of(row, "id"), text_of(row, "name")) {
                    out.push((format!("{a}/{id}"), format!("{}: {name}", activity(a))));
                }
            };
            doc.activity_steps.iter().for_each(&mut push);
            doc.activity_details.iter().filter(|row| kind_is(row, "sam_weighted_step_v1")).for_each(&mut push);
            out
        }
        Subject::StepTemplate => {
            let mut out = vec![];
            for row in doc.activity_details.iter().filter(|row| kind_is(row, "sam_step_template_v1")) {
                let (Some(t), Some(tname)) = (text_of(row, "id"), text_of(row, "name")) else { continue };
                for step in row.get("steps").and_then(Value::as_array).into_iter().flatten() {
                    if let (Some(id), Some(name)) = (text_of(step, "id"), text_of(step, "name")) {
                        out.push((format!("{t}/{id}"), format!("{tname}: {name}")));
                    }
                }
            }
            out
        }
        Subject::Issue => crate::project_issues::edit_document(doc)
.map(|rows| rows.into_iter().map(|r| (r.id, r.title)).collect())
.unwrap_or_default(),
        Subject::Risk => crate::risk::risks_of(doc).map(|rows| rows.into_iter().map(|r| (r.id, r.name)).collect()).unwrap_or_default(),
        Subject::Expense => crate::expenses::recognized_rows(doc)
.map(|rows| rows.into_iter().map(|r| (r.id, format!("{}: {}", activity(&r.activity_id), r.name))).collect())
.unwrap_or_default(),
        Subject::WorkProduct => doc
.activity_details
.iter()
.filter(|row| kind_is(row, "sam_work_product_v1"))
.filter_map(|row| Some((text_of(row, "id")?.to_owned(), text_of(row, "name")?.to_owned())))
.collect(),
    }
}

/// Definitions, limits, value types and exact subject references against this project.
pub fn validate_fields(doc: &ProjectDocument, fields: &Fields) -> Result<(), String> {
    for subject in Subject::ALL {
        let (mut ids, mut names, mut count) = (BTreeSet::new(), BTreeSet::new(), 0usize);
        for row in fields.definitions.iter().filter(|row| row.subject == subject) {
            count += 1;
            crate::expenses::identity_named(&row.id, "Field")?;
            if row.name.is_empty() || row.name.len() > 256 || row.name.trim() != row.name || row.name.chars().any(char::is_control) {
                return Err("Field names require 1..256 UTF-8 bytes without outer whitespace or controls".into());
            }
            if !ids.insert(row.id.to_ascii_lowercase()) || !names.insert(row.name.to_lowercase()) {
                return Err(format!("Duplicate {} field ID or name (ignoring case)", subject.label()));
            }
            if let Some(value) = &row.default_value {
                check_default(row.data_type, value)?;
            }
        }
        if count > MAX_FIELDS_PER_SUBJECT {
            return Err(format!("A project keeps at most {MAX_FIELDS_PER_SUBJECT} {} fields", subject.label()));
        }
    }
    if fields.values.len() > MAX_VALUES {
        return Err(format!("A project keeps at most {MAX_VALUES} values of these fields in total (every subject area except Activities)"));
    }
    let mut keys = BTreeSet::new();
    for row in &fields.values {
        if !subject_exists(doc, row.subject, &row.subject_id) {
            return Err(unknown_subject(doc, row.subject, &row.subject_id));
        }
        let definition = fields
.definition(row.subject, &row.field_id)
.ok_or_else(|| format!("Unknown {} field {}", row.subject.label(), row.field_id))?;
        check_value(definition.data_type, &row.value)?;
        if !keys.insert((row.subject, &row.subject_id, &row.field_id)) {
            return Err(format!("Only one value per {} and field is allowed", row.subject.label()));
        }
    }
    Ok(())
}

pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    if doc.subject_udfs.is_empty() {
        return Ok(());
    }
    if doc.subject_udfs.iter().any(|row| !recognized(row)) {
        // Unrecognized records stay opaque; the recognized ones must still be valid.
        let known: Vec<Value> = doc.subject_udfs.iter().filter(|row| recognized(row)).cloned().collect();
        return validate_fields(doc, &Fields::read_rows(&known, true)?);
    }
    // References of the earlier state are checked again when Undo restores it.
    validate_fields(doc, &Fields::read(doc)?)
}

fn require_unreferenced(doc: &ProjectDocument, subject: Subject, id: &str, message: &str) -> Result<(), String> {
    if doc.subject_udfs.is_empty() {
        return Ok(());
    }
    let fields = Fields::read(doc)?;
    if fields.values.iter().any(|row| row.subject == subject && row.subject_id == id) {
        return Err(message.into());
    }
    Ok(())
}
/// Deleting a resource that holds field values is refused, not cascaded.
pub fn require_resource_unreferenced(doc: &ProjectDocument, id: &str) -> Result<(), String> {
    require_unreferenced(doc, Subject::Resource, id, "Clear this resource's field values through the reviewed fields workflow before deleting it")
}
/// Deleting a WBS element that holds field values is refused, not cascaded.
pub fn require_wbs_unreferenced(doc: &ProjectDocument, id: &str) -> Result<(), String> {
    require_unreferenced(doc, Subject::Wbs, id, "Clear this WBS element's field values through the reviewed fields workflow before deleting it")
}

/// Resource assignment and step field values name their activity in their subject ID. They follow
/// every move of an activity to a new ID (renumber, cut and paste, a single ID edit), in the values
/// and in the undo record's earlier state.
pub fn remap_activity_ids(doc: &mut ProjectDocument, moved: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
    if doc.subject_udfs.is_empty() || moved.is_empty() {
        return Ok(());
    }
    fn follow(values: &mut [FieldValue], moved: &std::collections::BTreeMap<String, String>) {
        for row in values.iter_mut().filter(|row| matches!(row.subject, Subject::Assignment | Subject::Step)) {
            if let Some((activity, rest)) = row.subject_id.rsplit_once('/') {
                if let Some(new) = moved.get(activity) {
                    row.subject_id = format!("{new}/{rest}");
                }
            }
        }
    }
    let mut fields = Fields::read(doc)?;
    follow(&mut fields.values, moved);
    if let Some(undo) = fields.undo.as_mut() {
        follow(&mut undo.before.values, moved);
    }
    doc.subject_udfs = fields.records()?;
    Ok(())
}

pub const ADMISSION_REFUSED: &str = "Project, WBS and resource fields enter a project only through the reviewed fields workflow; this import, seed or baseline restore carries them, so nothing was written";
pub const RECOVERY_REFUSED: &str = "Recovery would change project, WBS or resource fields; use the reviewed fields workflow. Nothing was changed";

/// Import, server seed, migration create and baseline restore create a project outside the
/// reviewed fields workflow, so they refuse any incoming field record.
pub fn require_reviewed_admission(doc: &ProjectDocument) -> Result<(), String> {
    if doc.subject_udfs.is_empty() { Ok(()) } else { Err(ADMISSION_REFUSED.into()) }
}

/// Revision recovery proceeds only when it leaves the field records exactly as the head
/// holds them. `current` is None when the head cannot be read; then only a revision
/// without field records can be recovered.
pub fn require_unchanged_by_recovery(current: Option<&[Value]>, incoming: &ProjectDocument) -> Result<(), String> {
    let unchanged = match current {
        Some(head) => head == incoming.subject_udfs.as_slice(),
        None => incoming.subject_udfs.is_empty(),
    };
    if unchanged { Ok(()) } else { Err(RECOVERY_REFUSED.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values_parse_by_type_exactly() {
        for (t, ok, bad) in [
            (DataType::Text, vec!["", " a ", "漢字"], vec!["a\nb"]),
            (DataType::Indicator, vec!["red", "blue"], vec!["Red", "", "purple"]),
            (DataType::Integer, vec!["0", "-9223372036854775808"], vec!["01", "+1", "-0", "1.0", "9223372036854775808"]),
            (DataType::Number, vec!["0.00", "-0.01"], vec!["1", "1.0", "-0.00", "1.234"]),
            (DataType::Cost, vec!["12.50", "92233720368547758.07"], vec!["12.5", "$1.00", "1,000.00", "92233720368547758.08"]),
            (DataType::StartDate, vec!["2027-03-01 08:00", "0001-01-01 00:00"], vec!["2027-3-1 08:00", "2027-02-29 08:00", "2027-03-01", "2027-03-01 24:00", "2027-03-01T08:00"]),
            (DataType::FinishDate, vec!["2028-02-29 17:00", "9999-12-31 23:59"], vec!["2027-03-01 8:00", "10000-01-01 00:00"]),
        ] {
            for v in ok {
                assert!(check_value(t, v).is_ok(), "{t:?} {v}");
            }
            for v in bad {
                assert!(check_value(t, v).is_err(), "{t:?} {v}");
            }
        }
        assert!(check_value(DataType::Text, &"é".repeat(255)).is_ok());
        assert!(check_value(DataType::Text, &"é".repeat(256)).is_err());
    }
}
