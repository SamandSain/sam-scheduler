//! Reviewed issue lifecycle and baseline slot selection, shared by both persistence paths.
use crate::{Command, Session, lan::ProjectRevision};
use sam_domain::{baselines::BaselineSlot,project_issues::ProjectIssue};
use serde::{Serialize,Deserialize};
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision:i64,
    pub changes:Vec<Change>,
    /// The slot the report compares with; an issue-only request may leave it out (the Project baseline then).
    #[serde(default="default_comparison_slot")]
    pub comparison_slot:BaselineSlot,
}
fn default_comparison_slot()->BaselineSlot{BaselineSlot::Project}
#[derive(Clone,Serialize,Deserialize)]
#[serde(tag="command",rename_all="snake_case",deny_unknown_fields)]
pub enum Change {
    SaveIssue {issue:ProjectIssue,replace:bool},
    RemoveIssue {id:String},
    AssignBaseline {slot:BaselineSlot,#[serde(deserialize_with="Option::deserialize")]baseline_id:Option<String>},
}
#[derive(Serialize,Deserialize)]
pub struct Preview {
    pub project:ProjectRevision,
    pub controls_report:serde_json::Value,
    pub preview_sha256:String,
}
pub fn stage(current:ProjectRevision,r:&Request)->Result<Session,String>{
    if current.revision!=r.expected_revision{return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.",current.revision));}
    if r.changes.is_empty(){return Err("Enter at least one issue or baseline assignment change; use controls-report for a read-only comparison".into());}
    let mut s=Session::from_persisted_state(current.state,current.revision)?;
    if s.dirty(){return Err("Save current state before controls editing".into());}
    for change in &r.changes {match change {
        Change::SaveIssue{issue,replace}=>s.execute_reviewed(Command::SaveIssue{issue:issue.clone(),replace:*replace})?,
        Change::RemoveIssue{id}=>s.execute_reviewed(Command::RemoveIssue{id:id.clone()})?,
        Change::AssignBaseline{slot,baseline_id}=>s.assign_baseline(*slot,baseline_id.as_deref())?,
    }}
    Ok(s)
}
pub fn report(s:&Session,slot:BaselineSlot)->Result<serde_json::Value,String>{
    Ok(serde_json::json!({"issues":sam_domain::project_issues::edit_document(&crate::adopt::typed_view(s.document())).map(|rows|serde_json::to_value(rows).unwrap()).unwrap_or(serde_json::Value::Null),"issues_unavailable":sam_domain::project_issues::edit_document(&crate::adopt::typed_view(s.document())).err(),"baseline":crate::baseline_controls::report(s,slot)?}))
}
pub fn preview(s:&Session,slot:BaselineSlot)->Result<Preview,String>{
    let controls_report=report(s,slot)?;
    let preview_sha256=sam_domain::sha256(&serde_json::to_vec(&(s.revision(),s.state(),&controls_report)).map_err(|e|e.to_string())?);
    Ok(Preview{project:ProjectRevision{revision:s.revision(),state:s.state().clone()},controls_report,preview_sha256})
}
