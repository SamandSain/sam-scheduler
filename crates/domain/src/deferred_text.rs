//! The placeholder a deferred open (N32 / N33) puts in place of each notebook and feedback text, and the one check every
//! store runs before it keeps a project: a state that still holds a placeholder is refused, whatever command, route or
//! session built it, so a placeholder can never be stored.
use crate::workspace::ProjectDocument;

/// What a deferred open shows in place of a text it left out. Valid for every text field it replaces.
pub const NOT_LOADED: &str = "[Not loaded: large text data field]";

pub const REFUSAL: &str = "This project still holds placeholders for large text data fields that were left out of a deferred open. Read the whole project first; nothing was saved.";

/// Whether any notebook or feedback text of the document is the placeholder.
pub fn present(doc: &ProjectDocument) -> bool {
    let is_placeholder = |row: &serde_json::Value, kind: &str| {
        row.get("kind").and_then(serde_json::Value::as_str) == Some(kind)
            && row.get("text").and_then(serde_json::Value::as_str) == Some(NOT_LOADED)
    };
    doc.activity_notes.iter().any(|r| is_placeholder(r, crate::activity_notebook::RECORD_KIND))
        || doc.activity_details.iter().any(|r| is_placeholder(r, "sam_activity_feedback_v1"))
}

/// `Err` with the refusal when the document holds a placeholder.
pub fn require_none(doc: &ProjectDocument) -> Result<(), String> {
    if present(doc) { Err(REFUSAL.into()) } else { Ok(()) }
}
