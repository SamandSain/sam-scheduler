//! Drafts kept in files beside a workspace: the browser has no workspace, so nothing is stored or found.
use sam_domain::workspace::ProjectState;
use std::path::{Path, PathBuf};

const NOT_AVAILABLE: &str = "Drafts are not kept in the browser.";

#[derive(Clone, Debug)]
pub struct StandaloneDraft {
    pub project_id: String,
    /// The stored revision this work started from.
    pub base_revision: i64,
    pub state: ProjectState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedDurationDraft {
    pub origin: String,
    pub project_id: String,
    /// The shared revision this edit was staged on.
    pub base_revision: i64,
    pub activity_id: String,
    /// Original Duration before the edit and as edited, in whole minutes.
    pub original_minutes: u32,
    pub minutes: u32,
}

/// How a saved draft relates to the project's stored head now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Current,
    Stale { head: i64 },
    ProjectGone,
}

pub fn fit(base_revision: i64, head: Option<i64>) -> Fit {
    match head {
        None => Fit::ProjectGone,
        Some(head) if head == base_revision => Fit::Current,
        Some(head) => Fit::Stale { head },
    }
}

pub fn standalone_path(workspace: &Path, _project_id: &str) -> PathBuf {
    workspace.to_path_buf()
}

pub fn shared_path(workspace: &Path, _origin: &str, _project_id: &str) -> PathBuf {
    workspace.to_path_buf()
}

pub fn write_standalone(_workspace: &Path, _draft: &StandaloneDraft) -> Result<(), String> {
    Err(NOT_AVAILABLE.into())
}

pub fn read_standalone(_workspace: &Path, _project_id: &str) -> Result<Option<StandaloneDraft>, String> {
    Ok(None)
}

pub fn remove_standalone(_workspace: &Path, _project_id: &str) -> Result<(), String> {
    Ok(())
}

pub fn write_shared_duration(_workspace: &Path, _draft: &SharedDurationDraft) -> Result<(), String> {
    Err(NOT_AVAILABLE.into())
}

pub fn read_shared_duration(_workspace: &Path, _origin: &str, _project_id: &str) -> Result<Option<SharedDurationDraft>, String> {
    Ok(None)
}

pub fn remove_shared_duration(_workspace: &Path, _origin: &str, _project_id: &str) -> Result<(), String> {
    Ok(())
}
