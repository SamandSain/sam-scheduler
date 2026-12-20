//! Personal display and assistance preferences. A warning change goes through Preview
//! and Commit, which rechecks the exact proposal under the workspace transaction.
use sam_domain::user_preferences::{Change, Preferences, Preview};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Saved {
    pub preferences: Preferences,
    pub lines: Vec<String>,
}

#[cfg(feature = "local-store")]
pub fn read(workspace: &Workspace) -> Result<Preferences, String> {
    workspace.user_preferences()
}

#[cfg(feature = "local-store")]
pub fn save(workspace: &mut Workspace, change: &Change) -> Result<Saved, String> {
    let (preferences, lines) = workspace.apply_user_preferences(change)?;
    Ok(Saved { preferences, lines })
}

#[cfg(feature = "local-store")]
pub fn preview(workspace: &Workspace, change: &Change) -> Result<Preview, String> {
    read(workspace)?.preview(change)
}

#[cfg(feature = "local-store")]
pub fn commit(workspace: &mut Workspace, approval: &crate::lan::PreviewCommit<Change>) -> Result<Saved, String> {
    let (preferences, lines) = workspace.commit_user_preferences(&approval.request, &approval.preview_sha256)?;
    Ok(Saved { preferences, lines })
}
