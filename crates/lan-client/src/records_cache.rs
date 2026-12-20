//! A shared project's records, held in the browser's memory (wasm only).
//!
//! The desktop reaches a shared project's records (Schedule Health's marks, saved Time Impact Analyses, submissions,
//! pack settings) through the synchronous `SharedRecords` trait, with a blocking request for each call. The browser
//! must not block, so `BrowserRecords` answers the same trait from a copy loaded when the project opened
//! (`Client::load_records`). It decides every write and delete with the server's own planner
//! (`sam_commands::shared_records::plan_write` / `plan_delete`), so a stale or invalid write is refused with the very
//! sentence the server gives. An accepted change is applied to the copy at once (revision + 1) and sent to the server
//! in order by a background task. If the server refuses it or does not answer, the copy is read again from the server
//! and the reason is kept for `take_notice`, which the app shows on its next frame.
use crate::{Client, RequestError};
use sam_commands::shared_records::{
    self as sr, Current, DeleteRequest, Kind, Refusal, SharedRecords, Stored, Write, WriteRequest, plan_delete, plan_write,
};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

/// One change waiting to be sent to the server.
enum Op {
    Write(WriteRequest),
    Delete(DeleteRequest),
    /// Read the whole project's records again (after a refresh of the project).
    Reload,
}

struct Inner {
    records: BTreeMap<(Kind, String), Stored>,
    /// Err when the records could not be read from the server: every call then answers with that sentence.
    loaded: Result<(), String>,
    notice: Option<String>,
    queue: VecDeque<Op>,
    /// A background task is sending the queue.
    sending: bool,
}

/// One shared project's records as the browser holds them. Cloning shares the same copy.
#[derive(Clone)]
pub struct BrowserRecords {
    client: Client,
    project_id: String,
    /// The account named on a change until the server's own answer replaces it.
    who: String,
    inner: Arc<Mutex<Inner>>,
}

fn words(refusal: Refusal) -> String {
    match refusal {
        Refusal::Invalid(message) => message,
        Refusal::Stale { message, .. } => message,
    }
}

fn read_failure(error: &RequestError) -> String {
    format!("The shared records could not be read from the server: {error}")
}

impl Inner {
    fn fill(&mut self, loaded: Result<Vec<(Kind, Stored)>, RequestError>) {
        match loaded {
            Ok(list) => {
                self.records = list.into_iter().map(|(kind, stored)| ((kind, stored.name.clone()), stored)).collect();
                self.loaded = Ok(());
            }
            Err(error) => {
                self.loaded = Err(read_failure(&error));
            }
        }
    }

    fn note(&mut self, message: &str) {
        match &mut self.notice {
            Some(existing) => {
                existing.push(' ');
                existing.push_str(message);
            }
            None => self.notice = Some(message.to_owned()),
        }
    }

    fn current(&self, key: &(Kind, String)) -> Option<Current> {
        self.records.get(key).map(|s| Current { revision: s.revision, updated_by: s.updated_by.clone(), updated_at: s.updated_at.clone() })
    }
}

impl BrowserRecords {
    /// The copy for project `project_id`, from what `Client::load_records` answered when the project opened. `who` is the
    /// account's name, shown on a change until the server confirms it. A failed load is kept: every call then answers
    /// that the records could not be read, until `reload` succeeds.
    pub fn new(client: Client, project_id: &str, who: &str, loaded: Result<Vec<(Kind, Stored)>, RequestError>) -> Self {
        let mut inner = Inner { records: BTreeMap::new(), loaded: Ok(()), notice: None, queue: VecDeque::new(), sending: false };
        inner.fill(loaded);
        BrowserRecords { client, project_id: project_id.to_owned(), who: who.to_owned(), inner: Arc::new(Mutex::new(inner)) }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The sentence the last refused or lost change left, once; the app shows it on its next frame.
    pub fn take_notice(&self) -> Option<String> {
        self.lock().notice.take()
    }

    /// Read every record of the project again from the server, after the changes already made have been sent.
    pub fn reload(&self) {
        let mut inner = self.lock();
        inner.queue.push_back(Op::Reload);
        self.start_sending(inner);
    }

    fn start_sending(&self, mut inner: MutexGuard<'_, Inner>) {
        if inner.sending {
            return;
        }
        inner.sending = true;
        drop(inner);
        let me = self.clone();
        wasm_bindgen_futures::spawn_local(async move { me.send_queue().await });
    }

    async fn send_queue(&self) {
        loop {
            let op = {
                let mut inner = self.lock();
                match inner.queue.pop_front() {
                    Some(op) => op,
                    None => {
                        inner.sending = false;
                        return;
                    }
                }
            };
            let records = self.client.project_records(&self.project_id);
            match op {
                Op::Reload => self.read_again().await,
                Op::Write(request) => match records.write_record(&request).await {
                    Ok(_) => self.confirm(request.kind, &request.name).await,
                    Err(error) => self.lost(error).await,
                },
                Op::Delete(request) => {
                    if let Err(error) = records.delete_record(&request).await {
                        self.lost(error).await;
                    }
                }
            }
        }
    }

    /// The server took a write: take its own updated-by and time for the copy, when the copy is still that revision.
    async fn confirm(&self, kind: Kind, name: &str) {
        let Ok(Some(record)) = self.client.project_records(&self.project_id).read_record(kind, name).await else { return };
        let mut inner = self.lock();
        if let Some(stored) = inner.records.get_mut(&(kind, name.to_owned()))
            && stored.revision == record.revision
        {
            stored.updated_by = record.updated_by;
            stored.updated_at = record.updated_at;
        }
    }

    /// The server refused a change or did not answer: say why, drop what was waiting behind it and read again.
    async fn lost(&self, error: RequestError) {
        {
            let mut inner = self.lock();
            let message = if error.status.is_some() {
                error.to_string()
            } else {
                format!("{error} The change was not saved on the server.")
            };
            inner.note(&message);
            inner.queue.clear();
        }
        self.read_again().await;
    }

    async fn read_again(&self) {
        let loaded = self.client.load_records(&self.project_id).await;
        let mut inner = self.lock();
        if !inner.queue.is_empty() {
            // Changes made while the records were being read were checked against the old copy: none is kept.
            inner.queue.clear();
            inner.note("A change made while the shared records were being read again was not saved. Make it again.");
        }
        inner.fill(loaded);
    }

    fn loaded(inner: &Inner) -> Result<(), String> {
        inner.loaded.clone()
    }
}

impl SharedRecords for BrowserRecords {
    fn list(&self, kind: Kind) -> Result<Vec<Stored>, String> {
        let inner = self.lock();
        Self::loaded(&inner)?;
        Ok(inner.records.iter().filter(|((k, _), _)| *k == kind).map(|(_, s)| Stored { attachment: None, ..s.clone() }).collect())
    }

    fn read(&self, kind: Kind, name: &str) -> Result<Option<Stored>, String> {
        let inner = self.lock();
        Self::loaded(&inner)?;
        Ok(inner.records.get(&(kind, name.to_owned())).cloned())
    }

    fn write(&self, kind: Kind, name: &str, expected_revision: Option<i64>, body: &serde_json::Value, attachment: Option<&[u8]>) -> Result<Stored, String> {
        let request = WriteRequest {
            kind,
            name: name.to_owned(),
            expected_revision,
            body: body.clone(),
            attachment_base64: attachment.map(sr::encode),
        };
        let mut inner = self.lock();
        Self::loaded(&inner)?;
        let key = (kind, name.to_owned());
        let current = inner.current(&key);
        let Write::Put { revision, attachment, .. } = plan_write(current.as_ref(), &request).map_err(words)? else {
            return Err("Not a write.".into());
        };
        let stored = Stored {
            name: name.to_owned(),
            revision,
            updated_by: self.who.clone(),
            updated_at: sr::now(),
            body: body.clone(),
            attachment_bytes: attachment.as_ref().map_or(0, |a| a.len() as u64),
            attachment,
        };
        inner.records.insert(key, stored.clone());
        inner.queue.push_back(Op::Write(request));
        self.start_sending(inner);
        // As the server's client answers: the stored record without its attached file.
        Ok(Stored { attachment: None, ..stored })
    }

    fn delete(&self, kind: Kind, name: &str, expected_revision: i64) -> Result<(), String> {
        let request = DeleteRequest { kind, name: name.to_owned(), expected_revision };
        let mut inner = self.lock();
        Self::loaded(&inner)?;
        let key = (kind, name.to_owned());
        let current = inner.current(&key);
        plan_delete(current.as_ref(), &request).map_err(words)?;
        inner.records.remove(&key);
        inner.queue.push_back(Op::Delete(request));
        self.start_sending(inner);
        Ok(())
    }
}
