//! Client calls for reviewed project copy and project delete on SAM's own server (STRUCTURE-015, part 2).
//! SAM specification: The standard Copy/Paste and Delete of a project run inside the Enterprise Projects window of an
//! the database database; this is the same reviewed copy and guarded delete over SAM's server. The desktop and the
//! command line call these; nothing here decides a rule.
use super::{Client, RequestError, outcome_unknown};
use sam_commands::{
    lan::PreviewCommit,
    project_copy::{CopyPreview, CopyReceipt, CopyRequest, DeletePreview, DeleteReceipt, DeleteRequest},
};

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// What a copy of `request.source` would carry and leave behind; nothing is stored.
    pub async fn preview_project_copy(&self, request: &CopyRequest) -> Result<CopyPreview, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(&request.source, Some("copy-preview"))?).json(request)).await?).await
    }

    /// Store the reviewed copy. The server recomputes the Preview and stores nothing if it differs.
    pub async fn commit_project_copy(&self, approval: &PreviewCommit<CopyRequest>) -> Result<CopyReceipt, RequestError> {
        let url = self.project_url(&approval.request.source, Some("copy"))?;
        self.send_project(self.http.post(url).json(approval)).await
.map_err(|error| {
                if outcome_unknown(&error) {
                    let message = format!(
                        "{} The outcome is unknown: check the project list for {} before copying again.",
                        error.message.trim_end(), approval.request.new_id
);
                    RequestError { status: error.status, current_revision: error.current_revision, message }
                } else {
                    error
                }
            })
    }

    /// What a delete would remove and every reason it is refused; nothing is deleted.
    pub async fn preview_project_delete(&self, request: &DeleteRequest) -> Result<DeletePreview, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(&request.project, Some("delete-preview"))?).json(request)).await?).await
    }

    /// Delete the reviewed project (a server administrator only). The server recomputes the Preview and deletes
    /// nothing if it differs or has a refusal.
    pub async fn commit_project_delete(&self, approval: &PreviewCommit<DeleteRequest>) -> Result<DeleteReceipt, RequestError> {
        let url = self.project_url(&approval.request.project, Some("delete"))?;
        self.send_project(self.http.post(url).json(approval)).await
.map_err(|error| {
                if outcome_unknown(&error) {
                    let message = format!(
                        "{} The outcome is unknown: check the project list for {} before deleting again.",
                        error.message.trim_end(), approval.request.project
);
                    RequestError { status: error.status, current_revision: error.current_revision, message }
                } else {
                    error
                }
            })
    }
}
