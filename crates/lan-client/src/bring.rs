//! Bring your projects (apps/server/src/bring.rs): the files of a folder or a database go to the server, which reads them and lists the
//! projects on the import page of SAM Cloud. Nothing is a project there before the person has chosen it.
use super::{Client, RequestError};

#[derive(serde::Deserialize)]
struct Begun { id: i64 }

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    fn bring_url(&self, rest: &str) -> Result<reqwest::Url, RequestError> {
        self.origin.join(&format!("/api/v1/bring{rest}")).map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))
    }

    /// Begins one, in place of what the same person left lying.
    pub async fn begin_bring(&self) -> Result<i64, RequestError> {
        let begun: Begun = self.project_response(self.send(self.http.post(self.bring_url("")?).json(&serde_json::json!({}))).await?).await?;
        Ok(begun.id)
    }

    /// One file, with its folders in its name.
    pub async fn bring_file(&self, id: i64, name: &str, bytes: Vec<u8>) -> Result<(), RequestError> {
        let mut url = self.bring_url(&format!("/{id}/file"))?;
        url.query_pairs_mut().append_pair("name", name);
        self.project_response::<serde_json::Value>(self.send(self.http.post(url).header("content-type", "application/octet-stream").body(bytes)).await?).await.map(|_| ())
    }

    /// All files are there: the server reads them.
    pub async fn read_bring(&self, id: i64) -> Result<(), RequestError> {
        self.project_response::<serde_json::Value>(self.send(self.http.post(self.bring_url(&format!("/{id}/read"))?).json(&serde_json::json!({}))).await?).await.map(|_| ())
    }
}
