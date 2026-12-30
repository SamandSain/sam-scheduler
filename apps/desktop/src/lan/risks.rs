//! Project risks in a shared project (CONTROLS-008 part 3 of 3). A Risks-window change (save or remove a risk, save the
//! scoring matrix) is sent to the server's reviewed risk route (`risks-preview`, `risks`) as a Preview; the staged state
//! is listed in the same Review Changes window as any shared change, and Confirm commits exactly that Preview's
//! approval. Cancel, a stale revision, a Preview that no longer matches and a lost permission leave the project untouched.
use super::{App, Reply, network::refusal, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    lan::{PreviewCommit, ProjectRevision},
    risk_network::{self, Change, Request},
};
use sam_lan_client::{RequestError, Role};

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    result: Result<risk_network::Preview, RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

/// The identity the risk route hashes: revision, state and the risk report.
fn identity(revision: i64, project: &ProjectRevision, report: &serde_json::Value) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report)).map(|bytes| sam_domain::sha256(&bytes)).map_err(|e| e.to_string())
}

/// The risk commands a shared project sends through the risk route.
fn change_of(command: &Command) -> Result<Change, String> {
    match command {
        Command::SaveRisk { risk, replace } => Ok(Change::SaveRisk { risk: risk.clone(), replace: *replace }),
        Command::RemoveRisk { id } => Ok(Change::RemoveRisk { id: id.clone() }),
        Command::SaveRiskMatrix { matrix } => Ok(Change::SaveRiskMatrix { matrix: matrix.clone() }),
        _ => Err("This change is unavailable for a shared project.".into()),
    }
}

impl super::Lan {
    pub(crate) fn has_queued_risk(&self) -> bool {
        self.queued_risk.is_some() || self.queued_risk_commit.is_some()
    }
}

impl App {
    /// A Risks Apply in a shared project: it waits for the server's Preview.
    pub(crate) fn queue_shared_risk(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing risks.".into());
        }
        if self.lan.has_queued_change() || self.lan.risk_approval.is_some() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            change_of(command)?;
        }
        self.lan.queued_risk = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_risk(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_risk_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_risks(&id, &approval));
                Reply::RiskCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_risk.take() else { return };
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
            let result = crate::jobs::wait!(client.preview_risks(&id, &request));
            Reply::RiskPreview(Box::new(PreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_risk_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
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
            || (remote.sees_everything() && identity(request.expected_revision, &preview.project, &preview.risk_report)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.risk_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.review_staged = Some(Staged { preview: review, done: Some("Shared change committed.".into()), follow: None, shared: true });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_risk_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |id, saved| {
            let session = session_for(id, saved, true)?;
            let report = risk_network::report(&session)?;
            Ok(identity(expected, saved, &report)? == sha)
        })
    }
}
