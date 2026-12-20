//! Reviewed Admin Categories: Preview names every change in plain words and binds the request to the exact
//! before and after; Commit saves only if that Preview still holds. A change that removes or renames a value
//! stored work still uses saves nothing (the assignment guard).
use crate::lan::PreviewCommit;
use sam_domain::categories::{Change, Saved, Usage};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub change: Change,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    pub before: Saved,
    pub after: Saved,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

/// Bind the request and the exact before and after (object keys sorted, so insertion order cannot matter).
pub fn identity(request: &Request, before: &Saved, after: &Saved) -> Result<String, String> {
    let mut input = serde_json::to_value(("sam-admin-categories-preview-v1", request, before, after)).map_err(|e| e.to_string())?;
    input.sort_all_objects();
    Ok(sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?))
}

#[cfg(feature = "local-store")]
pub fn read(workspace: &Workspace) -> Result<Saved, String> {
    workspace.admin_categories()
}

/// Review a request against the given saved set (no storage access, nothing saved).
pub fn preview_against(before: &Saved, request: &Request) -> Result<Preview, String> {
    let plan = before.plan(&request.change)?;
    let preview_sha256 = identity(request, before, &plan.after)?;
    Ok(Preview { before: before.clone(), after: plan.after, lines: plan.lines, preview_sha256 })
}

#[cfg(feature = "local-store")]
pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
    preview_against(&workspace.admin_categories()?, request)
}

/// Save the reviewed change. The Preview is recomputed from what is saved now; if it differs from the one the
/// author approved, nothing is saved.
#[cfg(feature = "local-store")]
pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<Saved, String> {
    let current = preview(workspace, &commit.request)?;
    if current.preview_sha256 != commit.preview_sha256 {
        return Err("The Admin Categories changed since this Preview. Review the change again. Nothing was saved.".into());
    }
    workspace.apply_admin_categories(commit.request.change)
}

/// Notebook topics of activity notes, Risk Categories of risks, the document categories and statuses of work
/// products and documents (UI-07) and the WBS category values of WBS elements (UI-02) that `documents` use. The
/// other lists have no stored consumers yet; a caller that has them passes them in `Usage` to `commit_checked`.
pub fn usage_from_documents(documents: &[&sam_domain::workspace::ProjectDocument]) -> Usage {
    let mut topics = BTreeSet::new();
    let mut risk_categories = BTreeSet::new();
    let mut document_categories = BTreeSet::new();
    let mut document_status = BTreeSet::new();
    let mut wbs_values = BTreeSet::new();
    for doc in documents {
        wbs_values.extend(sam_domain::wbs_category::categories_in_use(doc));
        risk_categories.extend(sam_domain::risk::categories_in_use(doc));
        for note in &doc.activity_notes {
            if let Some(name) = note.get("topic").and_then(serde_json::Value::as_str) {
                topics.insert(name.to_string());
            }
        }
        let (categories, statuses) = sam_domain::activity_details::document_names_in_use(&doc.activity_details);
        document_categories.extend(categories);
        document_status.extend(statuses);
    }
    Usage { notebook_topics: topics, risk_categories, document_categories, document_status, wbs_values, ..Usage::default() }
}

/// Plain-words reasons the change in `request` cannot be saved while `usage` holds (empty when free).
pub fn refusals(before: &Saved, request: &Request, usage: &Usage) -> Vec<String> {
    request.change.dictionary.refusals(&before.dictionary, usage)
}

/// `commit`, but a change that removes or renames a value still in `usage` saves nothing.
#[cfg(feature = "local-store")]
pub fn commit_checked(workspace: &mut Workspace, request: PreviewCommit<Request>, usage: &Usage) -> Result<Saved, String> {
    let before = workspace.admin_categories()?;
    let reasons = refusals(&before, &request.request, usage);
    if !reasons.is_empty() {
        return Err(format!("The change would break assignments. Nothing was saved. {}", reasons.join(" ")));
    }
    commit(workspace, request)
}

/// The values stored work in every project saved in this workspace still uses (the local assignment guard).
#[cfg(feature = "local-store")]
pub fn workspace_usage(workspace: &Workspace) -> Result<Usage, String> {
    let summaries = workspace.list()?;
    let ids: Vec<&str> = summaries.iter().map(|s| s.id.as_str()).collect();
    let records = workspace.load_project_group(&ids)?;
    let documents: Vec<&sam_domain::workspace::ProjectDocument> = records.iter().map(|r| &r.state.document).collect();
    let mut usage = usage_from_documents(&documents);
    // Baseline Types of the projects' baselines.
    for record in &records {
        usage.baseline_types.extend(sam_domain::baselines::types_in_use(&record.state));
    }
    Ok(usage)
}

/// `preview` plus what the assignment guard would refuse right now (the local Preview of the dialog).
#[cfg(feature = "local-store")]
pub fn preview_in_workspace(workspace: &Workspace, request: &Request) -> Result<(Preview, Vec<String>), String> {
    let preview = preview(workspace, request)?;
    let refusals = refusals(&preview.before, request, &workspace_usage(workspace)?);
    Ok((preview, refusals))
}

/// `commit_checked` over every project saved in the workspace: the local Commit.
#[cfg(feature = "local-store")]
pub fn commit_in_workspace(workspace: &mut Workspace, request: PreviewCommit<Request>) -> Result<Saved, String> {
    let usage = workspace_usage(workspace)?;
    commit_checked(workspace, request, &usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(edit: impl Fn(&mut sam_domain::categories::Dictionary)) -> Request {
        let mut dictionary = Saved::default().dictionary;
        edit(&mut dictionary);
        Request { change: Change { expected_revision: 0, dictionary } }
    }

    #[test]
    fn preview_hash_binds_request_and_before() {
        let r = request(|d| d.document_status.push("Archived".into()));
        let p = preview_against(&Saved::default(), &r).unwrap();
        assert_eq!(p.after.revision, 1);
        assert_eq!(p.preview_sha256, identity(&r, &p.before, &p.after).unwrap());
        let other = request(|d| d.document_status.push("Closed".into()));
        assert_ne!(p.preview_sha256, preview_against(&Saved::default(), &other).unwrap().preview_sha256);
    }

    #[test]
    fn wbs_category_values_of_documents_are_in_use() {
        let mut doc = crate::new_document("P", "Plan", "2026-01-05 08:00").unwrap();
        doc.wbs_categories.insert("ROOT".into(), "Procurement".into());
        let usage = usage_from_documents(&[&doc]);
        assert_eq!(usage.wbs_values, ["Procurement".to_string()].into());
        let r = request(|d| d.wbs_values.retain(|v| v != "Procurement"));
        assert_eq!(refusals(&Saved::default(), &r, &usage).len(), 1);
    }

    #[test]
    fn guard_refuses_removing_a_value_in_use() {
        let r = request(|d| d.risk_categories.retain(|c| c != "Schedule"));
        let usage = Usage { risk_categories: ["Schedule".to_string()].into(), ..Usage::default() };
        assert_eq!(refusals(&Saved::default(), &r, &usage).len(), 1);
        assert!(refusals(&Saved::default(), &r, &Usage::default()).is_empty());
    }
}
