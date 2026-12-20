//! Reviewed local activity code definitions: one Request, Preview and Commit shared by SQLite
//! and Axum/PostgreSQL. A batch is staged on an isolated Session holding the
//! activity-code-definition authority, so it applies atomically and publishes nothing
//! unless the exact Preview is committed. Code assignments stay with the activity family
//! (`activity_codes::assign` and `clear`); a removal that would orphan a value or an
//! assignment follows the rule the ordinary commands always had and is refused.
use crate::{Command, Result, Session, lan::ProjectRevision};
use sam_domain::activity_codes::{self, ActivityCode, CodeValue, Direction};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
}

impl Request {
    pub fn company_sources(&self) -> impl Iterator<Item = &CompanySource> {
        self.changes.iter().filter_map(|change| match change {
            Change::CopyCompanyActivityCode { source } => Some(source),
            _ => None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompanySource {
    pub namespace: String,
    pub scope: crate::company_activity_codes::Scope,
    pub expected_revision: i64,
    pub code: ActivityCode,
}

/// The same command names and fields the ordinary route used.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveActivityCodeDefinition { id: String, name: String, max_length: u16, replace: bool },
    RemoveActivityCodeDefinition { id: String },
    SaveActivityCodeValue { code_id: String, value: CodeValue, replace: bool },
    SetActivityCodeValueParent {
        code_id: String,
        id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        parent_id: Option<String>,
    },
    RemoveActivityCodeValue { code_id: String, id: String },
    MoveActivityCodeValue { code_id: String, id: String, direction: Direction },
    SetActivityCodeValueColor {
        code_id: String,
        id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        color: Option<String>,
    },
    SetActivityCodeSecure { id: String, secure: bool },
    /// Assign one value of a code type to an activity, or replace its value (CODES-3: assigning codes from the
    /// shared desktop). A secure code type's values need the access item edit_secure_codes.
    AssignActivityCode { activity_id: String, code_id: String, value_id: String, replace: bool },
    /// Clear an activity's value of one code type (CODES-3).
    ClearActivityCode { activity_id: String, code_id: String },
    CopyCompanyActivityCode { source: CompanySource },
    /// One value of a code type to several activities in one step, with the project's copy of a workspace Global or
    /// EPS type when `workspace_code` is given. A standalone request with a
    /// copy is checked against the workspace (`activity_codes::require_workspace_copy`) before it is staged; the
    /// shared server refuses a copy (a shared project takes Global and EPS types through the company activity codes).
    AssignActivityCodeValue {
        activity_ids: Vec<String>,
        code_id: String,
        value_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace_code: Option<ActivityCode>,
    },
    /// A code type's value (only `value_id`, when given) taken off several activities.
    ClearActivityCodeValue {
        activity_ids: Vec<String>,
        code_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value_id: Option<String>,
    },
}

impl Request {
    /// The workspace copies this request carries, for the standalone check against the workspace.
    pub fn workspace_codes(&self) -> impl Iterator<Item = &ActivityCode> {
        self.changes.iter().filter_map(|change| match change {
            Change::AssignActivityCodeValue { workspace_code: Some(code), .. } => Some(code),
            _ => None,
        })
    }

    /// Every workspace copy of the request checked against the workspace's Global and EPS list and the project's EPS
    /// path: a standalone caller (CLI, agent) runs this before `stage`.
    pub fn require_workspace_codes(
        &self,
        lists: &sam_domain::global_dictionaries::GlobalDictionaries,
        eps_path: &[String],
) -> Result<()> {
        for code in self.workspace_codes() {
            crate::activity_codes::require_workspace_copy(lists, eps_path, code)?;
        }
        Ok(())
    }
}

impl From<Change> for Command {
    fn from(change: Change) -> Self {
        match change {
            Change::SaveActivityCodeDefinition { id, name, max_length, replace } => Self::SaveActivityCodeDefinition { id, name, max_length, replace },
            Change::RemoveActivityCodeDefinition { id } => Self::RemoveActivityCodeDefinition { id },
            Change::SaveActivityCodeValue { code_id, value, replace } => Self::SaveActivityCodeValue { code_id, value, replace },
            Change::SetActivityCodeValueParent { code_id, id, parent_id } => Self::SetActivityCodeValueParent { code_id, id, parent_id },
            Change::RemoveActivityCodeValue { code_id, id } => Self::RemoveActivityCodeValue { code_id, id },
            Change::MoveActivityCodeValue { code_id, id, direction } => Self::MoveActivityCodeValue { code_id, id, direction },
            Change::SetActivityCodeValueColor { code_id, id, color } => Self::SetActivityCodeValueColor { code_id, id, color },
            Change::AssignActivityCode { activity_id, code_id, value_id, replace } => Self::AssignActivityCode { activity_id, code_id, value_id, replace },
            Change::ClearActivityCode { activity_id, code_id } => Self::ClearActivityCode { activity_id, code_id },
            Change::CopyCompanyActivityCode { source } => Self::CopyCompanyActivityCode { source },
            Change::SetActivityCodeSecure { id, secure } => Self::SetActivityCodeSecure { id, secure },
            Change::AssignActivityCodeValue { activity_ids, code_id, value_id, workspace_code } => {
                Self::AssignActivityCodeValue { activity_ids, code_id, value_id, workspace_code }
            }
            Change::ClearActivityCodeValue { activity_ids, code_id, value_id } => Self::ClearActivityCodeValue { activity_ids, code_id, value_id },
        }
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
    before: Vec<ActivityCode>,
    /// The activity code assignments before the batch, so the report lists assignment changes too.
    before_assignments: Vec<Value>,
    company_sources: Vec<CompanySource>,
}

/// Standalone staging. A request that carries a workspace Global or EPS copy is checked against the workspace
/// first by its caller (`Request::require_workspace_codes`).
pub fn stage(current: ProjectRevision, r: &Request) -> Result<Staged> {
    if r.company_sources().next().is_some() {
        return Err("Copy a company activity code through the shared activity-code review.".into());
    }
    stage_inner(current, r)
}

/// Shared server staging after checking each source revision, definition, namespace and scope. The server's Global and
/// EPS types are its company activity codes, so a copy of a workspace type is refused here.
pub fn stage_with_verified_company_sources(current: ProjectRevision, r: &Request) -> Result<Staged> {
    if r.workspace_codes().next().is_some() {
        return Err("A shared project takes Global and EPS activity codes through the company activity codes, not from a workspace.".into());
    }
    stage_inner(current, r)
}

fn stage_inner(current: ProjectRevision, r: &Request) -> Result<Staged> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one code definition change; use workspace activity-codes for a read-only view".into());
    }
    let mut session = Session::from_persisted_state(current.state, current.revision)?;
    if session.dirty() {
        return Err("Save current state before editing code definitions".into());
    }
    let before = crate::activity_codes::read(session.document())?;
    let before_assignments = session.document().activity_code_assignments.clone();
    for change in &r.changes {
        if let Change::CopyCompanyActivityCode { source } = change {
            apply_company_projection(&mut session, source.code.clone(), false)?;
        } else {
            session.execute_reviewed(change.clone().into())?;
        }
    }
    Ok(Staged { session, before, before_assignments, company_sources: r.company_sources().cloned().collect() })
}

/// Company catalog projection: the reviewed company route pushes one code definition
/// (with its values) into a project. It holds the code-definition authority.
pub fn apply_company_projection(session: &mut Session, code: ActivityCode, replace: bool) -> Result<()> {
    session.execute_reviewed(Command::SaveActivityCodeDirectoryEntry { code, replace })
}

fn record(code: &ActivityCode) -> Value {
    let mut row = json!({"id": code.id, "name": code.name, "max_length": code.max_length});
    if code.secure {
        row["secure"] = json!(true);
    }
    // A project's copy of a workspace Global or EPS type names its scope; other rows report as before.
    if let Some(scope) = &code.scope {
        row["scope"] = json!(scope.label());
    }
    row
}

/// 1-based place among the values that share this value's parent, in saved order.
fn position(values: &[CodeValue], value: &CodeValue) -> usize {
    values.iter().filter(|other| other.parent_id == value.parent_id)
.position(|other| other.id == value.id).map_or(0, |index| index + 1)
}

fn value_record(values: &[CodeValue], value: &CodeValue) -> Value {
    json!({"id": value.id, "name": value.name, "description": value.description, "parent_id": value.parent_id,
           "color": value.color, "position": position(values, value)})
}

fn value_changes(before: Option<&ActivityCode>, after: Option<&ActivityCode>) -> Vec<Value> {
    let empty: Vec<CodeValue> = vec![];
    let old = before.map_or(&empty, |c| &c.values);
    let new = after.map_or(&empty, |c| &c.values);
    let mut ids: Vec<&str> = old.iter().map(|v| v.id.as_str()).collect();
    for v in new {
        if !ids.contains(&v.id.as_str()) {
            ids.push(&v.id);
        }
    }
    ids.into_iter()
.filter_map(|id| {
            let (a, b) = (old.iter().find(|v| v.id == id), new.iter().find(|v| v.id == id));
            let (a, b) = (a.map(|v| value_record(old, v)), b.map(|v| value_record(new, v)));
            if a == b {
                return None;
            }
            let change = match (&a, &b) {
                (None, _) => "added",
                (_, None) => "removed",
                _ => "changed",
            };
            Some(json!({"value_id": id, "change": change, "before": a, "after": b}))
        })
.collect()
}

/// Read-only list of exactly what the staged batch changes, with the complete definitions
/// before and after.
pub fn report(before: &[ActivityCode], after: &[ActivityCode], project_id: &str, revision: i64) -> Value {
    let mut ids: Vec<&str> = before.iter().map(|c| c.id.as_str()).collect();
    for c in after {
        if !ids.contains(&c.id.as_str()) {
            ids.push(&c.id);
        }
    }
    let changes: Vec<Value> = ids
.into_iter()
.filter_map(|id| {
            let (a, b) = (before.iter().find(|c| c.id == id), after.iter().find(|c| c.id == id));
            if a == b {
                return None;
            }
            let change = match (a, b) {
                (None, _) => "added",
                (_, None) => "removed",
                _ => "changed",
            };
            Some(json!({
                "code_id": id, "change": change,
                "before": a.map(record), "after": b.map(record),
                "values": value_changes(a, b),
            }))
        })
.collect();
    json!({
        "scope": activity_codes::SCOPE,
        "limits": {"code_id_characters": 40, "code_name_bytes": 256, "max_value_length": 255, "value_name_bytes": 1020, "value_description_bytes": 2048},
        "project_id": project_id,
        "revision": revision,
        "changes": changes,
        "before": before,
        "after": after,
    })
}

pub fn preview(staged: &Staged) -> Result<Preview> {
    let s = &staged.session;
    let after = crate::activity_codes::read(s.document())?;
    let mut definitions_report = report(&staged.before, &after, &s.document().input.project.id, s.revision());
    // Assignment changes (CODES-3), listed only when the batch assigns or clears a value, so a definitions-only
    // batch reports exactly as before.
    let after_assignments = &s.document().activity_code_assignments;
    if *after_assignments != staged.before_assignments {
        definitions_report["assignments_before"] = Value::Array(staged.before_assignments.clone());
        definitions_report["assignments_after"] = Value::Array(after_assignments.clone());
    }
    if !staged.company_sources.is_empty() {
        definitions_report["company_sources"] = serde_json::to_value(&staged.company_sources).map_err(|e| e.to_string())?;
    }
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(s.revision(), s.state(), &definitions_report)).map_err(|e| e.to_string())?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, definitions_report, preview_sha256 })
}
