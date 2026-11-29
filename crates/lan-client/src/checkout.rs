//! Client calls for exclusive project access and check-out / check-in on SAM's own server (ADMINISTRATION-004 and
//! -005, part 1). The desktop and command line (ADM-CHECKOUT-2) call these; nothing here decides a rule.
use super::{Client, RequestError};
use sam_commands::{
    checkout_transfer::{self as transfer, Baselines, Generation, InRequest, OutPreview, OutRequest, PreparedFiles, Review},
    lan::{PreviewCommit, state_digest},
    project_locks::LockKind,
};
use sam_commands::checkout_transfer::CheckoutCopy;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

/// A lock as the server reports it. `yours` is true when the caller's own account holds it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct RemoteLock {
    pub project_id: String,
    pub kind: String,
    pub holder: String,
    pub base_revision: i64,
    pub yours: bool,
}

impl RemoteLock {
    pub fn kind(&self) -> Option<LockKind> {
        LockKind::parse(&self.kind)
    }
}

#[derive(Debug, Deserialize)]
pub struct LockStatus {
    pub project_id: String,
    pub revision: i64,
    pub lock: Option<RemoteLock>,
}

#[derive(Deserialize)]
pub struct Taken {
    pub lock: RemoteLock,
    checkout_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Released {
    pub released: RemoteLock,
}

#[derive(Debug, Deserialize)]
pub struct CheckedIn {
    pub checked_in: bool,
    pub revision: i64,
}

#[derive(Serialize)]
struct Empty {}

pub struct CheckoutStage {
    request: OutRequest,
    preview: OutPreview,
    destination: PathBuf,
}

impl CheckoutStage {
    pub fn review(&self) -> &Review { &self.preview.review }
}

pub struct CheckinStage {
    request: InRequest,
    review: Review,
    work: PathBuf,
    work_head: Option<(i64, String)>,
}

impl CheckinStage {
    pub fn review(&self) -> &Review { &self.review }
}

impl Client {
    /// Who holds the project, if anyone.
    pub fn lock_status(&self, id: &str) -> Result<LockStatus, RequestError> {
        self.project_response(self.send(self.http.get(self.project_url(id, Some("lock"))?))?)
    }

    /// Take exclusive access: others can read the project but not commit it until it is released.
    pub fn take_exclusive(&self, id: &str) -> Result<Taken, RequestError> {
        self.edit_request(id, "lock-exclusive", &Empty {})
    }

    pub fn preview_checkout(&self, id: &str, path: &Path, selection: Baselines) -> Result<CheckoutStage, String> {
        let destination = transfer::destination(path)?;
        PreparedFiles::require_free(&destination)?;
        let request = OutRequest {
            origin: self.origin.to_string(), location: destination.display().to_string(), selection,
        };
        let preview: OutPreview = self.edit_request(id, "lock-check-out-preview", &request).map_err(|e| e.to_string())?;
        if preview.review.source.project != id || preview.review.origin != request.origin
            || preview.review.selection != request.selection || preview.review.location != request.location
            || preview.state.document.input.project.id != id
            || state_digest(&preview.state)? != preview.review.payload_sha256
        {
            return Err("The server returned a different checkout than requested.".into());
        }
        Ok(CheckoutStage { request, preview, destination })
    }

    pub fn commit_checkout(&self, approved: &str, stage: CheckoutStage) -> Result<PathBuf, String> {
        let review = stage.preview.review;
        if review.digest()? != approved || stage.request.origin != self.origin.as_str() {
            return Err("The checkout changed since Preview.".into());
        }
        let copy = CheckoutCopy::new(Some(stage.request.origin.clone()), review.source.revision, stage.preview.state);
        let generation = Generation { id: approved.to_owned(), selection: stage.request.selection.clone() };
        let mut files = PreparedFiles::from_copy(&stage.destination, &copy, &generation)?;
        let response: Result<Taken, _> = self.edit_request(&review.source.project, "lock-check-out", &PreviewCommit {
            request: stage.request, preview_sha256: approved.to_owned(),
        });
        match response {
            Ok(taken) if taken.checkout_id.as_deref() == Some(approved) && taken.lock.yours && taken.lock.holder == review.actor
                && taken.lock.project_id == review.source.project
                && taken.lock.base_revision == review.source.revision
                && taken.lock.kind() == Some(LockKind::CheckedOut) => {
                files.keep_for_recovery();
                files.publish()
            }
            Err(e) if e.status.is_some_and(|status| (400..500).contains(&status)) => Err(e.to_string()),
            other => {
                let dir = files.keep_for_recovery().display();
                let detail = other.err().map_or_else(|| "The server returned an unexpected lock.".into(), |e| e.to_string());
                Err(format!("{detail} Check Project Access status. Recovery copy and work database are in {dir}."))
            }
        }
    }

    pub fn preview_checkin(&self, path: &Path) -> Result<CheckinStage, String> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let (copy, _, generation) = CheckoutCopy::read_manifest(&path)?;
        let origin = copy.origin.as_deref().ok_or("This copy belongs to a standalone workspace.")?;
        if super::server_origin(origin)? != self.origin {
            return Err(format!("This copy was checked out from {origin}. Open that server to check it in."));
        }
        let work = CheckoutCopy::work_path(&path);
        let work_head = transfer::current_work_head(&work, &copy.project_id)?;
        let (state, _) = copy.state_to_check_in(&path)?;
        if transfer::current_work_head(&work, &copy.project_id)? != work_head {
            return Err("The editable copy changed while preparing Preview.".into());
        }
        let (generation, selection) = generation.map_or((None, Baselines::All), |value| (Some(value.id), value.selection));
        let request = InRequest {
            origin: self.origin.to_string(), location: path.display().to_string(),
            base_revision: copy.base_revision, generation, selection, state,
        };
        let review: Review = self.edit_request(&copy.project_id, "lock-check-in-preview", &request).map_err(|e| e.to_string())?;
        if review.source.project != copy.project_id || review.source.revision != copy.base_revision
            || review.origin != request.origin || review.location != request.location || review.selection != request.selection
        {
            return Err("The server returned a different check-in than requested.".into());
        }
        Ok(CheckinStage { request, review, work, work_head })
    }

    pub fn commit_checkin(&self, approved: &str, stage: CheckinStage) -> Result<CheckedIn, String> {
        if stage.review.digest()? != approved || stage.request.origin != self.origin.as_str() {
            return Err("The check-in changed since Preview.".into());
        }
        if transfer::current_work_head(&stage.work, &stage.review.source.project)? != stage.work_head {
            return Err("The editable copy changed since Preview. Review the current copy again.".into());
        }
        self.edit_request(&stage.review.source.project, "lock-check-in", &PreviewCommit {
            request: stage.request, preview_sha256: approved.to_owned(),
        }).map_err(|e| e.to_string())
    }

    /// The holder lets go. For a check-out this abandons the copy.
    pub fn release_lock(&self, id: &str) -> Result<Released, RequestError> {
        self.edit_request(id, "lock-release", &Empty {})
    }

    /// A server administrator breaks any project's lock.
    pub fn break_lock(&self, id: &str) -> Result<Released, RequestError> {
        self.edit_request(id, "lock-break", &Empty {})
    }
}
