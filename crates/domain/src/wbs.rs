//! WBS sibling order and branch identity helpers (pure, no document access).
//!
//! Sibling order is the order of the nodes in `ProjectSnapshot.wbs`: the nodes that share a
//! parent appear in the order they are shown and exported (the standard behaviour `PROJWBS.seq_num`).
use crate::schedule::Wbs;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Where a WBS node goes among its siblings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Move {
    Up,
    Down,
    First,
    Last,
    /// Outdent (the standard Move Left): the node becomes a sibling of its parent, placed right after it.
    Left,
    /// Indent (the standard Move Right): the node becomes the last child of the sibling above it.
    Right,
}

/// Indices into `wbs` of the direct children of `parent`, in sibling order.
pub fn child_indices(wbs: &[Wbs], parent: &str) -> Vec<usize> {
    wbs.iter()
.enumerate()
.filter_map(|(i, w)| (w.parent.as_deref() == Some(parent)).then_some(i))
.collect()
}

/// A node and all its descendants, every parent before its children, siblings in order.
pub fn branch_ids(wbs: &[Wbs], root: &str) -> Result<Vec<String>, String> {
    if !wbs.iter().any(|w| w.id == root) {
        return Err("Unknown WBS".into());
    }
    let mut out = vec![root.to_string()];
    let mut next = 0;
    while next < out.len() {
        let id = out[next].clone();
        next += 1;
        let kids: Vec<String> = child_indices(wbs, &id).into_iter().map(|i| wbs[i].id.clone()).collect();
        out.extend(kids);
        if out.len() > wbs.len() {
            return Err("The WBS hierarchy contains a cycle".into());
        }
    }
    Ok(out)
}

/// Move `id` among its siblings, or one level out or in (Left, Right). The project root has no
/// siblings and cannot move. A node's descendants and activities go with it.
pub fn move_node(wbs: &mut [Wbs], id: &str, how: Move) -> Result<(), String> {
    let at = wbs.iter().position(|w| w.id == id).ok_or("Unknown WBS")?;
    let parent = wbs[at].parent.clone().ok_or("The project root cannot be moved")?;
    let slots = child_indices(wbs, &parent);
    let pos = slots.iter().position(|&i| i == at).ok_or("Unknown WBS")?;
    let last = slots.len() - 1;
    if how == Move::Right {
        // The sibling above becomes the parent; the node goes after that sibling's last child.
        let above = slots[pos.checked_sub(1).ok_or("There is no WBS node above it to indent under")?];
        let new_parent = wbs[above].id.clone();
        let after = child_indices(wbs, &new_parent).into_iter().max();
        wbs[at].parent = Some(new_parent);
        if let Some(after) = after
            && after > at
        {
            wbs[at..=after].rotate_left(1);
        }
        return Ok(());
    }
    if how == Move::Left {
        // The grandparent becomes the parent; the node goes right after its former parent.
        let p = wbs.iter().position(|w| w.id == parent).ok_or("Unknown WBS")?;
        let grandparent = wbs[p].parent.clone().ok_or("Already at the top level below the project")?;
        wbs[at].parent = Some(grandparent);
        if at > p {
            wbs[p + 1..=at].rotate_right(1);
        } else {
            wbs[at..=p].rotate_left(1);
        }
        return Ok(());
    }
    let target = match how {
        Move::Up => pos.checked_sub(1).ok_or("Already first among its siblings")?,
        Move::Down => (pos < last).then_some(pos + 1).ok_or("Already last among its siblings")?,
        Move::First if pos == 0 => return Err("Already first among its siblings".into()),
        Move::First => 0,
        Move::Last if pos == last => return Err("Already last among its siblings".into()),
        Move::Last => last,
        Move::Left | Move::Right => unreachable!("handled above"),
    };
    // Rotate the sibling slice so the other siblings keep their relative order.
    let mut order: Vec<Wbs> = slots.iter().map(|&i| wbs[i].clone()).collect();
    let moved = order.remove(pos);
    order.insert(target, moved);
    for (slot, node) in slots.iter().zip(order) {
        wbs[*slot] = node;
    }
    Ok(())
}

/// The part of `id` that is the element's own, when it is named by its path through `above` ("P1.1.2" under "P1.1": "2").
pub fn own_part<'a>(id: &'a str, above: &str) -> Option<&'a str> {
    id.strip_prefix(above)?.strip_prefix('.').filter(|own| !own.is_empty())
}

// Here and not in workspace.rs, which counts as calculation rules: a change there makes every saved schedule look out of date.
impl crate::workspace::ProjectDocument {
    /// WBS element `w`'s own code, as a file and a path have it: SAM names an element whose code repeats elsewhere after its
    /// parent ("A.1" under "A"). Right under the project's own element the ID the file gives the project counts as well: a
    /// copy made before 0.5.5 kept the old one in the elements' codes. (`source_project_code` is the ID in the retained
    /// original file; the working copy names the project by its present ID, `input.project.id`.)
    pub fn wbs_own_code<'a>(&self, w: &'a Wbs) -> &'a str {
        let Some(above) = w.parent.as_deref() else { return &w.id };
        own_part(&w.id, above)
.or_else(|| {
                let root = self.input.wbs.iter().find(|r| r.parent.is_none())?;
                (root.id == above).then(|| own_part(&w.id, self.source_project_code())).flatten()
            })
.unwrap_or(&w.id)
    }
}

/// Each node's position among its siblings (0-based): The standard behaviour `seq_num` the writer saves.
pub fn sibling_positions(wbs: &[Wbs]) -> BTreeMap<&str, usize> {
    let mut seen: BTreeMap<Option<&str>, usize> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for w in wbs {
        let n = seen.entry(w.parent.as_deref()).or_insert(0);
        out.insert(w.id.as_str(), *n);
        *n += 1;
    }
    out
}

/// New IDs for a copied branch: the branch root takes `new_root`; a descendant keeps the part of
/// its ID that follows the source root ("S.A" under source "S" becomes "N.A" for new root "N"),
/// or hangs under the new root by its whole ID when it does not follow that convention.
/// Refuses any new ID already in use (compared ignoring case) or repeated within the branch.
pub fn copy_ids(wbs: &[Wbs], source: &str, new_root: &str) -> Result<Vec<(String, String)>, String> {
    let ids = branch_ids(wbs, source)?;
    let mut used: BTreeSet<String> = wbs.iter().map(|w| w.id.to_ascii_uppercase()).collect();
    let mut pairs = Vec::new();
    for old in ids {
        let new = if old == source {
            new_root.to_string()
        } else {
            match old.strip_prefix(source).and_then(|r| r.strip_prefix('.')) {
                Some(rest) => format!("{new_root}.{rest}"),
                None => format!("{new_root}.{old}"),
            }
        };
        if new.trim().is_empty() {
            return Err("Enter a WBS Code for the copy".into());
        }
        if !used.insert(new.to_ascii_uppercase()) {
            return Err(format!("WBS ID {new} already exists"));
        }
        pairs.push((old, new));
    }
    Ok(pairs)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(id: &str, parent: Option<&str>) -> Wbs {
        Wbs { id: id.into(), parent: parent.map(String::from) }
    }
    fn tree() -> Vec<Wbs> {
        vec![w("R", None), w("A", Some("R")), w("A.1", Some("A")), w("B", Some("R")), w("C", Some("R"))]
    }
    #[test]
    fn moves_keep_other_siblings_in_order() {
        let mut t = tree();
        move_node(&mut t, "C", Move::First).unwrap();
        let kids: Vec<_> = child_indices(&t, "R").iter().map(|&i| t[i].id.clone()).collect();
        assert_eq!(kids, ["C", "A", "B"]);
        move_node(&mut t, "A", Move::Down).unwrap();
        let kids: Vec<_> = child_indices(&t, "R").iter().map(|&i| t[i].id.clone()).collect();
        assert_eq!(kids, ["C", "B", "A"]);
        assert!(move_node(&mut t, "C", Move::Up).is_err() && move_node(&mut t, "R", Move::Down).is_err());
        assert_eq!(t.iter().find(|n| n.id == "A.1").unwrap().parent.as_deref(), Some("A"));
    }
    #[test]
    fn copy_ids_follow_the_source_convention_and_refuse_collisions() {
        let t = tree();
        let pairs = copy_ids(&t, "A", "A2").unwrap();
        assert_eq!(pairs, [("A".to_string(), "A2".to_string()), ("A.1".to_string(), "A2.1".to_string())]);
        assert!(copy_ids(&t, "A", "B").is_err() && copy_ids(&t, "A", "b").is_err());
    }
    #[test]
    fn positions_count_per_parent() {
        let t = tree();
        let p = sibling_positions(&t);
        assert_eq!((p["A"], p["B"], p["C"], p["A.1"], p["R"]), (0, 1, 2, 0, 0));
    }
}
