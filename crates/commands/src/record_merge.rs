//! Record-level merging of concurrent shared edits. SAM's own
//! rule, not parity: the database documents that several users edit one project at once with record-level updates,
//! but the standard record-level save timing and race outcomes were never captured, so nothing here
//! claims them.
//!
//! Until now a shared edit made at revision N was refused once another user had saved revision N+1. With record
//! merging the user who was refused asks the server to merge the change instead: the server reads the project as it
//! was at N (its own history), as the user's edit made it, and as it is now, and merges them record by record with
//! `offline::reconcile` (objects by key, records with a unique `id` by record). Changes to different records merge;
//! a value both sides changed differently is a conflict that needs the user's choice (mine or theirs) before
//! anything is saved. It is a reviewed route: Preview shows the merge and its SHA-256, Commit repeats it under the
//! project's row lock and saves only when the project has not moved again and the digest matches.
use crate::offline::{self, Conflict, Reconciled};
use sam_domain::workspace::ProjectState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// The request of both Preview and Commit.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The revision the user's edit was made at.
    pub base_revision: i64,
    /// The whole project as the user's edit made it.
    pub state: ProjectState,
    /// The user's choice for each conflict an earlier Preview listed, by path: "mine" or "theirs".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resolutions: BTreeMap<String, String>,
}

/// Commit: the request, the revision the Preview merged onto, and the Preview's digest.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commit {
    pub request: Request,
    pub head_revision: i64,
    pub preview_sha256: String,
}

/// One conflict as the server lists it (`path` is a JSON Pointer into the project state).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireConflict {
    pub path: String,
    pub mine: Value,
    pub theirs: Value,
    pub deleted_offline: bool,
    pub deleted_online: bool,
    pub sentence: String,
}

impl From<&Conflict> for WireConflict {
    fn from(c: &Conflict) -> Self {
        Self {
            path: c.path.clone(),
            mine: c.mine.clone(),
            theirs: c.theirs.clone(),
            deleted_offline: c.deleted_offline,
            deleted_online: c.deleted_online,
            // The offline module words its sentences for an offline copy; here the copy is the user's own edit.
            sentence: c.sentence.replace("your offline copy", "your edit").replace("the shared project", "the project now"),
        }
    }
}

/// What Preview answers: the merge, its conflicts and the digest Commit must repeat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    pub project_id: String,
    pub base_revision: i64,
    /// The revision the merge was made onto (the project's head at Preview).
    pub head_revision: i64,
    /// Paths the user's edit changed that the merge keeps.
    pub my_changes: usize,
    pub conflicts: Vec<WireConflict>,
    /// Conflicts no choice settles yet; Commit is refused while any is left.
    pub unresolved: Vec<String>,
    /// True when the merged project differs from the project now (false: the user's edit is already in it).
    pub changes_project: bool,
    pub sentence: String,
    pub preview_sha256: String,
}

/// A planned merge: the Preview and, when nothing is left unresolved, the merged project to save.
#[derive(Debug)]
pub struct Planned {
    pub preview: Preview,
    pub merged: Option<ProjectState>,
}

fn sentence(r: &Reconciled, base: i64, head: i64) -> String {
    if !r.unresolved.is_empty() {
        return format!(
            "The project moved from revision {base} to {head} while you edited it. {} of your changes conflict with the other changes and need a choice (yours or theirs) before anything is saved.",
            r.unresolved.len()
);
    }
    if base == head {
        return format!("The project is still at revision {head}; your {} changes would be saved as they are.", r.offline_changes);
    }
    format!(
        "The project moved from revision {base} to {head} while you edited it. Your {} changes merge with the other changes ({} conflicts settled by your choices) and would be saved as revision {}.",
        r.offline_changes,
        r.conflicts.len(),
        head.saturating_add(1)
)
}

/// Plan the merge of `mine` (made at `base_revision` from `base`) onto `theirs` (the project at `head`). Pure: the
/// caller reads the three states and saves the result. The digest binds the project, the account, both revisions,
/// the merged project and the conflict list, so a Commit after anything moved is refused.
#[allow(clippy::too_many_arguments)]
pub fn plan(
    project_id: &str,
    account: &str,
    base_revision: i64,
    head_revision: i64,
    base: &ProjectState,
    mine: &ProjectState,
    theirs: &ProjectState,
    resolutions: &BTreeMap<String, String>,
) -> Result<Planned, String> {
    if base_revision < 1 || base_revision > head_revision {
        return Err(format!(
            "Your edit was made at revision {base_revision}, which is not a revision of this project up to its current revision {head_revision}."
));
    }
    for state in [base, mine, theirs] {
        if state.document.input.project.id != project_id {
            return Err("The edited project is not this project.".into());
        }
    }
    let choices = offline::parse_choices(resolutions)?;
    let (base_value, mine_value, theirs_value) = (
        serde_json::to_value(base).map_err(|e| e.to_string())?,
        serde_json::to_value(mine).map_err(|e| e.to_string())?,
        serde_json::to_value(theirs).map_err(|e| e.to_string())?,
);
    let reconciled = offline::reconcile(&base_value, &mine_value, &theirs_value, &choices);
    if let Some(stray) = resolutions.keys().find(|path| !reconciled.conflicts.iter().any(|c| &c.path == *path)) {
        return Err(format!("{stray} is not one of the conflicts of this merge; preview the merge again."));
    }
    let conflicts: Vec<WireConflict> = reconciled.conflicts.iter().map(WireConflict::from).collect();
    let merged = if reconciled.unresolved.is_empty() {
        Some(
            serde_json::from_value::<ProjectState>(reconciled.merged.clone())
.map_err(|e| format!("The merged project is not a valid project: {e}"))?,
)
    } else {
        None
    };
    let changes_project = merged.is_some() && reconciled.merged != theirs_value;
    let mut input = serde_json::to_value((
        "sam-record-merge-v1",
        project_id,
        account,
        base_revision,
        head_revision,
        merged.as_ref().map(|_| &reconciled.merged),
        &conflicts,
        &reconciled.unresolved,
))
.map_err(|e| e.to_string())?;
    input.sort_all_objects();
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?);
    Ok(Planned {
        preview: Preview {
            project_id: project_id.to_owned(),
            base_revision,
            head_revision,
            my_changes: reconciled.offline_changes,
            sentence: sentence(&reconciled, base_revision, head_revision),
            conflicts,
            unresolved: reconciled.unresolved.clone(),
            changes_project,
            preview_sha256,
        },
        merged,
    })
}

/// Take one saved change of the caller's own back out of the project as it is now (live projects, the project documentation).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Undo {
    /// The revision that change was saved as.
    pub revision: i64,
}

#[derive(Serialize, Deserialize)]
pub struct Undone {
    pub project: crate::lan::ProjectRevision,
    /// False when nothing of the change is left to take back; nothing was saved then.
    pub changed: bool,
    /// Values of that change that somebody has changed since. They stay as they are.
    pub kept: usize,
}

/// The project without the change that led from `before` to `after` (revision `revision`): the merge of its reverse onto
/// `now`. A value somebody changed after it keeps their value. None when nothing is left to take back.
pub fn undo(
    project_id: &str, account: &str, revision: i64, head: i64, before: &ProjectState, after: &ProjectState, now: &ProjectState,
) -> Result<(Option<ProjectState>, usize), String> {
    let planned = |choices: &BTreeMap<String, String>| plan(project_id, account, revision, head, after, before, now, choices);
    let mut merge = planned(&BTreeMap::new())?;
    let kept = merge.preview.unresolved.clone();
    if !kept.is_empty() { merge = planned(&kept.iter().map(|path| (path.clone(), "theirs".to_owned())).collect())?; }
    let mut merged = merge.merged.ok_or("The change could not be taken back. Nothing was saved.")?;
    if !merge.preview.changes_project { return Ok((None, kept.len())); }
    // The dates of the old version come back with it only when the project is that version again.
    let saved = |state: &ProjectState| serde_json::to_vec(&state.document).map_err(|error| error.to_string());
    if saved(&merged)? != saved(before)? { merged.calculation = None; }
    Ok((Some(merged), kept.len()))
}

/// What to tell the person after a merge was saved: a merge of a project set to schedule automatically is calculated before it is
/// saved; any other merged project is saved as an edit leaves it, without calculated dates, and needs Schedule. None when
/// the dates are current.
pub fn schedule_note(saved: &ProjectState) -> Option<&'static str> {
    if saved.calculation.is_some() {
        None
    } else {
        Some("The merged project has no calculated dates yet: run Schedule to calculate them (a merge calculates them itself only for a project set to schedule automatically).")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity_network::Change;

    /// A project with two activities, A and B.
    fn state() -> ProjectState {
        let document = crate::new_document("MRG", "Record merge", "2116-01-06 08:00").unwrap();
        let mut session = crate::Session::new(document).unwrap();
        for id in ["A", "B"] {
            let command = serde_json::json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": 8});
            session.execute(serde_json::from_value(command).unwrap()).unwrap();
        }
        session.state().clone()
    }

    fn renamed(base: &ProjectState, activity: usize, name: &str) -> ProjectState {
        let mut next = base.clone();
        let id = next.document.input.activities[activity].id.clone();
        next.document.activity_names.insert(id, name.into());
        next
    }

    /// The state after `change` on `from`, as a reviewed save leaves it.
    fn after(from: &ProjectState, change: Change) -> ProjectState {
        let current = crate::lan::ProjectRevision { revision: 1, state: from.clone() };
        let request = crate::activity_network::Request { expected_revision: 1, changes: vec![change], schedule: false };
        crate::activity_network::stage(current, &request).unwrap().state().clone()
    }

    fn row(state: &ProjectState, id: &str) -> (String, sam_domain::schedule::Hours) {
        let activity = state.document.input.activities.iter().find(|a| a.id == id).unwrap();
        (state.document.activity_names[id].clone(), activity.duration_hours)
    }

    fn set(state: &ProjectState, id: &str, name: Option<&str>, hours: Option<i64>) -> Change {
        let activity = state.document.input.activities.iter().find(|a| a.id == id).unwrap();
        let (old_name, old_hours) = row(state, id);
        Change::UpsertActivityPrecise {
            previous_id: Some(id.into()), id: id.into(), name: name.map_or(old_name, Into::into), wbs: activity.wbs.clone(),
            duration_hours: hours.map_or(old_hours, |h| sam_domain::schedule::Hours::from_whole(h.try_into().unwrap())), activity_type: None,
        }
    }

    #[test]
    fn undo_takes_back_only_that_change_and_leaves_what_others_did_since() {
        let first = state();
        let mine = after(&first, set(&first, "A", None, Some(56)));
        let theirs = after(&mine, set(&mine, "B", Some("Dana's name"), None));
        let (undone, kept) = undo("MRG", "me", 2, 3, &first, &mine, &theirs).unwrap();
        let undone = undone.unwrap();
        assert_eq!((row(&undone, "A"), kept), (row(&first, "A"), 0), "my duration is back");
        assert_eq!(row(&undone, "B").0, "Dana's name", "Dana's change stays");
        assert!(undone.calculation.is_none());
        // Nobody else in between: the project is exactly the earlier one again.
        let back = undo("MRG", "me", 2, 2, &first, &mine, &mine).unwrap().0.unwrap();
        assert_eq!(serde_json::to_value(&back.document).unwrap(), serde_json::to_value(&first.document).unwrap());
        // Dana changed the same value after me: hers stays, and there is nothing left to take back.
        let over = after(&mine, set(&mine, "A", None, Some(80)));
        let (nothing, kept) = undo("MRG", "me", 2, 3, &first, &mine, &over).unwrap();
        assert!(nothing.is_none() && kept == 1);
    }

    #[test]
    fn a_change_made_again_on_a_newer_version_brings_no_old_value_back() {
        let first = state();
        let theirs = after(&first, set(&first, "A", Some("Dana's name"), None));
        let both = after(&theirs, set(&first, "A", None, Some(56)).onto(&first.document, &theirs.document));
        assert_eq!(row(&both, "A"), ("Dana's name".to_owned(), sam_domain::schedule::Hours::from_whole(56)));
    }

    #[test]
    fn a_merged_project_without_a_calculation_says_it_needs_scheduling() {
        let note = schedule_note(&state()).expect("an unscheduled state needs scheduling");
        assert!(note.contains("run Schedule"), "{note}");
    }

    #[test]
    fn edits_to_different_records_merge_and_bind_their_digest() {
        let base = state();
        let mine = renamed(&base, 0, "Mine");
        let theirs = renamed(&base, 1, "Theirs");
        let id = base.document.input.project.id.clone();
        let planned = plan(&id, "alice", 3, 4, &base, &mine, &theirs, &BTreeMap::new()).unwrap();
        assert!(planned.preview.unresolved.is_empty());
        assert!(planned.preview.changes_project);
        let merged = planned.merged.unwrap();
        let first = &base.document.input.activities[0].id;
        let second = &base.document.input.activities[1].id;
        assert_eq!(merged.document.activity_names[first], "Mine");
        assert_eq!(merged.document.activity_names[second], "Theirs");
        let again = plan(&id, "alice", 3, 4, &base, &mine, &theirs, &BTreeMap::new()).unwrap();
        assert_eq!(again.preview.preview_sha256, planned.preview.preview_sha256);
        let other_account = plan(&id, "bob", 3, 4, &base, &mine, &theirs, &BTreeMap::new()).unwrap();
        assert_ne!(other_account.preview.preview_sha256, planned.preview.preview_sha256);
        let moved_again = plan(&id, "alice", 3, 5, &base, &mine, &theirs, &BTreeMap::new()).unwrap();
        assert_ne!(moved_again.preview.preview_sha256, planned.preview.preview_sha256);
    }

    #[test]
    fn the_same_record_changed_both_ways_needs_a_choice_and_saves_nothing_until_then() {
        let base = state();
        let mine = renamed(&base, 0, "Mine");
        let theirs = renamed(&base, 0, "Theirs");
        let id = base.document.input.project.id.clone();
        let planned = plan(&id, "alice", 3, 4, &base, &mine, &theirs, &BTreeMap::new()).unwrap();
        assert_eq!(planned.preview.unresolved.len(), 1);
        assert!(planned.merged.is_none());
        let path = planned.preview.unresolved[0].clone();
        let choose = |side: &str| BTreeMap::from([(path.clone(), side.to_string())]);
        let mine_wins = plan(&id, "alice", 3, 4, &base, &mine, &theirs, &choose("mine")).unwrap();
        let first = &base.document.input.activities[0].id;
        assert_eq!(mine_wins.merged.unwrap().document.activity_names[first], "Mine");
        let theirs_wins = plan(&id, "alice", 3, 4, &base, &mine, &theirs, &choose("theirs")).unwrap();
        assert!(!theirs_wins.preview.changes_project);
        assert!(plan(&id, "alice", 3, 4, &base, &mine, &theirs, &choose("both")).is_err());
        let stray = BTreeMap::from([("/document/nothing".to_string(), "mine".to_string())]);
        assert!(plan(&id, "alice", 3, 4, &base, &mine, &theirs, &stray).is_err());
    }

    #[test]
    fn a_base_after_the_head_or_another_project_is_refused() {
        let base = state();
        let id = base.document.input.project.id.clone();
        assert!(plan(&id, "alice", 5, 4, &base, &base, &base, &BTreeMap::new()).is_err());
        assert!(plan(&id, "alice", 0, 4, &base, &base, &base, &BTreeMap::new()).is_err());
        assert!(plan("OTHER", "alice", 3, 4, &base, &base, &base, &BTreeMap::new()).is_err());
    }
}
