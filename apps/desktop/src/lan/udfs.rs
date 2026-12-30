//! User Defined Fields in a shared project (UDF-3, STRUCTURE-009 shared desktop route). An edit from
//! Enterprise > User Defined Fields goes to the server's reviewed route as a Preview: Activities field
//! definitions and values to the activity-fields route, the other subject areas (one
//! `Command::EditSubjectUdfs`) to the fields route. The server's staged state is listed in the same
//! Review Changes window as a standalone Apply, and Confirm commits exactly that Preview's approval.
//! Cancel, a stale revision, a Preview that no longer matches and a lost permission (including see_costs
//! for a Cost field value) leave the saved project untouched.
use super::network::refusal;
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command, activity_udf_definitions,
    lan::{PreviewCommit, ProjectRevision},
    subject_udf,
};
use sam_lan_client::{RequestError, Role};
use serde_json::Value;

/// Which reviewed route a change goes to.
#[derive(Clone)]
pub(crate) enum Route {
    Activity(activity_udf_definitions::Request),
    Subject(subject_udf::Request),
}
impl Route {
    fn expected_revision(&self) -> i64 {
        match self {
            Route::Activity(r) => r.expected_revision,
            Route::Subject(r) => r.expected_revision,
        }
    }
}

pub(super) struct PreviewReply {
    route: Route,
    commands: Vec<Command>,
    /// The staged project, the route's report and the server's approval hash.
    result: Result<(ProjectRevision, Value, String), RequestError>,
}

pub(super) struct CommitReply {
    approval: Approval,
    result: Result<ProjectRevision, RequestError>,
}

/// The server's approval of a Preview and the report it was computed over, kept so the committed
/// receipt can be checked against the identity the user confirmed.
pub(crate) struct Approval {
    route: Route,
    preview_sha256: String,
    report: Value,
}

/// The identity both field routes hash (`subject_udf::preview`, `activity_udf_definitions::preview`):
/// revision, state and the route's report.
pub(crate) fn identity(revision: i64, project: &ProjectRevision, report: &Value) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|e| e.to_string())
}

/// The route a shared project sends this field command through, with its revision still to fill in.
pub(crate) fn route_of(command: &Command) -> Result<Route, String> {
    if let Command::EditSubjectUdfs { changes, .. } = command {
        if changes.is_empty() {
            return Err("Enter at least one field change.".into());
        }
        return Ok(Route::Subject(subject_udf::Request { expected_revision: 0, changes: changes.clone() }));
    }
    activity_udf_definitions::Change::try_from(command)
.map(|change| Route::Activity(activity_udf_definitions::Request { expected_revision: 0, changes: vec![change] }))
.map_err(|()| "This change is unavailable for a shared project.".into())
}

/// The one route of all the field commands of an action (Fill Down over a field's column), with their changes in order.
fn route_of_all(commands: &[Command]) -> Result<Route, String> {
    let mut commands = commands.iter();
    let mut route = route_of(commands.next().ok_or("Enter at least one field change.")?)?;
    for command in commands {
        match (&mut route, route_of(command)?) {
            (Route::Activity(all), Route::Activity(one)) => all.changes.extend(one.changes),
            (Route::Subject(all), Route::Subject(one)) => all.changes.extend(one.changes),
            _ => return Err("This action's changes go to different shared Previews: make them one at a time. Nothing was sent.".into()),
        }
    }
    Ok(route)
}

impl super::Lan {
    /// True while a field change waits for its server Preview or Commit.
    pub(crate) fn has_queued_udfs(&self) -> bool {
        self.queued_udfs.is_some() || self.queued_udfs_commit.is_some()
    }
}

impl App {
    /// A field edit in a shared project: remember it. The next frame asks the server for its Preview,
    /// because only the server can stage and approve it.
    pub(crate) fn queue_shared_udfs(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access, or ask for Editor access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing fields.".into());
        }
        if self.lan.has_queued_change() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        route_of_all(&commands)?;
        self.lan.queued_udfs = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_udfs(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_udfs_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let preview_sha256 = approval.preview_sha256.clone();
                let result = match &approval.route {
                    Route::Activity(request) => {
                        crate::jobs::wait!(client.commit_activity_udfs(&id, &PreviewCommit { request: request.clone(), preview_sha256 }))
                    }
                    Route::Subject(request) => crate::jobs::wait!(client.commit_udfs(&id, &PreviewCommit { request: request.clone(), preview_sha256 })),
                };
                Reply::UdfsCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_udfs.take() else { return };
        let prepared = (|| {
            let mut route = route_of_all(&commands)?;
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let revision = remote.full()?.revision;
            match &mut route {
                Route::Activity(r) => r.expected_revision = revision,
                Route::Subject(r) => r.expected_revision = revision,
            }
            Ok::<_, String>((remote.client.clone(), remote.id.clone(), route))
        })();
        let (client, id, route) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = match &route {
                Route::Activity(request) => crate::jobs::wait!(client
.preview_activity_udfs(&id, request))
.map(|p| (p.project, p.definitions_report, p.preview_sha256)),
                Route::Subject(request) => crate::jobs::wait!(client.preview_udfs(&id, request)).map(|p| (p.project, p.udf_report, p.preview_sha256)),
            };
            Reply::UdfsPreview(Box::new(PreviewReply { route, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_udfs_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
        let PreviewReply { route, commands, result } = reply;
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 404))
        {
            self.close_denied_project();
            return Err(refusal(error, "this change"));
        }
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let (project, report, preview_sha256) = result.map_err(|error| {
            if error.status == Some(403) && !error.needs_another_role() {
                remote.role = Some(Role::Viewer);
            }
            if matches!(error.status, Some(403 | 409)) && !error.needs_another_role() {
                remote.refresh_required = true;
            }
            refusal(&error, "this change")
        })?;
        let expected = route.expected_revision();
        if project.revision != expected || remote.full()?.revision != expected || (remote.sees_everything() && identity(expected, &project, &report)? != preview_sha256) {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.udfs_approval = Some(Approval { route, preview_sha256, report });
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_udfs_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let expected = approval.route.expected_revision();
        let (sha, report) = (approval.preview_sha256, approval.report);
        self.finish_shared_commit(expected, result, ctx, move |_, saved| Ok(identity(expected, saved, &report)? == sha))
    }
}
