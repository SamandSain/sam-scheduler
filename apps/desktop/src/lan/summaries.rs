//! Summarization in a shared project (CONTROLS-011, desktop). A Summarize or Clear change is sent to
//! the server's reviewed `summary-preview` route; the server's Preview (its report and the values it
//! would store) is shown in the Summarize dialog, and Commit sends exactly that Preview's approval
//! with the expected revision. A stale revision, a Preview that does not match its hash and a lost
//! permission all leave the saved project untouched. Summarization changes only the stored summary,
//! so it has no Review Changes window of its own: the dialog is the review.
use super::network::refusal;
use super::{App, Reply, session_for};
use eframe::egui;
use sam_commands::{
    lan::{PreviewCommit, ProjectRevision},
    summaries::{Change, Preview, Request},
};
use sam_lan_client::{RequestError, Role};
use serde_json::Value;

pub(super) struct PreviewReply {
    request: Request,
    result: Result<Preview, RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

/// The server's Preview as the dialog keeps it: the approval to commit and the report to show.
pub(crate) struct Ready {
    approval: PreviewCommit<Request>,
    report: Value,
}

/// The identity the summarization route hashes: revision, state and the summary report.
pub(crate) fn identity(revision: i64, project: &ProjectRevision, report: &Value) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|e| e.to_string())
}

impl super::Lan {
    /// True while a summarization change waits for its server Preview or Commit.
    pub(crate) fn has_queued_summary(&self) -> bool {
        self.queued_summary.is_some() || self.queued_summary_commit.is_some()
    }

    /// The report of the server's Preview the dialog is showing, if there is one.
    pub(crate) fn summary_preview(&self) -> Option<&Value> {
        self.summary_ready.as_ref().map(|r| &r.report)
    }

    /// Commit in the dialog: send the approval of the Preview shown.
    pub(crate) fn queue_summary_commit(&mut self) -> Result<String, String> {
        let ready = self.summary_ready.take().ok_or("This preview can no longer be saved. Nothing was saved.")?;
        self.queued_summary_commit = Some(ready.approval);
        Ok("Committing the shared summary...".into())
    }

    /// Discard the Preview shown; nothing was saved.
    pub(crate) fn discard_summary_preview(&mut self) {
        self.summary_ready = None;
    }
}

impl App {
    /// A Summarize or Clear in a shared project: remember the change. The next frame asks the
    /// server for its Preview, because only the server can stage and approve it.
    pub(crate) fn queue_shared_summary(&mut self, change: Change) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before summarizing.".into());
        }
        if self.lan.has_queued_change() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        self.lan.summary_ready = None;
        self.lan.queued_summary = Some(change);
        Ok(())
    }

    pub(super) fn drive_shared_summary(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_summary_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_summary(&id, &approval));
                Reply::SummaryCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared summary\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(change) = self.lan.queued_summary.take() else { return };
        let prepared = (|| {
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = Request { expected_revision: remote.full()?.revision, changes: vec![change] };
            Ok::<_, String>((remote.client.clone(), remote.id.clone(), request))
        })();
        let (client, id, request) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_summary(&id, &request));
            Reply::SummaryPreview(Box::new(PreviewReply { request, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_summary_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
        let PreviewReply { request, result } = reply;
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 404))
        {
            self.close_denied_project();
            return Err(refusal(error, "this summary"));
        }
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let preview = result.map_err(|error| {
            if error.status == Some(403) && !error.needs_another_role() {
                remote.role = Some(Role::Viewer);
            }
            if matches!(error.status, Some(403 | 409)) && !error.needs_another_role() {
                remote.refresh_required = true;
            }
            refusal(&error, "this summary")
        })?;
        if preview.project.revision != request.expected_revision
            || remote.full()?.revision != request.expected_revision
            || (remote.sees_everything() && identity(request.expected_revision, &preview.project, &preview.summary_report)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        // The report must be readable from the state the server staged.
        session_for(&remote.id, &preview.project, remote.sees_everything())?;
        self.lan.summary_ready = Some(Ready { approval: PreviewCommit { request, preview_sha256: preview.preview_sha256 }, report: preview.summary_report });
        Ok("Review the preview in the Summarize dialog. Nothing changes until you Commit it.".into())
    }

    pub(super) fn handle_summary_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |id, saved| {
            let session = session_for(id, saved, true)?;
            let report = sam_commands::summaries::report(&session)?;
            Ok(identity(expected, saved, &report)? == sha)
        })
    }
}
