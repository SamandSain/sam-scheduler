//! Multi-record edits behind the UI-02 editing dialogs.
//!
//! Each function is the document transform of one `Command`, so the change is one Undo step,
//! passes the reviewed-family check of its family and reaches disk only through the project's
//! existing Preview and Commit. The dialog shapes come from help and are
//! to be confirmed by the interface inventory; the rules below are SAM's.
//!
//! - `add_relationships`: Assign Predecessors and Assign Successors with several activities
//!   chosen at once. All links are checked before any is added.
//! - `merge_wbs`: Merge or Delete WBS Element(s), merge choice. The node's child WBS elements take
//!   its place among its parent's children in their existing order; its activities move to the
//!   parent; the node is removed.
//! - `delete_wbs_branch`: the delete choice, limited to a branch that holds no activities.
use crate::{Command, Result};
use serde::{Deserialize, Serialize};
use sam_domain::{schedule::{Hours, Relationship, SignedHours}, workspace::ProjectDocument};
use std::collections::BTreeSet;

/// One relationship chosen in the Assign Predecessors or Assign Successors dialog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRelationship {
    pub predecessor: String,
    pub successor: String,
    pub relationship_type: String,
    pub lag_hours: i32,
}

/// One activity of `Command::AddActivities`: rows pasted from a table (pasted_rows.rs), with what comes before each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewActivity {
    pub id: String,
    pub name: String,
    pub duration_hours: Hours,
    /// Left out for the project's usual type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_type: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub predecessors: Vec<Before>,
    /// Start On or After, `YYYY-MM-DD HH:MM`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Before {
    pub id: String,
    #[serde(default = "crate::default_relationship_type")]
    pub relationship_type: String,
    #[serde(default)]
    pub lag_hours: SignedHours,
}

/// New activities under one WBS element with their relationships and start dates, checked once as a whole: a row may follow one
/// that stands further down.
pub(crate) fn add_activities(doc: &mut ProjectDocument, wbs: &str, rows: Vec<NewActivity>) -> Result<()> {
    if rows.is_empty() {
        return Err("Enter at least one activity".into());
    }
    if rows.len() > crate::pasted_rows::MOST_ROWS {
        return Err(format!("At most {} activities can be added at once", crate::pasted_rows::MOST_ROWS));
    }
    // `change` checks the whole project after each command. Here everything is put in place first, and `Command::AddActivities`
    // ends in that one check.
    let mut ids: BTreeSet<String> = doc.input.activities.iter().map(|a| a.id.to_ascii_uppercase()).collect();
    let mut links: BTreeSet<(String, String)> = BTreeSet::new();
    for row in &rows {
        if !ids.insert(row.id.to_ascii_uppercase()) {
            return Err(format!("Activity ID {} already exists (ignoring ASCII letter case)", row.id));
        }
        let kind = row.activity_type.as_deref();
        if let Some(kind) = kind { crate::prepare_activity_type(doc, None, kind, row.duration_hours)?; }
        let mut activity = crate::new_activity(doc, row.id.clone(), wbs.to_owned(), row.duration_hours, row.activity_type.clone())?;
        if let Some(start) = &row.start { crate::compat_constraints::hold_start(&mut activity, start)?; }
        doc.input.activities.push(activity);
        doc.activity_names.insert(row.id.clone(), row.name.clone());
    }
    for row in rows {
        for before in row.predecessors {
            crate::validate_editor_lag(doc, before.lag_hours)?;
            sam_engine::validate_relationship_type(&before.relationship_type)?;
            if before.id == row.id { return Err(format!("Activity {} cannot be linked to itself", row.id)); }
            if !ids.contains(&before.id.to_ascii_uppercase()) { return Err(format!("Unknown activity {}", before.id)); }
            if !links.insert((before.id.clone(), row.id.clone())) { return Err(format!("{} is already a predecessor of {}", before.id, row.id)); }
            doc.input.relationships.push(Relationship { predecessor: before.id, successor: row.id.clone(), relationship_type: before.relationship_type, lag_hours: before.lag_hours });
        }
    }
    Ok(())
}

/// The most links one dialog Assign may add, so a stray selection cannot stage an unbounded change.
pub const MAX_LINKS: usize = 2_000;

pub(crate) fn add_relationships(doc: &mut ProjectDocument, links: Vec<NewRelationship>) -> Result<()> {
    if links.is_empty() {
        return Err("Choose at least one activity to link".into());
    }
    if links.len() > MAX_LINKS {
        return Err(format!("At most {MAX_LINKS} relationships can be assigned at once"));
    }
    let known: BTreeSet<&str> = doc.input.activities.iter().map(|a| a.id.as_str()).collect();
    let mut pairs: BTreeSet<(String, String)> = doc
.input
.relationships
.iter()
.map(|r| (r.predecessor.clone(), r.successor.clone()))
.collect();
    for l in &links {
        for id in [&l.predecessor, &l.successor] {
            if !known.contains(id.as_str()) {
                return Err(format!("Unknown activity {id}"));
            }
        }
        if l.predecessor == l.successor {
            return Err(format!("Activity {} cannot be linked to itself", l.predecessor));
        }
        if !pairs.insert((l.predecessor.clone(), l.successor.clone())) {
            return Err(format!("{} is already a predecessor of {}", l.predecessor, l.successor));
        }
    }
    for l in links {
        crate::change(doc, Command::AddRelationship {
            predecessor: l.predecessor,
            successor: l.successor,
            relationship_type: l.relationship_type,
            lag_hours: l.lag_hours,
        })?;
    }
    Ok(())
}

fn non_root_parent(doc: &ProjectDocument, id: &str) -> Result<String> {
    let node = doc.input.wbs.iter().find(|w| w.id == id).ok_or("Unknown WBS")?;
    node.parent.clone().ok_or_else(|| "The project root cannot be merged or deleted".to_string())
}

pub(crate) fn merge_wbs(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    let parent = non_root_parent(doc, id)?;
    sam_domain::subject_udf::require_wbs_unreferenced(doc, id)?;
    let (children, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut doc.input.wbs)
.into_iter()
.partition(|w| w.parent.as_deref() == Some(id));
    let mut children = Some(children);
    for w in rest {
        if w.id == id {
            for mut child in children.take().unwrap_or_default() {
                child.parent = Some(parent.clone());
                doc.input.wbs.push(child);
            }
        } else {
            doc.input.wbs.push(w);
        }
    }
    for a in doc.input.activities.iter_mut().filter(|a| a.wbs == id) {
        a.wbs = parent.clone();
    }
    doc.wbs_names.remove(id);
    // The merged element's WBS category value goes with it; its children keep their own (UI-02).
    doc.wbs_categories.remove(id);
    // So do its status and anticipated dates.
    sam_domain::wbs_details::remove(doc, id);
    // And its record in the original file stays there, as a removed element.
    doc.wbs_source_codes.remove(id);
    Ok(())
}

pub(crate) fn delete_wbs_branch(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    non_root_parent(doc, id)?;
    let branch = sam_domain::wbs::branch_ids(&doc.input.wbs, id)?;
    if let Some(a) = doc.input.activities.iter().find(|a| branch.contains(&a.wbs)) {
        return Err(format!("Activity {} is in this branch; merge the branch into its parent or move its activities first", a.id));
    }
    // Leaves first, so each removal is an ordinary empty-WBS delete with its own reference checks.
    for node in branch.iter().rev() {
        crate::change(doc, Command::DeleteWbs { id: node.clone() })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::schedule::Wbs;

    fn doc() -> ProjectDocument {
        let mut d = crate::new_document("P", "Plan", "2026-01-05 08:00").unwrap();
        let root = d.input.wbs[0].id.clone();
        for (id, parent) in [("A", root.as_str()), ("B", root.as_str()), ("A1", "A"), ("A2", "A"), ("C", root.as_str())] {
            crate::change(&mut d, Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
        }
        for (id, wbs) in [("X", "A"), ("Y", "A1"), ("Z", "B")] {
            crate::change(&mut d, Command::UpsertActivity { previous_id: None, id: id.into(), name: id.into(), wbs: wbs.into(), duration_hours: 8 }).unwrap();
        }
        d
    }

    fn order(d: &ProjectDocument) -> Vec<(String, Option<String>)> {
        d.input.wbs.iter().map(|w: &Wbs| (w.id.clone(), w.parent.clone())).collect()
    }

    #[test]
    fn merge_puts_children_in_the_node_place_and_moves_its_activities() {
        let mut d = doc();
        let root = d.input.wbs[0].id.clone();
        merge_wbs(&mut d, "A").unwrap();
        let ids: Vec<_> = order(&d).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, [root.as_str(), "A1", "A2", "B", "C"]);
        assert!(order(&d).iter().filter(|(id, _)| id == "A1" || id == "A2").all(|(_, p)| p.as_deref() == Some(root.as_str())));
        assert_eq!(d.input.activities.iter().find(|a| a.id == "X").unwrap().wbs, root);
        assert_eq!(d.input.activities.iter().find(|a| a.id == "Y").unwrap().wbs, "A1");
        assert!(!d.wbs_names.contains_key("A"));
    }

    #[test]
    fn the_root_merge_is_refused_also_on_a_retained_source() {
        let mut d = doc();
        let root = d.input.wbs[0].id.clone();
        assert!(merge_wbs(&mut d, &root).is_err());
        assert!(delete_wbs_branch(&mut d, &root).is_err());
        d.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf-8".into(), sha256: String::new(), bytes: Vec::new() });
        // r19: since adoptC an imported project merges its elements like a native one (the merged element's record stays in the
        // original file as a removed element); the root stays refused.
        let before = order(&d);
        assert!(merge_wbs(&mut d, &root).is_err());
        assert_eq!(order(&d), before);
        merge_wbs(&mut d, "A").unwrap();
        assert_ne!(order(&d), before);
    }

    #[test]
    fn branch_delete_needs_an_activity_free_branch() {
        let mut d = doc();
        assert!(delete_wbs_branch(&mut d, "A").unwrap_err().contains("Activity"));
        crate::change(&mut d, Command::AddWbs { id: "C1".into(), name: "C1".into(), parent: "C".into() }).unwrap();
        delete_wbs_branch(&mut d, "C").unwrap();
        assert!(!d.input.wbs.iter().any(|w| w.id == "C" || w.id == "C1"));
    }

    fn link(p: &str, s: &str) -> NewRelationship {
        NewRelationship { predecessor: p.into(), successor: s.into(), relationship_type: "FS".into(), lag_hours: 0 }
    }

    #[test]
    fn several_links_are_all_checked_before_any_is_added() {
        let mut d = doc();
        add_relationships(&mut d, vec![link("X", "Z"), link("Y", "Z")]).unwrap();
        assert_eq!(d.input.relationships.len(), 2);
        for bad in [vec![link("X", "Y"), link("X", "X")], vec![link("Y", "X"), link("X", "Z")], vec![link("Y", "X"), link("Y", "X")], vec![link("Y", "NOPE")], vec![]] {
            let mut copy = d.clone();
            assert!(add_relationships(&mut copy, bad).is_err());
            assert_eq!(copy.input.relationships.len(), d.input.relationships.len(), "a refused batch adds nothing");
        }
    }
}
