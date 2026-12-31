//! Shared workspace contracts for the first edit and schedule workflow.
use crate::{Command, Session};
use sam_domain::baselines::BaselineSlot;
use sam_domain::schedule::Hours;
use sam_domain::leveling::{GroupLevelingProposal, LevelingReport, SavedLevelingOptions};
pub use sam_domain::leveling::GroupLevelingRequest;
use sam_domain::workspace::{CalculatedSchedule, ProjectDocument, ProjectState};
use sam_exchange::XerDocument;
use sam_exchange::source_activity_fields::{self, ActivityTextFields};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub use sam_domain::eps::Change as EpsChange;

pub const PROJECT_VIEW_MEDIA_TYPE: &str = "application/vnd.sam.project-view+json";
pub const PROJECT_VIEW_V2_MEDIA_TYPE: &str = "application/vnd.sam.project-view.v2+json";

#[derive(Clone, Serialize, Deserialize)]
pub struct ProjectRevision {
    pub revision: i64,
    pub state: ProjectState,
}

/// One saved version of a shared project, as the server's revision history lists it (Admin > Project Revision History).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionEntry {
    pub revision: i64,
    /// When the version was saved, UTC, "YYYY-MM-DD HH:MM".
    pub saved_at: String,
    /// The account that saved it; None for a version the server made itself.
    pub saved_by: Option<String>,
    /// The connected app that saved it for the account, when one did.
    pub via_app: Option<String>,
    /// That account's name, where the server knows one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The version that was brought back with this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_from: Option<i64>,
}

/// The versions of a shared project, newest first (at most [`REVISION_HISTORY_LIMIT`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionHistory {
    pub project_id: String,
    pub head_revision: i64,
    /// True when older versions exist than the list shows.
    pub more: bool,
    pub revisions: Vec<RevisionEntry>,
}

pub const REVISION_HISTORY_LIMIT: i64 = 200;
/// Changes of one person with less time than this between them are one line of the history.
const ONE_LINE_MINUTES: i64 = 15;

/// One line of a project's history: versions that one person, or one app for them, saved close together. SAM saves as people
/// work, so one line can be many versions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryLine {
    /// The version before the first of them: what the line changed is the difference between this and `last.revision`.
    /// None for the project's first version.
    pub since: Option<i64>,
    pub first_saved_at: String,
    pub last: RevisionEntry,
    pub versions: usize,
}

/// "YYYY-MM-DD HH:MM" as minutes, for comparing two of them.
fn minutes(at: &str) -> Option<i64> {
    chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M").ok().map(|at| at.and_utc().timestamp() / 60)
}

/// The lines of `history`, newest first. A version that was brought back and the project's first one stand alone.
pub fn history_lines(history: &RevisionHistory) -> Vec<HistoryLine> {
    let mut lines: Vec<HistoryLine> = Vec::new();
    for (n, entry) in history.revisions.iter().enumerate() {
        // The oldest version read may have older ones, which are then one number below it.
        let since = history.revisions.get(n + 1).map(|older| older.revision).or((history.more && entry.revision > 1).then(|| entry.revision - 1));
        let joins = lines.last().is_some_and(|line| {
            let near = minutes(&line.first_saved_at).zip(minutes(&entry.saved_at)).is_some_and(|(later, earlier)| (0..ONE_LINE_MINUTES).contains(&(later - earlier)));
            near && since.is_some() && line.last.saved_by == entry.saved_by && line.last.via_app == entry.via_app && line.last.restored_from.is_none() && entry.restored_from.is_none()
        });
        match lines.last_mut() {
            Some(line) if joins => { line.since = since; line.first_saved_at.clone_from(&entry.saved_at); line.versions += 1; }
            _ => lines.push(HistoryLine { since, first_saved_at: entry.saved_at.clone(), last: entry.clone(), versions: 1 }),
        }
    }
    lines
}

/// What one saved version of a shared project changed, or several that follow each other. `changes` is None for the first
/// version there is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionChanges {
    pub project_id: String,
    pub revision: i64,
    pub changes: Option<crate::version_changes::VersionChanges>,
}

/// The digest that identifies a project state; the same text digest `sam-storage` records for a save.
pub fn state_digest(state: &ProjectState) -> Result<String, String> {
    serde_json::to_string(state).map(|payload| sam_domain::sha256(payload.as_bytes())).map_err(|error| error.to_string())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaselineEditRequest {
    pub expected_revision: i64,
    pub operation: BaselineEdit,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BaselineEdit {
    Capture { name: String },
    /// BASELINE-IMPORT (B30 follow-up): the baseline projects of the project's retained source become baselines.
    ImportFromSource,
    Copy {
        source_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Update { id: String },
    /// UI-05 Baselines to Import: only the named baselines of the retained source.
    ImportSelected { names: Vec<String> },
    Rename { id: String, name: String },
    Assign {
        slot: BaselineSlot,
        #[serde(deserialize_with = "Option::deserialize")]
        baseline_id: Option<String>,
    },
}

#[derive(Serialize, Deserialize)]
pub struct BaselineEditReceipt {
    pub revision: i64,
    pub baseline_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaselineRestoreRequest {
    pub expected_revision: i64,
    pub baseline_id: String,
    pub destination_id: String,
}

#[derive(Serialize, Deserialize)]
pub struct BaselineRestoreReceipt {
    pub owner_revision: i64,
    pub restored_project_id: String,
    pub restored_revision: i64,
}

/// A review carries the exact request and all visible results, with input pins
/// in place of frozen project documents.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupLevelingReview {
    pub request: GroupLevelingRequest,
    pub options: SavedLevelingOptions,
    pub reports: BTreeMap<String, LevelingReport>,
    pub state_sha256: BTreeMap<String, String>,
    pub guard_source_sha256: String,
}

impl GroupLevelingReview {
    pub fn from_proposal(proposal: &GroupLevelingProposal) -> Self {
        Self {
            request: proposal.request.clone(),
            options: proposal.options.clone(),
            reports: proposal.reports.clone(),
            state_sha256: proposal.inputs.iter().map(|input|
                (input.project_id.clone(), input.state_sha256.clone())).collect(),
            guard_source_sha256: proposal.guard_source_sha256.clone(),
        }
    }

    pub fn confirmation(&self) -> Result<PreviewCommit<GroupLevelingRequest>, String> {
        Ok(PreviewCommit {
            request: self.request.clone(),
            preview_sha256: sam_domain::sha256(&crate::json(self)?),
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenGroupRequest {
    pub projects: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct ProjectCatalog {
    pub projects: Vec<CatalogProject>,
    pub eps_nodes: Vec<CatalogNode>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ManagedEps {
    pub directory: sam_domain::eps::Directory,
    pub projects: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct CatalogProject {
    pub id: String,
    pub name: String,
    pub revision: i64,
    pub editor_grant: bool,
    pub eps: Option<CatalogNodeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dates: Option<CatalogDates>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creation: Option<sam_domain::planner_profiles::ProjectCreation>,
    /// Project status and responsible manager (OBS element ID) for the Projects window.
    /// Older servers omit them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manager: Option<String>,
    /// Who shared the project with this account, for "Shared with me"; None for the account's own and the team's projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_by: Option<String>,
    /// When the latest version was saved, UTC "YYYY-MM-DD HH:MM", and by whom (an app names itself). Servers from 0.5 say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<(String, String)>,
    /// Who has the project open now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub here: Vec<String>,
    /// `creation` is this server's own time, in UTC. A time from the file the project came from is as its planner wrote it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub created_utc: bool,
    /// The SHA-256 of the file it last came from, and whether nobody has worked on it here since. Servers from 0.5.8 say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untouched: bool,
}

/// A project that came from somebody's own computer, as the server keeps it now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BroughtIn {
    pub project_id: String,
    pub revision: i64,
    pub name: String,
}

pub use sam_exchange::project_creation;
/// How a stored file spells text.
pub use sam_exchange::TextEncoding;

#[derive(Serialize, Deserialize)]
pub struct CatalogDates {
    pub planned_start: String,
    pub data_date: String,
    pub must_finish_by: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct CatalogNode {
    pub id: CatalogNodeId,
    pub name: String,
    pub parent_source_id: Option<String>,
    /// The node's saved place among its siblings (EPS-3); none sorts after the placed ones, by ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<i32>,
}

#[derive(Serialize, Deserialize)]
pub struct CatalogNodeId {
    pub source_namespace: String,
    pub source_id: String,
}

#[derive(Serialize, Deserialize)]
pub struct GroupProject {
    pub project: ProjectRevision,
    pub editable: bool,
    #[serde(default, skip_serializing_if = "sam_domain::baselines::MatchMode::is_default")]
    pub baseline_match: sam_domain::baselines::MatchMode,
}

/// The full response retains its established revision/state representation.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProjectRead {
    Full(Box<ProjectRevision>),
    Scoped(ScopedProjectRevision),
}

impl ProjectRead {
    pub fn revision(&self) -> i64 {
        match self {
            Self::Full(project) => project.revision,
            Self::Scoped(view) => view.revision,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopedProjectRevision {
    pub revision: i64,
    pub project_view: ScopedProject,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopedProject {
    pub id: String,
    pub name: String,
    pub data_date: String,
    pub schedule: SavedSchedule,
    pub activities: Vec<ScopedActivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained_activity_text: Option<ScopedActivityText>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "status", content = "fields", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScopedActivityText {
    Available(ActivityTextFields),
    Unavailable,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedSchedule {
    Current,
    PriorOptions,
    Unscheduled,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopedActivity {
    pub id: String,
    pub name: String,
    pub wbs: String,
    pub status: String,
    pub original_duration_hours: Hours,
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
    pub early_start: Option<String>,
    pub early_finish: Option<String>,
    pub late_start: Option<String>,
    pub late_finish: Option<String>,
    pub total_float_hours: Option<String>,
    pub free_float_hours: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_external_relationships: Option<bool>,
}

/// Project only the authenticated project's own fields from a verified saved session.
pub fn project_view(session: &Session, include_retained_text: bool) -> ScopedProjectRevision {
    let state = session.state();
    let document = session.document();
    let project = &document.input.project;
    let schedule = if state.calculation.is_some() {
        SavedSchedule::Current
    } else if state.prior_options_schedule_v1.is_some() {
        SavedSchedule::PriorOptions
    } else {
        SavedSchedule::Unscheduled
    };
    let rows: BTreeMap<_, _> = state.displayed_calculation().into_iter()
.flat_map(|calculation| &calculation.activities)
.filter(|row| row.key.project == project.id)
.map(|row| (row.key.activity.as_str(), &row.values))
.collect();
    let external = crate::external_report::linked_activities(document);
    let activities = document.input.activities.iter().map(|activity| {
        let dates = rows.get(activity.id.as_str());
        let value = |key: &str| dates.and_then(|row| row.get(key))
.filter(|value| !value.is_empty()).cloned();
        ScopedActivity {
            id: activity.id.clone(),
            name: document.activity_names[&activity.id].clone(),
            wbs: activity.wbs.clone(),
            status: activity.status.clone(),
            original_duration_hours: activity.duration_hours,
            actual_start: activity.actual_start.clone(),
            actual_finish: activity.actual_finish.clone(),
            early_start: value("early_start_date"),
            early_finish: value("early_end_date"),
            late_start: value("late_start_date"),
            late_finish: value("late_end_date"),
            total_float_hours: value("total_float_hr_cnt"),
            free_float_hours: value("free_float_hr_cnt"),
            has_external_relationships: Some(external.contains(activity.id.as_str())),
        }
    }).collect();
    let retained_activity_text = document.source_xer.as_ref().filter(|_| include_retained_text)
.map(|source| match source_activity_fields::read_for_project(source, &project.id) {
            Ok(fields) => ScopedActivityText::Available(fields),
            Err(_) => ScopedActivityText::Unavailable,
        });
    ScopedProjectRevision {
        revision: session.revision(),
        project_view: ScopedProject {
            id: project.id.clone(),
            name: document.name.clone(),
            data_date: project.data_date.clone(),
            schedule,
            activities,
            retained_activity_text,
        },
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditScheduleRequest {
    pub expected_revision: i64,
    pub activity_id: String,
    pub duration_hours: Hours,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleRequest {
    pub expected_revision: i64,
    pub edit: Option<DurationEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<sam_domain::schedule::ScheduleSettings>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurationEdit {
    pub activity_id: String,
    pub duration_hours: Hours,
}

impl From<EditScheduleRequest> for ScheduleRequest {
    fn from(request: EditScheduleRequest) -> Self {
        Self {
            expected_revision: request.expected_revision,
            edit: Some(DurationEdit { activity_id: request.activity_id, duration_hours: request.duration_hours }),
            data_date: None,
            options: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchedulePreview {
    pub project: ProjectRevision,
    pub preview_sha256: String,
}

pub fn closed_peer_ids(document: &ProjectDocument) -> BTreeSet<&str> {
    closed_peer_ids_with_settings(document, &document.settings)
}

pub fn closed_peer_ids_with_settings<'a>(
    document: &'a ProjectDocument, settings: &sam_domain::schedule::ScheduleSettings,
) -> BTreeSet<&'a str> {
    if settings.ignore_external_relationships {
        return BTreeSet::new();
    }
    let owner = document.input.project.id.as_str();
    document.interproject_relationships.iter()
.flat_map(|link| [&link.predecessor.project, &link.successor.project])
.map(String::as_str).filter(|id| *id != owner).collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewCommit<T> {
    pub request: T,
    pub preview_sha256: String,
}

/// A shared EPS change under review. `new_nodes` names the node IDs the author means to create.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EpsRequest {
    pub change: EpsChange,
    #[serde(default)]
    pub new_nodes: Vec<String>,
}

/// The server's Preview of a shared EPS change: the directory it would save and the plain-words lines.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EpsPreview {
    pub namespace: String,
    pub before: sam_domain::eps::Directory,
    pub after: sam_domain::eps::Directory,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

/// Bind the namespace, the request and the exact directory it produces.
pub fn eps_preview_identity(
    namespace: &str, request: &EpsRequest, before: &sam_domain::eps::Directory, after: &sam_domain::eps::Directory,
) -> Result<String, String> {
    let mut input = serde_json::to_value(("sam-shared-eps-preview-v1", namespace, request, before, after))
.map_err(|error| error.to_string())?;
    input.sort_all_objects();
    let bytes = serde_json::to_vec(&input).map_err(|error| error.to_string())?;
    Ok(sam_domain::sha256(&bytes))
}

/// Bind project identities, input revisions and the complete staged payloads.
/// Object keys are canonicalized so the identity does not depend on map insertion order.
pub fn preview_identity<'a>(
    projects: impl IntoIterator<Item = (i64, &'a ProjectState)>,
) -> Result<String, String> {
    let mut projects: Vec<_> = projects.into_iter().collect();
    projects.sort_by(|a, b| a.1.document.input.project.id.cmp(&b.1.document.input.project.id));
    let mut input = serde_json::to_value(("sam-shared-schedule-preview-v1", projects))
.map_err(|error| error.to_string())?;
    // N19: who changed a constraint description and when are recorded at staging, so a Commit that restages
    // later (and the saved state the desktop checks after it) matches the Preview on everything else.
    for project in input.get_mut(1).and_then(serde_json::Value::as_array_mut).into_iter().flatten() {
        if let Some(document) = project.get_mut(1).and_then(|state| state.get_mut("document")) {
            sam_domain::activity_details::neutral_audit(document);
        }
    }
    input.sort_all_objects();
    let bytes = serde_json::to_vec(&input).map_err(|error| error.to_string())?;
    Ok(sam_domain::sha256(&bytes))
}

/// Projects exposed by a saved state, with the required original packet hashes
/// for peers whose raw content is included.
/// One question to the site (progress_sheet::phone), as the planner's window lists it. Times are UTC, "YYYY-MM-DD HH:MM".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressLink {
    pub id: i64,
    /// Whom it was sent to, as the planner named them.
    pub person: String,
    pub asked: String,
    pub ends: String,
    pub activities: usize,
    /// The secret of its address; none when it was stopped or has ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<String>,
    /// How many of the activities have an answer.
    #[serde(default)]
    pub answers: usize,
    /// A planner has looked the answers over; new answers come after that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub taken: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ProgressLinkChange {
    Ask { person: String, activities: crate::progress_sheet::ActivityChoice },
    /// The link no longer works. What was answered stays.
    Stop { id: i64 },
    /// The answers were looked over; they are no longer waiting.
    Taken { id: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressLinks {
    pub links: Vec<ProgressLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The one just made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<i64>,
}

pub fn project_read_scope(state: &ProjectState) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let owner = &state.document.input.project.id;
    let mut projects = BTreeMap::new();
    extend_read_scope(&mut projects, &state.document, state.calculation.as_ref())?;
    if let Some(prior) = &state.prior_options_schedule_v1 {
        extend_calculation_scope(&mut projects, &prior.calculation);
    }
    if let Some(group) = state.leveling_options.as_ref().and_then(|options| options.open_group.as_ref()) {
        for id in &group.member_ids {
            projects.entry(id.clone()).or_default();
        }
    }
    if let Some(accepted) = &state.accepted_leveling {
        let proposal = &accepted.proposal;
        if let Some(group) = &proposal.open_group {
            for input in &group.inputs {
                let document: ProjectDocument =
                    sam_domain::strict_json::parse(input.document_json.as_bytes())?;
                if document.input.project.id != input.project_id {
                    return Err("Frozen Level member identity mismatch.".into());
                }
                projects.entry(input.project_id.clone()).or_default();
                extend_read_scope(&mut projects, &document, None)?;
            }
        }
        if !proposal.closed_project_demand.is_empty() {
            let request: sam_domain::leveling::LevelingRequest =
                sam_domain::strict_json::parse(proposal.request_json.as_bytes())?;
            let sources = request.closed_projects.ok_or("Frozen Level demand is missing source identities.")?;
            for peer in sources.projects {
                projects.entry(peer.project_id).or_default().insert(peer.xer_sha256);
            }
        }
    }
    for (id, baseline) in &state.baselines {
        let content = baseline.read(id, owner)?;
        if let Some(source) = &baseline.inherited_from {
            projects.entry(source.clone()).or_default();
        }
        if let Some(source) = &baseline.converted_from {
            projects.entry(source.clone()).or_default();
        }
        extend_read_scope(&mut projects, &content.document, content.calculation.as_ref())?;
    }
    // Frozen snapshots name projects by the IDs they had when captured: this project under an earlier
    // ID (its own capsules' `captured_as`), a renamed source under its earlier ID, and projects of the retained file
    // whose ID changed since import. Each is read as the project it is now.
    let mut aliases: BTreeMap<&str, &str> = state.document.source_project_ids.iter().map(|(file, sam)| (file.as_str(), sam.as_str())).collect();
    for capsule in state.baselines.values() {
        if let Some(captured) = &capsule.captured_as {
            aliases.insert(captured.as_str(), capsule.inherited_from.as_deref().unwrap_or(owner));
        }
    }
    let mut current: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (id, origins) in projects {
        current.entry(aliases.get(id.as_str()).map_or(id.clone(), |now| (*now).to_owned())).or_default().extend(origins);
    }
    current.remove(owner);
    Ok(current)
}

/// The Project IDs a retained file names, once its checksum was compared. A server asks at every read and every save, and the
/// file does not change.
fn projects_in_file(source: &sam_domain::workspace::XerSource) -> Result<std::sync::Arc<Vec<String>>, String> {
    static IDS: sam_domain::recent::Recent<std::sync::Arc<Vec<String>>> = sam_domain::recent::Recent::new();
    if let Some(ids) = IDS.get(&source.sha256, &source.encoding) { return Ok(ids); }
    let (xer, _) = XerDocument::parse_as_compat_loads(source.bytes.clone(), TextEncoding::parse(&source.encoding)?)?;
    let table = xer.table("PROJECT")?;
    let code = table.field("proj_short_name")?;
    let ids = std::sync::Arc::new(table.rows.iter().map(|row| row[code].clone()).collect::<Vec<_>>());
    IDS.put(&source.sha256, source.encoding.clone(), 0, ids.clone());
    Ok(ids)
}

fn extend_read_scope(
    projects: &mut BTreeMap<String, BTreeSet<String>>,
    document: &ProjectDocument,
    calculation: Option<&CalculatedSchedule>,
) -> Result<(), String> {
    for source in [&document.source_xer, &document.original_source_xer].into_iter().flatten() {
        if sam_domain::sha256(&source.bytes) != source.sha256 {
            return Err("Retained shared XER checksum mismatch".into());
        }
        for code in projects_in_file(source)?.iter() {
            // The file's Project ID, read as the project's SAM ID when that changed since import.
            let project = document.sam_project_id(code);
            if project != document.input.project.id {
                projects.entry(project.to_owned()).or_default().insert(source.sha256.clone());
            }
        }
    }
    for link in &document.interproject_relationships {
        for endpoint in [&link.predecessor, &link.successor] {
            projects.entry(endpoint.project.clone()).or_default();
        }
    }
    if let Some(calculation) = calculation {
        extend_calculation_scope(projects, calculation);
    }
    Ok(())
}

fn extend_calculation_scope(projects: &mut BTreeMap<String, BTreeSet<String>>, calculation: &CalculatedSchedule) {
    if let Some(finishes) = &calculation.open_project_finishes_v1 {
        for project in finishes.keys() {
            projects.entry(project.clone()).or_default();
        }
    }
    if let Some(linked) = &calculation.linked_schedule_v1 {
        for peer in &linked.peers {
            projects.entry(peer.input.project.id.clone()).or_default();
        }
    }
    if let Some(links) = &calculation.closed_links_v1 {
        for link in links {
            for endpoint in [&link.relationship.predecessor, &link.relationship.successor] {
                projects.entry(endpoint.project.clone()).or_default();
            }
        }
    }
}

/// Apply the same General-tab edit and Schedule commands used by the local UI.
/// The caller saves the returned state with a compare-and-swap on the same revision.
pub fn edit_and_schedule(
    current: ProjectRevision,
    request: EditScheduleRequest,
) -> Result<ProjectState, String> {
    schedule_project(current, request.into(), BTreeMap::new())
}

pub fn schedule_project(
    current: ProjectRevision,
    request: ScheduleRequest,
    peers: BTreeMap<String, ProjectRevision>,
) -> Result<ProjectState, String> {
    if current.revision != request.expected_revision {
        return Err("The project has changed. Reopen it before retrying the edit.".into());
    }
    let mut session = Session::from_persisted_state(current.state, current.revision)?;
    if let Some(settings) = request.options {
        session.stage_schedule_options(settings)?;
    }
    if let Some(edit) = request.edit {
        stage_duration(&mut session, &edit.activity_id, edit.duration_hours)?;
    }
    let peers = peers.into_iter().map(|(id, peer)| {
        Session::from_persisted_state(peer.state, peer.revision).map(|session| (id, session))
    }).collect::<Result<BTreeMap<_, _>, _>>()?;
    session.schedule_with_peer_events(request.data_date.as_deref(), |document| {
        crate::closed_project::capture_with(document, |link, endpoint| {
            peers.get(&endpoint.project).map(|peer| crate::closed_project::peer_events(document, link, peer)).transpose()
        })
    })?;
    Ok(session.state)
}

/// Stage the pilot edit with the same command on both sides of the LAN connection.
pub fn stage_duration(
    session: &mut Session,
    activity_id: &str,
    duration_hours: Hours,
) -> Result<(), String> {
    let document = session.document();
    let activity = document
.input
.activities
.iter()
.find(|activity| activity.id == activity_id)
.ok_or("Unknown activity")?;
    let name = document
.activity_names
.get(&activity.id)
.cloned()
.unwrap_or_else(|| activity.id.clone());
    let edit = Command::UpsertActivityPrecise {
        previous_id: Some(activity.id.clone()),
        id: activity.id.clone(),
        name,
        wbs: activity.wbs.clone(),
        duration_hours,
        activity_type: None,
    };
    session.execute_local_resource_review(edit)
}
