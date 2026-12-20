//! EXCHANGE-001 part 4: the import action chosen for each project of an XER file.
//!
//! The standard import wizard lists every project in the file with an Import Action (Create New Project, Update,
//! Replace, Insert under a WBS). SAM keeps only the actions its own storage can carry without guessing:
//!
//! - `create_new`: the project is added. When the workspace already holds that project ID, the project is added
//!   as a new project under the next free ID made by adding "-1", "-2",... to the file's ID (MGCC, then MGCC-1,
//!   then MGCC-2), so two updates of one project can sit side by side and be compared. Only the ID differs.
//! - `replace`: the stored project with that ID is replaced by the imported one as the next revision of the same
//!   project (the group save's expected-revision check applies). Nothing is deleted: the earlier revisions stay in
//!   Revision History and can be restored or exported.
//! - `exclude`: the project is left out of the import. Only a project nothing else in the import links to may be
//!   excluded (the standard "exclude unreferenced"); excluding an endpoint of a kept project's link is refused.
//!
//! Update-in-place, insert under a WBS and the rest of the standard actions are not built.
//! All kept projects are written in one transaction: any refusal leaves the workspace unchanged.
use crate::{obs_import, Result, Session};
use sam_domain::{obs::ImportPolicy, workspace::ProjectDocument};
use sam_exchange::project_import::Preview;
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}, path::Path};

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
    /// The project's ID in the file (the key of the action choices).
    pub project_id: String,
    /// The ID the project is stored under: the file's ID, or, for Create New Project on an ID the workspace already
    /// holds, the next free copy ID (MGCC-1).
    pub imported_as: String,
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

/// The next free ID for a copy of project `id`: `id-1`, `id-2`,... The first one no stored project and no other
/// project of the import has, ignoring letter case (a Project ID names one project, ignoring case). `taken` holds the
/// IDs in lower case.
pub fn free_copy_id(taken: &BTreeSet<String>, id: &str) -> Result<String> {
    for n in 1..=9999u32 {
        let candidate = format!("{id}-{n}");
        if taken.contains(&candidate.to_lowercase()) {
            continue;
        }
        crate::project_rename::check_project_id(&candidate).map_err(|e| {
            format!("{id} is already in this workspace, and a copy cannot be named {candidate}. {e} Choose Replace Project or Exclude from import for it.")
        })?;
        return Ok(candidate);
    }
    Err(format!("{id} already has 9999 copies in this workspace. Choose Replace Project or Exclude from import for it."))
}

/// `document` with its Project ID changed to `new`, the way Change Project ID does it (the project, its retained source
/// file's working copy, its WBS root, its links to other projects, its baselines). Refused, changing nothing, when a
/// record names the old ID in a way SAM cannot carry.
pub fn rename_document(document: &ProjectDocument, new: &str) -> Result<ProjectDocument> {
    let session = Session::new(document.clone())?;
    let (state, _notes) = crate::project_rename::rename_state(session.state(), new)?;
    Ok(state.document)
}

/// Rename project `index` of a file's projects to `new` and carry the other projects' links to it (the same rename
/// Change Project ID makes). Nothing is stored here.
pub fn rename_copy_in_group(docs: &mut [&mut ProjectDocument], index: usize, new: &str) -> Result<()> {
    let old = docs[index].input.project.id.clone();
    let renamed = rename_document(&*docs[index], new)?;
    *docs[index] = renamed;
    for (j, peer) in docs.iter_mut().enumerate() {
        if j == index {
            continue;
        }
        let state = Session::new((**peer).clone())?;
        if let Some((next, _lines)) = crate::project_rename::carry_peer(state.state(), &old, new)? {
            **peer = next.document;
        }
    }
    Ok(())
}

/// The previews as they will be stored: a project added beside a stored one of the same ID is renamed here, once,
/// before anything is staged, so every part derived from the ID follows (its source file's working copy, WBS root,
/// responsible managers, links, baselines). The other projects of the file that link to it follow too.
fn renamed_previews<'a>(previews: &'a [Preview], rows: &[ImportPlanRow]) -> Result<Cow<'a, [Preview]>> {
    if rows.iter().all(|row| row.imported_as == row.project_id) {
        return Ok(Cow::Borrowed(previews));
    }
    let mut work: Vec<Preview> = previews.to_vec();
    for (i, row) in rows.iter().enumerate() {
        if row.imported_as == row.project_id {
            continue;
        }
        let (old, new) = (row.project_id.as_str(), row.imported_as.as_str());
        {
            let mut docs: Vec<&mut ProjectDocument> = work.iter_mut().map(|p| &mut p.document).collect();
            rename_copy_in_group(&mut docs, i, new)?;
        }
        let report = &mut work[i].report;
        report.project_id = new.to_owned();
        if let Some(map) = report.identity_maps.get_mut("PROJECT") {
            for value in map.values_mut().filter(|value| value.as_str() == old) {
                *value = new.to_owned();
            }
        }
        for link in work.iter_mut().flat_map(|p| p.report.interproject_relationships.iter_mut()) {
            link.rekey_project(old, new);
        }
    }
    Ok(Cow::Owned(work))
}

/// Decide each project's action against what the workspace holds, refusing every combination the standard behaviour would not
/// make sense of. Writes nothing.
#[cfg(feature = "local-store")]
pub fn plan(store: &Workspace, previews: &[Preview], choices: &BTreeMap<String, ImportAction>) -> Result<Vec<ImportPlanRow>> {
    let in_file: BTreeSet<&str> = previews.iter().map(|p| p.document.input.project.id.as_str()).collect();
    if let Some(unknown) = choices.keys().find(|id| !in_file.contains(id.as_str())) {
        return Err(format!("Import action chosen for {unknown}, which is not a project in the file."));
    }
    let stored: BTreeMap<String, i64> = store.list()?.into_iter().map(|p| (p.id, p.revision)).collect();
    // Every ID a new copy may not take, in lower case: the stored projects, every project of the file, and the copy IDs
    // already given in this import.
    let mut taken: BTreeSet<String> = stored.keys().map(|id| id.to_lowercase()).chain(in_file.iter().map(|id| id.to_lowercase())).collect();
    let mut rows = Vec::with_capacity(previews.len());
    for preview in previews {
        let id = preview.document.input.project.id.clone();
        let revision = stored.get(&id).copied();
        let action = match choices.get(&id).copied().or_else(|| ImportAction::default_for(revision.is_some())) {
            Some(action) => action,
            None => {
                return Err(format!(
                    "Project {id} already exists in this workspace. Choose Create New Project (adds a copy as {id}-1), Replace Project or Exclude from import for it; nothing was imported. On the command line use workspace import-xer-actions DB FILE ENCODING CONTEXT.json CHOICES.json, where CHOICES.json holds one choice per project ID, for example {{\"{id}\": \"replace\"}} (create_new, replace or exclude)."
))
            }
        };
        let mut imported_as = id.clone();
        let note = match (action, revision) {
            (ImportAction::CreateNew, Some(_)) => {
                let copy = free_copy_id(&taken, &id)?;
                taken.insert(copy.to_lowercase());
                let note = format!("{id} is already in this workspace, so this copy is added as a new project {copy}.");
                imported_as = copy;
                note
            }
            (ImportAction::Replace, None) => {
                return Err(format!("Project {id} is not in this workspace, so there is nothing to replace. Choose Create New Project or Exclude from import."))
            }
            (ImportAction::Replace, Some(r)) => {
                store.require_local_project_writable(&id)?;
                let next = r.checked_add(1).ok_or("Revision limit reached")?;
                format!("Saved as revision {next} of the stored project; revision {r} stays in Revision History and can be restored. Baselines saved in SAM stay with the project; the import notes say if any cannot be kept.")
            }
            (ImportAction::CreateNew, None) => "Added as a new project.".into(),
            (ImportAction::Exclude, _) => "Left out of the import.".into(),
        };
        // A copy added beside the stored project continues nothing: it is revision 1 of its own project.
        let stored_revision = if imported_as == id { revision } else { None };
        rows.push(ImportPlanRow { project_id: id, imported_as, action, stored_revision, note });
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

#[cfg(feature = "local-store")]
pub fn review(
    store: &Workspace,
    previews: &[Preview],
    choices: &BTreeMap<String, ImportAction>,
) -> Result<ImportReview> {
    review_with_policy(store, previews, choices, ImportPolicy::default())
}

#[cfg(feature = "local-store")]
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

#[cfg(feature = "local-store")]
fn stage_review(
    store: &Workspace,
    previews: &[Preview],
    choices: &BTreeMap<String, ImportAction>,
    policy: ImportPolicy,
) -> Result<StagedImport> {
    let rows = plan(store, previews, choices)?;
    let renamed = renamed_previews(previews, &rows)?;
    let previews: &[Preview] = &renamed;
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
#[cfg(feature = "local-store")]
pub fn commit_reviewed(
    store: &mut Workspace,
    previews: Vec<Preview>,
    choices: &BTreeMap<String, ImportAction>,
    approval: &str,
) -> Result<ImportOutcome> {
    commit_reviewed_with_policy(store, previews, choices, ImportPolicy::default(), approval)
}

#[cfg(feature = "local-store")]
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

#[cfg(feature = "local-store")]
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
#[cfg(feature = "local-store")]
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

#[cfg(feature = "local-store")]
fn approved_import(
    store: &Workspace,
    previews: &[Preview],
    choices: &BTreeMap<String, ImportAction>,
    policy: ImportPolicy,
    approval: &str,
) -> Result<StagedImport> {
    // A word that is not shaped like a code is said so, in the words every command uses.
    if !(approval.len() == 64 && approval.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) {
        return Err(format!("{approval:?} is not the approval code the Preview printed (64 lowercase letters and digits). Nothing was imported. Run the import without the code for a new Preview, then add its code with --approve CODE at the end."));
    }
    let staged = stage_review(store, previews, choices, policy)?;
    if staged.preview_sha256 != approval {
        return Err("Import Preview changed. Review the new Preview before committing. Nothing was imported.".into());
    }
    Ok(staged)
}

/// Apply a configured batch's actions to the exact in-memory preview.
#[cfg(feature = "local-store")]
pub fn import_with_actions(
    store: &mut Workspace,
    previews: Vec<Preview>,
    choices: &BTreeMap<String, ImportAction>,
) -> Result<ImportOutcome> {
    let staged = stage_review(store, &previews, choices, ImportPolicy::default())?;
    commit_plan(store, staged)
}

#[cfg(feature = "local-store")]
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
.map(|(row, revision)| ImportedProject { project_id: row.imported_as, action: row.action, revision })
.collect();
    Ok(ImportOutcome { imported, excluded })
}
