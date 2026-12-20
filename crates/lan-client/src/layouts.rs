//! Client calls for the layouts available to all users and the layouts handed to one user (SAM's own
//! layout scopes, INTERFACE-013). The server decides every request; this module only sends, and it
//! reads and checks the SAM PLF file before anything is sent from it. Nothing here changes a project.
use crate::{Client, RequestError};
use sam_commands::lan::PreviewCommit;
use sam_domain::layout_scopes::{Change, Listing, Preview, Receipt, Request, Scope};
use sam_domain::plf::PlfFile;

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// The layouts this account sees (all users' and the ones handed to it) and whether it is an
    /// administrator, who alone may change them.
    pub async fn layout_scopes(&self) -> Result<Listing, RequestError> {
        let url = self.layout_scopes_url("/api/v1/layout-scopes")?;
        self.project_response(self.send(self.http.get(url)).await?).await
    }

    /// What this account sees as a SAM PLF file, checked here before it is returned: a file the server
    /// sent that does not read back is refused, never handed on.
    pub async fn layout_scopes_plf(&self) -> Result<Vec<u8>, RequestError> {
        let url = self.layout_scopes_url("/api/v1/layout-scopes/plf")?;
        let response = self.send(self.http.get(url)).await?;
        let status = response.status();
        if !status.is_success() {
            // Reads the server's own refusal; a failed status always comes back as the Err.
            return self.project_response::<Listing>(response).await.map(|_| Vec::new());
        }
        let bytes = response.bytes().await.map_err(|error| RequestError::new(Some(status.as_u16()), None,
            format!("Read the layout file from the server: {error}").replace(&self.token, "[redacted]")))?;
        PlfFile::from_bytes(&bytes).map_err(|message| RequestError::new(Some(status.as_u16()), None, message))?;
        Ok(bytes.to_vec())
    }

    /// Ask the server to review a change to all users' layouts or to the layouts of one user. Nothing is written.
    pub async fn preview_layout_scope(&self, request: &Request) -> Result<Preview, RequestError> {
        self.admin_post("/api/v1/admin/layout-scopes-preview", request).await
    }

    /// Commit exactly the approved Preview. A commit whose answer is lost has an unknown outcome:
    /// read the layouts again with `layout_scopes` before sending it a second time.
    pub async fn commit_layout_scope(&self, approval: &PreviewCommit<Request>) -> Result<Receipt, RequestError> {
        self.admin_post("/api/v1/admin/layout-scopes", approval).await
    }

    fn layout_scopes_url(&self, path: &str) -> Result<reqwest::Url, RequestError> {
        self.origin.join(path).map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))
    }
}

/// The request that imports a SAM PLF file into a scope. The whole file is read and checked first: a file
/// that is not a SAM layout file, or holds an invalid layout, is refused in plain words and nothing is sent.
pub fn import_request(scope: Scope, account: &str, bytes: &[u8]) -> Result<Request, String> {
    let file = PlfFile::from_bytes(bytes)?;
    Ok(Request { scope, account: account.to_owned(), change: Change::Import { file } })
}

/// Words for a scope row in the listing: "All users" or "Handed to <account>".
pub fn scope_label(scope: Scope, account: &str) -> String {
    match scope {
        Scope::Global => "All users".into(),
        Scope::Account => format!("Handed to {account}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::layouts::ActivityLayout;
    use sam_domain::plf::{LayoutView, PlfLayout};

    fn file_bytes(names: &[&str]) -> Vec<u8> {
        let layouts = names.iter()
.map(|n| PlfLayout { view: LayoutView::Activities, name: (*n).into(), layout: ActivityLayout::default() })
.collect();
        PlfFile::new(layouts).expect("valid file").to_bytes().expect("bytes")
    }

    #[test]
    fn import_request_carries_every_layout_of_the_file() {
        let request = import_request(Scope::Global, "", &file_bytes(&["B", "A"])).expect("reads");
        assert_eq!(request.scope, Scope::Global);
        assert!(request.account.is_empty());
        let Change::Import { file } = request.change else { panic!("an import") };
        let names: Vec<&str> = file.layouts.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["A", "B"], "the file's own order is by name");
    }

    #[test]
    fn import_request_names_the_receiving_account() {
        let request = import_request(Scope::Account, "ana", &file_bytes(&["A"])).expect("reads");
        assert_eq!((request.scope, request.account.as_str()), (Scope::Account, "ana"));
    }

    #[test]
    fn import_request_refuses_a_file_that_is_not_a_layout_file() {
        for bytes in [&b"not json"[..], &b"{}"[..], &b"[1]"[..], &[0xff, 0xfe][..], &b"{\"format\":\"other\",\"version\":1,\"layouts\":[]}"[..]] {
            assert!(import_request(Scope::Global, "", bytes).is_err(), "{:?}", String::from_utf8_lossy(bytes));
        }
    }

    #[test]
    fn import_request_refuses_a_newer_version_and_unknown_keys() {
        let newer = br#"{"format":"sam-plf","version":99,"layouts":[]}"#;
        assert!(import_request(Scope::Global, "", newer).unwrap_err().contains("version 99"));
        let extra = br#"{"format":"sam-plf","version":1,"layouts":[],"extra":1}"#;
        assert!(import_request(Scope::Global, "", extra).is_err());
    }

    #[test]
    fn scope_labels_are_the_dialogs_words() {
        assert_eq!(scope_label(Scope::Global, ""), "All users");
        assert_eq!(scope_label(Scope::Account, "ana"), "Handed to ana");
    }
}
