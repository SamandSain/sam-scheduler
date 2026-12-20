//! Reviewed enterprise funding source dictionary (RESOURCES-012): Preview names every change in plain words and
//! binds the request to the exact before and after; Commit saves only if that Preview still holds. A change that
//! removes a source a saved project's funding source still names saves nothing (standalone workspace).
use crate::lan::PreviewCommit;
use sam_domain::finance::Record;
use sam_domain::finance_dictionary::{Change, Saved, dangling_references};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};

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
    let mut input = serde_json::to_value(("sam-finance-dictionary-preview-v1", request, before, after)).map_err(|e| e.to_string())?;
    input.sort_all_objects();
    Ok(sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?))
}

#[cfg(feature = "local-store")]
pub fn read(workspace: &Workspace) -> Result<Saved, String> {
    workspace.finance_dictionary()
}

/// Review a request against the given saved dictionary (no storage access, nothing saved).
pub fn preview_against(before: &Saved, request: &Request) -> Result<Preview, String> {
    let plan = before.plan(&request.change)?;
    let preview_sha256 = identity(request, before, &plan.after)?;
    Ok(Preview { before: before.clone(), after: plan.after, lines: plan.lines, preview_sha256 })
}

#[cfg(feature = "local-store")]
pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
    preview_against(&workspace.finance_dictionary()?, request)
}

/// Save the reviewed change. The Preview is recomputed from what is saved now; if it differs from the one the
/// author approved, nothing is saved.
#[cfg(feature = "local-store")]
pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<Saved, String> {
    let current = preview(workspace, &commit.request)?;
    if current.preview_sha256 != commit.preview_sha256 {
        return Err("The funding source dictionary changed since this Preview. Review the change again. Nothing was saved.".into());
    }
    workspace.apply_finance_dictionary(commit.request.change)
}

/// The finance records of a project document that this build understands (unknown or malformed rows are skipped:
/// they hold no enterprise reference this module could read).
fn records(document: &sam_domain::workspace::ProjectDocument) -> Vec<Record> {
    document.finance.iter().filter_map(|v| serde_json::from_value::<Record>(v.clone()).ok()).collect()
}

/// Plain-words reasons the dictionary cannot lose sources: a project's funding source still names an enterprise
/// source that `after` no longer holds (empty when nothing is in the way).
pub fn removal_refusals(documents: &[&sam_domain::workspace::ProjectDocument], after: &sam_domain::finance_dictionary::Dictionary) -> Vec<String> {
    let mut lines = Vec::new();
    for doc in documents {
        for line in dangling_references(&records(doc), after) {
            lines.push(format!("Project {}: {line}.", doc.input.project.id));
        }
    }
    lines
}

/// `commit`, but a change that removes an enterprise source still named by a project in `documents` saves nothing.
#[cfg(feature = "local-store")]
pub fn commit_checked(
    workspace: &mut Workspace,
    request: PreviewCommit<Request>,
    documents: &[&sam_domain::workspace::ProjectDocument],
) -> Result<Saved, String> {
    let current = preview(workspace, &request.request)?;
    let refusals = removal_refusals(documents, &current.after.dictionary);
    if !refusals.is_empty() {
        return Err(format!(
            "The change removes an enterprise funding source that a project still names. Nothing was saved. {}",
            refusals.join(" ")
));
    }
    commit(workspace, request)
}

/// `commit_checked` over every project saved in the workspace: the dictionary dialog's local Commit.
#[cfg(feature = "local-store")]
pub fn commit_in_workspace(workspace: &mut Workspace, request: PreviewCommit<Request>) -> Result<Saved, String> {
    let summaries = workspace.list()?;
    let ids: Vec<&str> = summaries.iter().map(|s| s.id.as_str()).collect();
    let loaded = workspace.load_project_group(&ids)?;
    let documents: Vec<&sam_domain::workspace::ProjectDocument> = loaded.iter().map(|r| &r.state.document).collect();
    commit_checked(workspace, request, &documents)
}

/// The project's funding sources whose enterprise reference the saved dictionary does not hold (the same check a
/// project edit can run before staging). Empty when every reference resolves.
pub fn project_dangling(document: &sam_domain::workspace::ProjectDocument, saved: &Saved) -> Vec<String> {
    dangling_references(&records(document), &saved.dictionary)
}

/// One project's figures for the enterprise report (FIN-BUDGET-3): its project-scope current budget and the funding
/// rows whose project source names an enterprise source.
pub fn project_finance(document: &sam_domain::workspace::ProjectDocument, eps_node_id: Option<String>) -> sam_domain::finance_dictionary::ProjectFinance {
    let rows = records(document);
    let current_budget = rows.iter().find_map(|r| match r {
        Record::Budget { scope: sam_domain::finance::Scope::Project, current, .. } => current.clone(),
        _ => None,
    });
    let enterprise: std::collections::BTreeMap<&str, &str> = rows
.iter()
.filter_map(|r| match r {
            Record::Source { id, enterprise_id: Some(e), .. } => Some((id.as_str(), e.as_str())),
            _ => None,
        })
.collect();
    let funding = rows
.iter()
.filter_map(|r| match r {
            Record::Funding { source_id, amount, .. } => enterprise.get(source_id.as_str()).map(|e| ((*e).to_owned(), amount.clone())),
            _ => None,
        })
.collect();
    sam_domain::finance_dictionary::ProjectFinance { project_id: document.input.project.id.clone(), eps_node_id, current_budget, funding }
}

/// The enterprise budget and funding report over every project of the workspace (FIN-BUDGET-3): EPS budget
/// distribution over the EPS tree and each funding source's allocation to projects.
#[cfg(feature = "local-store")]
pub fn enterprise_report_in_workspace(workspace: &Workspace) -> Result<serde_json::Value, String> {
    let saved = workspace.finance_dictionary()?;
    let eps = workspace.eps_directory()?;
    let nodes: Vec<sam_domain::finance_dictionary::EpsNode> = eps
.nodes
.iter()
.map(|(id, n)| sam_domain::finance_dictionary::EpsNode { id: id.clone(), parent_id: n.parent_source_id.clone() })
.collect();
    let summaries = workspace.list()?;
    let ids: Vec<&str> = summaries.iter().map(|s| s.id.as_str()).collect();
    let loaded = workspace.load_project_group(&ids)?;
    let projects: Vec<_> = loaded
.iter()
.map(|r| {
            let id = &r.state.document.input.project.id;
            project_finance(&r.state.document, eps.placements.get(id).cloned())
        })
.collect();
    sam_domain::finance_dictionary::enterprise_report(&saved.dictionary, &nodes, &projects)
}


/// A new or imported project takes the enterprise default financial period calendar and its periods (the standard behaviour: the default
/// calendar is the one a project gets when it is created or imported). Does nothing when the dictionary has no default or
/// the project already holds a financial calendar. True when the calendar was copied in.
#[cfg(feature = "local-store")]
pub fn seed_default_calendar(path: &std::path::Path, project_id: &str) -> Result<bool, String> {
    seed_default_calendar_in(&mut Workspace::open(path)?, project_id)
}

/// `seed_default_calendar` on an open workspace (the desktop's own store; the CLI and the wizard open one by path).
#[cfg(feature = "local-store")]
pub fn seed_default_calendar_in(store: &mut Workspace, project_id: &str) -> Result<bool, String> {
    let saved = store.finance_dictionary()?;
    let Some(calendar) = saved.dictionary.period_calendars.iter().find(|c| c.default) else { return Ok(false) };
    let session = crate::Session::open(store, project_id)?;
    if sam_domain::finance::read(session.document())?.iter().any(|r| matches!(r, sam_domain::finance::Record::Calendar { .. })) {
        return Ok(false);
    }
    let changes: Vec<serde_json::Value> = calendar
.project_records()
.iter()
.map(|record| serde_json::json!({"command": "edit_finance", "edit": {"operation": "save", "record": record, "replace": false}}))
.collect();
    let request = serde_json::from_value(serde_json::json!({"expected_revision": session.revision(), "changes": changes}))
.map_err(|e| e.to_string())?;
    let staged = crate::finance_network::stage(crate::lan::ProjectRevision { revision: session.revision(), state: session.state().clone() }, &request)?;
    store.save_project_group([(staged.revision(), staged.state(), staged.dirty())])?;
    Ok(true)
}
