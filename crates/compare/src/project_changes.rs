//! Stored-input changes, not calculation comparison or delay analysis.
use sam_domain::{
    sha256,
    workspace::{MAX_PROJECT_DATA_BYTES, MAX_PROJECT_DATA_MIB, MAX_PROJECT_JSON_BYTES, MAX_XER_SOURCE_BYTES, ProjectDocument},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Same bound as native project import. No schedule calculation is needed.
pub const MAX_DOCUMENT_BYTES: usize = MAX_PROJECT_JSON_BYTES;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    Unchanged,
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
}

/// Components are separate strings: punctuation in IDs cannot create collisions.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct EntityKey {
    pub kind: String,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DocumentChange {
    pub entity: EntityKey,
    /// Absent for a whole entity addition/removal; otherwise its exact field name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub kind: ChangeKind,
    /// Missing means absent; a present JSON null remains explicitly null.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DocumentIdentity {
    pub project_id: String,
    pub name: String,
    pub case_id: String,
    pub origin: String,
    /// SHA-256 of serde_json::to_vec(ProjectDocument), not of an input file.
    /// Vector order is retained here even when entity matching ignores row order.
    pub representation_sha256: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ChangeCounts {
    pub added_entities: usize,
    pub removed_entities: usize,
    pub modified_fields: usize,
    pub changed_entities: usize,
    pub total_changes: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProjectChangeReport {
    pub schema_version: u32,
    pub report_kind: &'static str,
    pub status: ChangeStatus,
    pub before: DocumentIdentity,
    pub after: DocumentIdentity,
    pub counts: ChangeCounts,
    pub changes: Vec<DocumentChange>,
    #[serde(rename = "source_parity_verified")]
    pub compat_parity_verified: bool,
    pub delay_causation_assessed: bool,
    pub notes: Vec<&'static str>,
}

/// Decode native document JSON without silently overwriting duplicate object keys,
/// including keys inside arbitrary constraints/resources/exception payloads.
/// This checks syntax and indexing integrity, not scheduling support. Call the
/// command layer's validate as well when importing a usable workspace document.
pub fn parse_document(bytes: &[u8]) -> Result<ProjectDocument, String> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(format!("Project exceeds the {MAX_DOCUMENT_BYTES}-byte JSON limit"));
    }
    let doc: ProjectDocument = sam_domain::strict_json::parse_bounded(bytes, MAX_DOCUMENT_BYTES)
.map_err(|e| format!("Project JSON: {e}"))?;
    if bytes.len().saturating_sub(doc.xer_payload_allowance()) > MAX_PROJECT_DATA_BYTES {
        return Err(format!("Project data exceeds the {MAX_PROJECT_DATA_MIB} MiB document limit"));
    }
    check_index_integrity(&doc)?;
    Ok(doc)
}

fn check_index_integrity(doc: &ProjectDocument) -> Result<(), String> {
    sam_domain::expenses::validate(doc)?;
    sam_domain::activity_steps::validate_document(doc)?;
    sam_domain::activity_codes::validate_document(doc)?;
    sam_domain::activity_udf::validate_document(doc)?;
    sam_domain::subject_udf::validate_document(doc)?;
    sam_domain::activity_notebook::validate_document(doc)?;
    if doc.schema_version != 1 {
        return Err("Unsupported SAM project format version".into());
    }
    if doc.input.project.id.trim().is_empty() {
        return Err("Empty project ID".into());
    }
    let mut resources = BTreeSet::new();
    for r in &doc.resource_directory {
        if r.id.trim().is_empty() || !resources.insert(&r.id) {
            return Err("Empty or duplicate Resource ID".into());
        }
    }
    let mut activities = BTreeSet::new();
    for a in &doc.input.activities {
        if a.id.trim().is_empty() || !activities.insert(a.id.as_str()) {
            return Err("Empty or duplicate Activity ID".into());
        }
    }
    let mut calendars = BTreeSet::new();
    for c in doc.input.calendars() {
        if c.id.trim().is_empty() || !calendars.insert(c.id.as_str()) {
            return Err("Empty or duplicate Calendar ID".into());
        }
    }
    if doc
.input
.activities
.iter()
.any(|a| !calendars.contains(a.calendar.as_str()))
    {
        return Err("Activity references an absent Calendar ID".into());
    }
    let mut wbs = BTreeSet::new();
    for w in &doc.input.wbs {
        if w.id.trim().is_empty() || !wbs.insert(w.id.as_str()) {
            return Err("Empty or duplicate WBS ID".into());
        }
    }
    if activities != doc.activity_names.keys().map(String::as_str).collect()
        || wbs != doc.wbs_names.keys().map(String::as_str).collect()
    {
        return Err(
            "Every activity/WBS must have one matching name; unknown names cannot be discarded"
.into(),
);
    }
    let mut edges = BTreeSet::new();
    for r in &doc.input.relationships {
        if !activities.contains(r.predecessor.as_str())
            || !activities.contains(r.successor.as_str())
        {
            return Err("Relationship references an absent Activity ID".into());
        }
        // Two activities may be linked by more than one type (a start-to-start and a finish-to-finish between the same pair,
        // common in real schedules: Window Analysis's real-series check stopped on them); the same type twice is a duplicate.
        if !edges.insert((&r.predecessor, &r.successor, &r.relationship_type)) {
            return Err("Duplicate relationship: the same type twice between the same two activities".into());
        }
    }
    for (id, source) in &doc.activity_source_codes {
        if !activities.contains(id.as_str()) || source.trim().is_empty() || doc.source_xer.is_none()
        {
            return Err("Activity source provenance requires a present activity, original code and source archive".into());
        }
    }
    for source in sam_domain::workspace_sources::attachments(doc).into_iter().flatten() {
        if source.bytes.len() > MAX_XER_SOURCE_BYTES || sha256(&source.bytes) != source.sha256 {
            return Err("Attached source schedule failed its size/checksum check".into());
        }
        if !matches!(source.encoding.as_str(), "utf8" | "windows1252") {
            return Err("Source encoding must be utf8 or windows1252".into());
        }
    }
    Ok(())
}

fn value<T: Serialize>(v: &T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn entities(doc: &ProjectDocument) -> Result<BTreeMap<EntityKey, Value>, String> {
    let mut rows = BTreeMap::new();
    let mut insert = |kind: &str, ids: Vec<String>, row: Value| {
        rows.insert(
            EntityKey {
                kind: kind.into(),
                ids,
            },
            row,
);
    };
    insert(
        "document",
        vec![],
        json!({"schema_version":doc.schema_version,"name":doc.name,"case_id":doc.input.case_id,"origin":doc.input.origin}),
);
    insert("project", vec![], value(&doc.input.project)?);
    // Opaque row order and payload are significant; never silently omit new inputs.
    if !doc.cost_accounts.is_empty() {
        insert(
            "cost_accounts",
            vec![],
            json!({"records":doc.cost_accounts}),
);
    }
    if !doc.activity_udf_definitions.is_empty() {
        insert("activity_udf_definitions", vec![], json!({"records":doc.activity_udf_definitions}));
    }
    if !doc.activity_udf_values.is_empty() {
        insert("activity_udf_values", vec![], json!({"records":doc.activity_udf_values}));
    }
    if !doc.subject_udfs.is_empty() {
        insert("subject_udfs", vec![], json!({"records":doc.subject_udfs}));
    }
    if !doc.activity_code_assignments.is_empty() {
        insert("activity_code_assignments", vec![], json!({"records":doc.activity_code_assignments}));
    }
    if !doc.activity_code_directory.is_empty() {
        insert("activity_code_directory", vec![], json!({"records":doc.activity_code_directory}));
    }
    if !doc.expense_categories.is_empty() {
        insert(
            "expense_categories",
            vec![],
            json!({"records":doc.expense_categories}),
);
    }
    if !doc.activity_expenses.is_empty() {
        insert(
            "activity_expenses",
            vec![],
            json!({"records":doc.activity_expenses}),
);
    }
    if !doc.activity_steps.is_empty() {
        insert(
            "activity_steps",
            vec![],
            json!({"records":doc.activity_steps}),
);
    }
    if !doc.activity_notes.is_empty() {
        insert("activity_notes", vec![], json!({"records":doc.activity_notes}));
    }
    if !doc.project_issues.is_empty() {
        insert("project_issues", vec![], json!({"records":doc.project_issues}));
    }
    insert("settings", vec![], value(&doc.settings)?);
    insert("calendar", vec![], value(&doc.input.calendar)?);
    // Preserve legacy primary key; additions keyed independently by immutable ID.
    for c in &doc.input.additional_calendars {
        insert("additional_calendar", vec![c.id.clone()], value(c)?);
    }
    let project = &doc.input.project.id;
    for resource in &doc.resource_directory {
        insert(
            "resource",
            vec![project.clone(), resource.id.clone()],
            value(resource)?,
);
    }
    for w in &doc.input.wbs {
        let mut row = value(w)?;
        row["name"] = value(&doc.wbs_names[&w.id])?;
        // UI-02: present only when the element has one, so comparisons of projects without categories are unchanged.
        if let Some(category) = doc.wbs_categories.get(&w.id) {
            row["wbs_category"] = value(category)?;
        }
        if let Some(details) = doc.wbs_details.as_ref().and_then(|m| m.get(&w.id)) {
            row["wbs_details"] = value(details)?;
        }
        insert("wbs", vec![project.clone(), w.id.clone()], row);
    }
    for a in &doc.input.activities {
        let mut row = value(a)?;
        row["name"] = value(&doc.activity_names[&a.id])?;
        insert("activity", vec![project.clone(), a.id.clone()], row);
    }
    // A pair linked once is keyed by its two activities (a change of its type is a field change); a pair linked by several
    // types keys each by its type as well, after the two activities.
    let mut links: std::collections::BTreeMap<(&str, &str), usize> = std::collections::BTreeMap::new();
    for r in &doc.input.relationships {
        *links.entry((r.predecessor.as_str(), r.successor.as_str())).or_default() += 1;
    }
    for r in &doc.input.relationships {
        let mut ids = vec![project.clone(), r.predecessor.clone(), r.successor.clone()];
        if links[&(r.predecessor.as_str(), r.successor.as_str())] > 1 {
            ids.push(r.relationship_type.clone());
        }
        insert("relationship", ids, value(r)?);
    }
    // Provenance does not establish cross-snapshot entity identity.
    for (id, code) in &doc.activity_source_codes {
        insert(
            "activity_provenance",
            vec![project.clone(), id.clone()],
            json!({"original_source_code":code}),
);
    }
    if let Some(source) = &doc.source_xer {
        insert(
            "source_xer",
            vec![],
            json!({"encoding":source.encoding,"sha256":source.sha256,"byte_count":source.bytes.len()}),
);
    }
    Ok(rows)
}

fn identity(doc: &ProjectDocument) -> Result<DocumentIdentity, String> {
    Ok(DocumentIdentity {
        project_id: doc.input.project.id.clone(),
        name: doc.name.clone(),
        case_id: doc.input.case_id.clone(),
        origin: doc.input.origin.clone(),
        representation_sha256: sha256(&serde_json::to_vec(doc).map_err(|e| e.to_string())?),
    })
}

/// Pure deterministic comparison, with exact project-scoped identity matching.
/// All stored fields are included. Collection row order is ignored for activities,
/// WBS and relationships; opaque arrays and calendar values retain their order.
/// Does not mutate inputs, access storage, calculate dates, or infer renames.
pub fn compare_documents(
    before: &ProjectDocument,
    after: &ProjectDocument,
) -> Result<ProjectChangeReport, String> {
    check_index_integrity(before).map_err(|e| format!("Before: {e}"))?;
    check_index_integrity(after).map_err(|e| format!("After: {e}"))?;
    let left = entities(before)?;
    let right = entities(after)?;
    let mut changes = vec![];
    for key in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
        match (left.get(key), right.get(key)) {
            (Some(l), Some(r)) => {
                let l = l
.as_object()
.ok_or("Internal comparison row must be an object")?;
                let r = r
.as_object()
.ok_or("Internal comparison row must be an object")?;
                for field in l.keys().chain(r.keys()).collect::<BTreeSet<_>>() {
                    if l.get(field) != r.get(field) {
                        changes.push(DocumentChange {
                            entity: key.clone(),
                            field: Some(field.clone()),
                            kind: ChangeKind::Modified,
                            before: l.get(field).cloned(),
                            after: r.get(field).cloned(),
                        });
                    }
                }
            }
            (Some(l), None) => changes.push(DocumentChange {
                entity: key.clone(),
                field: None,
                kind: ChangeKind::Removed,
                before: Some(l.clone()),
                after: None,
            }),
            (None, Some(r)) => changes.push(DocumentChange {
                entity: key.clone(),
                field: None,
                kind: ChangeKind::Added,
                before: None,
                after: Some(r.clone()),
            }),
            (None, None) => unreachable!(),
        }
    }
    let mut counts = ChangeCounts {
        total_changes: changes.len(),
        changed_entities: changes
.iter()
.map(|c| &c.entity)
.collect::<BTreeSet<_>>()
.len(),
..ChangeCounts::default()
    };
    for change in &changes {
        match change.kind {
            ChangeKind::Added => counts.added_entities += 1,
            ChangeKind::Removed => counts.removed_entities += 1,
            ChangeKind::Modified => counts.modified_fields += 1,
        }
    }
    Ok(ProjectChangeReport {
        schema_version: 1,
        report_kind: "project_input_changes",
        status: if changes.is_empty() {
            ChangeStatus::Unchanged
        } else {
            ChangeStatus::Changed
        },
        before: identity(before)?,
        after: identity(after)?,
        counts,
        changes,
        compat_parity_verified: false,
        delay_causation_assessed: false,
        notes: vec![
            "Stored input differences only. No calculated-result comparison, delay causation or responsibility assessment.",
            "Activities, WBS and relationships match only by exact project-scoped IDs. Changed Activity IDs are removals/additions; provenance is not proof of a rename or continuing identity.",
            "Collection row order is ignored for activities, WBS and relationships. Opaque constraints, resources and calendar exceptions retain all JSON values and array order; no scheduling meaning is inferred.",
            "Source archives are compared by verified SHA-256, encoding and byte count; original bytes are not included. A source change may include formatting or unsupported records.",
            "Representation hashes identify serialized ProjectDocument values, not original input files, and can differ when only collection row order changes. No changes are truncated.",
        ],
    })
}
