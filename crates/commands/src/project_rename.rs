//! A new Project ID as expected.
//!
//! The standard rule, the 25.12 release help:
//! - "General tab - Project Details": EPS ID/Project ID, the project identifier: "You can type a new unique ID in this
//!   field or directly in the ID cell within the hierarchy display."
//! - "Change a project ID": Enterprise > Projects, Project Details, General tab, type a new project ID.
//! - The standard ID rule for a Project ID (domain `check_compat_id`): 1-40 characters, no outer spaces or control characters.
//!   Project IDs are unique; SAM refuses one that differs from another project's only in letter case, as it does for
//!   account names (a SQL Server database compares IDs without case).
//! - "Exclusive": only one user at a time has Exclusive access; other users open the project read-only. SAM refuses
//!   the change while another user holds the project exclusively or has it checked out, or has an offline copy.
//!
//! In every record points at a project by its internal key, so a new Project ID shows everywhere at once. SAM keys
//! the stored project, its history and the workspace's own records by the Project ID itself (Decided in
//! is written in one transaction: the project's head and every revision move to the new key byte for byte (their
//! payloads keep the ID they were saved under, recorded beside them), its locks, settings and EPS placement follow,
//! and every other project that names it is saved again naming the new ID. Where a record names the old ID in a way
//! this module does not recognise, the change is refused and nothing changes.
use crate::{Result, Session, current, input_fingerprint, json, verify_saved_calculation};
use sam_domain::{
    workspace::{CalculatedSchedule, ProjectDocument, ProjectState},
    sha256,
};
use sam_storage::Workspace;
use serde_json::Value;
use std::collections::BTreeMap;

/// The standard rule for a Project ID.
pub fn check_project_id(id: &str) -> Result<()> {
    sam_domain::workspace::check_compat_id(id).map_err(|e| format!("Project ID {id:?}: {e}. Nothing was changed."))
}

/// `new` must name no other project, ignoring letter case (`old` may change only its case).
pub fn require_unique<'a>(existing: impl IntoIterator<Item = &'a str>, old: &str, new: &str) -> Result<()> {
    let wanted = new.to_lowercase();
    for id in existing {
        if id != old && id.to_lowercase() == wanted {
            return Err(format!(
                "Project ID {new} is already used by project {id}: a Project ID names one project, ignoring letter case. Nothing was changed."
));
        }
    }
    Ok(())
}

/// The project's own state under the new ID, with the notes the Review shows. Refused, changing nothing, when a
/// record names the old ID in a way SAM cannot carry.
pub fn rename_state(state: &ProjectState, new: &str) -> Result<(ProjectState, Vec<String>)> {
    let (next, notes) = rename(state, new)?;
    // The renamed project must open exactly as a saved one does.
    if next.document.input.project.id != state.document.input.project.id {
        Session::from_persisted_state(next.clone(), 1)
.map_err(|e| format!("Under the new Project ID the project would not open ({e}). Nothing was changed."))?;
    }
    Ok((next, notes))
}

/// A revision saved before the project's ID changed, named by the project's current ID, for Restore and recovery
/// (which set the saved results aside anyway). The stored bytes are not touched.
pub(crate) fn reidentify(mut state: ProjectState, current: &str) -> Result<ProjectState> {
    if state.document.input.project.id == current {
        return Ok(state);
    }
    state.calculation = None;
    state.prior_options_schedule_v1 = None;
    state.accepted_leveling = None;
    rename(&state, current)
.map(|(state, _)| state)
.map_err(|e| format!("This revision was saved as project {}; {e}", state.document.input.project.id))
}

fn rename(state: &ProjectState, new: &str) -> Result<(ProjectState, Vec<String>)> {
    let old = state.document.input.project.id.clone();
    check_project_id(new)?;
    if new == old {
        return Ok((state.clone(), Vec::new()));
    }
    if !state.reflections.is_empty() {
        return Err(format!(
            "Project {old} holds a reflection, whose working copy names it by its Project ID: merge or delete the reflection first. Nothing was changed."
));
    }
    let mut next = state.clone();
    let mut notes = Vec::new();
    // Project codes and fields keyed {"subject": "project", "subject_id": <Project ID>}.
    let mut value = serde_json::to_value(&next.document).map_err(crate::error)?;
    carry_project_subjects(&mut value, &old, new);
    next.document = serde_json::from_value(value).map_err(crate::error)?;
    // A project that keeps its original XER: the file stays byte for byte as the archive; the working
    // copy names the new ID in its PROJECT record (and its WBS node when coded with the ID), so every reader of the
    // file finds the project by its new ID and the XER write-backs export it, as the standard behaviour exports a renamed project.
    // `source_project_ids` remembers the ID the file gives it, for the records read from the archive.
    // A project that keeps its XML: the XML's working copy is rewritten (its Project Id; ObjectIds stay) and read back.
    let retained_xml = match &next.document.source_xer {
        Some(source) => sam_exchange::xml_import::retained_xml(source)
.map_err(|e| format!("Project {old}: {e} Nothing was changed."))?
.is_some(),
        None => false,
    };
    if retained_xml {
        let working = sam_exchange::xml_export::rename_project_source(&next.document, new)
.map_err(|e| format!("Project {old}: {e} Nothing was changed."))?;
        next.document.source_xer = Some(working);
    } else if next.document.source_xer.is_some() {
        let file_code = sam_exchange::source_names::rename_project_source(&mut next.document, new)
.map_err(|e| format!("Project {old}: {e} Nothing was changed."))?;
        carry_source_project_id(&mut next.document, &old, new, Some(&file_code))?;
    }
    // Its relationships with other projects' activities name it by its ID (links by internal key: they follow).
    for link in &mut next.document.interproject_relationships {
        link.rekey_project(&old, new);
    }
    // The standard behaviour shows the project as the WBS root, coded with the Project ID: when SAM's root has that code it follows.
    if next.document.input.wbs.iter().any(|w| w.parent.is_none() && w.id == old) {
        crate::renames::rename_root_wbs(&mut next.document, &old, new)?;
    }
    next.document.input.project.id = new.to_owned();
    if next.document.settings.default_project == old {
        next.document.settings.default_project = new.to_owned();
    }
    carry_leveling_options(&mut next, &old, new);
    carry_baselines(&mut next, &old, new, true)?;
    if let Some(calc) = next.calculation.take() {
        match rebase_calculation(&state.document, &next.document, calc, &old, new)? {
            Some(calc) => next.calculation = Some(calc),
            None => notes.push("The saved Schedule results named the old Project ID and could not be carried: Schedule (F9) again.".into()),
        }
    }
    if let Some(mut prior) = next.prior_options_schedule_v1.take() {
        let mut before = state.document.clone();
        before.settings = prior.settings.clone();
        if prior.settings.default_project == old {
            prior.settings.default_project = new.to_owned();
        }
        let mut scheduled = next.document.clone();
        scheduled.settings = prior.settings.clone();
        match rebase_calculation(&before, &scheduled, prior.calculation.clone(), &old, new)? {
            Some(calc) => {
                prior.calculation = calc;
                next.prior_options_schedule_v1 = Some(prior);
            }
            None => notes.push("The last Schedule kept with changed options named the old Project ID and is cleared.".into()),
        }
    }
    if next.accepted_leveling.take().is_some() {
        notes.push("Accepted leveling scenario removed; Undo restores it.".into());
    }
    if let Some(path) = leftover(&serde_json::to_value(&next).map_err(crate::error)?, &old) {
        return Err(format!("Project ID {old} is still named at {path}, which SAM cannot carry to a new Project ID. Nothing was changed."));
    }
    Ok((next, notes))
}

/// The retained files' record of project `old` is read as project `new` from now on (`source_project_ids`,
/// another project's code is a copy of that project (Project Copy, a restored baseline): the file's project stays
/// that other project. For another project, the files' projects are searched for `old`. True when its files name it.
fn carry_source_project_id(doc: &mut ProjectDocument, old: &str, new: &str, own: Option<&str>) -> Result<bool> {
    let mapped = doc.source_project_ids.iter().find(|(_, sam)| sam.as_str() == old).map(|(file, _)| file.clone());
    let file_code = match (mapped, own) {
        (Some(file), _) => file,
        (None, Some(code)) if code == old => code.to_owned(),
        (None, Some(_)) => return Ok(false),
        (None, None) => {
            let codes = sam_exchange::source_names::archive_project_codes(doc)?;
            if !codes.iter().any(|code| code == old) || doc.source_project_ids.contains_key(old) {
                return Ok(false);
            }
            old.to_owned()
        }
    };
    // Another project of the file has the new ID there: SAM would read two of the file's projects as `new`.
    if own.is_none() {
        let codes = sam_exchange::source_names::archive_project_codes(doc)?;
        if codes.iter().any(|code| code == new && *code != file_code) && !doc.source_project_ids.contains_key(new) {
            return Err(format!(
                "Project {}'s original source file has another project with the ID {new}, and SAM reads that file's projects by their IDs. Nothing was changed.",
                doc.input.project.id,
));
        }
    }
    doc.source_project_ids.remove(&file_code);
    if file_code != new {
        doc.source_project_ids.insert(file_code, new.to_owned());
    }
    Ok(true)
}

/// Another project's state with its references to `old` carried to `new`: the baselines restored from it, saved
/// Level settings of a group with it, and the latest-finish-of-all-projects results of a group with it. `None` when
/// it names `old` nowhere. Refused, changing nothing, when it names `old` in a way SAM cannot carry.
pub fn carry_peer(state: &ProjectState, old: &str, new: &str) -> Result<Option<(ProjectState, Vec<String>)>> {
    let peer = state.document.input.project.id.clone();
    let mut next = state.clone();
    let mut lines = Vec::new();
    // Its relationships with the renamed project's activities follow.
    let named = |link: &sam_domain::workspace::InterprojectRelationship| link.predecessor.project == old || link.successor.project == old;
    let links = next.document.interproject_relationships.iter().filter(|link| named(link)).count();
    for link in &mut next.document.interproject_relationships {
        link.rekey_project(old, new);
    }
    if links > 0 {
        lines.push(if links == 1 { "1 relationship with its activities".to_owned() } else { format!("{links} relationships with its activities") });
    }
    // Its original file names the project by the file's ID: read from now on as the new ID; the file is unchanged.
    if (next.document.source_xer.is_some() || next.document.original_source_xer.is_some())
        && carry_source_project_id(&mut next.document, old, new, None)?
    {
        lines.push("its original source file's record of the project (the file is unchanged)".to_owned());
    }
    // A group leveling scenario is a frozen proposal for the group as it was, its request and member documents
    // hashed as they were: it cannot name a new ID, so it is set aside, as an edit of a member sets it aside.
    if let Some(accepted) = &next.accepted_leveling
        && leftover(&serde_json::to_value(accepted).map_err(crate::error)?, old).is_some()
    {
        next.accepted_leveling = None;
        lines.push("its accepted leveling scenario, prepared with the old ID, is set aside: Level again".to_owned());
    }
    if carry_leveling_options(&mut next, old, new) {
        lines.push("Level settings of its project group".to_owned());
    }
    let restored = carry_baselines(&mut next, old, new, false)?;
    if restored > 0 {
        lines.push(if restored == 1 { "1 baseline restored from it".to_owned() } else { format!("{restored} baselines restored from it") });
    }
    // Its saved Schedule results of a group with the renamed project: the other projects as they were, the links and
    // each project's finish follow; results that replayed before must replay after, or they are cleared.
    let (mut kept, mut cleared) = (false, false);
    if let Some(calc) = next.calculation.take() {
        match carry_group_calculation(&state.document, &next.document, calc, old, new)? {
            Carried::Unnamed(calc) => next.calculation = Some(calc),
            Carried::Kept(calc) => {
                next.calculation = Some(calc);
                kept = true;
            }
            Carried::Cleared => cleared = true,
        }
    }
    if let Some(mut prior) = next.prior_options_schedule_v1.take() {
        let (mut before, mut after) = (state.document.clone(), next.document.clone());
        before.settings = prior.settings.clone();
        after.settings = prior.settings.clone();
        match carry_group_calculation(&before, &after, prior.calculation.clone(), old, new)? {
            Carried::Unnamed(calc) => {
                prior.calculation = calc;
                next.prior_options_schedule_v1 = Some(prior);
            }
            Carried::Kept(calc) => {
                prior.calculation = calc;
                next.prior_options_schedule_v1 = Some(prior);
                kept = true;
            }
            Carried::Cleared => cleared = true,
        }
    }
    if kept {
        lines.push("the group Schedule it was calculated in".to_owned());
    }
    if cleared {
        lines.push("its saved Schedule results of the group did not replay under the new ID and are cleared: Schedule again".to_owned());
    }
    if let Some(path) = leftover(&serde_json::to_value(&next).map_err(crate::error)?, old) {
        return Err(format!(
            "Project {peer} still names {old} at {path}, which SAM cannot carry to a new Project ID. Nothing was changed."
));
    }
    if json(&next)? == json(state)? {
        return Ok(None);
    }
    Session::from_persisted_state(next.clone(), 1)
.map_err(|e| format!("Project {peer} would not open with {old}'s new Project ID ({e}). Nothing was changed."))?;
    Ok(Some((next, lines)))
}

/// One other project that follows the new ID.
#[derive(Clone, Debug)]
pub struct Peer {
    pub id: String,
    pub revision: i64,
    pub state: ProjectState,
    /// What follows, in plain words.
    pub lines: Vec<String>,
}

/// Everything in the workspace that follows, read from one snapshot of every project head.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Every other active project and its head revision when the plan was read: the commit refuses if any moved.
    pub others: BTreeMap<String, i64>,
    pub peers: Vec<Peer>,
}

/// The other projects of a standalone workspace that name `old`, carried to `new`.
pub fn plan(store: &Workspace, old: &str, new: &str) -> Result<Plan> {
    check_project_id(new)?;
    let all = store.project_ids_with_retired()?;
    require_unique(all.iter().map(String::as_str), old, new)?;
    let ids: Vec<String> = store.list()?.into_iter().map(|p| p.id).filter(|id| id != old).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let heads = store.load_project_group(&refs)?;
    let mut others = BTreeMap::new();
    let mut peers = Vec::new();
    for (id, record) in ids.iter().zip(heads) {
        others.insert(id.clone(), record.revision);
        if let Some((state, lines)) = carry_peer(&record.state, old, new)? {
            peers.push(Peer { id: id.clone(), revision: record.revision, state, lines });
        }
    }
    Ok(Plan { others, peers })
}

/// Write the session's renamed state in one transaction of the standalone workspace (Session::save).
pub(crate) fn save_renamed(store: &mut Workspace, stored_id: &str, expected: i64, state: &ProjectState) -> Result<i64> {
    let new = state.document.input.project.id.as_str();
    let plan = plan(store, stored_id, new)?;
    let rename = sam_storage::ProjectRename {
        old_id: stored_id,
        expected_revision: expected,
        state,
        peers: plan.peers.iter().map(|peer| (peer.revision, &peer.state)).collect(),
        others: plan.others.clone(),
    };
    store.commit_project_rename(&rename)
}

/// The Review's lines for what follows outside the project itself: other projects, the EPS placement, portfolios,
/// global calendar bindings, timesheets and the lock.
pub fn workspace_lines(store: &Workspace, old: &str, new: &str) -> Result<Vec<crate::ReviewLine>> {
    let plan = plan(store, old, new)?;
    let mut lines = Vec::new();
    for peer in &plan.peers {
        lines.push(crate::ReviewLine {
            subject: format!("Project {}", peer.id),
            field: peer.lines.join("; "),
            before: old.to_owned(),
            after: new.to_owned(),
        });
    }
    let facts = store.project_rename_facts(old)?;
    let mut fact = |subject: String, field: &str| lines.push(crate::ReviewLine { subject, field: field.into(), before: old.to_owned(), after: new.to_owned() });
    if let Some(node) = facts.eps_node {
        fact(format!("EPS {node}"), "Project placement");
    }
    for portfolio in facts.portfolios {
        fact(format!("Portfolio {portfolio}"), "Project");
    }
    for calendar in facts.calendar_bindings {
        fact(format!("Global calendar {calendar}"), "Project binding");
    }
    if facts.timesheet_lines > 0 {
        fact("Timesheets".into(), &format!("{} line(s) and project managers", facts.timesheet_lines));
    }
    if let Some(holder) = facts.exclusive_holder {
        fact(format!("Exclusive access held by {holder}"), "Project");
    }
    if facts.revisions > 0 {
        lines.push(crate::ReviewLine {
            subject: "Revision history".into(),
            field: "Kept byte for byte under the new ID".into(),
            before: format!("{} revision(s) of {old}", facts.revisions),
            after: format!("{} revision(s) of {new}, each recorded with the ID it was saved under", facts.revisions),
        });
    }
    Ok(lines)
}

// ---- the shared server's request: Preview and Commit stage the same rename -----------------------------------

/// A new Project ID for a shared project, made from the revision the user saw.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub new_id: String,
}

/// Another shared project that follows, with what follows in plain words.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SharedPeer {
    pub id: String,
    pub revision: i64,
    pub lines: Vec<String>,
}

/// The server's Preview: the renamed project (at the revision it was made from), the projects that follow and the
/// notes, bound by `preview_sha256`.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Preview {
    pub project: String,
    pub new_id: String,
    pub renamed: crate::lan::ProjectRevision,
    pub peers: Vec<SharedPeer>,
    pub notes: Vec<String>,
    pub preview_sha256: String,
}

/// What the Commit stored.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Receipt {
    pub previous_id: String,
    pub project: String,
    pub revision: i64,
    pub peers: Vec<(String, i64)>,
}

/// The identity a Preview and its Commit share: the old and new IDs, the base revision, the renamed state and every
/// other project's carried state with its revision. Object keys are canonical, as the schedule Preview's are.
pub fn preview_identity(old: &str, new: &str, expected: i64, renamed: &ProjectState, peers: &[(String, i64, ProjectState)]) -> Result<String> {
    let mut value = serde_json::to_value(("sam-project-rename-preview-v1", old, new, expected, renamed, peers)).map_err(crate::error)?;
    value.sort_all_objects();
    Ok(sha256(&serde_json::to_vec(&value).map_err(crate::error)?))
}

/// The Preview from the staged states (the server calls this inside its transaction).
pub fn shared_preview(
    old: &str, expected: i64, renamed: ProjectState, notes: Vec<String>, peers: &[(String, i64, ProjectState, Vec<String>)],
) -> Result<Preview> {
    let new = renamed.document.input.project.id.clone();
    let states: Vec<(String, i64, ProjectState)> = peers.iter().map(|(id, revision, state, _)| (id.clone(), *revision, state.clone())).collect();
    let preview_sha256 = preview_identity(old, &new, expected, &renamed, &states)?;
    Ok(Preview {
        project: old.to_owned(),
        new_id: new,
        renamed: crate::lan::ProjectRevision { revision: expected, state: renamed },
        peers: peers.iter().map(|(id, revision, _, lines)| SharedPeer { id: id.clone(), revision: *revision, lines: lines.clone() }).collect(),
        notes,
        preview_sha256,
    })
}

// ---- the carries ------------------------------------------------------------------------------------------------

/// {"subject": "project", "subject_id": <Project ID>}: the project's own codes and fields.
fn carry_project_subjects(value: &mut Value, old: &str, new: &str) {
    match value {
        Value::Object(map) => {
            if map.get("subject").and_then(Value::as_str) == Some("project")
                && map.get("subject_id").and_then(Value::as_str) == Some(old)
            {
                map.insert("subject_id".into(), Value::String(new.to_owned()));
            }
            for child in map.values_mut() {
                carry_project_subjects(child, old, new);
            }
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| carry_project_subjects(row, old, new)),
        _ => {}
    }
}

/// Saved Level settings of an open project group name its members. True when anything changed.
fn carry_leveling_options(state: &mut ProjectState, old: &str, new: &str) -> bool {
    let Some(group) = state.leveling_options.as_mut().and_then(|o| o.open_group.as_mut()) else { return false };
    let mut changed = false;
    if group.options_from == old {
        group.options_from = new.to_owned();
        changed = true;
    }
    if group.member_ids.iter().any(|id| id == old) {
        for id in &mut group.member_ids {
            if id == old {
                *id = new.to_owned();
            }
        }
        group.member_ids.sort();
        changed = true;
    }
    changed
}

/// Baseline capsules keep their snapshot bytes (their ID is its digest); the Project ID they were captured under is
/// recorded beside them (`captured_as`) when it differs from the project they now belong to. `own`: the renamed
/// project's own state, whose own capsules (no `inherited_from`) were captured under `old`. Returns how many capsules
/// of another project that were restored from `old` now name `new`.
fn carry_baselines(state: &mut ProjectState, old: &str, new: &str, own: bool) -> Result<usize> {
    let owner_after = if own { new.to_owned() } else { state.document.input.project.id.clone() };
    let owner_before = if own { old.to_owned() } else { owner_after.clone() };
    let mut restored = 0;
    for (id, capsule) in state.baselines.iter_mut() {
        if capsule.converted_from.as_deref() == Some(old) {
            return Err(format!("Baseline {id} was converted from project {old}, which is archived and keeps its ID. Nothing was changed."));
        }
        let readable = capsule.verify(id, &owner_before).is_ok();
        let mine = capsule.inherited_from.is_none() && own;
        let from_old = capsule.inherited_from.as_deref() == Some(old);
        if !mine && !from_old {
            continue;
        }
        let captured = capsule.captured_as.clone().unwrap_or_else(|| old.to_owned());
        if from_old {
            capsule.inherited_from = Some(new.to_owned());
            restored += 1;
        }
        capsule.captured_as = (captured != new).then_some(captured);
        // A capsule that was readable must stay readable; an unreadable one stays as it was (export only).
        if readable && let Err(e) = capsule.verify(id, &owner_after) {
            return Err(format!("Baseline {id} could not follow the new Project ID ({e}). Nothing was changed."));
        }
    }
    Ok(restored)
}

/// The saved results under the new ID, or `None` when they cannot be carried exactly. The engine's results do not
/// depend on the Project ID; each result is keyed by it and the saved input digests cover it, so those follow, and
/// the results must then replay exactly as the project's open check replays them.
fn rebase_calculation(
    before: &ProjectDocument, after: &ProjectDocument, mut calc: CalculatedSchedule, old: &str, new: &str,
) -> Result<Option<CalculatedSchedule>> {
    if !current(before, &calc)? {
        return Ok(None);
    }
    // The group it was calculated with names it too: links, finishes and result keys follow.
    if !rekey_calculation(&mut calc, old, new) {
        return Ok(None);
    }
    calc.input_sha256 = input_fingerprint(after)?;
    calc.settings_sha256 = sha256(&json(&after.settings)?);
    if let Some(transition) = &mut calc.transition_v1 {
        let mut prior = after.clone();
        for activity in &mut prior.input.activities {
            if let Some(was) = transition.before_activities.get(&activity.id) {
                *activity = was.clone();
            }
        }
        transition.before_input_sha256 = input_fingerprint(&prior)?;
    }
    if current(after, &calc)? && verify_saved_calculation(after, &calc)? == Some(true) {
        Ok(Some(calc))
    } else {
        Ok(None)
    }
}

/// What became of another project's saved results of a group with the renamed project.
enum Carried {
    /// They do not name it.
    Unnamed(CalculatedSchedule),
    /// They name it and follow.
    Kept(CalculatedSchedule),
    /// They named it and did not replay under the new ID.
    Cleared,
}

fn carry_group_calculation(
    before: &ProjectDocument, after: &ProjectDocument, mut calc: CalculatedSchedule, old: &str, new: &str,
) -> Result<Carried> {
    if leftover(&serde_json::to_value(&calc).map_err(crate::error)?, old).is_none() {
        return Ok(Carried::Unnamed(calc));
    }
    let replayed = current(before, &calc)? && verify_saved_calculation(before, &calc)? == Some(true);
    if !rekey_calculation(&mut calc, old, new) {
        return Ok(Carried::Cleared);
    }
    if replayed && !(current(after, &calc)? && verify_saved_calculation(after, &calc)? == Some(true)) {
        return Ok(Carried::Cleared);
    }
    Ok(Carried::Kept(calc))
}

/// A calculation's references to project `old`: its result keys, each open project's finish, and the linked group it
/// was calculated in (the other projects' inputs as they were, and the links). False when `new` is already there.
fn rekey_calculation(calc: &mut CalculatedSchedule, old: &str, new: &str) -> bool {
    for activity in &mut calc.activities {
        if activity.key.project == old {
            activity.key.project = new.to_owned();
        }
    }
    if let Some(finishes) = &mut calc.open_project_finishes_v1
        && let Some(finish) = finishes.remove(old)
        && finishes.insert(new.to_owned(), finish).is_some()
    {
        return false;
    }
    if let Some(linked) = &mut calc.linked_schedule_v1 {
        for peer in &mut linked.peers {
            if peer.input.project.id == new {
                return false;
            }
            if peer.input.project.id == old {
                rename_snapshot(&mut peer.input, old, new);
            }
        }
        for link in &mut linked.relationships {
            link.rekey_project(old, new);
        }
    }
    for closed in calc.closed_links_v1.iter_mut().flatten() {
        closed.relationship.rekey_project(old, new);
    }
    true
}

/// Another project's input as a group Schedule saw it, under its new ID: its ID and, when coded with the ID, its WBS
/// node (as the project's own rename carries them).
fn rename_snapshot(input: &mut sam_domain::schedule::ProjectSnapshot, old: &str, new: &str) {
    input.project.id = new.to_owned();
    if input.wbs.iter().any(|w| w.parent.is_none() && w.id == old) && !input.wbs.iter().any(|w| w.id == new) {
        for wbs in &mut input.wbs {
            if wbs.id == old {
                wbs.id = new.to_owned();
            }
            if wbs.parent.as_deref() == Some(old) {
                wbs.parent = Some(new.to_owned());
            }
        }
        for activity in &mut input.activities {
            if activity.wbs == old {
                activity.wbs = new.to_owned();
            }
        }
    }
}

// ---- the leftover check -----------------------------------------------------------------------------------------

/// A field that names a project by its ID.
fn names_project(key: &str) -> bool {
    (key.contains("project") && key != "source_project_id")
        || matches!(key, "inherited_from" | "converted_from" | "member_ids" | "options_from")
}

/// Records that keep the ID as it was when they were made: approval records of a conversion to the rules,
/// and the ID a baseline snapshot was captured under.
fn historical(key: &str) -> bool {
    matches!(key, "rules_conversion_v1" | "rules_conversion_v2" | "captured_as" | "source_project_id")
}

/// The path of the first place that still names `old` as a project, if any.
pub(crate) fn leftover(value: &Value, old: &str) -> Option<String> {
    fn walk(value: &Value, old: &str, path: &mut Vec<String>, under_project_key: bool) -> Option<String> {
        let here = |path: &Vec<String>| path.join(" \u{203a} ");
        match value {
            Value::String(text) if under_project_key && text == old => Some(here(path)),
            Value::Object(map) => {
                if map.get("subject").and_then(Value::as_str) == Some("project") && map.get("subject_id").and_then(Value::as_str) == Some(old) {
                    return Some(here(path));
                }
                for (key, child) in map {
                    if historical(key) {
                        continue;
                    }
                    path.push(key.clone());
                    // The retained file's Project IDs -> SAM Project IDs: the keys are the file's own.
                    if key == "source_project_ids" {
                        if let Value::Object(entries) = child
                            && let Some((file, _)) = entries.iter().find(|(_, sam)| sam.as_str() == Some(old))
                        {
                            path.push(file.clone());
                            return Some(here(path));
                        }
                        path.pop();
                        continue;
                    }
                    let project_key = names_project(key);
                    // A map keyed by project (open_project_finishes_v1, project_managers).
                    if project_key && let Value::Object(entries) = child && entries.contains_key(old) {
                        return Some(here(path));
                    }
                    // {"project": {"id": <Project ID>,...}}: a project snapshot (a peer's input).
                    if key == "project" && child.get("id").and_then(Value::as_str) == Some(old) {
                        return Some(here(path));
                    }
                    if let Some(found) = walk(child, old, path, project_key) {
                        return Some(found);
                    }
                    path.pop();
                }
                None
            }
            Value::Array(rows) => rows.iter().enumerate().find_map(|(i, row)| {
                path.push(i.to_string());
                let found = walk(row, old, path, under_project_key);
                path.pop();
                found
            }),
            _ => None,
        }
    }
    walk(value, old, &mut Vec::new(), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_leftover_check_reads_project_fields_and_skips_history_and_names() {
        let value = json!({
            "document": {"name": "P1", "activity_names": {"P1": "x"}, "input": {"project": {"id": "P2"}}},
            "rules_conversion_v2": {"options": [{"before": "P1"}]},
            "baselines": {"b": {"captured_as": "P1", "snapshot_json": "{\"id\":\"P1\"}"}},
        });
        assert_eq!(leftover(&value, "P1"), None);
        assert!(leftover(&json!({"document": {"settings": {"default_project": "P1"}}}), "P1").unwrap().ends_with("default_project"));
        assert!(leftover(&json!({"calculation": {"open_project_finishes_v1": {"P1": "2026-01-01 08:00"}}}), "P1").is_some());
        assert!(leftover(&json!({"peers": [{"input": {"project": {"id": "P1"}}}]}), "P1").is_some());
        assert!(leftover(&json!({"rows": [{"subject": "project", "subject_id": "P1"}]}), "P1").is_some());
        assert!(leftover(&json!({"leveling_options": {"open_group": {"member_ids": ["P0", "P1"]}}}), "P1").is_some());
    }

    #[test]
    fn uniqueness_ignores_letter_case_but_a_project_may_change_its_own_case() {
        assert!(require_unique(["ALPHA", "beta"], "ALPHA", "Beta").unwrap_err().contains("already used by project beta"));
        assert!(require_unique(["ALPHA", "beta"], "ALPHA", "alpha").is_ok());
        assert!(require_unique(["ALPHA"], "ALPHA", "GAMMA").is_ok());
    }
}
