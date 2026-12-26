//! The shared OBS (STRUCTURE-004): any account reads it; an administrator saves a change carrying the
//! revision it was read at.
use crate::{Client, RequestError};
use sam_domain::obs::{Change, Directory};
use sam_commands::{lan::PreviewCommit, obs_xer::ImportPreview};
use sam_commands::obs_import::{FileRequest, SharedPreview};

#[derive(serde::Deserialize)]
struct Committed {
    obs: Directory,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    pub async fn obs(&self) -> Result<Directory, RequestError> {
        let url = self.origin.join("/api/v1/obs")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        self.project_response(self.send(self.http.get(url)).await?).await
    }

    /// Save a change (administrator); returns the OBS now saved.
    pub async fn commit_obs(&self, change: &Change) -> Result<Directory, RequestError> {
        let answer: Committed = self.admin_post("/api/v1/admin/obs", change).await?;
        Ok(answer.obs)
    }

    pub async fn preview_obs_import(&self, change: &Change) -> Result<ImportPreview, RequestError> {
        self.admin_post("/api/v1/admin/obs-import-preview", change).await
    }

    pub async fn commit_obs_import(&self, change: &Change, approved: &str) -> Result<Directory, RequestError> {
        self.admin_post("/api/v1/admin/obs-import", &PreviewCommit {
            request: change,
            preview_sha256: approved.to_owned(),
        }).await
    }

    /// Whether the server's `/health` says it reads a file's bytes as base64 text. An older server does not say so, and an
    /// answer that cannot be read counts as not saying so: the older list form is read by every server.
    pub async fn reads_file_base64(&self) -> bool {
        let Ok(url) = self.origin.join("/health") else { return false };
        let Ok(response) = self.send(self.http.get(url)).await else { return false };
        let Ok(health) = response.json::<serde_json::Value>().await else { return false };
        health.get("reads").and_then(|reads| reads.as_array())
.is_some_and(|reads| reads.iter().any(|name| name.as_str() == Some(sam_commands::obs_import::READS_FILE_BASE64)))
    }

    /// An import request sent in the form the server reads: base64 to a server that says it reads base64, else the older
    /// list of numbers, and then a body over the request limit is refused here with the sentence for that form.
    async fn import_post(&self, path: &str, mut body: serde_json::Value) -> Result<SharedPreview, RequestError> {
        if !self.reads_file_base64().await {
            sam_commands::obs_import::bytes_as_list(&mut body);
            let limit = sam_domain::request_policy::limit_for_path(path);
            if serde_json::to_vec(&body).is_ok_and(|bytes| bytes.len() > limit) {
                let reason = sam_domain::request_policy::refusal_for_list_import(limit);
                return Err(RequestError::new(Some(413), None, format!(
                    "SAM LAN 413 request_too_large. {}", sam_domain::file_messages::nothing_saved(reason),
)));
            }
        }
        // A workbook is anybody's to send; XER and XML go to the administration's addresses.
        let sent = if path.starts_with("/api/v1/admin/") { self.admin_post(path, &body).await } else { self.server_post(path, &body).await };
        sent.map_err(|mut error| {
            // A lost commit reply cannot tell us whether the write succeeded.
            if path.ends_with("-preview") || matches!(error.status, Some(400..=499)) {
                error.message = sam_domain::file_messages::nothing_saved(error.message);
            }
            error
        })
    }

    pub async fn preview_compat_import(&self, request: &FileRequest) -> Result<SharedPreview, RequestError> {
        let path = if request.is_xlsx() { "/api/v1/xlsx-import-preview" } else { "/api/v1/admin/source-import-preview" };
        let body = serde_json::to_value(request).map_err(|error| RequestError::new(None, None, format!("Could not prepare the import request. {error}. Nothing was saved.")))?;
        self.import_post(path, body).await
    }

    pub async fn commit_compat_import(&self, request: FileRequest, approved: &str) -> Result<SharedPreview, RequestError> {
        let path = if request.is_xlsx() { "/api/v1/xlsx-import" } else { "/api/v1/admin/source-import" };
        let body = serde_json::to_value(PreviewCommit { request, preview_sha256: approved.to_owned() })
.map_err(|error| RequestError::new(None, None, format!("Could not prepare the import request. {error}. Nothing was saved.")))?;
        self.import_post(path, body).await
    }
}
