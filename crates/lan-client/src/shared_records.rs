//! The 0.4 features' records on a shared project (r25): Schedule Health's deliberate marks, saved Time Impact Analyses,
//! submission records with the copy of the submitted schedule, and the pack settings. `ProjectRecords` is one project's
//! records on the server; it implements `sam_commands::shared_records::SharedRecords`, so every feature reaches them
//! through `RecordStore::Shared`. The server decides every request (project access, the stale-write refusal, the audit
//! log); this module only sends. A write whose answer is lost has an unknown outcome: read the record again (its
//! revision shows whether it was applied) before writing it a second time.
//!
//! The requests are written once, like `Client`'s methods: blocking on every target but the browser, `async` in the
//! browser. The synchronous `SharedRecords` trait is implemented here on the desktop only; the browser answers it from
//! `records_cache::BrowserRecords`, which `Client::load_records` fills.
use crate::{Client, RequestError};
#[cfg(not(target_arch = "wasm32"))]
use sam_commands::shared_records::SharedRecords;
use sam_commands::shared_records::{
    self as sr, DeleteRequest, Kind, Listing, Read, Receipt, Stored, WriteRequest,
};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

/// One project's shared records, reached with one signed-in client.
#[derive(Clone)]
pub struct ProjectRecords {
    client: Client,
    project_id: String,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// The shared records of one project.
    pub fn project_records(&self, project_id: &str) -> ProjectRecords {
        ProjectRecords { client: self.clone(), project_id: project_id.to_owned() }
    }

    /// The same, as the `RecordStore` every 0.4 feature takes (every target but the browser, which uses
    /// `records_cache::BrowserRecords`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn record_store(&self, project_id: &str) -> sam_commands::shared_records::RecordStore {
        sam_commands::shared_records::RecordStore::shared(Arc::new(self.project_records(project_id)))
    }

    /// Every record of one project, of every kind, each with its attached file: what the browser holds in memory while
    /// the project is open. The listing carries the records' bodies; only a record that has an attached file is read
    /// again for it.
    pub async fn load_records(&self, project_id: &str) -> Result<Vec<(Kind, Stored)>, RequestError> {
        let records = self.project_records(project_id);
        let listing = records.listing(None).await?;
        let mut loaded = Vec::with_capacity(listing.records.len());
        for record in &listing.records {
            let whole = if record.attachment_bytes > 0 {
                match records.read_record(record.kind, &record.name).await? {
                    Some(read) => read,
                    // Removed between the listing and the read: the cache holds what is stored now.
                    None => continue,
                }
            } else {
                record.clone()
            };
            let stored = Stored::from_wire(&whole).map_err(|message| RequestError::new(None, None, message))?;
            loaded.push((record.kind, stored));
        }
        Ok(loaded)
    }
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl ProjectRecords {
    fn url(&self, action: &str, query: &[(&str, &str)]) -> Result<reqwest::Url, RequestError> {
        let mut url = self.client.project_url(&self.project_id, Some(action))?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }
        Ok(url)
    }

    /// The records of the project, optionally of one kind, without their attached files (and the caller's role).
    pub async fn listing(&self, kind: Option<Kind>) -> Result<Listing, RequestError> {
        let query: Vec<(&str, &str)> = kind.map(|k| ("kind", k.as_str())).into_iter().collect();
        let request = self.client.http.get(self.url("shared-records", &query)?);
        self.client.project_response(self.client.send(request).await?).await
    }

    /// One record with its attached file; none when there is not one.
    pub async fn read_record(&self, kind: Kind, name: &str) -> Result<Option<sr::Record>, RequestError> {
        let request = self.client.http.get(self.url("shared-record", &[("kind", kind.as_str()), ("name", name)])?);
        let read: Read = self.client.project_response(self.client.send(request).await?).await?;
        Ok(read.record)
    }

    pub async fn write_record(&self, request: &WriteRequest) -> Result<Receipt, RequestError> {
        let request = self.client.http.post(self.url("shared-record-write", &[])?).json(request);
        self.client.project_response(self.client.send(request).await?).await
    }

    pub async fn delete_record(&self, request: &DeleteRequest) -> Result<Receipt, RequestError> {
        let request = self.client.http.post(self.url("shared-record-delete", &[])?).json(request);
        self.client.project_response(self.client.send(request).await?).await
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn words(error: RequestError) -> String {
    error.to_string()
}

#[cfg(not(target_arch = "wasm32"))]
impl SharedRecords for ProjectRecords {
    fn list(&self, kind: Kind) -> Result<Vec<Stored>, String> {
        self.listing(Some(kind)).map_err(words)?.records.iter().map(Stored::from_wire).collect()
    }

    fn read(&self, kind: Kind, name: &str) -> Result<Option<Stored>, String> {
        self.read_record(kind, name).map_err(words)?.as_ref().map(Stored::from_wire).transpose()
    }

    fn write(&self, kind: Kind, name: &str, expected_revision: Option<i64>, body: &serde_json::Value, attachment: Option<&[u8]>) -> Result<Stored, String> {
        let request = WriteRequest {
            kind,
            name: name.to_owned(),
            expected_revision,
            body: body.clone(),
            attachment_base64: attachment.map(sr::encode),
        };
        let receipt = self.write_record(&request).map_err(words)?;
        // The server's answer carries the new revision; the rest is what was sent.
        Ok(Stored {
            name: receipt.name,
            revision: receipt.revision,
            updated_by: String::new(),
            updated_at: sr::now(),
            body: body.clone(),
            attachment_bytes: attachment.map_or(0, |a| a.len() as u64),
            attachment: None,
        })
    }

    fn delete(&self, kind: Kind, name: &str, expected_revision: i64) -> Result<(), String> {
        self.delete_record(&DeleteRequest { kind, name: name.to_owned(), expected_revision }).map(|_| ()).map_err(words)
    }
}
