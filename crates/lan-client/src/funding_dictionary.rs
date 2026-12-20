//! The shared enterprise funding source dictionary (RESOURCES-012): any signed-in account reads it, only a SAM
//! administrator previews and commits a change. A Commit carries the request that was previewed and that
//! Preview's SHA-256; a lost answer has an unknown outcome, so read the dictionary again before sending it twice.
use crate::{Client, RequestError};
use sam_commands::{finance_dictionary::{Preview, Request}, lan::PreviewCommit};
use sam_domain::finance_dictionary::Saved;

/// The server's Commit answer: the Preview with `saved` set; only the dictionary now saved is read.
#[derive(serde::Deserialize)]
struct Committed {
    after: Saved,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// The saved dictionary (revision 0 and no sources when none was ever saved).
    pub async fn funding_dictionary(&self) -> Result<Saved, RequestError> {
        let url = self.origin.join("/api/v1/funding-dictionary")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        self.project_response(self.send(self.http.get(url)).await?).await
    }

    /// Review a change without saving anything (administrator).
    pub async fn preview_funding_dictionary(&self, request: &Request) -> Result<Preview, RequestError> {
        self.admin_post("/api/v1/admin/funding-dictionary-preview", request).await
    }

    /// Save a previewed change (administrator); returns the dictionary now saved.
    pub async fn commit_funding_dictionary(&self, commit: &PreviewCommit<Request>) -> Result<Saved, RequestError> {
        let answer: Committed = self.admin_post("/api/v1/admin/funding-dictionary", commit).await?;
        Ok(answer.after)
    }
}
