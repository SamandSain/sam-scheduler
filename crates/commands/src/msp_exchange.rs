//! Microsoft Project XML and MPX on a SAM project (EXCHANGE-005, EXCHANGE-006): the import check and the XML
//! export that the command line and the desktop File > Import / Export pages share, so both refuse and write the
//! same things. One project, no resources; MPX is read only. SAM's own specification.
use crate::{write_new, Result, Session};
use sam_exchange::{msp_xml, project_import::ImportContext};
use std::path::Path;

/// Read a Microsoft Project XML or MPX file's bytes as a SAM project and prove the session accepts it; nothing is
/// written. The typed project must also be accepted as a SAM project, so a preview never succeeds on a file the
/// import then refuses.
pub fn import_check(format: msp_xml::Format, bytes: Vec<u8>, context: ImportContext) -> Result<(msp_xml::MspPreview, Session)> {
    let imported = msp_xml::preview(format, bytes, context)?;
    crate::validation::validate_new_ids(&imported.document).map_err(|e| format!("Microsoft Project: {}. The file was not imported.", e.trim_end_matches('.')))?;
    let session = Session::new(imported.document.clone()).map_err(|e| format!("Microsoft Project: {e}. The file was not imported."))?;
    Ok((imported, session))
}

/// Both CLI steps hash the whole typed result and its report before a workspace is opened for writing.
pub fn approval(preview: &msp_xml::MspPreview, session: &Session) -> Result<String> {
    let bytes = serde_json::to_vec(&("mspdi-import-v1", &preview.report, session.state()))
.map_err(|err| err.to_string())?;
    Ok(sam_domain::sha256(&bytes))
}

impl Session {
    /// Write the project as Microsoft Project XML to a new path; refuses what the format cannot carry and writes
    /// nothing then.
    pub fn export_msp(&self, path: &Path) -> Result<msp_xml::MspExportReport> {
        self.export_msp_version(path, msp_xml::MspVersion::Xml2010)
    }

    /// As [`Self::export_msp`], in the Microsoft Project XML version the standard Export wizard names (XML 2002/3 to 2019;
    pub fn export_msp_version(&self, path: &Path, version: msp_xml::MspVersion) -> Result<msp_xml::MspExportReport> {
        let (bytes, report) = self.export_msp_version_bytes(version)?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The Microsoft Project XML as bytes, with its report; refuses what the format cannot carry. Nothing is written.
    pub fn export_msp_version_bytes(&self, version: msp_xml::MspVersion) -> Result<(Vec<u8>, msp_xml::MspExportReport)> {
        let state = self.state();
        // A Level of Effort or WBS Summary task is written with the duration Schedule gave it (the standard behaviour writes the
        // calculated span); a stored figure from before a logic edit, or none on a SAM-made project, would give
        // Microsoft Project a fixed task of the wrong length (review F59-1).
        let spans_needed = self.document().input.activities.iter().any(|a| matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary"));
        if spans_needed {
            let fresh = match &state.calculation {
                Some(calc) => crate::current(self.document(), calc)?,
                None => false,
            };
            if !fresh {
                return Err("Level of Effort and WBS Summary activities take their duration from Schedule: Schedule the project first (its saved calculation is missing or out of date); if Schedule refuses the project, what it says must be fixed first. Nothing was written.".into());
            }
        }
        // The 25.12 release's layout, the only Microsoft Project XML writer, from the calculated XER.
        let now = crate::uncefact_exchange::now_stamp()?;
        let currency = self.project_currency();
        // A project read from a Microsoft Project file has no original XER, so the XER exports refuse it; the standard behaviour exports a project it
        // imported from Microsoft Project in every format, so this export is written from the XER form of its typed projection.
        // The project's typed resources and assignments are written into the XER form beside the retained projection's rows.
        crate::resource_copy::install_baseline_typer();
        let xer = match sam_exchange::xml_import::as_msp_xer_origin(self.document())? {
            Some(form) => self.xer_export_bytes_of(&form, now.get(..10).unwrap_or(&now), &currency)?,
            None => self.xer_export_bytes(now.get(..10).unwrap_or(&now), &currency)?,
        };
        // XML imports already own the assignments Schedule uses. Rebuilding them from ordinary work
        // columns would discard details such as the primary resource on the next export.
        let typed = if msp_xml::is_xml_origin(self.document()) {
            msp_xml::assignment_records(&self.document().input)
        } else {
            self.typed_assignments_of(&xer)
        };
        let export = sam_exchange::msp_compat::export_typed(&xer, &now, version, &typed)?;
        Ok((export.bytes, export.report))
    }

    /// SAM's typed form of every assignment of the XER the export is written from, as JSON by Activity ID and the resource's short
    /// name: the assignments Schedule of that file calculates with (a file's rows typed as its own Schedule types them), which
    /// the Microsoft Project XML carries beside its own fields so the file reads back as the same schedule. An XER that does not
    /// type (Schedule refuses it) gives none, and the Microsoft Project fields decide.
    fn typed_assignments_of(&self, xer: &[u8]) -> std::collections::HashMap<(String, String), String> {
        let settings = &self.document().settings;
        let context = sam_exchange::project_import::ImportContext {
            automatic_scheduling: settings.automatic_scheduling,
            level_during_scheduling: settings.level_during_scheduling,
            recalculate_assignment_costs: settings.recalculate_assignment_costs,
            admin_use_assigned_calendar_conversions: settings.admin_use_assigned_calendar_conversions,
        };
        let preview = [sam_exchange::TextEncoding::Utf8, sam_exchange::TextEncoding::Windows1252].into_iter()
.find_map(|encoding| sam_exchange::project_import::preview(xer.to_vec(), encoding, context.clone()).ok());
        let Some(preview) = preview else { return Default::default() };
        let Ok(projection) = crate::resource_copy::schedule_projection(&preview.document) else { return Default::default() };
        msp_xml::assignment_records(&projection.input)
    }

    /// The currency the project's own prices are in (review S-4): the one currency its resource prices and assignment
    /// costs use, USD for a project with none; a project in several currencies gives the first, and the XER export
    /// then refuses it as it always has. A project read from the standard behaviour keeps its XER currency whatever this says.
    pub fn project_currency(&self) -> String {
        project_currency_of(self.document())
    }

    /// Write the project, or only its resources, as MPX to a new path (EXCHANGE-006); refuses what the format
    /// cannot carry and writes nothing then.
    pub fn export_mpx(&self, path: &Path, resources_only: bool) -> Result<msp_xml::MspExportReport> {
        let (bytes, report) = self.export_mpx_bytes(resources_only)?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The MPX file as bytes, with its report; refuses what the format cannot carry. Nothing is written.
    pub fn export_mpx_bytes(&self, resources_only: bool) -> Result<(Vec<u8>, msp_xml::MspExportReport)> {
        let state = self.state();
        if !resources_only && state.accepted_leveling.is_some() {
            return Err("Accepted leveling is separate from CPM and cannot be written into MPX. Nothing was written.".into());
        }
        // A project read from an XER keeps its assignments in the retained file, not as typed ones: write MPX from the same
        // XER form the XML export uses, so both carry the same assignments (audit r34 finding 3).
        let xer = if self.document().resource_directory.is_empty() && self.document().source_xer.is_some() {
            let now = crate::uncefact_exchange::now_stamp()?;
            let currency = self.project_currency();
            let day = now.get(..10).unwrap_or(&now).to_owned();
            Some(match sam_exchange::xml_import::as_msp_xer_origin(self.document())? {
                Some(form) => self.xer_export_bytes_of(&form, &day, &currency)?,
                None => self.xer_export_bytes(&day, &currency)?,
            })
        } else {
            None
        };
        let export = msp_xml::export_mpx_with_xer(self.document(), resources_only, xer.as_deref())?;
        Ok((export.bytes, export.report))
    }
}

/// The currency a project's own prices are in (review S-4), from its document alone: the one every export, and Global
/// Change when it must state money for an assignment priced only by dated rates, takes it from. USD for a project with
/// no price at all.
pub fn project_currency_of(doc: &sam_domain::workspace::ProjectDocument) -> String {
    let mut found: Vec<String> = Vec::new();
    let mut add = |c: &str| {
        if !c.is_empty() && !found.iter().any(|f| f == c) {
            found.push(c.to_owned());
        }
    };
    for r in &doc.resource_directory {
        if let Some(m) = &r.flat_price_per_hour {
            add(&m.currency);
        }
    }
    for a in &doc.input.activities {
        for v in &a.resources {
            if let Ok(r) = sam_domain::assignments::ResourceAssignment::read(v) {
                if let Some(m) = r.pricing.as_ref().and_then(|p| p.override_price_per_hour.as_ref()) {
                    add(&m.currency);
                }
                if let Some(m) = &r.planned_cost {
                    add(&m.currency);
                }
            }
        }
    }
    found.into_iter().next().unwrap_or_else(|| "USD".to_owned())
}

