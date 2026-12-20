//! Global security profiles and user OBS assignments (ADMINISTRATION-001, -002), for an administrator.
use crate::{Client, RequestError};
use sam_domain::global_security::{Change, Settings};
use sam_commands::lan::PreviewCommit;

/// What the server answers a read with: the settings, the accounts and the project security profiles.
#[derive(Debug, serde::Deserialize)]
pub struct GlobalSecurity {
    pub settings: Settings,
    pub accounts: Vec<String>,
    pub project_profiles: Vec<String>,
}

#[derive(serde::Deserialize)]
struct Committed {
    settings: Settings,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct Preview {
    pub settings: Settings,
    pub preview_sha256: String,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    pub async fn global_security(&self) -> Result<GlobalSecurity, RequestError> {
        let url = self.origin.join("/api/v1/admin/global-security")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        self.project_response(self.send(self.http.get(url)).await?).await
    }

    pub async fn preview_global_security(&self, change: &Change) -> Result<Preview, RequestError> {
        self.admin_post("/api/v1/admin/global-security-preview", change).await
    }

    pub async fn commit_global_security(&self, approval: &PreviewCommit<Change>) -> Result<Settings, RequestError> {
        let answer: Committed = self.admin_post("/api/v1/admin/global-security", approval).await?;
        Ok(answer.settings)
    }
}
