//! A WBS element's WBS category value.
//!
//! `ProjectDocument.wbs_categories` maps a WBS ID to one value name of the workspace's WBS category (Admin
//! Categories, WBS Categories tab). An element without a value is absent from the map. The standard behaviour keeps the same thing as
//! PROJWBS.phase_id, a reference into its PHASE table (the WBS category dictionary), and in XML as
//! WBS.WBSCategoryObjectId into WBSCategory elements; SAM keeps the value's name, so a project file stands on its
//! own. The Admin Categories assignment guard counts these values (`categories_in_use`), so a value a project uses
//! cannot be removed from or renamed in the dictionary.
use crate::workspace::ProjectDocument;
use std::collections::BTreeSet;

/// Every key is a WBS element of the document and every value follows the category name rule.
pub fn validate_categories(doc: &ProjectDocument) -> Result<(), String> {
    for (id, value) in &doc.wbs_categories {
        if !doc.input.wbs.iter().any(|w| &w.id == id) {
            let label: String = id.chars().take(64).collect();
            return Err(format!("WBS category value for {label:?}: no such WBS element in the project"));
        }
        crate::categories::valid_name("WBS category value", value)?;
    }
    Ok(())
}

/// The WBS category values the document's WBS elements use.
pub fn categories_in_use(doc: &ProjectDocument) -> BTreeSet<String> {
    doc.wbs_categories.values().cloned().collect()
}

/// Set (`Some`) or clear (`None`) the value of one WBS element. The value must follow the category name rule; the
/// caller offers the dictionary's values (the dialog lists only those).
pub fn set(doc: &mut ProjectDocument, id: &str, value: Option<&str>) -> Result<(), String> {
    if !doc.input.wbs.iter().any(|w| w.id == id) {
        return Err("Unknown WBS".into());
    }
    match value {
        Some(value) => {
            crate::categories::valid_name("WBS category value", value)?;
            if doc.wbs_categories.get(id).map(String::as_str) == Some(value) {
                return Err(format!("WBS {id} already has the WBS category value \"{value}\""));
            }
            doc.wbs_categories.insert(id.to_owned(), value.to_owned());
        }
        None => {
            if doc.wbs_categories.remove(id).is_none() {
                return Err(format!("WBS {id} has no WBS category value to clear"));
            }
        }
    }
    Ok(())
}
