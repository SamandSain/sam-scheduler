//! Reviewed risk register edits (CONTROLS-008 part 2 of 3), shared by SQLite and the Axum/PostgreSQL server:
//! Request, stage, preview and report. A Request carries the expected revision and one or more changes; the
//! Preview holds the staged project, the scored register and a SHA-256 the Commit must repeat.
use crate::{Command, Result, Session, lan::ProjectRevision};
use sam_domain::risk::{self, ProjectRisk, RiskMatrix};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveRisk { risk: ProjectRisk, replace: bool },
    RemoveRisk { id: String },
    SaveRiskMatrix { matrix: RiskMatrix },
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub risk_report: Value,
    pub preview_sha256: String,
}

pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one risk change; use risk-report for a read-only view".into());
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before risk editing".into());
    }
    for change in &r.changes {
        s.execute_reviewed(match change.clone() {
            Change::SaveRisk { risk, replace } => Command::SaveRisk { risk, replace },
            Change::RemoveRisk { id } => Command::RemoveRisk { id },
            Change::SaveRiskMatrix { matrix } => Command::SaveRiskMatrix { matrix },
        })?;
    }
    Ok(s)
}

/// Read-only view: the matrix, the scored register and the register as plain text. A document whose risk records
/// cannot be read reports why and keeps them untouched.
pub fn report(s: &Session) -> Result<Value> {
    // An imported project's risks are read as the file types them.
    let typed = crate::adopt::typed_view(s.document());
    let doc = &*typed;
    let (matrix, rows) = match (risk::matrix_of(doc), risk::register(doc)) {
        (Ok(matrix), Ok(rows)) => (matrix, rows),
        (Err(e), _) | (_, Err(e)) => return Ok(json!({"unavailable": e, "records_retained": doc.project_risks.len()})),
    };
    Ok(json!({
        "matrix": matrix,
        "register": rows,
        "register_text": risk::register_text(&rows),
        "risks": risk::risks_of(doc)?,
        "analysis": crate::risk_analysis::analysis(s)?,
    }))
}

pub fn preview(s: &Session) -> Result<Preview> {
    let risk_report = report(s)?;
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(s.revision(), s.state(), &risk_report)).map_err(|e| e.to_string())?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, risk_report, preview_sha256 })
}
