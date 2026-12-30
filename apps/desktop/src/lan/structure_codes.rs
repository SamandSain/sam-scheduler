//! Project, Resource, Role and Assignment Codes in a shared project (CODES-3, STRUCTURE-005/006/007 shared desktop
//! route). An edit from the codes dialogs (one `Command::EditStructureCodes`) is sent to the server's reviewed
//! codes route as a Preview. The server's staged state is listed in the same Review Changes window as a standalone
//! Apply, and Confirm commits exactly that Preview's approval. Cancel, a stale revision, a Preview that no longer
//! matches and a lost permission (including the secure codes access item) leave the saved project untouched.
use super::network::refusal;
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    lan::{PreviewCommit, ProjectRevision},
    structure_codes::{Change, Preview, Request},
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

/// The server's approval of a Preview and the codes report it was computed over, kept so the committed receipt
/// can be checked against the identity the user confirmed.
pub(crate) struct Approval {
    pub(crate) commit: PreviewCommit<Request>,
    report: Value,
}

/// The identity the codes route hashes (`structure_codes::preview`): revision, state and the codes report.
pub(crate) fn identity(revision: i64, project: &ProjectRevision, report: &Value) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|e| e.to_string())
}

/// The changes a shared project sends through the codes route. Undo of the latest reviewed change is sent alone,
/// as the route requires.
pub(crate) fn change_of(command: &Command) -> Result<Vec<Change>, String> {
    match command {
        Command::EditStructureCodes { changes } if !changes.is_empty() => Ok(changes.clone()),
        _ => Err("This change is unavailable for a shared project.".into()),
    }
}

impl super::Lan {
    /// True while a codes change waits for its server Preview or Commit.
    pub(crate) fn has_queued_structure_codes(&self) -> bool {
        self.queued_structure_codes.is_some() || self.queued_structure_codes_commit.is_some()
    }
}

impl App {
    /// A codes dialog's edit in a shared project: remember it. The next frame asks the server for its Preview,
    /// because only the server can stage and approve it.
    pub(crate) fn queue_shared_structure_codes(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access, or ask for Editor access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing codes.".into());
        }
        if self.lan.has_queued_change() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            change_of(command)?;
        }
        self.lan.queued_structure_codes = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_structure_codes(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_structure_codes_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_codes(&id, &approval.commit));
                Reply::StructureCodesCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_structure_codes.take() else { return };
        let prepared = (|| {
            let changes = commands.iter().map(change_of).collect::<Result<Vec<_>, _>>()?.concat();
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = Request { expected_revision: remote.full()?.revision, changes };
            Ok((remote.client.clone(), remote.id.clone(), request))
        })();
        let (client, id, request) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_codes(&id, &request));
            Reply::StructureCodesPreview(Box::new(PreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_structure_codes_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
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
            || (remote.sees_everything() && identity(request.expected_revision, &preview.project, &preview.codes_report)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.structure_codes_approval = Some(Approval {
            commit: PreviewCommit { request, preview_sha256: preview.preview_sha256 },
            report: preview.codes_report,
        });
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_structure_codes_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.commit.request.expected_revision, approval.commit.preview_sha256);
        let report = approval.report;
        self.finish_shared_commit(expected, result, ctx, move |_, saved| Ok(identity(expected, saved, &report)? == sha))
    }
}
