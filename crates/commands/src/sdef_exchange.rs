//! SDEF on a SAM project (EXCHANGE-009): the import check and the export that the command line and the desktop
//! File > Import / Export share, so both refuse and write the same things. One project; SAM's own reading of the layout.
use crate::{write_new, Result, Session};
use sam_exchange::{msp_xml, project_import::ImportContext, sdef};
use std::path::Path;

/// Read an SDEF file's bytes as a SAM project and prove the session accepts it; nothing is written. The typed project
/// must also be accepted as a SAM project, so a preview never succeeds on a file the import then refuses.
pub fn import_check(bytes: Vec<u8>, context: ImportContext) -> Result<(msp_xml::MspPreview, Session)> {
    let imported = msp_xml::preview(msp_xml::Format::Sdef, bytes, context)?;
    crate::validation::validate_new_ids(&imported.document).map_err(|e| format!("SDEF: {}. The file was not imported.", e.trim_end_matches('.')))?;
    let session = Session::new(imported.document.clone()).map_err(|e| format!("SDEF: {e}. The file was not imported."))?;
    Ok((imported, session))
}

impl Session {
    /// Write the project as an SDEF file to a new path; refuses what SDEF cannot carry and writes nothing then.
    pub fn export_sdef(&self, path: &Path) -> Result<sdef::SdefExportReport> {
        let (bytes, report) = self.export_sdef_bytes()?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The SDEF file as bytes, with its report; refuses what SDEF cannot carry. Nothing is written. Its dates and float are those of
    /// the current Schedule, its costs and codes those of the project's XER form, which the Microsoft Project export reads too.
    pub fn export_sdef_bytes(&self) -> Result<(Vec<u8>, sdef::SdefExportReport)> {
        let state = self.state();
        if state.accepted_leveling.is_some() {
            return Err("Accepted leveling is separate from CPM and cannot be written into SDEF. Nothing was written.".into());
        }
        let doc = self.document();
        let calculation = match &state.calculation {
            Some(calc) if crate::current(doc, calc)? => calc,
            _ => return Err("Schedule the project first (F9): an SDEF file holds its calculated dates and float. Nothing was written.".into()),
        };
        let now = crate::uncefact_exchange::now_stamp()?;
        let (date, currency) = (now.get(..10).unwrap_or(&now), self.project_currency());
        let xer = match sam_exchange::xml_import::as_any_xer_origin(doc)? {
            Some(form) => self.xer_export_bytes_of(&form, date, &currency)?,
            None => self.xer_export_bytes(date, &currency)?,
        };
        let mut export = sdef::export(doc, Some(calculation), Some(&xer))?;
        export.report.baselines_left_out = state.baselines.len();
        Ok((export.bytes, export.report))
    }
}
