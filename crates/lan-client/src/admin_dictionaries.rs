//! The shared Admin Categories dictionary (read by any signed-in account; previewed and committed by an
//! administrator). The desktop and the command line share these calls. A Commit carries the request that was
//! previewed and that Preview's SHA-256; a lost answer has an unknown outcome, so read the dictionary again before
//! sending it twice.
use crate::{Client, RequestError};
use sam_commands::{admin_categories::{Preview, Request}, lan::PreviewCommit};
use sam_domain::categories::Saved;

/// The server's Preview answer: the Preview itself plus `refusals`, what the assignment guard would refuse now.
#[derive(serde::Deserialize)]
pub struct CategoriesReview {
    #[serde(flatten)]
    pub preview: Preview,
    #[serde(default)]
    pub refusals: Vec<String>,
}

#[derive(serde::Deserialize)]
struct Committed {
    after: Saved,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// The saved Admin Categories (revision 0 and the defaults when none was ever saved).
    pub async fn admin_categories(&self) -> Result<Saved, RequestError> {
        let url = self.origin.join("/api/v1/admin-categories")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        self.project_response(self.send(self.http.get(url)).await?).await
    }

    /// Review a change without saving anything (administrator).
    pub async fn preview_admin_categories(&self, request: &Request) -> Result<CategoriesReview, RequestError> {
        self.admin_post("/api/v1/admin/admin-categories-preview", request).await
    }

    /// Save a previewed change (administrator); returns the categories now saved.
    pub async fn commit_admin_categories(&self, commit: &PreviewCommit<Request>) -> Result<Saved, RequestError> {
        let answer: Committed = self.admin_post("/api/v1/admin/admin-categories", commit).await?;
        Ok(answer.after)
    }

    /// The saved currency dictionary (any signed-in account reads it).
    pub async fn currency_dictionary(&self) -> Result<sam_domain::currencies::Saved, RequestError> {
        let url = self.origin.join("/api/v1/currencies")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        self.project_response(self.send(self.http.get(url)).await?).await
    }
}
