//! The exact context and state approved by a New Project review.
use crate::{admin_preferences::Preferences, eps, obs, workspace::ProjectState};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// Present for an EPS directory on a shared server.
    pub namespace: Option<String>,
    pub node: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: String,
    pub name: String,
    pub planned_start: String,
    pub confirmed_start: String,
    pub must_finish_by: Option<String>,
    pub placement: Option<Placement>,
    pub manager: Option<String>,
    pub rate_type: u8,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub project: String,
    pub revision: i64,
}

pub fn preview(
    request: &Request, state: &ProjectState, eps: &eps::Directory,
    obs: &obs::Directory, preferences: &Preferences,
) -> Result<Preview, String> {
    let project = &state.document.input.project;
    let record = crate::project_record::effective(&state.document);
    if request.planned_start.is_empty() || request.planned_start != request.confirmed_start {
        return Err("Confirm the displayed Planned Start before reviewing the project.".into());
    }
    if request.id != project.id || request.name != state.document.name
        || request.planned_start != project.planned_start || request.planned_start != project.data_date
        || request.must_finish_by != project.must_finish_by
        || request.rate_type != record.default_rate_type.unwrap_or(1)
        || request.manager.as_ref() != record.responsible_managers.get("project")
    {
        return Err("The prepared project differs from the wizard.".into());
    }
    // The new project's IDs fit Admin Preferences, ID Lengths.
    preferences.settings.id_lengths.check_new_ids(None, &state.document)?;
    let eps_name = request.placement.as_ref().map(|placement| {
        eps.nodes.get(&placement.node)
.map(|node| format!("{} ({})", node.name, placement.node))
.ok_or("The chosen EPS node no longer exists.")
    }).transpose()?;
    let manager = request.manager.as_ref().map(|id| {
        obs.nodes.get(id).map(|element| format!("{} ({id})", element.name))
.ok_or("The chosen responsible manager no longer exists.")
    }).transpose()?;
    let rate = request.rate_type.checked_sub(1)
.and_then(|index| preferences.settings.rate_types.get(usize::from(index)))
.ok_or("Choose a rate type from 1 to 5.")?;
    let lines = vec![
        format!("Project {} · {}", request.id, request.name),
        format!("EPS: {}", eps_name.as_deref().unwrap_or("Unplaced")),
        format!("Planned Start and initial Data Date: {}", request.planned_start),
        format!("Must Finish By: {}", request.must_finish_by.as_deref().unwrap_or("None")),
        format!("Responsible Manager: {}", manager.as_deref().unwrap_or("Unassigned")),
        format!("Default Rate Type: {rate}"),
    ];
    let mut value = serde_json::to_value((
        "sam-new-project-v1", request, state, eps.revision, obs.revision, preferences.revision, &lines,
)).map_err(|e| e.to_string())?;
    value.sort_all_objects();
    Ok(Preview { lines, preview_sha256: crate::sha256(&serde_json::to_vec(&value).map_err(|e| e.to_string())?) })
}
