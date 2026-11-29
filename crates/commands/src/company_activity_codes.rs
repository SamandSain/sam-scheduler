//! The company activity code dictionaries of SAM's own server (STRUCTURE-008, CODES-DICT-2): the Global and EPS
//! scoped activity code types a source namespace keeps beside its projects. One reviewed Request, Preview and
//! Commit shared by the server (apps/server/src/codes.rs, PostgreSQL) and the desktop dialog. No parity is
//! claimed: scopes (Global, EPS, Project) are the model, the route and its rules are SAM's own.
//!
//! A type is saved whole (its definition and every value), under its own revision: a new type carries
//! expected revision 0, a saved one the revision the reader saw. A type that projects are bound to is read-only
//! here, because its definition must stay equal to every bound project's copy (the PostgreSQL guard of migration
//! 005 enforces it); it changes through the reviewed company fields batch (`server apply-company-fields`).
use sam_domain::activity_codes::{ActivityCode, validate_rows};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The most changes one Request may carry.
pub const MAX_CHANGES: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    Global,
    Eps { owner_source_id: String },
}

impl Scope {
    pub fn label(&self) -> String {
        match self {
            Scope::Global => "global".into(),
            Scope::Eps { owner_source_id } => format!("EPS (node {owner_source_id})"),
        }
    }
}

/// One saved company activity code type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub scope: Scope,
    pub revision: i64,
    /// How many projects are bound to this type; above zero it is read-only on this route.
    pub bound_projects: u32,
    pub definition: ActivityCode,
}

/// A namespace's company activity code types, in ID order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Directory {
    pub namespace: String,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub namespace: String,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Add a type (expected revision 0) or replace a saved one whole (its saved revision and scope).
    SaveType {
        scope: Scope,
        expected_revision: i64,
        definition: ActivityCode,
    },
    RemoveType { id: String, expected_revision: i64 },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    pub namespace: String,
    pub before: Directory,
    pub after: Directory,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

fn key(id: &str) -> String {
    id.to_ascii_lowercase()
}

fn bound(entry: &Entry) -> String {
    format!(
        "The activity code type {} is bound to {} project(s) and cannot change here. Change it with the reviewed company fields batch (server apply-company-fields).",
        entry.definition.id, entry.bound_projects
)
}

fn value_lines(before: Option<&ActivityCode>, after: &ActivityCode, lines: &mut Vec<String>) {
    fn rows(code: &ActivityCode) -> BTreeMap<&str, String> {
        let mut positions = BTreeMap::new();
        code.values.iter().map(|value| {
            let parent = value.parent_id.as_deref();
            let position = positions.entry(parent).or_insert(0);
            *position += 1;
            let color = value.color.as_deref().unwrap_or("no color");
            let parent = parent.map_or_else(|| "at the root".to_owned(), |id| format!("under {id}"));
            (value.id.as_str(), format!("{:?}, description {:?}, {parent}, position {position}, {color}",
                value.name, value.description))
        }).collect()
    }
    let old = before.map(rows).unwrap_or_default();
    let new = rows(after);
    for (id, was) in &old {
        match new.get(id) {
            Some(now) if now != was => lines.push(format!("Value {id} changes from {was} to {now}")),
            None => lines.push(format!("Remove value {id} ({was})")),
            _ => {}
        }
    }
    for (id, now) in new {
        if !old.contains_key(id) {
            lines.push(format!("Add value {id} ({now})"));
        }
    }
}

/// The directory the request produces from `before`, with the plain-words lines that describe it. `eps_nodes`
/// holds the source IDs of the namespace's EPS nodes, which an EPS-scoped type may name as its owner.
pub fn plan(before: &Directory, request: &Request, eps_nodes: &BTreeSet<String>) -> Result<(Directory, Vec<String>), String> {
    if request.namespace != before.namespace || request.namespace.is_empty() {
        return Err("The request names a different namespace than the dictionary it reviews.".into());
    }
    if request.changes.is_empty() || request.changes.len() > MAX_CHANGES {
        return Err(format!("Supply 1 to {MAX_CHANGES} changes."));
    }
    let mut entries: BTreeMap<String, Entry> = before.entries.iter().map(|entry| (key(&entry.definition.id), entry.clone())).collect();
    let (mut touched, mut lines) = (BTreeSet::new(), Vec::new());
    for change in &request.changes {
        let id = match change {
            Change::SaveType { definition, .. } => &definition.id,
            Change::RemoveType { id, .. } => id,
        };
        if !touched.insert(key(id)) {
            return Err(format!("The activity code type {id} appears more than once in the request."));
        }
        match change {
            Change::SaveType { scope, expected_revision, definition } => {
                validate_rows(std::slice::from_ref(definition))?;
                if let Scope::Eps { owner_source_id } = scope
                    && !eps_nodes.contains(owner_source_id)
                {
                    return Err(format!("EPS node {owner_source_id} is not in this source namespace."));
                }
                match entries.get(&key(id)) {
                    None => {
                        if *expected_revision != 0 {
                            return Err(format!("The activity code type {id} is new: its expected revision is 0."));
                        }
                        lines.push(format!(
                            "Add the {} activity code type {id} ({}) with {} value(s)", scope.label(), definition.name, definition.values.len()
));
                        lines.push(format!("Maximum length {}, secure {}", definition.max_length, definition.secure));
                        value_lines(None, definition, &mut lines);
                        entries.insert(key(id), Entry { scope: scope.clone(), revision: 1, bound_projects: 0, definition: definition.clone() });
                    }
                    Some(saved) => {
                        if saved.definition.id != *id {
                            return Err(format!("The activity code type {} is saved with that exact ID; {id} differs in case.", saved.definition.id));
                        }
                        if saved.revision != *expected_revision {
                            return Err(format!(
                                "The activity code type {id} is now at revision {}. Review it again before committing.", saved.revision
));
                        }
                        if saved.scope != *scope {
                            return Err(format!("The activity code type {id} keeps its saved scope, {}.", saved.scope.label()));
                        }
                        if saved.bound_projects > 0 {
                            return Err(bound(saved));
                        }
                        if saved.definition == *definition {
                            return Err(format!("The activity code type {id} already has this definition."));
                        }
                        lines.push(format!(
                            "Edit the {} activity code type {id}: name {:?} → {:?}, maximum length {} → {}, secure {} → {}",
                            scope.label(), saved.definition.name, definition.name, saved.definition.max_length,
                            definition.max_length, saved.definition.secure, definition.secure
));
                        value_lines(Some(&saved.definition), definition, &mut lines);
                        let revision = saved.revision.checked_add(1).ok_or("Company code revisions exhausted.")?;
                        entries.insert(key(id), Entry { scope: scope.clone(), revision, bound_projects: 0, definition: definition.clone() });
                    }
                }
            }
            Change::RemoveType { expected_revision, .. } => {
                let saved = entries.get(&key(id)).ok_or_else(|| format!("The activity code type {id} is not in this dictionary."))?;
                if saved.definition.id != *id {
                    return Err(format!("The activity code type {} is saved with that exact ID; {id} differs in case.", saved.definition.id));
                }
                if saved.revision != *expected_revision {
                    return Err(format!("The activity code type {id} is now at revision {}. Review it again before committing.", saved.revision));
                }
                if saved.bound_projects > 0 {
                    return Err(bound(saved));
                }
                lines.push(format!("Remove the {} activity code type {id} ({})", saved.scope.label(), saved.definition.name));
                let empty = ActivityCode { values: Vec::new(), ..saved.definition.clone() };
                value_lines(Some(&saved.definition), &empty, &mut lines);
                entries.remove(&key(id));
            }
        }
    }
    // IDs are unique ignoring case by the map above; names must be unique across the namespace too, so a project
    // that later receives two types never meets a name collision.
    let mut names = BTreeSet::new();
    for entry in entries.values() {
        if !names.insert(entry.definition.name.to_lowercase()) {
            return Err(format!("Another activity code type already uses the name {} (ignoring case).", entry.definition.name));
        }
    }
    let mut after = Directory { namespace: before.namespace.clone(), entries: entries.into_values().collect() };
    after.entries.sort_by(|a, b| a.definition.id.cmp(&b.definition.id));
    Ok((after, lines))
}

/// Bind the namespace, the request and the exact directories it reviews and produces.
pub fn identity(request: &Request, before: &Directory, after: &Directory) -> Result<String, String> {
    serde_json::to_vec(&("sam-company-activity-codes-preview-v1", request, before, after))
.map(|bytes| sam_domain::sha256(&bytes))
.map_err(|error| error.to_string())
}

pub fn preview_against(before: &Directory, request: &Request, eps_nodes: &BTreeSet<String>) -> Result<Preview, String> {
    let (after, lines) = plan(before, request, eps_nodes)?;
    let preview_sha256 = identity(request, before, &after)?;
    Ok(Preview { namespace: before.namespace.clone(), before: before.clone(), after, lines, preview_sha256 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::activity_codes::{CodeKind, CodeValue};

    fn code(id: &str, name: &str, values: &[&str]) -> ActivityCode {
        ActivityCode {
            kind: CodeKind::Local, id: id.into(), name: name.into(), max_length: 20, secure: false, scope: None,
            values: values.iter().map(|v| CodeValue { id: (*v).into(), name: (*v).into(), description: String::new(), parent_id: None, color: None }).collect(),
        }
    }

    fn empty() -> Directory {
        Directory { namespace: "ns".into(), entries: vec![] }
    }

    fn save(scope: Scope, revision: i64, definition: ActivityCode) -> Request {
        Request { namespace: "ns".into(), changes: vec![Change::SaveType { scope, expected_revision: revision, definition }] }
    }

    fn nodes() -> BTreeSet<String> {
        ["E1".to_string()].into()
    }

    #[test]
    fn a_global_and_an_eps_type_are_added_replaced_and_removed_with_their_revisions() {
        let first = preview_against(&empty(), &Request {
            namespace: "ns".into(),
            changes: vec![
                Change::SaveType { scope: Scope::Global, expected_revision: 0, definition: code("TRADE", "Trade", &["EL"]) },
                Change::SaveType { scope: Scope::Eps { owner_source_id: "E1".into() }, expected_revision: 0, definition: code("AREA", "Area", &[]) },
            ],
        }, &nodes()).unwrap();
        assert_eq!(first.after.entries.len(), 2);
        assert!(first.after.entries.iter().all(|entry| entry.revision == 1));
        assert_eq!(first.lines.iter().filter(|line| line.starts_with("Add the ")).count(), 2);
        assert!(first.lines.iter().any(|line| line.contains("Add value EL")));
        let replaced = preview_against(&first.after, &save(Scope::Global, 1, code("TRADE", "Trade", &["EL", "PL"])), &nodes()).unwrap();
        assert_eq!(replaced.after.entries.iter().find(|e| e.definition.id == "TRADE").unwrap().revision, 2);
        let removed = preview_against(&replaced.after, &Request {
            namespace: "ns".into(), changes: vec![Change::RemoveType { id: "AREA".into(), expected_revision: 1 }],
        }, &nodes()).unwrap();
        assert_eq!(removed.after.entries.len(), 1);
        assert_ne!(replaced.preview_sha256, removed.preview_sha256);
    }

    #[test]
    fn a_stale_revision_a_changed_scope_a_missing_owner_and_a_bound_type_are_refused() {
        let saved = preview_against(&empty(), &save(Scope::Global, 0, code("TRADE", "Trade", &[])), &nodes()).unwrap().after;
        assert!(plan(&saved, &save(Scope::Global, 0, code("TRADE", "Trade", &["EL"])), &nodes()).unwrap_err().contains("revision 1"));
        assert!(plan(&saved, &save(Scope::Eps { owner_source_id: "E1".into() }, 1, code("TRADE", "Trade", &["EL"])), &nodes()).unwrap_err().contains("keeps its saved scope"));
        assert!(plan(&empty(), &save(Scope::Eps { owner_source_id: "NOPE".into() }, 0, code("AREA", "Area", &[])), &nodes()).unwrap_err().contains("NOPE"));
        let mut bound = saved;
        bound.entries[0].bound_projects = 2;
        assert!(plan(&bound, &save(Scope::Global, 1, code("TRADE", "Trade", &["EL"])), &nodes()).unwrap_err().contains("bound to 2 project"));
        assert!(plan(&bound, &Request { namespace: "ns".into(), changes: vec![Change::RemoveType { id: "TRADE".into(), expected_revision: 1 }] }, &nodes()).unwrap_err().contains("bound to 2 project"));
    }

    #[test]
    fn names_are_unique_across_scopes_and_an_unchanged_definition_is_no_change() {
        let saved = preview_against(&empty(), &save(Scope::Global, 0, code("TRADE", "Trade", &[])), &nodes()).unwrap().after;
        assert!(plan(&saved, &save(Scope::Global, 0, code("OTHER", "trade", &[])), &nodes()).unwrap_err().contains("name"));
        assert!(plan(&saved, &save(Scope::Global, 1, code("TRADE", "Trade", &[])), &nodes()).unwrap_err().contains("already has this definition"));
    }

    #[test]
    fn the_dictionary_preview_shows_color_and_sibling_positions() {
        use sam_domain::activity_codes::{Direction, move_value};
        let mut definition = code("TRADE", "Trade", &["A", "Child", "B"]);
        definition.values[1].parent_id = Some("A".into());
        let saved = plan(&empty(), &save(Scope::Global, 0, definition.clone()), &nodes()).unwrap().0;
        move_value(&mut definition.values, "B", Direction::Up).unwrap();
        definition.values[0].color = Some("#123ABC".into());
        let preview = preview_against(&saved, &save(Scope::Global, 1, definition.clone()), &nodes()).unwrap();
        assert_eq!(preview.after.entries[0].definition, definition);
        assert_eq!(definition.values[1].parent_id.as_deref(), Some("A"));
        assert!(preview.lines.iter().any(|line| line.starts_with("Value B ") && line.contains("position 2")
            && line.contains("position 1, #123ABC")));
        assert!(!preview.lines.iter().any(|line| line.starts_with("Value Child ")));
    }
}
