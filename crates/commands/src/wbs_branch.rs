//! WBS branch copy and paste inside one native project, as one Undo step.
//!
//! The copy is a new branch under `parent`: every node of the source branch keeps its name and
//! its place among its siblings, and takes a new ID (`sam_domain::wbs::copy_ids`). With
//! `activities` the branch's activities are copied too, through the activity clipboard's own
//! copy (relationships between the copied activities, resources, codes, expenses and steps), and
//! each lands in the copy of its own WBS node. Nothing is saved unless the whole copy succeeds.
use crate::{
    activity_clipboard::CopyOptions, activity_renumber::next_activity_id, validate, Command, RenumberRow,
    Result, Session,
};
use std::collections::BTreeMap;

/// Every optional record travels with a copied activity; links stay only among the copies.
fn copy_everything() -> CopyOptions {
    CopyOptions {
        relationships: true,
        only_between: true,
        resources: true,
        assignment_codes: true,
        activity_codes: true,
        expenses: true,
        steps: true,
        specifications: true,
        attributes: true,
        documents: true,
        risks: true,
    }
}

impl Session {
    pub(crate) fn paste_wbs_branch(
        &mut self,
        source: &str,
        parent: &str,
        new_id: &str,
        name: Option<&str>,
        activities: bool,
) -> Result<()> {
        crate::resource_distribution::require_unplanned_recovery(self.document())?;
        let doc = self.document();
        if !doc.input.wbs.iter().any(|w| w.id == parent) {
            return Err("Choose a WBS node in the current project to paste under".into());
        }
        let new_id = new_id.trim();
        let pairs = sam_domain::wbs::copy_ids(&doc.input.wbs, source, new_id)?;
        let map: BTreeMap<String, String> = pairs.iter().cloned().collect();
        let parent_of: BTreeMap<String, Option<String>> =
            doc.input.wbs.iter().map(|w| (w.id.clone(), w.parent.clone())).collect();
        let names: BTreeMap<String, String> = doc.wbs_names.clone();
        // Each copied element keeps the WBS category value of its source (UI-02; the standard copy behaviour unverified).
        let categories: BTreeMap<String, String> = doc.wbs_categories.clone();
        // And its status and anticipated dates.
        let details: BTreeMap<String, sam_domain::wbs_details::WbsDetails> =
            pairs.iter().map(|(old, _)| (old.clone(), sam_domain::wbs_details::of(doc, old))).collect();
        let moved: Vec<String> = if activities {
            doc.input
.activities
.iter()
.filter(|a| map.contains_key(&a.wbs))
.map(|a| a.id.clone())
.collect()
        } else {
            vec![]
        };
        let rows = new_activity_rows(self, &moved)?;
        let activity_wbs: BTreeMap<String, String> = self
.document()
.input
.activities
.iter()
.filter(|a| moved.contains(&a.id))
.map(|a| (a.id.clone(), a.wbs.clone()))
.collect();

        let before = (
            self.state.clone(),
            // Set aside, not copied (r30-speed): both are put back below, on every path.
            std::mem::take(&mut self.undo),
            std::mem::take(&mut self.redo),
            self.dirty,
            self.last_renames.clone(),
            self.notices.clone(),
            self.pending_leveling_cleanup,
);
        let result = (|| -> Result<()> {
            for (old, new) in &pairs {
                let node_parent = if old == source {
                    parent.to_string()
                } else {
                    map[parent_of[old].as_deref().ok_or("Unknown WBS")?].clone()
                };
                let node_name = if old == source { name.map(str::to_owned) } else { None }
.unwrap_or_else(|| names[old].clone());
                self.execute(Command::AddWbs { id: new.clone(), name: node_name, parent: node_parent })?;
            }
            for (old, new) in &pairs {
                if let Some(value) = categories.get(old) {
                    self.state.document.wbs_categories.insert(new.clone(), value.clone());
                }
                if let Some(value) = details.get(old).filter(|d| !d.is_default()) {
                    sam_domain::wbs_details::set(&mut self.state.document, new, value.clone())?;
                }
            }
            validate(&self.state.document)?;
            if !moved.is_empty() {
                let clip = self.copy_activities(moved.clone(), false)?;
                self.paste_activities(&clip, new_id, &rows, &copy_everything())?;
                for row in &rows {
                    let home = &map[&activity_wbs[&row.original]];
                    if let Some(a) = self.state.document.input.activities.iter_mut().find(|a| a.id == row.proposed) {
                        a.wbs = home.clone();
                    }
                }
                validate(&self.state.document)?;
                self.state.calculation = None;
            }
            Ok(())
        })();
        let (state, mut undo, redo, dirty, renames, notices, pending) = before;
        if let Err(e) = result {
            self.state = state;
            self.undo = undo;
            self.redo = redo;
            self.dirty = dirty;
            self.last_renames = renames;
            self.notices = notices;
            self.pending_leveling_cleanup = pending;
            return Err(e);
        }
        // The whole copy is one Undo step: the state before it.
        if undo.len() == 50 {
            undo.remove(0);
        }
        undo.push(crate::snapshot(state, notices, pending, &self.state));
        self.undo = undo;
        self.redo.clear();
        self.last_renames.clear();
        self.update_dirty();
        Ok(())
    }
}

/// Next free Activity ID in the project's own numbering for each copied activity, in order.
fn new_activity_rows(session: &Session, originals: &[String]) -> Result<Vec<RenumberRow>> {
    if originals.is_empty() {
        return Ok(vec![]);
    }
    let mut scratch = session.document().clone();
    let mut rows = Vec::with_capacity(originals.len());
    for original in originals {
        let proposed = next_activity_id(&scratch)?;
        scratch.activity_names.insert(proposed.clone(), String::new());
        rows.push(RenumberRow { original: original.clone(), proposed });
    }
    Ok(rows)
}
