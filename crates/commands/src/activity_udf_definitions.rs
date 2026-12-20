//! Reviewed local activity field (UDF) definitions: one Request, Preview and Commit shared by
//! SQLite and Axum/PostgreSQL, staged on an isolated Session that holds the
//! activity-field-definition authority. Field values stay with the activity family
//! (`activity_udf::set_*` and `clear`); removing a field that still has any value is
//! refused, as the ordinary commands always did, and a field's type stays fixed. The route
//! also takes the value commands (UDF-3), so a shared project sets and clears activity field
//! values through the same reviewed Preview; each runs with its own activity authority.
use crate::{Command, Result, Session, lan::ProjectRevision};
use sam_domain::activity_udf::{self, Definition};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
}

/// The same command names and fields the ordinary route used.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveActivityTextField { id: String, name: String, replace: bool },
    RemoveActivityTextField { id: String },
    SaveActivityIndicatorField { id: String, name: String, replace: bool },
    RemoveActivityIndicatorField { id: String },
    SaveActivityIntegerField { id: String, name: String, replace: bool },
    RemoveActivityIntegerField { id: String },
    SaveActivityNumberField { id: String, name: String, replace: bool },
    RemoveActivityNumberField { id: String },
    SaveActivityExactField { id: String, name: String, replace: bool, data_type: activity_udf::DataType },
    RemoveActivityExactField { id: String },
    SetActivityFieldText { activity_id: String, field_id: String, text: String, replace: bool },
    ClearActivityFieldText { activity_id: String, field_id: String },
    SetActivityFieldIndicator { activity_id: String, field_id: String, color: activity_udf::IndicatorColor, replace: bool },
    ClearActivityFieldIndicator { activity_id: String, field_id: String },
    SetActivityFieldInteger { activity_id: String, field_id: String, integer: activity_udf::Integer, replace: bool },
    ClearActivityFieldInteger { activity_id: String, field_id: String },
    SetActivityFieldNumber { activity_id: String, field_id: String, number: activity_udf::Number, replace: bool },
    ClearActivityFieldNumber { activity_id: String, field_id: String },
    SetActivityFieldExact { activity_id: String, field_id: String, value: String, replace: bool },
    ClearActivityFieldExact { activity_id: String, field_id: String },
}

impl Change {
    /// The activity field a value change sets or clears; None for a definition change.
    pub fn value_field(&self) -> Option<&str> {
        match self {
            Self::SetActivityFieldText { field_id, .. }
            | Self::ClearActivityFieldText { field_id, .. }
            | Self::SetActivityFieldIndicator { field_id, .. }
            | Self::ClearActivityFieldIndicator { field_id, .. }
            | Self::SetActivityFieldInteger { field_id, .. }
            | Self::ClearActivityFieldInteger { field_id, .. }
            | Self::SetActivityFieldNumber { field_id, .. }
            | Self::ClearActivityFieldNumber { field_id, .. }
            | Self::SetActivityFieldExact { field_id, .. }
            | Self::ClearActivityFieldExact { field_id, .. } => Some(field_id),
            _ => None,
        }
    }
}

impl From<Change> for Command {
    fn from(change: Change) -> Self {
        match change {
            Change::SaveActivityTextField { id, name, replace } => Self::SaveActivityTextField { id, name, replace },
            Change::RemoveActivityTextField { id } => Self::RemoveActivityTextField { id },
            Change::SaveActivityIndicatorField { id, name, replace } => Self::SaveActivityIndicatorField { id, name, replace },
            Change::RemoveActivityIndicatorField { id } => Self::RemoveActivityIndicatorField { id },
            Change::SaveActivityIntegerField { id, name, replace } => Self::SaveActivityIntegerField { id, name, replace },
            Change::RemoveActivityIntegerField { id } => Self::RemoveActivityIntegerField { id },
            Change::SaveActivityNumberField { id, name, replace } => Self::SaveActivityNumberField { id, name, replace },
            Change::RemoveActivityNumberField { id } => Self::RemoveActivityNumberField { id },
            Change::SaveActivityExactField { id, name, replace, data_type } => Self::SaveActivityExactField { id, name, replace, data_type },
            Change::RemoveActivityExactField { id } => Self::RemoveActivityExactField { id },
            Change::SetActivityFieldText { activity_id, field_id, text, replace } => Self::SetActivityFieldText { activity_id, field_id, text, replace },
            Change::ClearActivityFieldText { activity_id, field_id } => Self::ClearActivityFieldText { activity_id, field_id },
            Change::SetActivityFieldIndicator { activity_id, field_id, color, replace } => Self::SetActivityFieldIndicator { activity_id, field_id, color, replace },
            Change::ClearActivityFieldIndicator { activity_id, field_id } => Self::ClearActivityFieldIndicator { activity_id, field_id },
            Change::SetActivityFieldInteger { activity_id, field_id, integer, replace } => Self::SetActivityFieldInteger { activity_id, field_id, integer, replace },
            Change::ClearActivityFieldInteger { activity_id, field_id } => Self::ClearActivityFieldInteger { activity_id, field_id },
            Change::SetActivityFieldNumber { activity_id, field_id, number, replace } => Self::SetActivityFieldNumber { activity_id, field_id, number, replace },
            Change::ClearActivityFieldNumber { activity_id, field_id } => Self::ClearActivityFieldNumber { activity_id, field_id },
            Change::SetActivityFieldExact { activity_id, field_id, value, replace } => Self::SetActivityFieldExact { activity_id, field_id, value, replace },
            Change::ClearActivityFieldExact { activity_id, field_id } => Self::ClearActivityFieldExact { activity_id, field_id },
        }
    }
}

impl TryFrom<&Command> for Change {
    type Error = ();
    /// The definition and value commands this route takes, from the desktop's ordinary commands.
    fn try_from(command: &Command) -> std::result::Result<Self, ()> {
        Ok(match command.clone() {
            Command::SaveActivityTextField { id, name, replace } => Self::SaveActivityTextField { id, name, replace },
            Command::RemoveActivityTextField { id } => Self::RemoveActivityTextField { id },
            Command::SaveActivityIndicatorField { id, name, replace } => Self::SaveActivityIndicatorField { id, name, replace },
            Command::RemoveActivityIndicatorField { id } => Self::RemoveActivityIndicatorField { id },
            Command::SaveActivityIntegerField { id, name, replace } => Self::SaveActivityIntegerField { id, name, replace },
            Command::RemoveActivityIntegerField { id } => Self::RemoveActivityIntegerField { id },
            Command::SaveActivityNumberField { id, name, replace } => Self::SaveActivityNumberField { id, name, replace },
            Command::RemoveActivityNumberField { id } => Self::RemoveActivityNumberField { id },
            Command::SaveActivityExactField { id, name, replace, data_type } => Self::SaveActivityExactField { id, name, replace, data_type },
            Command::RemoveActivityExactField { id } => Self::RemoveActivityExactField { id },
            Command::SetActivityFieldText { activity_id, field_id, text, replace } => Self::SetActivityFieldText { activity_id, field_id, text, replace },
            Command::ClearActivityFieldText { activity_id, field_id } => Self::ClearActivityFieldText { activity_id, field_id },
            Command::SetActivityFieldIndicator { activity_id, field_id, color, replace } => Self::SetActivityFieldIndicator { activity_id, field_id, color, replace },
            Command::ClearActivityFieldIndicator { activity_id, field_id } => Self::ClearActivityFieldIndicator { activity_id, field_id },
            Command::SetActivityFieldInteger { activity_id, field_id, integer, replace } => Self::SetActivityFieldInteger { activity_id, field_id, integer, replace },
            Command::ClearActivityFieldInteger { activity_id, field_id } => Self::ClearActivityFieldInteger { activity_id, field_id },
            Command::SetActivityFieldNumber { activity_id, field_id, number, replace } => Self::SetActivityFieldNumber { activity_id, field_id, number, replace },
            Command::ClearActivityFieldNumber { activity_id, field_id } => Self::ClearActivityFieldNumber { activity_id, field_id },
            Command::SetActivityFieldExact { activity_id, field_id, value, replace } => Self::SetActivityFieldExact { activity_id, field_id, value, replace },
            Command::ClearActivityFieldExact { activity_id, field_id } => Self::ClearActivityFieldExact { activity_id, field_id },
            _ => return Err(()),
        })
    }
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub definitions_report: Value,
    pub preview_sha256: String,
}

/// The staged Session and the definitions it started from, so the Preview can list exact
/// before and after values.
pub struct Staged {
    pub session: Session,
    before: Vec<Definition>,
    before_values: Vec<Value>,
}

pub fn stage(current: ProjectRevision, r: &Request) -> Result<Staged> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one field definition change; use workspace activity-fields for a read-only view".into());
    }
    let mut session = Session::from_persisted_state(current.state, current.revision)?;
    if session.dirty() {
        return Err("Save current state before editing field definitions".into());
    }
    let before = crate::activity_udf::read(session.document())?.0;
    let before_values = session.document().activity_udf_values.clone();
    for change in &r.changes {
        session.execute_reviewed(change.clone().into())?;
    }
    Ok(Staged { session, before, before_values })
}

/// Company catalog projection: the reviewed company route pushes one field definition into
/// a project. It holds the field-definition authority.
pub fn apply_company_projection(session: &mut Session, field: Definition, replace: bool) -> Result<()> {
    let Definition { id, name, data_type, .. } = field;
    session.execute_reviewed(match data_type {
        activity_udf::DataType::Text => Command::SaveActivityTextField { id, name, replace },
        activity_udf::DataType::Indicator => Command::SaveActivityIndicatorField { id, name, replace },
        activity_udf::DataType::Integer => Command::SaveActivityIntegerField { id, name, replace },
        activity_udf::DataType::Number => Command::SaveActivityNumberField { id, name, replace },
        data_type @ (activity_udf::DataType::Cost | activity_udf::DataType::StartDate | activity_udf::DataType::FinishDate) => {
            Command::SaveActivityExactField { id, name, replace, data_type }
        }
    })
}

fn record(field: &Definition) -> Value {
    json!({"id": field.id, "name": field.name, "data_type": field.data_type})
}

/// Read-only list of exactly what the staged batch changes, with the complete definitions
/// before and after and how many activity values each field holds.
pub fn report(before: &[Definition], after: &[Definition], values: &[sam_domain::activity_udf::FieldValue], project_id: &str, revision: i64) -> Value {
    let mut ids: Vec<&str> = before.iter().map(|d| d.id.as_str()).collect();
    for d in after {
        if !ids.contains(&d.id.as_str()) {
            ids.push(&d.id);
        }
    }
    let changes: Vec<Value> = ids
.into_iter()
.filter_map(|id| {
            let (a, b) = (before.iter().find(|d| d.id == id), after.iter().find(|d| d.id == id));
            if a == b {
                return None;
            }
            let change = match (a, b) {
                (None, _) => "added",
                (_, None) => "removed",
                _ => "changed",
            };
            Some(json!({
                "field_id": id, "change": change, "before": a.map(record), "after": b.map(record),
                "values_held": values.iter().filter(|v| v.field_id() == id).count(),
            }))
        })
.collect();
    json!({
        "scope": activity_udf::SCOPE,
        "limits": {"field_id_characters": 40, "field_name_bytes": 256},
        "project_id": project_id,
        "revision": revision,
        "changes": changes,
        "before": before,
        "after": after,
    })
}

pub fn preview(staged: &Staged) -> Result<Preview> {
    let s = &staged.session;
    let (after, values) = crate::activity_udf::read(s.document())?;
    let mut definitions_report = report(&staged.before, &after, &values, &s.document().input.project.id, s.revision());
    // Value changes list only the value records that differ, never the project's other values, so a
    // Preview shows no Cost value the change does not touch (a Cost value change needs see_costs).
    let after_values = &s.document().activity_udf_values;
    let removed: Vec<Value> = staged.before_values.iter().filter(|row| !after_values.contains(row)).cloned().collect();
    let added: Vec<Value> = after_values.iter().filter(|row| !staged.before_values.contains(row)).cloned().collect();
    if !removed.is_empty() || !added.is_empty() {
        definitions_report["values_removed"] = Value::Array(removed);
        definitions_report["values_added"] = Value::Array(added);
    }
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(s.revision(), s.state(), &definitions_report)).map_err(|e| e.to_string())?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, definitions_report, preview_sha256 })
}
