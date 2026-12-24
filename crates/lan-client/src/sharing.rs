//! Sharing one project: the Share window's calls, and opening somebody's link.
use super::{Client, RequestError};
use sam_domain::sharing::{Change, Changed, Opened, Sharing};

/// The accounts a server makes for whoever opens a project's link without signing in begin like this. No person's does.
const VISITOR: &str = "link-";

/// Whether `account` only looks at one project, with a link, and is nobody's own sign-in.
pub fn is_visitor(account: &str) -> bool { account.strip_prefix(VISITOR).is_some_and(|rest| rest.len() == 12 && rest.bytes().all(|b| b.is_ascii_hexdigit())) }

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// Who can open the project, and what its link allows.
    pub async fn sharing(&self, id: &str) -> Result<Sharing, RequestError> {
        self.send_project(self.http.get(self.project_url(id, Some("sharing"))?)).await
    }

    /// Makes one change. It is saved when this answers.
    pub async fn change_sharing(&self, id: &str, change: &Change) -> Result<Changed, RequestError> {
        self.send_project(self.http.post(self.project_url(id, Some("sharing"))?).json(change)).await
    }

    /// Opens a project's link as the person who is signed in: the project is among theirs from now on.
    pub async fn open_link(&self, token: &str) -> Result<Opened, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/links/open");
        self.send_project(self.http.post(url).json(&serde_json::json!({ "token": token }))).await
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_visitor_is_told_from_a_person() {
        assert!(super::is_visitor("link-0a1b2c3d4e5f"));
        for person in ["link-smith", "link", "dana.guest", "link-0a1b2c3d4e5", "link-0a1b2c3d4e5f1"] { assert!(!super::is_visitor(person), "{person}"); }
    }
}
