//! Families of an imported project that are typed from its retained file.
//!
//! A family is read at view time (`resource_copy::view_document` shows it without touching the project) and is typed into
//! the document by the first edit that needs it (`adopt`). The XER export then compares the typed records with the file's
//! own typing and writes only what the edit changed (`sam_exchange::source_typed`).
//!
//! HOW TO ADD A FAMILY (one module, two registration lines):
//! 1. Write `crates/commands/src/adopt/<family>.rs` with `pub const FAMILY: Family = Family { name, held, type_from_file }`.
//!    `held(doc)`: the document already holds its own typed records of the family (so the file is not typed again).
//!    `type_from_file(doc)`: read the retained file (`doc.source_xer`) and return the patch that sets the family's records
//!    into any `ProjectDocument` clone (the view applies it to a copy, an edit to the document); None when the file holds
//!    none or they cannot be typed. Keep what SAM cannot type in the retained source only.
//! 2. Register it in `FAMILIES` below (one line), and in `crates/exchange/src/source_typed.rs`: the family's `held` check in
//!    `holds_typed` and its XER tables in `FAMILY_TABLES` (a table SAM may also change row by row goes in `TYPED_TABLES`).
//! 3. Make the domain validation of the family accept the typed records on a source (drop the "cannot be combined with
//!    retained source" refusal), and make the command's read use `resource_copy::view_document(doc)`.
//! 4. Add the command variants whose edit needs the file typed first to `adopts_families` below (`execute_inner` in `lib.rs` calls it).
use sam_domain::workspace::ProjectDocument;
use std::sync::Arc;

mod activity_codes;
mod notes_steps_fields;
mod structure_codes;
pub(crate) mod subject_udfs;
mod accounts;
mod expenses;
mod issues;
mod risks;
mod thresholds;

/// Sets one family's typed records into a document.
pub type Patch = Arc<dyn Fn(&mut ProjectDocument) + Send + Sync>;

pub struct Family {
    pub name: &'static str,
    pub held: fn(&ProjectDocument) -> bool,
    pub type_from_file: fn(&ProjectDocument) -> Option<Patch>,
}

/// Every family typed from the file. One line per family.
pub const FAMILIES: &[Family] = &[
    notes_steps_fields::FAMILY,
    activity_codes::FAMILY,
    structure_codes::FAMILY,
    subject_udfs::FAMILY,
    accounts::FAMILY,
    expenses::FAMILY,
    issues::FAMILY,
    risks::FAMILY,
    thresholds::FAMILY,
];

/// An imported project (not a Microsoft Project / XML projection).
pub fn eligible(doc: &ProjectDocument) -> bool {
    doc.source_xer.is_some() && doc.has_compat_source() && !sam_exchange::msp_xml::is_xml_origin(doc)
}

/// The document holds its own typed records of some family.
pub fn any_held(doc: &ProjectDocument) -> bool {
    eligible(doc) && (adopted(doc) || FAMILIES.iter().any(|f| (f.held)(doc)))
}

/// The file's families have been typed into this document, even when every family is empty now (the record of it is
/// `adopted_families`): an emptied family is never typed from the file again.
pub fn adopted(doc: &ProjectDocument) -> bool {
    !doc.adopted_families.is_empty()
}

/// Each family is read from the working copy (`source_xer`), which names the project by its present ID; asked for the ID of the
/// original file it answered nothing, and a copy or a renamed project showed none of its notes, codes, costs or risks.
///
/// The patches of the families the file holds, while the document holds none of its own (adoption types every family at
/// once, so a project that holds records of one family has been adopted; a family emptied since is not typed again). The
/// reading of the file is kept for the projects worked on last, as it is asked for by every command of an imported project.
pub fn patches(doc: &ProjectDocument) -> Vec<Patch> {
    static READ: sam_domain::recent::Recent<Vec<Patch>> = sam_domain::recent::Recent::new();
    if !eligible(doc) || adopted(doc) || FAMILIES.iter().any(|f| (f.held)(doc)) {
        return Vec::new();
    }
    let Some(source) = doc.source_xer.as_ref() else { return Vec::new() };
    let shape = (
        doc.input.activities.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), &doc.activity_source_codes,
        doc.input.wbs.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), &doc.wbs_source_codes, &doc.source_project_ids,
);
    let project = doc.input.project.id.as_str();
    let key = format!("{}|{}", source.sha256, serde_json::to_vec(&shape).map(|b| sam_domain::sha256(&b)).unwrap_or_default());
    READ.get(project, &key).unwrap_or_else(|| {
        let patches: Vec<Patch> = FAMILIES.iter().filter_map(|f| (f.type_from_file)(doc)).collect();
        READ.put(project, key, source.bytes.len(), patches.clone());
        patches
    })
}

/// Types every family the file holds into the document. Returns whether anything was typed.
pub fn adopt(doc: &mut ProjectDocument) -> bool {
    let patches = patches(doc);
    for patch in &patches {
        patch(doc);
    }
    if !patches.is_empty() {
        // Typed once: the registry's families are recorded as typed, whatever they hold from now on.
        doc.adopted_families = FAMILIES.iter().map(|f| f.name.to_owned()).collect();
    }
    !patches.is_empty()
}

/// The document with the families the file holds typed into it (the document itself when it holds its own, or the file
/// types none): a read that must show an imported project's costs, risks, issues and thresholds works on this. Resources
/// are not typed here, so the schedule input is the document's own.
pub fn typed_view(doc: &ProjectDocument) -> std::borrow::Cow<'_, ProjectDocument> {
    if patches(doc).is_empty() {
        return std::borrow::Cow::Borrowed(doc);
    }
    let mut typed = doc.clone();
    adopt(&mut typed);
    std::borrow::Cow::Owned(typed)
}

/// The commands whose edit works on a typed family, so the file is typed first (one test per family; add its commands here).
/// Matched by the command's name, so a new command of a family is covered by its name.
pub fn adopts_families(command: &crate::Command) -> bool {
    let debug = format!("{command:?}");
    let name = debug.split([' ', '{', '(']).next().unwrap_or_default();
    (name.contains("Note") && !name.contains("Resource")) || name.contains("Step") || (name.contains("Field") && name.contains("Activity")) || name.contains("ActivityCode") || name == "EditStructureCodes" || name == "EditSubjectUdfs"
        || matches!(
            name,
            "SaveExpense" | "RemoveExpense" | "SaveExpenseCategory" | "RemoveExpenseCategory" | "SaveCostAccount" | "RemoveCostAccount"
                | "ReplaceCostAccount" | "SaveRisk" | "RemoveRisk" | "SaveRiskMatrix" | "SaveIssue" | "RemoveIssue" | "SaveThreshold"
                | "RemoveThreshold" | "UndoThresholds" | "ApplyThresholdCheck" | "SetResourceCostAccount"
)
}

/// The resources a code or field edit names (a Resource subject of a code assignment or a field value), typed from the file
/// before the edit: resources are enterprise data, so a resource the edit names but the project does not use is
/// still the file's own row. Roles are typed with the assignments that use them.
pub fn adopt_named_resources(doc: &mut ProjectDocument, command: &crate::Command) {
    use crate::{structure_codes as codes, subject_udf as udf};
    let mut named: Vec<String> = Vec::new();
    match command {
        crate::Command::EditStructureCodes { changes } => {
            for change in changes {
                match change {
                    codes::Change::AssignCode { subject, subject_id, .. } | codes::Change::ClearCode { subject, subject_id, .. } | codes::Change::ApplyCodeDefaults { subject, subject_id }
                        if *subject == sam_domain::structure_codes::Subject::Resource => named.push(subject_id.clone()),
                    _ => {}
                }
            }
        }
        crate::Command::EditSubjectUdfs { changes, .. } => {
            for change in changes {
                match change {
                    udf::Change::SetValue { subject, subject_id, .. } | udf::Change::ClearValue { subject, subject_id, .. } | udf::Change::ApplyDefault { subject, subject_id, .. }
                        if *subject == sam_domain::subject_udf::Subject::Resource => named.push(subject_id.clone()),
                    _ => {}
                }
            }
        }
        _ => return,
    }
    named.sort();
    named.dedup();
    if named.is_empty() {
        // The project's own resources and roles are typed so a code or field of one of them has its row.
        crate::resource_copy::adopt_resources(doc, None).ok();
    }
    for id in &named {
        crate::resource_copy::adopt_resources(doc, Some(id)).ok();
    }
}

/// Whether a code assignment or field value belongs to something typed after the families (a resource, a role, an
/// assignment) and, when `only` names a resource, to that resource.
fn depends_on_resources(is_resource: bool, is_role_or_assignment: bool, id: &str, only: Option<&str>) -> bool {
    match only {
        Some(resource) => is_resource && id == resource,
        None => is_resource || is_role_or_assignment,
    }
}

/// The resources, roles and assignments of the file are typed after the families (a note, step or detail edit types the
/// families alone): the family records that attach to them (resource, role and assignment code values; resource and
/// assignment field values) are typed now, only for the resources and assignments just typed (`only`: one resource), so a
/// value the user cleared earlier is not brought back.
pub fn attach_resource_records(doc: &mut ProjectDocument, only: Option<&str>) {
    use sam_domain::{structure_codes as sc, subject_udf as su};
    if !eligible(doc) || !adopted(doc) {
        return;
    }
    let mut fresh = doc.clone();
    fresh.structure_codes.clear();
    fresh.subject_udfs.clear();
    for name in ["project, resource and role codes", "project, WBS and resource fields"] {
        if let Some(patch) = FAMILIES.iter().find(|f| f.name == name).and_then(|f| (f.type_from_file)(&fresh)) {
            patch(&mut fresh);
        }
    }
    if let (Ok(mut mine), Ok(theirs)) = (sc::Codes::read(doc), sc::Codes::read(&fresh)) {
        let mut changed = false;
        for a in &theirs.assignments {
            let relevant = depends_on_resources(a.subject == sc::Subject::Resource, matches!(a.subject, sc::Subject::Role | sc::Subject::Assignment), &a.subject_id, only);
            if !relevant || !sc::subject_exists(doc, a.subject, &a.subject_id)
                || mine.assignments.iter().any(|m| m.subject == a.subject && m.subject_id == a.subject_id && m.code_id == a.code_id)
                || !mine.code_type(a.subject, &a.code_id).is_some_and(|t| t.values.iter().any(|v| v.id == a.value_id))
            {
                continue;
            }
            mine.assignments.push(a.clone());
            changed = true;
        }
        if changed && sc::validate_codes(doc, &mine).is_ok() {
            if let Ok(rows) = mine.records() {
                doc.structure_codes = rows;
            }
        }
    }
    if let (Ok(mut mine), Ok(theirs)) = (su::Fields::read(doc), su::Fields::read(&fresh)) {
        let mut changed = false;
        for v in &theirs.values {
            let relevant = depends_on_resources(v.subject == su::Subject::Resource, v.subject == su::Subject::Assignment, &v.subject_id, only);
            let exists = match v.subject {
                su::Subject::Resource => doc.resource_directory.iter().any(|r| r.id == v.subject_id),
                su::Subject::Assignment => sam_domain::assignment_codes::exists(doc, &v.subject_id),
                _ => false,
            };
            if !relevant || !exists
                || mine.values.iter().any(|m| m.subject == v.subject && m.subject_id == v.subject_id && m.field_id == v.field_id)
                || !mine.definitions.iter().any(|d| d.subject == v.subject && d.id == v.field_id)
            {
                continue;
            }
            mine.values.push(v.clone());
            changed = true;
        }
        if changed && su::validate_fields(doc, &mine).is_ok() {
            if let Ok(rows) = mine.records() {
                doc.subject_udfs = rows;
            }
        }
    }
}

/// The typing of the file the export compares the document with holds only what the document can hold: a code value or
/// field value of a resource, role or assignment the document does not have is left out.
pub fn keep_what_document_can_hold(typed: &mut ProjectDocument, current: &ProjectDocument) {
    use sam_domain::{structure_codes as sc, subject_udf as su};
    if let Ok(mut codes) = sc::Codes::read(typed) {
        let before = codes.assignments.len();
        codes.assignments.retain(|a| a.subject == sc::Subject::Project || sc::subject_exists(current, a.subject, &a.subject_id));
        if codes.assignments.len() != before {
            if let Ok(rows) = codes.records() {
                typed.structure_codes = rows;
            }
        }
    }
    if let Ok(mut fields) = su::Fields::read(typed) {
        let before = fields.values.len();
        fields.values.retain(|v| match v.subject {
            su::Subject::Resource => current.resource_directory.iter().any(|r| r.id == v.subject_id),
            su::Subject::Assignment => sam_domain::assignment_codes::exists(current, &v.subject_id),
            _ => true,
        });
        if fields.values.len() != before {
            if let Ok(rows) = fields.records() {
                typed.subject_udfs = rows;
            }
        }
    }
}
