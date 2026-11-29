//! Activity code types, values and assignments of the project (ACTVTYPE / ACTVCODE / TASKACTV).
//!
//! Typed: the project's own code types (AS_Project) and the file's Global (AS_Global) and EPS (AS_EPS) code types, with
//! their values, value hierarchy, colors and the activities' assignments of those values. A Global or EPS type
//! is typed as the project's copy of that enterprise type (`ActivityCode::scope`), as a project that assigned it holds
//! it; the XER export writes it back as AS_Global / AS_EPS. A type whose values SAM cannot hold (a name over the type's
//! length, a repeated name) and the assignments of such a type stay in the retained source only: the export never
//! rewrites a row it did not project.
use super::{Family, Patch};
use sam_domain::activity_codes::{ActivityCode, AssignmentKind, CodeAssignment, CodeKind, CodeValue};
use sam_domain::global_dictionaries::CodeScope;
use sam_domain::workspace::ProjectDocument;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "activity codes", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.activity_code_directory.is_empty() || !doc.activity_code_assignments.is_empty()
}

/// The standard `RRGGBB` color cell as SAM's `#RRGGBB`.
fn color(source: Option<&str>) -> Option<String> {
    let c = source?.trim().trim_start_matches('#').to_ascii_uppercase();
    (c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{c}"))
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    let source = doc.source_xer.as_ref()?;
    let project = doc.source_project_code().to_owned();
    let read = sam_exchange::source_activity_code_definitions::read(source, &project).ok()?;
    // Every type of the file with the scope its copy carries: the project's own, Global, or EPS (the node's number).
    let mut definitions: Vec<(&sam_exchange::source_activity_code_definitions::Definition, Option<CodeScope>)> =
        read.definitions.iter().map(|d| (d, None)).collect();
    for e in &read.global_definitions {
        definitions.push((&e.definition, Some(CodeScope::Global)));
    }
    for e in &read.eps_definitions {
        // An EPS type SAM cannot place on a node (the file names none) stays in the retained source.
        if let Some(node) = e.source_eps_node.clone() {
            definitions.push((&e.definition, Some(CodeScope::Eps { eps_id: node })));
        }
    }
    if definitions.is_empty() {
        return None;
    }
    let links = sam_exchange::source_activity_code_definitions::read_links(source, &project).ok()?;
    let mut codes: Vec<ActivityCode> = Vec::new();
    let mut typed_types: BTreeMap<String, String> = BTreeMap::new();
    let mut typed_values: BTreeMap<(String, String), String> = BTreeMap::new();
    for (definition, scope) in &definitions {
        let Some(max_length) = definition.source_short_length.as_deref().and_then(|v| v.trim().parse::<u16>().ok()) else { continue };
        let code_id = format!("AC{}", definition.source_code_type_id);
        let mut rows: Vec<&sam_exchange::source_activity_code_definitions::RetainedValue> = links.values.iter()
.filter(|v| v.source_code_type_id == definition.source_code_type_id)
.collect();
        // Siblings keep the file's sequence; a stable sort by it leaves each parent's children in order.
        rows.sort_by_key(|v| v.source_sequence.as_deref().and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or(0));
        let value_id = |source: &str| format!("V{source}");
        let known: BTreeSet<&str> = rows.iter().map(|v| v.source_value_id.as_str()).collect();
        let values: Vec<CodeValue> = rows.iter().map(|v| CodeValue {
            id: value_id(&v.source_value_id),
            name: v.short_name.clone(),
            description: v.description.clone(),
            parent_id: v.parent_source_value_id.as_deref().filter(|p| known.contains(p)).map(value_id),
            color: color(v.source_color.as_deref()),
        }).collect();
        let code = ActivityCode {
            kind: CodeKind::Local, id: code_id.clone(), name: definition.name.clone(), max_length, values,
            secure: definition_secure(&read, definition), scope: scope.clone(),
        };
        // A type SAM cannot hold as it is (checked against the types already typed) is left in the source.
        let mut trial = codes.clone();
        trial.push(code.clone());
        if sam_domain::activity_codes::validate_rows(&trial).is_err() {
            continue;
        }
        typed_types.insert(definition.source_code_type_id.clone(), code_id);
        for v in &rows {
            typed_values.insert((definition.source_code_type_id.clone(), v.source_value_id.clone()), value_id(&v.source_value_id));
        }
        codes.push(code);
    }
    if codes.is_empty() {
        return None;
    }
    // The file's Activity ID to the project's current one.
    let current_of: BTreeMap<&str, &str> = doc.input.activities.iter()
.map(|a| (doc.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str), a.id.as_str()))
.collect();
    let mut seen = BTreeSet::new();
    let mut assignments: Vec<CodeAssignment> = Vec::new();
    for link in &links.assignments {
        let (Some(code_id), Some(activity)) = (typed_types.get(&link.source_code_type_id), current_of.get(link.source_activity_id.as_str())) else { continue };
        let Some(value_id) = typed_values.get(&(link.source_code_type_id.clone(), link.source_value_id.clone())) else { continue };
        if seen.insert((activity.to_string(), code_id.clone())) {
            assignments.push(CodeAssignment { kind: AssignmentKind::Local, activity_id: (*activity).to_owned(), code_id: code_id.clone(), value_id: value_id.clone() });
        }
    }
    let codes: Vec<serde_json::Value> = codes.iter().filter_map(|c| serde_json::to_value(c).ok()).collect();
    let assignments: Vec<serde_json::Value> = assignments.iter().filter_map(|a| serde_json::to_value(a).ok()).collect();
    Some(Arc::new(move |doc: &mut ProjectDocument| {
        doc.activity_code_directory = codes.clone();
        doc.activity_code_assignments = assignments.clone();
    }))
}

/// SAM's secure flag for a code type: The standard `super_flag` is Y (only Global and EPS types carry it in this reader).
fn definition_secure(read: &sam_exchange::source_activity_code_definitions::ProjectActivityCodes, definition: &sam_exchange::source_activity_code_definitions::Definition) -> bool {
    read.global_definitions.iter().chain(read.eps_definitions.iter())
.any(|e| e.definition.source_code_type_id == definition.source_code_type_id && e.source_security_flag.as_deref() == Some("Y"))
}
