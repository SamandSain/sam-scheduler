//! 28 multi-project fuzz cases, true inputs against the standard exports): the first occurrence in the file wins and
//! every row of the later projects that named a later occurrence points to the kept one.
//!
//! - Resources (RSRC) by Resource ID (rsrc_short_name). Among same-ID rows a top-level resource is kept before a
//!   child (the standard behaviour reads the hierarchy parents first); otherwise file order. The kept row's own price, units, calendar
//!   and role stand for every project. The later row's rates and role links go.
//! - Roles (ROLES) by Role ID (role_short_name), first wins.
//! - Global calendars (CALENDAR with no proj_id) by name and type, first wins (its week and exceptions stand).
//!   A project's own calendar (CA_Project) is never merged.
//!
//! Applied to the in-memory reading only, before any calculation; the retained bytes stay as written. A file
//! without same-named rows (every single-project file, SAM's own exports) is left untouched.
use crate::{Table, XerDocument};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn col(t: &Table, f: &str) -> Option<usize> {
    t.fields.iter().position(|x| x == f)
}

fn repoint(xer: &mut XerDocument, fields: &[&str], map: &HashMap<String, String>, skip: &[(&str, &str)]) {
    if map.is_empty() {
        return;
    }
    for t in &mut xer.tables {
        for f in fields {
            if skip.contains(&(t.name.as_str(), *f)) {
                continue;
            }
            if let Some(i) = col(t, f) {
                for row in &mut t.rows {
                    if let Some(v) = row.get_mut(i)
                        && let Some(to) = map.get(v.as_str())
                    {
                        *v = to.clone();
                    }
                }
            }
        }
    }
}

fn drop_rows(xer: &mut XerDocument, tables: &[&str], field: &str, ids: &HashMap<String, String>) {
    for t in &mut xer.tables {
        if tables.contains(&t.name.as_str())
            && let Some(i) = col(t, field)
        {
            t.rows.retain(|r| r.get(i).is_none_or(|v| !ids.contains_key(v.as_str())));
        }
    }
}

/// Keeps one row per key; returns dropped id -> kept id. `rank` orders candidates of one key (lower first).
fn dedupe(t: &mut Table, id: usize, keys: impl Fn(&[String]) -> Option<String>, rank: impl Fn(&[String]) -> usize) -> HashMap<String, String> {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (n, r) in t.rows.iter().enumerate() {
        if let Some(k) = keys(r.as_slice()) {
            groups.entry(k).or_default().push(n);
        }
    }
    let mut dropped: HashMap<String, String> = HashMap::new();
    let mut remove = BTreeSet::new();
    for members in groups.values().filter(|m| m.len() > 1) {
        let mut order = members.clone();
        order.sort_by_key(|n| rank(t.rows[*n].as_slice())); // stable: file order within a rank
        let kept = t.rows[order[0]][id].clone();
        for n in &order[1..] {
            let old = t.rows[*n][id].clone();
            if old != kept {
                dropped.insert(old, kept.clone());
                remove.insert(*n);
            }
        }
    }
    let mut n = 0;
    t.rows.retain(|_| {
        let keep = !remove.contains(&n);
        n += 1;
        keep
    });
    dropped
}

pub(crate) fn merge_same_name_globals(xer: &mut XerDocument, notes: &mut Vec<String>) {
    if xer.tables.iter().find(|t| t.name == "PROJECT").is_none_or(|t| t.rows.is_empty()) {
        return;
    }
    let mut merged = (0usize, 0usize, 0usize);
    // Calendars.
    let cal = xer.tables.iter_mut().find(|t| t.name == "CALENDAR").and_then(|t| {
        let (id, name, ty) = (col(t, "clndr_id")?, col(t, "clndr_name")?, col(t, "clndr_type")?);
        let owner = col(t, "proj_id");
        let map = dedupe(
            t,
            id,
            |r| (owner.is_none_or(|o| r[o].is_empty())).then(|| format!("{}\u{1}{}", r[name], r[ty])),
            |_| 0,
);
        Some(map)
    });
    if let Some(map) = cal.filter(|m| !m.is_empty()) {
        merged.0 = map.len();
        repoint(xer, &["clndr_id", "base_clndr_id"], &map, &[("CALENDAR", "clndr_id")]);
    }
    // Roles.
    let roles = xer.tables.iter_mut().find(|t| t.name == "ROLES").and_then(|t| {
        let (id, short) = (col(t, "role_id")?, col(t, "role_short_name")?);
        Some(dedupe(t, id, |r| Some(r[short].clone()).filter(|s| !s.is_empty()), |_| 0))
    });
    if let Some(map) = roles.filter(|m| !m.is_empty()) {
        merged.1 = map.len();
        drop_rows(xer, &["ROLERATE", "ROLELIMIT"], "role_id", &map);
        repoint(xer, &["role_id", "parent_role_id"], &map, &[("ROLES", "role_id")]);
    }
    // Resources.
    let rsrc = xer.tables.iter_mut().find(|t| t.name == "RSRC").and_then(|t| {
        let (id, short) = (col(t, "rsrc_id")?, col(t, "rsrc_short_name")?);
        let parent = col(t, "parent_rsrc_id");
        Some(dedupe(
            t,
            id,
            |r| Some(r[short].clone()).filter(|s| !s.is_empty()),
            |r| parent.map_or(0, |p| usize::from(!r[p].is_empty())),
))
    });
    if let Some(map) = rsrc.filter(|m| !m.is_empty()) {
        merged.2 = map.len();
        drop_rows(xer, &["RSRCRATE", "RSRCROLE", "RSRCRCAT", "RSRCLEVELLIST"], "rsrc_id", &map);
        repoint(xer, &["rsrc_id", "parent_rsrc_id"], &map, &[("RSRC", "rsrc_id")]);
    }
    if merged != (0, 0, 0) {
        // A resource-role link the merge made a copy of is read once.
        if let Some(t) = xer.tables.iter_mut().find(|t| t.name == "RSRCROLE")
            && let (Some(a), Some(b)) = (col(t, "rsrc_id"), col(t, "role_id"))
        {
            let mut seen = BTreeSet::new();
            t.rows.retain(|r| seen.insert((r[a].clone(), r[b].clone())));
        }
        notes.push(format!(
            "The file holds the same global record under more than one row. When several projects are imported, the first one stands for all: {} calendar(s), {} role(s) and {} resource(s) merged by name; later projects' activities and assignments use the kept record's price, units and calendar.",
            merged.0, merged.1, merged.2
));
    }
}
