//! Resource, assignment and cost editing in a shared project. A resource, assignment, price,
//! capacity, expense, expense category, cost account, fixed rate, actual cost, work type or
//! resource calendar change is sent to the server's reviewed resource-network route as a Preview.
//! The server's staged state is listed in the same Review Changes window as a standalone Apply,
//! and Confirm commits exactly that Preview's approval. Cancel, a stale revision, a Preview that
//! no longer matches and a lost permission all leave the saved project untouched.
use super::network::refusal;
use super::{App, Reply, session_for};
use crate::review::Staged;
use eframe::egui;
use sam_commands::{
    Command,
    lan::{PreviewCommit, ProjectRevision},
    resource_network::{Change, Preview, Report, Request},
};
use sam_lan_client::{RequestError, Role};

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    result: Result<(Preview, bool), RequestError>,
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

/// The identity the resource route hashes: revision, state and the resource report.
pub(crate) fn identity(revision: i64, project: &ProjectRevision, report: &Report) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|e| e.to_string())
}

/// The commands a shared project sends through the resource-network route. Anything else keeps
/// its own refusal.
pub(crate) fn change_of(command: &Command) -> Result<Change, String> {
    let supported = matches!(
        command,
        Command::AddResource { .. }
            | Command::EditResource { .. }
            | Command::RenameResource { .. }
            | Command::DeleteResource { .. }
            | Command::SetResourceCapacity { .. }
            | Command::SetDatedResourceCapacities { .. }
            | Command::SetResourceCostAccount { .. }
            | Command::SetResourcePrice { .. }
            | Command::SetDatedResourcePrices { .. }
            | Command::SetMspdiResourceRates { .. }
            | Command::SetResourceShift { .. }
            | Command::AddResourceAssignment { .. }
            | Command::EditResourceAssignment { .. }
            | Command::RemoveResourceAssignment { .. }
            | Command::SetAssignmentFixedRate { .. }
            | Command::EditAssignmentWithPreferences { .. }
            | Command::SetAssignmentDriving { .. }
            | Command::SetPrimaryResource { .. }
            | Command::SetResourceParent { .. }
            | Command::SetResourceNotes { .. }
            | Command::SetResourceGeneral { .. }
            | Command::SetAssignmentActualCost { .. }
            | Command::SetAssignmentPricing { .. }
            | Command::SetOvertimeFactor { .. }
            | Command::SetAssignmentOvertimeHours { .. }
            | Command::RecalculateAssignmentCosts { .. }
            | Command::SetActivityWorkType { .. }
            | Command::AssignResourceCalendar { .. }
            | Command::SaveExpense { .. }
            | Command::RemoveExpense { .. }
            | Command::SaveExpenseCategory { .. }
            | Command::RemoveExpenseCategory { .. }
            | Command::SaveCostAccount { .. }
            | Command::RemoveCostAccount { .. }
            | Command::AssignedActivityProgress { .. }
            | Command::EditResourceDetails { .. }
            | Command::EditResourceDistribution { .. }
            // UI-03 delete with replacement and merge.
            | Command::ReplaceCalendar { .. }
            | Command::ReplaceCostAccount { .. }
            | Command::ReplaceFundingSource { .. }
            | Command::ReplaceRole { .. }
            | Command::ReplaceActivityRole { .. }
            | Command::MergeResource { .. }
);
    if !supported {
        return Err("This change is unavailable for a shared project.".into());
    }
    serde_json::to_value(command)
.and_then(serde_json::from_value)
.map_err(|_| "This change is unavailable for a shared project.".to_string())
}

fn uses_distribution(request: &Request) -> bool {
    request.changes.iter().any(|change| matches!(change, Change::EditResourceDistribution { .. }))
}

impl super::Lan {
    /// True while a resource Apply waits for its server Preview or Commit.
    pub(crate) fn has_queued_resource(&self) -> bool {
        self.queued_resource.is_some() || self.queued_resource_commit.is_some()
    }
}

impl App {
    /// A resource, assignment or cost dialog's Apply in a shared project: remember the change.
    /// The next frame asks the server for its Preview, because only the server can stage and
    /// approve it.
    pub(crate) fn queue_shared_resource(&mut self, command: Command) -> Result<(), String> {
        self.queue_shared_resource_changes(vec![command])
    }

    pub(crate) fn queue_shared_resource_changes(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if commands.is_empty() {
            return Err("Enter at least one resource change".into());
        }
        if self.lan.busy() || !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing resources.".into());
        }
        if self.lan.queued_change.is_some() || self.lan.queued_issue.is_some() || self.lan.queued_resource.is_some() || self.lan.queued_finance.is_some() || self.lan.has_queued_codes() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            change_of(command)?;
        }
        self.lan.queued_resource = Some(commands);
        Ok(())
    }

    pub(super) fn drive_shared_resource(&mut self, ctx: &egui::Context) {
        if let Some(approval) = self.lan.queued_resource_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = if uses_distribution(&approval.request) {
                    crate::jobs::wait!(client.commit_distribution(&id, &approval))
                } else {
                    crate::jobs::wait!(client.commit_resources(&id, &approval))
                };
                Reply::ResourceCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_resource.take() else { return };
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
            let preview = if uses_distribution(&request) {
                crate::jobs::wait!(client.preview_distribution(&id, &request))
            } else {
                crate::jobs::wait!(client.preview_resources(&id, &request))
            };
            let result = match preview {
                Ok(preview) => {
                    match commands.iter().find(|c| sam_commands::manual_status_activity(c).is_some()) {
                        Some(command) => crate::jobs::wait!(super::network::progress_warning_enabled(&client, command)).map(|warn| (preview, warn)),
                        None => Ok((preview, false)),
                    }
                }
                Err(error) => Err(error),
            };
            Reply::ResourcePreview(Box::new(PreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_resource_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
        let PreviewReply { request, commands, result } = reply;
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 404))
        {
            self.close_denied_project();
            return Err(refusal(error, "this change"));
        }
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let (preview, warn) = result.map_err(|error| {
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
            || (remote.sees_everything() && identity(request.expected_revision, &preview.project, &preview.resource_report)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview_with_progress_warning(&staged, commands, warn)?;
        self.lan.resource_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_resource_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        let distribution = uses_distribution(&approval.request);
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |id, saved| {
            let session = session_for(id, saved, true)?;
            let report = if distribution {
                sam_commands::resource_network::preview_distribution(&session)?.resource_report
            } else {
                sam_commands::resource_network::report(&session)?
            };
            Ok(identity(expected, saved, &report)? == sha)
        })
    }
}
