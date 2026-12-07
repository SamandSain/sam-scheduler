//! The 0.4 features' records on a shared project (r25): Schedule Health's deliberate marks, saved Time Impact Analyses,
//! submission records with the copy of the submitted schedule, and the pack settings. `ProjectRecords` is one project's
//! records on the server; it implements `sam_commands::shared_records::SharedRecords`, so every feature reaches them
//! through `RecordStore::Shared`. The server decides every request (project access, the stale-write refusal, the audit
//! log); this module only sends. A write whose answer is lost has an unknown outcome: read the record again (its
//! revision shows whether it was applied) before writing it a second time.
use crate::{Client, RequestError};
use sam_commands::shared_records::{
    self as sr, DeleteRequest, Kind, Listing, Read, Receipt, SharedRecords, Stored, WriteRequest,
};
use std::sync::Arc;

/// One project's shared records, reached with one signed-in client.
#[derive(Clone)]
pub struct ProjectRecords {
    client: Client,
    project_id: String,
}

impl Client {
    /// The shared records of one project.
    pub fn project_records(&self, project_id: &str) -> ProjectRecords {
        ProjectRecords { client: self.clone(), project_id: project_id.to_owned() }
    }

    /// The same, as the `RecordStore` every 0.4 feature takes.
    pub fn record_store(&self, project_id: &str) -> sam_commands::shared_records::RecordStore {
        sam_commands::shared_records::RecordStore::shared(Arc::new(self.project_records(project_id)))
    }
}

impl ProjectRecords {
    fn url(&self, action: &str, query: &[(&str, &str)]) -> Result<reqwest::Url, RequestError> {
        let mut url = self.client.project_url(&self.project_id, Some(action))?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }
        Ok(url)
    }

    /// The records of the project, optionally of one kind, without their attached files (and the caller's role).
    pub fn listing(&self, kind: Option<Kind>) -> Result<Listing, RequestError> {
        let query: Vec<(&str, &str)> = kind.map(|k| ("kind", k.as_str())).into_iter().collect();
        let request = self.client.http.get(self.url("shared-records", &query)?);
        self.client.project_response(self.client.send(request)?)
    }

    /// One record with its attached file; none when there is not one.
    pub fn read_record(&self, kind: Kind, name: &str) -> Result<Option<sr::Record>, RequestError> {
        let request = self.client.http.get(self.url("shared-record", &[("kind", kind.as_str()), ("name", name)])?);
        let read: Read = self.client.project_response(self.client.send(request)?)?;
        Ok(read.record)
    }

    pub fn write_record(&self, request: &WriteRequest) -> Result<Receipt, RequestError> {
        let request = self.client.http.post(self.url("shared-record-write", &[])?).json(request);
        self.client.project_response(self.client.send(request)?)
    }

    pub fn delete_record(&self, request: &DeleteRequest) -> Result<Receipt, RequestError> {
        let request = self.client.http.post(self.url("shared-record-delete", &[])?).json(request);
        self.client.project_response(self.client.send(request)?)
    }
}

fn words(error: RequestError) -> String {
    error.to_string()
}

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
