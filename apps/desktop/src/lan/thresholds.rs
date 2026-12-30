//! Thresholds in a shared project (CONTROLS-010, desktop). Saving, removing and undoing a threshold
//! and Check Thresholds are sent to the server's reviewed thresholds route (`thresholds-preview`) as
//! a Preview. The server's staged state is listed in the same Review Changes window as a standalone
//! Apply, and Confirm commits exactly that Preview's approval with the expected revision. Cancel, a
//! stale revision, a Preview that no longer matches and a lost permission all leave the saved
//! project untouched. A cost check is its own request: it needs a saved revision with current
//! performance inputs, and the server says so when it has none.
use super::network::refusal;
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    lan::{PreviewCommit, ProjectRevision},
    thresholds::{Change, Request},
};
use sam_lan_client::{RequestError, Role};

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    result: Result<sam_commands::thresholds::Preview, RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

/// The identity the thresholds route hashes: revision, state and the thresholds report.
fn threshold_identity(revision: i64, project: &ProjectRevision, report: &serde_json::Value) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|e| e.to_string())
}

/// The Thresholds-window commands a shared project sends through the thresholds route. Anything
/// else keeps its own refusal.
pub(crate) fn change_of(command: &Command) -> Result<Change, String> {
    Ok(match command {
        Command::SaveThreshold { threshold, replace } => Change::SaveThreshold { threshold: threshold.clone(), replace: *replace },
        Command::RemoveThreshold { id } => Change::RemoveThreshold { id: id.clone() },
        Command::CheckThresholds { window } => Change::CheckThresholds { window: window.clone() },
        Command::UndoThresholds => Change::UndoLatest,
        _ => return Err("This change is unavailable for a shared project.".into()),
    })
}

impl super::Lan {
    /// True while a Thresholds change waits for its server Preview or Commit.
    pub(crate) fn has_queued_threshold(&self) -> bool {
        self.queued_threshold.is_some() || self.queued_threshold_commit.is_some()
    }
}

impl App {
    /// A Thresholds control in a shared project: remember the change. The next frame asks the
    /// server for its Preview, because only the server can stage and approve it.
    pub(crate) fn queue_shared_threshold(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing thresholds.".into());
        }
        if self.lan.has_queued_change() || self.lan.has_queued_finance() || self.lan.has_queued_codes() || self.lan.has_queued_wbs() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            change_of(command)?;
        }
        self.lan.queued_threshold = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_threshold(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_threshold_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_thresholds(&id, &approval));
                Reply::ThresholdCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_threshold.take() else { return };
        let prepared = (|| {
            let changes = commands.iter().map(change_of).collect::<Result<Vec<_>, _>>()?;
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = Request { expected_revision: remote.full()?.revision, changes };
            Ok((remote.client.clone(), remote.id.clone(), request))
        })();
        let (client, id, request) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_thresholds(&id, &request));
            Reply::ThresholdPreview(Box::new(PreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_threshold_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
        let PreviewReply { request, commands, result } = reply;
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 404))
        {
            self.close_denied_project();
            return Err(refusal(error, "this change"));
        }
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let preview = result.map_err(|error| {
            if error.status == Some(403) && !error.needs_another_role() {
                remote.role = Some(Role::Viewer);
            }
            if matches!(error.status, Some(403 | 409)) && !error.needs_another_role() {
                remote.refresh_required = true;
            }
            refusal(&error, "this change")
        });
        let preview = match preview {
            Ok(preview) => preview,
            Err(words) => {
                // The window keeps the server's reason (for example, performance inputs missing or stale).
                self.threshold_notice = Some(words.clone());
                return Err(words);
            }
        };
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        if preview.project.revision != request.expected_revision
            || remote.full()?.revision != request.expected_revision
            || (remote.sees_everything() && threshold_identity(request.expected_revision, &preview.project, &preview.thresholds_report)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.threshold_notice = None;
        self.lan.threshold_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_threshold_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |id, saved| {
            let session = session_for(id, saved, true)?;
            let report = sam_commands::thresholds::report(&session)?;
            Ok(threshold_identity(expected, saved, &report)? == sha)
        })
    }
}
