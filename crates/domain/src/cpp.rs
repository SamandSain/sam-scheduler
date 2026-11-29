//! Versioned CPP export templates and the reviewed template-library contract.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MANAGE: &str = "edit_cpp_templates";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Field {
    Description,
    Subtype,
    MilestoneLevel,
    MilestoneLevelDescription,
    WbsId,
    JustificationWbs,
    Cam,
    Evt,
    JustificationEvt,
    EvtJTaskId,
    EvtJPercent,
    JustificationFloatHigh,
    JustificationLag,
    RmtId,
    JustificationConstraintHard,
    JustificationConstraintSoft,
    JustificationConstraintSecondary,
    HdvCiId,
    Rpg,
    Eoc,
    EuMinDays,
    EuLikelyDays,
    EuMaxDays,
    JustificationEu,
}

impl Field {
    pub const ALL: &[Self] = &[
        Self::Description,
        Self::Subtype,
        Self::MilestoneLevel,
        Self::MilestoneLevelDescription,
        Self::WbsId,
        Self::JustificationWbs,
        Self::Cam,
        Self::Evt,
        Self::JustificationEvt,
        Self::EvtJTaskId,
        Self::EvtJPercent,
        Self::JustificationFloatHigh,
        Self::JustificationLag,
        Self::RmtId,
        Self::JustificationConstraintHard,
        Self::JustificationConstraintSoft,
        Self::JustificationConstraintSecondary,
        Self::HdvCiId,
        Self::Rpg,
        Self::Eoc,
        Self::EuMinDays,
        Self::EuLikelyDays,
        Self::EuMaxDays,
        Self::JustificationEu,
    ];

    pub fn column(self) -> &'static str {
        match self {
            Self::Description => "description",
            Self::Subtype => "subtype",
            Self::MilestoneLevel => "milestone_level",
            Self::MilestoneLevelDescription => "milestone_level_description",
            Self::WbsId => "WBS_ID",
            Self::JustificationWbs => "justification_WBS",
            Self::Cam => "CAM",
            Self::Evt => "EVT",
            Self::JustificationEvt => "justification_EVT",
            Self::EvtJTaskId => "EVT_J_to_task_ID",
            Self::EvtJPercent => "EVT_J_pct",
            Self::JustificationFloatHigh => "justification_float_high",
            Self::JustificationLag => "justification_lag",
            Self::RmtId => "RMT_ID",
            Self::JustificationConstraintHard => "justification_constraint_hard",
            Self::JustificationConstraintSoft => "justification_constraint_soft",
            Self::JustificationConstraintSecondary => "justification_constraint_secondary",
            Self::HdvCiId => "HDV_CI_ID",
            Self::Rpg => "RPG",
            Self::Eoc => "EOC",
            Self::EuMinDays => "EU_min_days",
            Self::EuLikelyDays => "EU_likely_days",
            Self::EuMaxDays => "EU_max_days",
            Self::JustificationEu => "justification_EU",
        }
    }

    pub fn dataset(self) -> &'static str {
        match self {
            Self::Eoc => "DS06",
            Self::EuMinDays | Self::EuLikelyDays | Self::EuMaxDays | Self::JustificationEu => {
                "DS18"
            }
            _ => "DS04",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub enum Mapping {
    Constant {
        value: String,
    },
    ActivityName,
    WbsId,
    ActivityCode {
        id: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        full_path: bool,
    },
    ActivityUdf {
        id: String,
    },
    WbsUdf {
        id: String,
    },
    Notebook {
        id: String,
    },
    ResourceCode {
        id: String,
    },
    ResourceUdf {
        id: String,
    },
    AssignmentCode {
        id: String,
    },
    AssignmentUdf {
        id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub version: u32,
    pub name: String,
    pub parsid: String,
    pub status_date: String,
    pub export_revision: u32,
    pub fields: BTreeMap<Field, Mapping>,
}

impl Template {
    pub fn draft(status_date: String) -> Self {
        Self {
            version: 1,
            name: String::new(),
            parsid: String::new(),
            status_date,
            export_revision: 1,
            fields: BTreeMap::from([
                (Field::Description, Mapping::ActivityName),
                (Field::WbsId, Mapping::WbsId),
            ]),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("Unknown CPP template version".into());
        }
        checked_text(&self.name, 100)?;
        checked_text(&self.parsid, 100)?;
        check_date(&self.status_date)?;
        for field in [Field::Description, Field::WbsId, Field::Cam] {
            if !self.fields.contains_key(&field) {
                return Err(format!("Map the required CPP field {}", field.column()));
            }
        }
        for (field, mapping) in &self.fields {
            let eoc = *field == Field::Eoc;
            let id = match mapping {
                Mapping::Constant { value } => {
                    checked_text(value, 4096)?;
                    if eoc {
                        element_of_cost(value)?;
                    }
                    continue;
                }
                Mapping::ActivityName | Mapping::WbsId if !eoc => continue,
                Mapping::ActivityCode { id, .. }
                | Mapping::ActivityUdf { id }
                | Mapping::WbsUdf { id }
                | Mapping::Notebook { id }
                    if !eoc =>
                {
                    id
                }
                Mapping::ResourceCode { id }
                | Mapping::ResourceUdf { id }
                | Mapping::AssignmentCode { id }
                | Mapping::AssignmentUdf { id }
                    if eoc =>
                {
                    id
                }
                _ => return Err(format!("Invalid source for CPP field {}", field.column())),
            };
            checked_text(id, 256)?;
        }
        Ok(())
    }
}

pub fn check_date(value: &str) -> Result<(), String> {
    let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
.map_err(|_| format!("Invalid CPP date {value:?}. Use YYYY-MM-DD."))?;
    if value.len() != 10 || date.format("%Y-%m-%d").to_string() != value {
        return Err(format!("Invalid CPP date {value:?}. Use YYYY-MM-DD."));
    }
    Ok(())
}

pub fn element_of_cost(value: &str) -> Result<(), String> {
    match value {
        "labor" | "material" | "ODC" | "indirect" | "subcontract" => Ok(()),
        _ => Err(format!("Invalid CPP Element of Cost {value:?}")),
    }
}

fn checked_text(value: &str, max: usize) -> Result<(), String> {
    if value.is_empty()
        || value.trim() != value
        || value.len() > max
        || value.chars().any(char::is_control)
    {
        return Err(format!(
            "CPP template text requires 1 to {max} bytes without outer whitespace or controls"
));
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub revision: i64,
    pub templates: BTreeMap<String, Template>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Create { template: Template },
    Replace { name: String, template: Template },
    Delete { name: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    pub edit: Edit,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub before: Library,
    pub after: Library,
    pub preview_sha256: String,
}

impl Library {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 || self.templates.len() > 100 {
            return Err("Invalid CPP template library revision or size".into());
        }
        for (key, template) in &self.templates {
            template.validate()?;
            if *key != template.name.to_lowercase() {
                return Err("Invalid CPP template library key".into());
            }
        }
        Ok(())
    }

    pub fn preview(&self, change: &Change, scope: &str) -> Result<Review, String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "CPP templates changed at revision {}. Review again.",
                self.revision
));
        }
        let mut after = self.clone();
        match &change.edit {
            Edit::Create { template } => {
                let key = template.name.to_lowercase();
                if after.templates.contains_key(&key) {
                    return Err("A CPP template already has this name".into());
                }
                after.templates.insert(key, template.clone());
            }
            Edit::Replace { name, template } => {
                if after.templates.remove(&name.to_lowercase()).is_none() {
                    return Err("The CPP template to replace no longer exists".into());
                }
                let key = template.name.to_lowercase();
                if after.templates.contains_key(&key) {
                    return Err("A CPP template already has this name".into());
                }
                after.templates.insert(key, template.clone());
            }
            Edit::Delete { name } => {
                if after.templates.remove(&name.to_lowercase()).is_none() {
                    return Err("The CPP template to delete no longer exists".into());
                }
            }
        }
        if after == *self {
            return Err("The CPP template library has no changes".into());
        }
        after.revision = after
.revision
.checked_add(1)
.ok_or("CPP template revision limit exceeded")?;
        after.validate()?;
        let bytes = serde_json::to_vec(&("cpp-template-library-v1", scope, change, self, &after))
.map_err(|e| e.to_string())?;
        Ok(Review {
            before: self.clone(),
            after,
            preview_sha256: crate::sha256(&bytes),
        })
    }

    pub fn approved(&self, change: &Change, scope: &str, approval: &str) -> Result<Review, String> {
        let preview = self.preview(change, scope)?;
        if preview.preview_sha256 != approval {
            return Err(
                "CPP template Commit differs from the approved Preview. Nothing was saved.".into(),
);
        }
        Ok(preview)
    }
}
