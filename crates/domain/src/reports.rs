//! Saved report definitions (INTERFACE-020, part 1 of 2): a named report is a subject area, the
//! fields it shows, its filter, grouping and sorting (an Activities layout, so INTERFACE-014 and
//! INTERFACE-015 apply unchanged), a title and a page setup. Running a report reads the project;
//! nothing here holds schedule inputs. The standard report wizard (the database 22.12 help, not captured from
//! the installed application) offers more subject areas; SAM's part 1 offers Activities.
use crate::layouts::ActivityLayout;
use crate::baselines::BaselineSlot;
use serde::{Deserialize, Serialize};

pub const MAX_REPORTS: usize = 64;
pub const MAX_TITLE_BYTES: usize = 120;
pub const MAX_DESCRIPTION_BYTES: usize = 500;
pub const MAX_PAGE_TEXT_CHARS: usize = 200;
/// The fields a report header or footer may hold, written in braces.
pub const PAGE_FIELDS: [&str; 4] = ["project", "page", "pages", "date"];
pub const BASELINE_PAGE_SLOTS: [(&str, &str, BaselineSlot); 4] = [
    ("bl_project", "Project Baseline", BaselineSlot::Project),
    ("bl1", "Primary Baseline", BaselineSlot::Primary),
    ("bl2", "Secondary Baseline", BaselineSlot::Secondary),
    ("bl3", "Tertiary Baseline", BaselineSlot::Tertiary),
];
pub const BASELINE_PAGE_FIELDS: [(&str, &str); 5] = [
    ("id", "ID"), ("name", "Name"), ("start", "Planned Start"),
    ("finish", "Scheduled Finish"), ("data_date", "Data Date"),
];

pub fn baseline_page_field(token: &str) -> Option<(BaselineSlot, &str)> {
    let (slot, property) = token.split_once('.')?;
    BASELINE_PAGE_FIELDS.iter().any(|(key, _)| *key == property).then_some(())?;
    BASELINE_PAGE_SLOTS.iter().find(|(key, _, _)| *key == slot)
.map(|(_, _, slot)| (*slot, property))
}

pub fn page_tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split('{').skip(1).filter_map(|part| part.split_once('}').map(|(token, _)| token))
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ReportSubject {
    #[default]
    Activities,
}
impl ReportSubject {
    pub const ALL: [ReportSubject; 1] = [Self::Activities];
    pub fn label(self) -> &'static str {
        match self {
            Self::Activities => "Activities",
        }
    }
}

fn default_true() -> bool {
    true
}
fn is_true(v: &bool) -> bool {
    *v
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReportDefinition {
    #[serde(default)]
    pub subject: ReportSubject,
    /// The heading printed at the top of the report.
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Fields (columns), filter, grouping and sorting. A report draws no Gantt chart.
    pub layout: ActivityLayout,
    /// Page header and footer; {project}, {page}, {pages} and {date} are replaced when printed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub header: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub footer: String,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub landscape: bool,
    /// Whether the report states the project's Data Date under its title.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub show_data_date: bool,
    /// The report group the report is filed under (UI-04 Report Groups); empty: ungrouped.
    /// Nested groups are written with " / " between their names.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
}
pub const MAX_GROUP_BYTES: usize = 120;
pub const GROUP_SEPARATOR: &str = " / ";
/// The label of an ungrouped report's group in lists.
pub const UNGROUPED: &str = "Ungrouped";
/// A report group path: empty, or names of 1 to 40 bytes joined by " / ", at most 4 deep.
pub fn validate_group(group: &str) -> Result<(), String> {
    if group.is_empty() {
        return Ok(());
    }
    let parts: Vec<&str> = group.split(GROUP_SEPARATOR).collect();
    if group.len() > MAX_GROUP_BYTES
        || parts.len() > 4
        || parts.iter().any(|p| p.is_empty() || p.len() > 40 || p.trim() != *p || p.contains('/') || p.chars().any(char::is_control))
    {
        return Err(format!(
            "A report group is up to 4 names joined by \"{GROUP_SEPARATOR}\", each 1 to 40 bytes without outer spaces, slashes or control characters ({MAX_GROUP_BYTES} bytes in all)."
));
    }
    if group.eq_ignore_ascii_case(UNGROUPED) {
        return Err(format!("\"{UNGROUPED}\" is how the list shows reports without a group; leave the group blank instead."));
    }
    Ok(())
}
/// Report names by group, groups in name order with "Ungrouped" last, names in order within a group.
pub fn grouped<'a>(reports: impl IntoIterator<Item = (&'a String, &'a ReportDefinition)>) -> Vec<(String, Vec<String>)> {
    let mut by: std::collections::BTreeMap<(bool, String), Vec<String>> = Default::default();
    for (name, def) in reports {
        by.entry((def.group.is_empty(), def.group.clone())).or_default().push(name.clone());
    }
    by.into_iter()
.map(|((ungrouped, group), mut names)| {
            names.sort();
            (if ungrouped { UNGROUPED.to_string() } else { group }, names)
        })
.collect()
}
impl ReportDefinition {
    pub fn uses_baseline_variables(&self) -> bool {
        page_tokens(&self.header).chain(page_tokens(&self.footer)).any(|token| baseline_page_field(token).is_some())
    }
    pub fn new(title: impl Into<String>, layout: ActivityLayout) -> Self {
        Self {
            subject: ReportSubject::Activities,
            title: title.into(),
            description: String::new(),
            layout,
            header: "{project}".into(),
            footer: "Page {page} of {pages}".into(),
            landscape: true,
            show_data_date: true,
            group: String::new(),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        check_plain("title", &self.title, MAX_TITLE_BYTES)?;
        if self.title.trim().is_empty() || self.title.trim() != self.title {
            return Err("A report needs a title without outer whitespace.".into());
        }
        if self.description.len() > MAX_DESCRIPTION_BYTES || self.description.chars().any(|c| c.is_control() && c != '\n') {
            return Err(format!("The description is at most {MAX_DESCRIPTION_BYTES} bytes without control characters."));
        }
        check_page_text("header", &self.header)?;
        check_page_text("footer", &self.footer)?;
        validate_group(&self.group)?;
        // A layout is written at the schema version its content needs, so judge it as saved.
        self.layout.migrated().validate()?;
        if !self.layout.gantt.is_default() {
            return Err("A report draws no Gantt chart; remove the layout's Gantt settings.".into());
        }
        Ok(())
    }
}
fn check_plain(name: &str, text: &str, max: usize) -> Result<(), String> {
    if text.len() > max || text.chars().any(char::is_control) {
        return Err(format!("The {name} is at most {max} bytes without control characters."));
    }
    Ok(())
}
fn check_page_text(name: &str, text: &str) -> Result<(), String> {
    if text.chars().count() > MAX_PAGE_TEXT_CHARS {
        return Err(format!("The {name} is longer than {MAX_PAGE_TEXT_CHARS} characters."));
    }
    if text.chars().any(char::is_control) {
        return Err(format!("The {name} holds a control character."));
    }
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let close = after.find('}').ok_or_else(|| format!("The {name} has a '{{' with no closing '}}'."))?;
        if !PAGE_FIELDS.contains(&&after[..close]) && baseline_page_field(&after[..close]).is_none() {
            return Err(format!(
                "The {name} has an unknown field {{{}}}. Choose a supported page variable.",
                &after[..close]
));
        }
        rest = &after[close + 1..];
    }
    Ok(())
}
/// A report's name: 1 to 256 bytes, no outer whitespace, no control characters.
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.trim() != name || name.len() > 256 || name.chars().any(crate::safe_files::is_disguising) {
        return Err("Report names require 1-256 bytes without outer whitespace, control characters or hidden text-direction characters".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout() -> ActivityLayout {
        ActivityLayout::default()
    }
    #[test]
    fn a_default_report_is_valid_and_round_trips() {
        let d = ReportDefinition::new("Open work", layout());
        d.validate().unwrap();
        let back: ReportDefinition = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(back, d);
    }
    #[test]
    fn title_and_page_text_are_checked() {
        let mut d = ReportDefinition::new("", layout());
        assert!(d.validate().is_err());
        d.title = " padded".into();
        assert!(d.validate().is_err());
        d.title = "Ok".into();
        d.header = "{nope}".into();
        assert!(d.validate().unwrap_err().contains("unknown field"));
        d.header = "{project".into();
        assert!(d.validate().is_err());
        d.header = "{project} {date}".into();
        d.validate().unwrap();
    }
    #[test]
    fn a_report_refuses_gantt_settings_and_unknown_json_fields() {
        let mut d = ReportDefinition::new("Gantt", layout());
        d.layout.gantt.relationship_lines = Some(false);
        assert!(d.validate().unwrap_err().contains("no Gantt"));
        let bad = r#"{"title":"x","layout":{"columns":["id"],"grouping":"none","filter":""},"extra":1}"#;
        assert!(serde_json::from_str::<ReportDefinition>(bad).is_err());
    }
    #[test]
    fn report_groups_are_checked_and_list_reports_by_group() {
        let mut d = ReportDefinition::new("Weekly", layout());
        // An empty group is not written; the layout's own "grouping" key is a different field.
        let top_level_group = |d: &ReportDefinition| serde_json::to_value(d).unwrap().get("group").cloned();
        assert_eq!(top_level_group(&d), None);
        d.group = "Schedule / Weekly".into();
        d.validate().unwrap();
        assert_eq!(top_level_group(&d), Some(serde_json::json!("Schedule / Weekly")));
        let back: ReportDefinition = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(back.group, "Schedule / Weekly");
        for bad in ["Schedule/Weekly", " Schedule", "A / ", "A / B / C / D / E"] {
            d.group = bad.into();
            assert!(d.validate().is_err(), "{bad:?}");
        }
        let mut a = ReportDefinition::new("A", layout());
        a.group = "Cost".into();
        let b = ReportDefinition::new("B", layout());
        let mut c = ReportDefinition::new("C", layout());
        c.group = "Cost".into();
        let names = ["Z".to_string(), "B".to_string(), "C".to_string()];
        let listed = grouped([(&names[0], &a), (&names[1], &b), (&names[2], &c)]);
        assert_eq!(listed, vec![("Cost".to_string(), vec!["C".to_string(), "Z".to_string()]), (UNGROUPED.to_string(), vec!["B".to_string()])]);
    }
    #[test]
    fn names_are_checked() {
        assert!(validate_name("Weekly").is_ok());
        assert!(validate_name(" Weekly").is_err());
        assert!(validate_name("").is_err());
    }
}
