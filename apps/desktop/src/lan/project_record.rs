//! Project Details in a shared project (STRUCTURE-016, -017; responsible managers STRUCTURE-004). Apply in the
//! Project Details window sends the whole form to the server's reviewed project-record route
//! (`project-record-preview`) as a Preview. The server's staged state is listed in the Review Changes window
//! like a standalone Apply, and Confirm commits exactly that Preview's approval with the expected revision.
//! Cancel, a stale revision, a Preview that no longer matches and a lost permission leave the saved project
//! untouched.
use super::network::{OLDER_SERVER, older_server, refusal};
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    lan::{PreviewCommit, ProjectRevision},
    project_record::{Change, Details, NewActivityDefaults, Request},
};
use sam_lan_client::{RequestError, Role};

/// The changes a server before 0.5.5 does not take on this route.
const NEW_IN_055: [&str; 3] = ["set_project_must_finish_by", "set_activity_numbering", "set_critical_activities"];

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    result: Result<sam_commands::project_record::Preview, RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

/// The identity the project-record route hashes: revision, state, the form's values and the new-activity defaults.
fn identity(revision: i64, project: &ProjectRevision, details: &Details, new_activity: &Option<NewActivityDefaults>) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, details, new_activity)).map(|b| sam_domain::sha256(&b)).map_err(|e| e.to_string())
}

/// The Project Details command a shared project sends through the project-record route.
pub(crate) fn change_of(command: &Command) -> Result<Change, String> {
    match command {
        Command::EditProjectRecord { details } => Ok(Change::EditProjectRecord { details: details.clone() }),
        Command::SetProjectMustFinishBy { date } => Ok(Change::SetProjectMustFinishBy { date: date.clone() }),
        Command::SetActivityNumbering { numbering } => Ok(Change::SetActivityNumbering { numbering: numbering.clone() }),
        Command::SetCriticalActivities { method, threshold_hours } => Ok(Change::SetCriticalActivities { method: method.clone(), threshold_hours: *threshold_hours }),
        _ => Err("This change is unavailable for a shared project.".into()),
    }
}

impl super::Lan {
    pub(crate) fn has_queued_project_record(&self) -> bool {
        self.queued_project_record.is_some() || self.queued_project_record_commit.is_some()
    }
}

impl App {
    /// The changes of one OK (Project Details with Define Critical Activities, Must Finish By, Auto-numbering): one Preview.
    pub(crate) fn queue_shared_project_record(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing project details.".into());
        }
        if self.lan.has_queued_change() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            change_of(command)?;
        }
        self.lan.queued_project_record = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_project_record(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_project_record_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_project_record(&id, &approval));
                Reply::ProjectRecordCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_project_record.take() else { return };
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
            let result = crate::jobs::wait!(client.preview_project_record(&id, &request));
            Reply::ProjectRecordPreview(Box::new(PreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_project_record_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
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
            if NEW_IN_055.iter().any(|command| older_server(&error, command)) {
                return OLDER_SERVER.into();
            }
            refusal(&error, "this change")
        })?;
        if preview.project.revision != request.expected_revision
            || remote.full()?.revision != request.expected_revision
            || (remote.sees_everything() && identity(request.expected_revision, &preview.project, &preview.details, &preview.new_activity)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.project_record_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.review_staged = Some(Staged { preview: review, done: Some("Shared change committed.".into()), follow: None, shared: true });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_project_record_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |_id, saved| {
            let doc = &saved.state.document;
            let details = Details::of(doc);
            let new_activity = sam_commands::project_record::new_activity_defaults(doc).ok();
            Ok(identity(expected, saved, &details, &new_activity)? == sha)
        })
    }
}
