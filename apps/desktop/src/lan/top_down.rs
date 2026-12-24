//! Top-down estimation in a shared project (CONTROLS-015, shared route). A Top Down Estimation operation (a weight,
//! a saved estimate, Apply or Apply Saved) is sent to the server's top-down route (`top-down-preview`, `top-down`) as a
//! Preview; the staged state is listed in the same Review Changes window as any shared change, and Confirm commits
//! exactly that Preview's approval. Cancel, a stale revision, a Preview that no longer matches and a lost permission
//! leave the project untouched.
use super::{App, Reply, network::refusal, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    lan::{PreviewCommit, ProjectRevision},
    top_down_network::{self, Request},
};
use sam_domain::top_down::Op;
use sam_lan_client::{RequestError, Role};

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    result: Result<top_down_network::Preview, RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

impl super::Lan {
    pub(crate) fn has_queued_top_down(&self) -> bool {
        self.queued_top_down.is_some() || self.queued_top_down_commit.is_some()
    }
}

impl App {
    /// A Top Down Estimation operation in a shared project: it waits for the server's Preview.
    pub(crate) fn queue_shared_top_down(&mut self, op: Op) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before a top-down estimate.".into());
        }
        if self.lan.has_queued_change() || self.lan.top_down_approval.is_some() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        self.lan.queued_top_down = Some(op);
        Ok(())
    }

    pub(super) fn drive_shared_top_down(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_top_down_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_top_down(&id, &approval));
                Reply::TopDownCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(op) = self.lan.queued_top_down.take() else { return };
        let prepared = (|| {
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = Request { expected_revision: remote.full()?.revision, op: op.clone() };
            Ok::<_, String>((remote.client.clone(), remote.id.clone(), request))
        })();
        let (client, id, request) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let command = Command::TopDown { op };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_top_down(&id, &request));
            Reply::TopDownPreview(Box::new(PreviewReply { request, commands: vec![command], result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_top_down_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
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
        })?;
        if preview.project.revision != request.expected_revision
            || remote.full()?.revision != request.expected_revision
            || (remote.sees_everything() && top_down_network::identity(request.expected_revision, &preview.project.state)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.top_down_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.review_staged = Some(Staged { preview: review, done: Some("Shared change committed.".into()), follow: None, shared: true });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_top_down_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |_id, saved| Ok(top_down_network::identity(expected, &saved.state)? == sha))
    }
}
