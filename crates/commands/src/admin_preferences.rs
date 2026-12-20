//! Reviewed Admin Preferences: Preview names every changed setting in plain words and binds the
//! request to the exact before and after; Commit saves only if that Preview still holds.
use crate::lan::PreviewCommit;
use sam_domain::admin_preferences::{Change, Preferences};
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
    pub before: Preferences,
    pub after: Preferences,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

/// Bind the request and the exact before and after (object keys sorted, so insertion order cannot matter).
pub fn identity(request: &Request, before: &Preferences, after: &Preferences) -> Result<String, String> {
    let mut input = serde_json::to_value(("sam-admin-preferences-preview-v1", request, before, after))
.map_err(|e| e.to_string())?;
    input.sort_all_objects();
    Ok(sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?))
}

#[cfg(feature = "local-store")]
pub fn read(workspace: &Workspace) -> Result<Preferences, String> {
    workspace.admin_preferences()
}

/// Review a request against the given saved preferences (no storage access, nothing saved).
pub fn preview_against(before: &Preferences, request: &Request) -> Result<Preview, String> {
    let plan = before.plan(&request.change)?;
    let preview_sha256 = identity(request, before, &plan.after)?;
    Ok(Preview { before: before.clone(), after: plan.after, lines: plan.lines, preview_sha256 })
}

#[cfg(feature = "local-store")]
pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
    preview_against(&workspace.admin_preferences()?, request)
}

/// Save the reviewed change. The Preview is recomputed from what is saved now; if it differs from the
/// one the author approved, nothing is saved.
#[cfg(feature = "local-store")]
pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<Preferences, String> {
    let current = preview(workspace, &commit.request)?;
    if current.preview_sha256 != commit.preview_sha256 {
        return Err("The Admin Preferences changed since this Preview. Review the change again. Nothing was saved.".into());
    }
    workspace.apply_admin_preferences(commit.request.change)
}
