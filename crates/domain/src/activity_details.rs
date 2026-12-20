//! Local activity detail records. Locations are metadata, never file/network access.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TemplateStep {
    pub id: String,
    pub name: String,
    pub weight: u32,
    /// The step's description (the standard Activity Step Templates keep one per step, edited with Modify; HTML as the standard behaviour keeps
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// Direction of a feedback entry (ACTIVITIES-019, local part).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackKind {
    /// A note the project manager leaves for a resource (never "new").
    NoteToResource,
    /// Feedback a resource gave on the activity; new until the manager marks it read.
    ResourceFeedback,
}

/// Which of an activity's two constraints a description belongs to (N19).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintSlot {
    Primary,
    Secondary,
}
impl ConstraintSlot {
    pub fn name(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
        }
    }
    /// The position of the slot's constraint in `Activity::constraints`.
    pub fn index(self) -> usize {
        match self {
            Self::Primary => 0,
            Self::Secondary => 1,
        }
    }
}

/// N19 (the 26.10 release, built from the standard release notes and unconfirmed): the record kind of a constraint description.
pub const CONSTRAINT_DESCRIPTION_KIND: &str = "sam_constraint_description_v1";
pub const CONSTRAINT_DESCRIPTION_SOURCE_REFUSAL: &str = "Constraint descriptions (the 26.10 release) are not kept on a project with a retained source schedule: where source stores them is not known yet, so the source could not carry them. Nothing was changed.";
/// The longest constraint description SAM keeps, in bytes (SAM's choice; the 26.10 release's limit is not known).
pub const CONSTRAINT_DESCRIPTION_MAX: usize = 4000;

/// A stored constraint description with who last changed it and when.
pub struct ConstraintDescriptionView<'a> {
    pub description: &'a str,
    pub changed_by: &'a str,
    pub changed_at: &'a str,
}

/// An activity's description for one constraint slot, as `records` (from `read` or `editable`) hold it.
pub fn constraint_description<'a>(records: &'a [Record], activity: &str, slot: ConstraintSlot) -> Option<ConstraintDescriptionView<'a>> {
    records.iter().find_map(|r| match r {
        Record::ConstraintDescription { activity_id, slot: s, description, changed_by, changed_at }
            if activity_id == activity && *s == slot =>
        {
            Some(ConstraintDescriptionView { description, changed_by, changed_at })
        }
        _ => None,
    })
}

/// A preview or review identity of a serialized project document leaves out who changed a constraint description
/// and when: the reviewed route records them when it stages, so a Preview and the Commit that restages it (or the
/// desktop's Apply that reruns it) agree while the description itself still counts (N19).
///
/// It also leaves out the time Apply Actuals or Update Progress stamped on the project (`assignment_pricing.apply_actuals_date`, E-1):
/// the stamp is the minute the change was staged, so a Commit a minute after its Preview would otherwise never match.
pub fn neutral_audit(document: &mut serde_json::Value) {
    if let Some(pricing) = document.get_mut("assignment_pricing").and_then(serde_json::Value::as_object_mut) {
        pricing.remove("apply_actuals_date");
    }
    let Some(rows) = document.get_mut("activity_details").and_then(serde_json::Value::as_array_mut) else { return };
    for row in rows {
        if row.get("kind").and_then(serde_json::Value::as_str) == Some(CONSTRAINT_DESCRIPTION_KIND) {
            if let Some(object) = row.as_object_mut() {
                object.insert("changed_by".into(), serde_json::Value::String(String::new()));
                object.insert("changed_at".into(), serde_json::Value::String(String::new()));
            }
        }
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ`, the UTC form SAM records a change time in.
fn utc_stamp(value: &str) -> bool {
    chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%SZ").is_ok()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Record {
    #[serde(rename = "sam_step_template_v1")]
    Template {
        id: String,
        name: String,
        steps: Vec<TemplateStep>,
    },
    #[serde(rename = "sam_weighted_step_v1")]
    Step {
        activity_id: String,
        id: String,
        name: String,
        weight: u32,
        completed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        percent_complete: Option<String>,
        /// The step's description as expected: copied from the template's
        /// step when a template is applied, edited with the Steps tab's Modify. Absent when empty, so every weighted
        /// step saved before the field serializes exactly as before.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        description: String,
    },
    #[serde(rename = "sam_work_product_v1")]
    Document {
        id: String,
        name: String,
        description: String,
        #[serde(default)]
        location: String,
        media_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reference_number: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        public_location: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        private_location: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_document_id: Option<String>,
        /// UI-07 details; older records omit them and stay byte-identical while empty.
        #[serde(default, skip_serializing_if = "DocumentDetails::is_empty")]
        details: DocumentDetails,
    },
    #[serde(rename = "sam_work_product_link_v1")]
    Link {
        activity_id: String,
        document_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wbs_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        work_product: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_id: Option<String>,
    },
    /// Notes to resources and retained resource feedback on one activity.
    /// `resource_id` is empty when the entry is for or from no one resource.
    #[serde(rename = "sam_activity_feedback_v1")]
    Feedback {
        activity_id: String,
        id: String,
        direction: FeedbackKind,
        resource_id: String,
        text: String,
        unread: bool,
    },
    /// N19 (the 26.10 release "descriptions on primary and secondary constraints, with who changed them and when"; built
    /// from the standard release notes, unconfirmed): one constraint slot's description, kept while the slot holds a
    /// constraint. `changed_by` and `changed_at` (UTC, `YYYY-MM-DDTHH:MM:SSZ`) are recorded by the reviewed route
    /// when the description is set or changed, never taken from a request.
    #[serde(rename = "sam_constraint_description_v1")]
    ConstraintDescription {
        activity_id: String,
        slot: ConstraintSlot,
        description: String,
        changed_by: String,
        changed_at: String,
    },
}

/// Work product and document details beyond title, description, location, author, reference number, public and
/// private locations and parent. UI-07; from the standard help, to be
/// Categories (document categories and document status); the Admin Categories guard refuses removing a name a
/// document still uses. WBS assignments sit here because activity assignments are separate link records.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DocumentDetails {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// `YYYY-MM-DD` or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revision_date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// The record is a work product (a deliverable), not only a reference document.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub work_product: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wbs_ids: Vec<String>,
}

impl DocumentDetails {
    pub fn is_empty(&self) -> bool { *self == Self::default() }

    fn validate(&self) -> Result<(), String> {
        for value in [&self.version, &self.category, &self.status] {
            text(value, 256, true)?;
            if value.trim() != value || value.contains(['\n', '\r', '\t']) {
                return Err("Document version, category and status are single lines without outer spaces".into());
            }
        }
        if !self.revision_date.is_empty() {
            let b = self.revision_date.as_bytes();
            let shape = b.len() == 10 && b[4] == b'-' && b[7] == b'-'
                && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
            let month = self.revision_date.get(5..7).and_then(|m| m.parse::<u32>().ok()).unwrap_or(0);
            let day = self.revision_date.get(8..10).and_then(|d| d.parse::<u32>().ok()).unwrap_or(0);
            if !shape || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
                return Err("Document revision date must be YYYY-MM-DD".into());
            }
        }
        let mut seen = BTreeSet::new();
        for wbs in &self.wbs_ids {
            id(wbs)?;
            if !seen.insert(wbs.to_ascii_lowercase()) {
                return Err("A document is assigned to the same WBS element twice".into());
            }
        }
        Ok(())
    }
}

/// Document category and status names the stored activity detail records use (raw JSON, as the Admin
/// Categories guard reads stored projects): (categories, statuses).
pub fn document_names_in_use(records: &[serde_json::Value]) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut categories = BTreeSet::new();
    let mut statuses = BTreeSet::new();
    for record in records.iter().filter(|r| r["kind"] == "sam_work_product_v1") {
        if let Some(name) = record.pointer("/details/category").and_then(serde_json::Value::as_str) { categories.insert(name.to_owned()); }
        if let Some(name) = record.pointer("/details/status").and_then(serde_json::Value::as_str) { statuses.insert(name.to_owned()); }
    }
    (categories, statuses)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Save {
        record: Record,
        replace: bool,
    },
    RemoveTemplate {
        id: String,
    },
    ApplyTemplate {
        template_id: String,
        activity_id: String,
    },
    CaptureTemplate {
        activity_id: String,
        id: String,
        name: String,
    },
    /// Assign Activity Step Templates (UI-02): one template added to several activities as one edit.
    ApplyTemplateToActivities {
        template_id: String,
        activity_ids: Vec<String>,
    },
    /// the project): the project's step templates become exactly these, in this order, as one edit for the window.
    SetTemplates {
        templates: Vec<crate::global_dictionaries::GlobalTemplate>,
    },
    RemoveStep {
        activity_id: String,
        id: String,
    },
    RemoveDocument {
        id: String,
    },
    UnlinkDocument {
        activity_id: String,
        document_id: String,
    },
    RemoveFeedback {
        activity_id: String,
        id: String,
    },
    /// Clears the new-feedback flag of one resource feedback entry.
    MarkFeedbackRead {
        activity_id: String,
        id: String,
    },
}
fn id(value: &str) -> Result<(), String> {
    crate::expenses::identity(value)
}
fn text(value: &str, max: usize, empty: bool) -> Result<(), String> {
    if (!empty && value.trim().is_empty())
        || value.len() > max
        || value
.chars()
.any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    {
        return Err("Invalid activity detail text length or control character".into());
    }
    Ok(())
}
impl Record {
    pub fn key(&self) -> String {
        match self {
            Self::Template { id, .. } => format!("template:{}", id.to_ascii_lowercase()),
            Self::Step {
                activity_id, id, ..
            } => format!("step:{activity_id}:{}", id.to_ascii_lowercase()),
            Self::Document { id, .. } => format!("document:{}", id.to_ascii_lowercase()),
            Self::Link {
                activity_id,
                document_id,
                wbs_id,
..
            } => format!("link:{}:{}",
                if activity_id.is_empty() { format!("wbs:{}", wbs_id.as_deref().unwrap_or_default()) } else { activity_id.clone() },
                document_id.to_ascii_lowercase()),
            Self::Feedback {
                activity_id, id, ..
            } => format!("feedback:{activity_id}:{}", id.to_ascii_lowercase()),
            Self::ConstraintDescription { activity_id, slot, .. } => format!("constraint-description:{activity_id}:{}", slot.name()),
        }
    }
    pub fn owner(&self) -> Option<&str> {
        match self {
            Self::Step { activity_id, .. }
            | Self::Link { activity_id, .. }
            | Self::Feedback { activity_id, .. }
            | Self::ConstraintDescription { activity_id, .. } => (!activity_id.is_empty()).then_some(activity_id),
            _ => None,
        }
    }
    pub fn remap(&mut self, map: &BTreeMap<String, String>) {
        if let Self::Step { activity_id, .. }
        | Self::Link { activity_id, .. }
        | Self::Feedback { activity_id, .. }
        | Self::ConstraintDescription { activity_id, .. } = self
        {
            if let Some(new) = map.get(activity_id) {
                *activity_id = new.clone();
            }
        }
    }
    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Template {
                id: identity,
                name,
                steps,
            } => {
                id(identity)?;
                text(name, 256, false)?;
                if steps.is_empty() {
                    return Err("Template requires at least one step".into());
                }
                let mut seen = BTreeSet::new();
                for s in steps {
                    validate_step(&s.id, &s.name, s.weight)?;
                    if !seen.insert(s.id.to_ascii_lowercase()) {
                        return Err("Duplicate template step ID".into());
                    }
                }
            }
            Self::Step {
                activity_id,
                id: identity,
                name,
                weight,
                completed,
                percent_complete,
                description,
            } => {
                crate::workspace::check_saved_compat_id(activity_id)?;
                validate_step(identity, name, *weight)?;
                crate::activity_steps::check_description(description)?;
                if let Some(percent) = percent_complete {
                    let (amount, scale) = crate::costs::decimal(percent)
.map_err(|_| "Step % Complete must be an exact decimal from 0 to 100")?;
                    let full = 100 * 10_u128.pow(scale);
                    if amount > full || (amount == full) != *completed {
                        return Err("Step % Complete must be from 0 to 100 and agree with Completed".into());
                    }
                }
            }
            Self::Document {
                id: identity,
                name,
                description,
                location,
                media_type,
                author,
                reference_number,
                public_location,
                private_location,
                parent_document_id,
                details,
            } => {
                id(identity)?;
                for value in [author, reference_number].into_iter().flatten() {
                    text(value, 256, false)?;
                    if value.chars().any(char::is_control) {
                        return Err("Document author and reference number must be single-line values".into());
                    }
                }
                text(name, 256, false)?;
                text(description, 65536, true)?;
                text(location, 4096, true)?;
                text(media_type, 256, true)?;
                for value in [public_location, private_location].into_iter().flatten() {
                    validate_location(value, DOCUMENT_PATH_LIMIT)?;
                }
                if let Some(parent) = parent_document_id {
                    id(parent)?;
                }
                details.validate()?;
            }
            Self::Link {
                activity_id,
                document_id,
                wbs_id,
..
            } => {
                if !activity_id.is_empty() {
                    crate::workspace::check_saved_compat_id(activity_id)?;
                } else if wbs_id.is_none() {
                    return Err("Choose an activity or WBS for the document link".into());
                }
                id(document_id)?;
            }
            Self::Feedback {
                activity_id,
                id: identity,
                direction,
                resource_id,
                text: body,
                unread,
            } => {
                crate::workspace::check_saved_compat_id(activity_id)?;
                id(identity)?;
                text(body, 65536, false)?;
                text(resource_id, 256, true)?;
                if *unread && *direction == FeedbackKind::NoteToResource {
                    return Err("A note to a resource is never new feedback".into());
                }
            }
            Self::ConstraintDescription { activity_id, description, changed_by, changed_at, .. } => {
                crate::workspace::check_saved_compat_id(activity_id)?;
                text(description, CONSTRAINT_DESCRIPTION_MAX, false)
.map_err(|_| format!("A constraint description has 1 to {CONSTRAINT_DESCRIPTION_MAX} bytes and no control characters other than line breaks and tabs"))?;
                if changed_by.trim().is_empty() || changed_by.len() > 256 || changed_by.chars().any(char::is_control) {
                    return Err("A constraint description names who changed it on one line of at most 256 bytes".into());
                }
                if !utc_stamp(changed_at) {
                    return Err("A constraint description's change time is YYYY-MM-DDTHH:MM:SSZ (UTC)".into());
                }
            }
        }
        Ok(())
    }
}
pub const DOCUMENT_PATH_LIMIT: usize = 4000;

pub fn validate_location(value: &str, max: usize) -> Result<(), String> {
    if value.chars().count() > max || value.contains('\0') {
        return Err(format!("Document locations must contain at most {max} characters and no NUL"));
    }
    Ok(())
}

fn validate_step(identity: &str, name: &str, weight: u32) -> Result<(), String> {
    id(identity)?;
    text(name, 256, false)?;
    if weight == 0 {
        return Err("Step weight must be positive".into());
    }
    Ok(())
}
fn known(v: &serde_json::Value) -> bool {
    matches!(
        v["kind"].as_str(),
        Some(
            "sam_step_template_v1"
                | "sam_weighted_step_v1"
                | "sam_work_product_v1"
                | "sam_work_product_link_v1"
                | "sam_activity_feedback_v1"
                | CONSTRAINT_DESCRIPTION_KIND
)
)
}
pub fn read(doc: &ProjectDocument) -> Result<Vec<Record>, String> {
    doc.activity_details
.iter()
.map(|v| {
            serde_json::from_value(v.clone()).map_err(|_| {
                "Unknown or malformed activity details retained; editing unavailable".into()
            })
        })
.collect()
}
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    if doc.activity_details.is_empty() {
        return Ok(());
    }
    crate::activity_steps::validate_document(doc)?;
    let rows = doc
.activity_details
.iter()
.filter(|v| known(v))
.map(|v| serde_json::from_value::<Record>(v.clone()).map_err(|e| e.to_string()))
.collect::<Result<Vec<_>, _>>()?;
    let ids: BTreeSet<_> = doc.input.activities.iter().map(|a| a.id.as_str()).collect();
    let docs: BTreeSet<_> = rows
.iter()
.filter_map(|r| {
            if let Record::Document { id, .. } = r {
                Some(id.as_str())
            } else {
                None
            }
        })
.collect();
    let parents: BTreeMap<_, _> = rows.iter().filter_map(|row| match row {
        Record::Document { id, parent_document_id, .. } => Some((id.as_str(), parent_document_id.as_deref())),
        _ => None,
    }).collect();
    let mut checked_parents = BTreeSet::new();
    for &root in parents.keys() {
        let mut chain = BTreeSet::new();
        let mut next = Some(root);
        while let Some(id) = next {
            if checked_parents.contains(id) { break; }
            if !chain.insert(id) {
                return Err("Document parents form a cycle".into());
            }
            next = *parents.get(id).ok_or("Unknown parent document")?;
        }
        checked_parents.extend(chain);
    }
    let mut keys = BTreeSet::new();
    let mut link_ids = BTreeSet::new();
    let mut steps: BTreeSet<_> = doc
.activity_steps
.iter()
.filter(|v| v["kind"] == crate::activity_steps::RECORD_KIND)
.map(|v| {
            (
                v["activity_id"].as_str().unwrap_or("").to_owned(),
                v["id"].as_str().unwrap_or("").to_ascii_lowercase(),
)
        })
.collect();
    for r in &rows {
        r.validate()?;
        // N19: a description belongs to a constraint the activity holds in that slot. A retained source cannot
        // carry one: where the 26.10 release stores constraint descriptions is not known yet.
        if let Record::ConstraintDescription { activity_id, slot, .. } = r {
            if doc.source_xer.is_some() || doc.original_source_xer.is_some() {
                return Err(CONSTRAINT_DESCRIPTION_SOURCE_REFUSAL.into());
            }
            let held = doc.input.activities.iter().find(|a| a.id == *activity_id).map_or(0, |a| a.constraints.len());
            if held <= slot.index() {
                return Err(format!("Activity {activity_id} has a {0} constraint description but no {0} constraint", slot.name()));
            }
        }
        if (doc.source_xer.is_some() || doc.original_source_xer.is_some())
            && !matches!(r, Record::Document { .. } | Record::Link { .. } | Record::Step { .. })
        {
            return Err("Only document metadata and links can be edited alongside retained source".into());
        }
        if !keys.insert(r.key()) {
            return Err("Duplicate activity detail identity".into());
        }
        if let Some(owner) = r.owner() {
            if !ids.contains(owner) {
                return Err("Activity detail references unknown activity".into());
            }
        }
        if let Record::Link { document_id, wbs_id, source_id, .. } = r {
            if let Some(source_id) = source_id {
                id(source_id)?;
                if !link_ids.insert(source_id) {
                    return Err("Duplicate source document link ID".into());
                }
            }
            if wbs_id.as_ref().is_some_and(|id| !doc.input.wbs.iter().any(|w| &w.id == id)) {
                return Err("Document link references unknown WBS".into());
            }
            if !docs.contains(document_id.as_str()) {
                return Err("Unknown work product/document".into());
            }
        }
        // A WBS delete never drops a document's WBS assignment silently: the change is refused and names it.
        if let Record::Document { id, details, .. } = r {
            for wbs in &details.wbs_ids {
                if !doc.input.wbs.iter().any(|w| &w.id == wbs) {
                    return Err(format!("Work product/document {id} is assigned to WBS {wbs}, which is not in this project; remove the assignment first"));
                }
            }
        }
        if let Record::Step {
            activity_id, id, ..
        } = r
        {
            if !steps.insert((activity_id.clone(), id.to_ascii_lowercase())) {
                return Err("Duplicate step ID across legacy and weighted steps".into());
            }
        }
    }
    Ok(())
}
pub fn editable(doc: &ProjectDocument) -> Result<Vec<Record>, String> {
    validate(doc)?;
    read(doc)
}
pub fn require_unreferenced(doc: &ProjectDocument, activity: &str) -> Result<(), String> {
    if doc.activity_details.is_empty() {
        return Ok(());
    }
    // A constraint description goes with its activity's constraints when the activity is deleted (N19).
    if read(doc)?.iter().any(|r| r.owner() == Some(activity) && !matches!(r, Record::ConstraintDescription { .. })) {
        return Err("Remove this activity's details and links before deleting it".into());
    }
    Ok(())
}
/// Unread (new) resource feedback entries per activity; activities with none are absent.
pub fn new_feedback(doc: &ProjectDocument) -> Result<BTreeMap<String, usize>, String> {
    let mut counts = BTreeMap::new();
    if doc.activity_details.is_empty() {
        return Ok(counts);
    }
    for r in read(doc)? {
        if let Record::Feedback {
            activity_id,
            unread: true,
..
        } = r
        {
            *counts.entry(activity_id).or_insert(0) += 1;
        }
    }
    Ok(counts)
}
#[derive(Debug, Serialize)]
pub struct Progress {
    pub activity_id: String,
    pub completed_weight: u64,
    pub total_weight: u64,
    pub percent_basis_points: Option<u32>,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub records: Vec<Record>,
    /// Count of new (unread) resource feedback entries across the project.
    pub new_feedback: usize,
    pub notes: Vec<crate::activity_notebook::ActivityNote>,
    pub steps: Vec<Progress>,
    pub disclosure: String,
}
pub fn report(doc: &ProjectDocument) -> Result<Report, String> {
    let records = editable(doc)?;
    let (legacy, notes) = if doc.source_xer.is_some() {
        // An imported project's steps and notes come from its typed records (resource_copy::adopt_families).
        (Vec::new(), crate::activity_notebook::edit_document(doc).unwrap_or_default())
    } else {
        (crate::activity_steps::edit_document(doc)?, crate::activity_notebook::edit_document(doc)?)
    };
    let mut steps = Vec::new();
    for a in &doc.input.activities {
        let mut total = 0u64;
        let mut done = 0u64;
        for s in legacy.iter().filter(|s| s.activity_id == a.id) {
            total += 1;
            done += u64::from(s.completed);
        }
        for r in &records {
            if let Record::Step {
                activity_id,
                weight,
                completed,
..
            } = r
            {
                if activity_id == &a.id {
                    total += u64::from(*weight);
                    if *completed {
                        done += u64::from(*weight);
                    }
                }
            }
        }
        steps.push(Progress {
            activity_id: a.id.clone(),
            completed_weight: done,
            total_weight: total,
            percent_basis_points: if total == 0 {
                None
            } else {
                Some((u128::from(done) * 10000 / u128::from(total)) as u32)
            },
        });
    }
    let new_feedback = records
.iter()
.filter(|r| matches!(r, Record::Feedback { unread: true, .. }))
.count();
    Ok(Report{records,new_feedback,notes,steps,disclosure:"Local weighted checklist percentage, truncated to 0.01%; exact numerator/denominator retained. Does not set scheduling progress. Locations are metadata only; no external file/network access. SAM JSON keeps the detail records. XER carries supported document metadata and links.".into()})
}
