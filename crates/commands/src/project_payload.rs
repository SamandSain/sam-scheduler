//! Revision-bound detail reads. Provider responses never stand in for an editable ProjectState.
//!
//! A shared open with Large text data fields on demand (N33's `application.defer_large_text`) sends a deferred
//! revision: the project with each notebook and feedback text replaced by `NOT_LOADED`, plus the `Deferral` that
//! names every object whose text was left out. The desktop reads each object through `Request` when a planner
//! opens it, and refuses edits, exports and every whole-project command until a full read replaces the deferred
//! one, so a placeholder can never be saved, copied or exported. Identity, calendars (every schedule and date
//! projection consumes them), activities, assignments and record flags (New Feedback counts) stay in the open.
use sam_domain::{
    activity_details::{self, Record},
    activity_notebook::{self, ActivityNote},
    schedule::Calendar,
    workspace::{ProjectDocument, ProjectState},
};
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;

/// Accept and Content-Type of a shared open that may defer large text (`DeferredRevision`). A server that does not
/// know it, or an account whose preference is off, answers with the ordinary full read.
pub const PROJECT_DEFERRED_MEDIA_TYPE: &str = "application/vnd.sam.project-deferred.v1+json";

/// What a deferred open shows in place of a text it left out. Valid for every text field it replaces.
/// Why a deferred open refuses to edit, calculate or save (standalone and shared).
pub const DEFERRED_REFUSAL: &str = "Large text data fields are still on demand in this open, so nothing can be edited, calculated or saved from it. Read the whole project first; nothing was changed.";

pub use sam_domain::deferred_text::NOT_LOADED;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub expected_revision: i64,
    pub object: Object,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Object {
    Calendar { id: String },
    Notebook { activity_id: String },
    ResourceFeedback { activity_id: String },
    ResourceNotes { resource_id: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Content {
    Calendar(Calendar),
    Notebook(Vec<ActivityNote>),
    ResourceFeedback(Vec<Record>),
    /// A resource's notes and the form they are in, so API clients and the desktop render each correctly.
    ResourceNotes(ResourceNotes),
}

/// The form of a resource's notes text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotesFormat {
    /// Safe HTML from the rich-text sanitizer: a source's retained RSRC.rsrc_notes (N32).
    Html,
    /// Plain text with line breaks: the notes SAM keeps on its own resources (X11).
    Text,
}

/// `text` is empty when the resource has no notes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceNotes {
    pub format: NotesFormat,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Payload {
    pub version: u32,
    pub project_id: String,
    pub revision: i64,
    pub object: Object,
    pub content: Content,
}

/// Standalone reads share the same revision check as the server. Current SQLite revisions
/// materialize the whole document. X2 may supply the addressed object without that read.
#[cfg(feature = "local-store")]
pub fn read(
    workspace: &sam_storage::Workspace,
    project_id: &str,
    request: &Request,
) -> Result<Payload, String> {
    let head = workspace.load(project_id)?;
    materialized(&head.state.document, head.revision, request)
}

pub fn materialized(
    doc: &ProjectDocument,
    revision: i64,
    request: &Request,
) -> Result<Payload, String> {
    if request.version != VERSION {
        return Err("Unsupported project detail request version".into());
    }
    if request.expected_revision != revision {
        return Err(format!(
            "Project moved to revision {revision}. Reopen before loading details."
));
    }
    let activity = |id: &str| {
        doc.input
.activities
.iter()
.any(|a| a.id == id)
.then_some(())
.ok_or_else(|| "Activity not found in the project".to_owned())
    };
    let project = doc.input.project.id.as_str();
    let content = match &request.object {
        Object::Calendar { id } => {
            let calendar = doc
.input
.calendar_by_id(id)
.ok_or("Calendar not found in the project")?;
            Content::Calendar(calendar.clone())
        }
        Object::Notebook { activity_id } => {
            activity(activity_id)?;
            Content::Notebook(match &doc.source_xer {
                // An imported project's notebook is its retained TASKMEMO (local notes cannot sit beside it). A
                // Microsoft Project or SDEF projection is not a source: its notes are local records (X11).
                // Once an edit adopted the file the typed notes are the notebook.
                Some(source) if doc.has_compat_source() && doc.activity_notes.is_empty() => sam_exchange::source_details::notebook(source, project, activity_id)?,
                _ => activity_notebook::edit_document(doc)?
.into_iter()
.filter(|row| row.activity_id == *activity_id)
.collect(),
            })
        }
        Object::ResourceFeedback { activity_id } => {
            activity(activity_id)?;
            let local: Vec<Record> = activity_details::read(doc)?.into_iter()
.filter(|row| matches!(row, Record::Feedback { activity_id: id, .. } if id == activity_id))
.collect();
            // An imported project: the retained TASKNOTE/TASKFDBK texts first, then entries added in SAM. A retained
            // text that SAM already holds as the same entry is shown once. A Microsoft Project or SDEF projection
            // (not a source) has no retained feedback.
            let mut rows = match &doc.source_xer {
                Some(source) if doc.has_compat_source() => sam_exchange::source_details::feedback(source, project, activity_id)?
.into_iter()
.filter(|retained| !local.iter().any(|row| matches!((row, retained),
                        (Record::Feedback { direction: a, text: x, .. }, Record::Feedback { direction: b, text: y, .. }) if a == b && x == y)))
.collect(),
                _ => Vec::new(),
            };
            rows.extend(local);
            Content::ResourceFeedback(rows)
        }
        // N32: a source that retains resource records keeps each resource's notes in its RSRC.rsrc_notes, read
        // decision,), the resource's notes as SAM keeps them (plain text; an empty string when it has none).
        // SetResourceNotes refuses on a source that retains RSRC rows (require_resource_directory_edit).
        Object::ResourceNotes { resource_id } => Content::ResourceNotes(match &doc.source_xer {
            Some(source) if doc.has_compat_source() && sam_exchange::source_details::retains_resources(source)? => ResourceNotes {
                format: NotesFormat::Html,
                text: sam_exchange::source_details::resource_notes(source, resource_id)?,
            },
            _ => {
                let resource = doc
.resource_directory
.iter()
.find(|r| r.id == *resource_id)
.ok_or("Resource not found in the project")?;
                ResourceNotes { format: NotesFormat::Text, text: resource.notes.clone().unwrap_or_default() }
            }
        }),
    };
    Ok(Payload {
        version: VERSION,
        project_id: doc.input.project.id.clone(),
        revision,
        object: request.object.clone(),
        content,
    })
}

/// The objects whose text a deferred open left out, pinned to one project revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deferral {
    pub version: u32,
    pub project_id: String,
    pub revision: i64,
    /// In project order: each activity's notebook, then each activity's feedback.
    pub objects: Vec<Deferred>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deferred {
    pub object: Object,
    /// Bytes of text withheld (the original text and formatted HTML).
    pub bytes: u64,
}

impl Deferral {
    pub fn pending(&self, object: &Object) -> bool {
        self.objects.iter().any(|deferred| deferred.object == *object)
    }

    pub fn bytes(&self) -> u64 {
        self.objects.iter().map(|deferred| deferred.bytes).sum()
    }

    /// The request that reads one deferred object at this revision.
    pub fn request(&self, object: &Object) -> Result<Request, String> {
        if !self.pending(object) {
            return Err("That detail was not deferred in this open".into());
        }
        Ok(Request { version: VERSION, expected_revision: self.revision, object: object.clone() })
    }

    /// A payload answers this deferral only when it is for the same project, revision and object.
    pub fn accepts(&self, payload: &Payload) -> Result<(), String> {
        if payload.version != VERSION || payload.project_id != self.project_id || payload.revision != self.revision
            || !self.pending(&payload.object)
        {
            return Err("The server answered for a different project, revision or detail. Refresh before reading it again.".into());
        }
        let matches = matches!(
            (&payload.object, &payload.content),
            (Object::Notebook { .. }, Content::Notebook(_)) | (Object::ResourceFeedback { .. }, Content::ResourceFeedback(_))
);
        if !matches {
            return Err("The server answered with a different kind of detail. Refresh before reading it again.".into());
        }
        Ok(())
    }
}

/// A deferred shared open, as the server sends it with `PROJECT_DEFERRED_MEDIA_TYPE`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeferredRevision {
    pub revision: i64,
    pub state: ProjectState,
    pub large_text: Deferral,
}

/// Replace each local notebook text and feedback text with `NOT_LOADED` and say which objects were left out.
/// A retained source is never changed (its bytes are the original input); its notebook and feedback are read
/// on demand from it anyway. Rows SAM does not recognize, and empty texts, stay as they are.
pub fn defer(doc: &mut ProjectDocument, revision: i64) -> Deferral {
    let mut objects: Vec<Deferred> = Vec::new();
    let mut add = |object: Object, bytes: usize| match objects.iter_mut().find(|d| d.object == object) {
        Some(found) => found.bytes += bytes as u64,
        None => objects.push(Deferred { object, bytes: bytes as u64 }),
    };
    for row in &mut doc.activity_notes {
        if row.get("kind").and_then(serde_json::Value::as_str) != Some(activity_notebook::RECORD_KIND) {
            continue;
        }
        let Some(activity) = row.get("activity_id").and_then(serde_json::Value::as_str).map(str::to_owned) else { continue };
        let Some(object) = row.as_object_mut() else { continue };
        let text = object.get("text").and_then(serde_json::Value::as_str).map_or(0, str::len);
        let html = object.get("html").and_then(serde_json::Value::as_str).map_or(0, str::len);
        if text + html == 0 {
            continue;
        }
        // A plain placeholder: a formatted note's HTML goes too, so the row stays a valid (plain) note.
        object.insert("text".into(), NOT_LOADED.into());
        object.remove("html");
        add(Object::Notebook { activity_id: activity }, text + html);
    }
    for row in &mut doc.activity_details {
        if row.get("kind").and_then(serde_json::Value::as_str) != Some("sam_activity_feedback_v1") {
            continue;
        }
        let Some(activity) = row.get("activity_id").and_then(serde_json::Value::as_str).map(str::to_owned) else { continue };
        let Some(object) = row.as_object_mut() else { continue };
        let text = object.get("text").and_then(serde_json::Value::as_str).map_or(0, str::len);
        if text == 0 {
            continue;
        }
        object.insert("text".into(), NOT_LOADED.into());
        add(Object::ResourceFeedback { activity_id: activity }, text);
    }
    Deferral { version: VERSION, project_id: doc.input.project.id.clone(), revision, objects }
}
