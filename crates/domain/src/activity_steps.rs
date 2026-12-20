//! Bounded local step values; never used to infer scheduling progress.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The persisted envelope is versioned so future rows can remain opaque.
pub const RECORD_KIND: &str = "sam_activity_step_v1";

/// Validate known records without interpreting or discarding future records.
/// Local steps cannot coexist with a retained source until exchange is proved.
pub fn validate_records(
    records: &[serde_json::Value],
    activity_ids: &BTreeSet<String>,
    source_backed: bool,
) -> Result<(), String> {
    if source_backed && !records.is_empty() {
        return Err("Local steps cannot be combined with retained source schedule".into());
    }
    let mut known = Vec::new();
    for record in records {
        if record.get("kind").and_then(serde_json::Value::as_str) == Some(RECORD_KIND) {
            known.push(read_record(record)?);
        }
    }
    validate_steps(&known, activity_ids)
}

/// Editing requires every row to be understood, preventing loss of unknown references.
pub fn editable_records(
    records: &[serde_json::Value],
    activity_ids: &BTreeSet<String>,
    source_backed: bool,
) -> Result<Vec<ActivityStep>, String> {
    if source_backed {
        return Err("Editing local steps on a source-backed project is unavailable".into());
    }
    validate_records(records, activity_ids, source_backed)?;
    records.iter().map(read_record).collect()
}

pub fn validate_document(doc: &crate::workspace::ProjectDocument) -> Result<(), String> {
    let ids = doc.input.activities.iter().map(|a| a.id.clone()).collect();
    validate_records(&doc.activity_steps, &ids, doc.source_xer.is_some())
}

pub fn edit_document(doc: &crate::workspace::ProjectDocument) -> Result<Vec<ActivityStep>, String> {
    let ids = doc.input.activities.iter().map(|a| a.id.clone()).collect();
    editable_records(&doc.activity_steps, &ids, doc.source_xer.is_some())
}

/// Read-only local checklist counts. These do not represent schedule progress.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StepSummary {
    pub activity_id: String,
    pub completed: usize,
    pub total: usize,
}

pub fn summarize_document(doc: &crate::workspace::ProjectDocument) -> Result<Vec<StepSummary>, String> {
    let steps = edit_document(doc)?;
    let mut counts = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    for step in &steps {
        let count = counts.entry(&step.activity_id).or_default();
        count.1 += 1;
        count.0 += usize::from(step.completed);
    }
    Ok(doc.input.activities.iter().map(|activity| {
        let (completed, total) = counts.get(activity.id.as_str()).copied().unwrap_or_default();
        StepSummary { activity_id: activity.id.clone(), completed, total }
    }).collect())
}

fn read_record(record: &serde_json::Value) -> Result<ActivityStep, String> {
    let mut object = record
.as_object()
.cloned()
.ok_or("Unrecognized step record; original retained")?;
    if object
.remove("kind")
.and_then(|v| v.as_str().map(str::to_owned))
.as_deref()
        != Some(RECORD_KIND)
    {
        return Err("Unrecognized step record; original retained".into());
    }
    serde_json::from_value(serde_json::Value::Object(object))
.map_err(|_| "Malformed step record; original retained".into())
}

pub fn write_record(step: &ActivityStep) -> Result<serde_json::Value, String> {
    step.validate()?;
    let mut object = serde_json::to_value(step)
.map_err(|e| e.to_string())?
.as_object()
.cloned()
.ok_or("Could not encode step")?;
    object.insert("kind".into(), RECORD_KIND.into());
    Ok(serde_json::Value::Object(object))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityStep {
    pub activity_id: String,
    pub id: String,
    pub name: String,
    pub completed: bool,
    /// The step's description: The standard behaviour keeps one per step (TASKPROC proc_descr in XER, the ActivityStep
    /// Description in XML) as HTML, edited with the Steps tab's Modify, printed with Print and copied with Copy.
    /// SAM keeps the sanitizer's canonical HTML (`description`). Absent when empty, so every step saved before the
    /// field serializes exactly as before.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// A step description in the form SAM keeps it: empty, or the rich-text sanitizer's canonical HTML (the standard behaviour keeps
/// step descriptions as HTML memos). A plain text becomes one paragraph. Refused when the sanitizer refuses it.
pub fn description(text: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let html = if text.trim_start().starts_with('<') { text.to_owned() } else { crate::rich_text::from_plain(text) };
    crate::rich_text::sanitize(&html).map_err(|e| format!("Step description: {e}"))
}

/// Every stored step description (plain and weighted steps) is empty or canonical safe HTML, so XER and XML exports
/// write it as the standard behaviour keeps it and nothing unsafe reaches the standard behaviour.
pub fn check_description(text: &str) -> Result<(), String> {
    if text.is_empty() || crate::rich_text::is_canonical(text) {
        Ok(())
    } else {
        Err("A step description is kept as cleaned formatted text (HTML); edit it with Modify on the Steps tab".into())
    }
}

impl ActivityStep {
    pub fn validate(&self) -> Result<(), String> {
        crate::workspace::check_saved_compat_id(&self.activity_id)?;
        crate::expenses::identity(&self.id).map_err(
            |_| "Step ID must use 1-40 ASCII letters, digits, dots, underscores or hyphens",
)?;
        if self.name.is_empty()
            || self.name.trim() != self.name
            || self.name.len() > 256
            || self.name.chars().any(char::is_control)
        {
            return Err(
                "Step name requires 1-256 bytes, no outer whitespace or control characters".into(),
);
        }
        check_description(&self.description)
    }
}

/// Checks exact activity references and case-insensitive local step uniqueness.
/// The input order is retained and carries the intended display order.
pub fn validate_steps(
    steps: &[ActivityStep],
    activity_ids: &BTreeSet<String>,
) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for step in steps {
        step.validate()?;
        if !activity_ids.contains(&step.activity_id) {
            return Err("Step references unknown Activity ID".into());
        }
        if !ids.insert((step.activity_id.clone(), step.id.to_ascii_lowercase())) {
            return Err("Duplicate step ID within activity (ignoring case)".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(activity: &str, id: &str) -> ActivityStep {
        ActivityStep {
            activity_id: activity.into(),
            id: id.into(),
            name: "Inspect".into(),
            completed: false,
            description: String::new(),
        }
    }

    #[test]
    fn a_step_description_is_kept_as_reference_html_and_older_records_are_unchanged() {
        // A record saved before the field reads with no description and writes back byte for byte.
        let old = r#"{"activity_id":"A","completed":false,"id":"S1","kind":"sam_activity_step_v1","name":"Inspect"}"#;
        let value: serde_json::Value = serde_json::from_str(old).unwrap();
        let read = read_record(&value).unwrap();
        assert_eq!(read, step("A", "S1"));
        assert_eq!(serde_json::to_string(&write_record(&read).unwrap()).unwrap(), old);
        // A description is the sanitizer's canonical HTML; plain text becomes a paragraph; empty stays empty.
        assert_eq!(description("Check the torque").unwrap(), "<p>Check the torque</p>");
        assert_eq!(description("  ").unwrap(), "");
        let mut with = step("A", "S1");
        with.description = description("<p>Bolts <b>tight</b><script>x()</script></p>").unwrap();
        assert_eq!(with.description, "<p>Bolts <strong>tight</strong></p>");
        let written = write_record(&with).unwrap();
        assert_eq!(written["description"], "<p>Bolts <strong>tight</strong></p>");
        assert_eq!(read_record(&written).unwrap(), with);
        // Anything else is refused, so no export carries unsafe or unclean HTML.
        let mut raw = step("A", "S1");
        raw.description = "<p onclick=\"x\">Hi</p>".into();
        assert!(raw.validate().is_err());
        raw.description = "a < b".into();
        assert!(raw.validate().is_err());
    }

    #[test]
    fn references_and_local_identity_are_checked_without_changing_order() {
        let ids = BTreeSet::from(["A".into(), "B".into()]);
        let rows = vec![step("A", "One"), step("A", "Two"), step("B", "One")];
        let original = rows.clone();
        assert!(validate_steps(&rows, &ids).is_ok());
        assert_eq!(rows, original);
        assert!(validate_steps(&[step("A", "One"), step("A", "oNe")], &ids).is_err());
        assert!(validate_steps(&[step("missing", "One")], &ids).is_err());
        assert!(validate_steps(&[step("A", "")], &ids).is_err());
        let mut invalid = step("A", "one");
        invalid.name = " bad ".into();
        assert!(validate_steps(&[invalid], &ids).is_err());
    }

    #[test]
    fn serialization_preserves_manual_completion_and_rejects_unknown_fields() {
        let mut value = step("A", "S1");
        value.completed = true;
        let encoded = serde_json::to_value(&value).unwrap();
        assert_eq!(
            serde_json::from_value::<ActivityStep>(encoded.clone()).unwrap(),
            value
);
        let mut future = encoded;
        future["weight"] = serde_json::json!(10);
        assert!(serde_json::from_value::<ActivityStep>(future).is_err());
    }

    #[test]
    fn future_records_are_preserved_but_block_editing_and_source_mix() {
        let ids = BTreeSet::from(["A".into()]);
        let known = write_record(&step("A", "one")).unwrap();
        let future = serde_json::json!({"kind":"future_step", "activity_id":"A", "extra":[1,2]});
        let records = vec![known.clone(), future.clone()];
        assert!(validate_records(&records, &ids, false).is_ok());
        assert!(editable_records(&records, &ids, false).is_err());
        assert_eq!(records[1], future);
        assert!(validate_records(&records, &ids, true).is_err());
        assert!(editable_records(&[], &ids, true).is_err());
        assert_eq!(
            editable_records(&[known.clone()], &ids, false).unwrap(),
            vec![step("A", "one")]
);
        let mut malformed = known;
        malformed["extra"] = serde_json::json!(true);
        assert!(validate_records(&[malformed], &ids, false).is_err());
    }
}
