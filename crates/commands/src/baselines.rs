use crate::{Result, Session, current, input_fingerprint, json, name, new_project_identity, validate, verify_saved_calculation, write_new};
use sam_domain::{
    baselines::{Baseline, BaselineContent, BaselineKind, BaselineMeta, BaselineSlot, LeveledDates},
    workspace::ProjectState,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct BaselineSummary {
    pub id: String,
    pub display_id: String,
    pub name: String,
    pub source_revision: Option<i64>,
    pub data_date: Option<String>,
    pub activity_count: Option<usize>,
    pub calculation: &'static str,
    pub engine_source_sha256: Option<String>,
    pub slots: Vec<BaselineSlot>,
    pub read_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherited_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xml_source: Option<sam_domain::baselines::XmlSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub converted_from: Option<String>,
    /// The standard Baseline Type, Date Added and Last Update Date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_added: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_update: Option<String>,
}

/// Frozen content of a capsule held as raw text, so a copy repeats the original
/// document and calculation bytes exactly and changes only the name.
#[derive(Deserialize)]
struct RawContent {
    source_revision: i64,
    document: Box<RawValue>,
    calculation: Option<Box<RawValue>>,
    #[serde(default)]
    leveled: Option<Box<RawValue>>,
}
#[derive(Serialize)]
struct RawCopy<'a> {
    kind: BaselineKind,
    name: &'a str,
    source_revision: i64,
    document: &'a RawValue,
    calculation: Option<&'a RawValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    leveled: Option<&'a RawValue>,
}

/// Default name of a copy: the project name and the number the new baseline will hold.
fn default_copy_name(state: &ProjectState) -> String {
    let project = state.document.name.trim();
    let taken: Vec<String> = state.baselines.values().filter_map(Baseline::raw_name).collect();
    let mut n = state.baselines.len() + 1;
    loop {
        let candidate = format!("{project} - B{n}");
        if !taken.iter().any(|name| name.trim() == candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn require_detachable(state: &ProjectState, id: &str) -> Result<()> {
    if state.baseline_assignments.values().any(|value| value == id) {
        return Err("Clear every baseline assignment of this snapshot before removing or restoring it (assign-baseline with the word current clears a slot)".into());
    }
    if state.performance_inputs.as_ref().is_some_and(|saved| saved.request.baseline_id == id) {
        return Err("Clear saved performance inputs before removing their baseline".into());
    }
    Ok(())
}

pub(crate) fn validate_saved(state: &ProjectState) -> Result<()> {
    sam_domain::baselines::validate(state)?;
    Ok(())
}

pub(crate) fn notices(state: &ProjectState) -> Vec<String> {
    state.baselines.iter().filter_map(|(id,b)|b.read(id,&state.document.input.project.id).err()
.map(|e|format!("{e}. Snapshot retained as export-only; live project remains editable. Use Project > Maintain Baselines > Export snapshot, or Tools > Project Revision History > Export revision for recovery. Snapshot {id}."))).collect()
}
pub(crate) fn recovery_notices(
    current: &ProjectState,
    previous: &ProjectState,
    saved: Option<&ProjectState>,
    revision: i64,
) -> Vec<String> {
    let mut result = vec![];
    for (id, b) in &current.baselines {
        if !previous.baselines.contains_key(id) {
            let label = b
.read(id, &current.document.input.project.id)
.map_or_else(|_| "Unreadable snapshot".into(), |b| b.name);
            let location = if saved.is_some_and(|s| s.baselines.get(id) == Some(b)) {
                format!("Saved revision {revision} retains it; export that revision for recovery.")
            } else {
                "Unsaved capture; Undo may restore it while it remains in this session's limited Undo history.".into()
            };
            result.push(format!(
                "Baseline {label:?} ({id}) removed from the active list by recovery. {location}"
));
        }
    }
    for slot in [
        BaselineSlot::Project,
        BaselineSlot::Primary,
        BaselineSlot::Secondary,
        BaselineSlot::Tertiary,
    ] {
        let before = current.baseline_assignments.get(&slot);
        let after = previous.baseline_assignments.get(&slot);
        if before != after {
            result.push(format!(
                "Baseline {slot:?} slot restored: {} -> {}. Unassigned means current project.",
                before.map_or("current project", String::as_str),
                after.map_or("current project", String::as_str)
));
        }
    }
    result
}

impl Session {
    /// Stage a deep copy of a committed project. Assignment is a separate undo step.
    pub fn capture_baseline(&mut self, label: &str) -> Result<String> {
        self.capture_baseline_with(label, BaselineMeta::default())
    }
    /// `capture_baseline` with the standard details kept beside the snapshot.
    pub fn capture_baseline_with(&mut self, label: &str, meta: BaselineMeta) -> Result<String> {
        self.capture_baseline_inner(label, meta, true)
    }
    /// `capture_baseline_with` for the browser try-out, where the project is held in memory as it goes and there is
    /// no commit: the baseline is a copy of the project as it is now.
    pub fn capture_baseline_in_memory(&mut self, label: &str, meta: BaselineMeta) -> Result<String> {
        self.capture_baseline_inner(label, meta, false)
    }
    fn capture_baseline_inner(&mut self, label: &str, meta: BaselineMeta, committed_only: bool) -> Result<String> {
        self.require_whole()?;
        meta.validate()?;
        name(label)?;
        sam_domain::safe_files::refuse_disguising("The baseline name", label)?;
        let label = label.trim();
        if committed_only && (self.dirty() || self.revision() < 1) {
            return Err("Commit current changes before capturing a baseline".into());
        }
        if self
.state
.baselines
.values()
.any(|b| b.raw_name().is_some_and(|name| name.trim() == label))
        {
            return Err("Baseline name already exists; choose a new name".into());
        }
        validate(self.document())?;
        if let Some(calc) = &self.state.calculation
            && !current(self.document(), calc)?
        {
            return Err(if committed_only {
                "Current calculation is stale; Schedule and Commit before capture".into()
            } else {
                "The schedule is out of date. Schedule the project (F9), then add the baseline.".to_string()
            });
        }
        let baseline = Baseline::capture(&BaselineContent {
            kind: BaselineKind::Snapshot,
            name: label.into(),
            // A snapshot's source revision is at least 1; the in-memory project has none until it is saved.
            source_revision: self.revision().max(1),
            document: self.document().clone(),
            calculation: self.state.calculation.clone(),
            leveled: self.leveled_dates()?,
        })?
.with_meta(meta);
        let id = baseline.id();
        let mut next = self.state.clone();
        if next.baselines.insert(id.clone(), baseline).is_some() {
            return Err("This baseline snapshot already exists".into());
        }
        validate_saved(&next)?;
        if json(&next)?.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("Baseline would exceed the 16 MiB workspace payload safety bound; no changes staged".into());
        }
        self.replace(next);
        Ok(id)
    }
    /// Stage the baselines the imported file carried for this project as baseline snapshots (B30 follow-up (k)):
    /// each baseline project in the retained XER or XML, read through the ordinary import, named as in the standard behaviour. Like a
    /// capture, it needs committed changes; nothing is assigned to a slot, and Commit saves it.
    pub fn import_baselines_from_source(&mut self) -> Result<Vec<String>> {
        self.import_baselines_from_source_named(None)
    }
    /// Baselines to Import (UI-05): import only the named baselines of the retained source. `None` imports every one.
    /// A name the source does not carry is refused, so a stale selection never imports something else.
    pub fn import_baselines_from_source_named(&mut self, names: Option<&[String]>) -> Result<Vec<String>> {
        self.require_whole()?;
        if self.dirty() || self.revision() < 1 {
            return Err("Commit current changes before importing baselines".into());
        }
        let context = sam_exchange::project_import::ImportContext::from_settings(&self.document().settings);
        let found = sam_exchange::baseline_import::from_document(self.document(), context)?;
        if found.is_empty() {
            return Err("The retained source file holds no baselines of this project".into());
        }
        let found: Vec<_> = match names {
            None => found,
            Some(names) => {
                if names.is_empty() {
                    return Err("Choose at least one baseline to import".into());
                }
                if let Some(missing) = names.iter().find(|n| !found.iter().any(|(label, _, _)| label == *n)) {
                    return Err(format!("The retained source file holds no baseline named {missing:?}; refresh the list"));
                }
                found.into_iter().filter(|(label, _, _)| names.contains(label)).collect()
            }
        };
        let mut next = self.state.clone();
        let mut ids = vec![];
        for (label, document, meta) in found {
            name(&label)?;
            let label = label.trim().to_owned();
            if next.baselines.values().any(|b| b.raw_name().is_some_and(|n| n.trim() == label)) {
                return Err(format!("A baseline named {label:?} already exists; rename or remove it before importing"));
            }
            validate(&document)?;
            // The standard Baseline Type, Date Added and Last Update Date as the file carries them.
            let baseline = Baseline::capture(&BaselineContent {
                kind: BaselineKind::Snapshot,
                name: label,
                source_revision: self.revision(),
                document,
                calculation: None,
                leveled: None,
            })?
.with_meta(meta);
            let id = baseline.id();
            if next.baselines.insert(id.clone(), baseline).is_some() {
                return Err("This baseline snapshot already exists".into());
            }
            ids.push(id);
        }
        validate_saved(&next)?;
        if json(&next)?.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("The imported baselines would exceed the 16 MiB workspace payload safety bound; no changes staged".into());
        }
        self.replace(next);
        Ok(ids)
    }
    /// For a project just read from a file: every baseline the file holds with it, and the one the file calls the project's own in that
    /// place. Not a step to undo. Returns how many there are; a project that has baselines already stays as it is.
    pub fn take_file_baselines(&mut self) -> Result<usize> {
        if !self.state.baselines.is_empty() || self.document().source_xer.is_none() { return Ok(0) }
        let context = sam_exchange::project_import::ImportContext::from_settings(&self.document().settings);
        let found = sam_exchange::baseline_import::from_document(self.document(), context.clone())?;
        if found.is_empty() { return Ok(0) }
        let current = sam_exchange::baseline_import::current(self.document(), context)?;
        let mut next = self.state.clone();
        for (label, document, meta) in found {
            name(&label)?;
            validate(&document)?;
            let own = current.as_deref() == Some(label.as_str());
            let mut label = label.trim().to_owned();
            // Two of one name in a file are two baselines all the same.
            let first = label.clone();
            for n in 2.. {
                if !next.baselines.values().any(|b| b.raw_name().is_some_and(|name| name.trim() == label)) { break; }
                label = format!("{first} ({n})");
            }
            let baseline = Baseline::capture(&BaselineContent { kind: BaselineKind::Snapshot, name: label, source_revision: 1, document, calculation: None, leveled: None })?.with_meta(meta);
            let id = baseline.id();
            if own { next.baseline_assignments.insert(BaselineSlot::Project, id.clone()); }
            next.baselines.insert(id, baseline);
        }
        validate_saved(&next)?;
        if json(&next)?.len() as u64 > crate::MAX_FILE_BYTES { return Err("with them the project would be larger than SAM keeps".into()); }
        let count = next.baselines.len();
        self.state = next;
        Ok(count)
    }
    /// Stage an independent copy of a readable snapshot in this project. The copy
    /// repeats the source's frozen document, calculation and revision byte for
    /// byte; only its name, and so its identity, differs. `None` uses the default name.
    pub fn copy_baseline(&mut self, source_id: &str, label: Option<&str>) -> Result<String> {
        self.copy_baseline_with(source_id, label, None)
    }
    /// `copy_baseline` with the copy's Date Added; the copy keeps the source's Baseline Type.
    pub fn copy_baseline_with(&mut self, source_id: &str, label: Option<&str>, added: Option<&str>) -> Result<String> {
        self.require_whole()?;
        let source = self.state.baselines.get(source_id).ok_or_else(|| format!("This project holds no saved baseline with the ID {source_id:?}. `workspace baselines DB ID` lists them."))?;
        source
.read(source_id, &self.document().input.project.id)
.map_err(|e| format!("Only a readable snapshot can be copied: {e}"))?;
        let label = match label.map(str::trim).filter(|l| !l.is_empty()) {
            Some(label) => label.to_owned(),
            None => default_copy_name(&self.state),
        };
        name(&label)?;
        if self.state.baselines.values().any(|b| b.raw_name().is_some_and(|n| n.trim() == label)) {
            return Err("Baseline name already exists; choose a new name".into());
        }
        let raw: RawContent = serde_json::from_str(&source.snapshot_json).map_err(|e| e.to_string())?;
        let snapshot_json = serde_json::to_string(&RawCopy {
            kind: BaselineKind::Snapshot,
            name: &label,
            source_revision: raw.source_revision,
            document: &raw.document,
            calculation: raw.calculation.as_deref(),
            leveled: raw.leveled.as_deref(),
        })
.map_err(|e| e.to_string())?;
        // The copy repeats the frozen document, so it keeps the Project ID the snapshot was captured under.
        let copy = Baseline {
            snapshot_json, inherited_from: source.inherited_from.clone(), xml_source: None, display_id: None,
            converted_from: source.converted_from.clone(), captured_as: source.captured_as.clone(),
            baseline_type: source.baseline_type.clone(), date_added: added.map(str::to_owned), last_update: None, shown: None,
        };
        copy.meta().validate()?;
        let id = copy.id();
        copy.read(&id, &self.document().input.project.id)
.map_err(|e| format!("The copy could not be read back; no changes staged: {e}"))?;
        let mut next = self.state.clone();
        if next.baselines.insert(id.clone(), copy).is_some() {
            return Err("This baseline snapshot already exists".into());
        }
        validate_saved(&next)?;
        if json(&next)?.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("Baseline would exceed the 16 MiB workspace payload safety bound; no changes staged".into());
        }
        self.replace(next);
        Ok(id)
    }
    /// Update Baseline (CONTROLS-003, SAM's own specification): re-capture the committed
    /// project under the snapshot's own name. The new immutable capsule replaces the old
    /// one in the active list and every slot that named the old one follows it; the old
    /// bytes stay in revision history. Returns the new snapshot ID.
    pub fn update_baseline(&mut self, id: &str) -> Result<String> {
        self.require_whole()?;
        self.update_baseline_with(id, None).map(|(id, _)| id)
    }

    pub(crate) fn update_baseline_with(
        &mut self, id: &str, options: Option<&crate::baseline_update::Options>,
) -> Result<(String, Option<crate::baseline_update::Membership>)> {
        let old = self.updatable(id)?;
        if self.dirty() || self.revision() < 1 {
            return Err("Commit current changes before updating a baseline".into());
        }
        validate(self.document())?;
        if let Some(calc) = &self.state.calculation
            && !current(self.document(), calc)?
        {
            return Err("Current calculation is stale; Schedule and Commit before update".into());
        }
        let mut leveled = None;
        let (document, calculation, selection) = if let Some(options) = options {
            let (document, membership) = crate::baseline_update::merge(self, &old, options)?;
            if json(&document)? == json(&old.document)? {
                return Ok((id.into(), Some(membership)));
            }
            let calculation = old.calculation.filter(|calc| current(&document, calc).unwrap_or(false));
            (document, calculation, Some(membership))
        } else {
            leveled = self.leveled_dates()?;
            (self.document().clone(), self.state.calculation.clone(), None)
        };
        let capsule = Baseline::capture(&BaselineContent {
            kind: BaselineKind::Snapshot,
            name: old.name,
            source_revision: self.revision(),
            document,
            calculation,
            leveled,
        })?;
        Ok((self.replace_capsule(id, capsule)?, selection))
    }
    /// Rename a snapshot. The frozen document, calculation and revision repeat byte for
    /// byte; only the name, and so the identity, changes. Slots follow the new identity.
    pub fn rename_baseline(&mut self, id: &str, label: &str) -> Result<String> {
        self.require_whole()?;
        self.updatable(id)?;
        name(label)?;
        sam_domain::safe_files::refuse_disguising("The baseline name", label)?;
        let label = label.trim();
        if self.state.baselines.iter().any(|(other, b)| other != id && b.raw_name().is_some_and(|n| n.trim() == label)) {
            return Err("Baseline name already exists; choose a new name".into());
        }
        let source = &self.state.baselines[id];
        if source.raw_name().is_some_and(|n| n.trim() == label) {
            return Err("The snapshot already has this name".into());
        }
        let raw: RawContent = serde_json::from_str(&source.snapshot_json).map_err(|e| e.to_string())?;
        let captured_as = source.captured_as.clone();
        let snapshot_json = serde_json::to_string(&RawCopy {
            kind: BaselineKind::Snapshot,
            name: label,
            source_revision: raw.source_revision,
            document: &raw.document,
            calculation: raw.calculation.as_deref(),
            leveled: raw.leveled.as_deref(),
        })
.map_err(|e| e.to_string())?;
        // The frozen document repeats byte for byte, so the Project ID it was captured under stays with it.
        let capsule = Baseline {
            snapshot_json, inherited_from: None, xml_source: None, display_id: None, converted_from: None, captured_as,
            baseline_type: None, date_added: None, last_update: None, shown: None,
        };
        self.replace_capsule(id, capsule)
    }
    /// A snapshot this project owns and can read, with no saved performance input on it.
    pub(crate) fn updatable(&self, id: &str) -> Result<BaselineContent> {
        let capsule = self.state.baselines.get(id).ok_or_else(|| format!("This project holds no saved baseline with the ID {id:?}. `workspace baselines DB ID` lists them."))?;
        if capsule.inherited_from.is_some() {
            return Err("Update or rename the snapshot from its owning project".into());
        }
        let content = capsule.read(id, &self.document().input.project.id)
.map_err(|e| format!("Only a readable snapshot can be updated or renamed: {e}"))?;
        if self.state.performance_inputs.as_ref().is_some_and(|saved| saved.request.baseline_id == id) {
            return Err("Clear saved performance inputs before updating or renaming their baseline".into());
        }
        Ok(content)
    }
    /// Swap `old_id` for `capsule` and carry every slot that named the old one.
    pub(crate) fn replace_capsule(&mut self, old_id: &str, mut capsule: Baseline) -> Result<String> {
        self.require_whole()?;
        let previous = &self.state.baselines[old_id];
        capsule.xml_source.clone_from(&previous.xml_source);
        capsule.converted_from.clone_from(&previous.converted_from);
        // The standard Baseline Type, Date Added and Last Update Date stay with the baseline.
        if capsule.meta() == BaselineMeta::default() {
            capsule = capsule.with_meta(previous.meta());
        }
        if previous.display_id.is_some() || previous.xml_source.is_none() {
            capsule.display_id = Some(previous.display_id(old_id));
        }
        let new_id = capsule.id();
        if new_id == old_id {
            return Err("The snapshot already matches; nothing to update".into());
        }
        capsule.read(&new_id, &self.document().input.project.id)
.map_err(|e| format!("The replacement could not be read back; no changes staged: {e}"))?;
        let mut next = self.state.clone();
        next.baselines.remove(old_id);
        if next.baselines.insert(new_id.clone(), capsule).is_some() {
            return Err("This baseline snapshot already exists".into());
        }
        for value in next.baseline_assignments.values_mut() {
            if value == old_id {
                value.clone_from(&new_id);
            }
        }
        validate_saved(&next)?;
        sam_domain::earned_value::validate_saved(&next)?;
        if json(&next)?.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("Baseline would exceed the 16 MiB workspace payload safety bound; no changes staged".into());
        }
        self.replace(next);
        Ok(new_id)
    }
    /// The standard Maintain Baselines details: Baseline Type, Date Added and Last Update Date of a baseline this
    /// project holds. They sit beside the frozen snapshot, so the baseline's ID and its slots do not change. Commit
    /// saves; Undo restores.
    pub fn set_baseline_meta(&mut self, id: &str, meta: BaselineMeta) -> Result<()> {
        self.require_whole()?;
        meta.validate()?;
        let capsule = self.state.baselines.get(id).ok_or_else(|| format!("This project holds no saved baseline with the ID {id:?}. `workspace baselines DB ID` lists them."))?;
        if capsule.meta() == meta {
            return Ok(());
        }
        let mut next = self.state.clone();
        let updated = next.baselines.remove(id).expect("checked above").with_meta(meta);
        next.baselines.insert(id.to_owned(), updated);
        validate_saved(&next)?;
        self.replace(next);
        Ok(())
    }
    /// None means the current project; it does not select another saved baseline.
    pub fn assign_baseline(&mut self, slot: BaselineSlot, id: Option<&str>) -> Result<()> {
        self.require_whole()?;
        let mut next = self.state.clone();
        if let Some(id) = id {
            self.baseline(id)?;
            next.baseline_assignments.insert(slot, id.into());
        } else {
            next.baseline_assignments.remove(&slot);
        }
        if json(&next)? != json(&self.state)? {
            self.replace(next);
        }
        Ok(())
    }
    /// Stage removal only after every explicit reference has been cleared.
    pub fn remove_baseline(&mut self, id: &str) -> Result<()> {
        self.require_whole()?;
        self.baseline(id)?; // Unreadable capsules remain export-only.
        require_detachable(&self.state, id)?;
        let mut next = self.state.clone();
        next.baselines.remove(id);
        validate_saved(&next)?;
        sam_domain::earned_value::validate_saved(&next)?;
        self.replace(next);
        Ok(())
    }

    /// Every check of a restore, in memory: the revision, the baseline, the new project's ID and the historical revision the
    #[cfg(feature = "local-store")]
    fn restore_plan(
        store: &Workspace,
        owner_id: &str,
        expected_revision: i64,
        baseline_id: &str,
        destination_id: &str,
) -> Result<(ProjectState, ProjectState)> {
        let record = store.load(owner_id)?;
        if record.revision != expected_revision {
            return Err(format!("Restore conflict: expected revision {expected_revision}, stored revision {}.", record.revision).into());
        }
        let restore = BaselineRestore::prepare(record.state, baseline_id, destination_id)?;
        // The restored project's ID fits Admin Preferences, ID Lengths.
        store.admin_preferences()?.settings.id_lengths.check(sam_domain::admin_preferences::IdKind::Project, destination_id)?;
        let captured = store.load_revision(owner_id, restore.source_revision())?;
        restore.finish(captured)
    }

    /// Restore the selected immutable local snapshot as an editable project.
    #[cfg(feature = "local-store")]
    pub fn restore_baseline_project(
        store: &mut Workspace,
        owner_id: &str,
        expected_revision: i64,
        baseline_id: &str,
        destination_id: &str,
) -> Result<(i64, i64)> {
        let (owner, restored) = Self::restore_plan(store, owner_id, expected_revision, baseline_id, destination_id)?;
        Ok(store.save_baseline_restore(expected_revision, &owner, &restored)?)
    }

    /// What `restore_baseline_project` would refuse, without saving: a Preview that passes is a restore that passes.
    #[cfg(feature = "local-store")]
    pub fn check_restore_baseline_project(
        store: &Workspace,
        owner_id: &str,
        expected_revision: i64,
        baseline_id: &str,
        destination_id: &str,
) -> Result<()> {
        Self::restore_plan(store, owner_id, expected_revision, baseline_id, destination_id)?;
        if store.list()?.iter().any(|row| row.id == destination_id) {
            return Err(format!("The workspace already holds a project {destination_id}. Choose another ID for the restored project. Nothing was created.").into());
        }
        Ok(())
    }
}

/// Storage-independent restore plan. Backends load the exact historical owner
/// revision and publish both validated states together with their placement changes.
pub struct BaselineRestore {
    owner: ProjectState,
    snapshot: BaselineContent,
    destination_id: String,
}

impl BaselineRestore {
    pub fn prepare(mut owner: ProjectState, baseline_id: &str, destination_id: &str) -> Result<Self> {
        crate::resource_distribution::require_unplanned_recovery(&owner.document)?;
        let owner_id = &owner.document.input.project.id;
        new_project_identity(destination_id)?;
        if owner_id == destination_id {
            return Err("Restore requires a distinct destination project ID".into());
        }
        let capsule = owner.baselines.get(baseline_id).ok_or_else(|| format!("This project holds no saved baseline with the ID {baseline_id:?}. `workspace baselines DB ID` lists them."))?;
        if capsule.converted_from.is_some() {
            return Err("This baseline's source is retained in the conversion archive. Restore requires archive recovery.".into());
        }
        if capsule.inherited_from.is_some() {
            return Err("Restore the snapshot from its owning project".into());
        }
        require_detachable(&owner, baseline_id)?;
        let snapshot = capsule.read(baseline_id, owner_id)?;
        crate::resource_distribution::require_unplanned_recovery(&snapshot.document)?;
        // The restored project would carry code records no codes Preview approved.
        sam_domain::structure_codes::require_reviewed_admission(&snapshot.document)?;
        // The restored project would carry threshold records no thresholds Preview approved.
        sam_domain::thresholds::require_reviewed_admission(&snapshot.document)?;
        sam_domain::subject_udf::require_reviewed_admission(&snapshot.document)?;
        crate::compat_conversion::require_conversion_record(&snapshot.document, "Nothing was created.")?;
        owner.baselines.remove(baseline_id);
        validate_saved(&owner)?;
        Ok(Self { owner, snapshot, destination_id: destination_id.into() })
    }

    pub fn source_revision(&self) -> i64 {
        self.snapshot.source_revision
    }

    pub fn finish(self, captured: ProjectState) -> Result<(ProjectState, ProjectState)> {
        let Self { owner, snapshot, destination_id } = self;
        let current_owner = &owner.document.input.project.id;
        if json(&snapshot.document)? != json(&captured.document)?
            || json(&snapshot.calculation)? != json(&captured.calculation)?
        {
            return Err("The baseline does not match its captured workspace revision".into());
        }

        let mut document = snapshot.document;
        let mut calculation = snapshot.calculation;
        if let Some(saved) = &calculation
            && verify_saved_calculation(&document, saved)? != Some(true)
        {
            return Err("Restore requires a replayable saved schedule. The baseline remains available.".into());
        }
        // Project ID changed since. The snapshot's records name that ID.
        let owner_id = &document.input.project.id.clone();
        sam_exchange::source_names::restore_project_source(&mut document, &destination_id, &snapshot.name)?;
        document.input.project.id.clone_from(&destination_id);
        document.settings.default_project.clone_from(&destination_id);
        document.name = snapshot.name;
        for link in &mut document.interproject_relationships {
            link.rekey_project(owner_id, &destination_id);
        }
        let mut restored = Session::new(document)?.state;
        if let Some(saved) = &mut calculation {
            for activity in &mut saved.activities {
                activity.key.project.clone_from(&destination_id);
            }
            if let Some(finishes) = &mut saved.open_project_finishes_v1 {
                let finish = finishes.remove(owner_id).ok_or("The baseline is missing its saved project finish")?;
                if finishes.insert(destination_id.clone(), finish).is_some() {
                    return Err("The destination ID identifies another project in the saved schedule".into());
                }
            }
            if let Some(linked) = &mut saved.linked_schedule_v1 {
                if linked.peers.iter().any(|peer| peer.input.project.id == destination_id) {
                    return Err("The destination ID identifies another project in the saved schedule".into());
                }
                for link in &mut linked.relationships {
                    link.rekey_project(owner_id, &destination_id);
                }
            }
            if let Some(links) = &mut saved.closed_links_v1 {
                for link in links {
                    link.relationship.rekey_project(owner_id, &destination_id);
                }
            }
            saved.input_sha256 = input_fingerprint(&restored.document)?;
            saved.settings_sha256 = sam_domain::sha256(&json(&restored.document.settings)?);
            saved.engine_source_sha256 = sam_engine::source_hash();
            if let Some(transition) = &mut saved.transition_v1 {
                let mut before = restored.document.clone();
                for activity in &mut before.input.activities {
                    if let Some(prior) = transition.before_activities.get(&activity.id) {
                        *activity = prior.clone();
                    }
                }
                transition.before_input_sha256 = input_fingerprint(&before)?;
            }
            if !current(&restored.document, saved)?
                || verify_saved_calculation(&restored.document, saved)? != Some(true)
            {
                return Err("The saved baseline dates could not be reproduced for the restored project".into());
            }
        }
        restored.calculation = calculation;
        restored.activity_planned_finishes = captured.activity_planned_finishes;
        if let Some(reference_id) = captured.baseline_assignments.get(&BaselineSlot::Project) {
            let mut reference = captured.baselines.get(reference_id)
.ok_or("The historical project baseline reference is missing")?.clone();
            let historical_owner = &captured.document.input.project.id;
            reference.read(reference_id, historical_owner)?;
            if reference.inherited_from.is_none() {
                reference.inherited_from = Some(current_owner.clone());
                if historical_owner != current_owner && reference.captured_as.is_none() {
                    reference.captured_as = Some(historical_owner.clone());
                }
            }
            restored.baselines.insert(reference_id.clone(), reference);
            restored.baseline_assignments.insert(BaselineSlot::Project, reference_id.clone());
        }
        validate_saved(&restored)?;
        Ok((owner, restored))
    }
}

impl Session {
    /// A snapshot as comparisons, reports and exports read it: its dates are the leveled ones when it was taken of
    /// a project leveled on the standard rules. The leveled dates are
    /// verified against the frozen document first. Restore, rename and update read the capsule itself (`read`).
    pub fn baseline(&self, id: &str) -> Result<BaselineContent> {
        let content = self
.state
.baselines
.get(id)
.ok_or_else(|| format!("Unknown baseline snapshot ID {id}: this project has no baseline with that ID. workspace baselines DB PROJECT_ID lists them."))?
.read(id, &self.document().input.project.id)?;
        dated_content(content)
    }

    /// The leveled dates of the accepted scenario, when it was leveled on the standard rules from the current document and
    /// Schedule, as baselines keep them (`BaselineContent::leveled`).
    pub(crate) fn leveled_dates(&self) -> Result<Option<LeveledDates>> {
        let (Some(accepted), Some(leveled)) = (&self.state.accepted_leveling, self.compat_leveled_calculation()?) else {
            return Ok(None);
        };
        if accepted.proposal.open_group.is_some() || !accepted.proposal.closed_project_demand.is_empty() {
            return Ok(None);
        }
        Ok(Some(LeveledDates {
            request_json: accepted.proposal.request_json.clone(),
            scheduled_finish: leveled.project_finish_v1.clone(),
            activities: leveled.activities,
        }))
    }
    pub fn list_baselines(&self) -> Vec<BaselineSummary> {
        self.state
.baselines
.iter()
.map(|(id, capsule)| {
                let parsed = capsule.read(id, &self.document().input.project.id);
                let read_error = parsed.as_ref().err().cloned();
                let baseline = parsed.ok();
                BaselineSummary {
                    id: id.clone(),
                    display_id: capsule.display_id(id),
                    name: baseline.as_ref().map_or_else(
                        || {
                            capsule
.raw_name()
.unwrap_or_else(|| "Unreadable snapshot".into())
                        },
                        |b| b.name.clone(),
),
                    source_revision: baseline.as_ref().map(|b| b.source_revision),
                    data_date: baseline
.as_ref()
.map(|b| b.document.input.project.data_date.clone()),
                    activity_count: baseline.as_ref().map(|b| b.document.input.activities.len()),
                    calculation: if baseline.is_none() {
                        "unreadable_export_only"
                    } else if baseline.as_ref().is_some_and(|b| b.calculation.is_some()) {
                        "historical_independent_cpm"
                    } else {
                        "not_calculated"
                    },
                    engine_source_sha256: baseline
.as_ref()
.and_then(|b| b.calculation.as_ref())
.map(|c| c.engine_source_sha256.clone()),
                    slots: self
.state
.baseline_assignments
.iter()
.filter(|(_, value)| *value == id)
.map(|(slot, _)| *slot)
.collect(),
                    read_error,
                    inherited_from: capsule.inherited_from.clone(),
                    xml_source: capsule.xml_source.clone(),
                    converted_from: capsule.converted_from.clone(),
                    baseline_type: capsule.baseline_type.clone(),
                    date_added: capsule.date_added.clone(),
                    last_update: capsule.last_update.clone(),
                }
            })
.collect()
    }
    pub fn export_baseline(&self, id: &str, path: &Path) -> Result<()> {
        write_new(path, self.baseline_bytes(id)?)
    }
    pub fn baseline_bytes(&self, id: &str) -> Result<&[u8]> {
        let b = self
.state
.baselines
.get(id)
.ok_or_else(|| format!("Unknown baseline snapshot ID {id}: this project has no baseline with that ID. workspace baselines DB PROJECT_ID lists them."))?;
        Ok(b.snapshot_json.as_bytes())
    }
    // The standard XER export carries no baseline,
    // so SAM's XER exports write none and say nothing about them (baselinexml). XML writes each baseline as a
    // BaselineProject (`xml_exchange`, `exchange::compat_xml::from_xer_with_baselines`).
}

/// A baseline's content with its dates the leveled ones, when it was marked as leveled (`BaselineContent::leveled`):
/// the marked dates must equal what the same leveling gives on the frozen document, else the snapshot is refused.
pub(crate) fn dated_content(mut content: BaselineContent) -> Result<BaselineContent> {
    let Some(leveled) = content.leveled.take() else { return Ok(content) };
    crate::leveling::verify_leveled_dates(&content.document, &leveled)?;
    if let Some(calc) = &mut content.calculation {
        calc.activities = leveled.activities;
        calc.project_finish_v1 = leveled.scheduled_finish;
    }
    Ok(content)
}
