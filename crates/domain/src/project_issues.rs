//! Local project-issue input primitive. No mapping or persistence is implied.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const RECORD_KIND: &str = "sam_project_issue_v1";

pub fn validate_document(doc: &crate::workspace::ProjectDocument) -> Result<(), String> {
    let known = doc
.project_issues
.iter()
.filter(|r| r.get("kind").and_then(serde_json::Value::as_str) == Some(RECORD_KIND))
.map(read_record)
.collect::<Result<Vec<_>, _>>()?;
    validate_issues(&known)?;
    for issue in &known {
        if issue.owner_resource_id.as_ref().is_some_and(|id| !doc.resource_directory.iter().any(|r| &r.id == id)) {
            return Err("Issue owner must reference a saved project resource".into());
        }
        for id in &issue.activity_ids {
            if !doc.input.activities.iter().any(|a| &a.id == id) {
                return Err("Issue activity link must reference an activity in this project".into());
            }
        }
        // A WBS delete or resource removal never drops an issue's link silently: the change is refused and names the issue.
        if let Some(wbs) = &issue.tracking.wbs_id {
            if !doc.input.wbs.iter().any(|w| &w.id == wbs) {
                return Err(format!("Project issue {} links WBS {wbs}, which is not in this project; change the issue first", issue.id));
            }
        }
        if let Some(resource) = &issue.tracking.resource_id {
            if !doc.resource_directory.iter().any(|r| &r.id == resource) {
                return Err(format!("Project issue {} links resource {resource}, which is not a saved project resource; change the issue first", issue.id));
            }
        }
    }
    Ok(())
}

/// Issue history only grows: every note the stored issue has is kept, unchanged and in order, at the front
/// of the replacement's notes (UI-06; SAM's rule, unverified against the expected result).
pub fn require_history_kept(before: &ProjectIssue, after: &ProjectIssue) -> Result<(), String> {
    let old = &before.tracking.history;
    let new = &after.tracking.history;
    if new.len() < old.len() || new[..old.len()] != old[..] {
        return Err(format!("Issue {} history notes are added, never edited or removed", before.id));
    }
    Ok(())
}

pub fn edit_document(doc: &crate::workspace::ProjectDocument) -> Result<Vec<ProjectIssue>, String> {
    validate_document(doc)?;
    doc.project_issues.iter().map(read_record).collect()
}

fn read_record(record: &serde_json::Value) -> Result<ProjectIssue, String> {
    let mut object = record
.as_object()
.cloned()
.ok_or("Unrecognized issue record; original retained")?;
    if object
.remove("kind")
.and_then(|v| v.as_str().map(str::to_owned))
.as_deref()
        != Some(RECORD_KIND)
    {
        return Err("Unrecognized issue record; original retained".into());
    }
    serde_json::from_value(serde_json::Value::Object(object))
.map_err(|_| "Malformed issue record; original retained".into())
}

/// A single activity delete or Activity ID change cannot follow an unrecognized issue
/// record's links, so both are refused while one exists, as renumber and cut are in
/// `remap_activity_links`.
pub fn require_followable_links(doc: &crate::workspace::ProjectDocument, deleting: bool) -> Result<(), String> {
    if doc.project_issues.iter().any(|record| read_record(record).is_err()) {
        return Err(if deleting {
            "Activities cannot be deleted while unrecognized issue records exist; issue data remains unchanged"
        } else {
            "Activity IDs cannot change while unrecognized issue records exist; issue data remains unchanged"
        }
.into());
    }
    Ok(())
}

/// Deleting an activity never drops a project issue's link silently: while an issue still
/// links it, the delete refuses and names the issue to change.
pub fn require_activity_unlinked(doc: &crate::workspace::ProjectDocument, activity: &str) -> Result<(), String> {
    for record in &doc.project_issues {
        if let Ok(issue) = read_record(record) {
            if issue.activity_ids.iter().any(|id| id == activity) {
                return Err(format!("Remove activity {activity} from project issue {} before deleting it", issue.id));
            }
        }
    }
    Ok(())
}

/// Carry issue activity links with activities whose IDs change together (renumber,
/// or a cut that moves activities). Only links named in `moved` change; every other
/// stored value stays byte-identical. Unrecognized issue records refuse the change,
/// because their links cannot be followed.
pub fn remap_activity_links(
    doc: &mut crate::workspace::ProjectDocument,
    moved: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    for record in &mut doc.project_issues {
        let issue = read_record(record).map_err(|_| {
            "Activity IDs cannot change while unrecognized issue records exist; issue data remains unchanged".to_string()
        })?;
        if !issue.activity_ids.iter().any(|id| moved.contains_key(id)) {
            continue;
        }
        let links = record
.get_mut("activity_ids")
.and_then(serde_json::Value::as_array_mut)
.ok_or("Malformed issue record; original retained")?;
        for link in links {
            if let Some(new) = link.as_str().and_then(|id| moved.get(id)) {
                *link = new.clone().into();
            }
        }
    }
    Ok(())
}

pub fn write_record(issue: &ProjectIssue) -> Result<serde_json::Value, String> {
    issue.validate()?;
    let mut value = serde_json::to_value(issue).map_err(|e| e.to_string())?;
    value
.as_object_mut()
.ok_or("Could not encode issue")?
.insert("kind".into(), RECORD_KIND.into());
    Ok(value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueStatus {
    Open,
    Closed,
    OnHold,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssuePriority { Low, #[default] Normal, High }
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectIssue {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: IssueStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_resource_id: Option<String>,
    #[serde(default, skip_serializing_if="normal_priority")]
    pub priority: IssuePriority,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_ids: Vec<String>,
    /// Who identified the issue (CONTROLS-009/010): a plain name, written to PROJISSU.add_by_name.
    /// Absent on records saved before this field existed, which keeps their bytes unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identified_by: Option<String>,
    /// The date the issue was identified, `YYYY-MM-DD` (PROJISSU.add_date). A threshold check stamps the
    /// day it ran; SAM's own choice, unverified against an installed Monitor Thresholds run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_identified: Option<String>,
    /// UI-06: the WBS, resource, threshold parameter and Tracking layout an issue points to, and its history
    /// notes. Older records omit it and stay byte-identical while it is empty.
    #[serde(default, skip_serializing_if = "IssueTracking::is_empty")]
    pub tracking: IssueTracking,
}

/// Most history notes one issue keeps (a SAM bound, not a measured limit).
pub const MAX_ISSUE_NOTES: usize = 1000;

/// One dated history note on an issue (Issue History, UI-06). Notes are added, never edited or removed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssueNote {
    /// Local date and time the note was added, `YYYY-MM-DD HH:MM`.
    pub at: String,
    /// The SAM user or account that added it.
    pub by: String,
    pub text: String,
}

/// The issue's own links beyond activities (UI-06, from the standard help, to be confirmed by the interface
/// it with, plus its history notes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssueTracking {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<String>,
    /// A `thresholds::Parameter` name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_parameter: Option<String>,
    /// A Tracking layout name; the layout may since have been deleted, and the issue keeps the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracking_layout: Option<String>,
    /// The standard Details tab boxes (capplan C04 c04-issues-details-filled; PROJISSU lo_parm_value / hi_parm_value /
    /// issue_value): what a planner typed for Lower Threshold, Upper Threshold and Actual Value. A generated issue
    /// shows its threshold record's values instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lower_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upper_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_value: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<IssueNote>,
}

impl IssueTracking {
    pub fn is_empty(&self) -> bool { *self == Self::default() }

    fn validate(&self) -> Result<(), String> {
        if let Some(id) = &self.wbs_id { crate::expenses::identity(id).map_err(|_| "Invalid issue WBS link".to_string())?; }
        if let Some(id) = &self.resource_id { crate::expenses::identity(id).map_err(|_| "Invalid issue resource link".to_string())?; }
        if let Some(name) = &self.threshold_parameter { crate::thresholds::Parameter::parse(name)?; }
        for (label, v) in [("Lower Threshold", &self.lower_value), ("Upper Threshold", &self.upper_value), ("Actual Value", &self.actual_value)] {
            if let Some(v) = v {
                if v.is_empty() || v.trim() != v || v.len() > 64 || v.chars().any(char::is_control) {
                    return Err(format!("Issue {label} requires 1-64 bytes without outer whitespace or control characters"));
                }
            }
        }
        if let Some(name) = &self.tracking_layout {
            if name.is_empty() || name.trim() != name || name.len() > 256 || name.chars().any(char::is_control) {
                return Err("Issue Tracking layout name requires 1-256 bytes without outer whitespace or control characters".into());
            }
        }
        if self.history.len() > MAX_ISSUE_NOTES {
            return Err(format!("An issue keeps at most {MAX_ISSUE_NOTES} history notes"));
        }
        for note in &self.history { note.validate()?; }
        Ok(())
    }
}

impl IssueNote {
    pub fn validate(&self) -> Result<(), String> {
        let b = self.at.as_bytes();
        let shape = b.len() == 16 && b[4] == b'-' && b[7] == b'-' && b[10] == b' ' && b[13] == b':'
            && b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7 | 10 | 13) || c.is_ascii_digit());
        if !shape { return Err("Issue note date must be YYYY-MM-DD HH:MM".into()); }
        if self.by.trim().is_empty() || self.by.len() > 256 || self.by.chars().any(char::is_control) {
            return Err("Issue note author requires 1-256 bytes without control characters".into());
        }
        if self.text.trim().is_empty() || self.text.len() > 65_536
            || self.text.chars().any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
        {
            return Err("Issue note text requires 1-65536 bytes without unsupported control characters".into());
        }
        Ok(())
    }
}

fn normal_priority(p:&IssuePriority)->bool { *p==IssuePriority::Normal }
impl ProjectIssue {
    pub fn validate(&self) -> Result<(), String> {
        crate::expenses::identity(&self.id).map_err(|_| "Invalid issue ID".to_string())?;
        if self.title.is_empty()
            || self.title.trim() != self.title
            || self.title.len() > 256
            || self.title.chars().any(char::is_control)
        {
            return Err(
                "Title requires 1-256 bytes without outer whitespace or control characters".into(),
);
        }
        if self.description.len() > 65_536
            || self
.description
.chars()
.any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
        {
            return Err(
                "Description exceeds 65536 bytes or contains unsupported control characters".into(),
);
        }
        if let Some(id) = &self.owner_resource_id { crate::expenses::identity(id)?; }
        if let Some(name) = &self.identified_by {
            if name.is_empty() || name.trim() != name || name.chars().count() > 255 || name.chars().any(char::is_control) {
                return Err(format!("Identified by \"{name}\" needs 1 to 255 characters, no outer spaces and no control characters"));
            }
        }
        if let Some(date) = &self.date_identified {
            crate::risk::check_civil_date("Date identified", date)?;
        }
        let mut seen = BTreeSet::new();
        for id in &self.activity_ids {
            crate::expenses::identity(id)?;
            if !seen.insert(id) { return Err("Duplicate issue activity link".into()); }
        }
        self.tracking.validate()
    }
}

pub fn validate_issues(issues: &[ProjectIssue]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for issue in issues {
        issue.validate()?;
        if !ids.insert(issue.id.to_ascii_lowercase()) {
            return Err("Duplicate issue ID (ignoring case)".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(id: &str) -> ProjectIssue {
        ProjectIssue {
            id: id.into(),
            title: "Access".into(),
            description: "First\nSecond".into(),
            status: IssueStatus::Open,
            owner_resource_id: None, priority: Default::default(), activity_ids: vec![],
            identified_by: None, date_identified: None, tracking: Default::default(),
        }
    }

    #[test]
    fn identified_by_and_date_are_optional_checked_and_absent_when_unset() {
        // A record saved before the fields existed reads back and writes the same bytes.
        let old = serde_json::json!({"kind": RECORD_KIND, "id": "A", "title": "Access", "description": "", "status": "open"});
        let read = read_record(&old).unwrap();
        assert_eq!((read.identified_by.as_deref(), read.date_identified.as_deref()), (None, None));
        assert_eq!(write_record(&read).unwrap(), old);
        let mut row = issue("B");
        row.identified_by = Some("Site engineer".into());
        row.date_identified = Some("2028-02-29".into());
        assert!(row.validate().is_ok());
        let written = write_record(&row).unwrap();
        assert_eq!((written["identified_by"].as_str(), written["date_identified"].as_str()), (Some("Site engineer"), Some("2028-02-29")));
        assert_eq!(read_record(&written).unwrap(), row);
        for bad in ["2027-02-29", "2026-1-05", "05/01/2026", "1899-12-31"] {
            row.date_identified = Some(bad.into());
            assert!(row.validate().unwrap_err().contains("Date identified"), "{bad}");
        }
        row.date_identified = None;
        for bad in ["", " padded", "line\nbreak"] {
            row.identified_by = Some(bad.into());
            assert!(row.validate().unwrap_err().contains("Identified by"), "{bad:?}");
        }
        row.identified_by = Some("x".repeat(256));
        assert!(row.validate().is_err());
    }

    #[test]
    fn threshold_boxes_validate_and_old_records_keep_their_bytes() {
        let mut row = issue("A");
        row.tracking.lower_value = Some("0".into());
        row.tracking.upper_value = Some("40".into());
        row.tracking.actual_value = Some("-3.5".into());
        assert!(row.validate().is_ok());
        let json = serde_json::to_value(&row).unwrap();
        assert_eq!(json["tracking"]["upper_value"], "40");
        assert!(serde_json::to_value(issue("A")).unwrap().get("tracking").is_none());
        for bad in ["", " 1", "a
b"] {
            row.tracking.actual_value = Some(bad.into());
            assert!(row.validate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn tracking_links_and_notes_validate_and_old_records_keep_their_bytes() {
        let plain = serde_json::to_value(issue("A")).unwrap();
        assert!(plain.get("tracking").is_none());
        let mut row = issue("A");
        row.tracking.threshold_parameter = Some("not a parameter".into());
        assert!(row.validate().is_err());
        row.tracking.threshold_parameter = None;
        row.tracking.history.push(IssueNote { at: "2026-11-21 09:30".into(), by: "planner".into(), text: "Raised".into() });
        assert!(row.validate().is_ok());
        let mut grown = row.clone();
        grown.tracking.history.push(IssueNote { at: "2026-11-22 10:00".into(), by: "planner".into(), text: "Chased".into() });
        assert!(require_history_kept(&row, &grown).is_ok());
        assert!(require_history_kept(&grown, &row).is_err());
        let mut edited = grown.clone();
        edited.tracking.history[0].text = "Changed".into();
        assert!(require_history_kept(&grown, &edited).is_err());
        edited.tracking.history[0] = IssueNote { at: "2026-11-21 9:30".into(), by: "planner".into(), text: "Raised".into() };
        assert!(edited.validate().is_err());
    }

    #[test]
    fn issues_validate_values_and_unique_ids() {
        let rows = vec![issue("A-1"), issue("B.2")];
        let original = rows.clone();
        assert!(validate_issues(&rows).is_ok());
        assert_eq!(rows, original);
        assert!(validate_issues(&[issue("A"), issue("a")]).is_err());
        assert!(issue("bad id").validate().is_err());
        let mut row = issue("A");
        row.title = " ".into();
        assert!(row.validate().is_err());
        row.title = "x".repeat(257);
        assert!(row.validate().is_err());
        row.title = "Valid".into();
        row.description = "x".repeat(65_537);
        assert!(row.validate().is_err());
        row.description = "bad\0text".into();
        assert!(row.validate().is_err());
    }

    #[test]
    fn issue_rejects_unknown_fields_and_status() {
        let mut value = serde_json::to_value(issue("A")).unwrap();
        value["future"] = serde_json::json!(true);
        assert!(serde_json::from_value::<ProjectIssue>(value.clone()).is_err());
        value.as_object_mut().unwrap().remove("future");
        value["status"] = serde_json::json!("future");
        assert!(serde_json::from_value::<ProjectIssue>(value).is_err());
    }
}
