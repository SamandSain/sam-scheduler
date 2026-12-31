//! Native LAN workspace state and asynchronous persistence.
pub(crate) mod admin;
mod baseline;
pub(crate) mod codes;
pub(crate) mod structure_codes;
pub(crate) mod udfs;
pub(crate) mod calendars;
mod group;
pub(crate) mod live_edits;
pub(crate) mod layouts;
pub(crate) mod layout_scopes;
pub(crate) mod large_text;
pub(crate) mod network;
pub(crate) mod finance;
pub(crate) mod resources;
pub(crate) mod summaries;
pub(crate) mod wbs;
pub(crate) mod thresholds;
pub(crate) mod project_record;
pub(crate) mod project_rename;
mod risks;
mod top_down;
use crate::lang::{told, tr, trs};
pub(crate) use network::change_of;
pub(crate) use baseline::Operation as BaselineOperation;

#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::app::{App, View};
use eframe::egui;
use sam_commands::{
    Session,
    lan::{DurationEdit, EditScheduleRequest, PreviewCommit, ProjectRead, ProjectRevision, SavedSchedule, SchedulePreview, ScheduleRequest, ScopedActivityText, ScopedProjectRevision, preview_identity, stage_duration},
};
use sam_domain::schedule::Hours;
use sam_lan_client::{Client, OpenedProject, OpenedVisibleProject, RequestError, Role};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(crate) struct Lan {
    remote: Option<Remote>,
    group: Option<group::Group>,
    job: Option<Receiver<Reply>>,
    /// An Activities-window change waiting for the server's Preview.
    queued_change: Option<Vec<sam_commands::activity_network::Change>>,
    /// The approval of the Review Changes window just confirmed, waiting to be committed.
    queued_commit: Option<PreviewCommit<sam_commands::activity_network::Request>>,
    /// What the activity list does once the queued Paste or Renumber is committed.
    queued_follow: Option<crate::review::Follow>,
    /// The queued change is followed by a Schedule, in the same preview and save.
    queued_schedule: bool,
    /// The same, for the Review Changes window that is open.
    pending_follow: Option<crate::review::Follow>,
    /// A Project Issues change waiting for the server's Preview (the controls route).
    queued_issue: Option<Vec<sam_commands::Command>>,
    /// The approval of the issue Review Changes window just confirmed, waiting to be committed.
    queued_issue_commit: Option<PreviewCommit<sam_commands::controls_network::Request>>,
    /// The server's Preview behind the issue Review Changes window that is open.
    issue_approval: Option<PreviewCommit<sam_commands::controls_network::Request>>,
    /// A Project Risks change waiting for the server's Preview (the risks route).
    queued_risk: Option<Vec<sam_commands::Command>>,
    /// The approval of the risk Review Changes window just confirmed, waiting to be committed.
    queued_risk_commit: Option<PreviewCommit<sam_commands::risk_network::Request>>,
    /// The server's Preview behind the risk Review Changes window that is open.
    risk_approval: Option<PreviewCommit<sam_commands::risk_network::Request>>,
    /// A Top Down Estimation operation waiting for the server's Preview (the top-down route).
    queued_top_down: Option<sam_domain::top_down::Op>,
    /// The approval of the top-down Review Changes window just confirmed, waiting to be committed.
    queued_top_down_commit: Option<PreviewCommit<sam_commands::top_down_network::Request>>,
    /// The server's Preview behind the top-down Review Changes window that is open.
    top_down_approval: Option<PreviewCommit<sam_commands::top_down_network::Request>>,
    /// A resource, assignment or cost change waiting for the server's Preview (the resource route).
    queued_resource: Option<Vec<sam_commands::Command>>,
    /// The approval of the resource Review Changes window just confirmed, waiting to be committed.
    queued_resource_commit: Option<PreviewCommit<sam_commands::resource_network::Request>>,
    /// The server's Preview behind the resource Review Changes window that is open.
    resource_approval: Option<PreviewCommit<sam_commands::resource_network::Request>>,
    /// A finance change waiting for the server's Preview (the finance route).
    queued_finance: Option<Vec<sam_commands::Command>>,
    /// The approval of the finance Review Changes window just confirmed, waiting to be committed.
    queued_finance_commit: Option<PreviewCommit<sam_commands::finance_network::Request>>,
    /// The server's Preview behind the finance Review Changes window that is open.
    finance_approval: Option<PreviewCommit<sam_commands::finance_network::Request>>,
    /// A summarization change waiting for the server's Preview (the summary route).
    queued_summary: Option<sam_commands::summaries::Change>,
    /// The approval of the Summarize dialog's Preview just committed, waiting to be sent.
    queued_summary_commit: Option<PreviewCommit<sam_commands::summaries::Request>>,
    /// The server's Preview the Summarize dialog is showing.
    summary_ready: Option<summaries::Ready>,
    /// A threshold change, check or undo waiting for the server's Preview (the thresholds route).
    queued_threshold: Option<Vec<sam_commands::Command>>,
    /// The approval of the thresholds Review Changes window just confirmed, waiting to be committed.
    queued_threshold_commit: Option<PreviewCommit<sam_commands::thresholds::Request>>,
    /// The server's Preview behind the thresholds Review Changes window that is open.
    threshold_approval: Option<PreviewCommit<sam_commands::thresholds::Request>>,
    /// A Project Details Apply waiting for the server's Preview (the project-record route).
    queued_project_record: Option<Vec<sam_commands::Command>>,
    /// The approval of the Project Details Review Changes window just confirmed, waiting to be committed.
    queued_project_record_commit: Option<PreviewCommit<sam_commands::project_record::Request>>,
    /// The server's Preview behind the Project Details Review Changes window that is open.
    project_record_approval: Option<PreviewCommit<sam_commands::project_record::Request>>,
    /// A new Project ID waiting for the server's Preview.
    queued_project_rename: Option<String>,
    /// The approval of the new Project ID's Review Changes window just confirmed, waiting to be committed.
    queued_project_rename_commit: Option<project_rename::Approval>,
    /// The server's Preview behind the new Project ID's Review Changes window that is open.
    project_rename_approval: Option<project_rename::Approval>,
    /// A WBS change waiting for the server's Preview (the WBS route).
    queued_wbs: Option<Vec<sam_commands::Command>>,
    /// The approval of the WBS Review Changes window just confirmed, waiting to be committed.
    queued_wbs_commit: Option<PreviewCommit<sam_commands::wbs::Request>>,
    /// The server's Preview behind the WBS Review Changes window that is open.
    wbs_approval: Option<PreviewCommit<sam_commands::wbs::Request>>,
    /// An Activity Codes change waiting for the server's Preview (the activity-codes route).
    queued_codes: Option<Vec<sam_commands::Command>>,
    /// The approval of the Activity Codes Review Changes window just confirmed, waiting to be committed.
    queued_codes_commit: Option<codes::Approval>,
    /// The server's Preview behind the Activity Codes Review Changes window that is open.
    codes_approval: Option<codes::Approval>,
    /// A Project, Resource, Role or Assignment Codes change waiting for the server's Preview (the codes route).
    queued_structure_codes: Option<Vec<sam_commands::Command>>,
    /// The approval of the codes Review Changes window just confirmed, waiting to be committed.
    queued_structure_codes_commit: Option<structure_codes::Approval>,
    /// The server's Preview behind the codes Review Changes window that is open.
    structure_codes_approval: Option<structure_codes::Approval>,
    /// A User Defined Fields edit waiting for its server Preview (UDF-3).
    queued_udfs: Option<Vec<sam_commands::Command>>,
    /// A confirmed fields Preview waiting to commit.
    queued_udfs_commit: Option<udfs::Approval>,
    /// The fields Preview shown in Review Changes.
    udfs_approval: Option<udfs::Approval>,
    /// A calendar edit waiting for its server Preview (B27).
    queued_calendars: Option<Vec<sam_commands::Command>>,
    queued_calendars_commit: Option<sam_commands::lan::PreviewCommit<sam_commands::calendars::Request>>,
    calendars_approval: Option<sam_commands::lan::PreviewCommit<sam_commands::calendars::Request>>,
}

/// A commit refused because the project moved on (409 with the current revision), not a Preview mismatch.
pub(crate) fn is_stale(error: &RequestError) -> bool {
    error.status == Some(409) && error.current_revision.is_some() && !error.to_string().contains("preview_mismatch")
}

impl App {
    /// Open Merge with Latest Revision for an edit made at `base`. Another open window is
    /// left alone; the message says how to merge.
    pub(crate) fn offer_record_merge(&mut self, origin: String, id: String, base: i64, state: sam_domain::workspace::ProjectState) {
        if self.dialog.is_none() {
            self.open_dialog(crate::dialogs::Dialog::RecordMerge(Box::new(crate::record_merge_ui::RecordMerge::new(origin, id, base, state))));
        }
    }
}

struct Remote {
    role_limit_source: Option<sam_domain::user_preferences::RoleLimitSource>,
    /// This account's saved display choices (time units, dates, money) and the time periods they convert with, read
    /// when the project opens so the tables show them from the start, not only after User Preferences is opened.
    display: Option<(sam_domain::user_preferences::Settings, sam_domain::admin_preferences::TimePeriods)>,
    origin: String,
    id: String,
    client: Client,
    role: Option<Role>,
    baseline_match: sam_domain::baselines::MatchMode,
    /// What this account's profile holds on the project, from the open's headers (None from an older server).
    access: Option<sam_commands::privilege_templates::ReaderAccess>,
    base: ProjectRead,
    draft: Option<Draft>,
    schedule_preview: Option<PreviewCommit<ScheduleRequest>>,
    /// The server's Preview behind the Review Changes window that is open.
    network_approval: Option<PreviewCommit<sam_commands::activity_network::Request>>,
    /// The revision and whole project of the last server Preview, kept so a commit refused because another user saved
    /// first can be merged onto the project as it is now.
    merge_base: Option<(i64, Box<sam_domain::workspace::ProjectState>)>,
    review: Option<OpenedProject>,
    refresh_required: bool,
    /// Set while an older version is looked at: nothing can be changed then.
    looking: Option<Looking>,
    /// N32/N33: the deferred large text of this open and the details read so far (empty after a full read).
    large_text: large_text::LargeText,
    /// The browser's copy of this project's shared records (Schedule Health marks, saved analyses, submissions, pack
    /// settings), loaded with the open and read again with each refresh; the desktop asks the server instead.
    #[cfg(target_arch = "wasm32")]
    records: sam_lan_client::records_cache::BrowserRecords,
}

/// An older version open to look at in the place of the project as it is now.
struct Looking {
    project: Box<ProjectRevision>,
    /// "Version 35, saved yesterday at 2:31 PM by Mia Chen."
    said: String,
}

struct Draft {
    activity_id: String,
    original_hours: Hours,
    hours: Hours,
    preview_sha256: Option<String>,
}

enum Reply {
    /// An older version asked for to look at, with the words that name it.
    Looked(Box<(String, Result<ProjectRevision, RequestError>)>),
    SharedEps(crate::eps_ui::Response),
    CompanyCodes(crate::company_codes_ui::Response),
    EnterpriseCodes(crate::enterprise_codes_ui::Response),
    Catalog { origin: String, result: Result<Vec<crate::shared_catalog::Row>, String> },
    Open {
        original: Checkpoint,
        result: Result<(Remote, Option<Session>), String>,
    },
    Refresh(Result<OpenedVisibleProject, RequestError>),
    SchedulePreview { request: ScheduleRequest, result: Result<SchedulePreview, RequestError> },
    Commit(Result<ProjectRevision, RequestError>),
    NetworkPreview(Box<network::PreviewReply>),
    NetworkCommit(Box<network::CommitReply>),
    NetworkNow(Box<network::NowReply>),
    IssuePreview(Box<network::IssuePreviewReply>),
    IssueCommit(Box<network::IssueCommitReply>),
    RiskPreview(Box<risks::PreviewReply>),
    RiskCommit(Box<risks::CommitReply>),
    TopDownPreview(Box<top_down::PreviewReply>),
    TopDownCommit(Box<top_down::CommitReply>),
    ResourcePreview(Box<resources::PreviewReply>),
    ResourceCommit(Box<resources::CommitReply>),
    FinancePreview(Box<finance::PreviewReply>),
    FinanceCommit(Box<finance::CommitReply>),
    SummaryPreview(Box<summaries::PreviewReply>),
    SummaryCommit(Box<summaries::CommitReply>),
    ThresholdPreview(Box<thresholds::PreviewReply>),
    ThresholdCommit(Box<thresholds::CommitReply>),
    ProjectRecordPreview(Box<project_record::PreviewReply>),
    ProjectRecordCommit(Box<project_record::CommitReply>),
    ProjectRenamePreview(Box<project_rename::PreviewReply>),
    ProjectRenameCommit(Box<project_rename::CommitReply>),
    WbsPreview(Box<wbs::PreviewReply>),
    WbsCommit(Box<wbs::CommitReply>),
    CodesPreview(Box<codes::PreviewReply>),
    CodesCommit(Box<codes::CommitReply>),
    StructureCodesPreview(Box<structure_codes::PreviewReply>),
    StructureCodesCommit(Box<structure_codes::CommitReply>),
    UdfsPreview(Box<udfs::PreviewReply>),
    UdfsCommit(Box<udfs::CommitReply>),
    CalendarsPreview(Box<calendars::PreviewReply>),
    CalendarsCommit(Box<calendars::CommitReply>),
    Baseline(Box<baseline::Reply>),
    BaselineConversion(Box<baseline::ConversionReply>),
    Group(group::Reply),
    LargeText(Box<large_text::DetailReply>),
    Undo(Box<live_edits::UndoReply>),
}

type Checkpoint = Vec<(i64, String)>;

fn session_for(id: &str, project: &ProjectRevision, sees_everything: bool) -> Result<Session, String> {
    if project.revision < 1 || project.state.document.input.project.id != id {
        return Err("The server returned a different project or version than expected.".into());
    }
    if sees_everything { Session::from_server(project.state.clone(), project.revision) }
    else { Session::from_server_view(project.state.clone(), project.revision) }
}

fn check_view(id: &str, view: &ScopedProjectRevision) -> Result<(), String> {
    if view.revision < 1 || view.project_view.id != id {
        return Err("The server returned a different project or version than expected.".into());
    }
    Ok(())
}

fn hours_at(session: &Session, id: &str) -> Result<Hours, String> {
    session
.document()
.input
.activities
.iter()
.find(|activity| activity.id == id)
.map(|activity| activity.duration_hours)
.ok_or_else(|| format!("Activity {id} is unavailable in this revision."))
}

impl Remote {
    /// Whether the server gives this person the whole project. If not (costs are hidden from them), its answers leave things
    /// out, and the fingerprint of a Preview, which is of the whole, cannot be worked out again here. The server compares it
    /// when it saves, for everybody.
    fn sees_everything(&self) -> bool { self.access.as_ref().is_none_or(|access| access.sees_everything()) }

    /// The saved full read every shared edit starts from. Refused while large text is deferred (N32), so no edit,
    /// Preview or Commit is ever built on a placeholder.
    fn full(&self) -> Result<&ProjectRevision, String> {
        if self.large_text.pending() {
            return Err(large_text::REFUSAL.into());
        }
        match &self.base {
            ProjectRead::Full(project) => Ok(project),
            ProjectRead::Scoped(_) => Err("The saved project view is read-only.".into()),
        }
    }

    fn prepare(&self, activity: &str, hours: Hours) -> Result<(Draft, Session), String> {
        let mut session = session_for(&self.id, self.full()?, self.sees_everything())?;
        let original_hours = hours_at(&session, activity)?;
        stage_duration(&mut session, activity, hours)?;
        Ok((
            Draft {
                activity_id: activity.into(),
                original_hours,
                hours,
                preview_sha256: None,
            },
            session,
))
    }

    fn install(&mut self, opened: OpenedProject) {
        self.role = opened.role;
        self.base = ProjectRead::Full(Box::new(opened.project));
        self.draft = None;
        self.schedule_preview = None;
        self.network_approval = None;
        self.review = None;
        self.refresh_required = false;
        self.looking = None;
        self.large_text = Default::default();
    }
}

impl App {
    pub(crate) fn start_enterprise_codes(
        &mut self, operation: crate::enterprise_codes_ui::Operation, ctx: &egui::Context,
) -> Result<(), String> {
        let client = self.lan.remote.as_ref().ok_or("No shared project is open.")?.client.clone();
        self.lan.start(ctx, crate::jobs::job!(move { Reply::EnterpriseCodes(crate::jobs::wait!(crate::enterprise_codes_ui::run(&client, operation))) }))
    }

    /// The one pending shared Original Duration edit, as a draft record (None when nothing is staged).
    pub(crate) fn shared_draft_snapshot(&self) -> Option<sam_storage::drafts::SharedDurationDraft> {
        let r = self.lan.remote.as_ref()?;
        let draft = r.draft.as_ref()?;
        let ProjectRead::Full(project) = &r.base else { return None };
        Some(sam_storage::drafts::SharedDurationDraft {
            origin: r.origin.clone(),
            project_id: r.id.clone(),
            base_revision: project.revision,
            activity_id: draft.activity_id.clone(),
            original_minutes: draft.original_hours.minutes(),
            minutes: draft.hours.minutes(),
        })
    }

    /// After a shared project opens: stage a saved unsent edit again when it cannot overwrite
    /// anyone else's change, otherwise set it aside and say so. Nothing is sent to the server.
    pub(crate) fn recover_shared_draft(&mut self) -> Option<String> {
        let (origin, id, head) = {
            let r = self.lan.remote.as_ref()?;
            let ProjectRead::Full(project) = &r.base else { return None };
            (r.origin.clone(), r.id.clone(), project.revision)
        };
        let saved = match sam_storage::drafts::read_shared_duration(&self.workspace_path, &origin, &id) {
            Ok(Some(saved)) => saved,
            Ok(None) => return None,
            Err(error) => return Some(error),
        };
        let current = self.session.as_ref().and_then(|s| hours_at(s, &saved.activity_id).ok());
        let (original, edited) = (Hours::from_minutes(saved.original_minutes), Hours::from_minutes(saved.minutes));
        let plan = sam_lan_client::draft::plan_reconnect(saved.base_revision, original, edited, head, current);
        let text = sam_lan_client::draft::sentence(&plan, &saved.activity_id, original, edited, saved.base_revision);
        use sam_lan_client::draft::Reconnect;
        if matches!(plan, Reconnect::Reapply | Reconnect::ReapplyOnto { .. }) {
            return Some(match self.stage_shared_duration(&saved.activity_id, edited) {
                Ok(_) => text,
                Err(error) => format!("Your unsent edit of {} was not applied: {error}", saved.activity_id),
            });
        }
        let path = sam_storage::drafts::shared_path(&self.workspace_path, &origin, &id);
        Some(match crate::draft_recovery::set_aside(&path) {
            Ok(kept) => format!("{text} The saved edit was kept at {}.", kept.display()),
            Err(error) => format!("{text} {error}"),
        })
    }
}

impl Lan {
    pub(crate) fn active(&self) -> bool {
        self.remote.is_some() || self.group_active()
    }
    /// What the open shared project's profile holds for this account (ADM-PRIVILEGES-2); None when no shared
    /// project is open or the server did not say, which gates nothing (the server still refuses and redacts).
    pub(crate) fn access(&self) -> Option<&sam_commands::privilege_templates::ReaderAccess> {
        self.remote.as_ref().and_then(|r| r.access.as_ref())
    }
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub(crate) fn has_review(&self) -> bool {
        self.remote
.as_ref()
.is_some_and(|r| r.review.is_some() && r.draft.is_some())
    }
    pub(crate) fn close(&mut self) {
        self.remote = None;
        self.group = None;
        self.queued_change = None;
        self.queued_commit = None;
        self.queued_follow = None;
        self.queued_schedule = false;
        self.pending_follow = None;
        self.queued_issue = None;
        self.queued_issue_commit = None;
        self.issue_approval = None;
        self.queued_risk = None;
        self.queued_risk_commit = None;
        self.risk_approval = None;
        self.queued_top_down = None;
        self.queued_top_down_commit = None;
        self.top_down_approval = None;
        self.queued_resource = None;
        self.queued_resource_commit = None;
        self.resource_approval = None;
        self.queued_finance = None;
        self.queued_finance_commit = None;
        self.finance_approval = None;
        self.queued_summary = None;
        self.queued_summary_commit = None;
        self.summary_ready = None;
        self.queued_threshold = None;
        self.queued_threshold_commit = None;
        self.threshold_approval = None;
        self.queued_project_record = None;
        self.queued_project_record_commit = None;
        self.project_record_approval = None;
        self.queued_project_rename = None;
        self.queued_project_rename_commit = None;
        self.project_rename_approval = None;
        self.queued_wbs = None;
        self.queued_wbs_commit = None;
        self.wbs_approval = None;
        self.queued_codes = None;
        self.queued_codes_commit = None;
        self.codes_approval = None;
        self.queued_structure_codes = None;
        self.queued_structure_codes_commit = None;
        self.structure_codes_approval = None;
        self.queued_udfs = None;
        self.queued_udfs_commit = None;
        self.udfs_approval = None;
        self.queued_calendars = None;
        self.queued_calendars_commit = None;
        self.calendars_approval = None;
    }
    pub(crate) fn dirty(&self) -> bool {
        self.remote.as_ref().is_some_and(|r| r.draft.is_some() || r.schedule_preview.is_some()) || self.group_dirty()
    }
    pub(crate) fn can_edit(&self) -> bool {
        !self.busy()
            && self.remote.as_ref().is_some_and(|r| {
                matches!(r.base, ProjectRead::Full(_)) && r.role == Some(Role::Editor)
                    && !r.refresh_required && r.looking.is_none() && r.review.is_none() && !r.large_text.pending()
            })
    }
    /// The client, the project ID and whether the account holds the Editor role, for the Discussion tab and the Owner and
    /// Unread Comments cells. None in a standalone workspace and in a project group.
    pub(crate) fn discussion_target(&self) -> Option<(Client, String, bool)> {
        if self.group_active() { return None; }
        let remote = self.remote.as_ref()?;
        Some((remote.client.clone(), remote.id.clone(), remote.role == Some(Role::Editor)))
    }
    /// The saved version this window holds of the open shared project.
    /// The older version that is looked at, in words.
    pub(crate) fn looking_at(&self) -> Option<&str> { self.remote.as_ref()?.looking.as_ref().map(|looking| looking.said.as_str()) }
    pub(crate) fn live_revision(&self) -> Option<i64> { self.remote.as_ref().map(|remote| remote.base.revision()) }
    /// This window's version of the project as the server gave it, to make the others' changes on (sam_commands::live_steps); None
    /// where something is hidden or not read yet, and in the browser's one thread, where a large project would stand still.
    pub(crate) fn steps_base(&self) -> Option<OpenedVisibleProject> {
        let r = self.remote.as_ref().filter(|r| r.sees_everything() && !r.large_text.pending() && !r.refresh_required)?;
        let ProjectRead::Full(project) = &r.base else { return None };
        if cfg!(target_arch = "wasm32") && project.state.document.input.activities.len() > 2_000 { return None; }
        Some(OpenedVisibleProject { read: ProjectRead::Full(project.clone()), role: r.role, baseline_match: r.baseline_match, access: r.access.clone(), large_text: None })
    }
    /// Whether `access`, what the server says this person may do and see here now, is not what the project was read with.
    pub(crate) fn access_changed(&self, access: &str) -> bool {
        let now = sam_commands::privilege_templates::ReaderAccess::from_headers(access, None).map(|a| a.header_values().0);
        now.is_some() && now != self.access().map(|a| a.header_values().0)
    }
    /// An activity change that has not been sent yet. It is a command, so it can wait for a newer version and follow it.
    pub(crate) fn waiting(&self) -> bool { self.queued_change.is_some() }
    /// Nothing of this person's is on its way to the server or waiting for their answer (live_ui.rs), but for a `waiting` change.
    pub(crate) fn idle(&self) -> bool {
        let staged = self.queued_commit.is_some() || self.pending_follow.is_some()
            || self.queued_issue.is_some() || self.queued_issue_commit.is_some() || self.queued_risk.is_some() || self.queued_risk_commit.is_some()
            || self.queued_top_down.is_some() || self.queued_top_down_commit.is_some() || self.queued_resource.is_some() || self.queued_resource_commit.is_some()
            || self.queued_finance.is_some() || self.queued_finance_commit.is_some() || self.queued_summary.is_some() || self.queued_summary_commit.is_some()
            || self.queued_threshold.is_some() || self.queued_threshold_commit.is_some() || self.queued_project_record.is_some()
            || self.queued_project_record_commit.is_some() || self.queued_project_rename.is_some() || self.queued_project_rename_commit.is_some()
            || self.queued_wbs.is_some() || self.queued_wbs_commit.is_some() || self.queued_codes.is_some() || self.queued_codes_commit.is_some()
            || self.queued_structure_codes.is_some() || self.queued_structure_codes_commit.is_some() || self.queued_udfs.is_some()
            || self.queued_udfs_commit.is_some() || self.queued_calendars.is_some() || self.queued_calendars_commit.is_some();
        !staged && !self.busy() && !self.dirty() && !self.group_active()
            && self.remote.as_ref().is_some_and(|r| r.review.is_none() && r.network_approval.is_none() && !r.large_text.pending())
    }
    pub(crate) fn project_checker_client(&self) -> Option<Client> {
        self.remote.as_ref().map(|remote| remote.client.clone())
    }

    pub(crate) fn project_view(&self) -> Option<&ScopedProjectRevision> {
        match &self.remote.as_ref()?.base {
            ProjectRead::Scoped(view) => Some(view),
            ProjectRead::Full(_) => None,
        }
    }
    /// Keep the server Preview a reviewed commit may need to merge.
    pub(crate) fn keep_merge_base(&mut self, revision: i64, state: &sam_domain::workspace::ProjectState) {
        if let Some(remote) = self.remote.as_mut() {
            remote.merge_base = Some((revision, Box::new(state.clone())));
        }
    }

    pub(crate) fn target(&self) -> (String, String) {
        if let Some(target) = self.group_target() { return target; }
        self.remote
.as_ref()
.map(|r| (r.origin.clone(), r.id.clone()))
.unwrap_or_default()
    }
    pub(crate) fn role_limit_source(&self) -> Result<Option<sam_domain::user_preferences::RoleLimitSource>, String> {
        self.remote.as_ref().map(|remote| remote.role_limit_source
.ok_or_else(|| "Role limit preferences are unavailable. Reload User Preferences.".to_owned())).transpose()
    }

    pub(crate) fn set_role_limit_source(&mut self, source: sam_domain::user_preferences::RoleLimitSource) {
        if let Some(remote) = &mut self.remote {
            remote.role_limit_source = Some(source);
        }
    }
    /// The saved revision of the open shared project as a Session, which is what `lan export-*` writes from
    /// (File > Export formats, X-a reference case); the reason in plain words when no full shared project is open.
    pub(crate) fn saved_session(&self) -> Result<Session, String> {
        if self.group_active() {
            return Err("Export one project at a time: close the project group and open one shared project.".into());
        }
        let r = self.remote.as_ref().ok_or("No shared project is open.")?;
        if r.large_text.pending() {
            return Err(large_text::REFUSAL.into());
        }
        if let Some(looking) = &r.looking { return session_for(&r.id, &looking.project, r.sees_everything()); }
        match &r.base {
            ProjectRead::Full(project) => session_for(&r.id, project, r.sees_everything()),
            ProjectRead::Scoped(_) => Err("This shared project is open as a read-only view of part of it. Exports need the whole project, so ask for full access.".into()),
        }
    }
    pub(crate) fn cpp_client(&self) -> Result<(&Client, &str), String> {
        if self.group_active() {
            return Err("Open a single shared project for CPP export.".into());
        }
        self.remote.as_ref().map(|r| (&r.client, r.id.as_str())).ok_or("No shared project is open.".into())
    }
    pub(crate) fn description(&self) -> Option<String> {
        if self.group_active() {
            return Some(self.group_description());
        }
        let remote = self.remote.as_ref()?;
        let project = match &remote.base {
            ProjectRead::Full(project) => project,
            ProjectRead::Scoped(view) => return Some(format!(
                "Shared · Read-only · Saved version {}", view.revision
)),
        };
        let access = match remote.role {
            Some(Role::Editor) => "Editor",
            Some(Role::Viewer) => "Read-only",
            None => "Role unavailable · Read-only",
        };
        let hidden = remote.access.as_ref().and_then(|a| a.short_notice()).map(|n| format!(" · {n}")).unwrap_or_default();
        if let Some(looking) = &remote.looking { return Some(format!("Shared · Read-only · Saved version {}{hidden}", looking.project.revision)); }
        Some(format!("Shared · {access} · Saved version {}{hidden}", project.revision))
    }

    pub(crate) fn show_project_view(&self, ui: &mut egui::Ui) -> bool {
        let Some(view) = self.project_view() else { return false };
        let project = &view.project_view;
        crate::theme::heading(ui, format!("{} · {}", project.id, project.name));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Read-only project view"));
            crate::kit::rule(ui);
            ui.label(trs(format!("Data Date {}", crate::gantt::display_date_time(&project.data_date, false))));
            crate::kit::rule(ui);
            ui.label(match project.schedule {
                SavedSchedule::Current => tr("Scheduled"),
                SavedSchedule::PriorOptions => tr("Last schedule · Options changed"),
                SavedSchedule::Unscheduled => tr("Not scheduled"),
            });
        });
        if let Some(retained) = &project.retained_activity_text {
            ui.collapsing(tr("User Defined Fields"), |ui| {
                ui.label(tr("Activity Text fields from the source file · Read only"));
                match retained {
                    ScopedActivityText::Available(fields) => crate::activity_udf_ui::show_retained_fields(ui, fields),
                    ScopedActivityText::Unavailable => {
                        ui.label(tr("Activity Text fields from the source file are unavailable."));
                    }
                }
            });
        }
        crate::kit::rule(ui);
        if project.activities.is_empty() {
            ui.label(tr("No activities"));
            return true;
        }
        let headings = ["Activity ID", "Activity Name", "WBS", "Status", "Original Duration",
                        "Early Start", "Early Finish", "Total Float", "Has External Relationships"];
        let widths = [100., 210., 115., 98., 112., 127., 127., 80., 180.];
        let height = ui.text_style_height(&egui::TextStyle::Body) + 7.;
        egui::ScrollArea::both().id_salt("shared-activity-view").show_rows(
            ui, height, project.activities.len() + 1, |ui, indexes| {
                for index in indexes {
                    crate::kit::row(ui, |ui| {
                        if index == 0 {
                            for (heading, width) in headings.into_iter().zip(widths) {
                                crate::theme::left_cell(ui, [width, height], egui::Label::new(egui::RichText::new(told(heading)).family(crate::theme::semibold_family())));
                            }
                        } else {
                            let activity = &project.activities[index - 1];
                            let status = crate::theme::display_value(&activity.status);
                            let duration = crate::rate_display::duration(activity.original_duration_hours);
                            let values = [activity.id.as_str(), &activity.name, &activity.wbs, &status, &duration,
                                activity.early_start.as_deref().unwrap_or("—"), activity.early_finish.as_deref().unwrap_or("—"),
                                activity.total_float_hours.as_deref().unwrap_or("—"),
                                activity.has_external_relationships.map_or("—", sam_commands::external_report::external_relationship_label)];
                            for (value, width) in values.into_iter().zip(widths) {
                                ui.add_sized([width, height], egui::Label::new(value).truncate());
                            }
                        }
                    });
                }
            },
);
        true
    }
    /// One shared workspace request at a time, written with `crate::jobs::job!` (a thread on the desktop, a task in the
    /// browser).
    #[cfg(not(target_arch = "wasm32"))]
    fn start(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce() -> Reply + Send + 'static,
) -> Result<(), String> {
        if self.busy() {
            return Err("A shared workspace request is still running.".into());
        }
        let rx = crate::jobs::spawn("sam-lan", ctx, job)
.map_err(|error| format!("Could not start the shared workspace request: {error}"))?;
        self.job = Some(rx);
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    fn start(
        &mut self,
        ctx: &egui::Context,
        job: impl std::future::Future<Output = Reply> + 'static,
) -> Result<(), String> {
        if self.busy() {
            return Err("A shared workspace request is still running.".into());
        }
        let rx = crate::jobs::spawn("sam-lan", ctx, job)
.map_err(|error| format!("Could not start the shared workspace request: {error}"))?;
        self.job = Some(rx);
        Ok(())
    }
}

impl App {
    pub(crate) fn start_shared_eps(
        &mut self, origin: String, operation: crate::eps_ui::Operation, ctx: &egui::Context,
) -> Result<(), String> {
        use crate::eps_ui::{Operation, Response};
        self.lan.start(ctx, crate::jobs::job!(move { Reply::SharedEps(match Client::from_env(&origin) {
            Ok(client) => match operation {
                Operation::Discover => Response::Namespaces(crate::jobs::wait!(client.eps_namespaces())),
                Operation::Open(namespace) => Response::Open(crate::jobs::wait!(client.managed_eps(&namespace))),
                Operation::Preview(namespace, request) => Response::Preview(crate::jobs::wait!(client.preview_eps(&namespace, &request))),
                Operation::Save(namespace, approval) => Response::Save(crate::jobs::wait!(client.commit_eps(&namespace, &approval))),
            },
            Err(error) => Response::ConnectionError(error),
        }) }))
    }

    /// One reviewed operation of the Global and EPS Activity Codes dialog (CODES-DICT-2).
    pub(crate) fn start_company_codes(
        &mut self, origin: String, operation: crate::company_codes_ui::Operation, ctx: &egui::Context,
) -> Result<(), String> {
        self.lan.start(ctx, crate::jobs::job!(move { Reply::CompanyCodes(match Client::from_env(&origin) {
            Ok(client) => crate::jobs::wait!(crate::company_codes_ui::run(&client, operation)),
            Err(error) => crate::company_codes_ui::Response::ConnectionError(error),
        }) }))
    }

    /// Where the open project's records live (design\0.4\SHARED-SERVER.md): Schedule Health's deliberate marks, the
    /// recorded submissions and pack settings, saved Time Impact Analyses. A shared project's are the server's, for the
    /// whole team; otherwise they are rows in this computer's workspace database.
    pub(crate) fn record_store(&self) -> Result<sam_commands::shared_records::RecordStore, String> {
        if self.lan.active() {
            let (origin, project) = self.lan.target();
            #[cfg(not(target_arch = "wasm32"))]
            return Ok(Client::from_env(&origin)?.record_store(&project));
            // web: the records of the open project, from the copy loaded with it
            #[cfg(target_arch = "wasm32")]
            {
                let _ = (&origin, &project);
                return match &self.lan.remote {
                    Some(remote) => Ok(sam_commands::shared_records::RecordStore::shared(std::sync::Arc::new(remote.records.clone()))),
                    None => Err("Shared records are not available on a shared project group in the browser. Open one project.".into()),
                };
            }
        } else {
            Ok(sam_commands::shared_records::RecordStore::local(&self.workspace_path))
        }
    }

    pub(crate) fn start_shared_catalog(&mut self, origin: String, ctx: &egui::Context) -> Result<String, String> {
        self.lan.start(ctx, crate::jobs::job!(move {
            let result = match Client::from_env(&origin) {
                Ok(client) => crate::sign_in_ui::server_reply(&origin, crate::jobs::wait!(client.project_catalog())),
                Err(error) => Err(error),
            }
.and_then(crate::shared_catalog::flatten);
            Reply::Catalog { origin, result }
        }))?;
        Ok("Reading shared projects…".into())
    }

    fn open_checkpoint(&self) -> Result<Checkpoint, String> {
        self.session.iter().chain(self.open_projects.other.values())
.map(|session| {
                let bytes =
                    serde_json::to_vec(session.state()).map_err(|error| error.to_string())?;
                Ok((session.revision(), sam_domain::sha256(&bytes)))
            })
.collect()
    }

    fn check_open_checkpoint(&self, original: Checkpoint) -> Result<(), String> {
        if self.open_checkpoint()? != original || self.dialog.is_some()
            || self.issue_draft_changed() || self.step_draft.has_changes()
            || self.notebook_draft.has_changes()
        {
            return Err("The current project changed while opening the shared workspace. Its edits are still here.".into());
        }
        Ok(())
    }

    pub(crate) fn start_shared_open(
        &mut self,
        origin: String,
        id: String,
        ctx: &egui::Context,
) -> Result<(), String> {
        if id.is_empty() {
            return Err("Enter the shared project ID.".into());
        }
        let original = self.open_checkpoint()?;
        self.lan.start(ctx, crate::jobs::job!(move { Reply::Open {
            original,
            result: crate::jobs::attempt!({
                let client = Client::from_env(&origin)?;
                // N32/N33: the server defers large text only when this account's preference asks for it.
                let opened = crate::sign_in_ui::server_reply(&origin, crate::jobs::wait!(client.open_visible_deferred(&id)))?;
                let session = match &opened.read {
                    ProjectRead::Full(project) => Some(session_for(&id, project, opened.access.as_ref().is_none_or(|access| access.sees_everything()))?),
                    ProjectRead::Scoped(view) => { check_view(&id, view)?; None }
                };
                // Browser: every record of the project comes back with the open (a failed read is kept and said on use).
                #[cfg(target_arch = "wasm32")]
                let records = sam_lan_client::records_cache::BrowserRecords::new(
                    client.clone(), &id, "you", crate::jobs::wait!(client.load_records(&id)),
);
                let preferences = crate::jobs::wait!(client.account_get::<sam_domain::user_preferences::Preferences>("/api/v1/me/preferences")).ok();
                let periods = crate::jobs::wait!(client.account_get::<sam_domain::admin_preferences::Preferences>("/api/v1/preferences")).ok().map(|a| a.settings.time_periods);
                let remote = Remote {
                    #[cfg(target_arch = "wasm32")]
                    records,
                    large_text: large_text::LargeText::new(opened.large_text),
                    role_limit_source: preferences.as_ref().map(|preferences| preferences.settings.role_limit_source),
                    display: preferences.zip(periods).map(|(preferences, periods)| (preferences.settings, periods)),
                    origin,
                    id,
                    client,
                    role: opened.role,
                    baseline_match: opened.baseline_match,
                    access: opened.access,
                    base: opened.read,
                    draft: None,
                    schedule_preview: None,
                    network_approval: None,
                    merge_base: None,
                    review: None,
                    refresh_required: false,
                    looking: None,
                };
                Ok((remote, session))
            }),
        } }))?;
        self.report(Ok("Opening shared project…".into()));
        Ok(())
    }

    pub(crate) fn start_shared_refresh(&mut self, ctx: &egui::Context) -> Result<(), String> {
        if self.lan.group_active() { return self.start_group_refresh(ctx); }
        let r = self
.lan
.remote
.as_ref()
.ok_or("No shared project is open.")?;
        let (client, id) = (r.client.clone(), r.id.clone());
        // Browser: the records are read again after any change still being sent.
        #[cfg(target_arch = "wasm32")]
        r.records.reload();
        self.lan
.start(ctx, crate::jobs::job!(move { Reply::Refresh(crate::jobs::wait!(client.open_visible(&id))) }))?;
        self.report(Ok("Reading the current shared version…".into()));
        Ok(())
    }

    /// Opens version `revision` in the place of the project as it is now, to look at. `said` names it.
    pub(crate) fn look_at_version(&mut self, revision: i64, said: String, ctx: &egui::Context) {
        let started = (|| {
            if self.lan.dirty() || self.lan.has_queued_change() { return Err("Save your own changes first.".to_owned()); }
            self.require_modal_drafts_saved()?;
            let r = self.lan.remote.as_ref().ok_or("No shared project is open.")?;
            let (client, id) = (r.client.clone(), r.id.clone());
            self.lan.start(ctx, crate::jobs::job!(move { Reply::Looked(Box::new((said, crate::jobs::wait!(client.revision_state(&id, revision))))) }))
        })();
        self.report(started.map(|()| "Opening the older version\u{2026}".into()));
    }

    fn handle_looked(&mut self, (said, result): (String, Result<ProjectRevision, RequestError>)) -> Result<String, String> {
        let project = result.map_err(|error| if matches!(error.status, Some(404 | 405)) {
            "This server is older than your SAM and cannot open older versions yet.".to_owned()
        } else { error.plain().to_owned() })?;
        let r = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let session = session_for(&r.id, &project, r.sees_everything())?;
        r.looking = Some(Looking { project: Box::new(project), said });
        self.show_saved_version(Some(session));
        Ok("An older version is open to look at. Nothing in it can be changed.".into())
    }

    /// The line over the window while an older version is looked at, with the way back.
    pub(crate) fn looking_line(&mut self, ui: &mut egui::Ui) {
        let Some(said) = self.lan.looking_at().map(str::to_owned) else { return };
        let busy = self.lan.busy();
        ui.add_space(crate::layout::SP_XS);
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(!busy, crate::kit::cmd("Back to the Latest Version")).clicked() {
                let ctx = ui.ctx().clone();
                self.request(crate::app::Action::Refresh, &ctx);
            }
            crate::theme::strong(ui, said);
            ui.label(tr("You can look at it, print it and export it. Nothing in it can be changed."));
        });
        ui.add_space(crate::layout::SP_XS);
    }

    pub(crate) fn shared_activity_dialog(&mut self) {
        if !self.lan.can_edit() {
            self.report(Err(
                "Shared editing is not available. Refresh to check access."
.into(),
));
            return;
        }
        let Some(session) = &self.session else { return };
        match hours_at(session, &self.selected) {
            Ok(hours) => self.open_dialog(crate::dialogs::Dialog::SharedDuration {
                id: self.selected.clone(),
                hours: crate::compat_fields::DurationEdit::hours(hours, None),
            }),
            Err(error) => self.report(Err(error)),
        }
    }

    pub(crate) fn stage_shared_duration(&mut self, id: &str, hours: Hours) -> Result<String, String> {
        if !self.lan.can_edit() {
            return Err(
                "Shared editing is not available. Refresh to check access."
.into(),
);
        }
        let r = self
.lan
.remote
.as_mut()
.ok_or("No shared project is open.")?;
        if r.draft
.as_ref()
.is_some_and(|draft| draft.activity_id != id)
        {
            return Err(
                "Commit or discard the pending activity edit before changing another activity."
.into(),
);
        }
        let (draft, session) = r.prepare(id, hours)?;
        r.draft = (draft.original_hours != draft.hours).then_some(draft);
        r.schedule_preview = None;
        self.session = Some(session);
        self.refresh_rows();
        Ok(if self.lan.dirty() {
            "Duration changed. F9 previews the schedule.".into()
        } else {
            "No duration change is pending.".into()
        })
    }

    #[cfg(test)]
    pub(crate) fn preview_shared_schedule(&mut self, ctx: &egui::Context, date: Option<&str>) -> Result<String, String> {
        self.preview_shared_schedule_options(ctx, date, None)
    }

    pub(crate) fn preview_shared_schedule_options(
        &mut self, ctx: &egui::Context, date: Option<&str>, options: Option<&sam_domain::schedule::ScheduleSettings>,
) -> Result<String, String> {
        if !self.lan.can_edit() {
            return Err("Refresh and review the current shared version before scheduling.".into());
        }
        let r = self
.lan
.remote
.as_mut()
.ok_or("No shared project is open.")?;
        r.schedule_preview = None;
        if let Some(draft) = &mut r.draft {
            draft.preview_sha256 = None;
        }
        let mut session = session_for(&r.id, r.full()?, r.sees_everything())?;
        let options = match options {
            Some(settings) if serde_json::to_value(settings).map_err(|e| e.to_string())?
                != serde_json::to_value(&session.document().settings).map_err(|e| e.to_string())? => Some(settings),
            _ => None,
        };
        let data_date = date.filter(|date| *date != session.document().input.project.data_date);
        if options.is_some() || data_date.is_some() || r.draft.is_none() || !session.document().interproject_relationships.is_empty() {
            let request = ScheduleRequest {
                expected_revision: session.revision(),
                edit: r.draft.as_ref().map(|draft| DurationEdit {
                    activity_id: draft.activity_id.clone(),
                    duration_hours: draft.hours,
                }),
                data_date: data_date.map(str::to_owned),
                options: options.cloned(),
            };
            if let Some(settings) = &request.options {
                session.stage_schedule_options(settings.clone())?;
            }
            if let Some(edit) = &request.edit {
                stage_duration(&mut session, &edit.activity_id, edit.duration_hours)?;
            }
            let (client, id) = (r.client.clone(), r.id.clone());
            self.session = Some(session);
            self.refresh_rows();
            self.lan.start(ctx, crate::jobs::job!(move { Reply::SchedulePreview { result: crate::jobs::wait!(client.preview_schedule(&id, &request)), request } }))?;
            return Ok("Reading the shared schedule preview…".into());
        }
        let draft = r
.draft
.as_mut()
.ok_or("Edit an activity duration before scheduling the shared project.")?;
        stage_duration(&mut session, &draft.activity_id, draft.hours)?;
        session.schedule()?;
        draft.preview_sha256 = Some(preview_identity([(session.revision(), session.state())])?);
        self.session = Some(session);
        self.refresh_rows();
        Ok("Schedule preview ready. F10 commits the edit and schedule together.".into())
    }

    pub(crate) fn start_shared_commit(&mut self, ctx: &egui::Context) -> Result<String, String> {
        if self.lan.group_active() { return self.start_group_commit(ctx); }
        if !self.lan.can_edit() {
            return Err("Refresh and review the current shared version before committing.".into());
        }
        let r = self
.lan
.remote
.as_ref()
.ok_or("No shared project is open.")?;
        if let Some(approval) = &r.schedule_preview {
            let (client, id, approval) = (r.client.clone(), r.id.clone(), approval.clone());
            self.lan.start(ctx, crate::jobs::job!(move { Reply::Commit(crate::jobs::wait!(client.commit_schedule(&id, &approval))) }))?;
            return Ok("Committing the shared schedule…".into());
        }
        let draft = r.draft.as_ref().ok_or("No shared edit to commit.")?;
        let preview_sha256 = draft.preview_sha256.clone()
.ok_or("Run Schedule (F9) before committing the activity edit.")?;
        let request = EditScheduleRequest {
            expected_revision: r.full()?.revision,
            activity_id: draft.activity_id.clone(),
            duration_hours: draft.hours,
        };
        let (client, id) = (r.client.clone(), r.id.clone());
        self.lan.start(ctx, crate::jobs::job!(move {
            Reply::Commit(crate::jobs::wait!(client.commit_edit(&id, &request, &preview_sha256)))
        }))?;
        Ok("Committing the shared schedule…".into())
    }

    pub(crate) fn discard_shared_duration(&mut self) -> Result<(), String> {
        if self.lan.group_active() { return self.discard_group_preview(); }
        let Some(r) = self.lan.remote.as_mut() else {
            return Ok(());
        };
        if let ProjectRead::Full(project) = &r.base {
            self.session = Some(session_for(&r.id, project, r.sees_everything())?);
        }
        r.draft = None;
        r.schedule_preview = None;
        self.refresh_rows();
        Ok(())
    }

    fn show_shared_project(&mut self, session: Option<Session>, keep_activity: bool) {
        self.open_projects = Default::default();
        let selected = keep_activity.then(|| self.selected.clone()).filter(|id| {
            session.as_ref().is_some_and(|session| session.document()
.input
.activities
.iter()
.any(|activity| activity.id == *id))
        });
        self.selected_project = self.lan.remote.as_ref().map(|r| r.id.clone()).unwrap_or_default();
        self.session = session;
        self.selected.clear();
        self.selected_activities.clear();
        self.selection_anchor.clear();
        self.selected_wbs = self.project_root();
        self.quick_find.clear();
        self.collapsed_activity_project.clear();
        self.collapsed_activity_groups.clear();
        self.schedule_view = Default::default();
        self.layout_preview = None;
        self.step_draft = Default::default();
        self.notebook_draft = Default::default();
        self.view = View::Activities;
        self.detail =
            crate::menus::detail_index(crate::menus::Pane::Activities, crate::menus::Body::General);
        if let Some(id) = selected {
            self.select_activity(id);
        }
        self.refresh_rows();
        let _ = self.refresh_projects();
    }

    /// Puts a newer version another person saved in the place of this one, and leaves this person where they are: the same
    /// page, selection, open groups and scroll position (live_ui.rs calls it only while nothing here is under way).
    pub(crate) fn accept_live_version(&mut self, opened: OpenedVisibleProject) -> Result<(), String> {
        let r = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        (r.baseline_match, r.access) = (opened.baseline_match, opened.access);
        let session = match opened.read {
            ProjectRead::Full(project) => {
                let session = session_for(&r.id, &project, r.sees_everything())?;
                r.install(OpenedProject { project: *project, role: opened.role });
                Some(session)
            }
            ProjectRead::Scoped(view) => {
                check_view(&r.id, &view)?;
                r.base = ProjectRead::Scoped(view);
                r.role = opened.role;
                r.large_text = Default::default();
                r.refresh_required = false;
                None
            }
        };
        // Browser: the shared records may have changed too.
        #[cfg(target_arch = "wasm32")]
        r.records.reload();
        // A change of this person's that waited for this version keeps only what they changed; the rest is as it is now.
        if let (Some(changes), Some(old), Some(new)) = (self.lan.queued_change.take(), self.session.as_ref(), session.as_ref()) {
            self.lan.queued_change = Some(changes.into_iter().map(|change| change.onto(old.document(), new.document())).collect());
        }
        self.show_saved_version(session);
        Ok(())
    }

    /// Shows another saved version of the open shared project and leaves this person where they are.
    pub(crate) fn show_saved_version(&mut self, session: Option<Session>) {
        let there = |id: &String| session.as_ref().is_some_and(|s| s.document().input.activities.iter().any(|a| a.id == *id));
        if !there(&self.selected) { self.selected.clear(); }
        self.selected_activities.retain(there);
        if !there(&self.selection_anchor) { self.selection_anchor.clear(); }
        self.session = session;
        self.schedule_view = Default::default();
        self.step_draft = Default::default();
        self.notebook_draft = Default::default();
        self.refresh_rows();
        let _ = self.refresh_projects();
    }

    fn close_denied_project(&mut self) {
        self.lan.close();
        self.dialog = None;
        self.pending = None;
        self.show_shared_project(None, false);
        self.view = View::Projects;
    }

    pub(crate) fn poll_shared(&mut self, ctx: &egui::Context) {
        // Browser: a record change the server refused or did not answer is said here, on the next frame.
        #[cfg(target_arch = "wasm32")]
        if let Some(notice) = self.lan.remote.as_ref().and_then(|remote| remote.records.take_notice()) {
            self.report(Err(notice));
        }
        let Some(job) = &self.lan.job else {
            return;
        };
        let reply = match job.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.lan.job = None;
                if let Some(crate::dialogs::Dialog::SharedEps(draft)) = &mut self.dialog {
                    draft.reset_directory();
                    let message = "The shared EPS request stopped. Reopen the directory before retrying.".to_owned();
                    self.dialog_error = Some(message.clone());
                    self.report(Err(message));
                    return;
                }
                if let Some(crate::dialogs::Dialog::CompanyCodes(_)) = &self.dialog {
                    let message = "The company activity codes request stopped. Reopen the dictionary before retrying.".to_owned();
                    self.dialog_error = Some(message.clone());
                    self.report(Err(message));
                    return;
                }
                self.pending = None;
                if let Some(r) = self.lan.remote.as_mut() {
                    r.refresh_required = true;
                }
                self.lan.invalidate_group_preview();
                self.report(Err(
                    "The shared request stopped. Refresh before retrying.".into()
));
                return;
            }
        };
        self.lan.job = None;
        let result = match reply {
            Reply::SharedEps(response) => {
                let Some(crate::dialogs::Dialog::SharedEps(draft)) = &mut self.dialog else {
                    if let crate::eps_ui::Response::Save(result) = response {
                        self.report(result.map(|saved| format!("Shared EPS directory saved."))
.map_err(|error| error.to_string()));
                    }
                    return;
                };
                let result = draft.receive(response);
                self.dialog_error = result.as_ref().err().cloned();
                result
            }
            Reply::CompanyCodes(response) => {
                let Some(crate::dialogs::Dialog::CompanyCodes(draft)) = &mut self.dialog else {
                    if let crate::company_codes_ui::Response::Save(result) = response {
                        self.report(result.map(|_| "Company activity codes saved.".to_owned()).map_err(|error| error.to_string()));
                    }
                    return;
                };
                let result = draft.receive(response);
                self.dialog_error = result.as_ref().err().cloned();
                result
            }
            Reply::EnterpriseCodes(response) => {
                let Some(crate::dialogs::Dialog::EnterpriseCodes { manager }) = &mut self.dialog else { return };
                let result = manager.receive(response);
                self.dialog_error = result.as_ref().err().cloned();
                result
            }
            Reply::Catalog { origin, result } => {
                let Some(crate::dialogs::Dialog::OpenShared { origin: current, picker, .. }) = &mut self.dialog else { return };
                if current.trim() != origin { return; }
                self.dialog_error = result.as_ref().err().cloned();
                result.map(|rows| {
                    picker.load(rows);
                    "Shared project catalog loaded.".into()
                })
            }
            Reply::Open { original, result } => result.and_then(|(remote, session)| {
                self.check_open_checkpoint(original)?;
                self.lan.group = None;
                // The account's own display choices apply from the first screen (User Preferences > Close changes nothing).
                if let Some((settings, periods)) = &remote.display { crate::rate_display::set_display(settings, periods); }
                // The Welcome window offers it the next time; one opened with a link and no sign-in is nobody's own.
                #[cfg(not(target_arch = "wasm32"))]
                if self.visited.is_none() {
                    let name = session.as_ref().map(|s| s.document().name.trim().to_owned()).filter(|name| !name.is_empty()).unwrap_or_else(|| remote.id.clone());
                    self.last_shared = Some(crate::recent_projects::LastShared { origin: remote.origin.clone(), id: remote.id.clone(), name });
                    crate::recent_projects::opened(self.last_shared.as_ref());
                }
                self.lan.remote = Some(remote);
                self.show_shared_project(session, false);
                Ok(match self.recover_shared_draft() {
                    Some(note) => format!("Shared project opened. {note}"),
                    None => "Shared project opened.".into(),
                })
            }),
            Reply::Looked(reply) => self.handle_looked(*reply),
            Reply::Refresh(result) => self.handle_shared_refresh(result),
            Reply::Undo(reply) => self.handle_undo(*reply),
            Reply::SchedulePreview { request, result } => {
                let seen = self.handle_shared_schedule_preview(request, result);
                // A live project is scheduled for everybody at once (lan/live_edits.rs).
                if seen.is_ok() && self.saves_at_once() { self.start_shared_commit(ctx) } else { seen }
            }
            Reply::Commit(result) => self.handle_shared_commit(result, ctx),
            Reply::NetworkPreview(reply) => self.handle_network_preview(*reply),
            Reply::NetworkCommit(reply) => self.handle_network_commit(*reply, ctx),
            Reply::NetworkNow(reply) => self.handle_network_now(*reply, ctx),
            Reply::IssuePreview(reply) => self.handle_issue_preview(*reply),
            Reply::IssueCommit(reply) => self.handle_issue_commit(*reply, ctx),
            Reply::RiskPreview(reply) => self.handle_risk_preview(*reply),
            Reply::RiskCommit(reply) => self.handle_risk_commit(*reply, ctx),
            Reply::TopDownPreview(reply) => self.handle_top_down_preview(*reply),
            Reply::TopDownCommit(reply) => self.handle_top_down_commit(*reply, ctx),
            Reply::ResourcePreview(reply) => self.handle_resource_preview(*reply),
            Reply::ResourceCommit(reply) => self.handle_resource_commit(*reply, ctx),
            Reply::FinancePreview(reply) => self.handle_finance_preview(*reply),
            Reply::FinanceCommit(reply) => self.handle_finance_commit(*reply, ctx),
            Reply::SummaryPreview(reply) => self.handle_summary_preview(*reply),
            Reply::SummaryCommit(reply) => self.handle_summary_commit(*reply, ctx),
            Reply::ThresholdPreview(reply) => self.handle_threshold_preview(*reply),
            Reply::ThresholdCommit(reply) => self.handle_threshold_commit(*reply, ctx),
            Reply::ProjectRecordPreview(reply) => self.handle_project_record_preview(*reply),
            Reply::ProjectRecordCommit(reply) => self.handle_project_record_commit(*reply, ctx),
            Reply::ProjectRenamePreview(reply) => self.handle_project_rename_preview(*reply),
            Reply::ProjectRenameCommit(reply) => self.handle_project_rename_commit(*reply, ctx),
            Reply::WbsPreview(reply) => self.handle_wbs_preview(*reply),
            Reply::WbsCommit(reply) => self.handle_wbs_commit(*reply, ctx),
            Reply::CodesPreview(reply) => self.handle_codes_preview(*reply),
            Reply::CodesCommit(reply) => self.handle_codes_commit(*reply, ctx),
            Reply::StructureCodesPreview(reply) => self.handle_structure_codes_preview(*reply),
            Reply::StructureCodesCommit(reply) => self.handle_structure_codes_commit(*reply, ctx),
            Reply::UdfsPreview(reply) => self.handle_udfs_preview(*reply),
            Reply::UdfsCommit(reply) => self.handle_udfs_commit(*reply, ctx),
            Reply::CalendarsPreview(reply) => self.handle_calendars_preview(*reply),
            Reply::CalendarsCommit(reply) => self.handle_calendars_commit(*reply, ctx),
            Reply::Baseline(reply) => self.handle_baseline_reply(*reply, ctx),
            Reply::BaselineConversion(reply) => self.handle_conversion_reply(*reply),
            Reply::Group(reply) => self.handle_group_reply(reply, ctx),
            Reply::LargeText(reply) => self.receive_large_text(*reply),
        };
        self.report(result);
    }

    fn handle_shared_refresh(
        &mut self,
        result: Result<OpenedVisibleProject, RequestError>,
) -> Result<String, String> {
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 403 | 404))
        {
            self.close_denied_project();
            return Err(error.to_string());
        }
        let r = self
.lan
.remote
.as_mut()
.ok_or("No shared project is open.")?;
        r.refresh_required = true;
        r.review = None;
        r.schedule_preview = None;
        r.network_approval = None;
        let opened = result.map_err(|error| error.to_string())?;
        (r.baseline_match, r.access) = (opened.baseline_match, opened.access);
        let project = match opened.read {
            ProjectRead::Full(project) => *project,
            ProjectRead::Scoped(view) => {
                if let Err(error) = check_view(&r.id, &view) {
                    self.close_denied_project();
                    return Err(error);
                }
                let revision = view.revision;
                r.base = ProjectRead::Scoped(view);
                r.large_text = Default::default();
                r.role = opened.role;
                r.refresh_required = false;
                r.looking = None;
                let retained = if let Some(draft) = &mut r.draft {
                    draft.preview_sha256 = None;
                    " Your duration edit is kept."
                } else { "" };
                self.dialog = None;
                self.pending = None;
                self.show_shared_project(None, false);
                return Ok(format!("Opened the project read-only.{retained}"));
            }
        };
        let session = session_for(&r.id, &project, r.sees_everything())?;
        let opened = OpenedProject { project, role: opened.role };
        if r.draft.is_some() {
            r.role = opened.role;
            r.review = Some(opened);
            return Ok("Review the latest version on the server before applying your edit again.".into());
        }
        let revision = opened.project.revision;
        r.install(opened);
        self.show_shared_project(Some(session), true);
        Ok(format!("Reopened the shared project (version {revision})."))
    }

    fn handle_shared_schedule_preview(
        &mut self, request: ScheduleRequest, result: Result<SchedulePreview, RequestError>,
) -> Result<String, String> {
        if let Err(error) = &result && matches!(error.status, Some(401 | 404)) {
            self.close_denied_project();
            return Err(error.to_string());
        }
        let remote = self.lan.remote.as_mut().ok_or("No shared project is open.")?;
        let preview = result.map_err(|error| {
            if error.status == Some(403) && !error.needs_another_role() {
                remote.role = Some(Role::Viewer);
            }
            if matches!(error.status, Some(403 | 409)) && !error.needs_another_role() {
                remote.refresh_required = true;
            }
            error.to_string()
        })?;
        if preview.project.revision != request.expected_revision || remote.full()?.revision != request.expected_revision
            || request.data_date.as_ref().is_some_and(|date| *date != preview.project.state.document.input.project.data_date)
            || (remote.sees_everything() && preview_identity([(request.expected_revision, &preview.project.state)])? != preview.preview_sha256) {
            return Err("The server's schedule preview was not what SAM expected. Refresh before retrying.".into());
        }
        let session = session_for(&remote.id, &preview.project, remote.sees_everything())?;
        if let Some(options) = &request.options
            && serde_json::to_value(options).map_err(|e| e.to_string())?
                != serde_json::to_value(&session.document().settings).map_err(|e| e.to_string())? {
            return Err("The server's Schedule Options differ from yours. Refresh before retrying.".into());
        }
        if session.state().calculation.is_none() {
            return Err("The schedule preview has no calculated results.".into());
        }
        remote.schedule_preview = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
        self.session = Some(session);
        self.refresh_rows();
        Ok("Schedule preview ready. F10 commits the shared schedule.".into())
    }

    fn handle_shared_commit(
        &mut self,
        result: Result<ProjectRevision, RequestError>,
        ctx: &egui::Context,
) -> Result<String, String> {
        let next_action = self.pending.take();
        if let Err(error) = &result
            && matches!(error.status, Some(401 | 404))
        {
            self.close_denied_project();
            return Err(format!("{error} Reopen the project to check current access."));
        }
        if let Err(error) = &result && self.saves_at_once() && is_stale(error)
            && let Some(remote) = self.lan.remote.as_mut().filter(|r| r.schedule_preview.is_some())
        {
            // The dates belong to a version that is not the latest any more; the latest is shown in a moment.
            remote.schedule_preview = None;
            if let Some(revision) = error.current_revision { self.live.told_of(revision); }
            return Err("Somebody saved a change while SAM was scheduling. Press F9 again.".into());
        }
        let r = self
.lan
.remote
.as_mut()
.ok_or("No shared project is open.")?;
        r.refresh_required = true;
        let merge = match &result {
            Err(error) if is_stale(error) => self.session.as_ref().zip(r.full().ok().map(|p| p.revision))
.map(|(session, base)| (r.origin.clone(), r.id.clone(), base, session.state().clone())),
            _ => None,
        };
        let saved = result.map_err(|error| {
            if error.status == Some(403) && !error.needs_another_role() {
                r.role = Some(Role::Viewer);
            }
            let retained = if r.draft.is_some() { "Your edit is kept. " } else { "" };
            let merge_hint = if merge.is_some() { " Or merge your change with the latest revision in the window that opened." } else { "" };
            format!("{error} {retained}Refresh to check the saved state before retrying.{merge_hint}")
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
            return Err(
                "The server's reply was not what SAM expected. Refresh before retrying.".into(),
);
        }
        let session = session_for(&r.id, &saved, r.sees_everything())?;
        let approved = if let Some(approval) = &r.schedule_preview {
            !r.sees_everything() || preview_identity([(approval.request.expected_revision, &saved.state)])? == approval.preview_sha256
        } else {
            let draft = r.draft.as_ref().ok_or("The saved version is not available. Refresh the shared project.")?;
            hours_at(&session, &draft.activity_id).ok() == Some(draft.hours)
        };
        if session.state().calculation.is_none() || !approved {
            return Err("The commit receipt did not confirm the schedule. Refresh before retrying.".into());
        }
        let revision = saved.revision;
        let role = r.role;
        let moves = self.session.as_ref().map(|before| sam_commands::schedule_moves::between(before.state(), session.state())).unwrap_or_default();
        r.install(OpenedProject {
            project: saved,
            role,
        });
        if self.saves_at_once() { self.show_saved_version(Some(session)); } else { self.show_shared_project(Some(session), true); }
        if let Some(action) = next_action
            && let Err(error) = self.perform(action, ctx)
        {
            return Ok(format!(
                "Shared project committed. The next action failed: {error}"
));
        }
        let (was, is) = &moves.finish;
        Ok(if !self.saves_at_once() { "Shared project committed.".into() }
        else if !was.is_empty() && sam_commands::schedule_moves::days_between(was, is) != 0 { format!("Scheduled. The finish moved from {} to {}. The new dates show for everybody.", crate::gantt::display_date(was, false), crate::gantt::display_date(is, false)) }
        else { "Scheduled. The new dates show for everybody.".into() })
    }

    fn apply_shared_review(&mut self, reapply: bool) -> Result<String, String> {
        let r = self
.lan
.remote
.as_mut()
.ok_or("No shared project is open.")?;
        let opened = r
.review
.as_ref()
.ok_or("Refresh to check the current shared version.")?;
        let revision = opened.project.revision;
        let mut session = session_for(&r.id, &opened.project, r.sees_everything())?;
        let draft = if reapply {
            if opened.role != Some(Role::Editor) {
                return Err("This account cannot edit the current shared version.".into());
            }
            let old = r.draft.as_ref().ok_or("No pending edit.")?;
            let original_hours = hours_at(&session, &old.activity_id)?;
            stage_duration(&mut session, &old.activity_id, old.hours)?;
            (original_hours != old.hours).then(|| Draft {
                activity_id: old.activity_id.clone(),
                original_hours,
                hours: old.hours,
                preview_sha256: None,
            })
        } else {
            None
        };
        let opened = r
.review
.take()
.ok_or("The current revision is unavailable.")?;
        r.install(opened);
        r.draft = draft;
        self.show_shared_project(Some(session), true);
        Ok(if self.lan.dirty() {
            format!("Edit applied to the latest version. Run Schedule (F9).")
        } else {
            format!("Opened the shared project (version {revision}).")
        })
    }

    pub(crate) fn shared_review(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.lan.remote else {
            return;
        };
        let (Some(review), Some(draft)) = (&r.review, &r.draft) else {
            return;
        };
        let saved = review
.project
.state
.document
.input
.activities
.iter()
.find(|activity| activity.id == draft.activity_id)
.map_or_else(
                || "unavailable".into(),
                |activity| crate::rate_display::duration(activity.duration_hours),
);
        ui.label(trs(format!(
            "{} · Original {} · Revision {} {} · Your edit {}",
            draft.activity_id, crate::rate_display::duration(draft.original_hours), review.project.revision, saved,
            crate::rate_display::duration(draft.hours)
)));
        let may_reapply = r.role == Some(Role::Editor) && !self.lan.busy();
        let reapply = ui
.add_enabled(may_reapply, crate::kit::cmd("Reapply my edit"))
.clicked();
        let discard = ui
.add_enabled(
                !self.lan.busy(),
                crate::kit::cmd("Discard edit and open the server's version"),
)
.clicked();
        if reapply || discard {
            let result = self.apply_shared_review(reapply);
            self.report(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    use crate::menus::Cmd;
    use std::{
        env,
        path::PathBuf,
        thread,
        time::{Duration, Instant},
    };

    pub(super) fn finish(app: &mut App, ctx: &egui::Context) {
        let started = Instant::now();
        while app.lan.busy() {
            assert!(
                started.elapsed() < Duration::from_secs(65),
                "shared request did not finish"
);
            app.poll_shared(ctx);
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn open(app: &mut App, ctx: &egui::Context, origin: &str) {
        app.request(
            Action::OpenShared {
                origin: origin.into(),
                id: "SYNTH-DEMO".into(),
            },
            ctx,
);
        finish(app, ctx);
        assert!(!app.failure, "{}", app.message);
        assert!(app.lan.active());
    }

    fn hours(app: &App, id: &str) -> Hours {
        hours_at(app.session.as_ref().unwrap(), id).unwrap()
    }

    fn stage_and_preview(app: &mut App, ctx: &egui::Context, duration: Hours) {
        assert!(app.select_activity("A1020".into()));
        app.edit_activity(true);
        let dialog = app.dialog.take();
        assert!(matches!(dialog, Some(crate::dialogs::Dialog::SharedDuration { id, hours: value })
            if id == "A1020" && value.to_hours(None) == Ok(hours(app, &id))));
        app.stage_shared_duration("A1020", duration).unwrap();
        app.run(Cmd::Schedule, ctx);
        let dialog = app.dialog.take();
        assert!(
            matches!(dialog, Some(crate::dialogs::Dialog::SharedSchedule { date, .. }) if date == "2025-01-01 08:00")
);
        app.preview_shared_schedule(ctx, None).unwrap();
    }

    #[test]
    #[ignore = "requires a disposable TLS/PostgreSQL restored linked project and Editor account"]
    fn desktop_shared_closed_peer_schedule() {
        let origin = env::var("SAM_TEST_CLOSED_PEER_SERVER").unwrap();
        let id = env::var("SAM_TEST_CLOSED_PEER_PROJECT").unwrap();
        let path = PathBuf::from(env::var("SAM_TEST_CLOSED_PEER_DB").unwrap());
        let expected: SchedulePreview = serde_json::from_slice(
            &std::fs::read(env::var("SAM_TEST_CLOSED_PEER_PREVIEW").unwrap()).unwrap(),
).unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(path);
        app.request(Action::OpenShared { origin, id }, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure && app.lan.can_edit() && !app.lan.dirty(), "{}", app.message);

        app.run(Cmd::Schedule, &ctx);
        assert!(matches!(app.dialog.take(), Some(crate::dialogs::Dialog::SharedSchedule { .. })));
        let data_date = env::var("SAM_TEST_CLOSED_PEER_DATA_DATE").ok();
        app.preview_shared_schedule(&ctx, data_date.as_deref()).unwrap();
        finish(&mut app, &ctx);
        assert!(!app.failure && app.lan.dirty(), "{}", app.message);
        assert_eq!(app.lan.remote.as_ref().unwrap().schedule_preview.as_ref().unwrap().preview_sha256, expected.preview_sha256);
        let visible = app.session.as_ref().unwrap();
        assert_eq!(visible.revision(), expected.project.revision);
        assert_eq!(
            preview_identity([(visible.revision(), visible.state())]).unwrap(),
            expected.preview_sha256,
);

        app.start_shared_commit(&ctx).unwrap();
        finish(&mut app, &ctx);
        assert!(!app.failure && !app.lan.dirty(), "{}", app.message);
        assert_eq!(app.session.as_ref().unwrap().revision(), expected.project.revision + 1);
    }

    #[test]
    #[ignore = "requires a disposable TLS/PostgreSQL project and changes to its synthetic grants"]
    fn desktop_permission_scoped_lifecycle() {
        let origin = env::var("SAM_TEST_SCOPED_SERVER").unwrap();
        let project = env::var("SAM_TEST_SCOPED_PROJECT").unwrap();
        let peer = env::var("SAM_TEST_SCOPED_PEER").unwrap();
        let db = PathBuf::from(env::var("SAM_TEST_SCOPED_DB").unwrap());
        let sync = PathBuf::from(env::var("SAM_TEST_SCOPED_SYNC").unwrap());
        let signal = |file: &str| std::fs::write(sync.join(file), b"ready\n").unwrap();
        let await_signal = |file: &str| {
            let started = Instant::now();
            while !sync.join(file).is_file() {
                assert!(started.elapsed() < Duration::from_secs(30), "Missing {file}");
                thread::sleep(Duration::from_millis(20));
            }
        };
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut app = App::new(db);
        app.request(Action::OpenShared { origin, id: project.clone() }, &ctx);
        finish(&mut app, &ctx);
        let full = app.session.as_ref().unwrap();
        assert!(app.lan.can_edit() && full.document().original_source_xer.is_some());
        assert!(full.state().calculation.as_ref().unwrap().linked_schedule_v1.is_some());
        app.stage_shared_duration("A1020", Hours::from_whole(125)).unwrap();
        assert!(app.lan.dirty());
        signal("full-draft");

        await_signal("peer-revoked");
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        let view = app.lan.project_view().unwrap();
        assert_eq!(view.project_view.id, project);
        assert!(app.session.is_none() && app.lan.dirty() && !app.lan.can_edit());
        assert!(app.open_projects.other.is_empty());
        assert!(app.projects.items.is_empty());
        app.run(Cmd::SourceReport, &ctx);
        assert!(app.dialog.is_none());

        ctx.enable_accesskit();
        let mut labels = Vec::new();
        for frame in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1280., 720.))),
                time: Some(f64::from(frame) / 10.),
..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| assert!(app.lan.show_project_view(ui)));
            });
            labels.extend(output.platform_output.accesskit_update.into_iter().flat_map(|update| update.nodes)
.filter_map(|(_, node)| node.label().or(node.value()).map(str::to_owned)));
        }
        assert!(labels.iter().any(|s| s == "Read-only project view"), "{labels:?}");
        assert!(labels.iter().any(|s| s == "A1020"));
        assert!(labels.iter().all(|s| !s.contains(&peer)));
        signal("scoped-verified");

        await_signal("peer-restored");
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        assert!(app.lan.has_review() && app.session.is_none());
        app.apply_shared_review(true).unwrap();
        assert!(app.lan.can_edit() && app.lan.dirty());
        assert_eq!(hours(&app, "A1020"), Hours::from_whole(125));
        signal("reapplied");

        await_signal("project-revoked");
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        assert!(app.failure && !app.lan.active() && app.session.is_none() && !app.lan.dirty());
        signal("closed-on-revocation");
    }

    #[test]
    #[ignore = "requires seeded disposable TLS/PostgreSQL pilot and synthetic account env"]
    fn desktop_shared_lifecycle() {
        let origin = env::var("SAM_TEST_DESKTOP_SERVER").unwrap();
        let mode = env::var("SAM_TEST_DESKTOP_ROLE").unwrap();
        let path = PathBuf::from(env::var("SAM_TEST_DESKTOP_DB").unwrap());
        let configured_hours = |name: &str, fallback: &str| {
            Hours::parse(&env::var(name).unwrap_or_else(|_| fallback.to_owned())).unwrap()
        };
        let first = configured_hours("SAM_TEST_DESKTOP_FIRST_HOURS", "128");
        let retry = configured_hours("SAM_TEST_DESKTOP_RETRY_HOURS", "136");
        let peer = configured_hours("SAM_TEST_DESKTOP_PEER_HOURS", "88");
        let original = Hours::from_whole(120);
        assert!(!path.exists());
        let ctx = egui::Context::default();
        let mut app = App::new(path);
        let local =
            sam_commands::new_document("SYNTH-DEMO", "Local shadow project", "2025-01-01 08:00")
.unwrap();
        Session::new(local)
.unwrap()
.save(app.store.as_mut().unwrap())
.unwrap();
        if mode == "editor" {
            app.request(Action::Open("SYNTH-DEMO".into()), &ctx);
            let target = Action::OpenShared {
                origin: origin.clone(),
                id: "SYNTH-DEMO".into(),
            };
            app.request(target.clone(), &ctx);
            assert!(app.lan.busy());
            let edit = sam_commands::Command::ProjectDetails {
                name: "New unsaved local draft".into(),
                planned_start: "2025-01-01 08:00".into(),
                data_date: "2025-01-01 08:00".into(),
            };
            assert!(app.apply(edit.clone()).is_err());
            app.session.as_mut().unwrap().execute(edit).unwrap();
            finish(&mut app, &ctx);
            assert!(app.failure && app.message.contains("current project changed"));
            assert!(!app.lan.active() && app.dirty());
            assert_eq!(
                app.session.as_ref().unwrap().document().name,
                "New unsaved local draft"
);

            app.request(target, &ctx);
            assert!(matches!(
                app.dialog.take(),
                Some(crate::dialogs::Dialog::Unsaved)
));
            app.discard_shared_duration().unwrap();
            let approved = app.pending.take().unwrap();
            app.perform(approved, &ctx).unwrap();
            finish(&mut app, &ctx);
            assert!(!app.failure && app.lan.active() && !app.dirty());
        } else {
            open(&mut app, &ctx, &origin);
        }
        assert_ne!(
            app.session.as_ref().unwrap().document().name,
            "Local shadow project"
);
        assert_eq!(
            app.projects.items.iter().filter(|row| !row.group).count(),
            1
);
        let independent = Client::from_env(&origin).unwrap();
        match mode.as_str() {
            "editor" => {
                assert_eq!(hours(&app, "A1020"), original);
                stage_and_preview(&mut app, &ctx, first);
                if let Ok(date) = env::var("SAM_TEST_DESKTOP_ALTERNATE_DATA_DATE") {
                    app.preview_shared_schedule(&ctx, Some("2025-02-30 08:00")).unwrap();
                    finish(&mut app, &ctx);
                    assert!(app.failure);
                    assert!(app.start_shared_commit(&ctx).is_err());
                    assert_eq!(independent.open("SYNTH-DEMO").unwrap().project.revision, 1);
                    app.preview_shared_schedule(&ctx, Some(&date)).unwrap();
                    finish(&mut app, &ctx);
                    assert!(!app.failure && app.lan.remote.as_ref().unwrap().schedule_preview.is_some(), "{}", app.message);
                    assert_eq!(app.session.as_ref().unwrap().document().input.project.data_date, date);
                    app.preview_shared_schedule(&ctx, Some("2025-02-30 08:00")).unwrap();
                    finish(&mut app, &ctx);
                    assert!(app.failure);
                    assert!(app.start_shared_commit(&ctx).is_err());
                    assert_eq!(independent.open("SYNTH-DEMO").unwrap().project.revision, 1);
                    app.preview_shared_schedule(&ctx, Some(&date)).unwrap();
                    finish(&mut app, &ctx);
                    assert!(!app.failure, "{}", app.message);
                    app.preview_shared_schedule(&ctx, Some("2025-01-01 08:00")).unwrap();
                    assert!(app.lan.remote.as_ref().unwrap().schedule_preview.is_none());
                    assert_eq!(app.session.as_ref().unwrap().document().input.project.data_date, "2025-01-01 08:00");
                }
                assert_eq!(independent.open("SYNTH-DEMO").unwrap().project.revision, 1);
                app.run(Cmd::Commit, &ctx);
                finish(&mut app, &ctx);
                assert!(!app.failure, "{}", app.message);
                assert_eq!(app.session.as_ref().unwrap().revision(), 2);
                assert_eq!(hours(&app, "A1020"), first);
                let expected =
                    std::fs::read(env::var("SAM_TEST_DESKTOP_EXPECTED").unwrap()).unwrap();
                let sqlite: serde_json::Value = serde_json::from_slice(&expected).unwrap();
                assert_eq!(
                    serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap(),
                    sqlite["state"]
);

                stage_and_preview(&mut app, &ctx, retry);
                let sync = PathBuf::from(env::var("SAM_TEST_DESKTOP_SYNC").unwrap());
                std::fs::write(sync.join("editor-staged"), b"2\n").unwrap();
                let waiting = Instant::now();
                while !sync.join("peer-saved").is_file() {
                    assert!(
                        waiting.elapsed() < Duration::from_secs(30),
                        "peer edit did not arrive"
);
                    thread::sleep(Duration::from_millis(20));
                }
                assert_eq!(independent.open("SYNTH-DEMO").unwrap().project.revision, 3);
                app.run(Cmd::Commit, &ctx);
                finish(&mut app, &ctx);
                assert!(
                    app.failure && app.message.contains("409"),
                    "{}",
                    app.message
);
                assert!(app.dirty());
                assert_eq!(hours(&app, "A1020"), retry);
                app.run(Cmd::Refresh, &ctx);
                finish(&mut app, &ctx);
                assert!(app.lan.has_review());
                app.apply_shared_review(true).unwrap();
                assert_eq!(hours(&app, "A1010"), peer);
                app.preview_shared_schedule(&ctx, None).unwrap();
                app.run(Cmd::Commit, &ctx);
                finish(&mut app, &ctx);
                assert!(!app.failure, "{}", app.message);
                assert_eq!(app.session.as_ref().unwrap().revision(), 4);
                assert_eq!(hours(&app, "A1020"), retry);
                assert_eq!(hours(&app, "A1010"), peer);
            }
            "viewer-before" | "viewer-after" => {
                assert!(!app.lan.can_edit());
                app.run(Cmd::Commit, &ctx);
                assert!(app.failure && !app.lan.busy());
                assert!(app.stage_shared_duration("A1020", original).is_err());
                let (revision, a1010, a1020) = if mode == "viewer-before" {
                    (1, Hours::from_whole(80), original)
                } else {
                    (4, peer, retry)
                };
                assert_eq!(app.session.as_ref().unwrap().revision(), revision);
                assert_eq!(hours(&app, "A1010"), a1010);
                assert_eq!(hours(&app, "A1020"), a1020);
            }
            _ => panic!("unexpected desktop test role"),
        }
        assert!(!app.dirty());
        app.request(Action::Close, &ctx);
        assert!(!app.lan.active() && app.session.is_none());
        app.request(Action::Open("SYNTH-DEMO".into()), &ctx);
        let reopened = app.session.as_ref().unwrap();
        assert_eq!(reopened.document().name, "Local shadow project");
        assert_eq!(reopened.revision(), 1);
    }

    /// The shared desktop's whole-activity editing against a real server, driven from a case file:
    /// every step is one Apply, one Preview (the server's revision unchanged), and one Confirm; then
    /// Cancel, an altered approval, a stale revision and a lost permission each write nothing.
    #[test]
    #[ignore = "requires a disposable TLS/PostgreSQL project, an Editor account and a case file"]
    fn desktop_shared_activity_network() {
        use serde_json::{Value, json};
        let origin = env::var("SAM_TEST_ACT_SERVER").unwrap();
        let id = env::var("SAM_TEST_ACT_PROJECT").unwrap();
        let db = PathBuf::from(env::var("SAM_TEST_ACT_DB").unwrap());
        let out = PathBuf::from(env::var("SAM_TEST_ACT_OUT").unwrap());
        let case: Value = serde_json::from_slice(&std::fs::read(env::var("SAM_TEST_ACT_CASE").unwrap()).unwrap()).unwrap();
        let token = env::var("SAM_LAN_TOKEN").unwrap();
        assert!(!out.exists());
        let peer = Client::with_token(&origin, &token).unwrap();
        let revision = |peer: &Client| peer.open(&id).unwrap().project.revision;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut app = App::new(db);
        app.request(Action::OpenShared { origin: origin.clone(), id: id.clone() }, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure && app.lan.can_edit(), "{}", app.message);
        let command = |v: &Value| -> sam_commands::Command { serde_json::from_value(v.clone()).unwrap() };
        let rows = |app: &App| -> Vec<Value> {
            app.review_staged.as_ref().unwrap().preview.lines().iter()
.map(|l| json!([l.subject, l.field, l.before, l.after])).collect()
        };
        let preview = |app: &mut App, v: &Value| {
            app.apply(command(v)).unwrap_or_else(|e| panic!("{v}: {e}"));
            app.drive_shared_change(&ctx);
            finish(app, &ctx);
            assert!(!app.failure && app.review_staged.is_some(), "{v}: {}", app.message);
        };
        let confirm = |app: &mut App| {
            app.lan.queue_network_commit().unwrap();
            app.review_staged = None;
            app.drive_shared_change(&ctx);
            finish(app, &ctx);
        };
        let mut steps = Vec::new();
        for step in case["steps"].as_array().unwrap() {
            let before = revision(&peer);
            preview(&mut app, step);
            assert_eq!(revision(&peer), before, "a Preview writes nothing: {step}");
            let shown = rows(&app);
            confirm(&mut app);
            assert!(!app.failure && app.message.contains("committed"), "{step}: {}", app.message);
            let after = revision(&peer);
            assert_eq!(after, before + 1, "{step}");
            assert_eq!(app.session.as_ref().unwrap().revision(), after);
            let saved = serde_json::to_value(peer.open(&id).unwrap().project.state).unwrap();
            assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap(), saved, "{step}: the desktop shows what the server saved");
            steps.push(json!({"command": step, "rows": shown, "revision_before": before, "revision_after": after}));
        }
        let after_steps = serde_json::to_value(peer.open(&id).unwrap().project).unwrap();
        // Optional: project issues through the controls route, one Apply each, and a note body at the
        // size limit (65536 bytes accepted at Preview) and one byte over (refused, nothing written).
        let mut issue_results = Vec::new();
        for step in case.get("issue_steps").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            let before = revision(&peer);
            preview(&mut app, &step);
            assert_eq!(revision(&peer), before, "a Preview writes nothing: {step}");
            let shown = rows(&app);
            confirm(&mut app);
            assert!(!app.failure && app.message.contains("committed"), "{step}: {}", app.message);
            assert_eq!(revision(&peer), before + 1, "{step}");
            let saved = serde_json::to_value(peer.open(&id).unwrap().project.state).unwrap();
            assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap(), saved, "{step}: the desktop shows what the server saved");
            issue_results.push(json!({"command": step, "rows": shown, "revision_before": before, "revision_after": before + 1}));
        }
        let after_issues = serde_json::to_value(peer.open(&id).unwrap().project).unwrap();
        let mut size = serde_json::Map::new();
        if let Some(spec) = case.get("size") {
            let note = |len: usize| json!({"command":"save_note","note":{"activity_id": spec["activity"], "topic_id": "BIG", "topic": "Size", "text": "x".repeat(len)},"replace":false});
            let head = revision(&peer);
            preview(&mut app, &note(65536));
            app.lan.discard_network_approval();
            app.review_staged = None;
            assert_eq!(revision(&peer), head);
            size.insert("accepted_65536_at_preview".into(), json!(true));
            app.apply(command(&note(65537))).unwrap();
            app.drive_shared_change(&ctx);
            finish(&mut app, &ctx);
            assert!(app.failure && app.message.contains("Nothing was saved") && app.review_staged.is_none(), "{}", app.message);
            assert_eq!(revision(&peer), head, "a refused size writes nothing");
            size.insert("refused_65537".into(), json!(app.message.clone()));
            app.request(Action::Refresh, &ctx);
            finish(&mut app, &ctx);
        }
        // Controls: each leaves the server's revision where it was.
        let probe = &case["control"];
        let mut controls = serde_json::Map::new();
        let head = revision(&peer);
        // Cancel.
        preview(&mut app, probe);
        app.lan.discard_network_approval();
        app.review_staged = None;
        assert_eq!(revision(&peer), head);
        controls.insert("cancel".into(), json!(true));
        // An approval whose request was changed after the Preview.
        preview(&mut app, probe);
        let altered: sam_commands::activity_network::Change = serde_json::from_value(case["altered"].clone()).unwrap();
        app.lan.remote.as_mut().unwrap().network_approval.as_mut().unwrap().request.changes.push(altered);
        confirm(&mut app);
        assert!(app.failure && app.message.contains("no longer matches"), "{}", app.message);
        assert_eq!(revision(&peer), head);
        controls.insert("altered".into(), json!(app.message.clone()));
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        // A second client commits first: the revision moved.
        preview(&mut app, probe);
        let rival = sam_commands::activity_network::Request {
            expected_revision: head,
            changes: vec![serde_json::from_value(case["rival"].clone()).unwrap()],
            schedule: false,
        };
        let staged = peer.preview_activity_network(&id, &rival).unwrap();
        peer.commit_activity_network(&id, &sam_commands::lan::PreviewCommit { request: rival, preview_sha256: staged.preview_sha256 }).unwrap();
        confirm(&mut app);
        assert!(app.failure && app.message.contains("changed") && app.message.contains("Nothing was saved"), "{}", app.message);
        assert_eq!(revision(&peer), head + 1);
        controls.insert("stale".into(), json!(app.message.clone()));
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        // The Editor grant is removed after the Preview.
        preview(&mut app, probe);
        let server = env::var("SAM_TEST_ACT_SERVER_BIN").unwrap();
        let revoke = |to: &str| {
            let status = std::process::Command::new(&server).args(["role", &id, "editor", to])
.stdin(std::process::Stdio::null()).status().unwrap();
            assert!(status.success());
        };
        revoke("viewer");
        confirm(&mut app);
        assert!(app.failure && app.message.contains("can no longer edit"), "{}", app.message);
        assert!(!app.lan.can_edit());
        revoke("editor");
        assert_eq!(revision(&peer), head + 1);
        controls.insert("lost_permission".into(), json!(app.message.clone()));
        let saved = serde_json::to_value(peer.open(&id).unwrap().project.state).unwrap();
        std::fs::write(&out, serde_json::to_vec_pretty(&json!({"steps": steps, "after_steps": after_steps, "issue_steps": issue_results, "after_issues": after_issues, "size": size, "controls": controls, "final_head": head + 1, "server_state": saved})).unwrap()).unwrap();
    }

    /// The shared desktop's resource, assignment and cost edits against a real server: each Preview
    /// writes nothing, Commit equals the Preview, and Cancel, an altered approval, a stale revision
    /// and a lost permission each leave the server's revision where it was. A decimal at the
    /// documented limit is accepted at Preview and one digit over is refused with nothing written.
    #[test]
    #[ignore = "requires a disposable TLS/PostgreSQL project, an Editor account and a case file"]
    fn desktop_shared_resource_network() {
        use serde_json::{Value, json};
        let origin = env::var("SAM_TEST_RES_SERVER").unwrap();
        let id = env::var("SAM_TEST_RES_PROJECT").unwrap();
        let db = PathBuf::from(env::var("SAM_TEST_RES_DB").unwrap());
        let out = PathBuf::from(env::var("SAM_TEST_RES_OUT").unwrap());
        let case: Value = serde_json::from_slice(&std::fs::read(env::var("SAM_TEST_RES_CASE").unwrap()).unwrap()).unwrap();
        let token = env::var("SAM_LAN_TOKEN").unwrap();
        assert!(!out.exists());
        let peer = Client::with_token(&origin, &token).unwrap();
        let revision = |peer: &Client| peer.open(&id).unwrap().project.revision;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut app = App::new(db);
        app.request(Action::OpenShared { origin: origin.clone(), id: id.clone() }, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure && app.lan.can_edit(), "{}", app.message);
        let command = |v: &Value| -> sam_commands::Command { serde_json::from_value(v.clone()).unwrap() };
        let rows = |app: &App| -> Vec<Value> {
            app.review_staged.as_ref().unwrap().preview.lines().iter()
.map(|l| json!([l.subject, l.field, l.before, l.after])).collect()
        };
        let preview = |app: &mut App, v: &Value| {
            app.apply(command(v)).unwrap_or_else(|e| panic!("{v}: {e}"));
            app.drive_shared_change(&ctx);
            finish(app, &ctx);
            assert!(!app.failure && app.review_staged.is_some(), "{v}: {}", app.message);
        };
        let confirm = |app: &mut App| {
            app.lan.queue_network_commit().unwrap();
            app.review_staged = None;
            app.drive_shared_change(&ctx);
            finish(app, &ctx);
        };
        let mut steps = Vec::new();
        for step in case["steps"].as_array().unwrap() {
            let before = revision(&peer);
            preview(&mut app, step);
            assert_eq!(revision(&peer), before, "a Preview writes nothing: {step}");
            let shown = rows(&app);
            confirm(&mut app);
            assert!(!app.failure && app.message.contains("committed"), "{step}: {}", app.message);
            let after = revision(&peer);
            assert_eq!(after, before + 1, "{step}");
            assert_eq!(app.session.as_ref().unwrap().revision(), after);
            let saved = serde_json::to_value(peer.open(&id).unwrap().project.state).unwrap();
            assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap(), saved, "{step}: the desktop shows what the server saved");
            steps.push(json!({"command": step, "rows": shown, "revision_before": before, "revision_after": after}));
        }
        let after_steps = serde_json::to_value(peer.open(&id).unwrap().project).unwrap();
        // The decimal limit of the resource family: 18 coefficient digits are accepted at Preview
        // (and then cancelled), 19 are refused at Preview with nothing written.
        let mut size = serde_json::Map::new();
        if let Some(spec) = case.get("size") {
            let head = revision(&peer);
            preview(&mut app, &spec["ok"]);
            app.lan.discard_network_approval();
            app.review_staged = None;
            assert_eq!(revision(&peer), head);
            size.insert("accepted_at_preview".into(), json!(true));
            preview(&mut app, &spec["ok"]);
            confirm(&mut app);
            assert!(!app.failure && app.message.contains("committed"), "{}", app.message);
            assert_eq!(revision(&peer), head + 1, "the boundary value commits on PostgreSQL");
            size.insert("committed_at_boundary".into(), json!(true));
            let head = revision(&peer);
            app.apply(command(&spec["bad"])).unwrap();
            app.drive_shared_change(&ctx);
            finish(&mut app, &ctx);
            assert!(app.failure && app.message.contains("Nothing was saved") && app.review_staged.is_none(), "{}", app.message);
            assert_eq!(revision(&peer), head, "a refused value writes nothing");
            size.insert("refused_first_invalid".into(), json!(app.message.clone()));
            app.request(Action::Refresh, &ctx);
            finish(&mut app, &ctx);
        }
        let probe = &case["control"];
        let mut controls = serde_json::Map::new();
        let head = revision(&peer);
        preview(&mut app, probe);
        app.lan.discard_network_approval();
        app.review_staged = None;
        assert_eq!(revision(&peer), head);
        controls.insert("cancel".into(), json!(true));
        preview(&mut app, probe);
        let altered: sam_commands::resource_network::Change = serde_json::from_value(case["altered"].clone()).unwrap();
        app.lan.resource_approval.as_mut().unwrap().request.changes.push(altered);
        confirm(&mut app);
        assert!(app.failure && app.message.contains("no longer matches"), "{}", app.message);
        assert_eq!(revision(&peer), head);
        controls.insert("altered".into(), json!(app.message.clone()));
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        preview(&mut app, probe);
        let rival = sam_commands::resource_network::Request {
            expected_revision: head,
            changes: vec![serde_json::from_value(case["rival"].clone()).unwrap()],
            schedule: false,
        };
        let staged = peer.preview_resources(&id, &rival).unwrap();
        peer.commit_resources(&id, &sam_commands::lan::PreviewCommit { request: rival, preview_sha256: staged.preview_sha256 }).unwrap();
        confirm(&mut app);
        assert!(app.failure && app.message.contains("changed") && app.message.contains("Nothing was saved"), "{}", app.message);
        assert_eq!(revision(&peer), head + 1);
        controls.insert("stale".into(), json!(app.message.clone()));
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        preview(&mut app, probe);
        let server = env::var("SAM_TEST_RES_SERVER_BIN").unwrap();
        let revoke = |to: &str| {
            let status = std::process::Command::new(&server).args(["role", &id, "editor", to])
.stdin(std::process::Stdio::null()).status().unwrap();
            assert!(status.success());
        };
        revoke("viewer");
        confirm(&mut app);
        assert!(app.failure && app.message.contains("can no longer edit"), "{}", app.message);
        assert!(!app.lan.can_edit());
        revoke("editor");
        assert_eq!(revision(&peer), head + 1);
        controls.insert("lost_permission".into(), json!(app.message.clone()));
        let saved = serde_json::to_value(peer.open(&id).unwrap().project.state).unwrap();
        std::fs::write(&out, serde_json::to_vec_pretty(&json!({"steps": steps, "after_steps": after_steps, "size": size, "controls": controls, "final_head": head + 1, "server_state": saved})).unwrap()).unwrap();
    }

    /// The shared desktop's progress updates against a real server: plain progress (the activity
    /// route) or assignment progress (the resource route), by the case's `route`. Each Preview writes
    /// nothing, Commit equals the Preview, a boundary value commits and the first value past it is
    /// refused with nothing written, and Cancel, an altered approval, a stale revision and a lost
    /// permission each leave the server's revision where it was.
    #[test]
    #[ignore = "requires a disposable TLS/PostgreSQL project, an Editor account and a case file"]
    fn desktop_shared_progress_network() {
        use serde_json::{Value, json};
        let origin = env::var("SAM_TEST_PRG_SERVER").unwrap();
        let id = env::var("SAM_TEST_PRG_PROJECT").unwrap();
        let db = PathBuf::from(env::var("SAM_TEST_PRG_DB").unwrap());
        let out = PathBuf::from(env::var("SAM_TEST_PRG_OUT").unwrap());
        let case: Value = serde_json::from_slice(&std::fs::read(env::var("SAM_TEST_PRG_CASE").unwrap()).unwrap()).unwrap();
        let token = env::var("SAM_LAN_TOKEN").unwrap();
        let assigned = case["route"] == "resources";
        assert!(!out.exists());
        let peer = Client::with_token(&origin, &token).unwrap();
        let revision = |peer: &Client| peer.open(&id).unwrap().project.revision;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut app = App::new(db);
        app.request(Action::OpenShared { origin: origin.clone(), id: id.clone() }, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure && app.lan.can_edit(), "{}", app.message);
        let command = |v: &Value| -> sam_commands::Command { serde_json::from_value(v.clone()).unwrap() };
        let rows = |app: &App| -> Vec<Value> {
            app.review_staged.as_ref().unwrap().preview.lines().iter().filter(|l| l.before != l.after)
.map(|l| { let r = crate::review::labelled(l); json!([r[0], r[1], r[2], r[3]]) }).collect()
        };
        let preview = |app: &mut App, v: &Value| {
            app.apply(command(v)).unwrap_or_else(|e| panic!("{v}: {e}"));
            app.drive_shared_change(&ctx);
            finish(app, &ctx);
            assert!(!app.failure && app.review_staged.is_some(), "{v}: {}", app.message);
        };
        let confirm = |app: &mut App| {
            app.lan.queue_network_commit().unwrap();
            app.review_staged = None;
            app.drive_shared_change(&ctx);
            finish(app, &ctx);
        };
        let discard = |app: &mut App| {
            app.lan.discard_network_approval();
            app.review_staged = None;
        };
        let mut steps = Vec::new();
        for step in case["steps"].as_array().unwrap() {
            let before = revision(&peer);
            preview(&mut app, step);
            assert_eq!(revision(&peer), before, "a Preview writes nothing: {step}");
            let shown = rows(&app);
            confirm(&mut app);
            assert!(!app.failure && app.message.contains("committed"), "{step}: {}", app.message);
            let after = revision(&peer);
            assert_eq!(after, before + 1, "{step}");
            assert_eq!(app.session.as_ref().unwrap().revision(), after);
            let saved = serde_json::to_value(peer.open(&id).unwrap().project.state).unwrap();
            assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap(), saved, "{step}: the desktop shows what the server saved");
            steps.push(json!({"command": step, "rows": shown, "revision_before": before, "revision_after": after}));
        }
        let after_steps = serde_json::to_value(peer.open(&id).unwrap().project).unwrap();
        // Boundaries: the value at the limit is accepted (cancelled, then committed); the first value past it is
        // refused at Preview with nothing written.
        let mut boundaries = Vec::new();
        for spec in case["boundaries"].as_array().unwrap() {
            let head = revision(&peer);
            preview(&mut app, &spec["ok"]);
            discard(&mut app);
            assert_eq!(revision(&peer), head);
            preview(&mut app, &spec["ok"]);
            confirm(&mut app);
            assert!(!app.failure && app.message.contains("committed"), "{}", app.message);
            assert_eq!(revision(&peer), head + 1, "the boundary value commits on PostgreSQL");
            let head = revision(&peer);
            app.apply(command(&spec["bad"])).unwrap();
            app.drive_shared_change(&ctx);
            finish(&mut app, &ctx);
            assert!(app.failure && app.message.contains("Nothing was saved") && app.review_staged.is_none(), "{}", app.message);
            assert_eq!(revision(&peer), head, "a refused value writes nothing");
            boundaries.push(json!({"ok": spec["ok"], "bad": spec["bad"], "refused": app.message.clone()}));
            app.request(Action::Refresh, &ctx);
            finish(&mut app, &ctx);
        }
        let probe = &case["control"];
        let mut controls = serde_json::Map::new();
        let head = revision(&peer);
        preview(&mut app, probe);
        discard(&mut app);
        assert_eq!(revision(&peer), head);
        controls.insert("cancel".into(), json!(true));
        preview(&mut app, probe);
        if assigned {
            let altered: sam_commands::resource_network::Change = serde_json::from_value(case["altered"].clone()).unwrap();
            app.lan.resource_approval.as_mut().unwrap().request.changes.push(altered);
        } else {
            let altered: sam_commands::activity_network::Change = serde_json::from_value(case["altered"].clone()).unwrap();
            app.lan.remote.as_mut().unwrap().network_approval.as_mut().unwrap().request.changes.push(altered);
        }
        confirm(&mut app);
        assert!(app.failure && app.message.contains("no longer matches"), "{}", app.message);
        assert_eq!(revision(&peer), head);
        controls.insert("altered".into(), json!(app.message.clone()));
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        preview(&mut app, probe);
        if assigned {
            let rival = sam_commands::resource_network::Request {
                expected_revision: head,
                changes: vec![serde_json::from_value(case["rival"].clone()).unwrap()],
                schedule: false,
            };
            let staged = peer.preview_resources(&id, &rival).unwrap();
            peer.commit_resources(&id, &sam_commands::lan::PreviewCommit { request: rival, preview_sha256: staged.preview_sha256 }).unwrap();
        } else {
            let rival = sam_commands::activity_network::Request {
                expected_revision: head,
                changes: vec![serde_json::from_value(case["rival"].clone()).unwrap()],
                schedule: false,
            };
            let staged = peer.preview_activity_network(&id, &rival).unwrap();
            peer.commit_activity_network(&id, &sam_commands::lan::PreviewCommit { request: rival, preview_sha256: staged.preview_sha256 }).unwrap();
        }
        confirm(&mut app);
        assert!(app.failure && app.message.contains("changed") && app.message.contains("Nothing was saved"), "{}", app.message);
        assert_eq!(revision(&peer), head + 1);
        controls.insert("stale".into(), json!(app.message.clone()));
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        preview(&mut app, probe);
        let server = env::var("SAM_TEST_PRG_SERVER_BIN").unwrap();
        let revoke = |to: &str| {
            let status = std::process::Command::new(&server).args(["role", &id, "editor", to])
.stdin(std::process::Stdio::null()).status().unwrap();
            assert!(status.success());
        };
        revoke("viewer");
        confirm(&mut app);
        assert!(app.failure && app.message.contains("can no longer edit"), "{}", app.message);
        assert!(!app.lan.can_edit());
        revoke("editor");
        assert_eq!(revision(&peer), head + 1);
        controls.insert("lost_permission".into(), json!(app.message.clone()));
        let saved = serde_json::to_value(peer.open(&id).unwrap().project.state).unwrap();
        std::fs::write(&out, serde_json::to_vec_pretty(&json!({"steps": steps, "after_steps": after_steps, "boundaries": boundaries, "controls": controls, "final_head": head + 1, "server_state": saved})).unwrap()).unwrap();
    }

    /// The standalone desktop's progress updates on a SQLite workspace: each case step goes through the
    /// real Apply, Review Changes and Confirm, then Commit (F10) saves it; the saved state is written out
    /// for the paired runtime run to compare with the CLI on SQLite.
    #[test]
    #[ignore = "requires a SQLite workspace holding the case's project and a case file"]
    fn desktop_standalone_progress_runtime() {
        use serde_json::{Value, json};
        let db = PathBuf::from(env::var("SAM_TEST_PRG_DB").unwrap());
        let id = env::var("SAM_TEST_PRG_PROJECT").unwrap();
        let out = PathBuf::from(env::var("SAM_TEST_PRG_OUT").unwrap());
        let case: Value = serde_json::from_slice(&std::fs::read(env::var("SAM_TEST_PRG_CASE").unwrap()).unwrap()).unwrap();
        assert!(!out.exists());
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut app = App::new(db.clone());
        app.request(Action::Open(id.clone()), &ctx);
        assert!(!app.failure, "{}", app.message);
        let command = |v: &Value| -> sam_commands::Command { serde_json::from_value(v.clone()).unwrap() };
        let mut all: Vec<Value> = case["steps"].as_array().unwrap().clone();
        for b in case["boundaries"].as_array().unwrap() {
            all.push(b["ok"].clone());
        }
        let mut results = Vec::new();
        for step in &all {
            let before = serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap();
            app.apply(command(step)).unwrap_or_else(|e| panic!("{step}: {e}"));
            let staged = app.review_staged.take().expect("a progress change is shown in Review Changes first");
            assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap(), before, "a Preview writes nothing");
            let rows: Vec<Value> = staged.preview.lines().iter().filter(|l| l.before != l.after)
.map(|l| { let r = crate::review::labelled(l); json!([r[0], r[1], r[2], r[3]]) }).collect();
            app.confirm_review(staged.preview).unwrap();
            results.push(json!({"command": step, "rows": rows}));
        }
        // The first value past each boundary is refused with the saved project unchanged.
        let mut refusals = Vec::new();
        for b in case["boundaries"].as_array().unwrap() {
            let before = serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap();
            let error = app.apply(command(&b["bad"])).err().expect("the first value past the boundary is refused");
            assert!(app.review_staged.is_none());
            assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap(), before);
            refusals.push(json!(error));
        }
        // Commit (F10) saves the working copy; a fresh read of the workspace shows the same project.
        let committed = app.save();
        assert!(committed.is_ok(), "{committed:?}");
        let store = sam_storage::Workspace::open(&db).unwrap();
        let saved = sam_commands::Session::open(&store, &id).unwrap();
        std::fs::write(&out, serde_json::to_vec_pretty(&json!({"steps": results, "refusals": refusals, "state": saved.state()})).unwrap()).unwrap();
    }

    /// The shared duration edit, Schedule (F9) and Commit (F10) against a real server: each Preview
    /// writes nothing, Commit equals the Preview, and Cancel, a stale revision and a lost permission
    /// each leave the server's revision where it was. Runnable beside the ignored pilot test
    /// `desktop_shared_lifecycle`, which needs a seeded peer; this one needs only an Editor account.
    #[test]
    #[ignore = "requires a disposable TLS/PostgreSQL project and an Editor account"]
    fn desktop_shared_duration_runtime() {
        use serde_json::{Value, json};
        let origin = env::var("SAM_TEST_DUR_SERVER").unwrap();
        let id = env::var("SAM_TEST_DUR_PROJECT").unwrap();
        let (target, other) = (env::var("SAM_TEST_DUR_ACTIVITY").unwrap(), env::var("SAM_TEST_DUR_OTHER").unwrap());
        let db = PathBuf::from(env::var("SAM_TEST_DUR_DB").unwrap());
        let out = PathBuf::from(env::var("SAM_TEST_DUR_OUT").unwrap());
        let token = env::var("SAM_LAN_TOKEN").unwrap();
        let server = env::var("SAM_TEST_DUR_SERVER_BIN").unwrap();
        assert!(!out.exists());
        let peer = Client::with_token(&origin, &token).unwrap();
        let revision = |peer: &Client| peer.open(&id).unwrap().project.revision;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut app = App::new(db);
        app.request(Action::OpenShared { origin: origin.clone(), id: id.clone() }, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure && app.lan.can_edit(), "{}", app.message);
        let stage = |app: &mut App, duration: u32| {
            assert!(app.select_activity(target.clone()));
            app.edit_activity(true);
            assert!(matches!(app.dialog.take(), Some(crate::dialogs::Dialog::SharedDuration { .. })));
            app.stage_shared_duration(&target, Hours::from_whole(duration)).unwrap();
            app.run(Cmd::Schedule, &ctx);
            assert!(matches!(app.dialog.take(), Some(crate::dialogs::Dialog::SharedSchedule { .. })));
            app.preview_shared_schedule(&ctx, None).unwrap();
            finish(app, &ctx);
            assert!(!app.failure && app.lan.dirty(), "{}", app.message);
        };
        let state = |peer: &Client| serde_json::to_value(peer.open(&id).unwrap().project.state).unwrap();
        let mut controls = serde_json::Map::new();
        let first = revision(&peer);
        let original = hours(&app, &target);
        // 1. Preview writes nothing; F10 commits exactly the Preview.
        stage(&mut app, 200);
        assert_eq!(revision(&peer), first, "a Preview writes nothing");
        app.run(Cmd::Commit, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure, "{}", app.message);
        assert_eq!(revision(&peer), first + 1);
        assert_eq!(hours(&app, &target), Hours::from_whole(200));
        assert!(app.session.as_ref().unwrap().state().calculation.is_some(), "F9 and F10 saved calculated dates");
        assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().state()).unwrap(), state(&peer), "the desktop shows what the server saved");
        let committed = state(&peer);
        // 2. Cancel (discarding the draft) writes nothing.
        stage(&mut app, 208);
        app.discard_shared_duration().unwrap();
        assert_eq!(revision(&peer), first + 1);
        assert_eq!(hours(&app, &target), Hours::from_whole(200));
        controls.insert("cancel".into(), json!(true));
        // 3. A second client commits first: the stale revision is refused and nothing is saved.
        stage(&mut app, 216);
        let doc = peer.open(&id).unwrap().project.state.document;
        let a = doc.input.activities.iter().find(|a| a.id == other).unwrap();
        let rival = sam_commands::activity_network::Request {
            expected_revision: first + 1,
            changes: vec![sam_commands::activity_network::Change::UpsertActivityPrecise {
                previous_id: Some(other.clone()), id: other.clone(), name: "Renamed by a second client".into(),
                wbs: a.wbs.clone(), duration_hours: a.duration_hours, activity_type: None,
            }],
            schedule: false,
        };
        let staged = peer.preview_activity_network(&id, &rival).unwrap();
        peer.commit_activity_network(&id, &sam_commands::lan::PreviewCommit { request: rival, preview_sha256: staged.preview_sha256 }).unwrap();
        app.run(Cmd::Commit, &ctx);
        finish(&mut app, &ctx);
        assert!(app.failure && app.message.contains("409"), "{}", app.message);
        assert_eq!(revision(&peer), first + 2);
        controls.insert("stale".into(), json!(app.message.clone()));
        app.discard_shared_duration().unwrap();
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure, "{}", app.message);
        // 4. The Editor grant is removed after the Preview: F10 is refused and nothing is saved.
        stage(&mut app, 224);
        let revoke = |to: &str| {
            let status = std::process::Command::new(&server).args(["role", &id, "editor", to])
.stdin(std::process::Stdio::null()).status().unwrap();
            assert!(status.success());
        };
        revoke("viewer");
        app.run(Cmd::Commit, &ctx);
        finish(&mut app, &ctx);
        assert!(app.failure && app.message.contains("403"), "{}", app.message);
        assert!(!app.lan.can_edit());
        revoke("editor");
        assert_eq!(revision(&peer), first + 2);
        controls.insert("lost_permission".into(), json!(app.message.clone()));
        assert_eq!(hours(&app, &target) == original, false);
        let server_state: Value = state(&peer);
        std::fs::write(&out, serde_json::to_vec_pretty(&json!({
            "first_revision": first, "committed_revision": first + 1, "final_revision": first + 2,
            "committed_state": committed, "server_state": server_state, "controls": controls,
        })).unwrap()).unwrap();
    }
}
