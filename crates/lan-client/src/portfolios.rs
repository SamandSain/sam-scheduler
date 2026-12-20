//! Shared project portfolios (STRUCTURE-002): the portfolios this account may see with their members,
//! and a change to its own portfolios (an administrator's to any). A change carries the revision it was
//! read at; a lost answer has an unknown outcome, so read the portfolios again before sending it twice.
use crate::{Client, RequestError};
use sam_domain::portfolios::{Change, Listing};

#[derive(serde::Deserialize)]
struct Committed {
    listing: Listing,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    pub async fn portfolios(&self) -> Result<Listing, RequestError> {
        let url = self
.origin
.join("/api/v1/portfolios")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        self.project_response(self.send(self.http.get(url)).await?).await
    }

    /// Save a change; returns the portfolios this account now sees.
    pub async fn commit_portfolios(&self, change: &Change) -> Result<Listing, RequestError> {
        let url = self
.origin
.join("/api/v1/portfolios")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        let request = self.http.post(url).json(change);
        let sent = crate::record_commit::body_bytes(&request);
        let result = self.send_project(request).await;
        let answer: Committed = self.after_record_commit(result, "/api/v1/portfolios", &[], sent.as_deref()).await?;
        Ok(answer.listing)
    }
}
