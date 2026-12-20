//! Client calls for Issue Notify on SAM's own server (CONTROLS-017). The desktop calls these; the server decides every
//! rule. Notify records into SAM's local mail capture and the issue's history; nothing is sent.
use super::{Client, RequestError};
use sam_domain::issue_notify::{Member, Notify, Record};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Members {
    pub members: Vec<Member>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct History {
    pub history: Vec<Record>,
}

/// What the server answers to a recorded notification.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub recorded: bool,
    pub sent: bool,
    pub seq: i64,
    pub captured: Vec<i64>,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// The project's members, each with the SMTP address of their own E-Mail settings when they have one.
    pub async fn notify_members(&self, id: &str) -> Result<Members, RequestError> {
        self.project_response(self.send(self.http.get(self.project_url(id, Some("issue-notify-members"))?)).await?).await
    }

    /// Record a notification about one issue. A lost answer has an unknown outcome: read the history before again.
    pub async fn notify_issue(&self, id: &str, request: &Notify) -> Result<Receipt, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("issue-notify"))?).json(request)).await?).await
    }

    /// One issue's notification history, newest first.
    pub async fn notify_history(&self, id: &str, issue: &str) -> Result<History, RequestError> {
        let mut url = self.project_url(id, Some("issue-notify-history"))?;
        url.query_pairs_mut().append_pair("issue", issue);
        self.project_response(self.send(self.http.get(url)).await?).await
    }
}
