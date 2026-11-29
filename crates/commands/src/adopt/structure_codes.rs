//! The project, resource and role codes of the file (PCATTYPE / PCATVAL / PROJPCAT, RCATTYPE / RCATVAL / RSRCRCAT,
//! ROLECATTYPE / ROLECATVAL / ROLERCAT).
//!
//! Typed: the file's project, resource and role code types and values, this project's project-code values and
//! the code values of the resources and roles the document holds (typed from the file, named by short name). Resources
//! and roles are enterprise data in the standard behaviour: a code value changed on one is a change of that resource's own row, and the XER
//! export writes the changed rows (RSRCRCAT / ROLERCAT) for every project file that carries the resource. Assignment codes
//! (ASGNMNTCATTYPE / ASGNMNTCATVAL / ASGNMNTACAT) are typed too, on the assignments the document holds.
use super::{Family, Patch};
use sam_domain::structure_codes::{Codes, Subject};
use sam_domain::workspace::ProjectDocument;
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "project, resource and role codes", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.structure_codes.is_empty()
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    let source = doc.source_xer.as_ref()?;
    let (types, assignments, links) = sam_exchange::source_typed::structure_codes(source, doc.source_project_code(), &doc.input.project.id).ok()?;
    if types.is_empty() {
        return None;
    }
    // What SAM cannot hold as the file has it stays in the file. The dictionaries and the project's own assignments are
    // checked now; a resource or role assignment is kept when the document holds that resource or role as the patch applies.
    // The assignment code values: the file's activity code to the project's current Activity ID, kept at apply time when
    // the document holds that assignment.
    let current_of: std::collections::BTreeMap<&str, &str> = doc.input.activities.iter()
.map(|a| (doc.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str), a.id.as_str()))
.collect();
    let mut assignments = assignments;
    for link in &links {
        if let Some(activity) = current_of.get(link.task_code.as_str()) {
            assignments.push(sam_domain::structure_codes::Assignment {
                subject: Subject::Assignment,
                subject_id: sam_domain::assignment_codes::key(activity, &link.resource),
                code_id: link.code_id.clone(),
                value_id: link.value_id.clone(),
            });
        }
    }
    let own: Vec<_> = assignments.iter().filter(|a| a.subject == Subject::Project).cloned().collect();
    let all = Codes { types: types.clone(), assignments: own.clone(), undo: None };
    let (types, assignments) = if sam_domain::structure_codes::validate_codes(doc, &all).is_ok() {
        (types, assignments)
    } else {
        // Too many values or a name SAM cannot take beside the others: keep the project codes alone, as before.
        let project_types: Vec<_> = types.into_iter().filter(|t| t.subject == Subject::Project).collect();
        if project_types.is_empty() {
            return None;
        }
        let only = Codes { types: project_types.clone(), assignments: own.clone(), undo: None };
        sam_domain::structure_codes::validate_codes(doc, &only).ok()?;
        (project_types, own)
    };
    Some(Arc::new(move |doc: &mut ProjectDocument| {
        let kept: Vec<_> = assignments.iter()
.filter(|a| a.subject == Subject::Project || sam_domain::structure_codes::subject_exists(doc, a.subject, &a.subject_id))
.cloned()
.collect();
        let codes = Codes { types: types.clone(), assignments: kept, undo: None };
        if let Ok(rows) = codes.records() {
            doc.structure_codes = rows;
        }
    }))
}
