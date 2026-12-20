//! Client calls for the Activity Discussion and the activity owner on SAM's own server (ACTIVITIES-020 and
//! ACTIVITIES-021). The desktop (A11-DISCUSSION-OWNER-2) calls these; the server decides every rule.
use super::{Client, RequestError};
use sam_domain::discussions::{MarkRead, NewPost, OwnerRequest, Post};
use serde::Deserialize;
use std::collections::BTreeMap;

/// One activity's discussion as the caller sees it (GET /discussion).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct DiscussionView {
    pub activity_id: String,
    pub posts: Vec<Post>,
    pub total: i64,
    pub unread: i64,
    pub last_read_seq: i64,
    pub latest_seq: i64,
    pub owner: Option<String>,
    pub can_post: bool,
}

/// The two column values for every activity of the project (GET /discussion-summary).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct DiscussionSummary {
    pub unread: BTreeMap<String, i64>,
    pub owners: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ReadPosition {
    pub activity_id: String,
    pub last_read_seq: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct OwnerReceipt {
    pub activity_id: String,
    pub owner: Option<String>,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// `filter` is all, received or sent; `sort` is newest or oldest. Reading marks nothing read.
    pub async fn read_discussion(&self, id: &str, activity: &str, filter: &str, sort: &str) -> Result<DiscussionView, RequestError> {
        let mut url = self.project_url(id, Some("discussion"))?;
        url.query_pairs_mut().append_pair("activity", activity).append_pair("filter", filter).append_pair("sort", sort);
        self.project_response(self.send(self.http.get(url)).await?).await
    }

    /// Post one comment as the caller. A lost answer has an unknown outcome: read the discussion before posting again.
    pub async fn post_comment(&self, id: &str, request: &NewPost) -> Result<Post, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("discussion"))?).json(request)).await?).await
    }

    pub async fn mark_discussion_read(&self, id: &str, request: &MarkRead) -> Result<ReadPosition, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("discussion-read"))?).json(request)).await?).await
    }

    pub async fn discussion_summary(&self, id: &str) -> Result<DiscussionSummary, RequestError> {
        self.project_response(self.send(self.http.get(self.project_url(id, Some("discussion-summary"))?)).await?).await
    }

    pub async fn set_activity_owner(&self, id: &str, request: &OwnerRequest) -> Result<OwnerReceipt, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("activity-owner"))?).json(request)).await?).await
    }
}
