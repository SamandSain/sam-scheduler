//! What a project's pack holds, kept as the project's `pack-settings` record (version 1) in the workspace's own database,
//! or on the shared server, and not in the project. Schedule Reports' "Add to Submission Pack" writes here too. A record
//! saved by a newer SAM is refused in plain words, never overwritten.
use crate::Result;
use crate::schedule_reports::{Options, ReportKind};
use crate::shared_records::{self as sr, Kind, RecordStore};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SETTINGS_VERSION: u32 = 1;

fn yes() -> bool {
    true
}
fn version() -> u32 {
    SETTINGS_VERSION
}
fn newest_xer() -> String {
    sam_exchange::xer_version::DEFAULT.to_owned()
}
/// A saved version list entry; the default entry's name before 0.4.2 reads as its current name.
fn saved_xer_version<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    let text = <String as serde::Deserialize>::deserialize(d)?;
    Ok(sam_exchange::xer_version::canonical(&text).to_owned())
}
fn standard_reports() -> Vec<Options> {
    [ReportKind::Milestones, ReportKind::BaselineVariance, ReportKind::CriticalActivities].into_iter().map(Options::new).collect()
}

/// What goes into the pack. Everything is on except the Window Analysis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackSettings {
    #[serde(default = "version")]
    pub version: u32,
    /// The schedule file (XER) and the file version it is written in (one of `sam_exchange::xer_version::VERSIONS`).
    #[serde(default = "yes")]
    pub xer: bool,
    #[serde(default = "newest_xer", deserialize_with = "saved_xer_version")]
    pub xer_version: String,
    /// The Schedule Health report (PDF).
    #[serde(default = "yes")]
    pub health: bool,
    /// The changes since the compared-with submission (PDF and Excel).
    #[serde(default = "yes")]
    pub changes: bool,
    /// The layouts printed to PDF (the desktop prints them; the command line lists them as printed by the desktop).
    #[serde(default = "yes")]
    pub layouts: bool,
    /// r30: which saved layouts of the project are printed (by name, in the project's order). Empty means what a pack from
    /// 0.4.0 / 0.4.1 meant: the one layout the Activities view shows. A file without this field reads back as empty.
    #[serde(default)]
    pub layout_names: Vec<String>,
    /// The chosen reports, all in one PDF.
    #[serde(default = "yes")]
    pub reports: bool,
    #[serde(default = "standard_reports")]
    pub report_options: Vec<Options>,
    /// The narrative draft (Word) with the facts filled in.
    #[serde(default = "yes")]
    pub narrative: bool,
    /// A saved Window Analysis of this project, exported into the pack (off by default).
    #[serde(default)]
    pub window_analysis: bool,
    /// The saved analysis's name.
    #[serde(default)]
    pub window_analysis_file: Option<String>,
    /// Also one.zip holding the files and contents.txt.
    #[serde(default = "yes")]
    pub zip: bool,
}

impl Default for PackSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            xer: true,
            xer_version: newest_xer(),
            health: true,
            changes: true,
            layouts: true,
            layout_names: vec![],
            reports: true,
            report_options: standard_reports(),
            narrative: true,
            window_analysis: false,
            window_analysis_file: None,
            zip: true,
        }
    }
}

/// A name made safe for a file or folder name: letters, digits, spaces, dashes, underscores and dots stay, commas go,
/// anything else becomes an underscore.
pub fn file_safe(name: &str) -> String {
    let kept: String = name.chars().filter(|c| *c != ',').map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' }).collect();
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let kept = kept.trim_matches(|c| c == '.' || c == ' ').to_owned();
    if kept.is_empty() {
        "_".into()
    } else if sam_domain::safe_files::check_name(&kept).is_err() {
        // A name Windows reserves for a device (CON, NUL, COM1...) cannot be a file name: it gets an underscore in front.
        format!("_{kept}")
    } else {
        kept
    }
}

/// The project's pack settings in a local workspace; the defaults when it has none. A record from a newer SAM is refused.
pub fn load(workspace: &Path, project_id: &str) -> Result<PackSettings> {
    load_in(&RecordStore::local(workspace), project_id)
}

/// Save the settings in a local workspace, replacing what is saved. A record saved by a newer SAM is refused, as `load` does.
pub fn save(workspace: &Path, project_id: &str, settings: &PackSettings) -> Result<()> {
    save_in(&RecordStore::local(workspace), project_id, settings, None)
}

/// Schedule Reports' "Add to Submission Pack" in a local workspace: the report goes into the project's chosen reports,
/// replacing one of the same kind, and Reports is switched on.
pub fn add_report(workspace: &Path, project_id: &str, options: &Options) -> Result<()> {
    add_report_in(&RecordStore::local(workspace), project_id, options)
}

// ---- The settings through the records interface (the local workspace's database, or the shared server) ----

/// The settings and, on a shared project, the revision read (give it to `save_in` to refuse a stale save).
fn load_shared(records: &dyn sr::SharedRecords) -> Result<(PackSettings, Option<i64>)> {
    let Some(stored) = records.read(Kind::PackSettings, sr::SETTINGS_NAME)? else { return Ok((PackSettings::default(), None)) };
    let found = stored.body.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0);
    if found > u64::from(SETTINGS_VERSION) {
        return Err(format!(
            "The pack settings were saved by a newer SAM Scheduler (version {found}); this one reads version {SETTINGS_VERSION}. Update SAM Scheduler to open them. Nothing was changed."
));
    }
    Ok((sr::parse_body(Kind::PackSettings, &stored)?, Some(stored.revision)))
}

/// The project's pack settings through a store; the defaults when it has none.
pub fn load_in(store: &RecordStore, project_id: &str) -> Result<PackSettings> {
    load_with_revision_in(store, project_id).map(|(s, _)| s)
}

/// `load_in` and the shared revision read (none locally, and none when nothing is saved yet).
pub fn load_with_revision_in(store: &RecordStore, project_id: &str) -> Result<(PackSettings, Option<i64>)> {
    load_shared(store.records(project_id).as_ref())
}

/// Save the settings through a store. `opened_revision` is the revision they were read at: when someone else saved
/// since, the save is refused in plain words and nothing is written; none replaces what is saved now.
pub fn save_in(store: &RecordStore, project_id: &str, settings: &PackSettings, opened_revision: Option<i64>) -> Result<()> {
    let records = store.records(project_id);
    let (_, current) = load_shared(records.as_ref())?;
    let mut settings = settings.clone();
    settings.version = SETTINGS_VERSION;
    records.write(Kind::PackSettings, sr::SETTINGS_NAME, opened_revision.or(current), &sr::body_of(&settings)?, None).map(|_| ())
}

/// Schedule Reports' "Add to Submission Pack" through a store. One report added to the whole settings: when someone saved
/// the settings meanwhile, it reads them again and adds the report to those.
pub fn add_report_in(store: &RecordStore, project_id: &str, options: &Options) -> Result<()> {
    let records = store.records(project_id);
    let mut last = String::new();
    for _ in 0..3 {
        let (mut settings, revision) = load_shared(records.as_ref())?;
        match settings.report_options.iter_mut().find(|o| o.kind == options.kind) {
            Some(existing) => *existing = options.clone(),
            None => settings.report_options.push(options.clone()),
        }
        settings.reports = true;
        settings.version = SETTINGS_VERSION;
        match records.write(Kind::PackSettings, sr::SETTINGS_NAME, revision, &sr::body_of(&settings)?, None) {
            Ok(_) => return Ok(()),
            Err(e) if sr::is_stale(&e) => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}
