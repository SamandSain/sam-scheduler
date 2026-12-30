//! Finance editing in a shared project. A financial period, funding source, project
//! funding, budget or spending change is sent to the server's reviewed finance route
//! (`finance-network-preview`) as a Preview. The server's staged state is listed in the same Review
//! Changes window as a standalone Apply, and Confirm commits exactly that Preview's approval with the
//! expected revision. Cancel, a stale revision, a Preview that no longer matches and a lost permission
//! all leave the saved project untouched.
use super::network::refusal;
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    lan::{PreviewCommit, ProjectRevision},
    finance_network::{Preview, Report, Request}, resource_network::Change,
};
use sam_lan_client::{RequestError, Role};

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    result: Result<Preview, RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

/// The identity the finance route hashes: revision, state and the finance report.
pub(crate) fn identity(revision: i64, project: &ProjectRevision, report: &Report) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|e| e.to_string())
}

/// The commands a shared project sends through the finance route. Anything else keeps its own
/// refusal.
pub(crate) fn change_of(command: &Command) -> Result<Change, String> {
    if !matches!(command, Command::EditFinance { .. }) {
        return Err("This change is unavailable for a shared project.".into());
    }
    serde_json::to_value(command)
.and_then(serde_json::from_value)
.map_err(|_| "This change is unavailable for a shared project.".to_string())
}

impl super::Lan {
    /// True while a finance Apply waits for its server Preview or Commit.
    pub(crate) fn has_queued_finance(&self) -> bool {
        self.queued_finance.is_some() || self.queued_finance_commit.is_some()
    }
}

impl App {
    /// A finance dialog's Apply in a shared project: remember the change.
    /// The next frame asks the server for its Preview, because only the server can stage and
    /// approve it.
    pub(crate) fn queue_shared_finance(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing finance records.".into());
        }
        if self.lan.queued_change.is_some() || self.lan.queued_issue.is_some() || self.lan.queued_resource.is_some() || self.lan.queued_finance.is_some() || self.lan.has_queued_codes() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            change_of(command)?;
        }
        self.lan.queued_finance = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_finance(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_finance_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_finance(&id, &approval));
                Reply::FinanceCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_finance.take() else { return };
        let prepared = (|| {
            let changes = commands.iter().map(change_of).collect::<Result<Vec<_>, _>>()?;
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = Request { expected_revision: remote.full()?.revision, changes, schedule: false, data_date: None, capture_baseline: None, performance: None };
            Ok((remote.client.clone(), remote.id.clone(), request))
        })();
        let (client, id, request) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_finance(&id, &request));
            Reply::FinancePreview(Box::new(PreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_finance_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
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
            || (remote.sees_everything() && identity(request.expected_revision, &preview.project, &preview.finance_report)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.finance_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_finance_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |id, saved| {
            let session = session_for(id, saved, true)?;
            let report = sam_commands::finance_network::report(&session)?;
            Ok(identity(expected, saved, &report)? == sha)
        })
    }
}
