//! "You can type a new unique ID"). The desktop calls these; the server decides every rule.
use super::{Client, RequestError, outcome_unknown};
use sam_commands::{
    lan::PreviewCommit,
    project_rename::{Preview, Receipt, Request},
};

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// What a new Project ID would change, and every project that follows; nothing is stored.
    pub async fn preview_project_rename(&self, id: &str, request: &Request) -> Result<Preview, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("rename-preview"))?).json(request)).await?).await
    }

    /// Store the reviewed new Project ID. The server recomputes the Preview and stores nothing if it differs.
    pub async fn commit_project_rename(&self, id: &str, approval: &PreviewCommit<Request>) -> Result<Receipt, RequestError> {
        let url = self.project_url(id, Some("rename"))?;
        self.send_project(self.http.post(url).json(approval)).await
.map_err(|error| {
                if outcome_unknown(&error) {
                    let message = format!(
                        "{} The outcome is unknown: check the project list for {id} and {} before changing the ID again.",
                        error.message.trim_end(), approval.request.new_id
);
                    RequestError { status: error.status, current_revision: error.current_revision, message }
                } else {
                    error
                }
            })
    }
}
