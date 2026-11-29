//! Visualizer templates saved apart from the Activities layout (INTERFACE-022, part 2): a template
//! is a named set of Visualizer settings in a `.json` file of its own. Saving never overwrites a
//! file; loading checks the file and returns the settings for the caller to put in a layout draft.
use sam_domain::layouts::{VisualizerSettings, VisualizerTemplate};

/// Write a new template file. An existing file is never overwritten.
pub fn save(path: &str, name: &str, settings: &VisualizerSettings) -> Result<String, String> {
    use std::io::Write as _;
    let path = path.trim();
    if !std::path::Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        return Err("Choose a .json path for the Visualizer template.".into());
    }
    let json = VisualizerTemplate::new(name, settings.clone())?.to_json()?;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("Cannot create {path}: {e}"))?;
    file.write_all(json.as_bytes()).map_err(|e| format!("Cannot write {path}: {e}"))?;
    Ok(format!("Saved Visualizer template \"{}\" to {path}.", name.trim()))
}
/// Read and check a template file.
pub fn load(path: &str) -> Result<VisualizerTemplate, String> {
    let path = path.trim();
    let metadata = std::fs::metadata(path).map_err(|e| format!("Cannot read {path}: {e}"))?;
    if metadata.len() > sam_domain::plf::MAX_PLF_BYTES as u64 {
        return Err("The Visualizer template is too large.".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("Cannot read {path}: {e}"))?;
    VisualizerTemplate::from_json(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::layouts::{DateBand, VisualizerCurtain, VisualizerLaneBy, VisualizerSort};

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sam-viz-template-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }
    #[test]
    fn a_saved_template_loads_back_and_is_never_overwritten() {
        let path = scratch("a.json");
        let _ = std::fs::remove_file(&path);
        let settings = VisualizerSettings {
            lane_by: VisualizerLaneBy::Kind, sort: VisualizerSort::Finish, critical_only: true,
            curtains: vec![VisualizerCurtain {
                dates: DateBand { from: "2026-11-23".into(), to: None },
                visible: false, ..Default::default()
            }],
..Default::default()
        };
        let p = path.display().to_string();
        assert!(save(&p, "Kinds", &settings).unwrap().contains("Kinds"));
        let t = load(&p).unwrap();
        assert_eq!((t.name.as_str(), t.settings), ("Kinds", settings.clone()));
        assert!(save(&p, "Kinds", &settings).unwrap_err().contains("Cannot create"));
        let _ = std::fs::remove_file(&path);
    }
    #[test]
    fn a_wrong_extension_a_missing_name_and_a_foreign_file_are_refused() {
        let s = VisualizerSettings::default();
        assert!(save(&scratch("b.txt").display().to_string(), "T", &s).unwrap_err().contains(".json"));
        assert!(save(&scratch("c.json").display().to_string(), " ", &s).is_err());
        let foreign = scratch("d.json");
        std::fs::write(&foreign, r#"{"format":"x","name":"T"}"#).unwrap();
        assert!(load(&foreign.display().to_string()).is_err());
        assert!(load(&scratch("missing.json").display().to_string()).unwrap_err().contains("Cannot read"));
        let _ = std::fs::remove_file(&foreign);
    }
}
