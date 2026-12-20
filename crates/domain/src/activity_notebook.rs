//! Local plain-text activity notebook values; not exchange records.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const RECORD_KIND: &str = "sam_activity_note_v1";

pub fn validate_document(doc: &crate::workspace::ProjectDocument) -> Result<(), String> {
    let ids = doc.input.activities.iter().map(|a| a.id.clone()).collect();
    validate_records(&doc.activity_notes, &ids, false)
}

pub fn edit_document(doc: &crate::workspace::ProjectDocument) -> Result<Vec<ActivityNote>, String> {
    let ids = doc.input.activities.iter().map(|a| a.id.clone()).collect();
    editable_records(&doc.activity_notes, &ids, false)
}

/// Validate known rows while retaining unknown future rows untouched.
pub fn validate_records(
    records: &[serde_json::Value],
    ids: &BTreeSet<String>,
    source_backed: bool,
) -> Result<(), String> {
    if source_backed && !records.is_empty() {
        return Err("Local notes cannot be combined with retained source schedule".into());
    }
    let mut known = Vec::new();
    for record in records {
        if record.get("kind").and_then(serde_json::Value::as_str) == Some(RECORD_KIND) {
            known.push(read_record(record)?);
        }
    }
    validate_notes(&known, ids)
}

/// Any unknown row blocks editing because its references are not understood.
pub fn editable_records(
    records: &[serde_json::Value],
    ids: &BTreeSet<String>,
    source_backed: bool,
) -> Result<Vec<ActivityNote>, String> {
    if source_backed {
        return Err("Editing local notes on a source-backed project is unavailable".into());
    }
    validate_records(records, ids, false)?;
    records.iter().map(read_record).collect()
}

pub fn read_record(record: &serde_json::Value) -> Result<ActivityNote, String> {
    let mut object = record
.as_object()
.cloned()
.ok_or("Unrecognized note record; original retained")?;
    if object
.remove("kind")
.and_then(|v| v.as_str().map(str::to_owned))
.as_deref()
        != Some(RECORD_KIND)
    {
        return Err("Unrecognized note record; original retained".into());
    }
    serde_json::from_value(serde_json::Value::Object(object))
.map_err(|_| "Malformed note record; original retained".into())
}

pub fn write_record(note: &ActivityNote) -> Result<serde_json::Value, String> {
    note.validate()?;
    let mut object = serde_json::to_value(note)
.map_err(|e| e.to_string())?
.as_object()
.cloned()
.ok_or("Could not encode note")?;
    object.insert("kind".into(), RECORD_KIND.into());
    Ok(serde_json::Value::Object(object))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityNote {
    pub activity_id: String,
    pub topic_id: String,
    pub topic: String,
    /// Plain text. For a formatted note this is the plain view of `html`, kept so
    /// reports, search and comparison keep reading one field.
    pub text: String,
    /// Formatted note: canonical safe HTML from `rich_text::sanitize`. Absent for a plain note.
    /// A SAM build older than the rich-text increment refuses a project that has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
}

impl ActivityNote {
    /// A formatted note from any HTML: cleaned by the sanitizer, with its plain view as `text`.
    pub fn rich(activity_id: &str, topic_id: &str, topic: &str, html: &str) -> Result<Self, String> {
        let html = crate::rich_text::sanitize(html)?;
        let note = Self {
            activity_id: activity_id.into(),
            topic_id: topic_id.into(),
            topic: topic.into(),
            text: crate::rich_text::to_plain(&html),
            html: Some(html),
        };
        note.validate()?;
        Ok(note)
    }
    pub fn validate(&self) -> Result<(), String> {
        crate::workspace::check_saved_compat_id(&self.activity_id).map_err(|_| "Invalid Activity ID")?;
        crate::expenses::identity(&self.topic_id).map_err(|_| "Invalid topic ID")?;
        if self.topic.is_empty()
            || self.topic.trim() != self.topic
            || self.topic.len() > 256
            || self.topic.chars().any(char::is_control)
        {
            return Err(
                "Topic requires 1-256 bytes without outer whitespace or control characters".into(),
);
        }
        if self.text.len() > 65_536
            || self
.text
.chars()
.any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
        {
            return Err(
                "Note exceeds 65536 bytes or contains unsupported control characters".into(),
);
        }
        if let Some(html) = &self.html {
            if html.len() > crate::rich_text::MAX_HTML_BYTES || !crate::rich_text::is_canonical(html) {
                return Err("Formatted note must be clean HTML of at most 65536 bytes".into());
            }
            if self.text != crate::rich_text::to_plain(html) {
                return Err("Formatted note text must be the plain view of its HTML".into());
            }
        }
        Ok(())
    }
}

pub fn validate_notes(
    notes: &[ActivityNote],
    activity_ids: &BTreeSet<String>,
) -> Result<(), String> {
    let mut keys = BTreeSet::new();
    for note in notes {
        note.validate()?;
        if !activity_ids.contains(&note.activity_id) {
            return Err("Note references unknown Activity ID".into());
        }
        if !keys.insert((note.activity_id.clone(), note.topic_id.to_ascii_lowercase())) {
            return Err("Duplicate topic ID within activity (ignoring case)".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(activity: &str, id: &str) -> ActivityNote {
        ActivityNote {
            activity_id: activity.into(),
            topic_id: id.into(),
            topic: "Safety".into(),
            text: "Line one\nÉtage two".into(),
            html: None,
        }
    }

    #[test]
    fn formatted_notes_keep_clean_html_and_a_matching_plain_view() {
        let rich = ActivityNote::rich("A", "one", "Safety", "<p onclick=\"x\">Wear <b>boots</b><script>x()</script></p>").unwrap();
        assert_eq!(rich.html.as_deref(), Some("<p>Wear <strong>boots</strong></p>"));
        assert_eq!(rich.text, "Wear boots");
        let value = write_record(&rich).unwrap();
        assert_eq!(value["html"], "<p>Wear <strong>boots</strong></p>");
        let plain = write_record(&note("A", "two")).unwrap();
        assert!(plain.get("html").is_none(), "a plain note writes no html field");
        let mut dirty = rich.clone();
        dirty.html = Some("<p onclick=\"x\">no</p>".into());
        assert!(dirty.validate().is_err());
        let mut mismatch = rich;
        mismatch.text = "something else".into();
        assert!(mismatch.validate().is_err());
    }

    #[test]
    fn notes_validate_references_identity_and_text_without_mutation() {
        let ids = BTreeSet::from(["A".into(), "B".into()]);
        let rows = vec![note("A", "one"), note("B", "ONE")];
        let original = rows.clone();
        assert!(validate_notes(&rows, &ids).is_ok());
        assert_eq!(rows, original);
        assert!(validate_notes(&[note("A", "one"), note("A", "ONE")], &ids).is_err());
        assert!(validate_notes(&[note("missing", "one")], &ids).is_err());
        let mut bad = note("A", "one");
        bad.text.push('\0');
        assert!(bad.validate().is_err());
        bad.text = "x".repeat(65_537);
        assert!(bad.validate().is_err());
        bad.text.clear();
        bad.topic = " bad ".into();
        assert!(bad.validate().is_err());
    }

    #[test]
    fn note_encoding_rejects_unrecognized_fields() {
        let row = note("A", "one");
        let mut value = serde_json::to_value(&row).unwrap();
        assert_eq!(
            serde_json::from_value::<ActivityNote>(value.clone()).unwrap(),
            row
);
        value["future"] = serde_json::json!(true);
        assert!(serde_json::from_value::<ActivityNote>(value).is_err());
    }

    #[test]
    fn opaque_and_source_rows_are_fail_closed() {
        let ids = BTreeSet::from(["A".into()]);
        let known = write_record(&note("A", "one")).unwrap();
        let unknown = serde_json::json!({"kind":"future", "refs":["A"]});
        let rows = vec![known.clone(), unknown.clone()];
        assert!(validate_records(&rows, &ids, false).is_ok());
        assert!(editable_records(&rows, &ids, false).is_err());
        assert_eq!(rows[1], unknown);
        assert!(validate_records(&rows, &ids, true).is_err());
        assert!(editable_records(&[], &ids, true).is_err());
        assert_eq!(
            editable_records(&[known.clone()], &ids, false).unwrap(),
            vec![note("A", "one")]
);
        let mut malformed = known;
        malformed["future"] = serde_json::json!(true);
        assert!(validate_records(&[malformed], &ids, false).is_err());
    }
}
