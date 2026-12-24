//! Client calls for record-level merging of concurrent shared edits. SAM's own server
//! only; the rules are `sam_commands::record_merge`. A Preview writes nothing; a Commit saves only the reviewed merge.
use super::{Client, RequestError};
use sam_commands::{lan::ProjectRevision, record_merge::{Commit, Preview, Request, Undo, Undone}};

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// Merge an edit made at `request.base_revision` onto the project as it is now, and list its conflicts.
    pub async fn record_merge_preview(&self, id: &str, request: &Request) -> Result<Preview, RequestError> {
        self.edit_request(id, "record-merge-preview", request).await
    }

    /// Save the reviewed merge: refused (nothing saved) when the project moved since the Preview, the digest
    /// differs, a conflict has no choice, or the account lost a privilege.
    pub async fn record_merge_commit(&self, id: &str, commit: &Commit) -> Result<ProjectRevision, RequestError> {
        self.edit_request(id, "record-merge", commit).await
    }

    /// Take back one saved change of the caller's own; what others changed since stays.
    pub async fn undo_own_change(&self, id: &str, request: &Undo) -> Result<Undone, RequestError> {
        self.edit_request(id, "undo", request).await
    }
}
