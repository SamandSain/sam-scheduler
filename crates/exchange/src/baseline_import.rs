//! Baselines carried in an imported file (B30 follow-up (k)).
//!
//! The 22.12 release exports a project's baselines with it: in an XER as further PROJECT rows whose orig_proj_id names the
//! project (ppmSchema.xml: "identifies the original project if this is a baseline project"), in XML as
//! BaselineProject elements whose OriginalProjectObjectId names it (refapibo.xsd). This reads them from a project's
//! retained source as complete project documents, through the ordinary XER and XML imports, for the reviewed
//! baseline import (commands `Session::import_baselines_from_source`). Nothing is saved here.
use crate::project_import::ImportContext;
use sam_domain::{baselines::BaselineMeta, workspace::ProjectDocument};

/// The name of the baseline the file gives the project as its own: `sum_base_proj_id` in an XER, `CurrentBaselineProjectObjectId` in XML.
pub fn current(doc: &ProjectDocument, context: ImportContext) -> Result<Option<String>, String> {
    let Some(working) = doc.source_xer.as_ref() else { return Ok(None) };
    if let Some(xml) = crate::xml_import::retained_xml(working)? {
        let packet = crate::xml_import::baseline_packet(xml, context)?;
        let crate::xml_import::ProjectBaselineReference::ObjectId(id) = packet.project_baseline else { return Ok(None) };
        return Ok(packet.baselines.into_iter().find(|baseline| baseline.object_id == id).map(|baseline| baseline.name));
    }
    match doc.original_source_xer.as_ref() { Some(packet) => crate::project_import::current_baseline(packet, working), None => Ok(None) }
}

/// Each baseline of the project the document was imported as: its name, its project document and the standard Baseline
/// Type, Date Added and Last Update Date for it.
pub fn from_document(doc: &ProjectDocument, context: ImportContext) -> Result<Vec<(String, ProjectDocument, BaselineMeta)>, String> {
    let Some(working) = doc.source_xer.as_ref() else {
        return Err("This project keeps no retained source schedule, so it has no imported baselines.".into());
    };
    if let Some(xml) = crate::xml_import::retained_xml(working)? {
        return crate::xml_import::baselines(xml, context);
    }
    // A single-project XER holds no baselines; a packet keeps the whole file as the original source.
    let Some(packet) = doc.original_source_xer.as_ref() else { return Ok(vec![]) };
    let meta = crate::project_import::baseline_meta(packet, working)?;
    Ok(crate::project_import::baseline_previews(packet, working, context)?
.into_iter()
.map(|(name, preview)| {
            let details = meta.get(&name).cloned().unwrap_or_default();
            (name, preview.document, details)
        })
.collect())
}
