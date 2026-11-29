//! The project's own project and WBS user-defined fields (UDFTYPE / UDFVALUE rows of PROJECT and PROJWBS).
//!
//! name) and of resource assignments (`<activity ID>/<resource ID>`) with their values. Indicator fields and a field whose values SAM would
//! spell differently stay in the retained source only. A change of a field or value the file holds is written by the XER
//! export as the cells that differ in the file's own row.
use super::{Family, Patch};
use sam_domain::subject_udf::{Fields, Subject};
use sam_domain::workspace::ProjectDocument;
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "project, WBS and resource fields", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.subject_udfs.is_empty()
}

/// The project and WBS fields and values the file holds, as SAM spells them (before any is left out as unholdable).
pub(crate) fn file_records(doc: &ProjectDocument) -> Option<(Vec<sam_domain::subject_udf::Definition>, Vec<sam_domain::subject_udf::FieldValue>)> {
    let source = doc.source_xer.as_ref()?;
    // The file's WBS code to the project's current WBS ID.
    let current_of = |code: &str| -> Option<String> {
        let id = doc.wbs_source_codes.iter().find(|(_, source)| source.as_str() == code).map_or(code, |(current, _)| current.as_str());
        doc.input.wbs.iter().any(|w| w.id == id && w.parent.is_some()).then(|| id.to_owned())
    };
    // The file's Activity ID to the project's current one (for an assignment field's value).
    let current: std::collections::BTreeMap<&str, &str> = doc.input.activities.iter()
.map(|a| (doc.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str), a.id.as_str()))
.collect();
    let activity_of = |code: &str| -> Option<String> { current.get(code).map(|id| (*id).to_owned()) };
    sam_exchange::source_typed::subject_udfs(source, doc.source_project_code(), &doc.input.project.id, &current_of, &activity_of).ok()
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    let (definitions, values) = file_records(doc)?;
    // Fields SAM cannot hold together as the file has them (names repeated across the file's fields) stay in the file.
    // A resource field's values are checked as the patch applies: the document may not hold the resource yet.
    let mut kept = Fields::default();
    let mut resource_values: Vec<sam_domain::subject_udf::FieldValue> = Vec::new();
    for definition in definitions {
        let mut trial = Fields { definitions: kept.definitions.clone(), values: kept.values.clone(), undo: None };
        trial.definitions.push(definition.clone());
        let own = values.iter().filter(|v| v.subject == definition.subject && v.field_id == definition.id).cloned();
        if matches!(definition.subject, Subject::Resource | Subject::Assignment) {
            if sam_domain::subject_udf::validate_fields(doc, &trial).is_ok() {
                resource_values.extend(own);
                kept = trial;
            }
        } else {
            trial.values.extend(own);
            if sam_domain::subject_udf::validate_fields(doc, &trial).is_ok() {
                kept = trial;
            }
        }
    }
    if kept.definitions.is_empty() {
        return None;
    }
    let base = Fields { definitions: kept.definitions.clone(), values: kept.values.clone(), undo: None };
    let rows = base.records().ok()?;
    Some(Arc::new(move |doc: &mut ProjectDocument| {
        let held: std::collections::BTreeSet<String> = sam_domain::subject_udf::subjects(doc, Subject::Resource).into_iter().map(|(id, _)| id).collect();
        let mut fields = Fields { definitions: base.definitions.clone(), values: base.values.clone(), undo: None };
        fields.values.extend(resource_values.iter()
.filter(|v| if v.subject == Subject::Assignment { sam_domain::assignment_codes::exists(doc, &v.subject_id) } else { held.contains(&v.subject_id) })
.cloned());
        let with_resources = sam_domain::subject_udf::validate_fields(doc, &fields).ok().and_then(|_| fields.records().ok());
        doc.subject_udfs = with_resources.unwrap_or_else(|| rows.clone());
    }))
}
