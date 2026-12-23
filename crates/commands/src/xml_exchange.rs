//! Editable XML on a SAM project (EXCHANGE-004 part 3): the preview, import check and export that the command
//! line and the desktop share, so both refuse and write the same things. A file may be a plain `.xml` or a ZIP archive
//! holding exactly one `.xml` (`sam_exchange::xml_zip`); an export whose new file name ends in `.zip` is the XML
//! wrapped in a one-entry archive.
use crate::{write_new, Result, Session};
use sam_exchange::{project_import::ImportContext, xml_export, xml_import, xml_zip};
use std::io::Read;
use std::path::Path;

/// Read a plain XML (up to the semantic limit, checked later by the import) or a ZIP archive of one.
pub fn read_xml(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    std::fs::File::open(path)
.map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?
.take(xml_zip::MAX_ARCHIVE_BYTES as u64 + 1)
.read_to_end(&mut bytes)
.map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    if bytes.len() > xml_zip::MAX_ARCHIVE_BYTES {
        return Err(format!("{} is larger than {} MiB.", path.display(), xml_zip::MAX_ARCHIVE_BYTES / 1024 / 1024));
    }
    xml_zip::unpack_if_zip(bytes)
}

/// The preview and the import share this: the typed project must also be accepted as a SAM project (name lengths,
/// duplicate relationships and the other project rules), so a preview never succeeds on a file the import then refuses.
pub fn import_check(path: &Path, context: ImportContext) -> Result<(xml_import::XmlPreview, Session)> {
    let imported = xml_import::preview(read_xml(path)?, context)?;
    crate::validation::validate_new_ids(&imported.document).map_err(|e| format!("XML: {}. The XML was not imported.", e.trim_end_matches('.')))?;
    crate::validation::validate_new_source_resources(&imported.document).map_err(|e| format!("XML: {}. The XML was not imported.", e.trim_end_matches('.')))?;
    let session = Session::new(imported.document.clone()).map_err(|e| format!("XML: {e}. The XML was not imported."))?;
    Ok((imported, session))
}

/// Preview only: nothing is written.
pub fn preview_xml(path: &Path, context: ImportContext) -> Result<xml_import::XmlPreview> {
    import_check(path, context).map(|checked| checked.0)
}

/// X9: the same check for an XML of one or several projects (`xml_import::preview_packet`). Each project must also
/// be accepted as a SAM project; the first refusal names its project and nothing is imported.
pub fn import_packet_check(path: &Path, context: ImportContext) -> Result<Vec<xml_import::XmlPreview>> {
    let previews = xml_import::preview_packet(read_xml(path)?, context)?;
    for preview in &previews {
        crate::validation::validate_new_ids(&preview.document).map_err(|e| format!("XML project {}: {}. The XML was not imported.", preview.report.project_id, e.trim_end_matches('.')))?;
        crate::validation::validate_new_source_resources(&preview.document).map_err(|e| format!("XML project {}: {}. The XML was not imported.", preview.report.project_id, e.trim_end_matches('.')))?;
        Session::new(preview.document.clone()).map_err(|e| format!("XML project {}: {e}. The XML was not imported.", preview.report.project_id))?;
    }
    Ok(previews)
}

/// Preview of every project in the file: nothing is written.
pub fn preview_xml_packet(path: &Path, context: ImportContext) -> Result<Vec<xml_import::XmlImportReport>> {
    Ok(import_packet_check(path, context)?.into_iter().map(|p| p.report).collect())
}

fn write_xml(path: &Path, bytes: &[u8]) -> Result<()> {
    let zipped = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if zipped {
        let stem = path.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).ok_or("Choose a file name for the archive.")?;
        let entry = if stem.to_ascii_lowercase().ends_with(".xml") { stem.to_string() } else { format!("{stem}.xml") };
        write_new(path, &xml_zip::pack(&entry, bytes)?)
    } else {
        write_new(path, bytes)
    }
}

/// X9: write several projects' XML as one file. Each project passes the same checks as its own export; then the
/// parts are joined with one copy of each shared definition (`xml_export::export_set`). Nothing is written on a refusal.
pub fn export_xml_set(sessions: &[Session], path: &Path) -> Result<xml_export::XmlSetExportReport> {
    let mut last_number = 0;
    let parts = sessions
.iter()
.map(|session| {
            let code = session.document().input.project.id.clone();
            let export = if sessions.len() > 1 && !session.came_from_xml() {
                session.generated_xml(Some(&mut last_number))
            } else {
                session.export_xml_bytes()
            };
            export.map(|export| (code.clone(), export)).map_err(|e| format!("{code}: {e}"))
        })
.collect::<Result<Vec<_>>>()?;
    let set = xml_export::export_set(parts)?;
    write_xml(path, &set.bytes)?;
    Ok(set.report)
}

impl Session {
    /// True when the open project came from XML (its XML is retained and the XER exports refuse it).
    pub fn came_from_xml(&self) -> bool {
        self.document().source_xer.as_ref().is_some_and(|source| matches!(xml_import::retained_xml(source), Ok(Some(_))))
    }

    /// The unchanged original source as a new XER file. A project made from SAM's XML has no XER source (its XER-shaped
    /// projection is not what was imported), so it is refused in plain words, naming the XML export; every
    /// "export source" caller (command line, agent, batches, desktop) goes through here.
    pub fn export_unchanged_source(&self, path: &std::path::Path) -> crate::Result<()> {
        let document = self.document();
        let source = document.original_source_xer.as_ref().or(document.source_xer.as_ref());
        if source.is_some_and(|s| matches!(xml_import::retained_xml(s), Ok(Some(_)))) {
            return Err("This project was imported from an XML file, so it has no unchanged original XER. Nothing was written. Use export-xml to get the XML it came from.".into());
        }
        self.export_original_xer(path)
    }

    /// The project's XML without writing it. Baselines are written only when they are exactly the BaselineProjects of
    /// the retained XML (X9: `xml_baseline_import::exportable`); what the file does not carry is in `not_written`.
    pub fn export_xml_bytes(&self) -> Result<xml_export::XmlExport> {
        let state = self.state();
        // The standard behaviour writes the leveled dates into its XML; an accepted scenario is written through the calculated XER
        // projection, which holds them, not from the retained XML's Schedule dates.
        if !self.came_from_xml() || state.accepted_leveling.is_some() {
            return self.compat_xml_from_xer();
        }
        let mut export = xml_export::export(self.document(), state.calculation.is_some())?;
        let retained = self.document().source_xer.as_ref().map(xml_import::retained_xml).transpose()?.flatten();
        if let Some(xml) = retained {
            match crate::xml_baseline_import::exportable(state, xml) {
                Ok(notes) => export.report.not_written.extend(notes),
                // A baseline made or changed in SAM is not in the retained file: The standard XML is written from the project
                // instead, every baseline as a BaselineProject (baselinexml); when that cannot be written either, the
                // first reason stands and nothing is written.
                Err(first) => return self.compat_xml_from_xer().map_err(|second| format!("{first} ({second})")),
            }
        }
        Ok(export)
    }

    /// `sam_exchange::compat_xml`): SAM's own XER export of it, calculated when SAM holds a Schedule result and otherwise
    /// inputs, written with the standard XML rules. A SAM-native project's XER is dated at its Data Date with USD as its
    /// currency (the XML export takes no currency); a retained source keeps its own.
    fn compat_xml_from_xer(&self) -> Result<xml_export::XmlExport> {
        self.generated_xml(None)
    }

    fn generated_xml(&self, packet_number: Option<&mut u64>) -> Result<xml_export::XmlExport> {
        use crate::xer_export::Mode;
        let state = self.state();
        let doc = self.document();
        let mode = if state.calculation.is_some() { Mode::Calculated } else { Mode::Inputs };
        let date = doc.input.project.data_date.get(..10).ok_or("Project Data Date has no date")?;
        let xer = self.build_xer(date, &money_currency(doc), None, mode)?;
        let encoding = sam_exchange::TextEncoding::parse(xer.report.encoding)?;
        let mut document = sam_exchange::XerDocument::parse_as_compat_loads(xer.bytes.clone(), encoding)?.0;
        // The project's risks as the standard Risk and ActivityRisk elements (gapsF2b).
        // Each local baseline as a BaselineProject after the Project, as the standard XML export writes baselines (baselinexml).
        let baselines = self.baseline_sources(date)?;
        if let Some(number) = packet_number {
            sam_exchange::compat_xml::number_for_packet(&mut document, &doc.input.project.id, &baselines, number)?;
        }
        let written = sam_exchange::compat_xml::from_xer_with_baselines(&document, &doc.input.project.id, &sam_domain::risk::risks_of(doc)?, &baselines)?;
        // The schema namespace follows the release the project came from.
        let (written, release_note) = sam_exchange::compat_xml::for_release(written, self.source_release());
        let mut not_written = written.not_written;
        not_written.extend(release_note);
        not_written.extend(xer.report.warnings.iter().map(|w| format!("XER: {w}")));
        // The two scheduling options this XML has no value for (decided 19 Dec 2026: SAM adds no element of its own to the format).
        let settings = &self.document().settings;
        if settings.progress_override_flag {
            not_written.push("Schedule options: Retained Logic and Progress Override are both set. This XML names one of them, so it reads back as Retained Logic.".into());
        }
        if settings.float_type_code.is_some()
            && self.document().input.activities.iter().any(|a| a.activity_type == "resource_dependent" && a.constraints.iter().any(|c| c["kind"].as_str().is_some_and(|k| k.contains("as_late_as_possible"))))
        {
            not_written.push("Schedule options: this XML has no value for the project's Total Float option, so it reads back as Finish Float. The Total Float of As Late As Possible activities that are Resource Dependent can differ after a new Schedule.".into());
        }
        Ok(xml_export::XmlExport {
            report: xml_export::XmlExportReport {
                profile: sam_exchange::compat_xml::PROFILE,
                source_sha256: xer.report.sha256.clone(),
                sha256: sam_domain::sha256(&written.bytes),
                bytes: written.bytes.len(),
                unchanged: false,
                edits: vec![],
                note: "Source XML written from SAM's own XER export of this project (calculated after Schedule), with SAM's XML rules.",
                not_written,
            },
            bytes: written.bytes,
        })
    }

    /// SAM's own XER export of each local baseline's snapshot, with the baseline's name and Maintain Baselines details,
    /// for the XML's BaselineProject elements (oldest first, by Date Added then name). A snapshot with a saved
    /// calculation is exported calculated when that calculation still matches it, otherwise from its inputs.
    fn baseline_sources(&self, date: &str) -> Result<Vec<sam_exchange::compat_xml::BaselineSource>> {
        use crate::xer_export::Mode;
        let state = self.state();
        let owner = &state.document.input.project.id;
        let project_baseline = state.baseline_assignments.get(&sam_domain::baselines::BaselineSlot::Project);
        let mut held: Vec<(&String, &sam_domain::baselines::Baseline, String)> = state
.baselines
.iter()
.map(|(id, b)| (id, b, b.raw_name().unwrap_or_else(|| id.clone())))
.collect();
        held.sort_by(|a, b| (&a.1.date_added, &a.2).cmp(&(&b.1.date_added, &b.2)));
        let mut out = Vec::with_capacity(held.len());
        for (id, baseline, name) in held {
            let content = crate::baselines::dated_content(baseline.read(id, baseline.inherited_from.as_deref().unwrap_or(owner))?)?;
            let has_calculation = content.calculation.is_some();
            let mut snapshot = Session::new(content.document).map_err(|e| format!("Baseline {name:?}: {e}"))?;
            snapshot.state.calculation = content.calculation;
            let xer = match has_calculation.then(|| snapshot.build_xer(date, "USD", None, Mode::Calculated)) {
                Some(Ok(xer)) => xer,
                _ => snapshot.build_xer(date, "USD", None, Mode::Inputs).map_err(|e| format!("Baseline {name:?}: {e}"))?,
            };
            let encoding = sam_exchange::TextEncoding::parse(xer.report.encoding)?;
            let xer = sam_exchange::XerDocument::parse_as_compat_loads(xer.bytes, encoding)?.0;
            out.push(sam_exchange::compat_xml::BaselineSource {
                xer,
                name,
                type_name: baseline.baseline_type.clone(),
                date_added: baseline.date_added.clone(),
                last_update: baseline.last_update.clone(),
                project_baseline: project_baseline == Some(id),
            });
        }
        Ok(out)
    }

    /// Write the project's XML to a new file: the retained bytes when nothing changed, or the retained bytes with only
    /// the edited elements rewritten. A name ending in `.zip` holds the XML as `<name>.xml` in a one-entry archive.
    pub fn export_xml(&self, path: &Path) -> Result<xml_export::XmlExportReport> {
        let export = self.export_xml_bytes()?;
        write_xml(path, &export.bytes)?;
        Ok(export.report)
    }
}

/// The one currency a project's money is held in (a resource copy of a CAD file holds CAD), else USD: the XML export takes
/// no currency, and a project whose amounts are all in one currency must not be refused for not being in USD (tfR2).
fn money_currency(doc: &sam_domain::workspace::ProjectDocument) -> String {
    fn walk(value: &serde_json::Value, found: &mut std::collections::BTreeSet<String>) {
        match value {
            serde_json::Value::Object(map) => {
                if map.len() == 2 && matches!((map.get("currency"), map.get("amount")), (Some(serde_json::Value::String(_)), Some(serde_json::Value::String(_)))) {
                    if let Some(serde_json::Value::String(c)) = map.get("currency") {
                        found.insert(c.clone());
                    }
                } else {
                    map.values().for_each(|v| walk(v, found));
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| walk(v, found)),
            _ => {}
        }
    }
    let mut found = std::collections::BTreeSet::new();
    if let Ok(value) = serde_json::to_value(doc) {
        walk(&value, &mut found);
    }
    match found.len() {
        1 => found.into_iter().next().unwrap_or_else(|| "USD".into()),
        _ => "USD".into(),
    }
}
