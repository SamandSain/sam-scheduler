//! Client calls for making a project's reflection into its own project on SAM's server (CONTROLS-005 part 3).
//! The same reviewed Preview and Commit as a project copy; nothing here decides a rule.
use super::{Client, RequestError, outcome_unknown};
use sam_commands::{
    lan::PreviewCommit,
    project_copy::{CopyPreview, CopyReceipt},
    reflection_project::Request,
};

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// What the new project would carry; nothing is stored.
    pub async fn preview_reflection_project(&self, request: &Request) -> Result<CopyPreview, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(&request.source, Some("reflection-project-preview"))?).json(request)).await?).await
    }

    /// Store the reviewed project. The server recomputes the Preview and stores nothing if it differs.
    pub async fn commit_reflection_project(&self, approval: &PreviewCommit<Request>) -> Result<CopyReceipt, RequestError> {
        let url = self.project_url(&approval.request.source, Some("reflection-project"))?;
        self.send_project(self.http.post(url).json(approval)).await
.map_err(|error| {
                if outcome_unknown(&error) {
                    let message = format!(
                        "{} The outcome is unknown: check the project list for {} before creating it again.",
                        error.message.trim_end(), approval.request.new_id
);
                    RequestError { status: error.status, current_revision: error.current_revision, message }
                } else {
                    error
                }
            })
    }
}
