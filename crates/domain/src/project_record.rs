//! The project's own record (STRUCTURE-016, STRUCTURE-017): the details the standard behaviour keeps on Project Details beyond
//! ID, name and dates (status, leveling priority, fiscal year start) and the defaults a newly created
//! activity or expense takes (Defaults tab). A document without the record behaves as the standard behaviour does for a new
//! project: Planned, priority 10, fiscal year beginning in January, Task Dependent, Fixed Duration and
//! Units, Duration percent complete, five working days (40 hours), the project calendar, no cost account.
//!
//! The default resource rate type is applied to new local resource assignments.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};

pub const DEFAULT_LEVELING_PRIORITY: u32 = 10;
pub const DEFAULT_DURATION_HOURS: u32 = 40;
/// The standard bound on a duration, in hours, is enforced where the activity is created; this keeps the stored
/// default inside what a form can type.
pub const MAX_DEFAULT_DURATION_HOURS: u32 = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    #[default]
    Planned,
    Active,
    Inactive,
    WhatIf,
}
impl ProjectStatus {
    pub const ALL: [Self; 4] = [Self::Planned, Self::Active, Self::Inactive, Self::WhatIf];
    pub fn label(self) -> &'static str {
        match self {
            Self::Planned => "Planned",
            Self::Active => "Active",
            Self::Inactive => "Inactive",
            Self::WhatIf => "What-If",
        }
    }
}

pub const FISCAL_MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
    "November", "December",
];
pub const ACTIVITY_TYPES: [&str; 3] = ["task_dependent", "resource_dependent", "level_of_effort"];
/// All four duration types (DURATION-TYPES-2): Fixed Duration and Units, Fixed Duration and Units/Time, Fixed
/// Units, Fixed Units/Time.
pub const DURATION_TYPES: [&str; 4] = ["fixed_duration_and_units", "fixed_duration", "fixed_units", "fixed_units_per_time"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectDefaults {
    pub activity_type: String,
    pub duration_type: String,
    pub percent_complete_type: String,
    /// Hours of a new activity whose duration the user does not enter.
    pub duration_hours: u32,
    /// None keeps the project's own default calendar (`input.calendar`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_id: Option<String>,
    /// Account a new expense takes when its own choice is omitted; None leaves it unassigned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_account_id: Option<String>,
}
impl Default for ProjectDefaults {
    fn default() -> Self {
        Self {
            activity_type: "task_dependent".into(),
            duration_type: "fixed_duration_and_units".into(),
            percent_complete_type: "duration".into(),
            duration_hours: DEFAULT_DURATION_HOURS,
            calendar_id: None,
            cost_account_id: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRecord {
    pub status: ProjectStatus,
    /// 1 (highest) to 100 (lowest), as the standard Leveling Priority.
    pub leveling_priority: u32,
    /// 1 (January) to 12 (December): the month the project's fiscal year begins.
    pub fiscal_start_month: u32,
    pub defaults: ProjectDefaults,
    /// The project's Forecast Start (SCH-23, SCHEDULE-001; XER PROJECT.fcst_start_date), set in by
    /// moving the project bar in Tracking. A Schedule with "Use forecast start during scheduling" moves
    /// the Data Date to it and clears it (`sam_engine::compat::data_date::apply_forecast_start`). Older files
    /// omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forecast_start: Option<String>,
    /// Project Details > Calculations "When updating actual units or cost" (PROJECT.add_act_remain_flag, B09
    /// follow-up): true is "Add Actual to Remaining" (remaining kept, at completion grows), false (the standard default) is
    /// "Subtract Actual from At Completion" (at completion kept, remaining shrinks). Older files omit it: false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub add_actual_to_remaining: bool,
    /// Responsible Managers (STRUCTURE-004): subject -> OBS element ID. Subjects are `project`, `wbs:<WBS ID>`,
    /// `issue:<issue ID>` and `threshold:<threshold ID>` (PROJWBS.obs_id, PROJISSU.obs_id, THRSPARM.obs_id).
    /// The OBS itself is the enterprise's (`obs::Directory`); older files omit the map.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub responsible_managers: std::collections::BTreeMap<String, String>,
    /// Projection of retained source references, for exact source export comparison.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub imported_responsible_managers: std::collections::BTreeMap<String, String>,
    /// Absence preserves the standard Price / Unit default for older documents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_rate_type: Option<u8>,
    /// Project Details > General > Project Web Site URL (opened by Launch...). Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_site_url: Option<String>,
    /// The Notebook, Settings, Resources and Calculations tabs' settings. Older files omit it.
    #[serde(default, skip_serializing_if = "crate::project_options::ProjectOptions::is_default")]
    pub options: crate::project_options::ProjectOptions,
}
impl Default for ProjectRecord {
    fn default() -> Self {
        Self {
            status: ProjectStatus::Planned,
            leveling_priority: DEFAULT_LEVELING_PRIORITY,
            fiscal_start_month: 1,
            defaults: ProjectDefaults::default(),
            forecast_start: None,
            add_actual_to_remaining: false,
            responsible_managers: Default::default(),
            imported_responsible_managers: Default::default(),
            default_rate_type: None,
            web_site_url: None,
            options: Default::default(),
        }
    }
}

impl ProjectRecord {
    /// Shape and bounds only; references to calendars and cost accounts are checked with the document.
    pub fn validate(&self) -> Result<(), String> {
        if self.default_rate_type.is_some_and(|rate| !(1..=crate::dated_costs::PRICE_TYPES).contains(&rate)) {
            return Err("Default Rate Type must be from 1 to 5.".into());
        }
        if let Some(url) = &self.web_site_url {
            if url.chars().count() > 512 || url.chars().any(char::is_control) {
                return Err("Project Web Site URL must be at most 512 characters with no control characters".into());
            }
        }
        self.options.validate()?;
        if !(1..=100).contains(&self.leveling_priority) {
            return Err("Leveling Priority must be from 1 to 100".into());
        }
        if !(1..=12).contains(&self.fiscal_start_month) {
            return Err("Fiscal Year Begins must be a month from 1 to 12".into());
        }
        let d = &self.defaults;
        if !ACTIVITY_TYPES.contains(&d.activity_type.as_str()) {
            return Err(format!(
                "Default Activity Type {:?} is not available: use Task Dependent, Resource Dependent or Level of Effort (milestones and WBS Summary take their own durations)",
                d.activity_type
));
        }
        if !DURATION_TYPES.contains(&d.duration_type.as_str()) {
            return Err(format!(
                "Default Duration Type {:?} is not available: use Fixed Duration and Units, Fixed Duration and Units/Time, Fixed Units or Fixed Units/Time",
                d.duration_type
));
        }
        // Every percent complete type (B34).
        crate::percent_complete::validate_type(&d.percent_complete_type)
.map_err(|_| format!("Default Percent Complete Type {:?}: use Duration, Physical or Units", d.percent_complete_type))?;
        if d.duration_hours > MAX_DEFAULT_DURATION_HOURS {
            return Err("Default Duration is out of range".into());
        }
        if d.activity_type == "level_of_effort" && d.duration_hours == 0 {
            return Err("A Level of Effort default needs a duration above zero".into());
        }
        if let Some(text) = &self.forecast_start {
            let parsed = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Forecast Start {text:?}: use a valid YYYY-MM-DD HH:MM date"))?;
            if parsed.format("%Y-%m-%d %H:%M").to_string() != *text {
                return Err(format!("Forecast Start {text:?}: use a valid YYYY-MM-DD HH:MM date"));
            }
        }
        for (subject, obs) in &self.responsible_managers {
            let known = subject == "project"
                || ["wbs:", "issue:", "threshold:"].iter().any(|p| subject.strip_prefix(p).is_some_and(|id| !id.is_empty()));
            if !known {
                return Err(format!("Responsible manager subject {subject:?}: use project, wbs:ID, issue:ID or threshold:ID"));
            }
            if obs.trim().is_empty() || obs.len() > 40 || obs.chars().any(char::is_control) {
                return Err(format!("Responsible manager of {subject}: name an OBS element"));
            }
        }
        for (label, id) in [("Default Calendar", &d.calendar_id), ("Default Cost Account", &d.cost_account_id)] {
            if id.as_deref().is_some_and(|id| id.is_empty() || id.trim() != id) {
                return Err(format!("{label} must name an existing item or be empty"));
            }
        }
        Ok(())
    }
}

/// The calendar used for new activities through Project Details > Defaults.
pub fn default_activity_calendar(doc: &ProjectDocument) -> &str {
    doc.project_record.as_ref().and_then(|record| record.defaults.calendar_id.as_deref())
.unwrap_or(&doc.input.calendar.id)
}

/// The record in force: the stored one, or the standard new-project defaults.
pub fn effective(doc: &ProjectDocument) -> ProjectRecord {
    doc.project_record.clone().unwrap_or_default()
}

/// Document-level check used by every load and save: the record is well formed and its references exist.
pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    let Some(record) = &doc.project_record else { return Ok(()) };
    record.validate()?;
    if let Some(id) = &record.defaults.calendar_id {
        let known = id == &doc.input.calendar.id || doc.input.additional_calendars.iter().any(|c| &c.id == id);
        if !known {
            return Err(format!("Default Calendar {id:?} is not a calendar of this project"));
        }
    }
    if let Some(id) = &record.defaults.cost_account_id {
        let known = crate::cost_accounts::recognized_rows(doc).is_ok_and(|rows| rows.iter().any(|a| &a.id == id));
        if !known {
            return Err(format!("Default Cost Account {id:?} is not an account of this project"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_project_record_is_valid_and_planned_with_compat_defaults() {
        let record = ProjectRecord::default();
        record.validate().unwrap();
        assert_eq!(record.status.label(), "Planned");
        assert_eq!((record.leveling_priority, record.fiscal_start_month, record.defaults.duration_hours), (10, 1, 40));
    }

    #[test]
    fn out_of_range_and_unsupported_values_are_refused_not_clamped() {
        let mut record = ProjectRecord::default();
        record.leveling_priority = 0;
        assert!(record.validate().unwrap_err().contains("1 to 100"));
        record.leveling_priority = 101;
        assert!(record.validate().is_err());
        record = ProjectRecord::default();
        record.fiscal_start_month = 13;
        assert!(record.validate().is_err());
        record = ProjectRecord::default();
        record.defaults.percent_complete_type = "physical".into();
        assert!(record.validate().is_ok(), "B34 PCT-COMPLETE-TYPES admits Physical as the project default");
        record = ProjectRecord::default();
        record.defaults.duration_type = "fixed_units".into();
        assert!(record.validate().is_ok(), "DURATION-TYPES-2 admits Fixed Units as the project default");
        record.defaults.duration_type = "fixed_hours".into();
        assert!(record.validate().is_err());
        record = ProjectRecord::default();
        record.defaults.activity_type = "start_milestone".into();
        assert!(record.validate().is_err());
    }

    #[test]
    fn a_record_round_trips_and_rejects_unknown_fields() {
        let record = ProjectRecord { status: ProjectStatus::WhatIf, leveling_priority: 3, fiscal_start_month: 7, defaults: ProjectDefaults::default(), forecast_start: Some("2027-02-01 08:00".into()), add_actual_to_remaining: true, responsible_managers: Default::default(), imported_responsible_managers: Default::default(), default_rate_type: None, web_site_url: Some("https://example.test/p".into()), options: Default::default() };
        let text = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<ProjectRecord>(&text).unwrap(), record);
        assert!(text.contains("\"what_if\""));
        assert!(serde_json::from_str::<ProjectRecord>(&text.replace("\"status\"", "\"extra\":1,\"status\"")).is_err());
    }
}
