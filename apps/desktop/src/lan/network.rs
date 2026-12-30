//! Whole activity editing in a shared project. An Activities-window change (create or edit an
//! activity or milestone, delete it, add, edit or remove a relationship, set or clear a primary
//! constraint) is sent to the server's reviewed activity-network route as a Preview. The server's
//! staged state is listed in the same Review Changes window as a standalone Apply, and Confirm
//! commits exactly that Preview's approval. Cancel, a stale revision, a Preview that no longer
//! matches and a lost permission all leave the saved project untouched.
use super::{App, Reply, session_for};
use crate::review::{Follow, Staged};
use eframe::egui;
use sam_commands::{
    Command,
    activity_network::{Change, Request},
    lan::{PreviewCommit, ProjectRevision, SchedulePreview, preview_identity},
};
use sam_lan_client::{Client, OpenedProject, RequestError, Role};

pub(super) struct PreviewReply {
    request: Request,
    commands: Vec<Command>,
    follow: Option<Follow>,
    result: Result<(SchedulePreview, bool), RequestError>,
}

pub(super) struct IssuePreviewReply {
    request: sam_commands::controls_network::Request,
    commands: Vec<Command>,
    result: Result<sam_commands::controls_network::Preview, RequestError>,
}

pub(super) struct IssueCommitReply {
    approval: PreviewCommit<sam_commands::controls_network::Request>,
    result: Result<ProjectRevision, RequestError>,
}

/// The identity the controls route hashes: revision, state and the controls report.
fn issue_identity(revision: i64, project: &ProjectRevision, report: &serde_json::Value) -> Result<String, String> {
    serde_json::to_vec(&(revision, &project.state, report))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|e| e.to_string())
}

pub(super) struct CommitReply {
    approval: PreviewCommit<Request>,
    result: Result<ProjectRevision, RequestError>,
}

pub(super) struct NowReply {
    request: Request,
    result: Result<ProjectRevision, RequestError>,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
pub(super) async fn progress_warning_enabled(client: &Client, command: &Command) -> Result<bool, RequestError> {
    if sam_commands::manual_status_activity(command).is_none() { return Ok(false); }
    client.account_get::<sam_domain::user_preferences::Preferences>("/api/v1/me/preferences").await
.map(|saved| saved.settings.assistance.warn_out_of_sequence)
}

/// The Activities-window commands a shared project sends through the activity-network route.
/// Anything else keeps its own refusal.
pub(crate) fn change_of(command: &Command) -> Result<Change, String> {
    match command {
        Command::AddRelationshipPrecise { predecessor, successor, relationship_type, lag_hours } => {
            return Ok(Change::AddRelationship { predecessor: predecessor.clone(), successor: successor.clone(), relationship_type: relationship_type.clone(), lag_hours: *lag_hours });
        }
        Command::SetRelationshipPrecise { predecessor, successor, relationship_type, lag_hours } => {
            return Ok(Change::SetRelationship { predecessor: predecessor.clone(), successor: successor.clone(), relationship_type: relationship_type.clone(), lag_hours: *lag_hours });
        }
        _ => {}
    }
    let supported = matches!(
        command,
        Command::UpsertActivityPrecise { .. }
            | Command::DeleteActivity { .. }
            | Command::DissolveActivity { .. }
            | Command::SaveNote { .. }
            | Command::RemoveNote { .. }
            | Command::SaveStep { .. }
            | Command::RemoveStep { .. }
            | Command::MoveStep { .. }
            | Command::EditActivityDetails { .. }
            | Command::PasteActivities { .. }
            | Command::RenumberActivities { .. }
            | Command::AddRelationship { .. }
            | Command::SetRelationship { .. }
            | Command::Unlink { .. }
            | Command::UnlinkActivities { .. }
            | Command::AddActivities { .. }
            | Command::StartOn { .. }
            | Command::FinishOn { .. }
            | Command::StartOnOrAfter { .. }
            | Command::StartOnOrBefore { .. }
            | Command::FinishOnOrAfter { .. }
            | Command::FinishOnOrBefore { .. }
            | Command::MandatoryStart { .. }
            | Command::MandatoryFinish { .. }
            | Command::AsLateAsPossible { .. }
            | Command::SetActivityConstraints { .. }
            | Command::ActivityProgress { .. }
            | Command::ActivityProgressDetails { .. }
            | Command::SetActivityPercentComplete { .. }
            | Command::SetActivityAutoComputeActuals { .. }
            | Command::SetActivityLevelingPriority { .. }
            | Command::RepairActivityProgress { .. }
            | Command::SaveScheduleOptions { .. }
            | Command::ConvertToCompatRules
            | Command::ApplyActuals { .. }
            | Command::UpdateProgress { .. }
            // The progress sheet's data date move (the server checks it as /project-record does, d968a11b1).
            | Command::ProjectDetails { .. }
            // Replace, Spell Check and Global Names: new activity names as one Preview.
            | Command::GlobalNames { .. }
);
    if !supported {
        return Err("This change is unavailable for a shared project.".into());
    }
    serde_json::to_value(command)
.and_then(serde_json::from_value)
.map_err(|_| "This change is unavailable for a shared project.".to_string())
}

/// The route changes for one command. Assign Predecessors or Successors with several activities
/// (UI-02) sends one relationship change per link in a single Preview, so the server stages and
/// approves them together; any other command is a single change.
pub(crate) fn changes_of(command: &Command) -> Result<Vec<Change>, String> {
    match command {
        Command::AddRelationships { links } => {
            if links.is_empty() || links.len() > sam_commands::editing_batches::MAX_LINKS {
                return Err("Choose between one and 2000 activities to link.".into());
            }
            links
.iter()
.map(|l| {
                    sam_engine::validate_lag(l.lag_hours)?;
                    Ok(Change::AddRelationship {
                        predecessor: l.predecessor.clone(),
                        successor: l.successor.clone(),
                        relationship_type: l.relationship_type.clone(),
                        lag_hours: sam_domain::schedule::SignedHours::from_whole(l.lag_hours),
                    })
                })
.collect()
        }
        // The summary Indent makes travels with the activities that go under it (edit_rules.rs `queue_shared_batch`).
        Command::AddWbs { id, name, parent } => Ok(vec![Change::AddWbs { id: id.clone(), name: name.clone(), parent: parent.clone() }]),
        // The activity window's OK: calendar and duration type with the name, dates and percent complete (`joins_network`).
        Command::AssignActivityCalendar { activity_id, calendar_id } => Ok(vec![Change::AssignActivityCalendar { activity_id: activity_id.clone(), calendar_id: calendar_id.clone() }]),
        Command::SetActivityWorkType { activity_id, activity_type, duration_type } => Ok(vec![Change::SetActivityWorkType {
            activity_id: activity_id.clone(), activity_type: activity_type.clone(), duration_type: duration_type.clone(),
        }]),
        command => change_of(command).map(|change| vec![change]),
    }
}

/// What a refused shared request says in plain words. A refusal by the server wrote nothing.
/// A server that does not take the change of a newer SAM.
pub(super) const OLDER_SERVER: &str = "This server is older than your SAM and cannot take this change yet. Nothing was changed.";

/// The issue commands a shared project sends through the controls route.
fn issue_change_of(command: &Command) -> Result<sam_commands::controls_network::Change, String> {
    use sam_commands::controls_network::Change;
    match command {
        Command::SaveIssue { issue, replace } => Ok(Change::SaveIssue { issue: issue.clone(), replace: *replace }),
        Command::RemoveIssue { id } => Ok(Change::RemoveIssue { id: id.clone() }),
        _ => Err("This change is unavailable for a shared project.".into()),
    }
}

/// Whether the server does not know this command yet: it is older than this SAM. A right that is missing also names the command,
/// and is something else.
pub(crate) fn older_server(error: &RequestError, command: &str) -> bool {
    error.status != Some(403) && error.to_string().contains(&format!("unknown variant `{command}`"))
}

pub(super) fn refusal(error: &RequestError, what: &str) -> String {
    let text = error.to_string();
    match error.status {
        Some(409) if text.contains("preview_mismatch") => format!(
            "The server's result for {what} no longer matches the review you confirmed. Nothing was saved. Refresh, then make the change again."
),
        Some(409) => match error.current_revision {
            Some(_) => "The shared project has changed since you opened it. Nothing was saved. Refresh, then make the change again.".into(),
            None => "The shared project changed. Nothing was saved. Refresh, then make the change again.".into(),
        },
        Some(403) if error.needs_another_role() => error.plain().to_owned(),
        Some(403) => "This account can no longer edit this project. Nothing was saved.".into(),
        Some(401) | Some(404) => format!("{text} Nothing was saved."),
        Some(422) => {
            // The server's own words, without its "SAM LAN 422 code." envelope.
            let words = error.plain().trim_end();
            let stop = if words.ends_with(['.', '!', '?']) { "" } else { "." };
            format!("{words}{stop} Nothing was saved.")
        }
        _ => format!("{text} Refresh to check whether the change was saved."),
    }
}

impl super::Lan {
    /// Confirm in the shared Review Changes window: commit the approval of the Preview shown.
    pub(crate) fn queue_network_commit(&mut self) -> Result<(), String> {
        if let Some(approval) = self.issue_approval.take() {
            self.queued_issue_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.risk_approval.take() {
            self.queued_risk_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.top_down_approval.take() {
            self.queued_top_down_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.threshold_approval.take() {
            self.queued_threshold_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.project_record_approval.take() {
            self.queued_project_record_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.project_rename_approval.take() {
            self.queued_project_rename_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.resource_approval.take() {
            self.queued_resource_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.finance_approval.take() {
            self.queued_finance_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.wbs_approval.take() {
            self.queued_wbs_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.codes_approval.take() {
            self.queued_codes_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.structure_codes_approval.take() {
            self.queued_structure_codes_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.udfs_approval.take() {
            self.queued_udfs_commit = Some(approval);
            return Ok(());
        }
        if let Some(approval) = self.calendars_approval.take() {
            self.queued_calendars_commit = Some(approval);
            return Ok(());
        }
        let remote = self.remote.as_mut().ok_or("No shared project is open.")?;
        let approval = remote
.network_approval
.take()
.ok_or("This preview can no longer be saved. Nothing was saved.")?;
        self.queued_commit = Some(approval);
        Ok(())
    }

    /// True while an Apply waits for its server Preview.
    pub(crate) fn has_queued_change(&self) -> bool {
        self.queued_change.is_some() || self.queued_issue.is_some() || self.has_queued_risk() || self.has_queued_top_down() || self.has_queued_threshold() || self.has_queued_project_record() || self.has_queued_project_rename() || self.has_queued_resource() || self.has_queued_finance() || self.has_queued_summary() || self.has_queued_codes() || self.has_queued_wbs() || self.has_queued_structure_codes() || self.has_queued_udfs() || self.has_queued_calendars()
    }

    /// Cancel or Escape in the shared Review Changes window.
    pub(crate) fn discard_network_approval(&mut self) {
        self.pending_follow = None;
        self.issue_approval = None;
        self.risk_approval = None;
        self.top_down_approval = None;
        self.threshold_approval = None;
        self.project_record_approval = None;
        self.project_rename_approval = None;
        self.resource_approval = None;
        self.finance_approval = None;
        self.codes_approval = None;
        self.structure_codes_approval = None;
        self.udfs_approval = None;
        self.calendars_approval = None;
        self.wbs_approval = None;
        if let Some(remote) = self.remote.as_mut() {
            remote.network_approval = None;
        }
    }
}

impl crate::lan::Lan {
    /// The change just queued is followed by a Schedule, so its new activities come back with dates.
    pub(crate) fn schedule_queued(&mut self, on: bool) { self.queued_schedule = on; }
}

impl App {
    /// A dialog's Apply in a shared project: remember the change. The next frame asks the server
    /// for its Preview (`drive_shared_change`), because only the server can stage and approve it.
    pub(crate) fn queue_shared_change(&mut self, command: Command) -> Result<(), String> {
        self.queue_shared_change_following(command, None)
    }

    /// As `queue_shared_change`, with the selection and clipboard change a confirmed Paste or
    /// Renumber makes once the server has committed it.
    pub(crate) fn queue_shared_change_following(&mut self, command: Command, follow: Option<Follow>) -> Result<(), String> {
        self.queue_shared_network_changes(changes_of(&command)?, follow)
    }

    pub(crate) fn queue_shared_network_changes(&mut self, changes: Vec<Change>, follow: Option<Follow>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing the activity network.".into());
        }
        if self.lan.queued_change.is_some() || self.lan.queued_resource.is_some() || self.lan.queued_finance.is_some() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        self.lan.queued_change = Some(changes);
        self.lan.queued_follow = follow;
        Ok(())
    }

    /// A Project Issues Apply in a shared project: issues save through the server's controls
    /// route, so the change waits for that route's Preview.
    pub(crate) fn queue_shared_issue(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if !self.lan.can_edit() {
            return Err("Shared editing is not available. Refresh to check access.".into());
        }
        if self.lan.dirty() {
            return Err("Commit (F10) or discard the pending shared edit before changing issues.".into());
        }
        if self.lan.queued_change.is_some() || self.lan.queued_issue.is_some() || self.lan.queued_resource.is_some() || self.lan.queued_finance.is_some() {
            return Err("A shared change is already waiting for its preview.".into());
        }
        for command in &commands {
            issue_change_of(command)?;
        }
        self.lan.queued_issue = Some(commands);
        Ok(())
    }

    fn drive_shared_issue(&mut self, ctx: &egui::Context) {
        use sam_commands::controls_network::Request as IssueRequest;
        if let Some(approval) = self.lan.queued_issue_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_controls(&id, &approval));
                Reply::IssueCommit(Box::new(IssueCommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change\u{2026}".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let Some(commands) = self.lan.queued_issue.take() else { return };
        let prepared = (|| {
            let changes = commands.iter().map(issue_change_of).collect::<Result<Vec<_>, _>>()?;
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = IssueRequest {
                expected_revision: remote.full()?.revision,
                changes,
                comparison_slot: sam_domain::baselines::BaselineSlot::Project,
            };
            Ok((remote.client.clone(), remote.id.clone(), request))
        })();
        let (client, id, request) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.report(Err(error)),
        };
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_controls(&id, &request));
            Reply::IssuePreview(Box::new(IssuePreviewReply { request, commands, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared Preview\u{2026}".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(super) fn handle_issue_preview(&mut self, reply: IssuePreviewReply) -> Result<String, String> {
        let IssuePreviewReply { request, commands, result } = reply;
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
            || (remote.sees_everything() && issue_identity(request.expected_revision, &preview.project, &preview.controls_report)? != preview.preview_sha256)
        {
            remote.refresh_required = true;
            return Err("The server's reply was not what SAM expected. Nothing was saved. Refresh before retrying.".into());
        }
        let staged = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        let base = self.session.as_ref().ok_or("No shared project is open.")?;
        let review = base.review_server_preview(&staged, commands)?;
        self.lan.issue_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_issue_commit(&mut self, reply: IssueCommitReply, ctx: &egui::Context) -> Result<String, String> {
        let IssueCommitReply { approval, result } = reply;
        let (expected, slot, sha) = (approval.request.expected_revision, approval.request.comparison_slot, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |id, saved| {
            let session = session_for(id, saved, true)?;
            let report = sam_commands::controls_network::report(&session, slot)?;
            Ok(issue_identity(expected, saved, &report)? == sha)
        })
    }

    /// Start the queued Preview or Commit once no other shared request is running. Called every frame.
    pub(crate) fn drive_shared_change(&mut self, ctx: &egui::Context) {
        if self.lan.busy() || !self.lan.active() {
            return;
        }
        if self.waits_for_newer(ctx) { return; }
        if self.lan.queued_issue.is_some() || self.lan.queued_issue_commit.is_some() {
            return self.drive_shared_issue(ctx);
        }
        if self.lan.has_queued_risk() {
            return self.drive_shared_risk(ctx);
        }
        if self.lan.has_queued_top_down() {
            return self.drive_shared_top_down(ctx);
        }
        if self.lan.has_queued_threshold() {
            return self.drive_shared_threshold(ctx);
        }
        if self.lan.has_queued_project_record() {
            return self.drive_shared_project_record(ctx);
        }
        if self.lan.has_queued_project_rename() {
            return self.drive_shared_project_rename(ctx);
        }
        if self.lan.has_queued_resource() {
            return self.drive_shared_resource(ctx);
        }
        if self.lan.has_queued_finance() {
            return self.drive_shared_finance(ctx);
        }
        if self.lan.has_queued_summary() {
            return self.drive_shared_summary(ctx);
        }
        if self.lan.has_queued_codes() {
            return self.drive_shared_codes(ctx);
        }
        if self.lan.has_queued_structure_codes() {
            return self.drive_shared_structure_codes(ctx);
        }
        if self.lan.has_queued_udfs() {
            return self.drive_shared_udfs(ctx);
        }
        if self.lan.has_queued_calendars() {
            return self.drive_shared_calendars(ctx);
        }
        if self.lan.has_queued_wbs() {
            return self.drive_shared_wbs(ctx);
        }
        if let Some(approval) = self.lan.queued_commit.take() {
            let Some(remote) = self.lan.remote.as_ref() else { return };
            let (client, id) = (remote.client.clone(), remote.id.clone());
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.commit_activity_network(&id, &approval));
                Reply::NetworkCommit(Box::new(CommitReply { approval, result }))
            }));
            match started {
                Ok(()) => self.report(Ok("Committing the shared change…".into())),
                Err(error) => self.report(Err(error)),
            }
            return;
        }
        let (client, id, request, follow) = match self.take_queued_preview() {
            Some(Ok(prepared)) => prepared,
            Some(Err(error)) => return self.report(Err(error)),
            None => return,
        };
        // A live project saves a change as it is made. Only progress typed by hand can carry a warning, which is shown first.
        let by_hand = request.changes.iter().any(|change| sam_commands::manual_status_activity(&Command::from(change.clone())).is_some());
        if self.saves_at_once() && !by_hand {
            self.lan.pending_follow = follow;
            let started = self.lan.start(ctx, crate::jobs::job!(move {
                let result = crate::jobs::wait!(client.save_activity_network_now(&id, &request));
                Reply::NetworkNow(Box::new(NowReply { request, result }))
            }));
            return self.report(started.map(|()| "Saving\u{2026}".into()));
        }
        let started = self.lan.start(ctx, crate::jobs::job!(move {
            let commands: Vec<_> = request.changes.iter().cloned().map(Command::from).collect();
            let result = match crate::jobs::wait!(client.preview_activity_network(&id, &request)) {
                Ok(preview) => {
                    match commands.iter().find(|command| sam_commands::manual_status_activity(command).is_some()) {
                        Some(command) => crate::jobs::wait!(progress_warning_enabled(&client, command)).map(|warn| (preview, warn)),
                        None => Ok((preview, false)),
                    }
                }
                Err(error) => Err(error),
            };
            Reply::NetworkPreview(Box::new(PreviewReply { request, commands, follow, result }))
        }));
        match started {
            Ok(()) => self.report(Ok("Reading the shared preview…".into())),
            Err(error) => self.report(Err(error)),
        }
    }

    /// The request for the change waiting for its Preview: one change, at the revision this
    /// desktop has open, with no schedule.
    fn take_queued_preview(&mut self) -> Option<Result<(Client, String, Request, Option<Follow>), String>> {
        let changes = self.lan.queued_change.take()?;
        let (follow, schedule) = (self.lan.queued_follow.take(), std::mem::take(&mut self.lan.queued_schedule));
        Some((|| {
            let remote = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let request = Request { expected_revision: remote.full()?.revision, changes, schedule };
            Ok((remote.client.clone(), remote.id.clone(), request, follow))
        })())
    }

    pub(super) fn handle_network_preview(&mut self, reply: PreviewReply) -> Result<String, String> {
        let PreviewReply { request, commands, mut follow, result } = reply;
        if let Err(error) = &result && self.make_again(error, &request.changes, &mut follow) {
            self.lan.queued_schedule = request.schedule;
            return Ok("Saving\u{2026}".into());
        }
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 404))
        {
            self.close_denied_project();
            return Err(refusal(error, "this change"));
        }
        let rows = matches!(request.changes.as_slice(), [Change::AddActivities { .. }]);
        let summary = request.changes.iter().any(|change| matches!(change, Change::AddWbs { .. }));
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let (preview, warn) = result.map_err(|error| {
            if error.status == Some(403) && !error.needs_another_role() {
                remote.role = Some(Role::Viewer);
            }
            if matches!(error.status, Some(403 | 409)) && !error.needs_another_role() {
                remote.refresh_required = true;
            }
            if rows && older_server(&error, "add_activities") { return "This server is older than your SAM and cannot take pasted rows yet. Nothing was changed.".into(); }
            if summary && older_server(&error, "add_wbs") { return "This server is older than your SAM and cannot make summaries from the activity table yet. Nothing was changed.".into(); }
            if older_server(&error, "set_activity_work_type") { return OLDER_SERVER.into(); }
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
        let review = base.review_server_preview_with_progress_warning(&staged, commands, warn)?;
        self.lan.keep_merge_base(request.expected_revision, &preview.project.state);
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        remote.network_approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.lan.pending_follow = follow;
        self.review_staged = Some(Staged {
            preview: review,
            done: Some("Shared change committed.".into()),
            follow: None,
            shared: true,
        });
        Ok("Review the change. Nothing changes until you Confirm.".into())
    }

    pub(super) fn handle_network_commit(&mut self, reply: CommitReply, ctx: &egui::Context) -> Result<String, String> {
        let CommitReply { approval, result } = reply;
        if let Err(error) = &result {
            let mut follow = self.lan.pending_follow.take();
            if self.make_again(error, &approval.request.changes, &mut follow) { self.lan.queued_schedule = approval.request.schedule; return Ok("Saving\u{2026}".into()); }
            self.lan.pending_follow = follow;
        }
        let (expected, sha) = (approval.request.expected_revision, approval.preview_sha256);
        self.finish_shared_commit(expected, result, ctx, move |_, saved| {
            Ok(preview_identity([(expected, &saved.state)])? == sha)
        })
    }

    /// A change that was saved at once. There was no Preview, so what was saved is what is shown.
    pub(super) fn handle_network_now(&mut self, reply: NowReply, ctx: &egui::Context) -> Result<String, String> {
        let NowReply { request, result } = reply;
        if let Err(error) = &result {
            let mut follow = self.lan.pending_follow.take();
            if self.make_again(error, &request.changes, &mut follow) { return Ok("Saving\u{2026}".into()); }
        }
        if result.as_ref().is_ok_and(|saved| saved.revision == request.expected_revision) {
            self.lan.pending_follow = None;
            return Ok("Nothing changed.".into());
        }
        self.finish_shared_commit(request.expected_revision, result, ctx, |_, _| Ok(true))
    }

    /// The commit receipt of any shared reviewed route: check it is the next revision and the
    /// Preview that was approved, then show it.
    pub(super) fn finish_shared_commit(
        &mut self,
        expected: i64,
        result: Result<ProjectRevision, RequestError>,
        ctx: &egui::Context,
        matches_preview: impl FnOnce(&str, &ProjectRevision) -> Result<bool, String>,
) -> Result<String, String> {
        let next_action = self.pending.take();
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 404))
        {
            self.close_denied_project();
            return Err(format!("{} Reopen the project to check current access.", refusal(error, "this change")));
        }
        let r = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        r.refresh_required = true;
        let merge = match (&result, r.merge_base.take()) {
            (Err(error), Some((base, state))) if super::is_stale(error) && base == expected => {
                Some((r.origin.clone(), r.id.clone(), base, *state))
            }
            _ => None,
        };
        let saved = result.map_err(|error| {
            if error.status == Some(403) && !error.needs_another_role() {
                r.role = Some(Role::Viewer);
            }
            let hint = if merge.is_some() { " Or merge it with the latest revision in the window that opened." } else { "" };
            format!("{}{hint}", refusal(&error, "this change"))
        });
        let saved = match saved {
            Ok(saved) => saved,
            Err(message) => {
                if let Some((origin, id, base, state)) = merge {
                    self.offer_record_merge(origin, id, base, state);
                }
                return Err(message);
            }
        };
        if r.full()?.revision.checked_add(1) != Some(saved.revision) {
            return Err("The server's reply was not what SAM expected. Refresh before retrying.".into());
        }
        if r.sees_everything() && !matches_preview(&r.id, &saved)? {
            return Err("What the server saved does not match the change you confirmed. Refresh before retrying.".into());
        }
        let session = session_for(&r.id, &saved, r.sees_everything())?;
        let revision = saved.revision;
        let role = r.role;
        let calculated = session.state().calculation.is_some();
        r.install(OpenedProject { project: saved, role });
        if self.saves_at_once() { self.show_saved_version(Some(session)); } else { self.show_shared_project(Some(session), true); }
        self.own_change_saved(revision);
        if let Some(follow) = self.lan.pending_follow.take() {
            self.follow_confirmed_review(follow);
        }
        if let Some(action) = next_action
            && let Err(error) = self.perform(action, ctx)
        {
            return Ok(format!("Shared project committed. The next action failed: {error}"));
        }
        Ok(self.saved_words(calculated))
    }
}

