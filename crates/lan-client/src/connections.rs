//! Personal tokens and connected apps. A listing never includes a bearer value.
use super::{Client, RequestError};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub last_used: Option<String>,
    pub expires: String,
    pub read_only: bool,
    pub oauth: bool,
}

#[derive(Deserialize)]
struct Issued {
    token: String,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    pub async fn connections(&self, account: Option<&str>) -> Result<Vec<Connection>, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/agents");
        if let Some(account) = account {
            url.query_pairs_mut().append_pair("account", account);
        }
        self.send_project(self.http.get(url)).await
    }

    pub async fn personal_token(&self, name: &str, read_only: bool, days: i32) -> Result<String, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/agents");
        let issued: Issued = self
.send_project(self.http.post(url).json(&json!({
                "name":name,"read_only":read_only,"days":days
            })))
.await?;
        Ok(issued.token)
    }

    pub async fn disconnect_app(&self, id: &str) -> Result<(), RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/agents/revoke");
        self.send_project::<serde_json::Value>(self.http.post(url).json(&json!({"id":id})))
.await?;
        Ok(())
    }
}
