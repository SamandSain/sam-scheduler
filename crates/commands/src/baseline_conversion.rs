//! Convert closed project heads into capsules and keep their complete histories.
use crate::{
    Session,
    lan::{PreviewCommit, ProjectRevision},
};
use sam_domain::{
    baselines::{Baseline, BaselineContent, BaselineKind},
    workspace::ProjectState,
};
#[cfg(feature = "local-store")]
use sam_storage::{Workspace, project_copy::BaselineConversionSource};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub sources: BTreeMap<String, i64>,
}

impl Request {
    pub fn validate(&self, owner: &str) -> Result<(), String> {
        if self.expected_revision < 1
            || self.sources.is_empty()
            || self.sources.len() > 32
            || self.sources.contains_key(owner)
            || self.sources.values().any(|rev| *rev < 1)
        {
            return Err(
                "Select 1 to 32 distinct, closed, saved projects other than the baseline owner."
.into(),
);
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Converted {
    pub source_id: String,
    pub source_revision: i64,
    pub source_placement: Option<String>,
    pub name: String,
    pub baseline_id: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Preview {
    pub owner_id: String,
    pub owner_revision: i64,
    pub converted: Vec<Converted>,
    pub preview_sha256: String,
}

pub fn stage(
    mut owner: ProjectRevision,
    request: &Request,
    sources: Vec<(ProjectRevision, Option<String>)>,
) -> Result<(ProjectState, Preview), String> {
    let owner_id = owner.state.document.input.project.id.clone();
    request.validate(&owner_id)?;
    if owner.revision != request.expected_revision || sources.len() != request.sources.len() {
        return Err("The conversion source or owner changed. Preview the conversion again.".into());
    }
    let mut converted = Vec::new();
    let mut remaining = request.sources.clone();
    for (source, placement) in sources {
        let id = source.state.document.input.project.id.clone();
        if remaining.remove(&id) != Some(source.revision) {
            return Err(format!("Project {id} changed since it was selected."));
        }
        // The standard Maintain Baselines > Add > convert another project takes the project as it stands: the project's own
        // baselines stay with the retired project (a baseline holds one schedule, not a history), its relationships to
        // other projects are not carried (the copy stands alone), and a leveled project keeps its leveled dates
        //. None of these refuses the conversion.
        let mut state = source.state;
        state.baselines.clear();
        state.baseline_assignments.clear();
        state.document.interproject_relationships.clear();
        if let Some(calc) = state.calculation.as_mut() {
            calc.linked_schedule_v1 = None;
            calc.open_project_finishes_v1 = None;
            calc.closed_links_v1 = None;
        }
        let session = Session::from_persisted_state(state, source.revision)?;
        if session.dirty() {
            return Err(format!(
                "Open, refresh and save project {id} before converting it."
));
        }
        let name = session.document().name.clone();
        crate::name(&name)?;
        if owner
.state
.baselines
.values()
.any(|b| b.raw_name().as_deref() == Some(name.as_str()))
        {
            return Err(format!("A baseline already uses the project name {name}."));
        }
        let mut capsule = Baseline::capture(&BaselineContent {
            kind: BaselineKind::Snapshot,
            name: name.clone(),
            source_revision: source.revision,
            document: session.document().clone(),
            calculation: session.state().calculation.clone(),
            leveled: session.leveled_dates()?,
        })?;
        capsule.display_id = Some(id.clone());
        capsule.converted_from = Some(id.clone());
        let capsule_id = capsule.id();
        capsule.read(&capsule_id, &owner_id)?;
        if owner
.state
.baselines
.insert(capsule_id.clone(), capsule)
.is_some()
        {
            return Err(format!("The baseline for project {id} already exists."));
        }
        converted.push(Converted {
            source_id: id,
            source_revision: source.revision,
            source_placement: placement,
            name,
            baseline_id: capsule_id,
        });
    }
    converted.sort_by(|a, b| a.source_id.cmp(&b.source_id));
    let state_bytes = serde_json::to_vec(&owner.state).map_err(|e| e.to_string())?;
    if state_bytes.len() > crate::MAX_FILE_BYTES as usize {
        return Err("The converted baselines would exceed the 16 MiB project bound.".into());
    }
    let preview_sha256 = sam_domain::sha256(
        &serde_json::to_vec(&(
            "sam_baseline_conversion_v1",
            request,
            &owner_id,
            &converted,
            sam_domain::sha256(&state_bytes),
))
.map_err(|e| e.to_string())?,
);
    let preview = Preview {
        owner_id,
        owner_revision: owner.revision,
        converted,
        preview_sha256,
    };
    Ok((owner.state, preview))
}

#[cfg(feature = "local-store")]
fn stage_workspace(
    workspace: &Workspace,
    owner: &str,
    request: &Request,
) -> Result<(ProjectState, Preview), String> {
    request.validate(owner)?;
    let ids = std::iter::once(owner)
.chain(request.sources.keys().map(String::as_str))
.collect::<Vec<_>>();
    let mut records = workspace
.load_project_group(&ids)?
.into_iter()
.map(|record| ProjectRevision {
            revision: record.revision,
            state: record.state,
        });
    let owner = records.next().ok_or("Missing baseline owner")?;
    let mut sources = Vec::new();
    for project in records {
        let id = &project.state.document.input.project.id;
        let plan = workspace.plan_project_delete(id)?;
        if plan.revision != project.revision || !plan.refusals.is_empty() {
            return Err(format!(
                "Project {id} cannot be converted. {}",
                plan.refusals.join(" ")
));
        }
        sources.push((project, plan.placement));
    }
    stage(owner, request, sources)
}

#[cfg(feature = "local-store")]
pub fn preview_workspace(
    workspace: &Workspace,
    owner: &str,
    request: &Request,
) -> Result<Preview, String> {
    stage_workspace(workspace, owner, request).map(|(_, preview)| preview)
}

#[cfg(feature = "local-store")]
pub fn commit_workspace(
    workspace: &mut Workspace,
    owner: &str,
    approved: &PreviewCommit<Request>,
) -> Result<ProjectRevision, String> {
    let (state, review) = stage_workspace(workspace, owner, &approved.request)?;
    if review.preview_sha256 != approved.preview_sha256 {
        return Err("Baseline conversion Preview mismatch. Review the changes again.".into());
    }
    let sources = review
.converted
.into_iter()
.map(|source| BaselineConversionSource {
            id: source.source_id,
            revision: source.source_revision,
            capsule_id: source.baseline_id,
            placement: source.source_placement,
        })
.collect::<Vec<_>>();
    let revision = workspace.save_baseline_conversion(review.owner_revision, &state, &sources)?;
    Ok(ProjectRevision { revision, state })
}
