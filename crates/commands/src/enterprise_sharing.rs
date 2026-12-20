//! "enterprise data edited in one imported project changes it in every project of the workspace that holds the same
//! object, as in the standard single database").
//!
//! The standard behaviour keeps resources, roles, project / resource / role code types and values, Global and EPS activity code types and
//! values and field types once in its database. SAM types each imported project's copy from its own retained file
//! (`crate::adopt`), so before this an edit in one project silently diverged from the others. Now a Commit that changes
//! such an object in one project makes the same change in every other project of the workspace that holds it:
//!
//! - Identity: each object's identity is read from the project's retained file (`sam_exchange::enterprise_identity`:
//!   source database + object number, falling back to the short name). Two copies are one object when
//!   `Identity::same` says so.
//! - What changes: the committed document against its stored head, the stored head typed as the edit typed it (`typed`),
//!   compared record by record (`Delta`): code types and values, the codes of resources and roles, field types, the
//!   field values of resources, and Global / EPS activity code types and values. Project-local records (an activity's or
//!   the project's own code or field value) are not shared.
//! - Followers (`Plan::follow`): every other project whose file holds the object gets the same change, made through the
//!   same commands an edit there would run (`EditStructureCodes`, `EditSubjectUdfs`, `SaveActivityCodeDirectoryEntry`,
//!   `ClearActivityCodeValue`, `RemoveActivityCodeDefinition`) on that project typed from its own file, so its XER export
//!   writes its own changed rows with the standard columns (`sam_exchange::source_typed`, as for an edit made there).
//! - Commit: the project and every follower publish together through the existing atomic group save (SQLite
//!   `Workspace::save_project_group`, PostgreSQL `Store::save_shared`), each at the revision the Preview read; a stale
//!   revision in any of them refuses the whole Commit and nothing is written.
//! - Preview: `bind` adds every follower to a reviewed route's report and binds its revision and new state into the
//!   Preview identity; `review_lines` lists them in the desktop's Review Changes.
//!
//! Resource and role records themselves follow too (batch 2): a resource's name, General fields, parent, calendar,
//! prices and capacities, and a role's name, parent and rates, through the commands an edit there runs on the reviewed
//! resource route (`EditResource`, `SetResourceGeneral`, `SetResourceParent`, `AssignResourceCalendar`,
//! `SetResourcePrice`, `SetDatedResourcePrices`, `SetResourceCapacity`, `SetDatedResourceCapacities`,
//! `EditResourceDetails`); what an imported project's export can write back of them is `crate::resource_writeback`.
//! A follower that holds an object SAM cannot write there (a resource its assignments do not use, a role it did not
//! type, rates typed from another number of its file's rows) is listed in the Preview as not written, never silently
//! left behind.
use crate::{Command, Result, ReviewLine, Session, json, structure_codes as codes_cmd, subject_udf as udf_cmd};
use sam_domain::{
    activity_codes::{self as ac, ActivityCode, CodeValue},
    structure_codes::{self as sc, CodeType, Codes, Subject as CodeSubject},
    subject_udf::{self as su, Definition, Fields, Subject as FieldSubject},
    workspace::{LocalResource, ProjectDocument, ProjectState},
};
use sam_exchange::enterprise_identity::{self as ei, FileIdentities, Kind};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde_json::{Value, json as value};
use std::collections::{BTreeMap, BTreeSet};

/// Another project of the workspace that holds an enterprise object a Commit changes, with the same change made.
#[derive(Clone, Debug)]
pub struct Follower {
    pub project: String,
    /// The revision the change was made on. The Commit saves only while it is still the stored one.
    pub revision: i64,
    /// The project with the change made (the stored state itself when `changed` is false).
    pub state: ProjectState,
    /// False when nothing could be written there (every line says why): the Commit only checks its revision.
    pub changed: bool,
    /// What changes there, one line per object, in the Preview's words.
    pub lines: Vec<ReviewLine>,
}

/// One record of a shared object, as the committing project held it and holds it now.
#[derive(Clone, Debug)]
enum Delta {
    /// A project, resource or role code type of the file, with its values (None: removed).
    CodeType { subject: CodeSubject, id: String, before: CodeType, after: Option<CodeType> },
    /// The value of a code type a resource or role of the file carries (None: none).
    CodeAssignment { subject: CodeSubject, subject_id: String, code_id: String, after: Option<String> },
    /// A project, WBS or resource field type of the file (None: removed).
    Field { id: String, before: Definition, after: Option<Definition> },
    /// A field value of a resource of the file (None: none).
    FieldValue { resource: String, field_id: String, after: Option<String> },
    /// A Global or EPS activity code type of the file, with its values (None: removed).
    ActivityCodeType { id: String, before: ActivityCode, after: Option<ActivityCode> },
    /// A resource of the file (its name, General fields, parent, calendar, prices or capacities; resource_writeback
    /// refuses any other change on an imported project).
    Resource { id: String, before: Box<LocalResource>, after: Box<LocalResource> },
    /// A role of the file (`sam_resource_role_v1`: its name or parent).
    Role { id: String, after: Value },
    /// A role's rates (`sam_role_rates_v1`; None: removed).
    RoleRates { role_id: String, after: Option<Value> },
}

/// The enterprise changes one project's Commit makes, ready to be made in the other projects.
pub struct Plan {
    project: String,
    identities: FileIdentities,
    after_codes: Codes,
    after_fields: Fields,
    deltas: Vec<Delta>,
}

/// The enterprise records whose change can reach another project (the project's own activity code assignments cannot).
fn shared_records(doc: &ProjectDocument) -> (&[Value], &[Value], &[Value], &[Value]) {
    (&doc.structure_codes, &doc.subject_udfs, &doc.activity_code_directory, &doc.resource_details)
}

/// The two documents hold the same shareable records (codes, fields, activity codes, resources and roles).
fn same_shared(a: &ProjectDocument, b: &ProjectDocument) -> bool {
    shared_records(a) == shared_records(b) && same_value(&a.resource_directory, &b.resource_directory)
}

/// Every record a follower's change may write.
fn written_records(doc: &ProjectDocument) -> Result<Value> {
    serde_json::to_value((
        &doc.structure_codes, &doc.subject_udfs, &doc.activity_code_directory, &doc.activity_code_assignments,
        &doc.resource_directory, &doc.resource_details,
)).map_err(|e| e.to_string())
}

const ROLE: &str = "sam_resource_role_v1";
const ROLE_RATES: &str = "sam_role_rates_v1";

/// A document's records of one resource-detail kind, by the value of `key` (a role's `id`, a rate table's `role_id`).
fn detail_records(doc: &ProjectDocument, kind: &str, key: &str) -> BTreeMap<String, Value> {
    doc.resource_details.iter()
.filter(|v| v.get("kind").and_then(Value::as_str) == Some(kind))
.map(|v| (v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned(), v.clone()))
.collect()
}

fn same_value<T: serde::Serialize>(a: &T, b: &T) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

#[derive(serde::Deserialize)]
struct SavedRecords {
    document: SavedDocument,
}

#[derive(serde::Deserialize)]
struct SavedDocument {
    #[serde(default)]
    structure_codes: Vec<Value>,
    #[serde(default)]
    subject_udfs: Vec<Value>,
    #[serde(default)]
    activity_code_directory: Vec<Value>,
    #[serde(default)]
    resource_details: Vec<Value>,
    #[serde(default)]
    resource_directory: Vec<Value>,
}

/// The saved project bytes (`saved`) hold the same shareable records as `doc` (a skim of five fields; the rest of
/// the bytes is skipped unread). False when they cannot be read.
pub fn unchanged_since(saved: &[u8], doc: &ProjectDocument) -> bool {
    match serde_json::from_slice::<SavedRecords>(saved) {
        Ok(saved) => {
            let (codes, fields, activity, details) = shared_records(doc);
            saved.document.structure_codes == codes && saved.document.subject_udfs == fields && saved.document.activity_code_directory == activity
                && saved.document.resource_details == details
                && serde_json::to_value(&doc.resource_directory).ok() == Some(Value::Array(saved.document.resource_directory))
        }
        Err(_) => false,
    }
}

/// `doc` typed from its retained file as an edit types it (`execute_inner`: the resources, roles and assignments, the
/// resources an edit names, then the families), so a record compares with the one an edit leaves. A project typed
/// before is returned as it is (plus any named resource it lacks).
fn typed(doc: &ProjectDocument, named: &BTreeSet<String>) -> ProjectDocument {
    let mut typed = doc.clone();
    if crate::adopt::eligible(&typed) {
        crate::resource_copy::adopt_resources(&mut typed, None).ok();
        for id in named {
            crate::resource_copy::adopt_resources(&mut typed, Some(id.as_str())).ok();
        }
        crate::resource_copy::adopt_families(&mut typed);
    }
    typed
}

/// The committing project's enterprise changes: `stored` is its saved head, `after` what the Commit saves. None when
/// the project is not an imported project or changes no object its file holds.
pub fn plan(stored: &ProjectState, after: &ProjectState) -> Result<Option<Plan>> {
    let doc = &after.document;
    if !crate::adopt::eligible(doc) || !crate::adopt::eligible(&stored.document) || same_shared(&stored.document, doc) {
        return Ok(None);
    }
    let Some(source) = doc.source_xer.as_ref() else { return Ok(None) };
    // A file whose objects cannot be read typed nothing from them either.
    let Ok(identities) = ei::read(source) else { return Ok(None) };
    let named: BTreeSet<String> = doc.resource_directory.iter().map(|r| r.id.clone()).collect();
    let before = typed(&stored.document, &named);
    let deltas = deltas(&before, doc, &identities)?;
    if deltas.is_empty() {
        return Ok(None);
    }
    Ok(Some(Plan {
        project: doc.input.project.id.clone(),
        identities,
        after_codes: Codes::read(doc)?,
        after_fields: Fields::read(doc)?,
        deltas,
    }))
}

/// The records of objects the file holds that differ between `before` and `after`.
fn deltas(before: &ProjectDocument, after: &ProjectDocument, ours: &FileIdentities) -> Result<Vec<Delta>> {
    let mut out = Vec::new();
    let (codes_before, codes_after) = (Codes::read(before)?, Codes::read(after)?);
    for was in codes_before.types.iter().filter(|t| t.subject != CodeSubject::Assignment) {
        if ours.get(Kind::CodeType(was.subject), &was.id).is_none() {
            continue;
        }
        let now = codes_after.code_type(was.subject, &was.id);
        if now != Some(was) {
            out.push(Delta::CodeType { subject: was.subject, id: was.id.clone(), before: was.clone(), after: now.cloned() });
        }
    }
    // A resource's or role's codes, for the resources and roles both states hold (a resource typed for the edit only
    // is not a change of its codes).
    let assigned = |codes: &Codes| -> BTreeMap<(CodeSubject, String, String), String> {
        codes.assignments.iter()
.filter(|a| matches!(a.subject, CodeSubject::Resource | CodeSubject::Role))
.filter(|a| sc::subject_exists(before, a.subject, &a.subject_id) && sc::subject_exists(after, a.subject, &a.subject_id))
.map(|a| ((a.subject, a.subject_id.clone(), a.code_id.clone()), a.value_id.clone()))
.collect()
    };
    let (assigned_before, assigned_after) = (assigned(&codes_before), assigned(&codes_after));
    let keys: BTreeSet<&(CodeSubject, String, String)> = assigned_before.keys().chain(assigned_after.keys()).collect();
    for key in keys {
        let (subject, subject_id, code_id) = key;
        let kind = if *subject == CodeSubject::Resource { Kind::Resource } else { Kind::Role };
        if ours.get(kind, subject_id).is_none() {
            continue;
        }
        let now = assigned_after.get(key);
        if assigned_before.get(key) != now {
            out.push(Delta::CodeAssignment { subject: *subject, subject_id: subject_id.clone(), code_id: code_id.clone(), after: now.cloned() });
        }
    }
    let (fields_before, fields_after) = (Fields::read(before)?, Fields::read(after)?);
    for was in fields_before.definitions.iter().filter(|d| matches!(d.subject, FieldSubject::Project | FieldSubject::Wbs | FieldSubject::Resource)) {
        if ours.get(Kind::Field, &was.id).is_none() {
            continue;
        }
        let now = fields_after.definition(was.subject, &was.id);
        if now != Some(was) {
            out.push(Delta::Field { id: was.id.clone(), before: was.clone(), after: now.cloned() });
        }
    }
    let values = |fields: &Fields| -> BTreeMap<(String, String), String> {
        fields.values.iter()
.filter(|v| v.subject == FieldSubject::Resource)
.filter(|v| su::subject_exists(before, FieldSubject::Resource, &v.subject_id) && su::subject_exists(after, FieldSubject::Resource, &v.subject_id))
.map(|v| ((v.subject_id.clone(), v.field_id.clone()), v.value.clone()))
.collect()
    };
    let (values_before, values_after) = (values(&fields_before), values(&fields_after));
    let keys: BTreeSet<&(String, String)> = values_before.keys().chain(values_after.keys()).collect();
    for key in keys {
        if ours.get(Kind::Resource, &key.0).is_none() {
            continue;
        }
        let now = values_after.get(key);
        if values_before.get(key) != now {
            out.push(Delta::FieldValue { resource: key.0.clone(), field_id: key.1.clone(), after: now.cloned() });
        }
    }
    let (activity_before, activity_after) = (ac::edit_document(before)?, ac::edit_document(after)?);
    for was in activity_before.iter().filter(|t| t.scope.is_some()) {
        if ours.get(Kind::ActivityCodeType, &was.id).is_none() {
            continue;
        }
        let now = activity_after.iter().find(|t| t.id == was.id);
        if now != Some(was) {
            out.push(Delta::ActivityCodeType { id: was.id.clone(), before: was.clone(), after: now.cloned() });
        }
    }
    // Resources and roles of the file (a removal or a new ID is refused on an imported project, so a record gone is not
    // a change to make elsewhere).
    for was in &before.resource_directory {
        if ours.get(Kind::Resource, &was.id).is_none() {
            continue;
        }
        if let Some(now) = after.resource_directory.iter().find(|r| r.id == was.id) {
            if !same_value(was, now) {
                out.push(Delta::Resource { id: was.id.clone(), before: Box::new(was.clone()), after: Box::new(now.clone()) });
            }
        }
    }
    let (roles_before, roles_after) = (detail_records(before, ROLE, "id"), detail_records(after, ROLE, "id"));
    for (id, was) in &roles_before {
        if ours.get(Kind::Role, id).is_none() {
            continue;
        }
        if let Some(now) = roles_after.get(id).filter(|now| *now != was) {
            out.push(Delta::Role { id: id.clone(), after: now.clone() });
        }
    }
    let (rates_before, rates_after) = (detail_records(before, ROLE_RATES, "role_id"), detail_records(after, ROLE_RATES, "role_id"));
    for (id, was) in &rates_before {
        if ours.get(Kind::Role, id).is_none() {
            continue;
        }
        let now = rates_after.get(id);
        if now != Some(was) {
            out.push(Delta::RoleRates { role_id: id.clone(), after: now.cloned() });
        }
    }
    Ok(out)
}

/// The committing project's identities beside one other project's.
struct Side<'a> {
    ours: &'a FileIdentities,
    theirs: &'a FileIdentities,
}

impl Side<'_> {
    /// The other project's SAM key of the object the committing project holds under `key`, if its file holds it.
    fn theirs_key(&self, kind: Kind, key: &str) -> Option<String> {
        let identity = self.ours.get(kind, key)?;
        self.theirs.find(identity).map(str::to_owned)
    }

    /// The other project's ID of a value: the same value's, else the committing project's own ID (a value added in
    /// SAM, or one the other file lacks, keeps it).
    fn value_id(&self, kind: Kind, our_type: &str, their_type: &str, value: &str) -> String {
        if let Some(theirs) = self.theirs_key(kind, &ei::value_key(our_type, value)) {
            if let Some((code, id)) = theirs.split_once('\u{1f}') {
                if code == their_type {
                    return id.to_owned();
                }
            }
        }
        value.to_owned()
    }

    fn translate(&self, kind: Kind, our_type: &str, their_type: &str, value: &CodeValue) -> CodeValue {
        CodeValue {
            id: self.value_id(kind, our_type, their_type, &value.id),
            parent_id: value.parent_id.as_deref().map(|parent| self.value_id(kind, our_type, their_type, parent)),
..value.clone()
        }
    }

    /// The other file holds the object this change is about.
    fn holds(&self, delta: &Delta) -> bool {
        match delta {
            Delta::CodeType { subject, id, .. } => self.theirs_key(Kind::CodeType(*subject), id).is_some(),
            Delta::CodeAssignment { subject, subject_id, .. } => {
                self.theirs_key(if *subject == CodeSubject::Resource { Kind::Resource } else { Kind::Role }, subject_id).is_some()
            }
            Delta::Field { id, .. } => self.theirs_key(Kind::Field, id).is_some(),
            Delta::FieldValue { resource, .. } => self.theirs_key(Kind::Resource, resource).is_some(),
            Delta::ActivityCodeType { id, .. } => self.theirs_key(Kind::ActivityCodeType, id).is_some(),
            Delta::Resource { id, .. } => self.theirs_key(Kind::Resource, id).is_some(),
            Delta::Role { id, .. } => self.theirs_key(Kind::Role, id).is_some(),
            Delta::RoleRates { role_id, .. } => self.theirs_key(Kind::Role, role_id).is_some(),
        }
    }
}

fn line(project: &str, field: impl Into<String>, before: impl Into<String>, after: impl Into<String>) -> ReviewLine {
    ReviewLine { subject: format!("Shared with project {project}"), field: field.into(), before: before.into(), after: after.into() }
}

fn not_written(project: &str, field: impl Into<String>, why: &str) -> ReviewLine {
    line(project, field, "", format!("Not written there: {why}"))
}

fn code_label(subject: CodeSubject, name: &str) -> String {
    let subject = match subject {
        CodeSubject::Project => "Project",
        CodeSubject::Resource => "Resource",
        CodeSubject::Role => "Role",
        CodeSubject::Assignment => "Assignment",
    };
    format!("{subject} code {name}")
}

fn values_summary(name: &str, values: &[CodeValue]) -> String {
    let names: Vec<&str> = values.iter().map(|v| v.name.as_str()).collect();
    if names.is_empty() { name.to_owned() } else { format!("{name}: {}", names.join(", ")) }
}

fn value_name(values: &[CodeValue], id: &str) -> String {
    values.iter().find(|v| v.id == id).map_or_else(|| id.to_owned(), |v| v.name.clone())
}

/// The relative order of the values both states hold changed (a moved value).
fn moved(before: &[CodeValue], after: &[CodeValue]) -> bool {
    let in_after: BTreeSet<&str> = after.iter().map(|v| v.id.as_str()).collect();
    let in_before: BTreeSet<&str> = before.iter().map(|v| v.id.as_str()).collect();
    let old: Vec<&str> = before.iter().map(|v| v.id.as_str()).filter(|v| in_after.contains(v)).collect();
    let new: Vec<&str> = after.iter().map(|v| v.id.as_str()).filter(|v| in_before.contains(v)).collect();
    old != new
}

/// The values `wanted` in an order in which each has no child left when it is removed. A value with a child the
/// change does not remove comes last, and its removal is refused in the code type's own words.
fn leaves_first(values: &[CodeValue], wanted: &BTreeSet<String>) -> Vec<String> {
    let mut left: Vec<&CodeValue> = values.iter().collect();
    let mut pending: Vec<String> = wanted.iter().filter(|id| values.iter().any(|v| &v.id == *id)).cloned().collect();
    let mut out = Vec::new();
    while !pending.is_empty() {
        let Some(at) = pending.iter().position(|id| !left.iter().any(|v| v.parent_id.as_deref() == Some(id.as_str()))) else {
            out.append(&mut pending);
            break;
        };
        let id = pending.remove(at);
        left.retain(|v| v.id != id);
        out.push(id);
    }
    out
}

/// Code changes made on the scratch copy first, so the next change is worked out against the state they leave.
fn push_codes(scratch: &mut ProjectDocument, all: &mut Vec<codes_cmd::Change>, changes: Vec<codes_cmd::Change>) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    codes_cmd::apply(scratch, changes.clone())?;
    all.extend(changes);
    Ok(())
}

fn push_fields(scratch: &mut ProjectDocument, all: &mut Vec<udf_cmd::Change>, changes: Vec<udf_cmd::Change>, revision: i64) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    udf_cmd::apply(scratch, changes.clone(), revision)?;
    all.extend(changes);
    Ok(())
}

impl Plan {
    /// The committing project.
    pub fn project(&self) -> &str {
        &self.project
    }

    /// The same change made in `other` (stored at `revision`), when its file holds an object the change is about. An
    /// error names the project and refuses the whole Commit: nothing is saved anywhere.
    pub fn follow(&self, revision: i64, other: &ProjectState) -> Result<Option<Follower>> {
        let project = other.document.input.project.id.clone();
        self.follow_inner(revision, other, &project).map_err(|error| {
            format!("Project {project} holds the same enterprise data, and the change cannot be made there: {error} Nothing was saved.")
        })
    }

    fn follow_inner(&self, revision: i64, other: &ProjectState, project: &str) -> Result<Option<Follower>> {
        let doc = &other.document;
        if project == self.project || !crate::adopt::eligible(doc) {
            return Ok(None);
        }
        let Some(source) = doc.source_xer.as_ref() else { return Ok(None) };
        let Ok(theirs) = ei::read(source) else { return Ok(None) };
        let side = Side { ours: &self.identities, theirs: &theirs };
        if !self.deltas.iter().any(|delta| side.holds(delta)) {
            return Ok(None);
        }
        // The project typed from its own file as an edit there types it, with the resources the change names.
        let named: BTreeSet<String> = self.deltas.iter().filter_map(|delta| match delta {
            Delta::CodeAssignment { subject: CodeSubject::Resource, subject_id, .. } => side.theirs_key(Kind::Resource, subject_id),
            Delta::FieldValue { resource, .. } | Delta::Resource { id: resource, .. } => side.theirs_key(Kind::Resource, resource),
            _ => None,
        }).collect();
        let typed_doc = typed(doc, &named);
        let mut scratch = typed_doc.clone();
        let mut lines: Vec<ReviewLine> = Vec::new();
        let mut code_changes: Vec<codes_cmd::Change> = Vec::new();
        let mut field_changes: Vec<udf_cmd::Change> = Vec::new();
        let mut activity_commands: Vec<Command> = Vec::new();
        // Resource and role commands with the Preview line each writes: field, before, after.
        let mut resource_commands: Vec<(String, String, String, Command)> = Vec::new();
        for delta in &self.deltas {
            match delta {
                Delta::CodeType { subject, id, before, after } => {
                    let subject = *subject;
                    let Some(their_type) = side.theirs_key(Kind::CodeType(subject), id) else { continue };
                    let codes = Codes::read(&scratch)?;
                    let label = code_label(subject, &before.name);
                    let Some(current) = codes.code_type(subject, &their_type).cloned() else {
                        lines.push(not_written(project, label, "its file's code type is not typed in that project"));
                        continue;
                    };
                    let kind = Kind::CodeValue(subject);
                    let mut changes = Vec::new();
                    let Some(after) = after else {
                        // The standard behaviour deletes the type, its values and every assignment of them.
                        for a in codes.assignments.iter().filter(|a| a.subject == subject && a.code_id == their_type) {
                            changes.push(codes_cmd::Change::ClearCode { subject, subject_id: a.subject_id.clone(), code_id: their_type.clone() });
                        }
                        if current.default_value_id.is_some() {
                            changes.push(codes_cmd::Change::SetCodeDefault { subject, code_id: their_type.clone(), value_id: None });
                        }
                        let all: BTreeSet<String> = current.values.iter().map(|v| v.id.clone()).collect();
                        for value in leaves_first(&current.values, &all) {
                            changes.push(codes_cmd::Change::RemoveCodeValue { subject, code_id: their_type.clone(), id: value });
                        }
                        changes.push(codes_cmd::Change::RemoveCodeType { subject, id: their_type.clone() });
                        lines.push(line(project, label, values_summary(&current.name, &current.values), "(removed)"));
                        push_codes(&mut scratch, &mut code_changes, changes)?;
                        continue;
                    };
                    if (&before.name, before.max_length, before.secure) != (&after.name, after.max_length, after.secure) {
                        changes.push(codes_cmd::Change::SaveCodeType {
                            subject, id: their_type.clone(), name: after.name.clone(), max_length: after.max_length, replace: true, secure: Some(after.secure),
                        });
                    }
                    let held: BTreeMap<&str, &CodeValue> = current.values.iter().map(|v| (v.id.as_str(), v)).collect();
                    let after_ids: BTreeSet<&str> = after.values.iter().map(|v| v.id.as_str()).collect();
                    for value in &after.values {
                        if before.values.iter().any(|v| v == value) {
                            continue;
                        }
                        let mine = side.translate(kind, id, &their_type, value);
                        match held.get(mine.id.as_str()) {
                            Some(theirs) if **theirs == mine => {}
                            Some(theirs) => {
                                let to_root = mine.parent_id.is_none() && theirs.parent_id.is_some();
                                let value_id = mine.id.clone();
                                changes.push(codes_cmd::Change::SaveCodeValue { subject, code_id: their_type.clone(), value: mine, replace: true });
                                if to_root {
                                    changes.push(codes_cmd::Change::SetCodeValueParent { subject, code_id: their_type.clone(), id: value_id, parent_id: None });
                                }
                            }
                            None => changes.push(codes_cmd::Change::SaveCodeValue { subject, code_id: their_type.clone(), value: mine, replace: false }),
                        }
                    }
                    let removed: BTreeSet<String> = before.values.iter()
.filter(|v| !after_ids.contains(v.id.as_str()))
.map(|v| side.value_id(kind, id, &their_type, &v.id))
.filter(|v| held.contains_key(v.as_str()))
.collect();
                    let default = if before.default_value_id != after.default_value_id {
                        after.default_value_id.as_deref().map(|d| side.value_id(kind, id, &their_type, d))
                    } else {
                        current.default_value_id.clone()
                    };
                    let default = default.filter(|d| !removed.contains(d));
                    if default != current.default_value_id {
                        changes.push(codes_cmd::Change::SetCodeDefault { subject, code_id: their_type.clone(), value_id: default });
                    }
                    // The standard behaviour deletes a value with every assignment of it.
                    for a in codes.assignments.iter().filter(|a| a.subject == subject && a.code_id == their_type && removed.contains(&a.value_id)) {
                        changes.push(codes_cmd::Change::ClearCode { subject, subject_id: a.subject_id.clone(), code_id: their_type.clone() });
                    }
                    push_codes(&mut scratch, &mut code_changes, changes)?;
                    let now = Codes::read(&scratch)?.code_type(subject, &their_type).cloned().unwrap_or_else(|| current.clone());
                    let removals: Vec<codes_cmd::Change> = leaves_first(&now.values, &removed).into_iter()
.map(|value| codes_cmd::Change::RemoveCodeValue { subject, code_id: their_type.clone(), id: value })
.collect();
                    push_codes(&mut scratch, &mut code_changes, removals)?;
                    if moved(&before.values, &after.values) {
                        let present: BTreeSet<String> = Codes::read(&scratch)?.code_type(subject, &their_type)
.map(|t| t.values.iter().map(|v| v.id.clone()).collect()).unwrap_or_default();
                        let order: Vec<String> = after.values.iter().map(|v| side.value_id(kind, id, &their_type, &v.id)).filter(|v| present.contains(v)).collect();
                        push_codes(&mut scratch, &mut code_changes, vec![codes_cmd::Change::OrderCodeValues { subject, code_id: their_type.clone(), value_ids: order }])?;
                    }
                    let shown = Codes::read(&scratch)?.code_type(subject, &their_type).cloned();
                    if shown.as_ref() != Some(&current) {
                        let after_text = shown.map_or_else(|| "(removed)".to_owned(), |t| values_summary(&t.name, &t.values));
                        lines.push(line(project, label, values_summary(&current.name, &current.values), after_text));
                    }
                }
                Delta::CodeAssignment { subject, subject_id, code_id, after } => {
                    let subject = *subject;
                    let (kind, word) = if subject == CodeSubject::Resource { (Kind::Resource, "Resource") } else { (Kind::Role, "Role") };
                    let Some(their_subject) = side.theirs_key(kind, subject_id) else { continue };
                    let ours_now = self.after_codes.code_type(subject, code_id);
                    let type_name = ours_now.map_or(code_id.as_str(), |t| t.name.as_str()).to_owned();
                    let label = format!("{word} {their_subject} \u{203a} {}", code_label(subject, &type_name));
                    if !sc::subject_exists(&scratch, subject, &their_subject) {
                        lines.push(not_written(project, label, &format!("its {} is not typed in that project", word.to_lowercase())));
                        continue;
                    }
                    let codes = Codes::read(&scratch)?;
                    let mut changes = Vec::new();
                    // The type: the other project's copy of the same type, else its type of the same ID, else the
                    // committing project's type copied there (the standard behaviour has one type the resource carries in every project).
                    let their_type = match side.theirs_key(Kind::CodeType(subject), code_id).filter(|t| codes.code_type(subject, t).is_some()) {
                        Some(t) => t,
                        None if codes.code_type(subject, code_id).is_some() => code_id.clone(),
                        None => {
                            let (Some(source), Some(_)) = (ours_now, after.as_ref()) else { continue };
                            changes.push(codes_cmd::Change::SaveCodeType {
                                subject, id: code_id.clone(), name: source.name.clone(), max_length: source.max_length, replace: false, secure: Some(source.secure),
                            });
                            for value in &source.values {
                                changes.push(codes_cmd::Change::SaveCodeValue { subject, code_id: code_id.clone(), value: value.clone(), replace: false });
                            }
                            code_id.clone()
                        }
                    };
                    let their_values: Vec<CodeValue> = codes.code_type(subject, &their_type).map(|t| t.values.clone())
.or_else(|| ours_now.map(|t| t.values.clone())).unwrap_or_default();
                    let current = codes.assignments.iter()
.find(|a| a.subject == subject && a.subject_id == their_subject && a.code_id == their_type)
.map(|a| a.value_id.clone());
                    match after {
                        Some(value) => {
                            let kind = Kind::CodeValue(subject);
                            let their_value = side.value_id(kind, code_id, &their_type, value);
                            if !their_values.iter().any(|v| v.id == their_value) {
                                if let Some(source) = ours_now.and_then(|t| t.values.iter().find(|v| &v.id == value)) {
                                    changes.push(codes_cmd::Change::SaveCodeValue { subject, code_id: their_type.clone(), value: side.translate(kind, code_id, &their_type, source), replace: false });
                                }
                            }
                            if current.as_ref() != Some(&their_value) {
                                let shown = ours_now.map_or_else(|| their_value.clone(), |t| value_name(&t.values, value));
                                let was = current.as_deref().map_or_else(|| "(none)".to_owned(), |c| value_name(&their_values, c));
                                changes.push(codes_cmd::Change::AssignCode { subject, subject_id: their_subject.clone(), code_id: their_type.clone(), value_id: their_value, replace: current.is_some() });
                                lines.push(line(project, label, was, shown));
                            }
                        }
                        None => {
                            if let Some(was) = &current {
                                changes.push(codes_cmd::Change::ClearCode { subject, subject_id: their_subject.clone(), code_id: their_type.clone() });
                                lines.push(line(project, label, value_name(&their_values, was), "(none)"));
                            }
                        }
                    }
                    push_codes(&mut scratch, &mut code_changes, changes)?;
                }
                Delta::Field { id, before, after } => {
                    let Some(their_field) = side.theirs_key(Kind::Field, id) else { continue };
                    let fields = Fields::read(&scratch)?;
                    let label = format!("Field {}", before.name);
                    let Some(current) = fields.definitions.iter().find(|d| d.id == their_field).cloned() else {
                        lines.push(not_written(project, label, "its file's field is not typed in that project"));
                        continue;
                    };
                    let mut changes = Vec::new();
                    match after {
                        None => {
                            for v in fields.values.iter().filter(|v| v.subject == current.subject && v.field_id == their_field) {
                                changes.push(udf_cmd::Change::ClearValue { subject: v.subject, subject_id: v.subject_id.clone(), field_id: their_field.clone() });
                            }
                            changes.push(udf_cmd::Change::RemoveField { subject: current.subject, id: their_field.clone() });
                            lines.push(line(project, label, current.name.clone(), "(removed)"));
                        }
                        Some(after) => {
                            if before.name != after.name && current.name != after.name {
                                changes.push(udf_cmd::Change::SaveField { subject: current.subject, id: their_field.clone(), name: after.name.clone(), data_type: current.data_type, replace: true });
                                lines.push(line(project, format!("{label} \u{203a} Title"), current.name.clone(), after.name.clone()));
                            }
                            if before.default_value != after.default_value && current.default_value != after.default_value {
                                changes.push(udf_cmd::Change::SetDefault { subject: current.subject, field_id: their_field.clone(), value: after.default_value.clone() });
                                lines.push(line(project, format!("{label} \u{203a} Default"), current.default_value.clone().unwrap_or_else(|| "(none)".into()), after.default_value.clone().unwrap_or_else(|| "(none)".into())));
                            }
                        }
                    }
                    push_fields(&mut scratch, &mut field_changes, changes, revision)?;
                }
                Delta::FieldValue { resource, field_id, after } => {
                    let Some(their_resource) = side.theirs_key(Kind::Resource, resource) else { continue };
                    let ours_now = self.after_fields.definition(FieldSubject::Resource, field_id);
                    let name = ours_now.map_or(field_id.as_str(), |d| d.name.as_str()).to_owned();
                    let label = format!("Resource {their_resource} \u{203a} Field {name}");
                    if !su::subject_exists(&scratch, FieldSubject::Resource, &their_resource) {
                        lines.push(not_written(project, label, "its resource is not typed in that project"));
                        continue;
                    }
                    let fields = Fields::read(&scratch)?;
                    let mut changes = Vec::new();
                    let their_field = match side.theirs_key(Kind::Field, field_id).filter(|f| fields.definition(FieldSubject::Resource, f).is_some()) {
                        Some(f) => f,
                        None if fields.definition(FieldSubject::Resource, field_id).is_some() => field_id.clone(),
                        None => {
                            let (Some(source), Some(_)) = (ours_now, after.as_ref()) else { continue };
                            changes.push(udf_cmd::Change::SaveField { subject: FieldSubject::Resource, id: field_id.clone(), name: source.name.clone(), data_type: source.data_type, replace: false });
                            field_id.clone()
                        }
                    };
                    let current = fields.values.iter()
.find(|v| v.subject == FieldSubject::Resource && v.subject_id == their_resource && v.field_id == their_field)
.map(|v| v.value.clone());
                    match after {
                        Some(value) if current.as_ref() != Some(value) => {
                            changes.push(udf_cmd::Change::SetValue {
                                subject: FieldSubject::Resource, subject_id: their_resource.clone(), field_id: their_field.clone(), value: value.clone(), replace: current.is_some(),
                            });
                            lines.push(line(project, label, current.clone().unwrap_or_else(|| "(none)".into()), value.clone()));
                        }
                        None if current.is_some() => {
                            changes.push(udf_cmd::Change::ClearValue { subject: FieldSubject::Resource, subject_id: their_resource.clone(), field_id: their_field.clone() });
                            lines.push(line(project, label, current.clone().unwrap_or_default(), "(none)"));
                        }
                        _ => {}
                    }
                    push_fields(&mut scratch, &mut field_changes, changes, revision)?;
                }
                Delta::ActivityCodeType { id, before, after } => {
                    let Some(their_type) = side.theirs_key(Kind::ActivityCodeType, id) else { continue };
                    let types = ac::edit_document(&scratch)?;
                    let scope = match &before.scope {
                        Some(sam_domain::global_dictionaries::CodeScope::Global) => "Global",
                        _ => "EPS",
                    };
                    let label = format!("{scope} activity code {}", before.name);
                    let Some(current) = types.iter().find(|t| t.id == their_type).cloned() else {
                        lines.push(not_written(project, label, "its file's code type is not typed in that project"));
                        continue;
                    };
                    let assignments = ac::edit_assignments(&scratch)?;
                    let carrying = |value: Option<&str>| -> Vec<String> {
                        let mut ids: Vec<String> = assignments.iter()
.filter(|a| a.code_id == their_type && value.is_none_or(|v| a.value_id == v))
.map(|a| a.activity_id.clone())
.collect();
                        ids.sort();
                        ids.dedup();
                        ids
                    };
                    let kind = Kind::ActivityCodeValue;
                    let Some(after) = after else {
                        // The standard behaviour deletes the type, its values and every assignment of them.
                        let ids = carrying(None);
                        if !ids.is_empty() {
                            activity_commands.push(Command::ClearActivityCodeValue { activity_ids: ids, code_id: their_type.clone(), value_id: None });
                        }
                        if !current.values.is_empty() {
                            activity_commands.push(Command::SaveActivityCodeDirectoryEntry { code: ActivityCode { values: Vec::new(), ..current.clone() }, replace: true });
                        }
                        activity_commands.push(Command::RemoveActivityCodeDefinition { id: their_type.clone() });
                        lines.push(line(project, label, values_summary(&current.name, &current.values), "(removed)"));
                        continue;
                    };
                    let mut next = current.clone();
                    if before.name != after.name {
                        next.name = after.name.clone();
                    }
                    if before.max_length != after.max_length {
                        next.max_length = after.max_length;
                    }
                    if before.secure != after.secure {
                        next.secure = after.secure;
                    }
                    let after_ids: BTreeSet<&str> = after.values.iter().map(|v| v.id.as_str()).collect();
                    let removed: BTreeSet<String> = before.values.iter()
.filter(|v| !after_ids.contains(v.id.as_str()))
.map(|v| side.value_id(kind, id, &their_type, &v.id))
.collect();
                    for value in &removed {
                        let ids = carrying(Some(value.as_str()));
                        if !ids.is_empty() {
                            activity_commands.push(Command::ClearActivityCodeValue { activity_ids: ids, code_id: their_type.clone(), value_id: Some(value.clone()) });
                        }
                    }
                    next.values.retain(|v| !removed.contains(&v.id));
                    for value in &after.values {
                        if before.values.iter().any(|v| v == value) {
                            continue;
                        }
                        let mine = side.translate(kind, id, &their_type, value);
                        match next.values.iter_mut().find(|v| v.id == mine.id) {
                            Some(slot) => *slot = mine,
                            None => next.values.push(mine),
                        }
                    }
                    if moved(&before.values, &after.values) {
                        let order: Vec<String> = after.values.iter().map(|v| side.value_id(kind, id, &their_type, &v.id)).collect();
                        next.values.sort_by_key(|v| order.iter().position(|o| *o == v.id).unwrap_or(usize::MAX));
                    }
                    if next != current {
                        lines.push(line(project, label, values_summary(&current.name, &current.values), values_summary(&next.name, &next.values)));
                        activity_commands.push(Command::SaveActivityCodeDirectoryEntry { code: next, replace: true });
                    }
                }
                Delta::Resource { id, before, after } => {
                    let Some(their) = side.theirs_key(Kind::Resource, id) else { continue };
                    let label = format!("Resource {their}");
                    let Some(current) = scratch.resource_directory.iter().find(|r| r.id == their).cloned() else {
                        lines.push(not_written(project, label, "its resource is not typed in that project"));
                        continue;
                    };
                    let field = |name: &str| format!("Resource {their} \u{203a} {name}");
                    let mut commands: Vec<(String, String, String, Command)> = Vec::new();
                    if before.name != after.name && current.name != after.name {
                        commands.push((field("Resource Name"), current.name.clone(), after.name.clone(),
                            Command::EditResource { id: their.clone(), name: after.name.clone(), resource_type: current.resource_type }));
                    }
                    if !same_value(&(&before.contact, before.active), &(&after.contact, after.active))
                        && !same_value(&(&current.contact, current.active), &(&after.contact, after.active))
                    {
                        let contact = after.contact.clone().unwrap_or_default();
                        commands.push((field("General"), String::new(), "As in the edited project".into(), Command::SetResourceGeneral {
                            resource_id: their.clone(), active: after.active.unwrap_or(true), employee_id: contact.employee_id,
                            title: contact.title, email: contact.email, office_phone: contact.office_phone,
                        }));
                    }
                    if before.parent_id != after.parent_id {
                        // The parent as the other project names the same resource.
                        let parent = match after.parent_id.as_deref() {
                            None => Some(None),
                            Some(parent) => side.theirs_key(Kind::Resource, parent).filter(|p| scratch.resource_directory.iter().any(|r| &r.id == p)).map(Some),
                        };
                        match parent {
                            Some(parent) if parent != current.parent_id => commands.push((
                                field("Parent"), current.parent_id.clone().unwrap_or_else(|| "(none)".into()), parent.clone().unwrap_or_else(|| "(none)".into()),
                                Command::SetResourceParent { resource_id: their.clone(), parent_id: parent },
)),
                            Some(_) => {}
                            None => lines.push(not_written(project, field("Parent"), "its new parent is not a resource of that project")),
                        }
                    }
                    if before.calendar_id != after.calendar_id && current.calendar_id != after.calendar_id {
                        let known = after.calendar_id.as_deref().is_none_or(|c| scratch.input.calendars().any(|k| k.id == c));
                        if known {
                            commands.push((field("Calendar"), current.calendar_id.clone().unwrap_or_else(|| "(none)".into()), after.calendar_id.clone().unwrap_or_else(|| "(none)".into()),
                                Command::AssignResourceCalendar { resource_id: their.clone(), calendar_id: after.calendar_id.clone() }));
                        } else {
                            lines.push(not_written(project, field("Calendar"), "that project has no calendar of that ID"));
                        }
                    }
                    let prices = |r: &LocalResource| (r.flat_price_per_hour.clone(), r.dated_prices.clone());
                    if !same_value(&prices(before), &prices(after)) && !same_value(&prices(&current), &prices(after)) {
                        // One kind of price at a time: the other is cleared first.
                        if after.dated_prices.is_empty() {
                            if !current.dated_prices.is_empty() {
                                commands.push((field("Dated prices"), "Dated".into(), "(none)".into(), Command::SetDatedResourcePrices { resource_id: their.clone(), prices: Vec::new() }));
                            }
                            let shown = |p: &Option<sam_domain::costs::Money>| p.as_ref().map_or_else(|| "(none)".to_owned(), |m| format!("{} {}", m.amount, m.currency));
                            commands.push((field("Price/Unit"), shown(&current.flat_price_per_hour), shown(&after.flat_price_per_hour),
                                Command::SetResourcePrice { resource_id: their.clone(), price: after.flat_price_per_hour.clone() }));
                        } else {
                            if current.flat_price_per_hour.is_some() {
                                commands.push((field("Price/Unit"), "Flat".into(), "(none)".into(), Command::SetResourcePrice { resource_id: their.clone(), price: None }));
                            }
                            commands.push((field("Dated prices"), format!("{} rates", current.dated_prices.len()), format!("{} rates", after.dated_prices.len()),
                                Command::SetDatedResourcePrices { resource_id: their.clone(), prices: after.dated_prices.clone() }));
                        }
                    }
                    if before.capacity_units_per_hour != after.capacity_units_per_hour && current.capacity_units_per_hour != after.capacity_units_per_hour {
                        commands.push((field("Max Units/Time"), current.capacity_units_per_hour.clone().unwrap_or_else(|| "(none)".into()),
                            after.capacity_units_per_hour.clone().unwrap_or_else(|| "(none)".into()),
                            Command::SetResourceCapacity { resource_id: their.clone(), units_per_hour: after.capacity_units_per_hour.clone() }));
                    }
                    // Dated capacities that are not the Max Units/Time of the dated rate rows (those follow the rates).
                    if !same_value(&before.dated_capacities, &after.dated_capacities) && !after.dated_prices.iter().any(|p| p.max_units_per_hour.is_some())
                        && !same_value(&current.dated_capacities, &after.dated_capacities)
                    {
                        commands.push((field("Dated Max Units/Time"), format!("{} rows", current.dated_capacities.len()), format!("{} rows", after.dated_capacities.len()),
                            Command::SetDatedResourceCapacities { resource_id: their.clone(), capacities: after.dated_capacities.clone() }));
                    }
                    resource_commands.extend(commands);
                }
                Delta::Role { id, after } => {
                    let Some(their) = side.theirs_key(Kind::Role, id) else { continue };
                    let label = format!("Role {their}");
                    let roles = detail_records(&scratch, ROLE, "id");
                    let Some(current) = roles.get(&their) else {
                        lines.push(not_written(project, label, "its role is not typed in that project"));
                        continue;
                    };
                    let mut record = after.clone();
                    record["id"] = Value::String(their.clone());
                    // The parent as the other project names the same role; a parent it lacks leaves the role's own.
                    if let Some(parent) = after.get("parent_id").and_then(Value::as_str) {
                        match side.theirs_key(Kind::Role, parent).filter(|p| roles.contains_key(p)) {
                            Some(p) => record["parent_id"] = Value::String(p),
                            None => {
                                lines.push(not_written(project, format!("{label} \u{203a} Parent"), "its new parent is not a role of that project"));
                                record["parent_id"] = current.get("parent_id").cloned().unwrap_or(Value::Null);
                            }
                        }
                    }
                    if let Some(object) = record.as_object_mut() {
                        if object.get("parent_id").is_some_and(Value::is_null) {
                            object.remove("parent_id");
                        }
                    }
                    if record != *current {
                        let edit = serde_json::from_value::<sam_domain::resource_details::Record>(record.clone()).map_err(|e| e.to_string())?;
                        let name = |v: &Value| v.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                        resource_commands.push((label, name(current), name(&record), Command::EditResourceDetails {
                            edit: sam_domain::resource_details::Edit::Save { record: edit, replace: true },
                        }));
                    }
                }
                Delta::RoleRates { role_id, after } => {
                    let Some(their) = side.theirs_key(Kind::Role, role_id) else { continue };
                    let label = format!("Role {their} \u{203a} Rates");
                    if !detail_records(&scratch, ROLE, "id").contains_key(&their) {
                        lines.push(not_written(project, label, "its role is not typed in that project"));
                        continue;
                    }
                    let current = detail_records(&scratch, ROLE_RATES, "role_id").remove(&their);
                    let rows = |v: Option<&Value>| v.and_then(|v| v.get("rates")).and_then(Value::as_array).map_or(0, Vec::len);
                    match after {
                        Some(after) => {
                            let mut record = after.clone();
                            record["role_id"] = Value::String(their.clone());
                            if current.as_ref() != Some(&record) {
                                let edit = serde_json::from_value::<sam_domain::resource_details::Record>(record.clone()).map_err(|e| e.to_string())?;
                                resource_commands.push((label, format!("{} rates", rows(current.as_ref())), format!("{} rates", rows(Some(&record))), Command::EditResourceDetails {
                                    edit: sam_domain::resource_details::Edit::Save { record: edit, replace: current.is_some() },
                                }));
                            }
                        }
                        None => {
                            if current.is_some() {
                                resource_commands.push((label, format!("{} rates", rows(current.as_ref())), "(none)".into(), Command::EditResourceDetails {
                                    edit: sam_domain::resource_details::Edit::Remove { key: format!("role-rates:{their}") },
                                }));
                            }
                        }
                    }
                }
            }
        }
        if code_changes.is_empty() && field_changes.is_empty() && activity_commands.is_empty() && resource_commands.is_empty() {
            if lines.is_empty() {
                return Ok(None);
            }
            return Ok(Some(Follower { project: project.to_owned(), revision, state: other.clone(), changed: false, lines }));
        }
        // The change itself, through the commands an edit in that project runs, on the project typed from its file.
        let typed_records = written_records(&typed_doc)?;
        let mut state = other.clone();
        state.document = typed_doc;
        let mut session = Session::from_persisted_state(state, revision)?;
        if !code_changes.is_empty() {
            session.execute_reviewed(Command::EditStructureCodes { changes: code_changes })?;
        }
        if !field_changes.is_empty() {
            session.execute_reviewed(Command::EditSubjectUdfs { changes: field_changes, revision })?;
        }
        for command in activity_commands {
            session.execute_reviewed(command)?;
        }
        // A resource or role record goes through the reviewed resource route, as an edit there does. One that cannot be
        // written there (resource_writeback: a resource that project's assignments do not use, rates typed from another
        // number of its file's rows) is listed as not written, never silently left behind; the rest still follow.
        for (field, before, after, command) in resource_commands {
            match session.execute_resource_review(command, false) {
                Ok(()) => lines.push(line(project, field, before, after)),
                Err(why) => lines.push(not_written(project, field, &why)),
            }
        }
        let next = session.state().clone();
        let changed = written_records(&next.document)? != typed_records;
        if !changed {
            return Ok(if lines.is_empty() { None } else { Some(Follower { project: project.to_owned(), revision, state: other.clone(), changed: false, lines }) });
        }
        if other.calculation.is_some() && next.calculation.is_none() {
            lines.push(line(project, "Calculated dates", "Kept", "Cleared: its file's resources and assignments are typed for this change, as an edit there types them; Schedule again"));
        }
        Ok(Some(Follower { project: project.to_owned(), revision, state: next, changed: true, lines }))
    }
}

/// The Preview's record of the projects that follow: each project, the revision the change was made on, the digest of
/// what is saved there and its lines.
pub fn shared_with(followers: &[Follower]) -> Result<Value> {
    followers
.iter()
.map(|f| {
            Ok(value!({
                "project": f.project,
                "revision": f.revision,
                "changed": f.changed,
                "state_sha256": sam_domain::sha256(&json(&f.state)?),
                "changes": f.lines,
            }))
        })
.collect::<Result<Vec<_>>>()
.map(Value::Array)
}

/// Adds the followers to a reviewed route's report (`shared_with`) and recomputes its Preview identity the way the
/// codes, fields and activity code routes compute theirs (revision, staged state, report), so the Commit of a Preview
/// made before any follower changed refuses as a Preview mismatch. Without followers the Preview is left exactly as it
/// was.
pub fn bind(revision: i64, state: &ProjectState, report: &mut Value, preview_sha256: &mut String, followers: &[Follower]) -> Result<()> {
    if followers.is_empty() {
        return Ok(());
    }
    if !report.is_object() {
        return Err("The Preview report is not an object; the projects that share its enterprise data cannot be listed.".into());
    }
    report["shared_with"] = shared_with(followers)?;
    *preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(revision, state, &*report)).map_err(|e| e.to_string())?);
    Ok(())
}

/// The desktop's Review Changes rows for the followers.
pub fn review_lines(followers: &[Follower]) -> Vec<ReviewLine> {
    followers.iter().flat_map(|f| f.lines.iter().cloned()).collect()
}

/// Standalone SQLite: the other projects of the workspace that follow saving `state` over its stored head `expected`.
/// A project not stored yet, or no longer at `expected` (its save refuses on the revision anyway), has none.
#[cfg(feature = "local-store")]
pub fn followers_in(store: &Workspace, expected: i64, state: &ProjectState) -> Result<Vec<Follower>> {
    if expected <= 0 || !crate::adopt::eligible(&state.document) {
        return Ok(Vec::new());
    }
    let id = state.document.input.project.id.clone();
    let Ok(stored) = store.load(&id) else { return Ok(Vec::new()) };
    if stored.revision != expected {
        return Ok(Vec::new());
    }
    followers_over(store, &stored.state, state, &[id.as_str()])
}

/// The followers of `after` over its saved `stored` state, among the workspace's projects other than `members`. The
/// other projects are read one at a time (each may hold a large retained file), and only when the change touches an
/// object a file holds.
#[cfg(feature = "local-store")]
pub fn followers_over(store: &Workspace, stored: &ProjectState, after: &ProjectState, members: &[&str]) -> Result<Vec<Follower>> {
    let Some(plan) = plan(stored, after)? else { return Ok(Vec::new()) };
    let mut followers = Vec::new();
    for summary in store.list()? {
        if members.contains(&summary.id.as_str()) {
            continue;
        }
        let record = store.load(&summary.id).map_err(|error| {
            format!("Project {} could not be read to check whether it holds the same enterprise data: {error} Nothing was saved.", summary.id)
        })?;
        if let Some(follower) = plan.follow(record.revision, &record.state)? {
            followers.push(follower);
        }
    }
    Ok(followers)
}

/// Standalone SQLite Commit of `members` with their followers in one transaction: each project at the revision its
/// Preview read, or nothing is saved.
#[cfg(feature = "local-store")]
pub fn save_group(store: &mut Workspace, members: &[(i64, &ProjectState, bool)], followers: &[Follower]) -> Result<Vec<i64>> {
    let all = members.iter().copied().chain(followers.iter().map(|f| (f.revision, &f.state, f.changed)));
    store.save_project_group(all).map_err(|error| {
        match followers.iter().find(|f| error.starts_with(&format!("Project {}:", f.project))) {
            Some(f) => format!("Project {} holds the same enterprise data and changed since the Preview: {error} Nothing was saved; run the Preview again.", f.project),
            None => error,
        }
    })
}
