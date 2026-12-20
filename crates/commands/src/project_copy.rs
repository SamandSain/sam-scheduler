//! Reviewed project copy and project delete in a standalone workspace (STRUCTURE-015 part 1).
//!
//! Copy: Preview lists, per part of the project, what the copy carries and what stays with the source;
//! Commit stores the copy (same EPS node, one transaction) only if the source and the Preview still hold.
//! Delete: Preview lists what goes with the project and every reason it is refused (a lock, relationships
//! from other projects); Commit deletes it, its history, its EPS placement and its calendar bindings together.
//! The part lists come from `sam_storage::project_copy`, which destructures the project types exhaustively.
use crate::{Result, Session, input_fingerprint, lan::PreviewCommit, new_project_identity, verify_saved_calculation};
#[cfg(feature = "local-store")]
use sam_storage::{Workspace, project_copy::{CopyOptions, Part}};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Options {
    #[serde(default)]
    pub baselines: bool,
    #[serde(default)]
    pub resources: bool,
    #[serde(default)]
    pub finance: bool,
    #[serde(default)]
    pub codes_and_fields: bool,
    #[serde(default)]
    pub notes_and_details: bool,
    #[serde(default)]
    pub issues: bool,
}

impl From<Options> for CopyOptions {
    fn from(o: Options) -> Self {
        Self { baselines: o.baselines, resources: o.resources, finance: o.finance, codes_and_fields: o.codes_and_fields, notes_and_details: o.notes_and_details, issues: o.issues }
    }
}

impl Options {
    pub fn all() -> Self {
        Self { baselines: true, resources: true, finance: true, codes_and_fields: true, notes_and_details: true, issues: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CopyRequest {
    pub source: String,
    pub new_id: String,
    pub new_name: String,
    #[serde(default)]
    pub options: Options,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PartLine {
    pub label: String,
    pub count: usize,
    pub copied: bool,
    pub reason: String,
}

impl From<&Part> for PartLine {
    fn from(p: &Part) -> Self {
        Self { label: p.label.into(), count: p.count, copied: p.copied, reason: p.reason.into() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CopyPreview {
    pub source_revision: i64,
    pub parts: Vec<PartLine>,
    /// Whether the copy keeps the source's saved schedule dates or must be scheduled again.
    pub schedule: String,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CopyReceipt {
    pub project: String,
    pub revision: i64,
    pub source: String,
    pub source_revision: i64,
}

struct Built {
    copy: sam_domain::workspace::ProjectState,
    source_revision: i64,
    source_digest: String,
    parts: Vec<Part>,
    schedule: String,
}

fn identity(tag: &str, request: &impl Serialize, revision: i64, digest: &str, lines: &impl Serialize) -> Result<String> {
    let mut input = serde_json::to_value((tag, request, revision, digest, lines)).map_err(|e| e.to_string())?;
    input.sort_all_objects();
    Ok(sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?))
}

#[cfg(feature = "local-store")]
fn build(workspace: &Workspace, request: &CopyRequest) -> Result<Built> {
    let taken = workspace.list()?.iter().any(|p| p.id == request.new_id);
    // A new project's ID fits Admin Preferences, ID Lengths.
    workspace.admin_preferences()?.settings.id_lengths.check(sam_domain::admin_preferences::IdKind::Project, &request.new_id)?;
    let record = workspace.load(&request.source)?;
    build_from(taken, &record.state, record.revision, request)
}

/// The copy of a stored project state, wherever the state came from (a standalone workspace or SAM's server).
/// `new_id_taken` says whether the store already holds a project with the copy's ID.
fn build_from(new_id_taken: bool, source_state: &sam_domain::workspace::ProjectState, source_revision: i64, request: &CopyRequest) -> Result<Built> {
    new_project_identity(&request.new_id)?;
    let name = request.new_name.as_str();
    if name.trim().is_empty() || name.len() > 256 {
        return Err("The copy needs a name of at most 256 characters.".into());
    }
    if name.chars().any(char::is_control) {
        return Err("The copy's name holds a control character (a line break, tab or similar). Use plain letters, digits and punctuation.".into());
    }
    if request.new_id == request.source {
        return Err("A copy needs a project ID different from the source project's.".into());
    }
    if new_id_taken {
        return Err(format!("Project {} already exists in this workspace. Nothing would be copied.", request.new_id));
    }
    let source_digest = sam_storage::state_digest(source_state)?;
    let mut source = source_state.clone();
    // The retained source file names the project; the copy's file names the copy.
    sam_exchange::source_names::restore_project_source(&mut source.document, &request.new_id, name)?;
    let (mut copy, parts) = sam_storage::project_copy::copy_state(&source, &request.new_id, name, request.options.into())?;
    let schedule = carry_schedule(source_state, &mut copy)?;
    // The same validators a stored project passes, so a Preview that succeeds can be committed.
    Session::new(copy.document.clone())?;
    sam_storage::project_copy::check_copy(&copy)?;
    Ok(Built { copy, source_revision, source_digest, parts, schedule })
}

/// Keep the source's saved single-project schedule on the copy only if the engine reproduces it for the copy.
fn carry_schedule(source: &sam_domain::workspace::ProjectState, copy: &mut sam_domain::workspace::ProjectState) -> Result<String> {
    let Some(saved) = &source.calculation else {
        return Ok("The source has no saved schedule; the copy has none either.".into());
    };
    if saved.open_project_finishes_v1.is_some() || saved.linked_schedule_v1.is_some() || saved.closed_links_v1.is_some() {
        return Ok("The source's saved schedule belongs to a group of linked projects; schedule the copy before relying on its dates.".into());
    }
    let mut saved = saved.clone();
    let id = copy.document.input.project.id.clone();
    for activity in &mut saved.activities {
        activity.key.project.clone_from(&id);
    }
    saved.input_sha256 = input_fingerprint(&copy.document)?;
    saved.settings_sha256 = sam_domain::sha256(&crate::json(&copy.document.settings)?);
    saved.engine_source_sha256 = sam_engine::source_hash();
    if let Some(transition) = &mut saved.transition_v1 {
        let mut before = copy.document.clone();
        for activity in &mut before.input.activities {
            if let Some(prior) = transition.before_activities.get(&activity.id) {
                *activity = prior.clone();
            }
        }
        transition.before_input_sha256 = input_fingerprint(&before)?;
    }
    if crate::current(&copy.document, &saved)? && verify_saved_calculation(&copy.document, &saved)? == Some(true) {
        copy.calculation = Some(saved);
        Ok("The copy keeps the source's saved schedule dates, verified for the copy.".into())
    } else {
        Ok("The source's saved schedule could not be reproduced for the copy (for example because resources were left out); schedule the copy before relying on its dates.".into())
    }
}

fn copy_lines(request: &CopyRequest, built: &Built) -> Vec<String> {
    let mut lines = vec![format!(
        "Copy project {} (revision {}) as {} \"{}\" in the same EPS node.",
        request.source, built.source_revision, request.new_id, request.new_name
)];
    for part in &built.parts {
        lines.push(if part.copied {
            format!("Copied: {} ({})", part.label, part.count)
        } else if part.count > 0 {
            format!("Not copied: {} ({}), {}", part.label, part.count, part.reason)
        } else {
            continue;
        });
    }
    lines.push(built.schedule.clone());
    lines
}

#[cfg(feature = "local-store")]
pub fn copy_preview(workspace: &Workspace, request: &CopyRequest) -> Result<CopyPreview> {
    let built = build(workspace, request)?;
    preview_of(request, &built, &[])
}

fn preview_of(request: &CopyRequest, built: &Built, notes: &[String]) -> Result<CopyPreview> {
    let mut lines = copy_lines(request, built);
    lines.extend(notes.iter().cloned());
    let parts: Vec<PartLine> = built.parts.iter().map(PartLine::from).collect();
    // A preview with no notes keeps the identity it always had.
    let preview_sha256 = if notes.is_empty() {
        identity("sam-project-copy-preview-v1", request, built.source_revision, &built.source_digest, &(&parts, &built.schedule))?
    } else {
        identity("sam-project-copy-preview-v1", request, built.source_revision, &built.source_digest, &(&parts, &built.schedule, notes))?
    };
    Ok(CopyPreview { source_revision: built.source_revision, parts, schedule: built.schedule.clone(), lines, preview_sha256 })
}

/// The copy Preview of a project held somewhere other than a workspace file (SAM's server, STRUCTURE-015 part 2).
/// `notes` are extra lines the store adds (where the copy is placed); they are part of the Preview's identity.
/// Returns the Preview and the project state to store when it is committed.
pub fn copy_preview_from_state(
    new_id_taken: bool, source: &sam_domain::workspace::ProjectState, source_revision: i64, request: &CopyRequest, notes: &[String],
) -> Result<(CopyPreview, sam_domain::workspace::ProjectState)> {
    let built = build_from(new_id_taken, source, source_revision, request)?;
    let preview = preview_of(request, &built, notes)?;
    Ok((preview, built.copy))
}

/// Store the reviewed copy. The Preview is recomputed from what is stored now; if it differs from the one
/// the author approved, nothing is stored.
#[cfg(feature = "local-store")]
pub fn copy_commit(workspace: &mut Workspace, commit: PreviewCommit<CopyRequest>) -> Result<CopyReceipt> {
    let built = build(workspace, &commit.request)?;
    let parts: Vec<PartLine> = built.parts.iter().map(PartLine::from).collect();
    let current = identity("sam-project-copy-preview-v1", &commit.request, built.source_revision, &built.source_digest, &(&parts, &built.schedule))?;
    if current != commit.preview_sha256 {
        return Err("The project or the copy settings changed since this Preview. Review the copy again. Nothing was copied.".into());
    }
    let revision = workspace.create_project_copy(&commit.request.source, built.source_revision, &built.copy)?;
    Ok(CopyReceipt { project: commit.request.new_id, revision, source: commit.request.source, source_revision: built.source_revision })
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DeleteRequest {
    pub project: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeletePreview {
    pub revision: i64,
    pub name: String,
    pub history_revisions: usize,
    pub removed: Vec<PartLine>,
    pub refusals: Vec<String>,
    pub stays_elsewhere: Vec<String>,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeleteReceipt {
    pub project: String,
    pub revisions_removed: usize,
    pub placement_removed: bool,
    pub calendar_bindings_released: usize,
}

/// What a store knows about a project's deletion beyond the project itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeleteFacts {
    pub revision: i64,
    pub name: String,
    /// Stored revisions that go with the project.
    pub history: usize,
    /// Each reason the delete is refused; empty means it may proceed.
    pub refusals: Vec<String>,
    /// Baseline snapshots in other projects restored from this one; they keep their own copy and stay.
    pub inherited_elsewhere: Vec<String>,
    /// The EPS node the project is placed in, if any.
    pub placement: Option<String>,
    pub calendar_bindings: Vec<String>,
    /// Global resources the project is bound to (SAM's server only).
    pub resource_bindings: Vec<String>,
}

#[cfg(feature = "local-store")]
pub fn delete_preview(workspace: &Workspace, request: &DeleteRequest) -> Result<DeletePreview> {
    let plan = workspace.plan_project_delete(&request.project)?;
    let state = workspace.load(&request.project)?.state;
    delete_preview_from_facts(request, DeleteFacts {
        revision: plan.revision, name: plan.name, history: plan.history, refusals: plan.refusals,
        inherited_elsewhere: plan.inherited_elsewhere, placement: plan.placement, calendar_bindings: plan.calendar_bindings,
        resource_bindings: Vec::new(),
    }, &state)
}

/// The delete Preview from the facts a store gathered (SAM's server gathers them from PostgreSQL).
pub fn delete_preview_from_facts(request: &DeleteRequest, plan: DeleteFacts, state: &sam_domain::workspace::ProjectState) -> Result<DeletePreview> {
    let digest = sam_storage::state_digest(state)?;
    let removed: Vec<PartLine> = sam_storage::project_copy::inventory(state).iter()
.map(|(label, count)| PartLine { label: (*label).into(), count: *count, copied: false, reason: String::new() })
.collect();
    let mut lines = vec![format!(
        "Delete project {} \"{}\" at revision {} with its {} stored revisions. This cannot be undone.",
        request.project, plan.name, plan.revision, plan.history
)];
    lines.extend(removed.iter().map(|r| format!("Removed: {} ({})", r.label, r.count)));
    if let Some(node) = &plan.placement {
        lines.push(format!("Removed from EPS node {node}."));
    }
    if !plan.calendar_bindings.is_empty() {
        lines.push(format!("Released from global calendars: {}.", plan.calendar_bindings.join(", ")));
    }
    if !plan.resource_bindings.is_empty() {
        lines.push(format!("Released from global resources: {}.", plan.resource_bindings.join(", ")));
    }
    if !plan.inherited_elsewhere.is_empty() {
        lines.push(format!("Stays: baseline snapshots in other projects that were restored from this one keep their own copy of the data ({}).", plan.inherited_elsewhere.join(", ")));
    }
    lines.extend(plan.refusals.iter().map(|r| format!("Refused: {r}")));
    let preview_sha256 = identity("sam-project-delete-preview-v1", request, plan.revision, &digest, &(&removed, &plan.refusals, &plan.inherited_elsewhere, &plan.placement, &plan.calendar_bindings, &plan.resource_bindings))?;
    Ok(DeletePreview {
        revision: plan.revision, name: plan.name, history_revisions: plan.history, removed,
        refusals: plan.refusals, stays_elsewhere: plan.inherited_elsewhere, lines, preview_sha256,
    })
}

/// Delete the reviewed project. Nothing is deleted if the Preview no longer holds or it has a refusal.
#[cfg(feature = "local-store")]
pub fn delete_commit(workspace: &mut Workspace, commit: PreviewCommit<DeleteRequest>) -> Result<DeleteReceipt> {
    let current = delete_preview(workspace, &commit.request)?;
    if current.preview_sha256 != commit.preview_sha256 {
        return Err("The project changed since this Preview. Review the delete again. Nothing was deleted.".into());
    }
    let receipt = workspace.delete_project(&commit.request.project, current.revision)?;
    Ok(DeleteReceipt {
        project: receipt.project,
        revisions_removed: receipt.revisions_removed,
        placement_removed: receipt.placement_removed,
        calendar_bindings_released: receipt.calendar_bindings_released,
    })
}
