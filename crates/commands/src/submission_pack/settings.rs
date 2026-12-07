//! What a project's pack holds, kept in `<workspace folder>\submissions\<file-safe project id>\pack-settings.json`
//! (version 1) beside the workspace and not in the project. Schedule Reports' "Add to Submission Pack" writes here too.
//! A file saved by a newer SAM is refused in plain words, never overwritten.
use crate::Result;
use crate::schedule_reports::{Options, ReportKind};
use crate::shared_records::{self as sr, Kind, RecordStore};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const SETTINGS_VERSION: u32 = 1;
pub const FOLDER: &str = "submissions";
pub const FILE: &str = "pack-settings.json";

fn yes() -> bool {
    true
}
fn version() -> u32 {
    SETTINGS_VERSION
}
fn newest_xer() -> String {
    sam_exchange::xer_version::DEFAULT.to_owned()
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
    #[serde(default = "newest_xer")]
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
    if kept.is_empty() { "_".into() } else { kept }
}

/// The folder every project's submissions are kept in, beside the workspace file.
pub fn folder(workspace: &Path) -> PathBuf {
    workspace.parent().map(Path::to_path_buf).unwrap_or_default().join(FOLDER)
}

/// One project's folder of submissions (its pack settings and one folder per recorded pack).
pub fn project_folder(workspace: &Path, project_id: &str) -> PathBuf {
    folder(workspace).join(file_safe(project_id))
}

pub fn path_for(workspace: &Path, project_id: &str) -> PathBuf {
    project_folder(workspace, project_id).join(FILE)
}

/// The project's pack settings; the defaults when it has none. A file from a newer SAM is refused.
pub fn load(workspace: &Path, project_id: &str) -> Result<PackSettings> {
    let path = path_for(workspace, project_id);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(PackSettings::default()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("{}: this is not a Submission Pack settings file ({e}).", path.display()))?;
    let found = value.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0);
    if found > u64::from(SETTINGS_VERSION) {
        return Err(format!(
            "{}: these pack settings were saved by a newer SAM Scheduler (version {found}); this one reads version {SETTINGS_VERSION}. Update SAM Scheduler to open them. The file was not changed.",
            path.display()
));
    }
    serde_json::from_value(value).map_err(|e| format!("{}: this is not a Submission Pack settings file ({e}).", path.display()))
}

/// Save the settings, replacing the file (written whole beside it and renamed into place). A file saved by a newer SAM
/// is refused, as `load` does.
pub fn save(workspace: &Path, project_id: &str, settings: &PackSettings) -> Result<()> {
    // Refuse to overwrite what this version cannot read.
    load(workspace, project_id)?;
    let path = path_for(workspace, project_id);
    let parent = path.parent().ok_or("The pack settings have no folder.")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let mut settings = settings.clone();
    settings.version = SETTINGS_VERSION;
    let bytes = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, &bytes).map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("{}: {e}", path.display())
    })
}

/// Schedule Reports' "Add to Submission Pack": the report goes into the project's chosen reports, replacing one of the
/// same kind, and Reports is switched on.
pub fn add_report(workspace: &Path, project_id: &str, options: &Options) -> Result<()> {
    let mut settings = load(workspace, project_id)?;
    match settings.report_options.iter_mut().find(|o| o.kind == options.kind) {
        Some(existing) => *existing = options.clone(),
        None => settings.report_options.push(options.clone()),
    }
    settings.reports = true;
    save(workspace, project_id, &settings)
}

// ---- The same settings through the records interface (a local workspace's file, or the shared server) ----

/// The settings and, on a shared project, the revision read (give it to `save_in` to refuse a stale save).
fn load_shared(records: &dyn sr::SharedRecords) -> Result<(PackSettings, Option<i64>)> {
    let Some(stored) = records.read(Kind::PackSettings, sr::SETTINGS_NAME)? else { return Ok((PackSettings::default(), None)) };
    let found = stored.body.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0);
    if found > u64::from(SETTINGS_VERSION) {
        return Err(format!(
            "The shared pack settings were saved by a newer SAM Scheduler (version {found}); this one reads version {SETTINGS_VERSION}. Update SAM Scheduler to open them. Nothing was changed."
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
    match store {
        RecordStore::Local(workspace) => load(workspace, project_id).map(|s| (s, None)),
        RecordStore::Shared(records) => load_shared(records.as_ref()),
    }
}

/// Save the settings through a store. `opened_revision` is the revision they were read at: when someone else saved
/// since, the save is refused in plain words and nothing is written; none replaces what is saved now.
pub fn save_in(store: &RecordStore, project_id: &str, settings: &PackSettings, opened_revision: Option<i64>) -> Result<()> {
    match store {
        RecordStore::Local(workspace) => save(workspace, project_id, settings),
        RecordStore::Shared(records) => {
            let (_, current) = load_shared(records.as_ref())?;
            let mut settings = settings.clone();
            settings.version = SETTINGS_VERSION;
            records.write(Kind::PackSettings, sr::SETTINGS_NAME, opened_revision.or(current), &sr::body_of(&settings)?, None).map(|_| ())
        }
    }
}

/// Schedule Reports' "Add to Submission Pack" through a store. One report added to the whole settings: when someone saved
/// the settings meanwhile, it reads them again and adds the report to those.
pub fn add_report_in(store: &RecordStore, project_id: &str, options: &Options) -> Result<()> {
    match store {
        RecordStore::Local(workspace) => add_report(workspace, project_id, options),
        RecordStore::Shared(records) => {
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
    }
}
