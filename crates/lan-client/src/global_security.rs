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

impl Client {
    pub fn global_security(&self) -> Result<GlobalSecurity, RequestError> {
        let url = self.origin.join("/api/v1/admin/global-security")
.map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))?;
        self.project_response(self.send(self.http.get(url))?)
    }

    pub fn preview_global_security(&self, change: &Change) -> Result<Preview, RequestError> {
        self.admin_post("/api/v1/admin/global-security-preview", change)
    }

    pub fn commit_global_security(&self, approval: &PreviewCommit<Change>) -> Result<Settings, RequestError> {
        let answer: Committed = self.admin_post("/api/v1/admin/global-security", approval)?;
        Ok(answer.settings)
    }
}
