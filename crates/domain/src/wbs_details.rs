//!
//! The standard behaviour keeps them on the WBS record: PROJWBS.status_code, anticip_start_date and anticip_end_date in an XER (every
//! release's layout carries the three, 5.0 to 25.12: xer_version.rs), WBS.Status, AnticipatedStartDate and
//! AnticipatedFinishDate in XML. The project's own element is the project: its Status is the project's Status
//! (Project Details, `project_record`), so this record never holds a status for it, and its anticipated dates are the
//! project's anticipated dates (XML writes them on the Project element from the root WBS).
//!
//! `ProjectDocument.wbs_details` holds an entry only for an element whose values differ from the standard new-element values
//! (Active, no anticipated dates). The map itself is absent on documents that never read these fields: a project
//! file, absent means "as the retained file has them" (the XER and XML write-backs then leave the file's cells as
//! a project that has the map (the document refuses unknown fields).
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The standard four WBS status types (help, "WBS status types": Planned, Active, Inactive, What-If).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WbsStatus {
    Planned,
    /// A new WBS element's status: SAM's XER export has always written WS_Open for every non-project element.
    #[default]
    Active,
    Inactive,
    WhatIf,
}

impl WbsStatus {
    /// In the order the standard Status lists show them (the Projects window's Status list, `ProjectStatus::ALL`).
    pub const ALL: [Self; 4] = [Self::Planned, Self::Active, Self::Inactive, Self::WhatIf];

    pub fn label(self) -> &'static str {
        match self {
            Self::Planned => "Planned",
            Self::Active => "Active",
            Self::Inactive => "Inactive",
            Self::WhatIf => "What-If",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.label().eq_ignore_ascii_case(label.trim()))
    }

    /// PROJWBS.status_code. WS_Open is the standard (every captured export of an Active element); the other three follow the
    /// codes the XML writer maps (exchange compat_xml.rs WBS_STATUS) and are to be confirmed against an export of each
    /// status.
    pub fn xer_code(self) -> &'static str {
        match self {
            Self::Planned => "WS_Planned",
            Self::Active => "WS_Open",
            Self::Inactive => "WS_Close",
            Self::WhatIf => "WS_Whatif",
        }
    }

    /// A PROJWBS.status_code as or another tool writes it. Besides the standard codes, the spellings SAM's export wrote for
    pub fn from_xer_code(code: &str) -> Option<Self> {
        match code.trim() {
            "WS_Planned" => Some(Self::Planned),
            "WS_Open" => Some(Self::Active),
            "WS_Close" | "WS_Closed" | "WS_Inactive" => Some(Self::Inactive),
            "WS_Whatif" | "WS_WhatIf" | "WS_What-If" => Some(Self::WhatIf),
            _ => None,
        }
    }

    pub fn is_active(&self) -> bool {
        *self == Self::Active
    }
}

/// One WBS element's Status and Anticipated Start / Finish. Dates are `YYYY-MM-DD HH:MM`, SAM's project date form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WbsDetails {
    #[serde(default, skip_serializing_if = "WbsStatus::is_active")]
    pub status: WbsStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anticipated_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anticipated_finish: Option<String>,
}

impl WbsDetails {
    /// The standard values for a new element: Active, no anticipated dates.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self, label: &str) -> Result<(), String> {
        for (name, date) in [("Anticipated Start", &self.anticipated_start), ("Anticipated Finish", &self.anticipated_finish)] {
            if let Some(text) = date {
                valid_date(text).map_err(|e| format!("WBS {label}: {name} {e}"))?;
            }
        }
        Ok(())
    }
}

/// `YYYY-MM-DD HH:MM`, a real date and time.
pub fn valid_date(text: &str) -> Result<(), String> {
    let parsed = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.map_err(|_| format!("{text:?}: use a valid YYYY-MM-DD HH:MM date"))?;
    if parsed.format("%Y-%m-%d %H:%M").to_string() != text {
        return Err(format!("{text:?}: use a valid YYYY-MM-DD HH:MM date"));
    }
    Ok(())
}

/// The element's values as SAM holds them (the standard new-element values where it holds none).
pub fn of(doc: &ProjectDocument, id: &str) -> WbsDetails {
    doc.wbs_details.as_ref().and_then(|map| map.get(id)).cloned().unwrap_or_default()
}

/// The values a projection writes: the document's own map, or `fallback` (the retained file's values, read afresh)
/// when the document never read them (see the module note).
pub fn effective<'a>(doc: &'a ProjectDocument, fallback: Option<&'a BTreeMap<String, WbsDetails>>) -> Option<&'a BTreeMap<String, WbsDetails>> {
    doc.wbs_details.as_ref().or(fallback)
}

/// The values a fresh read of the retained file gives (keyed by the file's WBS codes), keyed by the document's current
/// codes (a WBS code changed since import keeps its file code in `wbs_source_codes`).
pub fn in_current_codes(doc: &ProjectDocument, file: &BTreeMap<String, WbsDetails>) -> BTreeMap<String, WbsDetails> {
    doc.input
.wbs
.iter()
.filter_map(|w| file.get(doc.wbs_source_code(&w.id)).map(|d| (w.id.clone(), d.clone())))
.collect()
}

fn root_id(doc: &ProjectDocument) -> Option<&str> {
    doc.input.wbs.iter().find(|w| w.parent.is_none()).map(|w| w.id.as_str())
}

/// Every key is a WBS element of the document, every entry differs from the defaults, dates are valid, and the
/// project's own element holds no status (its Status is the project's).
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    let Some(map) = &doc.wbs_details else { return Ok(()) };
    let root = root_id(doc);
    for (id, details) in map {
        let label: String = id.chars().take(64).collect();
        if !doc.input.wbs.iter().any(|w| &w.id == id) {
            return Err(format!("WBS status and anticipated dates for {label:?}: no such WBS element in the project"));
        }
        if details.is_default() {
            return Err(format!("WBS {label}: a record of default values is stored as no record"));
        }
        if Some(id.as_str()) == root && !details.status.is_active() {
            return Err(format!("WBS {label} is the project's own element: its Status is the project's Status (Project Details)"));
        }
        details.validate(&label)?;
    }
    Ok(())
}

/// Set one element's values (a default value removes its entry). The map becomes SAM's own from here on.
pub fn set(doc: &mut ProjectDocument, id: &str, details: WbsDetails) -> Result<(), String> {
    let Some(node) = doc.input.wbs.iter().find(|w| w.id == id) else {
        return Err("Unknown WBS".into());
    };
    if node.parent.is_none() && !details.status.is_active() {
        return Err("The project's own WBS element takes the project's Status; change it in Project Details.".into());
    }
    details.validate(id)?;
    let map = doc.wbs_details.get_or_insert_with(BTreeMap::new);
    if details.is_default() {
        map.remove(id);
    } else {
        map.insert(id.to_owned(), details);
    }
    Ok(())
}

/// The entries of one element follow a WBS code change.
pub fn rekey(doc: &mut ProjectDocument, old: &str, new: &str) {
    if let Some(map) = doc.wbs_details.as_mut()
        && let Some(details) = map.remove(old)
    {
        map.insert(new.to_owned(), details);
    }
}

/// The element is gone (deleted or merged away).
pub fn remove(doc: &mut ProjectDocument, id: &str) {
    if let Some(map) = doc.wbs_details.as_mut() {
        map.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_read_compat_and_sam_spellings_and_write_compat_codes() {
        for status in WbsStatus::ALL {
            assert_eq!(WbsStatus::from_xer_code(status.xer_code()), Some(status));
            assert_eq!(WbsStatus::from_label(status.label()), Some(status));
        }
        assert_eq!(WbsStatus::from_xer_code("WS_Inactive"), Some(WbsStatus::Inactive));
        assert_eq!(WbsStatus::from_xer_code("WS_What-If"), Some(WbsStatus::WhatIf));
        assert_eq!(WbsStatus::from_xer_code("WS_Unknown"), None);
    }

    #[test]
    fn default_details_serialize_to_an_empty_object_and_dates_are_checked() {
        assert_eq!(serde_json::to_string(&WbsDetails::default()).unwrap(), "{}");
        let planned = WbsDetails { status: WbsStatus::Planned, anticipated_start: Some("2027-01-04 08:00".into()), anticipated_finish: None };
        assert_eq!(serde_json::to_string(&planned).unwrap(), r#"{"status":"planned","anticipated_start":"2027-01-04 08:00"}"#);
        assert!(planned.validate("A").is_ok());
        let bad = WbsDetails { anticipated_finish: Some("2027-02-30 08:00".into()), ..WbsDetails::default() };
        assert!(bad.validate("A").is_err());
    }
}
