//! Atomic local activity clipboard. Unknown source records are never discarded.
use crate::{RenumberRow, Result, Session, json, project_identity, renumber_duplicates, validate};
use sam_domain::{
    activity_codes::CodeAssignment, activity_udf::FieldValue, expenses::ActivityExpense,
    workspace::ProjectDocument,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CopyOptions {
    pub relationships: bool,
    pub only_between: bool,
    pub resources: bool,
    pub assignment_codes: bool,
    pub activity_codes: bool,
    pub expenses: bool,
    pub steps: bool,
    pub specifications: bool,
    pub attributes: bool,
    pub documents: bool,
    pub risks: bool,
}

#[derive(Clone, Debug)]
pub struct ActivityClipboard {
    pub project: String,
    pub activities: Vec<String>,
    pub cut: bool,
    source: Vec<u8>,
}

impl Session {
    pub fn copy_activities(&self, ids: Vec<String>, cut: bool) -> Result<ActivityClipboard> {
        if ids.is_empty() {
            return Err("Select at least one activity".into());
        }
        let mut seen = BTreeSet::new();
        let available: BTreeSet<_> = self
.document()
.input
.activities
.iter()
.map(|a| a.id.as_str())
.collect();
        for id in &ids {
            if !seen.insert(id.to_ascii_uppercase()) || !available.contains(id.as_str()) {
                return Err("The selected activities changed; select them again".into());
            }
        }
        Ok(ActivityClipboard {
            project: self.document().input.project.id.clone(),
            activities: ids,
            cut,
            source: json(&self.state)?,
        })
    }

    /// True while the copied activities still match the open working copy exactly. A reviewed
    /// Paste recomputes the clipboard from the working copy, so the desktop asks this first to
    /// keep the "copy the activities again" refusal. Read-only; it grants no authority.
    pub fn clipboard_is_current(&self, clip: &ActivityClipboard) -> bool {
        clip.project == self.document().input.project.id && json(&self.state).is_ok_and(|now| clip.source == now)
    }

    pub fn paste_activities(
        &mut self,
        clip: &ActivityClipboard,
        wbs: &str,
        rows: &[RenumberRow],
        options: &CopyOptions,
) -> Result<Vec<String>> {
        crate::resource_distribution::require_unplanned_recovery(self.document())?;
        if clip.project != self.document().input.project.id || clip.source != json(&self.state)? {
            return Err("The copied project changed; copy the activities again".into());
        }
        if !self.document().input.wbs.iter().any(|w| w.id == wbs) {
            return Err("Select a WBS band in the current project".into());
        }
        ensure_known(self.document())?;
        let source: BTreeSet<_> = clip.activities.iter().cloned().collect();
        if options.resources || clip.cut {
            for activity in self
.document()
.input
.activities
.iter()
.filter(|a| source.contains(&a.id))
            {
                for value in &activity.resources {
                    sam_domain::assignments::ResourceAssignment::read(value)?;
                }
            }
        }
        let map = checked_mapping(&clip.activities, rows)?;
        let occupied: Vec<_> = self
.document()
.input
.activities
.iter()
.filter(|a| !clip.cut || !source.contains(&a.id))
.map(|a| a.id.clone())
.collect();
        if !renumber_duplicates(rows, &occupied).is_empty() {
            return Err("Duplicate Activity IDs require new values".into());
        }
        if self.document().source_xer.is_some() {
            if !self.document().resource_details.is_empty() || !self.document().resource_cost_accounts.is_empty() {
                return Err("Source-backed paste with material, role or resource cost records requires exchange support".into());
            }
            return self.paste_source_activities(clip, wbs, &map, options);
        }
        let mut next = self.state.clone();
        clone_selected_activities(&mut next, clip, wbs, &map, options)?;
        crate::activity_details::copy(&mut next.document, self.document(), &map, clip.cut, options)?;
        validate(&next.document)?;
        next.calculation = None;
        next.prior_options_schedule_v1 = None;
        next.accepted_leveling = None;
        let ids = clip.activities.iter().map(|id| map[id].clone()).collect();
        self.require_id_lengths(&next.document)?;
        self.require_resource_review(&next.document, crate::reviewed_families::IDENTITY_CASCADE, None)?;
        crate::resource_local_review::require_payload(&self.state,&next)?;
        self.replace_following(next, moved(clip, &map));
        Ok(ids)
    }

    fn paste_source_activities(
        &mut self,
        clip: &ActivityClipboard,
        wbs: &str,
        mapping: &BTreeMap<String, String>,
        options: &CopyOptions,
) -> Result<Vec<String>> {
        let current = self.document();
        let source = current.source_xer.as_ref().ok_or("Missing source schedule")?;
        let encoding = sam_exchange::TextEncoding::parse(&source.encoding)?;
        let context = sam_exchange::project_import::ImportContext::from_settings(&current.settings);
        let original =
            sam_exchange::project_import::preview(source.bytes.clone(), encoding, context.clone())?;
        // Untouched imports can have the same tolerant XER forms accepted by the standard behaviour;
        // don't require the stricter name-edit writer merely to copy them.
        let mut original_input = original.document.input.clone();
        original_input.case_id.clone_from(&current.input.case_id);
        let (mut base, materialized) = if json(&current.input)? == json(&original_input)?
            && current.activity_names == original.document.activity_names
            && current.wbs_names == original.document.wbs_names
            && current.activity_source_codes.iter().all(|(a, b)| a == b)
        {
            (source.bytes.clone(), true)
        } else {
            match materialize_supported_edits(current, &original.document, encoding, &context) {
                Ok(bytes) => (bytes, true),
                Err(_) => {
                    let bytes =
                        sam_exchange::source_clipboard::canonicalize(&source.bytes, encoding)?;
                    let normalized = sam_exchange::project_import::preview(
                        bytes.clone(),
                        encoding,
                        context.clone(),
)?;
                    let mut working = current.clone();
                    working.original_source_xer = current
.original_source_xer
.clone()
.or(current.source_xer.clone());
                    let mut canonical = source.clone();
                    canonical.sha256 = sam_domain::sha256(&bytes);
                    canonical.bytes = bytes;
                    working.source_xer = Some(canonical);
                    match materialize_supported_edits(
                        &working,
                        &normalized.document,
                        encoding,
                        &context,
) {
                        Ok(bytes) => (bytes, true),
                        // Keep the editable inputs in the workspace. The existing
                        // XER export guard will refuse changes it cannot write.
                        Err(_) => (source.bytes.clone(), false),
                    }
                }
            }
        };
        let mut preview =
            sam_exchange::project_import::preview(base.clone(), encoding, context.clone())?;
        let mut projected = preview.document.input.clone();
        projected.case_id.clone_from(&current.input.case_id);
        if materialized
            && (json(&current.input)? != json(&projected)?
                || current.activity_names != preview.document.activity_names
                || current.wbs_names != preview.document.wbs_names)
        {
            return Err("Source copy cannot preserve the current project edits".into());
        }
        let wbs_map = preview
.report
.identity_maps
.get("PROJWBS")
.ok_or("Missing source WBS identities")?;
        let source_wbs: BTreeMap<_, _> = wbs_map
.iter()
.map(|(id, code)| (code.clone(), id.clone()))
.collect();
        let destination = if let Some(id) = source_wbs.get(wbs) {
            id.clone()
        } else {
            let by_id: BTreeMap<_, _> = current
.input
.wbs
.iter()
.map(|node| (node.id.as_str(), node))
.collect();
            let mut chain = Vec::new();
            let mut cursor = wbs;
            let mut visited = BTreeSet::new();
            let parent = loop {
                if let Some(parent) = source_wbs.get(cursor) {
                    break parent.clone();
                }
                if !visited.insert(cursor.to_owned()) {
                    return Err("WBS parent cycle".into());
                }
                let node = by_id.get(cursor).ok_or("Destination WBS is missing")?;
                chain.push(sam_exchange::source_clipboard::NewWbs {
                    code: node.id.clone(),
                    name: current
.wbs_names
.get(&node.id)
.ok_or("WBS name is missing")?
.clone(),
                });
                cursor = node
.parent
.as_deref()
.ok_or("Destination WBS has no source ancestor")?;
            };
            chain.reverse();
            let (new_base, ids) =
                sam_exchange::source_clipboard::add_wbs_chain(&base, encoding, &parent, &chain)?;
            base = new_base;
            preview =
                sam_exchange::project_import::preview(base.clone(), encoding, context.clone())?;
            ids.last().cloned().ok_or("Destination WBS is missing")?
        };
        let tasks = preview
.report
.identity_maps
.get("TASK")
.ok_or("Missing source activity identities")?;
        let task_ids: BTreeMap<_, _> = tasks
.iter()
.map(|(id, code)| (code.as_str(), id.as_str()))
.collect();
        let mut selected = BTreeMap::new();
        let claimed_source_codes: BTreeSet<_> = current
.activity_source_codes
.values()
.map(String::as_str)
.collect();
        for id in &clip.activities {
            let original_id = if materialized {
                id
            } else {
                if !current.activity_source_codes.contains_key(id)
                    && claimed_source_codes.contains(id.as_str())
                {
                    continue;
                }
                current.activity_source_codes.get(id).unwrap_or(id)
            };
            if let Some(source_id) = task_ids.get(original_id.as_str()) {
                selected.insert(
                    source_id.to_string(),
                    (mapping[id].clone(), destination.clone()),
);
            } else if current.activity_source_codes.contains_key(id) {
                return Err("Selected activity's original source identity is missing".into());
            }
        }
        let opts = sam_exchange::source_clipboard::Options {
            relationships: options.relationships,
            only_between: options.only_between,
            resources: options.resources,
            assignment_codes: options.assignment_codes,
            activity_codes: options.activity_codes,
            notes: options.specifications,
            steps: options.steps,
            expenses: options.expenses,
            attributes: options.attributes,
            documents: options.documents,
            risks: options.risks,
        };
        let bytes = if selected.is_empty() {
            base
        } else {
            sam_exchange::source_clipboard::copy_records(
                &base, encoding, &selected, &opts, clip.cut,
)?
        };
        let imported = sam_exchange::project_import::preview(bytes, encoding, context)?.document;
        let mut next = self.state.clone();
        let before = next.document.clone();
        clone_selected_activities(&mut next, clip, wbs, mapping, options)?;
        if materialized {
            next.document.activity_source_codes.clear();
        }
        next.document.original_source_xer = before
.original_source_xer
.clone()
.or(before.source_xer.clone());
        next.document.source_xer = imported.source_xer;
        validate(&next.document)?;
        next.calculation = None;
        next.prior_options_schedule_v1 = None;
        next.accepted_leveling = None;
        self.require_id_lengths(&next.document)?;
        self.require_resource_review(&next.document, crate::reviewed_families::IDENTITY_CASCADE, None)?;
        crate::resource_local_review::require_payload(&self.state,&next)?;
        self.replace_following(next, moved(clip, mapping));
        Ok(clip
.activities
.iter()
.map(|id| mapping[id].clone())
.collect())
    }

    /// Rename the selected activities simultaneously so swaps never collide
    /// with an intermediate ID. All supported references move in one undo step.
    pub fn renumber_activities(&mut self, rows: &[RenumberRow]) -> Result<()> {
        self.require_whole()?;
        crate::resource_distribution::require_unplanned_recovery(self.document())?;
        let ids: Vec<_> = rows.iter().map(|r| r.original.clone()).collect();
        if ids.is_empty() {
            return Err("Select at least one activity".into());
        }
        let map = checked_mapping(&ids, rows)?;
        ensure_known(self.document())?;
        let selected: BTreeSet<_> = ids.iter().cloned().collect();
        let available: BTreeSet<_> = self
.document()
.input
.activities
.iter()
.map(|a| a.id.as_str())
.collect();
        if ids.iter().any(|id| !available.contains(id.as_str())) {
            return Err("The selected activities changed; select them again".into());
        }
        let occupied: Vec<_> = self
.document()
.input
.activities
.iter()
.filter(|a| !selected.contains(&a.id))
.map(|a| a.id.clone())
.collect();
        if !renumber_duplicates(rows, &occupied).is_empty() {
            return Err("Duplicate Activity IDs require new values".into());
        }
        let source_ids: BTreeSet<String> = if self.document().source_xer.is_some() {
            crate::source_report(self.document())?
.identity_maps
.get("TASK")
.ok_or("Missing source identity map")?
.values()
.cloned()
.collect()
        } else {
            BTreeSet::new()
        };
        let mut next = self.state.clone();
        let old_source = next.document.activity_source_codes.clone();
        for activity in &mut next.document.input.activities {
            if let Some(new) = map.get(&activity.id) {
                activity.id = new.clone();
            }
        }
        for relation in &mut next.document.input.relationships {
            if let Some(new) = map.get(&relation.predecessor) {
                relation.predecessor = new.clone();
            }
            if let Some(new) = map.get(&relation.successor) {
                relation.successor = new.clone();
            }
        }
        rekey_map(&mut next.document.activity_names, &map);
        rekey_map(&mut next.document.activity_planned_finishes, &map);
        rekey_map(&mut next.activity_planned_finishes, &map);
        rekey_map(&mut next.document.activity_source_codes, &map);
        rekey_map(&mut next.document.activity_guids, &map);
        if next.document.source_xer.is_some() {
            for (old, new) in &map {
                let original = old_source
.get(old)
.cloned()
.or_else(|| source_ids.contains(old).then(|| old.clone()));
                if let Some(original) = original {
                    if original == *new {
                        next.document.activity_source_codes.remove(new);
                    } else {
                        next.document
.activity_source_codes
.insert(new.clone(), original);
                    }
                }
            }
        }
        carry_keyed_records(&mut next.document, &map)?;
        validate(&next.document)?;
        next.calculation = None;
        next.prior_options_schedule_v1 = None;
        next.accepted_leveling = None;
        if json(&next)? != json(&self.state)? {
            self.require_id_lengths(&next.document)?;
            self.require_resource_review(&next.document, crate::reviewed_families::IDENTITY_CASCADE, None)?;
            crate::resource_local_review::require_payload(&self.state,&next)?;
            let renames = map.iter().filter(|(old, new)| old != new).map(|(old, new)| (old.clone(), new.clone())).collect();
            self.replace_following(next, renames);
        }
        Ok(())
    }
}

/// The records keyed by an activity ID that follow it to a new ID: steps, notes, code
/// assignments, field values, expenses, activity details, issue links and held Undo and
/// threshold records. A renumber and a single Activity ID edit both carry through this one
/// function, so a one-row renumber and an ID edit cannot differ.
pub(crate) fn carry_keyed_records(doc: &mut ProjectDocument, map: &BTreeMap<String, String>) -> Result<()> {
    ensure_keyed_records_known(doc)?;
    for records in [
        &mut doc.activity_steps,
        &mut doc.activity_notes,
        &mut doc.activity_code_assignments,
        &mut doc.activity_udf_values,
        &mut doc.activity_expenses,
    ] {
        for value in records {
            let id = value
.get("activity_id")
.and_then(|v| v.as_str())
.ok_or("Activity data has no understood owner")?;
            if let Some(new) = map.get(id) {
                value
.as_object_mut()
.ok_or("Malformed activity record")?
.insert("activity_id".into(), new.clone().into());
            }
        }
    }
    crate::activity_details::remap(doc, map)?;
    let details = sam_domain::resource_details::read(doc)?;
    for (value, record) in doc.resource_details.iter_mut().zip(details) {
        if let Some(new) = record.activity().and_then(|id| map.get(id)) {
            if doc.source_xer.is_some() && record.activity() != Some(new.as_str()) {
                return Err("Source-backed material and role links require a matching exchange writer for activity ID changes".into());
            }
            value["activity_id"] = new.clone().into();
        }
    }
    // Issue links name the activity itself, so they move with its new ID.
    sam_domain::project_issues::remap_activity_links(doc, map)?;
    sam_domain::risk::remap_activity_links(doc, map)?;
    crate::carry_held_activity_records(doc, map)?;
    Ok(())
}

/// A cut moves the selected activities to their new IDs; a copy creates new activities.
fn moved(clip: &ActivityClipboard, map: &BTreeMap<String, String>) -> Vec<(String, String)> {
    if !clip.cut {
        return vec![];
    }
    map.iter().filter(|(old, new)| old != new).map(|(old, new)| (old.clone(), new.clone())).collect()
}

fn clone_selected_activities(
    next: &mut sam_domain::workspace::ProjectState,
    clip: &ActivityClipboard,
    wbs: &str,
    map: &BTreeMap<String, String>,
    options: &CopyOptions,
) -> Result<()> {
    // Cut is a move: copy-selection options must never discard owned data or
    // links. They only select optional records for a duplicated activity.
    let move_options = CopyOptions {
        relationships:true, only_between:false, resources:true, assignment_codes:true,
        activity_codes:true, expenses:true, steps:true, specifications:true,
        attributes:true, documents:true, risks:true,
    };
    let options = if clip.cut { &move_options } else { options };
    let original = next.document.clone();
    let source: BTreeSet<_> = clip.activities.iter().cloned().collect();
    let by_id: BTreeMap<_, _> = original
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a))
.collect();
    let old_plans = next.activity_planned_finishes.clone();
    if clip.cut {
        for value in &mut next.document.resource_details {
            if let Some(new) = value["activity_id"].as_str().and_then(|id| map.get(id)) {
                value["activity_id"] = new.clone().into();
            }
        }
    } else if options.resources {
        let assignments: Vec<_> = original.resource_details.iter()
.filter(|value| value["activity_id"].is_string()).cloned().collect();
        clone_records(&assignments, &mut next.document.resource_details, map, false)?;
    }
    if clip.cut {
        next.document
.input
.activities
.retain(|a| !source.contains(&a.id));
        next.document
.input
.relationships
.retain(|r| !source.contains(&r.predecessor) && !source.contains(&r.successor));
        next.document
.activity_names
.retain(|id, _| !source.contains(id));
        next.document
.activity_source_codes
.retain(|id, _| !source.contains(id));
        next.document.activity_guids.retain(|id, _| !source.contains(id));
        next.document
.activity_planned_finishes
.retain(|id, _| !source.contains(id));
        next.activity_planned_finishes
.retain(|id, _| !source.contains(id));
        for values in [
            &mut next.document.activity_steps,
            &mut next.document.activity_notes,
            &mut next.document.activity_code_assignments,
            &mut next.document.activity_udf_values,
            &mut next.document.activity_expenses,
        ] {
            values.retain(|v| {
                v.get("activity_id")
.and_then(|v| v.as_str())
.is_none_or(|id| !source.contains(id))
            });
        }
        // A cut is a move: issue links follow the moved activity. A copy leaves
        // them on the original activities.
        sam_domain::project_issues::remap_activity_links(&mut next.document, map)?;
        sam_domain::risk::remap_activity_links(&mut next.document, map)?;
        crate::carry_held_activity_records(&mut next.document, map)?;
    }
    for id in &clip.activities {
        let mut activity = (*by_id.get(id.as_str()).ok_or("Copied activity is missing")?).clone();
        activity.id = map[id].clone();
        activity.wbs = wbs.into();
        if !options.resources {
            activity.resources.clear();
        }
        next.document
.activity_names
.insert(activity.id.clone(), original.activity_names[id].clone());
        if clip.cut && let Some(guid) = original.activity_guids.get(id) {
            next.document.activity_guids.insert(activity.id.clone(), guid.clone());
        }
        if let Some(value) = original.activity_planned_finishes.get(id) {
            next.document
.activity_planned_finishes
.insert(activity.id.clone(), value.clone());
        }
        if let Some(value) = old_plans.get(id) {
            next.activity_planned_finishes
.insert(activity.id.clone(), value.clone());
        }
        next.document.input.activities.push(activity);
    }
    if options.relationships {
        for relation in &original.input.relationships {
            let from = map.get(&relation.predecessor);
            let to = map.get(&relation.successor);
            if from.is_some() && to.is_some()
                || (!options.only_between && (from.is_some() || to.is_some()))
            {
                let mut copy = relation.clone();
                if let Some(id) = from {
                    copy.predecessor = id.clone();
                }
                if let Some(id) = to {
                    copy.successor = id.clone();
                }
                next.document.input.relationships.push(copy);
            }
        }
    }
    clone_records(
        &original.activity_udf_values,
        &mut next.document.activity_udf_values,
        map,
        false,
)?;
    if options.steps {
        clone_records(
            &original.activity_steps,
            &mut next.document.activity_steps,
            map,
            false,
)?;
    }
    if options.specifications {
        clone_records(
            &original.activity_notes,
            &mut next.document.activity_notes,
            map,
            false,
)?;
    }
    if options.activity_codes {
        clone_records(
            &original.activity_code_assignments,
            &mut next.document.activity_code_assignments,
            map,
            false,
)?;
    }
    if options.expenses {
        clone_records(
            &original.activity_expenses,
            &mut next.document.activity_expenses,
            map,
            true,
)?;
    }
    Ok(())
}

fn materialize_supported_edits(
    current: &ProjectDocument,
    baseline: &ProjectDocument,
    encoding: sam_exchange::TextEncoding,
    context: &sam_exchange::project_import::ImportContext,
) -> Result<Vec<u8>> {
    if let Ok(export) = sam_exchange::source_codes::export(current) {
        return Ok(export.bytes);
    }
    if let Ok(export) = sam_exchange::source_schedule::export(current, None) {
        return Ok(export.bytes);
    }
    materialize_combined_edits(current, baseline, encoding, context)
}

fn materialize_combined_edits(
    current: &ProjectDocument,
    baseline: &ProjectDocument,
    encoding: sam_exchange::TextEncoding,
    context: &sam_exchange::project_import::ImportContext,
) -> Result<Vec<u8>> {
    let mut original_to_current = BTreeMap::new();
    for activity in &current.input.activities {
        let original = current
.activity_source_codes
.get(&activity.id)
.unwrap_or(&activity.id);
        if original_to_current
.insert(original.clone(), activity.id.clone())
.is_some()
        {
            return Err("Activity source identities are not unique".into());
        }
    }
    if original_to_current.len() != baseline.input.activities.len() {
        return Err(
            "Activity additions or removals are not supported by this source writer".into(),
);
    }
    let mut names_only = current.clone();
    names_only.input = baseline.input.clone();
    for activity in &mut names_only.input.activities {
        activity.id = original_to_current
.get(&activity.id)
.ok_or("An original activity is missing")?
.clone();
    }
    for relation in &mut names_only.input.relationships {
        relation.predecessor = original_to_current
.get(&relation.predecessor)
.ok_or("An original predecessor is missing")?
.clone();
        relation.successor = original_to_current
.get(&relation.successor)
.ok_or("An original successor is missing")?
.clone();
    }
    let names = sam_exchange::source_codes::export(&names_only)?.bytes;
    let names_doc =
        sam_exchange::project_import::preview(names, encoding, context.clone())?.document;
    let mut with_names = current.clone();
    with_names.original_source_xer = current
.original_source_xer
.clone()
.or(current.source_xer.clone());
    with_names.source_xer = names_doc.source_xer;
    with_names.activity_source_codes.clear();
    Ok(sam_exchange::source_schedule::export(&with_names, None)?.bytes)
}

fn rekey_map<T>(values: &mut BTreeMap<String, T>, mapping: &BTreeMap<String, String>) {
    let old = std::mem::take(values);
    for (key, value) in old {
        values.insert(mapping.get(&key).cloned().unwrap_or(key), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, RenumberMode, new_document, renumber_proposal};

    #[test]
    fn paste_relationship_scope_cut_and_undo_are_atomic() {
        let mut session =
            Session::new(new_document("COPY", "Copy", "2160-01-07 08:00").unwrap()).unwrap();
        for id in ["A100", "B100", "C100"] {
            session
.execute(Command::UpsertActivity {
                    previous_id: None,
                    id: id.into(),
                    name: id.into(),
                    wbs: "ROOT".into(),
                    duration_hours: 8,
                })
.unwrap();
        }
        session
.execute(Command::AddWbs {
                id: "TARGET".into(),
                name: "Target".into(),
                parent: "ROOT".into(),
            })
.unwrap();
        for (predecessor, successor) in [("A100", "B100"), ("B100", "C100")] {
            session
.execute(Command::Link {
                    predecessor: predecessor.into(),
                    successor: successor.into(),
                })
.unwrap();
        }
        let ids = vec!["A100".into(), "B100".into()];
        let clipboard = session.copy_activities(ids.clone(), false).unwrap();
        let proposal = renumber_proposal(
            &ids,
            &RenumberMode::AutoNumber {
                prefix: "NEW".into(),
                suffix: "100".into(),
                increment: 10,
            },
)
.unwrap();
        let before = json(session.state()).unwrap();
        let duplicate = renumber_proposal(
            &ids,
            &RenumberMode::AutoNumber {
                prefix: "A".into(),
                suffix: "100".into(),
                increment: 10,
            },
)
.unwrap();
        assert!(
            session
.paste_activities(&clipboard, "TARGET", &duplicate, &CopyOptions::default())
.is_err()
);
        assert_eq!(json(session.state()).unwrap(), before);
        let opts = CopyOptions {
            relationships: true,
            only_between: true,
..Default::default()
        };
        session
.paste_activities(&clipboard, "TARGET", &proposal, &opts)
.unwrap();
        assert!(
            session
.document()
.input
.relationships
.iter()
.any(|r| r.predecessor == "NEW100" && r.successor == "NEW110")
);
        assert_eq!(session.document().input.relationships.len(), 3);
        assert!(session.undo());
        assert_eq!(json(session.state()).unwrap(), before);
        let opts = CopyOptions {
            relationships: true,
            only_between: false,
..Default::default()
        };
        session
.paste_activities(&clipboard, "TARGET", &proposal, &opts)
.unwrap();
        assert!(
            session
.document()
.input
.relationships
.iter()
.any(|r| r.predecessor == "NEW110" && r.successor == "C100")
);
        assert_eq!(session.document().input.relationships.len(), 4);
        assert!(session.undo());
        assert_eq!(json(session.state()).unwrap(), before);
        let cut = session.copy_activities(ids, true).unwrap();
        session
.paste_activities(&cut, "TARGET", &proposal, &opts)
.unwrap();
        assert!(
            !session
.document()
.input
.activities
.iter()
.any(|a| a.id == "A100" || a.id == "B100")
);
        assert_eq!(session.document().input.relationships.len(), 2);
        assert!(session.undo());
        assert_eq!(json(session.state()).unwrap(), before);
    }

    #[test]
    fn local_activity_details_follow_copy_options_and_keep_unique_expenses() {
        let mut session =
            Session::new(new_document("DETAILS", "Details", "2160-01-07 08:00").unwrap()).unwrap();
        session
.execute(Command::UpsertActivity {
                previous_id: None,
                id: "A100".into(),
                name: "Activity".into(),
                wbs: "ROOT".into(),
                duration_hours: 8,
            })
.unwrap();
        session
.execute(Command::SaveStep {
                step: sam_domain::activity_steps::ActivityStep {
                    activity_id: "A100".into(),
                    id: "STEP".into(),
                    name: "Step".into(),
                    completed: false,
                    description: String::new(),
                },
                replace: false,
            })
.unwrap();
        session
.execute(Command::SaveNote {
                note: sam_domain::activity_notebook::ActivityNote {
                    activity_id: "A100".into(),
                    topic_id: "TOPIC".into(),
                    topic: "Topic".into(),
                    text: "Details".into(),
                    html: None,
                },
                replace: false,
            })
.unwrap();
        session
.execute(Command::SaveActivityTextField {
                id: "FIELD".into(),
                name: "Field".into(),
                replace: false,
            })
.unwrap();
        session
.execute(Command::SetActivityFieldText {
                activity_id: "A100".into(),
                field_id: "FIELD".into(),
                text: "Value".into(),
                replace: false,
            })
.unwrap();
        let expense=serde_json::from_value(serde_json::json!({"kind":"sam_activity_expense_v1","id":"EXP","activity_id":"A100","name":"Expense","vendor":"","planned_units":null,"price_per_unit":null,"actual_cost":null,"remaining_cost":null})).unwrap();
        // Expenses are resource-cost-owned: the fixture takes the reviewed-route capability.
        session
.execute_resource_review(Command::SaveExpense {
                expense,
                replace: false,
            }, false)
.unwrap();
        let clipboard = session.copy_activities(vec!["A100".into()], false).unwrap();
        let rows = renumber_proposal(
            &clipboard.activities,
            &RenumberMode::ReplaceBeginning {
                characters: 1,
                replacement: "B".into(),
            },
)
.unwrap();
        let opts = CopyOptions {
            steps: true,
            specifications: true,
            expenses: true,
..Default::default()
        };
        // Pasting expenses writes resource-cost-owned records: take the reviewed-route capability.
        session
.execute_resource_review(
                Command::PasteActivities {
                    ids: vec!["A100".into()],
                    cut: false,
                    wbs: "ROOT".into(),
                    rows: rows.clone(),
                    options: opts.clone(),
                },
                false,
)
.unwrap();
        let d = session.document();
        for records in [
            &d.activity_steps,
            &d.activity_notes,
            &d.activity_udf_values,
            &d.activity_expenses,
        ] {
            assert!(records.iter().any(|v| v["activity_id"] == "B100"));
        }
        assert_ne!(d.activity_expenses[0]["id"], d.activity_expenses[1]["id"]);
        assert!(session.undo());
        assert_eq!(session.document().activity_expenses.len(), 1);
        session
.execute_resource_review(Command::RenumberActivities { rows: rows.clone() }, false)
.unwrap();
        for records in [
            &session.document().activity_steps,
            &session.document().activity_notes,
            &session.document().activity_udf_values,
            &session.document().activity_expenses,
        ] {
            assert!(records.iter().any(|v| v["activity_id"] == "B100"));
        }
        assert!(session.undo());
        assert_eq!(session.document().input.activities[0].id, "A100");
    }

    #[test]
    fn simultaneous_renumber_swaps_ids_and_relationships_in_one_undo() {
        let mut s =
            Session::new(new_document("SWAP", "Swap", "2160-01-07 08:00").unwrap()).unwrap();
        for id in ["A", "B"] {
            s.execute(Command::UpsertActivity {
                previous_id: None,
                id: id.into(),
                name: format!("Name {id}"),
                wbs: "ROOT".into(),
                duration_hours: 8,
            })
.unwrap();
        }
        s.execute(Command::Link {
            predecessor: "A".into(),
            successor: "B".into(),
        })
.unwrap();
        let before = json(s.state()).unwrap();
        let rows = [
            RenumberRow {
                original: "A".into(),
                proposed: "B".into(),
            },
            RenumberRow {
                original: "B".into(),
                proposed: "A".into(),
            },
        ];
        s.renumber_activities(&rows).unwrap();
        assert_eq!(s.document().activity_names["B"], "Name A");
        assert_eq!(s.document().input.relationships[0].predecessor, "B");
        assert_eq!(s.document().input.relationships[0].successor, "A");
        assert!(s.undo());
        assert_eq!(json(s.state()).unwrap(), before);
    }
}

fn checked_mapping(ids: &[String], rows: &[RenumberRow]) -> Result<BTreeMap<String, String>> {
    if ids.len() != rows.len() {
        return Err("Every selected activity needs a new ID".into());
    }
    let allowed: BTreeSet<_> = ids.iter().cloned().collect();
    let mut map = BTreeMap::new();
    for row in rows {
        project_identity(&row.proposed)?;
        if !allowed.contains(&row.original)
            || map
.insert(row.original.clone(), row.proposed.clone())
.is_some()
        {
            return Err("Activity numbering no longer matches the selection".into());
        }
    }
    Ok(map)
}

fn ensure_known(doc: &ProjectDocument) -> Result<()> {
    sam_domain::finance::read(doc)?;
    sam_domain::resource_details::read(doc)?;
    ensure_keyed_records_known(doc)
}

fn ensure_keyed_records_known(doc: &ProjectDocument) -> Result<()> {
    sam_domain::activity_details::read(doc)?;
    for v in &doc.activity_steps {
        if v.get("kind").and_then(|x| x.as_str()) != Some(sam_domain::activity_steps::RECORD_KIND) {
            return Err("Unknown activity step data must be preserved".into());
        }
    }
    for v in &doc.activity_notes {
        if v.get("kind").and_then(|x| x.as_str())
            != Some(sam_domain::activity_notebook::RECORD_KIND)
        {
            return Err("Unknown activity notebook data must be preserved".into());
        }
    }
    for v in &doc.activity_code_assignments {
        CodeAssignment::read(v)?;
    }
    for v in &doc.activity_udf_values {
        FieldValue::read(v)?;
    }
    for v in &doc.activity_expenses {
        ActivityExpense::read(v)?;
    }
    Ok(())
}

fn clone_records(
    original: &[serde_json::Value],
    dest: &mut Vec<serde_json::Value>,
    map: &BTreeMap<String, String>,
    unique_id: bool,
) -> Result<()> {
    let mut used: BTreeSet<String> = dest
.iter()
.filter_map(|v| v.get("id").and_then(|v| v.as_str()))
.map(str::to_ascii_uppercase)
.collect();
    for value in original {
        let Some(old) = value.get("activity_id").and_then(|v| v.as_str()) else {
            return Err("Activity data has no understood owner".into());
        };
        let Some(new) = map.get(old) else { continue };
        let mut copy = value.clone();
        let object = copy.as_object_mut().ok_or("Malformed activity record")?;
        object.insert("activity_id".into(), new.clone().into());
        if unique_id {
            let old = object
.get("id")
.and_then(|v| v.as_str())
.ok_or("Expense has no ID")?;
            // Cut removed the owned row from dest, so keep its identity when free.
            // Copy still sees the original in dest and allocates a fresh suffix.
            let id = if used.insert(old.to_ascii_uppercase()) {
                old.to_owned()
            } else {
                let mut n = 1u64;
                loop {
                    let suffix = format!("_{n}");
                    let prefix = &old[..old.len().min(40 - suffix.len())];
                    let candidate = format!("{prefix}{suffix}");
                    if used.insert(candidate.to_ascii_uppercase()) {
                        break candidate;
                    }
                    n = n.checked_add(1).ok_or("Expense ID limit reached")?;
            }
            };
            object.insert("id".into(), id.into());
        }
        dest.push(copy);
    }
    Ok(())
}
