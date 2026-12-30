//! WBS editing in a shared project (STRUCTURE-003, shared desktop controls). Add, Edit, Delete,
//! Move and Paste WBS from the WBS window are sent to the server's reviewed WBS route
//! (`wbs-preview`) as a Preview. The server's staged state is listed in the same Review Changes
//! window as a standalone Apply, and Confirm commits exactly that Preview's approval with the
//! expected revision. Cancel, a stale revision, a Preview that no longer matches and a lost
//! permission all leave the saved project untouched.
use super::network::refusal;
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    lan::{PreviewCommit, ProjectRevision, SchedulePreview, preview_identity},
    wbs::{Change, Request},
};
use sam_lan_client::{RequestError, Role};

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    result: Result<SchedulePreview, RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

/// The WBS commands a shared project sends through the WBS route. Anything else keeps its own
/// refusal.
pub(crate) fn change_of(command: &Command) -> Result<Change, String> {
    Ok(match command {
        Command::AddWbs { id, name, parent } => Change::AddWbs { id: id.clone(), name: name.clone(), parent: parent.clone() },
        Command::EditWbs { id, name, parent } => Change::EditWbs { id: id.clone(), name: name.clone(), parent: parent.clone() },
        Command::DeleteWbs { id } => Change::DeleteWbs { id: id.clone() },
        Command::MoveWbs { id, direction } => Change::MoveWbs { id: id.clone(), direction: *direction },
        Command::PasteWbsBranch { source, parent, id, name, activities } => Change::PasteWbsBranch {
            source: source.clone(),
            parent: parent.clone(),
            id: id.clone(),
            name: name.clone(),
            activities: *activities,
        },
        Command::MergeWbs { id } => Change::MergeWbs { id: id.clone() },
        Command::RenameWbsCode { id, new_id } => Change::RenameWbsCode { id: id.clone(), new_id: new_id.clone() },
        Command::DeleteWbsBranch { id } => Change::DeleteWbsBranch { id: id.clone() },
        Command::SetWbsCategory { id, value } => Change::SetWbsCategory { id: id.clone(), value: value.clone() },
        Command::SetWbsDetails { id, details } => Change::SetWbsDetails { id: id.clone(), details: details.clone() },
        _ => return Err("This change is unavailable for a shared project.".into()),
    })
}

impl super::Lan {
    /// True while a WBS Apply waits for its server Preview or Commit.
    pub(crate) fn has_queued_wbs(&self) -> bool {
        self.queued_wbs.is_some() || self.queued_wbs_commit.is_some()
    }
}

impl App {
    /// A WBS control in a shared project: remember the change. The next frame asks the server for
    /// its Preview, because only the server can stage and approve it.
    pub(crate) fn queue_shared_wbs(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing the WBS.".into());
        }
        if self.lan.queued_change.is_some() || self.lan.queued_issue.is_some() || self.lan.has_queued_resource()
            || self.lan.has_queued_finance() || self.lan.has_queued_codes() || self.lan.has_queued_wbs()
        {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            change_of(command)?;
        }
        self.lan.queued_wbs = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_wbs(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_wbs_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_wbs(&id, &approval));
                Reply::WbsCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_wbs.take() else { return };
        let prepared = (|| {
            let changes = commands.iter().map(change_of).collect::<Result<Vec<_>, _>>()?;
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = Request { expected_revision: remote.full()?.revision, changes, schedule: false };
            Ok((remote.client.clone(), remote.id.clone(), request))
        })();
        let (client, id, request) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_wbs(&id, &request));
            Reply::WbsPreview(Box::new(PreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_wbs_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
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
            || (remote.sees_everything() && preview_identity([(request.expected_revision, &preview.project.state)])? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.wbs_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_wbs_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |_, saved| {
            Ok(preview_identity([(expected, &saved.state)])? == sha)
        })
    }
}
