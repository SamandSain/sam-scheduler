//! Revisioned WBS hierarchy editing through the existing Session commands.
use crate::{Command, Session, lan::ProjectRevision};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
    #[serde(default)]
    pub schedule: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    AddWbs { id: String, name: String, parent: String },
    EditWbs { id: String, name: String, parent: Option<String> },
    DeleteWbs { id: String },
    MoveWbs { id: String, direction: sam_domain::wbs::Move },
    PasteWbsBranch {
        source: String,
        parent: String,
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        activities: bool,
    },
    /// Merge or Delete WBS Element(s) (UI-02), merge choice.
    MergeWbs { id: String },
    /// A new WBS Code: every record naming the element follows it.
    RenameWbsCode { id: String, new_id: String },
    /// Merge or Delete WBS Element(s) (UI-02), delete choice for an activity-free branch.
    DeleteWbsBranch { id: String },
    /// Select WBS Category Value (UI-02): Select (`Some`) or Clear (`None`).
    SetWbsCategory {
        id: String,
        #[serde(default)]
        value: Option<String>,
    },
    /// WBS Details > General: Status and Anticipated Start / Finish.
    SetWbsDetails { id: String, details: sam_domain::wbs_details::WbsDetails },
}

impl From<Change> for Command {
    fn from(change: Change) -> Self {
        match change {
            Change::AddWbs { id, name, parent } => Self::AddWbs { id, name, parent },
            Change::EditWbs { id, name, parent } => Self::EditWbs { id, name, parent },
            Change::DeleteWbs { id } => Self::DeleteWbs { id },
            Change::MoveWbs { id, direction } => Self::MoveWbs { id, direction },
            Change::PasteWbsBranch { source, parent, id, name, activities } => {
                Self::PasteWbsBranch { source, parent, id, name, activities }
            }
            Change::MergeWbs { id } => Self::MergeWbs { id },
            Change::RenameWbsCode { id, new_id } => Self::RenameWbsCode { id, new_id },
            Change::DeleteWbsBranch { id } => Self::DeleteWbsBranch { id },
            Change::SetWbsCategory { id, value } => Self::SetWbsCategory { id, value },
            Change::SetWbsDetails { id, details } => Self::SetWbsDetails { id, details },
        }
    }
}

/// Work on an isolated Session: an invalid later change publishes no earlier edits.
/// Both persistence paths commit this exact staged state under the input revision.
pub fn stage(current: ProjectRevision, request: &Request) -> Result<Session, String> {
    stage_batch(current, request, false)
}

pub(crate) fn stage_batch(current: ProjectRevision, request: &Request, allow_unchanged: bool) -> Result<Session, String> {
    if current.revision != request.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if request.changes.is_empty() && !allow_unchanged {
        return Err("Enter at least one WBS change.".into());
    }
    let mut session = Session::from_persisted_state(current.state, current.revision)?;
    if session.dirty() {
        return Err("Save current project state before editing WBS.".into());
    }
    for change in &request.changes {
        session.execute_reviewed(change.clone().into())?;
    }
    // Schedule automatically: any hierarchy change can move rolled-up dates and WBS-level data.
    if request.schedule || crate::activity_network::automatic_due(&session, !request.changes.is_empty()) {
        session.schedule()?;
    }
    Ok(session)
}
