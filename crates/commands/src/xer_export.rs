//! Review the exact file, state and destination before publishing a new XER.
use crate::{Result, Session, current, json};
use sam_domain::sha256;
use sam_exchange::project_export::{Export, ExportReport};
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Calculated,
    Inputs,
}

/// The day an export carries when nobody names another.
pub fn today() -> String { chrono::Local::now().format("%Y-%m-%d").to_string() }

#[derive(Debug, Serialize)]
pub struct Preview {
    pub approval_sha256: String,
    pub revision: i64,
    pub report: ExportReport,
}

impl Session {
    pub fn preview_xer_export(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
) -> Result<Preview> {
        self.stage_xer_export(path, date, currency, obs, mode)
.map(|(preview, _)| preview)
    }

    /// The release the project came from: the ERMHDR stamp of its retained XER, or the schema namespace of its retained
    /// XML. `None` for a project made in SAM.
    pub fn source_release(&self) -> Option<sam_domain::compat_version::Release> {
        // A run told to behave as one release (`sam_domain::compat_version::set_release_override`, `SAM_COMPAT_RELEASE`) does.
        if let Some(release) = sam_domain::compat_version::release_override() {
            return Some(release);
        }
        // The release the project's file or database named when it was opened (`ScheduleSettings::compat_release`).
        if let Some(release) = self.document().settings.release() {
            return Some(release);
        }
        let source = self.document().source_xer.as_ref()?;
        let head = &source.bytes[..source.bytes.len().min(4096)];
        let text = String::from_utf8_lossy(head);
        if let Some(rest) = text.trim_start_matches('\u{feff}').strip_prefix("ERMHDR\t") {
            return sam_domain::compat_version::Release::parse(rest.split(['\t', '\r', '\n']).next().unwrap_or(""));
        }
        let at = text.find(sam_exchange::xml_namespace::SEGMENT)? + sam_exchange::xml_namespace::SEGMENT.len();
        sam_domain::compat_version::Release::parse(text[at..].split('/').next()?)
    }

    /// The export file version offered first: the version the project came from (the standard list entry for it), "25.12 or
    /// later" for a project made in SAM.
    pub fn default_xer_version(&self) -> &'static str {
        sam_exchange::xer_version::default_for(self.source_release())
    }

    /// Like `preview_xer_export`, for one of the standard XER file versions (`sam_exchange::xer_version::VERSIONS`).
    pub fn preview_xer_export_version(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        version: &str,
) -> Result<Preview> {
        self.stage_xer_export_version(path, date, currency, obs, mode, version)
.map(|(preview, _)| preview)
    }

    /// `preview_xer_export_version` for a session opened with `open_unverified`: `ready` is called once
    /// the Preview is built, and the Preview is returned only when it says `true`; `None` means the caller opens the
    /// project again with `open` and starts over. An error from `ready` comes before any error of the Preview, as
    /// it would from `open`.
    #[allow(clippy::too_many_arguments)]
    pub fn preview_xer_export_version_after(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        version: &str,
        ready: impl FnOnce() -> Result<bool>,
) -> Result<Option<Preview>> {
        let staged = self.stage_xer_export_version(path, date, currency, obs, mode, version);
        if !ready()? {
            return Ok(None);
        }
        staged.map(|(preview, _)| Some(preview))
    }

    /// `commit_xer_export_version` for a session opened with `open_unverified`: nothing is written until `ready`
    /// says `true`; `None` means nothing was written and the caller opens the project again with `open`.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_xer_export_version_after(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        version: &str,
        approved: &str,
        ready: impl FnOnce() -> Result<bool>,
) -> Result<Option<ExportReport>> {
        let Some((report, bytes)) = self.commit_xer_export_version_after_bytes(path, date, currency, obs, mode, version, approved, ready)? else {
            return Ok(None);
        };
        publish(path, &bytes)?;
        Ok(Some(report))
    }

    /// `commit_xer_export_version_after` up to the publish: the approved file's bytes with its report, and nothing
    /// written (the browser downloads the bytes). `None` when `ready` says the caller must open the project again.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_xer_export_version_after_bytes(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        version: &str,
        approved: &str,
        ready: impl FnOnce() -> Result<bool>,
) -> Result<Option<(ExportReport, Vec<u8>)>> {
        let staged = self.stage_xer_export_version(path, date, currency, obs, mode, version);
        if !ready()? {
            return Ok(None);
        }
        let (preview, bytes) = staged?;
        if preview.approval_sha256 != approved {
            return Err(
                "The export preview changed. Review it again before saving the XER. Nothing was saved.".into(),
);
        }
        Ok(Some((preview.report, bytes)))
    }

    /// Like `commit_xer_export`, for one of the standard XER file versions.
    pub fn commit_xer_export_version(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        version: &str,
        approved: &str,
) -> Result<ExportReport> {
        let (report, bytes) = self.commit_xer_export_version_bytes(path, date, currency, obs, mode, version, approved)?;
        publish(path, &bytes)?;
        Ok(report)
    }

    /// `commit_xer_export_version` up to the publish: the approved file's bytes with its report, and nothing
    /// written (the browser downloads the bytes). The preview must be the one approved.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_xer_export_version_bytes(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        version: &str,
        approved: &str,
) -> Result<(ExportReport, Vec<u8>)> {
        let (preview, bytes) = self.stage_xer_export_version(path, date, currency, obs, mode, version)?;
        if preview.approval_sha256 != approved {
            return Err(
                "The export preview changed. Review it again before saving the XER. Nothing was saved.".into(),
);
        }
        Ok((preview.report, bytes))
    }

    pub fn commit_xer_export(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        approved: &str,
) -> Result<ExportReport> {
        let (preview, bytes) = self.stage_xer_export(path, date, currency, obs, mode)?;
        if preview.approval_sha256 != approved {
            return Err(
                "The export preview changed. Review it again before saving the XER. Nothing was saved.".into(),
);
        }
        publish(path, &bytes)?;
        Ok(preview.report)
    }

    pub(crate) fn stage_xer_export(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
) -> Result<(Preview, Vec<u8>)> {
        self.stage_xer_export_version(path, date, currency, obs, mode, self.default_xer_version())
    }

    pub(crate) fn stage_xer_export_version(
        &self,
        path: &Path,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        version: &str,
) -> Result<(Preview, Vec<u8>)> {
        let version = sam_exchange::xer_version::canonical(version);
        if !sam_exchange::xer_version::is_known(version) {
            return Err(format!(
                "XER version {version} is not one of the supported export versions ({}).",
                sam_exchange::xer_version::accepted_words()
));
        }
        require_new_destination(path)?;
        crate::validate(self.document())?;
        let (export, _) = self.staged_export(date, currency, obs, mode, version)?;
        let state = self.state();
        let state_digest = sha256(&json(state)?);
        let approval_sha256 = export_approval(path, self.revision(), &state_digest, mode, date, currency, version, &export.report)?;
        Ok((
            Preview {
                approval_sha256,
                revision: self.revision(),
                report: export.report,
            },
            export.bytes,
))
    }

    /// The file and report of an export before it is tied to a destination: what `stage_xer_export_version` builds, and
    /// whether the file was converted to another version or header (which uses the export date), in which case it
    /// cannot be kept as a base.
    pub(crate) fn staged_export(
        &self,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
        version: &str,
) -> Result<(Export, bool)> {
        let version = sam_exchange::xer_version::canonical(version);
        // An imported project ignores the export date and currency (its file keeps its own dates and currency), so
        // they were never checked; every project now checks them, and an imported one says they are not used. Calls
        // that pass neither (the base-version probe) are not choices a person made.
        let imported_choices = self.document().source_xer.is_some() && !(date.is_empty() && currency.is_empty());
        if imported_choices {
            sam_exchange::project_export::require_export_choices(date, currency)?;
        }
        let mut export = self.build_xer(date, currency, obs, mode)?;
        let state = self.state();
        if mode == Mode::Calculated && self.compat_leveled_calculation()?.is_some() {
            export.report.warnings.push("accepted_leveling: the calculated XER holds the accepted Level Resources dates of a leveled project; the retained source file is unchanged.".into());
        } else if state.accepted_leveling.is_some() {
            export.report.warnings.push("accepted_leveling: saved Level dates, allocations and placement order are omitted. Calculated XER dates are from Schedule.".into());
        }
        for (field, present) in [
            ("performance_inputs", state.performance_inputs.is_some()),
            ("check_schedule", state.check_schedule.is_some()),
            ("activity_layouts", !state.activity_layouts.is_empty()),
            ("leveling_options", state.leveling_options.is_some()),
            ("summaries", !state.summaries.is_empty()),
            ("reflections", !state.reflections.is_empty()),
        ] {
            if present {
                export.report.warnings.push(format!(
                    "{field}: workspace data has no reviewed XER write mapping"
));
            }
        }
        if mode == Mode::Inputs && self.document().source_xer.is_some() {
            export.report.warnings.push("Input-only export retains imported date and float cells when present. Schedule again to calculate these editions.".into());
        }
        // The retained file may itself be in an older layout (15.2 and older): the current layout is then put back.
        let from_older = String::from_utf8_lossy(&export.bytes[..export.bytes.len().min(48)])
.split(char::from(9))
.nth(1)
.is_some_and(sam_exchange::xer_version::writes_role_limits);
        let mut converted = false;
        if version != sam_exchange::xer_version::DEFAULT || from_older {
            converted = true;
            // The standard older file versions: the file is converted before it is hashed, so the approval covers it.
            export.bytes = sam_exchange::xer_version::convert_bytes(&export.bytes, version, date)?;
            export.report.sha256 = sha256(&export.bytes);
            export.report.bytes = export.bytes.len();
            export.report.target_version = version.to_owned();
            export.report.warnings.push(sam_exchange::xer_version::ROLE_RATE_NOTICE.to_owned());
            export.report.warnings.push(format!(
                "File version {version}: this version's ERMHDR is written and, from 15.2 down, one role rate per role with the dated rates in ROLELIMIT."
));
        }
        // A run behaving as an older the standard behaviour (set_release_override, SAM_COMPAT_RELEASE) writes a header that release accepts: The 22.12 release refuses
        // an XER whose header is newer than itself.
        if let Some(limit) = sam_domain::compat_version::release_override()
            && let Some(bytes) = sam_exchange::xer_version::limit_header(&export.bytes, limit)
        {
            converted = true;
            export.bytes = bytes;
            export.report.sha256 = sha256(&export.bytes);
            export.report.bytes = export.bytes.len();
            export.report.warnings.push(format!("File header: version {} (a newer header is refused by release {}).", limit.label(), limit.label()));
        }
        // Last, so a stored base (built without choices) gets the same warning in the same place (export_from_base).
        if imported_choices {
            export.report.warnings.push(imported_choices_warning(date, currency));
        }
        Ok((export, converted))
    }

    /// The project's calculation with the accepted Level Resources scenario applied: an imported
    /// project whose accepted scenario was leveled on the standard rules from the current document and calculation.
    pub(crate) fn compat_leveled_calculation(&self) -> Result<Option<sam_domain::workspace::CalculatedSchedule>> {
        let state = self.state();
        let (Some(accepted), Some(calc)) = (&state.accepted_leveling, &state.calculation) else { return Ok(None) };
        let Some(schedule) = &accepted.proposal.report.compat_schedule else { return Ok(None) };
        if self.document().source_xer.is_none()
            || accepted.proposal.report.document_sha256 != sha256(&json(self.document())?)
            || !current(self.document(), calc)?
        {
            return Ok(None);
        }
        let mut leveled = calc.clone();
        leveled.activities.clone_from(&schedule.activities);
        leveled.project_finish_v1.clone_from(&schedule.scheduled_finish);
        leveled.leveled_v1 = true;
        Ok(Some(leveled))
    }

    pub(crate) fn build_xer(
        &self,
        date: &str,
        currency: &str,
        obs: Option<&sam_domain::obs::Directory>,
        mode: Mode,
) -> Result<Export> {
        sam_exchange::trace_phase("build_xer start");
        if let Some(own) = self.as_own()? {
            // Its file is no XER, so the XER is written new and needs a date and a currency, which nobody is asked for where a project
            // came in from a file (File > Export, Send Project, Save to SAM Cloud): today's, and the one the project has its prices in.
            let (today, own_currency) = (chrono::Local::now().format("%Y-%m-%d").to_string(), self.project_currency());
            let or = |given: &str, own: &str| if given.trim().is_empty() { own.to_owned() } else { given.to_owned() };
            return own.build_xer(&or(date, &today), &or(currency, &own_currency), obs, mode);
        }
        crate::resource_copy::install_baseline_typer();
        let doc = self.document();
        let calculation = if mode == Mode::Calculated {
            let calc = self
.state()
.calculation
.as_ref()
.ok_or("Schedule this project before exporting calculated XER dates.")?;
            // A session opened with the check still owed has it run beside this build, and nothing is output before it passes: it includes this same test.
            if !self.calculation_check_deferred && !current(doc, calc)? {
                return Err(
                    "Calculation is stale. Schedule again before exporting calculated XER dates."
.into(),
);
            }
            sam_exchange::trace_phase("build_xer current done");
            Some(calc)
        } else {
            None
        };
        if doc.source_xer.is_some() {
            // The standard behaviour writes its database's currencies after Schedule: the workspace's saved dictionary is the database here (a
            // new workspace holds the standard 17; an older one with the built-in dictionary adds none; xerformat3).
            let database = self.currency_dictionary.as_ref().map(crate::workspace_currencies).filter(|c| !c.is_empty()).map(|currencies| {
                sam_exchange::project_import::GlobalData { currencies, ..Default::default() }
            });
            let _database = database.as_ref().map(sam_exchange::project_import::enter_global_data);
            // An imported project leveled on the standard rules exports its leveled schedule, as the standard behaviour does after Level.
            let mut export = if let (Some(_), Some(leveled)) = (calculation, self.compat_leveled_calculation()?) {
                // Run9 (misc9, od-lv-rc): Level with Recalculate assignment costs after leveling re-prices the assignments, as the command does.
                let recalc = self.state().accepted_leveling.as_ref()
.and_then(|a| crate::leveling::parse_request(a.proposal.request_json.as_bytes()).ok())
.is_some_and(|r| r.recalculate_assignment_costs);
                if recalc {
                    let mut priced = doc.clone();
                    let held = priced.assignment_pricing.clone().unwrap_or_default();
                    priced.assignment_pricing = Some(sam_domain::workspace::AssignmentPricing { on_schedule: true, rates_written: true, frozen: std::collections::BTreeMap::new(), ..held });
                    sam_exchange::source_schedule::export_with_obs(&priced, Some(&leveled), obs)?
                } else {
                    sam_exchange::source_schedule::export_with_obs(doc, Some(&leveled), obs)?
                }
            } else {
                sam_exchange::source_schedule::export_with_obs(doc, calculation, obs)?
            };
            if !self.state().summaries.is_empty() {
                export.bytes = stamp_summarized(&export.bytes, &doc.input.project.id, &doc.input.project.data_date);
            }
            // Run9 (misc9): a Data Date moved from the file's own, or a Summarize, leaves the 25.12 release's database in the state its export shows
            // with RSRCROLE's name columns and the project Activity Code type's WBS filled (od-s-dd, od-aa x3, od-up x2, od-sm).
            let source = doc.original_source_xer.as_ref().or(doc.source_xer.as_ref());
            let moved = source.and_then(|s| first_row_cell(&s.bytes, "PROJECT", "last_recalc_date"))
.is_some_and(|was| !was.is_empty() && was.get(..16) != doc.input.project.data_date.get(..16));
            if moved || !self.state().summaries.is_empty() {
                export.bytes = stamp_moved_state(&export.bytes);
            }
            // The stamps change the bytes: the report (and so the approval) must describe the file written.
            export.report.sha256 = sha256(&export.bytes);
            export.report.bytes = export.bytes.len();
            return Ok(export);
        }
        // Amounts in the dictionary's other currencies are restated in its base as expected.
        let mut native = match &self.currency_dictionary {
            Some(dictionary) if dictionary.base == currency => sam_exchange::currency_convert::restate_in_base(doc, dictionary)?,
            _ => doc.clone(),
        };
        let mut omitted = Vec::new();
        if !native.global_changes.is_empty() {
            omitted.push(
                "global_changes: global change definitions and undo history have no XER mapping."
.into(),
);
            native.global_changes.clear();
        }
        native.activity_details.retain(|row| {
            let kind = row["kind"].as_str().unwrap_or("unrecognized record");
            // Work products and their links are written to DOCUMENT and TASKDOC (project_export::document_tables).
            if matches!(kind, "sam_weighted_step_v1" | "sam_work_product_v1" | "sam_work_product_link_v1") {
                return true;
            }
            omitted.push(format!("activity_details.{kind}: no XER mapping."));
            false
        });
        native.finance.retain(|row| {
            let kind = row["kind"].as_str().unwrap_or("unrecognized record");
            if matches!(
                kind,
                "sam_financial_calendar_v1"
                    | "sam_financial_period_v1"
                    | "sam_period_performance_v1"
                    | "sam_budget_log_v1"
                    | "sam_spending_plan_v1"
                    | "sam_benefit_plan_v1"
                    | "sam_wbs_ev_technique_v1"
) {
                return true;
            }
            omitted.push(format!("finance.{kind}: no reviewed XER mapping."));
            false
        });
        if obs.is_none() && !sam_domain::obs::used_by(doc).is_empty() {
            omitted.push("project_record.responsible_managers: enterprise OBS was unavailable for XER export.".into());
        }
        if sam_domain::project_record::effective(doc)
.defaults
.duration_hours
            != sam_domain::project_record::DEFAULT_DURATION_HOURS
        {
            omitted.push("project_record.defaults.duration_hours: no documented XER project activity duration default.".into());
        }
        omitted.sort();
        omitted.dedup();
        if let Some(calc) = calculation {
            // A project scheduled with others (a group, linked or not) exports alone as the standard behaviour exports any one project:
            // its own activities' dates from the group calculation and the Scheduled Finish the group set
            //.
            for (id, value) in &self.state().activity_planned_finishes {
                native
.activity_planned_finishes
.entry(id.clone())
.or_insert_with(|| value.clone());
            }
            let mut export = sam_exchange::risk_xer::export_calculated_with_risks_and_obs(
                &native, date, currency, obs, calc,
)?;
            export.report.warnings.extend(omitted);
            return Ok(export);
        }
        let mut export =
            sam_exchange::risk_xer::export_with_risks_and_obs(&native, date, currency, obs)?;
        export.report.warnings.extend(omitted);
        Ok(export)
    }
}

pub(crate) fn require_new_destination(path: &Path) -> Result<()> {
    if path.file_name().is_none() {
        return Err("Choose a new XER filename.".into());
    }
    sam_domain::safe_files::check_output_path(path)?;
    // The browser has no file system to look in: the file downloads under the name given, so nothing can be there.
    #[cfg(target_arch = "wasm32")]
    {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        match fs::symlink_metadata(path) {
            Ok(_) => Err(format!(
                "{} already exists. Choose a new filename.",
                path.display()
)),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                // The Preview refuses a folder that is not there, as the save would.
                match path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
                    Some(folder) if !folder.is_dir() => Err(sam_domain::file_messages::cannot_create(path, &error)),
                    _ => Ok(()),
                }
            }
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }
}

/// Stage and sync behind a new name in the same directory. A hard link publishes
/// the complete file atomically while refusing an existing destination.
pub(crate) fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    sam_domain::safe_files::check_output_path(path)?;
    let parent = path.parent().ok_or("Choose an XER destination")?;
    // The leftovers of a killed write into this folder are cleaned first, as every other writer does.
    sam_domain::safe_files::remove_stale_leftovers(parent);
    let (staged, mut file) = loop {
        let staged = parent.join(format!(
            ".sam-xer-{}-{}.partial",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
));
        match OpenOptions::new()
.write(true)
.create_new(true)
.open(&staged)
        {
            Ok(file) => break (staged, file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            // A folder that does not exist says so (the shared words for an output file), not "choose a new filename".
            Err(error) => return Err(sam_domain::file_messages::cannot_create(path, &error)),
        }
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let published = written.and_then(|()| fs::hard_link(&staged, path));
    let _ = fs::remove_file(staged);
    published.map_err(|error| {
        format!(
            "{}: {error}. Choose a new filename in a folder that supports atomic export.",
            path.display()
)
    })
}

/// The warning an imported project's export carries when a date and currency were chosen: its file keeps its own.
pub(crate) fn imported_choices_warning(date: &str, currency: &str) -> String {
    format!(
        "Export date and currency: this project was imported from a file, so the file keeps its own dates and currency; the date {date} and currency {currency} you chose are not used."
)
}

/// The approval digest of an export: the same for a file just built and for one served from a stored base.
#[allow(clippy::too_many_arguments)]
pub(crate) fn export_approval(
    path: &Path, revision: i64, state_digest: &str, mode: Mode, date: &str, currency: &str, version: &str, report: &ExportReport,
) -> Result<String> {
    let version = sam_exchange::xer_version::canonical(version);
    if version == sam_exchange::xer_version::DEFAULT {
        Ok(sha256(&json(&("sam-xer-export-v1", path, revision, state_digest, mode, date, currency, report))?))
    } else {
        Ok(sha256(&json(&("sam-xer-export-v1", path, revision, state_digest, mode, date, currency, version, report))?))
    }
}

/// The SHA-256 of the OBS directory an export reads (part of a stored base's stamp).
pub fn export_obs_digest(obs: Option<&sam_domain::obs::Directory>) -> String {
    sha256(&json(&obs).unwrap_or_default())
}

/// The largest retained file a base is kept for.
const BASE_SOURCE_LIMIT: usize = 96 << 20;

impl Session {
    /// The base to store with a Schedule save of this session's state: the calculated export of an imported
    /// project in the default file version, or None when this export cannot be kept (see DESIGN-export-base.md).
    #[cfg(feature = "local-store")]
    pub fn new_export_base(&self, obs: Option<&sam_domain::obs::Directory>) -> Option<sam_storage::export_base::NewExportBase> {
        let doc = self.document();
        let source = doc.source_xer.as_ref()?;
        if source.bytes.len() > BASE_SOURCE_LIMIT || self.state().calculation.is_none() || sam_domain::compat_version::release_override().is_some() {
            return None;
        }
        crate::validate(doc).ok()?;
        let version = self.default_xer_version();
        let (export, converted) = self.staged_export("", "", obs, Mode::Calculated, version).ok()?;
        if converted {
            return None;
        }
        Some(sam_storage::export_base::NewExportBase {
            mode: "calculated".into(),
            version: version.to_owned(),
            obs_sha256: export_obs_digest(obs),
            engine_sha256: sam_engine::source_hash(),
            state_digest: sha256(&json(self.state()).ok()?),
            report: serde_json::to_string(&export.report).ok()?,
            bytes: export.bytes,
        })
    }
}

/// An export served from a stored base: the Preview and the file, when the base was made for this mode, version, OBS
/// directory and engine (the caller has already matched it to the project's head); None when it does not apply.
#[allow(clippy::too_many_arguments)]
#[cfg(feature = "local-store")]
pub fn export_from_base(
    base: sam_storage::export_base::StoredExportBase, path: &Path, date: &str, currency: &str, mode: Mode, version: Option<&str>,
    obs: Option<&sam_domain::obs::Directory>,
) -> Result<Option<(Preview, Vec<u8>)>> {
    if mode != Mode::Calculated || base.mode != "calculated" || version.is_some_and(|v| sam_exchange::xer_version::canonical(v) != sam_exchange::xer_version::canonical(&base.version))
        || base.engine_sha256 != sam_engine::source_hash() || base.obs_sha256 != export_obs_digest(obs)
        || sam_domain::compat_version::release_override().is_some()
    {
        return Ok(None);
    }
    if !sam_exchange::xer_version::is_known(&base.version) {
        return Ok(None);
    }
    require_new_destination(path)?;
    // The same date and currency checks and warning as a build from the project (staged_export): a base is always an
    // imported project's, and its report was made without the choices, so preview and commit agree on one report.
    let choices = !(date.is_empty() && currency.is_empty());
    if choices {
        sam_exchange::project_export::require_export_choices(date, currency)?;
    }
    let mut report = ExportReport::from_json(&base.report).map_err(|_| "The stored export report could not be read.".to_owned())?;
    if choices {
        report.warnings.push(imported_choices_warning(date, currency));
    }
    let approval_sha256 = export_approval(path, base.revision, &base.state_digest, mode, date, currency, &base.version, &report)?;
    Ok(Some((Preview { approval_sha256, revision: base.revision, report }, base.bytes)))
}

/// Writes an approved export file (a new file; an existing one is refused), as the commit of an export does.
pub fn publish_export(path: &Path, bytes: &[u8]) -> Result<()> {
    publish(path, bytes)
}

/// The marker file of a base build in flight for a project: written with the head revision before the build
/// starts, touched every half second while it runs, removed when it ends. An export that finds no base waits for it
/// instead of building the same file a second time.
pub fn base_marker_path(workspace: &Path, project: &str) -> std::path::PathBuf {
    let tag = &sha256(project.as_bytes())[..16];
    let mut name = workspace.as_os_str().to_owned();
    name.push(format!(".base-{tag}.building"));
    std::path::PathBuf::from(name)
}

/// Records that the base of `revision` is about to be built (before the builder starts, so there is no gap).
pub fn mark_base_pending(workspace: &Path, project: &str, revision: i64) -> Option<fs::File> {
    let path = base_marker_path(workspace, project);
    let mut marker = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).ok()?;
    if marker.try_lock().is_ok() {
        marker.set_len(0).ok()?;
        marker.write_all(revision.to_string().as_bytes()).ok()?;
        marker.unlock().ok()?;
    }
    marker.try_lock_shared().ok()?;
    Some(marker)
}

/// How long a marker may go untouched before its builder is taken as gone.
const MARKER_FRESH: std::time::Duration = std::time::Duration::from_secs(5);
/// The longest an export waits for a build in flight (a rebuild would not take longer than the build it waits for).
const MARKER_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// True when a base build of exactly `revision` is in flight for this project (its marker is fresh).
pub fn base_build_in_flight(workspace: &Path, project: &str, revision: i64) -> bool {
    let path = base_marker_path(workspace, project);
    let Ok(text) = fs::read_to_string(&path) else { return false };
    if text.trim() != revision.to_string() {
        return false;
    }
    fs::metadata(&path).and_then(|m| m.modified()).ok()
.and_then(|at| sam_domain::clock::system_time_now().duration_since(at).ok())
.is_some_and(|age| age < MARKER_FRESH)
}

/// Waits while a base build of `revision` is in flight; true when one was waited for (the caller then looks for the base
/// again). Returns at once when there is none.
pub fn wait_for_base_build(workspace: &Path, project: &str, revision: i64) -> bool {
    let start = sam_domain::clock::Instant::now();
    let mut waited = false;
    while base_build_in_flight(workspace, project, revision) && start.elapsed() < MARKER_WAIT {
        waited = true;
        // The browser cannot sleep (and holds no export build of its own): look again at once.
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::sleep(std::time::Duration::from_millis(40));
        #[cfg(target_arch = "wasm32")]
        break;
    }
    waited
}

/// Keeps a build's marker fresh while it lives and removes it at the end.
struct MarkerGuard {
    path: std::path::PathBuf,
    held: Option<fs::File>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl MarkerGuard {
    fn start(workspace: &Path, project: &str, revision: i64) -> Self {
        let path = base_marker_path(workspace, project);
        let held = mark_base_pending(workspace, project, revision);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (beat, flag) = (path.clone(), stop.clone());
        let _ = std::thread::Builder::new().name("export-base-heartbeat".into()).spawn(move || {
            while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok(file) = fs::OpenOptions::new().write(true).open(&beat) {
                    let _ = file.set_modified(std::time::SystemTime::now());
                }
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
        });
        Self { path, held, stop }
    }
}

impl Drop for MarkerGuard {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        drop(self.held.take());
        if let Ok(marker) = OpenOptions::new().read(true).write(true).open(&self.path)
            && marker.try_lock().is_ok()
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Builds the calculated XER of a project's head and stores it as the head's export base. The workspace is
/// opened here (trying again for a few seconds while another process closes it); the base is stored only if the head is
/// still what it was read as, so a save in between leaves nothing. Ok(false) when nothing was stored.
#[cfg(feature = "local-store")]
pub fn build_export_base(workspace: &Path, project: &str) -> Result<bool> {
    let mut attempt = 0;
    let mut store = loop {
        match sam_storage::Workspace::open(workspace) {
            Ok(store) => break store,
            Err(_) if attempt < 20 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            Err(e) => return Err(e),
        }
    };
    let (revision, head) = store.head_stamp(project)?;
    let _marker = MarkerGuard::start(workspace, project, revision);
    let session = Session::open(&store, project)?;
    let obs = store.obs()?;
    match session.new_export_base(Some(&obs)) {
        Some(base) => store.store_export_base_for_head(project, revision, &head, base),
        None => Ok(false),
    }
}

/// The wire form of a stored export base for the shared server: an 8-byte big-endian length of the metadata
/// JSON, the metadata, then the file bytes. The metadata carries the SHA-256 of the bytes, checked on decode.
#[cfg(feature = "local-store")]
pub fn encode_base_wire(base: &sam_storage::export_base::StoredExportBase) -> Result<Vec<u8>> {
    let meta = json(&serde_json::json!({
        "revision": base.revision, "mode": base.mode, "version": base.version, "obs_sha256": base.obs_sha256,
        "engine_sha256": base.engine_sha256, "state_digest": base.state_digest, "report": base.report,
        "bytes_sha256": sha256(&base.bytes),
    }))?;
    let mut out = Vec::with_capacity(8 + meta.len() + base.bytes.len());
    out.extend_from_slice(&(meta.len() as u64).to_be_bytes());
    out.extend_from_slice(&meta);
    out.extend_from_slice(&base.bytes);
    Ok(out)
}

/// Reads `encode_base_wire` back; an altered or short body is refused.
#[cfg(feature = "local-store")]
pub fn decode_base_wire(body: &[u8]) -> Result<sam_storage::export_base::StoredExportBase> {
    let bad = || "The server's stored export could not be read.".to_owned();
    let length: [u8; 8] = body.get(..8).and_then(|b| b.try_into().ok()).ok_or_else(bad)?;
    let length = usize::try_from(u64::from_be_bytes(length)).map_err(|_| bad())?;
    let meta = body.get(8..8usize.checked_add(length).ok_or_else(bad)?).ok_or_else(bad)?;
    let bytes = body[8 + length..].to_vec();
    let value: serde_json::Value = serde_json::from_slice(meta).map_err(|_| bad())?;
    let text = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_owned).ok_or_else(bad);
    if text("bytes_sha256")? != sha256(&bytes) {
        return Err(bad());
    }
    Ok(sam_storage::export_base::StoredExportBase {
        revision: value.get("revision").and_then(|v| v.as_i64()).ok_or_else(bad)?,
        mode: text("mode")?, version: text("version")?, obs_sha256: text("obs_sha256")?, engine_sha256: text("engine_sha256")?,
        state_digest: text("state_digest")?, report: text("report")?, bytes,
    })
}

#[cfg(feature = "local-store")]
pub use sam_storage::export_base::{NewExportBase, StoredExportBase};

impl Session {
    /// The base to keep for a shared project's saved head: `new_export_base` without an OBS directory (the
    /// shared export uses none), only for a project whose read scope names no other project and whose source is not a
    /// XML file (that export is refused).
#[cfg(feature = "local-store")]
    pub fn new_shared_export_base(&self) -> Option<NewExportBase> {
        if !crate::lan::project_read_scope(self.state()).ok()?.is_empty() {
            return None;
        }
        if self.document().source_xer.as_ref().is_some_and(|source| sam_exchange::xml_import::refuse_xer_export(source).is_err()) {
            return None;
        }
        self.new_export_base(None)
    }
}

/// Opdiff r8: Tools > Summarize stamps the project row with last_tasksum_date and sum_refresh_date, sets
/// sumtask_loaded and trsrcsum_loaded N, and sets PROJWBS.sum_data_flag Y on every WBS node (od-sm: root and the three below it, where
/// od-sched has N on all four; run9 correction of the first reading, root only). SAM's
/// Summarize stores its summary beside the document, so the retained-source export carries the same marks for a project that holds one.
/// The stamp is the project's Data Date (the summary's own as-of date): The standard behaviour writes the wall-clock time of the run, which no export of the
/// same state could repeat (the export Preview / Commit hash needs identical bytes), and a comparison with the standard behaviour ignores the value.
/// Only columns the file's layout carries are written (a missing column is not added).
pub(crate) fn stamp_summarized(bytes: &[u8], project_id: &str, stamp: &str) -> Vec<u8> {
    let text: String = bytes.iter().map(|&b| b as char).collect(); // latin-1: one byte, one char, written back unchanged
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (mut table, mut fields): (String, Vec<String>) = (String::new(), Vec::new());
    let mut out: Vec<String> = Vec::new();
    // The project row's proj_id (the XER names the project by its short name in proj_short_name; one project per export here).
    let _ = project_id;
    for line in text.split(newline) {
        if let Some(rest) = line.strip_prefix("%T\t") {
            table = rest.trim_end().to_owned();
            fields.clear();
        } else if let Some(rest) = line.strip_prefix("%F\t") {
            fields = rest.split('\t').map(|f| f.trim_end().to_owned()).collect();
        } else if let Some(rest) = line.strip_prefix("%R\t") {
            let mut cells: Vec<String> = rest.split('\t').map(str::to_owned).collect();
            let at = |name: &str| fields.iter().position(|f| f == name);
            let mut changed = false;
            let mut put = |cells: &mut Vec<String>, name: &str, value: &str| {
                if let Some(i) = at(name) {
                    if i < cells.len() && cells[i] != value {
                        cells[i] = value.to_owned();
                        changed = true;
                    }
                }
            };
            if table == "PROJECT" {
                put(&mut cells, "last_tasksum_date", stamp);
                put(&mut cells, "sum_refresh_date", stamp);
                put(&mut cells, "sumtask_loaded", "N");
                put(&mut cells, "trsrcsum_loaded", "N");
            } else if table == "PROJWBS" {
                put(&mut cells, "sum_data_flag", "Y");
            }
            if changed {
                out.push(format!("%R\t{}", cells.join("\t")));
                continue;
            }
        }
        out.push(line.to_owned());
    }
    out.join(newline).chars().map(|c| c as u32 as u8).collect()
}

/// The first row's cell of a table of an XER file's bytes (latin-1), or None when the table or column is absent.
fn first_row_cell(bytes: &[u8], table: &str, column: &str) -> Option<String> {
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let (mut current, mut at) = (String::new(), None);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("%T\t") {
            current = rest.trim_end().to_owned();
        } else if let Some(rest) = line.strip_prefix("%F\t") {
            if current == table {
                at = rest.split('\t').position(|f| f.trim_end() == column);
            }
        } else if let Some(rest) = line.strip_prefix("%R\t")
            && current == table
        {
            return rest.split('\t').nth(at?).map(|v| v.trim_end().to_owned());
        }
    }
    None
}

/// Run9: the exported RSRCROLE rows carry
/// role_short_name, role_name, rsrc_short_name, rsrc_name, rsrc_type and rsrc_role_id (the resource's primary role), where the plain
/// export leaves them blank, and the project-scope ACTVTYPE row names the project's root WBS in wbs_id (3680 beside project 368).
/// Only blank cells are filled, only columns the layout carries.
pub(crate) fn stamp_moved_state(bytes: &[u8]) -> Vec<u8> {
    use std::collections::BTreeMap;
    type Row = BTreeMap<String, String>;
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut tables: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    let (mut table, mut fields): (String, Vec<String>) = (String::new(), Vec::new());
    for line in text.split(newline) {
        if let Some(rest) = line.strip_prefix("%T\t") {
            table = rest.trim_end().to_owned();
            fields.clear();
        } else if let Some(rest) = line.strip_prefix("%F\t") {
            fields = rest.split('\t').map(|f| f.trim_end().to_owned()).collect();
        } else if let Some(rest) = line.strip_prefix("%R\t")
            && matches!(table.as_str(), "RSRC" | "ROLES" | "PROJWBS")
        {
            let row: Row = fields.iter().cloned().zip(rest.split('\t').map(|v| v.trim_end().to_owned())).collect();
            tables.entry(table.clone()).or_default().push(row);
        }
    }
    let find = |name: &str, key: &str, id: &str| -> Option<Row> { tables.get(name)?.iter().find(|r| r.get(key).is_some_and(|v| v == id)).cloned() };
    let root_of = |proj: &str| -> Option<String> {
        tables
.get("PROJWBS")?
.iter()
.find(|r| r.get("proj_id").is_some_and(|v| v == proj) && r.get("parent_wbs_id").is_none_or(|v| v.is_empty()))
.and_then(|r| r.get("wbs_id").cloned())
    };
    let value = |row: &Row, name: &str| row.get(name).cloned().unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for line in text.split(newline) {
        if let Some(rest) = line.strip_prefix("%T\t") {
            table = rest.trim_end().to_owned();
            fields.clear();
        } else if let Some(rest) = line.strip_prefix("%F\t") {
            fields = rest.split('\t').map(|f| f.trim_end().to_owned()).collect();
        } else if let Some(rest) = line.strip_prefix("%R\t")
            && matches!(table.as_str(), "RSRCROLE" | "ACTVTYPE")
        {
            let mut cells: Vec<String> = rest.split('\t').map(str::to_owned).collect();
            let cell = |cells: &[String], name: &str| -> String {
                fields.iter().position(|f| f == name).and_then(|i| cells.get(i)).map(|v| v.trim_end().to_owned()).unwrap_or_default()
            };
            let fill = |cells: &mut Vec<String>, name: &str, new: &str| -> bool {
                match fields.iter().position(|f| f == name) {
                    Some(i) if i < cells.len() && cells[i].is_empty() && !new.is_empty() => {
                        cells[i] = new.to_owned();
                        true
                    }
                    _ => false,
                }
            };
            let mut changed = false;
            if table == "RSRCROLE" {
                let resource = find("RSRC", "rsrc_id", &cell(&cells, "rsrc_id"));
                let role = find("ROLES", "role_id", &cell(&cells, "role_id"));
                if let Some(resource) = resource {
                    for (name, source) in [("rsrc_short_name", "rsrc_short_name"), ("rsrc_name", "rsrc_name"), ("rsrc_type", "rsrc_type"), ("rsrc_role_id", "role_id")] {
                        changed |= fill(&mut cells, name, &value(&resource, source));
                    }
                }
                if let Some(role) = role {
                    for name in ["role_short_name", "role_name"] {
                        changed |= fill(&mut cells, name, &value(&role, name));
                    }
                }
            } else if cell(&cells, "actv_code_type_scope") == "AS_Project"
                && let Some(root) = root_of(&cell(&cells, "proj_id"))
            {
                changed |= fill(&mut cells, "wbs_id", &root);
            }
            if changed {
                out.push(format!("%R\t{}", cells.join("\t")));
                continue;
            }
        }
        out.push(line.to_owned());
    }
    out.join(newline).chars().map(|c| c as u32 as u8).collect()
}
