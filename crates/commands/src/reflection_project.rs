//! A reflection as its own project (CONTROLS-005 part 3). SAM specification: The standard behaviour keeps a reflection as a separate
//! project in the EPS that is opened, scheduled and exported like any project. SAM keeps its reflection inside the
//! source project's state (parts 1 and 2); this publishes the reflection's working copy as a NEW project beside the
//! source, through the reviewed project copy (Preview, exact-hash Commit, EPS placement, same admission checks).
//!
//! The new project is a detached snapshot. The source and its reflection are not written, so Merge and Undo merge
//! work as before. The snapshot starts unscheduled: the source's saved schedule and planned finishes describe the
//! source, not the reflection's changed network.
use crate::{Result, lan::PreviewCommit, project_copy::{CopyPreview, CopyReceipt, CopyRequest, Options, copy_preview_from_state}};
use sam_domain::workspace::ProjectState;
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The project that holds the reflection.
    pub source: String,
    /// The reflection's ID, so the Preview names the reflection it was reviewed for.
    pub reflection: String,
    pub new_id: String,
    pub new_name: String,
    #[serde(default)]
    pub options: Options,
}

impl Request {
    pub fn copy_request(&self) -> CopyRequest {
        CopyRequest { source: self.source.clone(), new_id: self.new_id.clone(), new_name: self.new_name.clone(), options: self.options }
    }
}

/// The source state with the reflection's working copy as its document and nothing that belongs to the source's own
/// schedule. The reflection may be open or merged; an unrecognized reflection record refuses.
pub fn as_copy_source(state: &ProjectState, reflection: &str) -> Result<ProjectState> {
    let Some(found) = sam_domain::reflections::edit_state(&state.reflections)? else {
        return Err("The project has no reflection, so there is nothing to make into a project.".into());
    };
    if found.id != reflection {
        return Err(format!("The project's reflection is {}, not {reflection}.", found.id));
    }
    let mut copy = state.clone();
    copy.document = found.document;
    copy.activity_planned_finishes.clear();
    copy.calculation = None;
    copy.prior_options_schedule_v1 = None;
    Ok(copy)
}

fn notes(state: &ProjectState, request: &Request) -> Result<Vec<String>> {
    let found = sam_domain::reflections::edit_state(&state.reflections)?.ok_or("The project has no reflection.")?;
    Ok(vec![
        format!(
            "The new project is the working copy of reflection {} \"{}\" ({}), not the source. The source and the reflection are not changed.",
            request.reflection, found.name,
            match found.status { sam_domain::reflections::Status::Open => "open", sam_domain::reflections::Status::Merged => "merged" }
),
        "It is a detached snapshot: edits made in the new project do not reach the reflection, and later edits to the reflection do not reach the new project. Merge into the source still runs from the reflection.".into(),
        "It starts unscheduled with no planned finishes; schedule it before relying on its dates.".into(),
    ])
}

/// The Preview and the project state to store, for a project state held anywhere (a workspace or SAM's server).
pub fn stage_from_state(
    new_id_taken: bool, source: &ProjectState, source_revision: i64, request: &Request, extra_notes: &[String],
) -> Result<(CopyPreview, ProjectState)> {
    let swapped = as_copy_source(source, &request.reflection)?;
    let mut all = notes(source, request)?;
    all.extend(extra_notes.iter().cloned());
    copy_preview_from_state(new_id_taken, &swapped, source_revision, &request.copy_request(), &all)
}

#[cfg(feature = "local-store")]
fn build(workspace: &Workspace, request: &Request) -> Result<(CopyPreview, ProjectState, i64)> {
    let taken = workspace.list()?.iter().any(|p| p.id == request.new_id);
    let record = workspace.load(&request.source)?;
    let (preview, state) = stage_from_state(taken, &record.state, record.revision, request, &[])?;
    Ok((preview, state, record.revision))
}

#[cfg(feature = "local-store")]
pub fn preview(workspace: &Workspace, request: &Request) -> Result<CopyPreview> {
    build(workspace, request).map(|(preview, _, _)| preview)
}

/// Store the reviewed project. The Preview is recomputed from what is stored now; if it differs from the one the
/// author approved (the source, the reflection or the settings changed), nothing is stored.
#[cfg(feature = "local-store")]
pub fn commit(workspace: &mut Workspace, approval: PreviewCommit<Request>) -> Result<CopyReceipt> {
    let (preview, state, revision) = build(workspace, &approval.request)?;
    if preview.preview_sha256 != approval.preview_sha256 {
        return Err("The project, its reflection or the settings changed since this Preview. Review it again. Nothing was created.".into());
    }
    let saved = workspace.create_project_copy(&approval.request.source, revision, &state)?;
    Ok(CopyReceipt { project: approval.request.new_id, revision: saved, source: approval.request.source, source_revision: revision })
}
