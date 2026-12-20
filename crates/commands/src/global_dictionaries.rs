//! The workspace's enterprise dictionaries: The standard Enterprise lists that open with no project. One read
//! facade over the three workspace rows that hold them, and the reviewed Preview and Commit of the global dictionary
//! lists (`sam_domain::global_dictionaries`), the same shape as the enterprise code dictionary's
//! (`structure_codes::enterprise`): the Preview names every change and binds the exact before and after; Commit
//! recomputes it and saves only an identical Preview.
//!
//! | Lists | Row | Change through |
//! |---|---|---|
//! | Curves, shifts, step templates, roles, activity codes (Global, EPS), cost accounts, field definitions | global_dictionaries | `preview` / `commit` here |
//! | Project, resource, role and assignment code types | enterprise_code_dictionary | `structure_codes::enterprise` |
//! | Global and Resource calendars | global calendar catalog | `calendars::stage_catalog` / `commit_catalog` |
//!
//! Projects keep their own copies of what they use: nothing here writes a project, and import, export and scheduling
//! do not read these rows.
use crate::lan::PreviewCommit;
use sam_domain::{
    activity_codes::CodeValue,
    enterprise_codes::Saved,
    global_dictionaries::GlobalDictionaries,
    structure_codes::{CodeType, Subject},
};
#[cfg(feature = "local-store")]
use sam_storage::{GlobalCalendar, Workspace};
use serde::{Deserialize, Serialize};

/// The complete new lists, saved only if the saved revision is still `expected_revision`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub lists: GlobalDictionaries,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    pub before: GlobalDictionaries,
    pub after: GlobalDictionaries,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

/// Bind the request and the exact before and after (object keys sorted).
pub fn identity(request: &Request, before: &GlobalDictionaries, after: &GlobalDictionaries) -> Result<String, String> {
    let mut input =
        serde_json::to_value(("sam-global-dictionaries-preview-v1", request, before, after)).map_err(|e| e.to_string())?;
    input.sort_all_objects();
    Ok(sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?))
}

/// Review a request against the given saved lists (no storage access, nothing saved).
pub fn preview_against(before: &GlobalDictionaries, request: &Request) -> Result<Preview, String> {
    if request.expected_revision != before.revision {
        return Err(format!(
            "The workspace dictionaries are now at revision {}, not {}. Review them again.",
            before.revision, request.expected_revision
));
    }
    let mut after = request.lists.clone();
    after.revision = before.revision.checked_add(1).ok_or("The workspace dictionaries' revisions are exhausted.")?;
    after.validate()?;
    let lines = before.plan(&after)?;
    let preview_sha256 = identity(request, before, &after)?;
    Ok(Preview { before: before.clone(), after, lines, preview_sha256 })
}

#[cfg(feature = "local-store")]
pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
    preview_against(&workspace.global_dictionaries()?, request)
}

/// Save the reviewed lists; if the recomputed Preview differs from the approved one nothing is saved. The save itself
/// rechecks the revision and the lists in one immediate transaction.
#[cfg(feature = "local-store")]
pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<GlobalDictionaries, String> {
    let current = preview(workspace, &commit.request)?;
    if current.preview_sha256 != commit.preview_sha256 {
        return Err("The workspace dictionaries changed since this Preview. Review the change again. Nothing was saved.".into());
    }
    // r23-import (B7): a verified copy of the whole workspace first, so the change can be taken back from it.
    workspace.automatic_backup("a change to the workspace dictionaries")?;
    workspace.save_global_dictionaries(commit.request.expected_revision, &commit.request.lists)
}

/// Every enterprise dictionary of the workspace, read once for a window.
#[cfg(feature = "local-store")]
#[derive(Clone, Debug)]
pub struct WorkspaceDictionaries {
    pub lists: GlobalDictionaries,
    pub codes: Saved,
    /// The catalog's calendars that are not deleted, in ID order (Global and Resource types).
    pub calendars: Vec<(String, GlobalCalendar)>,
}

#[cfg(feature = "local-store")]
pub fn workspace_view(workspace: &Workspace) -> Result<WorkspaceDictionaries, String> {
    Ok(WorkspaceDictionaries {
        lists: workspace.global_dictionaries()?,
        codes: workspace.enterprise_codes()?,
        calendars: workspace.global_calendars()?.into_iter().filter(|(_, c)| c.calendar.is_some()).collect(),
    })
}

/// featwin's resource code types (saved in the global dictionaries before the enterprise code dictionary became their
/// one store) as enterprise resource code types, leaving out any whose ID (ignoring case) the dictionary already holds.
/// A value's maximum length is the longest value name (at least 1, at most 255). The no-project Resource Codes window
/// adds them to its draft, so the reviewed enterprise Preview names them before anything is saved.
pub fn legacy_resource_code_offer(lists: &GlobalDictionaries, codes: &Saved) -> Vec<CodeType> {
    lists
.resource_codes
.iter()
.filter(|t| !codes.types.iter().any(|c| c.subject == Subject::Resource && c.id.eq_ignore_ascii_case(&t.id)))
.map(|t| CodeType {
            subject: Subject::Resource,
            id: t.id.clone(),
            name: t.name.clone(),
            max_length: t.values.iter().map(|v| v.name.chars().count()).max().unwrap_or(1).clamp(1, 255) as u16,
            values: t
.values
.iter()
.map(|v| CodeValue { id: v.id.clone(), name: v.name.clone(), description: String::new(), parent_id: None, color: None })
.collect(),
            secure: false,
            default_value_id: None,
        })
.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::global_dictionaries::{CodeScope, GlobalActivityCode, GlobalCodeType, GlobalCodeValue};

    fn phase() -> GlobalActivityCode {
        GlobalActivityCode {
            scope: CodeScope::Global,
            definition: sam_domain::activity_codes::ActivityCode {
                kind: sam_domain::activity_codes::CodeKind::Local,
                id: "PHASE".into(),
                name: "Phase".into(),
                max_length: 20,
                values: vec![],
                secure: false,
                scope: None,
            },
        }
    }

    /// The reviewed path: Preview names the change, Commit saves only that Preview, a stale or altered approval saves
    /// nothing.
    #[test]
    fn commit_saves_only_the_reviewed_preview() {
        let dir = std::env::temp_dir().join(format!("sam-globaldict-commands-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Workspace::create(&dir.join("w.db")).unwrap();
        let mut lists = GlobalDictionaries::default();
        lists.activity_codes.push(phase());
        let request = Request { expected_revision: 0, lists };
        let reviewed = preview(&w, &request).unwrap();
        assert_eq!(reviewed.lines.len(), 1, "{:?}", reviewed.lines);
        assert_eq!(reviewed.after.revision, 1);
        let wrong = PreviewCommit { request: request.clone(), preview_sha256: "0".repeat(64) };
        assert!(commit(&mut w, wrong).is_err());
        assert_eq!(w.global_dictionaries().unwrap().revision, 0, "nothing was saved");
        let saved = commit(&mut w, PreviewCommit { request: request.clone(), preview_sha256: reviewed.preview_sha256.clone() }).unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(saved.activity_codes, vec![phase()]);
        assert!(commit(&mut w, PreviewCommit { request, preview_sha256: reviewed.preview_sha256 }).is_err(), "the revision moved");
        let view = workspace_view(&w).unwrap();
        assert_eq!(view.lists.revision, 1);
        assert_eq!(view.codes.revision, 0);
        assert!(view.calendars.is_empty());
        drop(w);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_resource_codes_are_offered_once_as_enterprise_types() {
        let mut lists = GlobalDictionaries::default();
        lists.resource_codes.push(GlobalCodeType {
            id: "SKILL".into(),
            name: "Skill".into(),
            values: vec![GlobalCodeValue { id: "W".into(), name: "Welder".into() }],
        });
        let offer = legacy_resource_code_offer(&lists, &Saved::default());
        assert_eq!(offer.len(), 1);
        assert_eq!((offer[0].subject, offer[0].max_length, offer[0].values[0].name.as_str()), (Subject::Resource, 6, "Welder"));
        let held = Saved { revision: 1, types: offer.clone() };
        assert!(legacy_resource_code_offer(&lists, &held).is_empty(), "an ID the dictionary holds is not offered again");
    }
}
