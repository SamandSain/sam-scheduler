//! Renames the standard behaviour allows of a value SAM keys records by: a WBS element's code and a resource's ID.
//!
//! The standard rules, the 25.12 release help:
//! - "General tab - WBS Details": WBS Code, "You can type a new code". "Edit a work breakdown structure element":
//!   some WBS information is edited directly in the WBS table.
//! - "General tab - Resource Details": Resource ID, "You can type a new ID".
//! - "Project Checker": unique keys keep two records from sharing an ID. The standard behaviour requires sibling WBS codes to differ
//!   (SAM's import keeps that rule); SAM keys a WBS element by its code across the project, so a new code must be
//!   new in the project.
//! - The standard ID rule (domain `check_compat_id`, `check_compat_resource_id`): 1-40 characters for a WBS code, 1-255 for a
//!   Resource ID, no outer spaces or control characters.
//!
//! In every record points at a WBS element or a resource by its internal key, so a new code or ID shows
//! everywhere at once. SAM keys those records by the code or ID itself, so a rename carries every record that names
//! it, in one step (one Undo, one Review Changes, one shared Preview). Where a record still names the old value in
//! a way this module does not recognise, the rename is refused and nothing changes.
use crate::Result;
use sam_domain::workspace::ProjectDocument;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Old values and what each becomes, all in one step: a new value may be what another record is called now.
type Renames = BTreeMap<String, String>;

/// What is renamed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Wbs,
    Resource,
}

impl Target {
    fn subject(self) -> &'static str {
        match self {
            Target::Wbs => "wbs",
            Target::Resource => "resource",
        }
    }
    /// A field that names this kind of record by its key.
    fn names(self, key: &str) -> bool {
        match self {
            Target::Wbs => matches!(key, "wbs" | "wbs_id" | "scope_wbs" | "parent_wbs" | "parent_wbs_id" | "wbs_code"),
            Target::Resource => key.ends_with("resource_id") || key == "rsrc_id",
        }
    }
    /// A field holding a list of such keys.
    fn lists(self, key: &str) -> bool {
        match self {
            Target::Wbs => key == "wbs_ids",
            Target::Resource => key.ends_with("resource_ids"),
        }
    }
}

/// Change WBS element `id`'s code to `new_id`, carrying every record that names it.
pub(crate) fn rename_wbs(doc: &mut ProjectDocument, id: &str, new_id: &str) -> Result<()> {
    rename_wbs_node(doc, id, new_id, false)
}

/// The project's own WBS element when its code is the Project ID (the standard behaviour shows the project as the WBS root, coded with
/// the Project ID): a new Project ID carries it.
pub(crate) fn rename_root_wbs(doc: &mut ProjectDocument, id: &str, new_id: &str) -> Result<()> {
    rename_wbs_node(doc, id, new_id, true)
}

/// The WBS elements whose file codes read differently since the project's own element took a new Project ID: `file` holds
/// each such code before and after. An element whose code repeats elsewhere is named by its path from the project down
/// ("P1.1.2"), so it follows its project. Left as it was, the write-back did not find the element's row in the file under
/// the new path, took it out and added a new one coded "P1.1", and a path on the screen named the old project.
pub(crate) fn follow_file_wbs(doc: &mut ProjectDocument, file: &Renames) -> Result<()> {
    if file.is_empty() {
        return Ok(());
    }
    // An element whose code was changed since import keeps that code; only the file's code it is remembered by moves on.
    let kept: Renames = doc.wbs_source_codes.iter().filter_map(|(id, code)| Some((id.clone(), file.get(code)?.clone()))).collect();
    let renames: Renames = file
.iter()
.filter(|(old, _)| !kept.contains_key(*old) && !doc.wbs_source_codes.values().any(|code| code == *old) && doc.input.wbs.iter().any(|w| w.id == **old))
.map(|(old, new)| (old.clone(), new.clone()))
.collect();
    if let Some(taken) = renames.values().find(|new| !renames.contains_key(*new) && doc.input.wbs.iter().any(|w| w.id == **new)) {
        return Err(format!("WBS code {taken} already exists in this project; a WBS code names one element. Nothing was changed."));
    }
    carry_wbs(doc, &renames)?;
    for (id, code) in kept {
        if id == code { doc.wbs_source_codes.remove(&id); } else { doc.wbs_source_codes.insert(id, code); }
    }
    Ok(())
}

/// The elements `renames` names, under their new codes everywhere in the document.
fn carry_wbs(doc: &mut ProjectDocument, renames: &Renames) -> Result<()> {
    let mut value = serde_json::to_value(&*doc).map_err(crate::error)?;
    // The WBS tree: the elements themselves and their children's parent.
    // `get_mut`, not `value[..]`: indexing a missing key would insert a null the document cannot read back.
    for node in value.get_mut("input").and_then(|i| i.get_mut("wbs")).and_then(Value::as_array_mut).into_iter().flatten() {
        for key in ["id", "parent"] {
            if let Some(new) = node[key].as_str().and_then(|id| renames.get(id)) {
                node[key] = Value::String(new.clone());
            }
        }
    }
    // Maps keyed by WBS code.
    for map in ["wbs_names", "wbs_categories", "wbs_details"] {
        if let Some(map) = value.get_mut(map) {
            rekey(map, renames);
        }
    }
    carry(&mut value, Target::Wbs, renames);
    finish(doc, value, Target::Wbs, renames, &["input", "wbs_names", "wbs_categories", "wbs_details"], WBS_ROOTS)
}

fn rename_wbs_node(doc: &mut ProjectDocument, id: &str, new_id: &str, root: bool) -> Result<()> {
    let node = doc.input.wbs.iter().find(|w| w.id == id).ok_or_else(|| format!("Unknown WBS {id}"))?;
    if node.parent.is_none() != root {
        return Err(if root {
            format!("WBS {id} is not the project's own WBS element. Nothing was changed.")
        } else {
            "The project's own WBS element is named by the project: change the Project ID or Project Name instead. Nothing was changed.".into()
        });
    }
    if new_id == id {
        return Ok(());
    }
    crate::project_identity(new_id).map_err(|e| format!("WBS code {new_id:?}: {e}"))?;
    if doc.input.wbs.iter().any(|w| w.id == new_id) {
        return Err(format!("WBS code {new_id} already exists in this project; a WBS code names one element. Nothing was changed."));
    }
    // A project that keeps its original XER: the file stays byte for byte and the element keeps its
    // record there (its wbs_id); `wbs_source_codes` remembers the file's code, so the XER write-backs patch that
    // record's code cell, as the standard behaviour exports a WBS element whose code was changed. The project's own WBS element is coded
    // with the Project ID in the working copy instead (project_rename.rs).
    let mut xml_working = None;
    let file_code = match &doc.source_xer {
        Some(source) if !root => {
            if sam_exchange::xml_import::retained_xml(source)?.is_some() {
                // XML: the working copy's element is recoded and read back; no archive record is kept.
                let prefix = format!("{id}.");
                if let Some(child) = doc.input.wbs.iter().find(|w| w.parent.as_deref() == Some(id) && w.id.starts_with(&prefix)) {
                    return Err(format!(
                        "WBS {} is named by its path through {id}, because its code repeats elsewhere in the project, which is allowed; SAM cannot yet give it the new path in the original XML. Nothing was changed.",
                        child.id,
));
                }
                xml_working = Some(
                    sam_exchange::xml_export::rename_wbs_source(doc, id, new_id).map_err(|e| format!("{e} Nothing was changed."))?,
);
                None
            } else {
            let prefix = format!("{id}.");
            if let Some(child) = doc.input.wbs.iter().find(|w| w.parent.as_deref() == Some(id) && w.id.starts_with(&prefix)) {
                return Err(format!(
                    "WBS {} is named by its path through {id}, because its code repeats elsewhere in the project, which is allowed; SAM cannot yet give it the new path in the original source file. Nothing was changed.",
                    child.id,
));
            }
            match doc.wbs_source_codes.get(id) {
                Some(original) => Some(original.clone()),
                None if !doc.wbs_source_codes.values().any(|code| code == id)
                    && crate::source_report(doc)?.identity_maps.get("PROJWBS").is_some_and(|codes| codes.values().any(|code| code == id)) =>
                {
                    Some(id.to_owned())
                }
                None => None,
            }
            }
        }
        _ => None,
    };
    if doc.wbs_source_codes.values().any(|code| code == new_id) && doc.wbs_source_codes.get(id).is_none_or(|original| original != new_id) {
        return Err(format!("WBS code {new_id} is the original source file's code of another element, which keeps that record there. Nothing was changed."));
    }
    carry_wbs(doc, &Renames::from([(id.to_owned(), new_id.to_owned())]))?;
    doc.wbs_source_codes.remove(id);
    if xml_working.is_some() {
        doc.source_xer = xml_working;
    }
    if let Some(original) = file_code.filter(|original| original != new_id) {
        doc.wbs_source_codes.insert(new_id.to_owned(), original);
    }
    Ok(())
}

/// Change resource `id`'s Resource ID to `new_id`, carrying every record that names it (assignments, prices,
/// capacities, cost accounts, qualifications, codes, fields, issues, risks, thresholds, top-down estimates).
pub(crate) fn rename_resource(doc: &mut ProjectDocument, id: &str, new_id: &str) -> Result<()> {
    crate::require_resource_directory_edit(doc)?;
    if !doc.resource_directory.iter().any(|r| r.id == id) {
        return Err(format!("Unknown resource {id}"));
    }
    if new_id == id {
        return Ok(());
    }
    crate::resource_identity(new_id).map_err(|e| format!("Resource ID {new_id:?}: {e}"))?;
    if doc.resource_directory.iter().any(|r| r.id == new_id) {
        return Err(format!("Resource ID {new_id} already exists; a Resource ID names one resource. Nothing was changed."));
    }
    let mut value = serde_json::to_value(&*doc).map_err(crate::error)?;
    for resource in value.get_mut("resource_directory").and_then(Value::as_array_mut).into_iter().flatten() {
        for key in ["id", "parent_id"] {
            if resource[key].as_str() == Some(id) {
                resource[key] = Value::String(new_id.to_owned());
            }
        }
    }
    let renames = Renames::from([(id.to_owned(), new_id.to_owned())]);
    carry(&mut value, Target::Resource, &renames);
    finish(doc, value, Target::Resource, &renames, &["input", "resource_directory"], RESOURCE_ROOTS)
}

/// The document roots whose records can name a WBS element; after the carry none may still hold the old code.
const WBS_ROOTS: &[&str] = &[
    "input", "finance", "thresholds", "top_down", "project_issues", "project_risks", "activity_details",
    "subject_udfs", "structure_codes", "global_changes", "project_record", "activity_expenses",
];
/// The document roots whose records can name a resource.
const RESOURCE_ROOTS: &[&str] = &[
    "input", "resource_directory", "resource_details", "resource_cost_accounts", "finance", "thresholds", "top_down",
    "project_issues", "project_risks", "activity_details", "subject_udfs", "structure_codes", "global_changes",
    "activity_expenses", "cost_accounts",
];

/// Read the carried document back, refuse if a record still names the old value, and apply it.
fn finish(doc: &mut ProjectDocument, value: Value, target: Target, renames: &Renames, carried: &[&str], roots: &[&str]) -> Result<()> {
    // An old value that is another record's new one stands in the document rightly.
    let new: std::collections::BTreeSet<&str> = renames.values().map(String::as_str).collect();
    let gone = |text: &str| renames.contains_key(text) && !new.contains(text);
    // The WBS tree and the directory were carried field by field above; elsewhere a value equal to the old key
    // under a field this module does not recognise is a reference it could not carry.
    for root in roots {
        let mut part = value[*root].clone();
        if carried.contains(root) {
            strip_carried(&mut part, *root, target);
        }
        if let Some((old, path)) = find(&part, &gone, &mut vec![(*root).to_owned()]) {
            let kind = match target {
                Target::Wbs => "WBS code",
                Target::Resource => "Resource ID",
            };
            return Err(format!("{kind} {old} is still named at {path}, which SAM cannot carry to a new {}. Nothing was changed.", kind.to_lowercase()));
        }
    }
    let next: ProjectDocument = serde_json::from_value(value).map_err(crate::error)?;
    *doc = next;
    Ok(())
}

/// Drop the parts of a root that hold names or text rather than keys, so the leftover check reads only references.
fn strip_carried(part: &mut Value, root: &str, target: Target) {
    match (root, target) {
        ("input", _) => {
            // Activity IDs, calendars and relationships are not WBS or resource keys: the check reads the WBS tree
            // and each activity's `wbs` for a WBS code, and each activity's resource assignments for a Resource ID.
            let kept = if target == Target::Wbs { "wbs" } else { "resources" };
            if let Some(map) = part.as_object_mut() {
                map.retain(|key, _| key == "activities" || (target == Target::Wbs && key == "wbs"));
            }
            for activity in part["activities"].as_array_mut().into_iter().flatten() {
                if let Some(map) = activity.as_object_mut() {
                    map.retain(|key, _| key == kept);
                }
            }
        }
        ("resource_directory", Target::Resource) => {
            for resource in part.as_array_mut().into_iter().flatten() {
                if let Some(map) = resource.as_object_mut() {
                    map.retain(|key, _| key == "id" || key == "parent_id");
                }
            }
        }
        _ => {}
    }
}

/// Rename the keys of a map.
fn rekey(map: &mut Value, renames: &Renames) {
    let Some(map) = map.as_object_mut() else { return };
    let moved: Vec<(String, Value)> = renames.iter().filter_map(|(old, new)| Some((new.clone(), map.remove(old)?))).collect();
    map.extend(moved);
}

/// Carry every reference to a renamed value this module recognises, anywhere in `value`.
fn carry(value: &mut Value, target: Target, renames: &Renames) {
    match value {
        Value::Object(map) => {
            carry_object(map, target, renames);
            for child in map.values_mut() {
                carry(child, target, renames);
            }
        }
        Value::Array(rows) => {
            for row in rows {
                carry(row, target, renames);
            }
        }
        Value::String(text) => {
            if let Some(new) = prefixed(text, target, renames) {
                *text = new;
            }
        }
        _ => {}
    }
}

/// The new form of a key such as "wbs:<code>" (responsible managers) or "resource:<id>", when it names a renamed value.
fn prefixed(text: &str, target: Target, renames: &Renames) -> Option<String> {
    let old = text.strip_prefix(target.subject())?.strip_prefix(':')?;
    Some(format!("{}:{}", target.subject(), renames.get(old)?))
}

fn carry_object(map: &mut Map<String, Value>, target: Target, renames: &Renames) {
    let renamed = |v: &mut Value| {
        if let Some(new) = v.as_str().and_then(|text| renames.get(text)) {
            *v = Value::String(new.clone());
        }
    };
    let keys: Vec<(String, String)> = map.keys().filter_map(|key| Some((key.clone(), prefixed(key, target, renames)?))).collect();
    let moved: Vec<(String, Value)> = keys.into_iter().filter_map(|(old, new)| Some((new, map.remove(&old)?))).collect();
    map.extend(moved);
    for (key, v) in map.iter_mut() {
        if target.names(key) {
            // "wbs:<code>" as a value under such a key is `carry`'s.
            renamed(v);
        } else if target.lists(key) {
            for item in v.as_array_mut().into_iter().flatten() {
                renamed(item);
            }
        }
    }
    let subject = target.subject();
    // A tagged reference: a finance scope {"kind": "wbs", "id":...}.
    if map.get("kind").and_then(Value::as_str) == Some(subject)
        && let Some(v) = map.get_mut("id")
    {
        renamed(v);
    }
    // A code or field value {"subject": "wbs" | "resource", "subject_id":...}; an assignment's is
    // "<activity ID>/<resource ID>".
    match map.get("subject").and_then(Value::as_str) {
        Some(s) if s == subject => {
            if let Some(v) = map.get_mut("subject_id") {
                renamed(v);
            }
        }
        Some("assignment") if target == Target::Resource => {
            if let Some(Value::String(key)) = map.get_mut("subject_id")
                && let Some((activity, resource)) = key.rsplit_once('/')
                && let Some(new) = renames.get(resource)
            {
                *key = format!("{activity}/{new}");
            }
        }
        _ => {}
    }
}

/// The first value (or map key) that `gone` names, and the path to it, if any.
fn find(value: &Value, gone: &dyn Fn(&str) -> bool, path: &mut Vec<String>) -> Option<(String, String)> {
    match value {
        Value::String(text) if gone(text) => Some((text.clone(), path.join(" \u{203a} "))),
        Value::Object(map) => map.iter().find_map(|(key, child)| {
            path.push(key.clone());
            let found = if gone(key) { Some((key.clone(), path.join(" \u{203a} "))) } else { find(child, gone, path) };
            path.pop();
            found
        }),
        Value::Array(rows) => rows.iter().enumerate().find_map(|(i, child)| {
            path.push(i.to_string());
            let found = find(child, gone, path);
            path.pop();
            found
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_carry_renames_keyed_fields_tagged_references_and_prefixed_keys_only() {
        let mut v = json!({
            "a": {"wbs": "B", "wbs_ids": ["B", "C"], "name": "B"},
            "scope": {"kind": "wbs", "id": "B"},
            "value": {"subject": "wbs", "subject_id": "B"},
            "managers": {"wbs:B": "OBS1", "project": "OBS2"},
            "other": {"kind": "resource", "id": "B"},
        });
        let renames = |old: &str, new: &str| Renames::from([(old.to_owned(), new.to_owned())]);
        carry(&mut v, Target::Wbs, &renames("B", "B2"));
        assert_eq!(v, json!({
            "a": {"wbs": "B2", "wbs_ids": ["B2", "C"], "name": "B"},
            "scope": {"kind": "wbs", "id": "B2"},
            "value": {"subject": "wbs", "subject_id": "B2"},
            "managers": {"wbs:B2": "OBS1", "project": "OBS2"},
            "other": {"kind": "resource", "id": "B"},
        }));
        let mut r = json!({"rows": [{"resource_id": "CR", "owner_resource_id": "CR", "curve_spread_resource_ids": ["CR"]},
            {"subject": "assignment", "subject_id": "A1/CR"}, {"subject": "resource", "subject_id": "CR"}]});
        carry(&mut r, Target::Resource, &renames("CR", "CR2"));
        assert_eq!(r, json!({"rows": [{"resource_id": "CR2", "owner_resource_id": "CR2", "curve_spread_resource_ids": ["CR2"]},
            {"subject": "assignment", "subject_id": "A1/CR2"}, {"subject": "resource", "subject_id": "CR2"}]}));
        assert_eq!(find(&json!({"x": [{"y": "CR"}]}), &|text| text == "CR", &mut vec!["root".into()]), Some(("CR".into(), "root \u{203a} x \u{203a} 0 \u{203a} y".into())));
        // Several at once: P becomes P.1 while its element P.1 becomes P.1.1.
        let mut w = json!([{"wbs": "P"}, {"wbs": "P.1"}, {"wbs:P": 1, "wbs:P.1": 2}]);
        carry(&mut w, Target::Wbs, &Renames::from([("P".into(), "P.1".into()), ("P.1".into(), "P.1.1".into())]));
        assert_eq!(w, json!([{"wbs": "P.1"}, {"wbs": "P.1.1"}, {"wbs:P.1": 1, "wbs:P.1.1": 2}]));
    }
}
