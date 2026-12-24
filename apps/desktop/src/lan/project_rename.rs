//! unique ID"). The ID cell and Project Details send it to the server's rename route (`rename-preview`) as a Preview.
//! The server's renamed state is listed in Review Changes with every other project that follows, and Confirm commits
//! exactly that Preview's approval; the server recomputes it and re-keys the project in one transaction. Cancel, a
//! stale revision, a Preview that no longer matches, a lock and a lost permission leave the saved project untouched.
use super::network::refusal;
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command, ReviewLine, Session,
    lan::{PreviewCommit, ProjectRevision},
    project_rename::{Preview, Receipt, Request},
};
use sam_lan_client::{OpenedProject, RequestError, Role};

pub(super) struct PreviewReply {
    request: Request,
    result: Result<Preview, RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    renamed: ProjectRevision,
    result: Result<Receipt, RequestError>,
}

/// The approval of the Preview shown, with the renamed project it would save.
pub(crate) struct Approval {
    approval: PreviewCommit<Request>,
    renamed: ProjectRevision,
}

impl super::Lan {
    pub(crate) fn has_queued_project_rename(&self) -> bool {
        self.queued_project_rename.is_some() || self.queued_project_rename_commit.is_some()
    }
}

impl App {
    pub(crate) fn queue_shared_project_rename(&mut self, new_id: &str) -> Result<(), String> {
        if self.lan.group_active() {
            return Err("Change a Project ID with one shared project open, not a project group.".into());
        }
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing the Project ID.".into());
        }
        if self.lan.has_queued_change() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        sam_commands::project_rename::check_project_id(new_id)?;
        self.lan.queued_project_rename = Some(new_id.to_owned());
        Ok(())
    }

    pub(super) fn drive_shared_project_rename(&mut self, ctx: &egui::Context) {
        if let Some(Approval { approval, renamed }) = self.lan.queued_project_rename_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_project_rename(&id, &approval));
                Reply::ProjectRenameCommit(Box::new(CommitReply { approval, renamed, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Saving the new Project ID\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(new_id) = self.lan.queued_project_rename.take() else { return };
        let prepared = (|| {
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = Request { expected_revision: remote.full()?.revision, new_id };
            Ok::<_, String>((remote.client.clone(), remote.id.clone(), request))
        })();
        let (client, id, request) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_project_rename(&id, &request));
            Reply::ProjectRenamePreview(Box::new(PreviewReply { request, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_project_rename_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
        let PreviewReply { request, result } = reply;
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
        if preview.project != remote.id
            || preview.new_id != request.new_id
            || preview.renamed.revision != request.expected_revision
            || remote.full()?.revision != request.expected_revision
            || preview.renamed.state.document.input.project.id != request.new_id
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let old = remote.id.clone();
        let staged = Session::from_persisted_state(preview.renamed.state.clone(), preview.renamed.revision)?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let mut review = base.review_server_preview(&staged, vec![Command::RenameProject { new_id: request.new_id.clone() }])?;
        let mut lines: Vec<ReviewLine> = preview.peers.iter().map(|peer| ReviewLine {
            subject: format!("Project {}", peer.id),
            field: peer.lines.join("; "),
            before: old.clone(),
            after: request.new_id.clone(),
        }).collect();
        lines.extend(preview.notes.iter().map(|note| ReviewLine {
            subject: "Project ID".into(), field: "Note".into(), before: String::new(), after: note.clone(),
        }));
        review.extend_lines(lines);
        self.lan.project_rename_approval = Some(Approval {
            approval: PreviewCommit { request, preview_sha256: preview.preview_sha256 },
            renamed: preview.renamed,
        });
        self.review_staged = Some(Staged { preview: review, done: Some("New Project ID saved.".into()), follow: None, shared: true });
        Ok("Review the new Project ID. Nothing has changed until you Confirm.".into())
    }

    pub(super) fn handle_project_rename_commit(&mut self, reply: CommitReply, _ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, renamed, result } = reply;
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 404))
        {
            self.close_denied_project();
            return Err(format!("{} Reopen the project to check current access.", refusal(error, "this change")));
        }
        let r = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let receipt = result.map_err(|error| {
            r.refresh_required = true;
            if error.status == Some(403) && !error.needs_another_role() {
                r.role = Some(Role::Viewer);
            }
            refusal(&error, "this change")
        })?;
        if receipt.previous_id != r.id
            || receipt.project != approval.request.new_id
            || approval.request.expected_revision.checked_add(1) != Some(receipt.revision)
        {
            r.refresh_required = true;
            return Err("What the server saved does not match the new Project ID you confirmed. Refresh before retrying.".into());
        }
        // The server saved exactly the Preview's renamed project (it recomputed and matched it) as the next revision.
        let old = std::mem::replace(&mut r.id, receipt.project.clone());
        let saved = ProjectRevision { revision: receipt.revision, state: renamed.state };
        let session = session_for(&r.id, &saved, r.sees_everything())?;
        let role = r.role;
        r.install(OpenedProject { project: saved, role });
        self.show_shared_project(Some(session), true);
        self.follow_project_rename(&old, &receipt.project);
        let others = match receipt.peers.len() {
            0 => String::new(),
            1 => " 1 other project follows.".to_owned(),
            n => format!(" {n} other projects follow."),
        };
        Ok(format!("Project ID {old} is now {} (version {}).{others}", receipt.project, receipt.revision))
    }
}
