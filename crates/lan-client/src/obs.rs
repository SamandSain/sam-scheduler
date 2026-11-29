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

impl Client {
    pub fn obs(&self) -> Result<Directory, RequestError> {
        let url = self.origin.join("/api/v1/obs")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        self.project_response(self.send(self.http.get(url))?)
    }

    /// Save a change (administrator); returns the OBS now saved.
    pub fn commit_obs(&self, change: &Change) -> Result<Directory, RequestError> {
        let answer: Committed = self.admin_post("/api/v1/admin/obs", change)?;
        Ok(answer.obs)
    }

    pub fn preview_obs_import(&self, change: &Change) -> Result<ImportPreview, RequestError> {
        self.admin_post("/api/v1/admin/obs-import-preview", change)
    }

    pub fn commit_obs_import(&self, change: &Change, approved: &str) -> Result<Directory, RequestError> {
        self.admin_post("/api/v1/admin/obs-import", &PreviewCommit {
            request: change,
            preview_sha256: approved.to_owned(),
        })
    }

    pub fn preview_compat_import(&self, request: &FileRequest) -> Result<SharedPreview, RequestError> {
        let path = if request.is_xlsx() { "/api/v1/xlsx-import-preview" } else { "/api/v1/admin/source-import-preview" };
        self.admin_post(path, request)
    }

    pub fn commit_compat_import(&self, request: FileRequest, approved: &str) -> Result<SharedPreview, RequestError> {
        let path = if request.is_xlsx() { "/api/v1/xlsx-import" } else { "/api/v1/admin/source-import" };
        self.admin_post(path, &PreviewCommit {
            request,
            preview_sha256: approved.to_owned(),
        })
    }
}
