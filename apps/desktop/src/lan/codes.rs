//! Project Activity Code editing in a shared project (STRUCTURE-008-SHARED-EDITING). A code
//! definition, value, parent, order or color change from the Activity Codes dialog is sent to the
//! server's reviewed activity-codes route as a Preview. The server's staged state is listed in the
//! same Review Changes window as a standalone Apply, and Confirm commits exactly that Preview's
//! approval. Cancel, a stale revision, a Preview that no longer matches and a lost permission all
//! leave the saved project untouched.
use super::network::refusal;
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    activity_code_definitions::{Change, Preview, Request},
    lan::{PreviewCommit, ProjectRevision},
};
use sam_lan_client::{RequestError, Role};
use serde_json::Value;

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    result: Result<Preview, RequestError>,
}

pub(super) struct CommitReply {
    approval: Approval,
    result: Result<ProjectRevision, RequestError>,
}

/// The server's approval of a Preview and the report it was computed over. The report is kept so
/// the committed receipt can be checked against the identity the user confirmed.
pub(crate) struct Approval {
    pub(crate) commit: PreviewCommit<Request>,
    report: Value,
}

/// The identity the activity-codes route hashes: revision, state and the definitions report.
pub(crate) fn identity(revision: i64, project: &ProjectRevision, report: &Value) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|e| e.to_string())
}

/// The commands a shared project sends through the activity-codes route.
pub(crate) fn change_of(command: &Command) -> Result<Change, String> {
    let supported = matches!(
        command,
        Command::SaveActivityCodeDefinition { .. }
            | Command::RemoveActivityCodeDefinition { .. }
            | Command::SaveActivityCodeValue { .. }
            | Command::SetActivityCodeValueParent { .. }
            | Command::RemoveActivityCodeValue { .. }
            | Command::MoveActivityCodeValue { .. }
            | Command::SetActivityCodeValueColor { .. }
            | Command::SetActivityCodeSecure { .. }
            | Command::AssignActivityCode { .. }
            | Command::ClearActivityCode { .. }
            | Command::CopyCompanyActivityCode { .. }
);
    if !supported {
        return Err("This change is unavailable for a shared project.".into());
    }
    serde_json::to_value(command)
.and_then(serde_json::from_value)
.map_err(|_| "This change is unavailable for a shared project.".to_string())
}

impl super::Lan {
    /// True while an Activity Codes change waits for its server Preview or Commit.
    pub(crate) fn has_queued_codes(&self) -> bool {
        self.queued_codes.is_some() || self.queued_codes_commit.is_some()
    }
}


impl App {
    /// An Activity Codes dialog's Add, Replace, Move or Remove in a shared project: remember the
    /// change. The next frame asks the server for its Preview, because only the server can stage
    /// and approve it.
    pub(crate) fn queue_shared_codes(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access, or ask for Editor access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing activity codes.".into());
        }
        if self.lan.queued_change.is_some() || self.lan.queued_issue.is_some() || self.lan.queued_resource.is_some() || self.lan.has_queued_finance() || self.lan.has_queued_codes() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            change_of(command)?;
        }
        self.lan.queued_codes = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_codes(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_codes_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_activity_codes(&id, &approval.commit));
                Reply::CodesCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_codes.take() else { return };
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
            let result = crate::jobs::wait!(client.preview_activity_codes(&id, &request));
            Reply::CodesPreview(Box::new(PreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_codes_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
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
            || (remote.sees_everything() && identity(request.expected_revision, &preview.project, &preview.definitions_report)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.codes_approval = Some(Approval {
            commit: PreviewCommit { request, preview_sha256: preview.preview_sha256 },
            report: preview.definitions_report,
        });
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_codes_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.commit.request.expected_revision, approval.commit.preview_sha256);
        let report = approval.report;
        self.finish_shared_commit(expected, result, ctx, move |_, saved| Ok(identity(expected, saved, &report)? == sha))
    }
}
