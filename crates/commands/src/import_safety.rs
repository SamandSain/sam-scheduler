//! Importing updates safely (r23-import, B7): the automatic backup before every import and Undo Last Import.
//!
//! - Before any import into a workspace (a new project, a replace, an update from a workbook) `before_import` writes a
//!   verified backup of the whole workspace to `<workspace folder>\backups\automatic\` (`Workspace::automatic_backup`,
//!   the newest ten stay) and, once the import has saved, `record_import` writes `last-import-<first 8 of the workspace's
//!   ID>.json` beside the backups (one record per workspace, carrying the workspace's whole ID, so two workspaces in one
//!   folder never share one and a record of another workspace is refused): the file's name, the time, the backup, and for
//!   each project whether it was added or replaced with the revisions before and after. A record an older SAM wrote as
//!   `last-import.json` is used only when its backup carries this workspace's ID.
//! - Undo Last Import (`preview_undo` and `commit_undo`, the same Preview and Commit as every other change) removes a
//!   project the import added and puts back the revision a replaced project had before the import, as one new revision
//!   (so the undo is itself in Revision History). It is refused, in plain words, once anything has changed a project
//!   since the import, so no later work is lost. The workspace is backed up again just before the undo.
//! - What an import adds to the workspace's responsible-manager (OBS) list stays; the backup holds the workspace as it was.
use crate::Result;
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const JOURNAL: &str = "last-import.json";

/// The name of the file the last import preview read in this process: only a label for the undo's question.
static LAST_SOURCE: Mutex<Option<String>> = Mutex::new(None);

/// Remember the name of the file an import preview read (the file's own name, no folder).
pub fn note_source(path: &Path) {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("an imported file").to_owned();
    if let Ok(mut slot) = LAST_SOURCE.lock() {
        *slot = Some(name);
    }
}

fn source_label() -> String {
    LAST_SOURCE.lock().ok().and_then(|slot| slot.clone()).unwrap_or_else(|| "an imported file".into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The import added the project.
    Added,
    /// The import saved a new revision of a project the workspace held.
    Replaced,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedItem {
    pub project_id: String,
    pub name: String,
    pub kind: Kind,
    /// The head revision before a replace.
    pub revision_before: Option<i64>,
    /// The revision the import saved.
    pub revision_after: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastImport {
    pub source: String,
    /// Seconds since 1 January 1970 (UTC) and the same time on the person's own clock, 12-hour.
    pub time_unix: i64,
    pub time_text: String,
    /// The automatic backup written just before the import.
    pub backup: String,
    pub projects: Vec<ImportedItem>,
    /// True once Undo Last Import has been done: it is not offered again.
    #[serde(default)]
    pub undone: bool,
    /// The whole ID of the workspace the import went into; empty in a record an older SAM wrote.
    #[serde(default)]
    pub workspace_id: String,
}

/// This workspace's own record: `last-import-<first 8 of its ID>.json`.
#[cfg(feature = "local-store")]
fn journal_path(store: &Workspace, id: &str) -> PathBuf {
    let short: String = id.chars().take(8).collect();
    store.automatic_backup_folder().join(format!("last-import-{short}.json"))
}

/// The backup every import starts with. Refuses (nothing is changed) when the backup cannot be made.
#[cfg(feature = "local-store")]
pub fn before_import(store: &Workspace) -> Result<PathBuf> {
    store.automatic_backup("an import")
}

/// Write the journal of an import that has saved. A failure to write it is not an import failure: the projects are saved and
/// the backup exists; Undo Last Import is then simply not offered.
#[cfg(feature = "local-store")]
pub fn record_import(store: &Workspace, backup: &Path, projects: Vec<ImportedItem>) {
    if projects.is_empty() {
        return;
    }
    let now = chrono::Local::now();
    let journal = LastImport {
        source: source_label(),
        time_unix: now.timestamp(),
        time_text: format!("{} (this PC's time)", now.format("%-d %b %Y, %-I:%M %P")),
        // The whole path, like every other file the commands report.
        backup: std::path::absolute(backup).unwrap_or_else(|_| backup.to_path_buf()).display().to_string(),
        projects,
        undone: false,
        workspace_id: String::new(),
    };
    let _ = write_journal(store, &journal);
}

#[cfg(feature = "local-store")]
fn write_journal(store: &Workspace, journal: &LastImport) -> Result<()> {
    let id = store.workspace_id()?;
    let path = journal_path(store, &id);
    let mut own = journal.clone();
    own.workspace_id = id;
    let bytes = serde_json::to_vec_pretty(&own).map_err(crate::error)?;
    // Written under a temporary name and renamed, so a stopped program never leaves half a record.
    sam_domain::safe_files::write_replace(&path, &bytes)
}

#[cfg(feature = "local-store")]
fn read_journal(path: &Path) -> Result<LastImport> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let plain = sam_domain::text_input::utf8_bytes(&bytes)?;
    serde_json::from_slice(&plain).map_err(|e| format!("{} could not be read: {e}", path.display()))
}

/// The import Undo Last Import would take back, or None when there is none (or it was already undone).
#[cfg(feature = "local-store")]
pub fn last_import(store: &Workspace) -> Result<Option<LastImport>> {
    // A workspace with no ID has never been imported into by a SAM that keeps this record.
    let Some(id) = store.workspace_id_if_any()? else { return Ok(None) };
    let own = journal_path(store, &id);
    if own.is_file() {
        let journal = read_journal(&own)?;
        // A record that names another workspace is never used for this one.
        if !journal.workspace_id.is_empty() && journal.workspace_id != id {
            return Ok(None);
        }
        return Ok((!journal.undone).then_some(journal));
    }
    // The one record an older SAM kept for every workspace in the folder: used only when the backup written just before
    // that import carries this workspace's ID.
    let older = store.automatic_backup_folder().join(JOURNAL);
    if !older.is_file() {
        return Ok(None);
    }
    let Ok(journal) = read_journal(&older) else { return Ok(None) };
    let ours = sam_storage::records::workspace_id_of_file(Path::new(&journal.backup)).as_deref() == Some(id.as_str());
    Ok((ours && !journal.undone).then_some(journal))
}

/// One project of the undo, in plain words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UndoRow {
    pub project_id: String,
    pub name: String,
    /// "remove" for a project the import added, "restore" for one it replaced.
    pub action: &'static str,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UndoPreview {
    pub source: String,
    pub time_text: String,
    pub backup: String,
    pub rows: Vec<UndoRow>,
    /// Why the undo cannot be done now, in plain words; None when it can.
    pub refusal: Option<String>,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

/// What Undo Last Import would do now. Writes nothing.
#[cfg(feature = "local-store")]
pub fn preview_undo(store: &Workspace) -> Result<UndoPreview> {
    let journal = last_import(store)?.ok_or("There is no import to undo. Undo Last Import takes back the most recent import into this workspace, once.")?;
    let stored: std::collections::BTreeMap<String, i64> = store.list()?.into_iter().map(|p| (p.id, p.revision)).collect();
    let mut rows = Vec::new();
    let mut refusal: Option<String> = None;
    for item in &journal.projects {
        let mut why = None;
        match stored.get(&item.project_id) {
            None => why = Some(format!("{} ({}) is no longer in this workspace, so the import cannot be undone as a whole.", item.name, item.project_id)),
            Some(head) if *head != item.revision_after => why = Some(format!(
                "{} ({}) has been changed since the import (it is at revision {head}; the import saved revision {}). Undoing the import would lose that work, so nothing was undone. The backup written before the import is {}.",
                item.name, item.project_id, item.revision_after, journal.backup
)),
            Some(_) => {
                if let Err(reason) = store.require_local_project_writable(&item.project_id) {
                    why = Some(format!("{} ({}) cannot be changed now: {reason}", item.name, item.project_id));
                } else if item.kind == Kind::Added {
                    if let Ok(plan) = store.plan_project_delete(&item.project_id) {
                        if !plan.refusals.is_empty() {
                            why = Some(format!("{} ({}) cannot be removed: {}", item.name, item.project_id, plan.refusals.join(" ")));
                        }
                    }
                }
            }
        }
        if refusal.is_none() {
            refusal = why;
        }
        rows.push(match item.kind {
            Kind::Added => UndoRow { project_id: item.project_id.clone(), name: item.name.clone(), action: "remove", note: "Added by the import; it is removed.".into() },
            Kind::Replaced => UndoRow {
                project_id: item.project_id.clone(),
                name: item.name.clone(),
                action: "restore",
                note: format!("Replaced by the import; revision {} comes back as a new revision.", item.revision_before.unwrap_or(0)),
            },
        });
    }
    let mut lines = vec![format!("Undo the import of {} made on {}.", journal.source, journal.time_text)];
    lines.extend(rows.iter().map(|r| format!("{} ({}): {}", r.name, r.project_id, r.note)));
    lines.push("Responsible-manager elements the import added stay. The workspace is backed up again just before the undo.".into());
    let digest = serde_json::to_vec(&("sam-undo-last-import-v1", &journal, &rows, &refusal)).map_err(crate::error)?;
    Ok(UndoPreview {
        source: journal.source,
        time_text: journal.time_text,
        backup: journal.backup,
        rows,
        refusal,
        lines,
        preview_sha256: sam_domain::sha256(&digest),
    })
}

/// What the undo did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UndoReceipt {
    pub removed: Vec<String>,
    pub restored: Vec<String>,
    /// The backup written just before the undo.
    pub backup: String,
}

/// Undo the import the Preview described, only if the Preview is still exactly what would happen now.
#[cfg(feature = "local-store")]
pub fn commit_undo(store: &mut Workspace, approved: &str) -> Result<UndoReceipt> {
    let preview = preview_undo(store)?;
    if preview.preview_sha256 != approved {
        return Err("The import or the projects changed since this Preview. Review Undo Last Import again. Nothing was undone.".into());
    }
    if let Some(reason) = preview.refusal {
        return Err(reason);
    }
    let journal = last_import(store)?.ok_or("There is no import to undo.")?;
    let backup = store.automatic_backup("undoing an import")?;
    // The restores save together, each as one new revision of its project.
    let mut states = Vec::new();
    for item in journal.projects.iter().filter(|i| i.kind == Kind::Replaced) {
        let before = item.revision_before.ok_or_else(|| format!("{} has no earlier revision recorded.", item.project_id))?;
        let state = store
.load_revision(&item.project_id, before)
.map_err(|e| format!("Revision {before} of {} could not be read: {e}. Nothing was undone.", item.project_id))?;
        states.push((item.revision_after, state));
    }
    if !states.is_empty() {
        store.save_project_group(states.iter().map(|(expected, state)| (*expected, state, true)))?;
    }
    let mut removed = Vec::new();
    for item in journal.projects.iter().filter(|i| i.kind == Kind::Added) {
        store
.delete_project(&item.project_id, item.revision_after)
.map_err(|e| format!("{e} The replaced projects were already restored; the backup before the undo is {}.", backup.display()))?;
        removed.push(item.project_id.clone());
    }
    let restored = journal.projects.iter().filter(|i| i.kind == Kind::Replaced).map(|i| i.project_id.clone()).collect();
    let mut done = journal;
    done.undone = true;
    write_journal(store, &done)?;
    // The backup is named by its whole path, like every other file the commands report.
    let backup = std::path::absolute(&backup).unwrap_or(backup);
    Ok(UndoReceipt { removed, restored, backup: backup.display().to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{import_workspace_projects, new_document, obs_import};

    fn workspace(name: &str) -> (PathBuf, Workspace) {
        let dir = std::env::temp_dir().join(format!("sam-undo-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Workspace::create(&dir.join("plans.sam")).unwrap();
        (dir, store)
    }

    /// A replace as a planner makes it: the project as an XER file, read back through the importer (which keeps the
    /// file's source for the OBS mapping a replace needs), then staged and committed over the saved revision.
    fn replace(store: &mut Workspace, id: &str, name: &str, revision: i64) {
        let made = new_document(id, name, "2160-01-07 08:00").unwrap();
        let bytes = sam_exchange::project_export::export_with_obs(&made, "2160-01-07", "CAD", &Default::default()).unwrap().bytes;
        let context = sam_exchange::project_import::ImportContext::from_settings(&made.settings);
        let document = sam_exchange::project_import::preview(bytes, sam_exchange::TextEncoding::Windows1252, context).unwrap().document;
        let stage = obs_import::stage_local(store, [(revision, &document)], Default::default()).unwrap();
        let sha = stage.preview().preview_sha256.clone();
        obs_import::commit_with_policy(store, vec![(revision, document)], Default::default(), &sha).unwrap();
    }

    fn name_of(store: &Workspace, id: &str) -> String {
        store.load(id).unwrap().state.document.name.clone()
    }

    /// An import writes one automatic backup, and Undo Last Import of a new project removes that project.
    #[test]
    fn undo_last_import_removes_a_project_the_import_added() {
        let (dir, mut store) = workspace("new");
        import_workspace_projects(&mut store, vec![new_document("N1", "Added", "2160-01-07 08:00").unwrap()]).unwrap();
        assert_eq!(store.automatic_backups().unwrap().len(), 1);
        let last = last_import(&store).unwrap().unwrap();
        assert_eq!((last.projects.len(), last.projects[0].kind), (1, Kind::Added));
        let preview = preview_undo(&store).unwrap();
        assert!(preview.refusal.is_none(), "{:?}", preview.refusal);
        let receipt = commit_undo(&mut store, &preview.preview_sha256).unwrap();
        assert_eq!(receipt.removed, ["N1"]);
        assert!(store.list().unwrap().is_empty());
        assert!(last_import(&store).unwrap().is_none(), "an import is undone once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two workspaces in one folder each have their own Undo Last Import record, and a record of the other workspace is refused.
    #[test]
    fn undo_last_import_is_kept_per_workspace() {
        let dir = std::env::temp_dir().join(format!("sam-undo-import-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = Workspace::create(&dir.join("A.db")).unwrap();
        let mut b = Workspace::create(&dir.join("B.db")).unwrap();
        import_workspace_projects(&mut a, vec![new_document("A1", "Alpha", "2160-01-07 08:00").unwrap()]).unwrap();
        import_workspace_projects(&mut b, vec![new_document("B1", "Beta", "2160-01-07 08:00").unwrap()]).unwrap();
        assert_eq!(last_import(&a).unwrap().unwrap().projects[0].project_id, "A1");
        assert_eq!(last_import(&b).unwrap().unwrap().projects[0].project_id, "B1");
        let (a_id, b_id) = (a.workspace_id().unwrap(), b.workspace_id().unwrap());
        std::fs::copy(journal_path(&b, &b_id), journal_path(&a, &a_id)).unwrap();
        assert!(last_import(&a).unwrap().is_none(), "a record that names another workspace is not used");
        assert_eq!(last_import(&b).unwrap().unwrap().projects[0].project_id, "B1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Undo Last Import of a replace puts the earlier revision back as a new revision.
    #[test]
    fn undo_last_import_restores_a_replaced_project_as_a_new_revision() {
        let (dir, mut store) = workspace("replace");
        import_workspace_projects(&mut store, vec![new_document("R1", "Before", "2160-01-07 08:00").unwrap()]).unwrap();
        replace(&mut store, "R1", "Replaced", 1);
        assert_eq!(name_of(&store, "R1"), "Replaced");
        let last = last_import(&store).unwrap().unwrap();
        assert_eq!((last.projects[0].kind, last.projects[0].revision_before), (Kind::Replaced, Some(1)));
        let preview = preview_undo(&store).unwrap();
        let receipt = commit_undo(&mut store, &preview.preview_sha256).unwrap();
        assert_eq!(receipt.restored, ["R1"]);
        let head = store.load("R1").unwrap();
        assert_eq!((head.revision, head.state.document.name.as_str()), (3, "Before"));
        assert!(Path::new(&receipt.backup).exists(), "the workspace is backed up again before the undo");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Undo Last Import refuses, in plain words, once a later change touched the project, and changes nothing.
    #[test]
    fn undo_last_import_refuses_after_a_later_change() {
        let (dir, mut store) = workspace("refuse");
        import_workspace_projects(&mut store, vec![new_document("C1", "Before", "2160-01-07 08:00").unwrap()]).unwrap();
        replace(&mut store, "C1", "Replaced", 1);
        let mut head = store.load("C1").unwrap();
        head.state.document.name = "Edited later".into();
        store.save(head.revision, &head.state).unwrap();
        let preview = preview_undo(&store).unwrap();
        let reason = preview.refusal.clone().expect("refused");
        assert!(reason.contains("has been changed since the import"), "{reason}");
        assert!(commit_undo(&mut store, &preview.preview_sha256).is_err());
        assert_eq!(name_of(&store, "C1"), "Edited later");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
