//! Project Details editing and the defaults a new item takes (STRUCTURE-016, STRUCTURE-017), shared by the
//! standalone session and the shared server (`Request`, `stage`, `preview`).
//!
//! One command, `EditProjectRecord`, saves the whole Project Details form: name, the three project dates,
//! status, leveling priority, fiscal year start and the Defaults tab. The project ID keys the stored project, its
//! history and every record naming it, so a new one is its own reviewed change.
use crate::{Command, Result, Session, lan::ProjectRevision, name, validation};
use sam_domain::{
    project_record::{self, ProjectRecord},
    schedule::Activity,
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Details {
    pub name: String,
    pub planned_start: String,
    pub data_date: String,
    /// Explicit: `null` clears the project finish constraint.
    #[serde(deserialize_with = "Option::deserialize")]
    pub must_finish_by: Option<String>,
    pub record: ProjectRecord,
}

impl Details {
    /// The form's current values, for a dialog to start from.
    pub fn of(doc: &ProjectDocument) -> Self {
        Self {
            name: doc.name.clone(),
            planned_start: doc.input.project.planned_start.clone(),
            data_date: doc.input.project.data_date.clone(),
            must_finish_by: doc.input.project.must_finish_by.clone(),
            record: project_record::effective(doc),
        }
    }
}

/// Apply the whole form, or nothing: every check runs before the first write.
pub fn apply(doc: &mut ProjectDocument, mut details: Details) -> Result<()> {
    name(&details.name)?;
    validation::date(&details.planned_start)?;
    validation::date(&details.data_date)?;
    if let Some(finish) = &details.must_finish_by {
        validation::date(finish)?;
    }
    details.record.imported_responsible_managers = project_record::effective(doc).imported_responsible_managers;
    details.record.validate()?;
    let mut staged = doc.clone();
    staged.project_record = Some(details.record.clone());
    project_record::validate_document(&staged)?;
    if let Some(root) = doc.input.wbs.iter().find(|w| w.parent.is_none()) {
        doc.wbs_names.insert(root.id.clone(), details.name.clone());
    }
    doc.name = details.name;
    doc.input.project.planned_start = details.planned_start;
    doc.input.project.data_date = details.data_date;
    doc.input.project.must_finish_by = details.must_finish_by;
    // The stored record stays absent while every value is the standard new-project value.
    doc.project_record = (details.record != ProjectRecord::default()).then_some(details.record);
    Ok(())
}

/// What a new activity takes from the project's defaults. A caller that names an activity type keeps it.
pub fn apply_new_activity_defaults(doc: &ProjectDocument, activity: &mut Activity, explicit_type: bool) {
    let record = project_record::effective(doc);
    let d = record.defaults;
    if let Some(calendar) = d.calendar_id {
        activity.calendar = calendar;
    }
    activity.duration_type = d.duration_type;
    activity.percent_complete_type = d.percent_complete_type;
    if !explicit_type {
        activity.activity_type = d.activity_type;
    }
}

/// The account a new expense takes when it names none.
pub fn default_cost_account(doc: &ProjectDocument) -> Option<sam_domain::cost_accounts::AccountAssignment> {
    project_record::effective(doc)
.defaults
.cost_account_id
.map(|id| sam_domain::cost_accounts::AccountAssignment::Account { id })
}

/// The values a new-activity form shows before the user types: the next Activity ID in the project's
/// numbering and the default duration, calendar and types.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewActivityDefaults {
    pub id: String,
    pub duration_hours: u32,
    pub calendar_id: String,
    pub activity_type: String,
    pub duration_type: String,
    pub percent_complete_type: String,
}
pub fn new_activity_defaults(doc: &ProjectDocument) -> Result<NewActivityDefaults> {
    let d = project_record::effective(doc).defaults;
    Ok(NewActivityDefaults {
        id: crate::next_activity_id(doc)?,
        duration_hours: d.duration_hours,
        calendar_id: project_record::default_activity_calendar(doc).to_owned(),
        activity_type: d.activity_type,
        duration_type: d.duration_type,
        percent_complete_type: d.percent_complete_type,
    })
}

// ---- the shared request: Preview and Commit stage the same changes ----

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    EditProjectRecord { details: Details },
    /// The older Project Details command (name and the two dates; the rest of the record stays): the same save, reviewed.
    ProjectDetails { name: String, planned_start: String, data_date: String },
    /// Must Finish By on its own; `null` clears it. Servers from 0.5.5 take this one and the two below.
    SetProjectMustFinishBy {
        #[serde(deserialize_with = "Option::deserialize")]
        date: Option<String>,
    },
    /// Defaults > Auto-numbering: prefix, suffix and increment of new Activity IDs.
    SetActivityNumbering { numbering: sam_domain::workspace::ActivityNumbering },
    /// Settings > Define Critical Activities. A schedule setting: it needs the right to schedule.
    SetCriticalActivities { method: String, threshold_hours: i32 },
}
impl From<Change> for Command {
    fn from(change: Change) -> Self {
        match change {
            Change::EditProjectRecord { details } => Self::EditProjectRecord { details },
            Change::ProjectDetails { name, planned_start, data_date } => Self::ProjectDetails { name, planned_start, data_date },
            Change::SetProjectMustFinishBy { date } => Self::SetProjectMustFinishBy { date },
            Change::SetActivityNumbering { numbering } => Self::SetActivityNumbering { numbering },
            Change::SetCriticalActivities { method, threshold_hours } => Self::SetCriticalActivities { method, threshold_hours },
        }
    }
}
#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub details: Details,
    pub new_activity: Option<NewActivityDefaults>,
    pub preview_sha256: String,
}
pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter the project details to save".into());
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before editing project details".into());
    }
    for change in &r.changes {
        s.execute_reviewed(change.clone().into())?;
    }
    // Schedule automatically (AUTO-1): a new Must Finish By moves the late dates, here as in a project of one's own.
    if crate::activity_network::automatic_due(&s, r.changes.iter().any(crate::activity_network::change_affects_dates)) {
        if !s.document().interproject_relationships.is_empty() {
            return Err("Automatic scheduling of linked projects requires a reviewed group workflow.".into());
        }
        s.schedule()?;
    }
    Ok(s)
}
pub fn preview(s: &Session) -> Result<Preview> {
    let doc = s.document();
    let details = Details::of(doc);
    let new_activity = new_activity_defaults(doc).ok();
    let preview_sha256 = sam_domain::sha256(
        &serde_json::to_vec(&(s.revision(), s.state(), &details, &new_activity)).map_err(|e| e.to_string())?,
);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, details, new_activity, preview_sha256 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> ProjectDocument {
        crate::new_document("PRJ", "Plant", "2026-01-05 08:00").unwrap()
    }

    /// STRUCTURE-016: the form saves every field, and an out-of-range one saves nothing.
    #[test]
    fn details_save_every_field_together_and_a_bad_value_changes_nothing() {
        let mut d = doc();
        let mut details = Details::of(&d);
        details.name = "Plant Phase 2".into();
        details.must_finish_by = Some("2027-03-01 17:00".into());
        details.record.status = project_record::ProjectStatus::Active;
        details.record.leveling_priority = 5;
        details.record.fiscal_start_month = 4;
        apply(&mut d, details.clone()).unwrap();
        assert_eq!(d.name, "Plant Phase 2");
        assert_eq!(d.input.project.must_finish_by.as_deref(), Some("2027-03-01 17:00"));
        assert_eq!(Details::of(&d), details);

        let before = serde_json::to_value(&d).unwrap();
        let mut bad = details;
        bad.record.leveling_priority = 101;
        assert!(apply(&mut d, bad).is_err());
        assert_eq!(serde_json::to_value(&d).unwrap(), before);
    }

    /// STRUCTURE-017: a new activity takes the default type, duration type and calendar; a named type wins.
    #[test]
    fn a_new_activity_takes_the_project_defaults() {
        let mut d = doc();
        let mut details = Details::of(&d);
        details.record.defaults.activity_type = "level_of_effort".into();
        details.record.defaults.duration_type = "fixed_duration".into();
        apply(&mut d, details).unwrap();
        let root = d.input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
        let mut a = crate::task("A1000".into(), root, d.input.calendar.id.clone(), sam_domain::schedule::Hours::from_whole(40));
        apply_new_activity_defaults(&d, &mut a, false);
        assert_eq!((a.activity_type.as_str(), a.duration_type.as_str()), ("level_of_effort", "fixed_duration"));
        let mut typed = crate::task("A1010".into(), "W".into(), d.input.calendar.id.clone(), sam_domain::schedule::Hours::from_whole(8));
        apply_new_activity_defaults(&d, &mut typed, true);
        assert_eq!(typed.activity_type, "task_dependent");
        assert_eq!(new_activity_defaults(&d).unwrap().duration_hours, 40);
    }

    #[test]
    fn a_default_naming_a_missing_calendar_or_account_is_refused() {
        let mut d = doc();
        let mut details = Details::of(&d);
        details.record.defaults.calendar_id = Some("NOPE".into());
        assert!(apply(&mut d, details).unwrap_err().contains("not a calendar"));
        let mut details = Details::of(&d);
        details.record.defaults.cost_account_id = Some("NOPE".into());
        assert!(apply(&mut d, details).unwrap_err().contains("not an account"));
        assert!(d.project_record.is_none());
    }
}
