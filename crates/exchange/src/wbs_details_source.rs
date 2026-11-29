//! them, keyed by the document's current WBS codes. The commands read them before the first
//! change of a WBS element's values, so the elements the change does not name keep what the file has.
use crate::{TextEncoding, project_import::{self, ImportContext}};
use sam_domain::{wbs_details::{WbsDetails, in_current_codes}, workspace::ProjectDocument};
use std::collections::BTreeMap;

pub fn retained(doc: &ProjectDocument) -> Result<BTreeMap<String, WbsDetails>, String> {
    let Some(source) = &doc.source_xer else { return Ok(BTreeMap::new()) };
    let context = ImportContext::from_settings(&doc.settings);
    let file = if let Some(xml) = crate::xml_import::retained_xml(source)? {
        crate::xml_import::project_only(xml, context, true)?.document.wbs_details
    } else {
        project_import::preview_source_cached(&source.bytes, TextEncoding::parse(&source.encoding)?, &context)?.document.wbs_details.clone()
    };
    Ok(file.map(|file| in_current_codes(doc, &file)).unwrap_or_default())
}
