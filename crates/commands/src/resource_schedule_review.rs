//! Approval boundary for inputs owned by Resource Dependent scheduling.
use sam_domain::workspace::ProjectDocument;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub const REVIEW_REQUIRED: &str = "Resource Dependent changes and standalone Schedule require Preview and Commit: use workspace preview-resources / commit-resources (or lan preview-resources / commit-resources); reviewed network edits may use preview-network / commit-network";

pub fn contains_rd(doc: &ProjectDocument) -> bool {
    doc.input.activities.iter().any(|a| a.activity_type == "resource_dependent")
}

// Compare the owned data rather than maintain a fragile list of command aliases.
// Unrelated Task/enterprise edits remain on their existing routes.
fn inputs(doc: &ProjectDocument) -> Value {
    let activities: Vec<_> = doc.input.activities.iter()
.filter(|a| a.activity_type == "resource_dependent").collect();
    if activities.is_empty() { return Value::Null; }
    let ids: BTreeSet<_> = activities.iter().map(|a| a.id.as_str()).collect();
    let resource_ids: BTreeSet<_> = activities.iter().flat_map(|a| a.resources.iter())
.filter_map(|r| r.get("resource_id").and_then(Value::as_str)).collect();
    let resources: Vec<_> = doc.resource_directory.iter()
.filter(|r| resource_ids.contains(r.id.as_str())).collect();
    let calendar_ids: BTreeSet<_> = activities.iter().map(|a| a.calendar.as_str())
.chain(resources.iter().filter_map(|r| r.calendar_id.as_deref())).collect();
    let calendars: Vec<_> = doc.input.calendars()
.filter(|c| calendar_ids.contains(c.id.as_str())).collect();
    let relationships: Vec<_> = doc.input.relationships.iter()
.filter(|r| ids.contains(r.predecessor.as_str()) || ids.contains(r.successor.as_str())).collect();
    json!({"activities":activities,"resources":resources,"calendars":calendars,
        "relationships":relationships,"project":doc.input.project,"settings":doc.settings})
}

pub(crate) fn require_review(before: &ProjectDocument, after: &ProjectDocument) -> Result<(), String> {
    if inputs(before) != inputs(after) { return Err(REVIEW_REQUIRED.into()); }
    Ok(())
}

pub const GROUP_REVIEW_REQUIRED: &str = "Resource Dependent group Schedule or options changes require per-project review: use workspace preview-resources / commit-resources (or lan preview-resources / commit-resources) with changes: [] and schedule: true for each project; group options changes are outside this RD profile";
