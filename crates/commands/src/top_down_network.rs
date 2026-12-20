//! Top-down estimation in a shared project (CONTROLS-015, shared route). One top-down operation (a weight,
//! a saved estimate, Apply or Apply Saved, the standard window Apply, Save As or Estimation History) is staged on the server's current revision as a Preview, and the
//! Commit that follows must carry that Preview's hash. Applying writes the activities' local hour
//! assignments, so it runs under the resource review authority exactly as a standalone Apply does.
use crate::{Command, Result, Session, lan::ProjectRevision};
use sam_domain::{top_down::Op, workspace::ProjectState};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub op: Op,
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub preview_sha256: String,
}

/// True when the operation writes activity assignments (it needs the resource privilege and the resource review).
pub fn writes_assignments(op: &Op) -> bool {
    matches!(op, Op::Apply { .. } | Op::ApplySaved { .. } | Op::ApplyEstimate { .. } | Op::ApplyHistory { .. })
}

pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before top-down estimation".into());
    }
    if !s.document().interproject_relationships.is_empty() {
        return Err("Resource editing of linked projects requires a reviewed group workflow".into());
    }
    s.execute_resource_review(Command::TopDown { op: r.op.clone() }, false)?;
    Ok(s)
}

/// The hash a Preview, its Commit and the client's check of the saved state all use: the revision and the state.
pub fn identity(revision: i64, state: &ProjectState) -> Result<String> {
    serde_json::to_vec(&(revision, state)).map(|bytes| sam_domain::sha256(&bytes)).map_err(|e| e.to_string())
}

pub fn preview(s: &Session) -> Result<Preview> {
    let preview_sha256 = identity(s.revision(), s.state())?;
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, preview_sha256 })
}
