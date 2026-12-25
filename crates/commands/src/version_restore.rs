//! Bringing an earlier version of a shared project back. It becomes a new version on top of the others, so nothing that was
//! saved since is lost, and the history says which version it was. The server saves it (apps/server/src/history.rs).
//!
//! Some records are changed only through a review of their own: codes of the project, the WBS and the resources, their fields,
//! thresholds, reflections. Those stay as they are today, and `kept` names them. The stored summary stays too, and is not named,
//! because nobody typed it. When today's records do not fit the earlier version, it is refused and nothing changes.
use crate::{Result, Session, lan::state_digest, version_changes::{self, VersionChanges}};
use sam_domain::workspace::ProjectState;
use serde::{Deserialize, Serialize};

/// What restoring would do, for the person who is asked to confirm it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub project_id: String,
    /// The version that comes back.
    pub revision: i64,
    /// The version it was compared with: the latest one.
    pub head_revision: i64,
    /// What would change in the project as it is now.
    pub changes: VersionChanges,
    /// The parts that stay as they are today, in words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    pub preview_sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The version the person sees as the latest.
    pub expected_revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restored {
    pub project_id: String,
    pub restored_from: i64,
    pub revision: i64,
}

/// `old`, saved as `revision`, brought back over `current`, saved as `head`.
pub fn prepare(current: &ProjectState, head: i64, mut old: ProjectState, revision: i64) -> Result<(Preview, ProjectState)> {
    let (now, was) = (&current.document, &old.document);
    if now.native_compat != was.native_compat || now.settings.calculation_rules != was.settings.calculation_rules || now.settings.origin != was.settings.origin {
        return Err("This version is from before the project's calculation rules were changed, so it cannot be brought back as it was. Nothing was changed.".into());
    }
    let mut kept = Vec::new();
    let mut keep = |name: &str, differs: bool| if differs { kept.push(name.to_owned()); };
    keep("Project, WBS and resource codes", now.structure_codes != was.structure_codes);
    keep("Fields of the project, the WBS and the resources", now.subject_udfs != was.subject_udfs);
    keep("Thresholds", now.thresholds != was.thresholds);
    keep("Reflections", current.reflections != old.reflections);
    old.document.structure_codes.clone_from(&now.structure_codes);
    old.document.subject_udfs.clone_from(&now.subject_udfs);
    old.document.thresholds.clone_from(&now.thresholds);
    old.document.settings.default_project.clone_from(&now.settings.default_project);
    old.reflections.clone_from(&current.reflections);
    old.summaries.clone_from(&current.summaries);
    let refused = |why: String| match kept.as_slice() {
        [] => why,
        names => format!("{} stay as they are today, and this version does not fit them: {why} Nothing was changed.", names.join(", ")),
    };
    let same = || "This version is the same as the project is now. Nothing was changed.".to_owned();
    let (state, _) = crate::restored(current, old, revision).map_err(refused)?.ok_or_else(same)?;
    // It must open exactly as a saved project does.
    let state = Session::from_persisted_state(state, revision).map_err(refused)?.state().clone();
    let changes = version_changes::between(current.clone(), state.clone(), None)?;
    if changes.is_empty() { return Err(same()); }
    let project_id = now.input.project.id.clone();
    let preview_sha256 = sam_domain::sha256(format!("{project_id}\n{revision}\n{head}\n{}", state_digest(&state)?).as_bytes());
    Ok((Preview { project_id, revision, head_revision: head, changes, kept, preview_sha256 }, state))
}
