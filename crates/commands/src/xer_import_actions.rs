//! EXCHANGE-001 part 4: the import action chosen for each project of an XER file.
//!
//! The standard import wizard lists every project in the file with an Import Action (Create New Project, Update,
//! Replace, Insert under a WBS). SAM keeps only the actions its own storage can carry without guessing:
//!
//! - `create_new`: the project is added; refused when the workspace already holds that project ID (as the
//!   plain import always did).
//! - `replace`: the stored project with that ID is replaced by the imported one as the next revision of the same
//!   project (the group save's expected-revision check applies). Nothing is deleted: the earlier revisions stay in
//!   Revision History and can be restored or exported.
//! - `exclude`: the project is left out of the import. Only a project nothing else in the import links to may be
//!   excluded (the standard "exclude unreferenced"); excluding an endpoint of a kept project's link is refused.
//!
//! Update-in-place, insert under a WBS and the rest of the standard actions are not built.
//! All kept projects are written in one transaction: any refusal leaves the workspace unchanged.
use crate::{obs_import, Result};
use sam_domain::obs::ImportPolicy;
use sam_exchange::project_import::Preview;
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportAction {
    CreateNew,
    Replace,
    Exclude,
}

impl ImportAction {
    pub fn label(self) -> &'static str {
        match self {
            ImportAction::CreateNew => "Create New Project",
            ImportAction::Replace => "Replace Project",
            ImportAction::Exclude => "Exclude from import",
        }
    }
    /// The action a project gets when none is chosen: create it, or (when the ID is stored) replace it.
    /// The plain import has never done the second, so a stored ID with no choice is refused by `plan`.
    pub fn default_for(stored: bool) -> Option<Self> {
        if stored { None } else { Some(ImportAction::CreateNew) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportPlanRow {
    pub project_id: String,
    pub action: ImportAction,
    /// The stored head revision a replacement continues from.
    pub stored_revision: Option<i64>,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportedProject {
    pub project_id: String,
    pub action: ImportAction,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportOutcome {
    pub imported: Vec<ImportedProject>,
    pub excluded: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ImportReview {
    pub rows: Vec<ImportPlanRow>,
    pub policy: ImportPolicy,
    pub obs: Option<obs_import::Preview>,
    pub preview_sha256: String,
}

struct StagedImport {
    rows: Vec<ImportPlanRow>,
    obs: obs_import::LocalStage,
    preview_sha256: String,
}

/// Decide each project's action against what the workspace holds, refusing every combination the standard behaviour would not
/// make sense of. Writes nothing.
pub fn plan(store: &Workspace, previews: &[Preview], choices: &BTreeMap<String, ImportAction>) -> Result<Vec<ImportPlanRow>> {
    let in_file: BTreeSet<&str> = previews.iter().map(|p| p.document.input.project.id.as_str()).collect();
    if let Some(unknown) = choices.keys().find(|id| !in_file.contains(id.as_str())) {
        return Err(format!("Import action chosen for {unknown}, which is not a project in the file."));
    }
    let stored: BTreeMap<String, i64> = store.list()?.into_iter().map(|p| (p.id, p.revision)).collect();
    let mut rows = Vec::with_capacity(previews.len());
    for preview in previews {
        let id = preview.document.input.project.id.clone();
        let revision = stored.get(&id).copied();
        let action = match choices.get(&id).copied().or_else(|| ImportAction::default_for(revision.is_some())) {
            Some(action) => action,
            None => {
                return Err(format!(
                    "Project {id} already exists in this workspace. Choose Replace Project or Exclude from import for it; nothing was imported."
))
            }
        };
        let note = match (action, revision) {
            (ImportAction::CreateNew, Some(_)) => {
                return Err(format!("Project {id} already exists in this workspace, so it cannot be created again. Choose Replace Project or Exclude from import."))
            }
            (ImportAction::Replace, None) => {
                return Err(format!("Project {id} is not in this workspace, so there is nothing to replace. Choose Create New Project or Exclude from import."))
            }
            (ImportAction::Replace, Some(r)) => {
                store.require_local_project_writable(&id)?;
                let next = r.checked_add(1).ok_or("Revision limit reached")?;
                format!("Saved as revision {next} of the stored project; revision {r} stays in Revision History and can be restored.")
            }
            (ImportAction::CreateNew, None) => "Added as a new project.".into(),
            (ImportAction::Exclude, _) => "Left out of the import.".into(),
        };
        rows.push(ImportPlanRow { project_id: id, action, stored_revision: revision, note });
    }
    let excluded: BTreeSet<&str> = rows.iter().filter(|r| r.action == ImportAction::Exclude).map(|r| r.project_id.as_str()).collect();
    for (preview, row) in previews.iter().zip(&rows) {
        if row.action == ImportAction::Exclude {
            continue;
        }
        for link in &preview.report.interproject_relationships {
            for end in [&link.predecessor, &link.successor] {
                if excluded.contains(end.project.as_str()) {
                    return Err(format!(
                        "Project {} cannot be excluded: {} has a relationship to it. Exclude {} too, or keep both.",
                        end.project, row.project_id, row.project_id
));
                }
            }
        }
    }
    if rows.iter().all(|r| r.action == ImportAction::Exclude) {
        return Err("Every project is excluded; nothing to import.".into());
    }
    Ok(rows)
}

pub fn review(
    store: &Workspace,
    previews: &[Preview],
    choices: &BTreeMap<String, ImportAction>,
) -> Result<ImportReview> {
    review_with_policy(store, previews, choices, ImportPolicy::default())
}

pub fn review_with_policy(
    store: &Workspace,
    previews: &[Preview],
    choices: &BTreeMap<String, ImportAction>,
    policy: ImportPolicy,
) -> Result<ImportReview> {
    let staged = stage_review(store, previews, choices, policy)?;
    Ok(ImportReview {
        rows: staged.rows,
        policy,
        obs: staged.obs.into_review_details(),
        preview_sha256: staged.preview_sha256,
    })
}

fn stage_review(
    store: &Workspace,
    previews: &[Preview],
    choices: &BTreeMap<String, ImportAction>,
    policy: ImportPolicy,
) -> Result<StagedImport> {
    let rows = plan(store, previews, choices)?;
    let mut identities = Vec::with_capacity(previews.len());
    for (preview, row) in previews.iter().zip(&rows) {
        let base = if row.action == ImportAction::Replace {
            let current = store.load(&row.project_id)?;
            if Some(current.revision) != row.stored_revision {
                return Err("A destination changed while preparing the import. Preview it again.".into());
            }
            Some(sam_storage::state_digest(&current.state)?)
        } else {
            None
        };
        let result = sam_domain::sha256(&crate::json(&preview.document)?);
        identities.push((&preview.report, base, result));
    }
    let members = previews.iter().zip(&rows)
.filter(|(_, row)| row.action != ImportAction::Exclude)
.map(|(preview, row)| (row.stored_revision.unwrap_or(0), &preview.document));
    let obs = obs_import::stage_local(store, members, policy)?;
    let workspace = store.path().canonicalize().map_err(crate::error)?;
    let preview_sha256 = sam_domain::sha256(&crate::json(&(
        "sam-xer-with-obs-v2",
        workspace,
        &rows,
        choices,
        identities,
        policy,
        &obs.preview().preview_sha256,
))?);
    Ok(StagedImport { rows, obs, preview_sha256 })
}

/// Recheck the displayed Preview, then use its base revisions in one
/// transaction. SQLite rechecks locks and revision pins before publishing.
pub fn commit_reviewed(
    store: &mut Workspace,
    previews: Vec<Preview>,
    choices: &BTreeMap<String, ImportAction>,
    approval: &str,
) -> Result<ImportOutcome> {
    commit_reviewed_with_policy(store, previews, choices, ImportPolicy::default(), approval)
}

pub fn commit_reviewed_with_policy(
    store: &mut Workspace,
    previews: Vec<Preview>,
    choices: &BTreeMap<String, ImportAction>,
    policy: ImportPolicy,
    approval: &str,
) -> Result<ImportOutcome> {
    let staged = approved_import(store, &previews, choices, policy, approval)?;
    commit_plan(store, staged)
}

pub fn commit_reviewed_at(
    path: &Path,
    previews: Vec<Preview>,
    choices: &BTreeMap<String, ImportAction>,
    approval: &str,
) -> Result<ImportOutcome> {
    commit_reviewed_at_with_policy(path, previews, choices, ImportPolicy::default(), approval)
}

/// Validate a CLI approval with a read-only connection before opening the
/// workspace for saving. Commit still checks the revision, OBS and lock pins.
pub fn commit_reviewed_at_with_policy(
    path: &Path,
    previews: Vec<Preview>,
    choices: &BTreeMap<String, ImportAction>,
    policy: ImportPolicy,
    approval: &str,
) -> Result<ImportOutcome> {
    let staged = {
        let read = Workspace::open_read_only(path)?;
        approved_import(&read, &previews, choices, policy, approval)?
    };
    let mut store = Workspace::open(path)?;
    commit_plan(&mut store, staged)
}

fn approved_import(
    store: &Workspace,
    previews: &[Preview],
    choices: &BTreeMap<String, ImportAction>,
    policy: ImportPolicy,
    approval: &str,
) -> Result<StagedImport> {
    let staged = stage_review(store, previews, choices, policy)?;
    if staged.preview_sha256 != approval {
        return Err("Import Preview changed. Review the new Preview before committing. Nothing was imported.".into());
    }
    Ok(staged)
}

/// Apply a configured batch's actions to the exact in-memory preview.
pub fn import_with_actions(
    store: &mut Workspace,
    previews: Vec<Preview>,
    choices: &BTreeMap<String, ImportAction>,
) -> Result<ImportOutcome> {
    let staged = stage_review(store, &previews, choices, ImportPolicy::default())?;
    commit_plan(store, staged)
}

fn commit_plan(store: &mut Workspace, staged: StagedImport) -> Result<ImportOutcome> {
    let mut kept = Vec::new();
    let mut excluded = Vec::new();
    for row in staged.rows {
        if row.action == ImportAction::Exclude {
            excluded.push(row.project_id);
        } else {
            kept.push(row);
        }
    }
    let revisions = staged.obs.save(store)?;
    let imported = kept
.into_iter()
.zip(revisions)
.map(|(row, revision)| ImportedProject { project_id: row.project_id, action: row.action, revision })
.collect();
    Ok(ImportOutcome { imported, excluded })
}
