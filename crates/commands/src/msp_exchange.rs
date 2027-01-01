//! Microsoft Project XML and MPX on a SAM project (EXCHANGE-005, EXCHANGE-006): the import check and the XML
//! export that the command line and the desktop File > Import / Export pages share, so both refuse and write the
//! same things. One project, no resources; MPX is read only. SAM's own specification.
use crate::{write_new, Result, Session};
use sam_exchange::{msp_xml, project_import::ImportContext};
use std::path::Path;

/// Read a Microsoft Project XML or MPX file's bytes as a SAM project and prove the session accepts it; nothing is
/// written. The typed project must also be accepted as a SAM project, so a preview never succeeds on a file the
/// import then refuses.
/// What a file of Microsoft Project is, by what stands in it; None for a file of any other program.
pub fn program_format(bytes: &[u8]) -> Option<msp_xml::Format> {
    match msp_xml::Format::of_file(bytes, msp_xml::Format::Xml) {
        msp_xml::Format::Xml => crate::bring::is_microsoft(bytes).then_some(msp_xml::Format::Xml),
        other => Some(other),
    }
}
/// The dates a file of Microsoft Project holds itself, as the dates of an XER are kept (`file_dates`).
pub(crate) fn dates_of(preview: &msp_xml::MspPreview) -> Option<sam_domain::workspace::CalculatedSchedule> {
    let project = &preview.document.input.project.id;
    let rows: Vec<_> = preview.dates.rows().map(|(id, start, finish)| sam_domain::ActivityResult {
        key: sam_domain::ActivityKey { project: project.clone(), activity: id.to_owned() },
        values: [("early_start_date", start), ("early_end_date", finish)].into_iter().filter(|(_, date)| !date.is_empty()).map(|(name, date)| (name.to_owned(), date.to_owned())).collect(),
    }).collect();
    (!rows.is_empty()).then(|| crate::file_dates::held(rows))
}
pub fn import_check(format: msp_xml::Format, bytes: Vec<u8>, context: ImportContext) -> Result<(msp_xml::MspPreview, Session)> {
    let mut imported = msp_xml::preview(format, bytes, context)?;
    crate::validation::validate_new_ids(&imported.document).map_err(|e| format!("Microsoft Project: {}. The file was not imported.", e.trim_end_matches('.')))?;
    let mut session = Session::new(imported.document.clone()).map_err(|e| format!("Microsoft Project: {e}. The file was not imported."))?;
    match take_baselines(&mut session) {
        Ok(names) if names.is_empty() => {}
        Ok(names) => imported.report.notes.push(format!("Baselines read from the file: {}. The first one is the project's baseline.", names.join(", "))),
        Err(e) => imported.report.notes.push(format!("The file's baselines were left out: {e}.")),
    }
    // The person sees before importing which tasks SAM dates differently from the file. A project SAM cannot calculate as it is says so
    // when it is scheduled, as any other.
    if let Ok(mut trial) = Session::new(imported.document.clone()) {
        if trial.schedule().is_ok() {
            let dates = shown_dates(&trial);
            imported.report.notes.extend(imported.dates.compare(|id| dates.get(id).cloned()));
            imported.apart = imported.dates.apart(|id| dates.get(id).cloned());
        }
    }
    Ok((imported, session))
}
/// An imported calendar is known as "Calendar 3: Six Days"; as a calendar of SAM's own it is "Six Days", unless that name is taken.
fn plain_calendar_names(doc: &mut sam_domain::workspace::ProjectDocument) {
    let mut taken: std::collections::BTreeSet<String> = doc.input.calendars().map(|c| c.id.clone()).collect();
    let mut names: std::collections::BTreeMap<String, String> = Default::default();
    for c in doc.input.calendars() {
        let plain = c.id.strip_prefix("Calendar ").and_then(|rest| rest.split_once(": ")).filter(|(n, _)| n.bytes().all(|b| b.is_ascii_digit())).map(|(_, name)| name.trim());
        if let Some(name) = plain.filter(|n| !n.is_empty()) {
            if taken.insert(name.to_owned()) { names.insert(c.id.clone(), name.to_owned()); }
        }
    }
    let set = |id: &mut String| if let Some(name) = names.get(id) { id.clone_from(name); };
    for c in std::iter::once(&mut doc.input.calendar).chain(&mut doc.input.additional_calendars) {
        set(&mut c.id);
        c.base_calendar_id.as_mut().map(set);
    }
    doc.input.activities.iter_mut().for_each(|a| set(&mut a.calendar));
    for r in &mut doc.resource_directory { r.calendar_id.as_mut().map(set); }
    if let Some(record) = &mut doc.project_record { record.defaults.calendar_id.as_mut().map(set); }
}

/// The baselines of the Microsoft Project file a project came from, kept with the project as SAM's own; "Baseline" (the one that program
/// compares with) becomes the project baseline. For a project just imported: it has no baseline yet. Returns their names.
pub fn take_baselines(session: &mut Session) -> Result<Vec<String>> {
    use sam_domain::baselines::{Baseline, BaselineContent, BaselineKind, BaselineSlot};
    if !session.state().baselines.is_empty() { return Ok(Vec::new()) }
    let Some(source) = session.document().source_xer.clone() else { return Ok(Vec::new()) };
    let context = ImportContext::from_settings(&session.document().settings);
    let owner = session.document().input.project.id.clone();
    let mut next = session.state().clone();
    let mut names = Vec::new();
    for found in msp_xml::file_baselines(&source, &context)? {
        let document = if found.document.input.project.id == owner { found.document } else { crate::xer_import_actions::rename_document(&found.document, &owner)? };
        let mut planned = Session::new(document)?;
        planned.schedule()?;
        // The links of today do not always give the dates planned then: such a task is held at its planned start.
        let shown = shown_dates(&planned);
        let others = found.dates.other_starts(|id| shown.get(id).cloned());
        if !others.is_empty() {
            let mut document = planned.document().clone();
            for (id, start) in others {
                let Some(activity) = document.input.activities.iter_mut().find(|a| a.id == id) else { continue };
                let kind = if activity.activity_type == "finish_milestone" { "sam_mandatory_finish_v1" } else { "sam_mandatory_start_v1" };
                activity.constraints = vec![serde_json::json!({"kind": kind, "date": start})];
            }
            planned = Session::new(document)?;
            planned.schedule()?;
        }
        let capsule = Baseline::capture(&BaselineContent {
            kind: BaselineKind::Snapshot, name: found.name.clone(), source_revision: 1, document: planned.document().clone(),
            calculation: planned.state().calculation.clone(), leveled: None,
        })?;
        let id = capsule.id();
        if next.baselines.insert(id.clone(), capsule).is_some() { continue; }
        if names.is_empty() { next.baseline_assignments.insert(BaselineSlot::Project, id); }
        names.push(found.name);
    }
    if names.is_empty() { return Ok(names) }
    crate::baselines::validate_saved(&next)?;
    if crate::json(&next)?.len() as u64 > crate::MAX_FILE_BYTES {
        return Err("with them the project would be larger than SAM keeps".into());
    }
    session.state = next;
    Ok(names)
}

/// Whether the project was read from a file of Microsoft Project.
pub fn came_from_project(session: &Session) -> bool {
    session.document().source_xer.as_ref().is_some_and(|source| matches!(msp_xml::origin(source), Ok(Some(_))))
}

/// The first dates of a project just imported from Microsoft Project, which shows its dates the moment a file is open: SAM's own
/// Schedule, for a project that schedules automatically. Not a step to undo. A project SAM cannot calculate as it is stays without,
/// and says why when it is scheduled.
pub fn first_dates(session: &mut Session) {
    if came_from_project(session) && session.document().settings.automatic_scheduling && session.state().calculation.is_none() && session.schedule().is_ok() {
        session.undo.clear();
    }
}

/// Each activity's start and finish as SAM shows them: the actual dates where there are some, else the calculated early ones.
fn shown_dates(session: &Session) -> std::collections::BTreeMap<String, (String, String)> {
    let Some(calculated) = session.state().calculation.as_ref() else { return Default::default() };
    let actual: std::collections::BTreeMap<&str, _> = session.document().input.activities.iter().map(|a| (a.id.as_str(), (a.actual_start.as_deref(), a.actual_finish.as_deref()))).collect();
    calculated.activities.iter().filter_map(|a| {
        let id = a.key.activity.as_str();
        let (start, finish) = actual.get(id).copied().unwrap_or_default();
        let shown = |actual: Option<&str>, key: &str| actual.map(|t| t.replace('T', " ")).or_else(|| a.values.get(key).cloned()).filter(|t| !t.is_empty());
        Some((id.to_owned(), (shown(start, "early_start_date")?, shown(finish, "early_end_date")?)))
    }).collect()
}

/// Both CLI steps hash the whole typed result and its report before a workspace is opened for writing.
pub fn approval(preview: &msp_xml::MspPreview, session: &Session) -> Result<String> {
    let bytes = serde_json::to_vec(&("mspdi-import-v1", &preview.report, session.state()))
.map_err(|err| err.to_string())?;
    Ok(sam_domain::sha256(&bytes))
}

impl Session {
    /// Write the project for Microsoft Project to a new path: its own.mpp when the name ends so, else its XML. Refuses what the
    /// format cannot carry and writes nothing then.
    pub fn export_msp(&self, path: &Path) -> Result<msp_xml::MspExportReport> {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mpp")) { return self.export_mpp(path) }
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
        let (bytes, mut report) = self.msp_bytes(version)?;
        // A project that came from Microsoft Project goes back into its own file: what nobody changed is as it was there.
        let own = match self.document().source_xer.as_ref() {
            Some(source) if version != msp_xml::MspVersion::Xml2002_3 => msp_xml::file_to_merge(source)?,
            _ => None,
        };
        let Some(original) = own else { return Ok((bytes, report)) };
        let context = ImportContext::from_settings(&self.document().settings);
        let mut before = Session::new(msp_xml::preview(msp_xml::Format::Xml, original.clone(), context)?.document)?;
        take_baselines(&mut before).ok();
        let (unchanged, _) = before.msp_bytes(version)?;
        let merged = msp_xml::merged(&original, &unchanged, &bytes)?;
        // Microsoft Project would plan SAM's changes backwards from the finish again, to other dates than SAM's: SAM's own file then.
        if msp_xml::planned_from_finish(&original) && merged != msp_xml::merged(&original, &unchanged, &unchanged)? { return Ok((bytes, report)) }
        (report.sha256, report.bytes) = (sam_domain::sha256(&merged), merged.len());
        Ok((merged, report))
    }

    /// The project as an.mpp, Microsoft Project's own format, with the report of the XML it is made of. Nothing is written.
    pub fn export_mpp_bytes(&self) -> Result<(Vec<u8>, msp_xml::MspExportReport)> {
        let (xml, mut report) = self.export_msp_version_bytes(msp_xml::MspVersion::Xml2010)?;
        let bytes = msp_xml::mpp_of(&xml)?;
        (report.sha256, report.bytes) = (sam_domain::sha256(&bytes), bytes.len());
        Ok((bytes, report))
    }
    /// The project as an.mpp at a new path.
    pub fn export_mpp(&self, path: &Path) -> Result<msp_xml::MspExportReport> {
        let (bytes, report) = self.export_mpp_bytes()?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The file as SAM writes any project's.
    fn msp_bytes(&self, version: msp_xml::MspVersion) -> Result<(Vec<u8>, msp_xml::MspExportReport)> {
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
        let xer = self.msp_xer(&now, &currency)?;
        // XML imports already own the assignments Schedule uses. Rebuilding them from ordinary work
        // columns would discard details such as the primary resource on the next export.
        let typed = if msp_xml::is_xml_origin(self.document()) {
            msp_xml::assignment_records(&self.document().input)
        } else {
            self.typed_assignments_of(&xer)
        };
        let baseline = self.baseline_xer(&now, &currency);
        let all_resources = msp_xml::is_xml_origin(self.document());
        let export = sam_exchange::msp_compat::export_typed(&xer, &now, version, &typed, baseline.as_deref(), all_resources)?;
        Ok((export.bytes, export.report))
    }

    /// A project that came from a Microsoft Project or SDEF file as one made in SAM: the same activities, links, calendars and records,
    /// without the file. What SAM writes as an XER, and everything made from an XER, is written from this, so nothing it holds is left
    /// out. None for any other project.
    pub(crate) fn as_own(&self) -> Result<Option<Session>> {
        let Some(source) = self.document().source_xer.as_ref() else { return Ok(None) };
        if msp_xml::origin(source)?.is_none() { return Ok(None) }
        let mut doc = self.document().clone();
        (doc.source_xer, doc.original_source_xer, doc.assignment_pricing) = (None, None, None);
        doc.activity_source_codes.clear();
        doc.wbs_source_codes.clear();
        doc.source_project_ids.clear();
        doc.adopted_families.clear();
        doc.native_compat = Some(sam_domain::workspace::NativeCompat::Created);
        doc.settings.default_project.clone_from(&doc.input.project.id);
        // The price sheets and calendar rules as the file words them; the dated prices and days made of them stay.
        doc.resource_directory.iter_mut().for_each(|r| r.mspdi_rates = None);
        std::iter::once(&mut doc.input.calendar).chain(&mut doc.input.additional_calendars).for_each(|c| c.mspdi_exceptions.clear());
        plain_calendar_names(&mut doc);
        let mut own = Session::new(doc)?;
        own.currency_dictionary.clone_from(&self.currency_dictionary);
        if let Some(calc) = &self.state().calculation {
            if crate::current(self.document(), calc)? { own.schedule()?; }
        }
        Ok(Some(own))
    }

    /// The XER the Microsoft Project XML is written from, with the dates Schedule gave.
    fn msp_xer(&self, now: &str, currency: &str) -> Result<Vec<u8>> {
        let day = now.get(..10).unwrap_or(now);
        if let Some(own) = self.as_own()? {
            return own.msp_xer(now, currency);
        }
        if self.document().source_xer.is_some() {
            return self.xer_export_bytes(day, currency);
        }
        // A project made in SAM: its dates are in its calculation. One that was not scheduled since its last change is scheduled for the
        // file alone; one Schedule refuses goes out without dates, and Microsoft Project works them out.
        let fresh = match &self.state().calculation {
            Some(calc) => crate::current(self.document(), calc)?,
            None => false,
        };
        if fresh {
            return Ok(self.build_xer(day, currency, None, crate::xer_export::Mode::Calculated)?.bytes);
        }
        let mut trial = Session::new(self.document().clone())?;
        match trial.schedule() {
            Ok(_) => Ok(trial.build_xer(day, currency, None, crate::xer_export::Mode::Calculated)?.bytes),
            Err(_) => self.xer_export_bytes(day, currency),
        }
    }

    /// The project's own baseline (Project > Assign Baselines) as an XER; none without one, or when it cannot be written as one.
    fn baseline_xer(&self, now: &str, currency: &str) -> Option<Vec<u8>> {
        let id = self.state().baseline_assignments.get(&sam_domain::baselines::BaselineSlot::Project)?;
        let content = self.baseline(id).ok()?;
        let mut baseline = Session::new(content.document).ok()?;
        baseline.state.calculation = content.calculation;
        baseline.msp_xer(now, currency).ok()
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
            Some(self.xer_export_bytes(&day, &currency)?)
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
    // Prices with a date (Microsoft Project's rate tables come in so) and costs already paid say it when nothing above does.
    for r in &doc.resource_directory {
        r.dated_prices.iter().for_each(|d| add(&d.price_per_hour.currency));
    }
    for a in &doc.input.activities {
        for v in &a.resources {
            if let Some(m) = sam_domain::assignments::ResourceAssignment::read(v).ok().and_then(|r| r.actual_cost) {
                add(&m.currency);
            }
        }
    }
    // Nothing in it has a price: the file it came from still says its currency.
    found.into_iter().next().or_else(|| doc.source_xer.as_ref().and_then(msp_xml::source_currency)).unwrap_or_else(|| "USD".to_owned())
}

