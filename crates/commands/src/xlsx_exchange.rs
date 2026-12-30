//! XLSX export and import of a SAM project (EXCHANGE-007 part 1): the project's XER tables as a
//! workbook. Export writes the same XER the XER export would write, as a workbook;
//! import rebuilds that XER from a workbook and runs the ordinary XER import on it, so every
//! XER import rule, preview and refusal applies unchanged.
use crate::{Result, Session, current, validate, write_new};
use sam_exchange::{
    project_import::{ImportContext, Preview},
    xlsx, xlsx_template, TextEncoding,
};
use std::path::Path;

impl Session {
    /// The XER bytes the XER export (`export_xer`) would write for this project, without writing them.
    pub(crate) fn xer_export_bytes(&self, exported_on: &str, currency: &str) -> Result<Vec<u8>> {
        match self.as_own()? {
            Some(own) => own.xer_export_bytes_of(own.document(), exported_on, currency),
            None => self.xer_export_bytes_of(self.document(), exported_on, currency),
        }
    }

    /// `xer_export_bytes` for `doc`, the session's project or its XER form (a Microsoft Project file's project, whose Microsoft Project XML
    /// export is written from the calculated XER as expected: The standard behaviour exports any project it imported).
    pub(crate) fn xer_export_bytes_of(&self, doc: &sam_domain::workspace::ProjectDocument, exported_on: &str, currency: &str) -> Result<Vec<u8>> {
        validate(doc)?;
        if let Some(source) = &doc.source_xer {
            sam_exchange::xml_import::xer_export_guard(source)?;
        }
        let export = if doc.source_xer.is_some() {
            let leveled = match &self.state.calculation {
                Some(calc) if current(self.document(), calc)? => self.output_calculation()?,
                Some(_) => return Err("Calculation is stale; schedule again before XLSX export".into()),
                None => None,
            };
            sam_exchange::source_schedule::export(doc, leveled.as_ref())?
        } else {
            sam_exchange::project_export::export(doc, exported_on, currency)?
        };
        Ok(export.bytes)
    }

    fn workbook_report(&self, export: xlsx::XlsxExport, date: &str, currency: &str) -> Result<(Vec<u8>, xlsx::XlsxExportReport)> {
        let mut report = export.report;
        if self.document().source_xer.is_some() {
            report.notes.push(crate::xer_export::imported_choices_warning(date, currency));
        }
        Ok((export.bytes, report))
    }

    fn workbook_source(&self, date: &str, currency: &str) -> Result<Vec<u8>> {
        sam_exchange::project_export::require_export_choices(date, currency)?;
        self.xer_export_bytes(date, currency)
    }

    /// Write the project's XER tables to a new workbook. Refuses what the XER export refuses.
    pub fn export_xlsx(&self, path: &Path, exported_on: &str, currency: &str) -> Result<xlsx::XlsxExportReport> {
        let (bytes, report) = self.export_xlsx_bytes(exported_on, currency)?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The workbook as bytes, with its report; nothing is written (the browser downloads the bytes).
    pub fn export_xlsx_bytes(&self, exported_on: &str, currency: &str) -> Result<(Vec<u8>, xlsx::XlsxExportReport)> {
        let export = xlsx::export(&self.workbook_source(exported_on, currency)?)?;
        self.workbook_report(export, exported_on, currency)
    }

    /// The same project as a subjects workbook (EXCHANGE-007 part 2: worksheets named for their subject,
    /// display column titles in row 1). Same refusals; the workbook imports through the ordinary XLSX import.
    pub fn export_xlsx_subjects(&self, path: &Path, exported_on: &str, currency: &str) -> Result<xlsx::XlsxExportReport> {
        let (bytes, report) = self.export_xlsx_subjects_bytes(exported_on, currency)?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The workbook as bytes, with its report; nothing is written (the browser downloads the bytes).
    pub fn export_xlsx_subjects_bytes(&self, exported_on: &str, currency: &str) -> Result<(Vec<u8>, xlsx::XlsxExportReport)> {
        let export = xlsx::export_subjects(&self.workbook_source(exported_on, currency)?)?;
        self.workbook_report(export, exported_on, currency)
    }

    /// The project as the 25.12 release's Spreadsheet (XLSX) export writes it with the default template (TASK, TASKPRED, PROJCOST,
    /// RSRC, TASKRSRC and USERDATA worksheets). Same refusals; write-only (SAM reads back its own layouts).
    pub fn export_xlsx_compat(&self, path: &Path, exported_on: &str, currency: &str) -> Result<xlsx::XlsxExportReport> {
        let (bytes, report) = self.export_xlsx_compat_bytes(exported_on, currency)?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The workbook as bytes, with its report; nothing is written (the browser downloads the bytes).
    pub fn export_xlsx_compat_bytes(&self, exported_on: &str, currency: &str) -> Result<(Vec<u8>, xlsx::XlsxExportReport)> {
        let export = sam_exchange::xlsx_compat::export(&self.workbook_source(exported_on, currency)?)?;
        self.workbook_report(export, exported_on, currency)
    }

    /// The same project as a workbook shaped by a SAM template (EXCHANGE-007 part 3: only the template's
    /// worksheets and columns). Same refusals; read it back with `preview_workspace_xlsx_template`.
    pub fn export_xlsx_template(&self, path: &Path, exported_on: &str, currency: &str, template: &xlsx_template::Template) -> Result<xlsx::XlsxExportReport> {
        let (bytes, report) = self.export_xlsx_template_bytes(exported_on, currency, template)?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The workbook as bytes, with its report; nothing is written (the browser downloads the bytes).
    pub fn export_xlsx_template_bytes(&self, exported_on: &str, currency: &str, template: &xlsx_template::Template) -> Result<(Vec<u8>, xlsx::XlsxExportReport)> {
        let export = xlsx_template::export(&self.workbook_source(exported_on, currency)?, template)?;
        self.workbook_report(export, exported_on, currency)
    }
}

/// A workbook as the previews of the projects it holds; writes nothing. The workbook's rebuilt XER is
/// the retained source of each imported project.
pub fn preview_workspace_xlsx(bytes: &[u8], context: ImportContext) -> Result<(Vec<Preview>, xlsx::XlsxImportReport)> {
    let imported = xlsx::to_xer(bytes)?;
    let previews = sam_exchange::project_import::preview_workspace(imported.xer, TextEncoding::Utf8, context)?;
    for preview in &previews {
        validate(&preview.document)?;
        crate::validation::validate_new_ids(&preview.document)?;
        crate::validation::validate_new_source_resources(&preview.document)?;
    }
    Ok((previews, imported.report))
}

/// A workbook read through a SAM template (part 3) as the previews of the projects it holds; writes nothing.
/// The XER that the template rebuilds must hold what the ordinary XER import needs; its refusals apply unchanged.
pub fn preview_workspace_xlsx_template(bytes: &[u8], template: &xlsx_template::Template, context: ImportContext) -> Result<(Vec<Preview>, xlsx::XlsxImportReport)> {
    let imported = xlsx_template::to_xer(bytes, template)?;
    let previews = sam_exchange::project_import::preview_workspace(imported.xer, TextEncoding::Utf8, context)?;
    for preview in &previews {
        validate(&preview.document)?;
        crate::validation::validate_new_ids(&preview.document)?;
        crate::validation::validate_new_source_resources(&preview.document)?;
    }
    Ok((previews, imported.report))
}
