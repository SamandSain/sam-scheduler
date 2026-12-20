use crate::Result;
use sam_domain::{
    project_issues::{self, ProjectIssue},
    workspace::ProjectDocument,
};

pub fn save(doc: &mut ProjectDocument, issue: ProjectIssue, replace: bool) -> Result<()> {
    let mut rows = project_issues::edit_document(doc)?;
    let index = rows
.iter()
.position(|r| r.id.eq_ignore_ascii_case(&issue.id));
    if index.is_some() != replace {
        return Err("Choose a new issue ID or explicitly replace an existing issue".into());
    }
    if let Some(i) = index {
        project_issues::require_history_kept(&rows[i], &issue)?;
        rows[i] = issue;
    } else {
        rows.push(issue);
    }
    project_issues::validate_issues(&rows)?;
    doc.project_issues = rows
.iter()
.map(project_issues::write_record)
.collect::<Result<Vec<_>>>()?;
    project_issues::validate_document(doc)
}

pub fn remove(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    let rows = project_issues::edit_document(doc)?;
    let i = rows
.iter()
.position(|r| r.id.eq_ignore_ascii_case(id))
.ok_or_else(|| format!("Unknown issue {id}: this project has no issue with that ID. workspace issues DB PROJECT_ID lists the issues."))?;
    doc.project_issues.remove(i);
    // A removed generated issue takes its threshold provenance with it.
    sam_domain::thresholds::forget_issue(doc, &rows[i].id);
    project_issues::validate_document(doc)
}

/// The subject and body Notify starts from for one issue of the document (CONTROLS-017); the user edits both.
pub fn notify_draft(doc: &ProjectDocument, id: &str) -> Result<(String, String)> {
    let rows = project_issues::edit_document(doc)?;
    let issue = rows.iter().find(|r| r.id.eq_ignore_ascii_case(id)).ok_or_else(|| format!("Unknown issue {id}: this project has no issue with that ID. workspace issues DB PROJECT_ID lists the issues."))?;
    let owner = issue.owner_resource_id.as_ref().map(|rid| {
        doc.resource_directory.iter().find(|r| &r.id == rid).map_or_else(|| rid.clone(), |r| format!("{} | {}", r.id, r.name))
    });
    Ok(sam_domain::issue_notify::draft(issue, owner.as_deref()))
}
