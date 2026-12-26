//! Progress by phone (apps/server/src/progress_links.rs): the questions of a project, and what came back.
use super::{Client, RequestError};
use sam_commands::{lan::{ProgressLinkChange, ProgressLinks}, progress_sheet::phone::Sent};

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    pub async fn progress_links(&self, project: &str) -> Result<ProgressLinks, RequestError> {
        self.send_project(self.http.get(self.project_url(project, Some("progress-links"))?)).await
    }

    /// Makes one change. It is saved when this answers.
    pub async fn change_progress_links(&self, project: &str, change: &ProgressLinkChange) -> Result<ProgressLinks, RequestError> {
        self.send_project(self.http.post(self.project_url(project, Some("progress-links"))?).json(change)).await
    }

    pub async fn progress_link_answers(&self, project: &str, link: i64) -> Result<Sent, RequestError> {
        let mut url = self.project_url(project, Some("progress-links"))?;
        if let Ok(mut path) = url.path_segments_mut() { path.push(&link.to_string()); }
        self.send_project(self.http.get(url)).await
    }
}

/// The address to send: the page is on the project's own server.
pub fn address(origin: &str, token: &str) -> String { format!("{}/p/{token}", origin.trim_end_matches('/')) }
