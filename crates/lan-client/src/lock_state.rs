//! Who holds a project on SAM's own server (ADMINISTRATION-004). Read on every target, the browser included; taking,
//! releasing and checking out stay in `checkout` (they need the local workspace).
use super::{Client, RequestError};
use serde::Deserialize;

/// A lock as the server reports it. `yours` is true when the caller's own account holds it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct RemoteLock {
    pub project_id: String,
    pub kind: String,
    pub holder: String,
    pub base_revision: i64,
    pub yours: bool,
}

#[derive(Debug, Deserialize)]
pub struct LockStatus {
    pub project_id: String,
    pub revision: i64,
    pub lock: Option<RemoteLock>,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// Who holds the project, if anyone.
    pub async fn lock_status(&self, id: &str) -> Result<LockStatus, RequestError> {
        self.project_response(self.send(self.http.get(self.project_url(id, Some("lock"))?)).await?).await
    }
}
