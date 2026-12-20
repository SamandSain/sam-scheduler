//! Per-project Check Schedule parameters. Duration text includes its unit.
use serde::{Deserialize, Serialize};

/// Saved calculation value. Bits 1 and 2 mark a driven start and a driving finish.
pub const DRIVING_ENDPOINTS: &str = "sam_driving_endpoints_v1";
pub const START_DRIVEN: u8 = 1;
pub const FINISH_DRIVES: u8 = 2;

pub const DANGLING_NAMES: [&str; 2] = ["Dangling Start", "Dangling Finish"];
pub const DANGLING_IDS: [&str; 2] = ["dangling_start", "dangling_finish"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DanglingSettings {
    pub enabled: [bool; 2],
    pub targets: [String; 2],
}
impl Default for DanglingSettings {
    fn default() -> Self {
        Self { enabled: [false; 2], targets: ["5".into(), "5".into()] }
    }
}

pub const NAMES: [&str; 14] = [
    "Logic",
    "Negative Lags",
    "Lags",
    "Long Lags",
    "Relationship Types",
    "Hard Constraints",
    "Soft Constraints",
    "Large Float",
    "Negative Float",
    "Large Durations",
    "Invalid Progress Dates",
    "Resource / Cost",
    "Late Activities",
    "BEI",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub enabled: [bool; 14],
    pub targets: [String; 14],
    pub long_lag: String,
    pub large_float: String,
    pub large_duration: String,
    pub report_path: String,
    pub overwrite: bool,
    /// Older saved settings expressed BEI as a percentage.
    #[serde(default)]
    pub bei_ratio: bool,
    #[serde(default, skip_serializing_if = "dangling_default")]
    pub dangling: DanglingSettings,
}
fn dangling_default(settings: &DanglingSettings) -> bool {
    settings == &DanglingSettings::default()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: [true; 14],
            // the database Check Schedule defaults:
            targets: [
                "5", "1", "5", "5", "90", "1", "5", "1", "1", "5", "1", "1", "5", "0.95",
            ]
.map(str::to_owned),
            long_lag: "352 h".into(),
            large_float: "352 h".into(),
            large_duration: "352 h".into(),
            report_path: default_report_path(),
            overwrite: true,
            bei_ratio: true,
            dangling: DanglingSettings::default(),
        }
    }
}

/// The user's Documents folder as the Windows shell has it, including a redirected folder (Shell Folders\Personal);
/// elsewhere, or when the shell does not say, the home folder's Documents. Looked up once per run. r18: the one source
/// for every default path SAM suggests (the Schedule log, Check Schedule and Project Checker reports had two different
/// Documents folders on a PC whose Documents is redirected).
pub fn documents_folder() -> Option<std::path::PathBuf> {
    static FOLDER: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    FOLDER
.get_or_init(|| {
            // No console window flashes up for the lookup (CREATE_NO_WINDOW).
            #[cfg(windows)]
            let documents = std::os::windows::process::CommandExt::creation_flags(&mut std::process::Command::new("reg"), 0x0800_0000)
.args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
                    "/v",
                    "Personal",
                ])
.output()
.ok()
.filter(|output| output.status.success())
.and_then(|output| String::from_utf8(output.stdout).ok())
.and_then(|output| {
                    output.lines().find_map(|line| {
                        let (name, value) = line.trim().split_once("REG_SZ")?;
                        (name.trim() == "Personal").then(|| std::path::PathBuf::from(value.trim()))
                    })
                })
.or_else(|| {
                    std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Documents"))
                });
            // The browser has no home folder or environment: the same "none" the lookup gives when the shell says nothing.
            #[cfg(target_arch = "wasm32")]
            let documents: Option<std::path::PathBuf> = None;
            #[cfg(all(not(windows), not(target_arch = "wasm32")))]
            let documents = std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join("Documents"));
            documents
        })
.clone()
}

/// Check Schedule's default report file: ScheduleCheckReport.html in the user's Documents folder.
fn default_report_path() -> String {
    documents_folder()
.unwrap_or_default()
.join("ScheduleCheckReport.html")
.to_string_lossy()
.into_owned()
}

impl Settings {
    pub fn normalize_bei(&mut self) -> Result<(), String> {
        if !self.bei_ratio {
            if !self.targets[13].is_empty() {
                let percent: f64 = self.targets[13]
.parse()
.map_err(|_| "Invalid saved BEI target")?;
                if !percent.is_finite() {
                    return Err("Invalid saved BEI target".into());
                }
                self.targets[13] = (percent / 100.0).to_string();
            }
            self.bei_ratio = true;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_form_and_decided_thresholds() {
        let settings = Settings::default();
        assert_eq!(settings.enabled, [true; 14]);
        assert!(settings.overwrite);
        assert_eq!(
            std::path::Path::new(&settings.report_path)
.file_name()
.unwrap(),
            "ScheduleCheckReport.html"
);
        assert_eq!(settings.report_path, default_report_path());
        assert_eq!(
            settings.targets,
            [
                "5", "1", "5", "5", "90", "1", "5", "1", "1", "5", "1", "1", "5", "0.95"
            ]
);
        assert_eq!(
            (
                &*settings.long_lag,
                &*settings.large_float,
                &*settings.large_duration
),
            ("352 h", "352 h", "352 h")
);
        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
        let mut legacy = serde_json::to_value(&settings).unwrap();
        legacy.as_object_mut().unwrap().remove("bei_ratio");
        legacy["targets"][13] = "25".into();
        legacy["enabled"] = serde_json::json!(vec![false; 14]);
        legacy["report_path"] = "old-report.txt".into();
        legacy["overwrite"] = false.into();
        let mut legacy: Settings = serde_json::from_value(legacy).unwrap();
        legacy.normalize_bei().unwrap();
        assert_eq!(legacy.targets[13], "0.25");
        assert_eq!(legacy.enabled, [false; 14]);
        assert_eq!(legacy.report_path, "old-report.txt");
        assert!(!legacy.overwrite);
    }
}
