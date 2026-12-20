//! Reviewed currency dictionary: Preview names every change in plain words and binds the request to the exact
//! before and after; Commit saves only if that Preview still holds. Display and conversion helpers read the
//! saved dictionary and never touch stored money.
use crate::lan::PreviewCommit;
use sam_domain::currencies::{Change, Saved};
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
    let mut input = serde_json::to_value(("sam-currency-dictionary-preview-v1", request, before, after)).map_err(|e| e.to_string())?;
    input.sort_all_objects();
    Ok(sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?))
}

#[cfg(feature = "local-store")]
pub fn read(workspace: &Workspace) -> Result<Saved, String> {
    workspace.currency_dictionary()
}

/// Review a request against the given saved dictionary (no storage access, nothing saved).
pub fn preview_against(before: &Saved, request: &Request) -> Result<Preview, String> {
    let plan = before.plan(&request.change)?;
    let preview_sha256 = identity(request, before, &plan.after)?;
    Ok(Preview { before: before.clone(), after: plan.after, lines: plan.lines, preview_sha256 })
}

#[cfg(feature = "local-store")]
pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
    preview_against(&workspace.currency_dictionary()?, request)
}

/// Save the reviewed change. The Preview is recomputed from what is saved now; if it differs from the one the
/// author approved, nothing is saved.
#[cfg(feature = "local-store")]
pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<Saved, String> {
    let current = preview(workspace, &commit.request)?;
    if current.preview_sha256 != commit.preview_sha256 {
        return Err("The currency dictionary changed since this Preview. Review the change again. Nothing was saved.".into());
    }
    workspace.apply_currency_dictionary(commit.request.change)
}

/// An exact stored amount as the dictionary's display text for `currency` (display only).
pub fn display(saved: &Saved, currency: &str, amount: &str) -> Result<String, String> {
    saved.dictionary.format_amount(currency, amount)
}

/// An exact stored amount converted for display (rounded only in the returned text).
pub fn convert(saved: &Saved, amount: &str, from: &str, to: &str) -> Result<String, String> {
    saved.dictionary.convert(amount, from, to)
}

/// Plain-words reasons a dictionary cannot lose currencies: stored money in `documents` still names a currency
/// that `after` no longer lists (empty when nothing is in the way).
pub fn removal_refusals(documents: &[&sam_domain::workspace::ProjectDocument], after: &sam_domain::currencies::Dictionary) -> Vec<String> {
    let mut lines = Vec::new();
    for doc in documents {
        for line in crate::costs::unknown_currency_lines(doc, after) {
            lines.push(format!("Project {}: {line}", doc.input.project.id));
        }
    }
    lines
}

/// `commit`, but a change that removes a currency still used by stored money in `documents` (every project of
/// the workspace, supplied by the caller) saves nothing.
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
            "The change removes a currency that stored amounts still use. Nothing was saved. {}",
            refusals.join(" ")
));
    }
    commit(workspace, request)
}

/// The request that would make the saved dictionary the one an XER carries in CURRTYPE and UMEASURE
/// (ADMINISTRATION-015 part 3). Nothing is saved: review it with `preview_against` or `preview`, then `commit`.
/// Also returns the reviewer's notes from the read.
pub fn request_from_xer(
    saved: &Saved,
    raw: Vec<u8>,
    encoding: sam_exchange::TextEncoding,
) -> Result<(Request, Vec<String>), String> {
    sam_exchange::check_incoming_xer(&raw, Some(encoding))?;
    let imported = sam_exchange::currency_import::dictionary_from_bytes(raw, encoding)?;
    sam_exchange::require_whole_file(&imported.notes)?;
    Ok((Request { change: Change { expected_revision: saved.revision, dictionary: imported.dictionary } }, imported.notes))
}

/// Review an XER's currencies against the workspace's saved dictionary (no storage write).
#[cfg(feature = "local-store")]
pub fn preview_xer(
    workspace: &Workspace,
    raw: Vec<u8>,
    encoding: sam_exchange::TextEncoding,
) -> Result<(Preview, Vec<String>), String> {
    let saved = workspace.currency_dictionary()?;
    let (request, notes) = request_from_xer(&saved, raw, encoding)?;
    Ok((preview_against(&saved, &request)?, notes))
}

/// `commit_checked` over every project saved in the workspace: the dictionary dialog's local Commit. A change
/// that removes a currency a saved project's money still uses saves nothing and names where the money is.
#[cfg(feature = "local-store")]
pub fn commit_in_workspace(workspace: &mut Workspace, request: PreviewCommit<Request>) -> Result<Saved, String> {
    let summaries = workspace.list()?;
    let ids: Vec<&str> = summaries.iter().map(|s| s.id.as_str()).collect();
    let records = workspace.load_project_group(&ids)?;
    let documents: Vec<&sam_domain::workspace::ProjectDocument> = records.iter().map(|r| &r.state.document).collect();
    commit_checked(workspace, request, &documents)
}
