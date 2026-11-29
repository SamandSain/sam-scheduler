//! SDEF on a SAM project (EXCHANGE-009): the import check and the export that the command line and the desktop
//! File > Import / Export share, so both refuse and write the same things. One project; SAM's own reading of the layout.
use crate::{write_new, Result, Session};
use sam_exchange::{msp_xml, project_import::ImportContext, sdef};
use std::path::Path;

/// Read an SDEF file's bytes as a SAM project and prove the session accepts it; nothing is written. The typed project
/// must also be accepted as a SAM project, so a preview never succeeds on a file the import then refuses.
pub fn import_check(bytes: Vec<u8>, context: ImportContext) -> Result<(msp_xml::MspPreview, Session)> {
    let imported = msp_xml::preview(msp_xml::Format::Sdef, bytes, context)?;
    let session = Session::new(imported.document.clone()).map_err(|e| format!("SDEF: {e}. The file was not imported."))?;
    Ok((imported, session))
}

impl Session {
    /// Write the project as an SDEF file to a new path; refuses what SDEF cannot carry and writes nothing then.
    pub fn export_sdef(&self, path: &Path) -> Result<sdef::SdefExportReport> {
        let state = self.state();
        if !state.baselines.is_empty() {
            return Err("Export of local baselines to SDEF is unsupported. Nothing was written.".into());
        }
        if state.accepted_leveling.is_some() {
            return Err("Accepted leveling is separate from CPM and cannot be written into SDEF. Nothing was written.".into());
        }
        let export = sdef::export(self.document())?;
        write_new(path, &export.bytes)?;
        Ok(export.report)
    }
}
