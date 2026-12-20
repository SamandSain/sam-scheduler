//! SAM's own PLF layout file (INTERFACE-013, bundle IF-H-LAYOUT-SCOPES-1). One format, owned here, that
//! carries named layouts between SAM installations (standalone SQLite and the shared server alike): the
//! shared-layout scopes export to it and import from it, and the Visualizer builds on it.
//!
//! This is SAM's specification. It is NOT the standard binary `.plf`: The standard file was never captured, so no byte
//! of it is read or written here and no parity is claimed. A file is UTF-8 JSON:
//! `{"format":"sam-plf","version":1,"layouts":[{"view":"activities","name":"...","layout":{...}}]}`.
//! A layout inside is the same `ActivityLayout` the project stores, so it is checked by the same validator.
use crate::layouts::ActivityLayout;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

pub const PLF_FORMAT: &str = "sam-plf";
/// The newest (and only) version this SAM reads and writes.
pub const PLF_VERSION: u32 = 1;
/// At most this many layouts in one file, and per scope on the server.
pub const MAX_LAYOUTS: usize = 100;
pub const MAX_NAME_BYTES: usize = 256;
/// A PLF file is small (one layout is a few kilobytes); this bounds what a reader will parse.
pub const MAX_PLF_BYTES: usize = 4 << 20;

/// The views a layout can belong to. The Gantt chart's bars and timescale and the Activity Network's box
/// fields are saved inside the Activities layout, so they travel with it; SAM has no other view with
/// saved settings, and a file naming one is refused in plain words rather than half read.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum LayoutView {
    Activities,
}

impl LayoutView {
    pub const ALL: [LayoutView; 1] = [LayoutView::Activities];
    pub fn id(self) -> &'static str {
        match self {
            LayoutView::Activities => "activities",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            LayoutView::Activities => "Activities (with its Gantt chart and Activity Network settings)",
        }
    }
    pub fn parse(text: &str) -> Option<LayoutView> {
        Self::ALL.into_iter().find(|v| v.id() == text)
    }
}

/// A layout name: 1 to 256 bytes, no control characters, no leading or trailing space.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME_BYTES {
        return Err(format!("A layout name is 1 to {MAX_NAME_BYTES} bytes."));
    }
    if name.trim() != name || name.chars().any(crate::safe_files::is_disguising) {
        return Err("A layout name has no control characters, no hidden text-direction characters and no space at either end.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PlfLayout {
    pub view: LayoutView,
    pub name: String,
    pub layout: ActivityLayout,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PlfFile {
    pub format: String,
    pub version: u32,
    pub layouts: Vec<PlfLayout>,
}

impl PlfFile {
    /// A file of these layouts, in view and name order so the same layouts always give the same bytes.
    pub fn new(mut layouts: Vec<PlfLayout>) -> Result<Self, String> {
        layouts.sort_by(|a, b| (a.view, a.name.as_bytes()).cmp(&(b.view, b.name.as_bytes())));
        let file = Self { format: PLF_FORMAT.into(), version: PLF_VERSION, layouts };
        file.validate()?;
        Ok(file)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.format != PLF_FORMAT {
            return Err(format!("This is not a SAM layout file (its format is \"{}\", not \"{PLF_FORMAT}\").", self.format));
        }
        if self.version != PLF_VERSION {
            return Err(format!("This layout file is version {}; this SAM Scheduler reads version {PLF_VERSION}.", self.version));
        }
        if self.layouts.is_empty() {
            return Err("The layout file holds no layouts.".into());
        }
        if self.layouts.len() > MAX_LAYOUTS {
            return Err(format!("A layout file holds at most {MAX_LAYOUTS} layouts; this one holds {}.", self.layouts.len()));
        }
        let mut seen = BTreeSet::new();
        for entry in &self.layouts {
            check_name(&entry.name).map_err(|e| format!("Layout \"{}\": {e}", entry.name))?;
            if !seen.insert((entry.view, entry.name.clone())) {
                return Err(format!("The layout file names \"{}\" twice for the {} view.", entry.name, entry.view.id()));
            }
            entry.layout.validate().map_err(|e| format!("Layout \"{}\": {e}", entry.name))?;
        }
        Ok(())
    }

    /// The file's bytes: UTF-8 JSON, indented, ending in a newline.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Read a file, giving plain refusals for what is not a SAM layout file, a newer version, a view this
    /// SAM has no layout for, and any layout the validator refuses. Nothing is partly read.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_PLF_BYTES {
            return Err(format!("A layout file is at most {} MiB.", MAX_PLF_BYTES >> 20));
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "A layout file is UTF-8 text.".to_string())?;
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
.map_err(|e| format!("This is not a SAM layout file: {e}."))?;
        let object = value.as_object().ok_or("This is not a SAM layout file: it is not a JSON object.")?;
        match object.get("format").and_then(Value::as_str) {
            Some(PLF_FORMAT) => {}
            Some(other) => return Err(format!("This is not a SAM layout file (its format is \"{other}\", not \"{PLF_FORMAT}\").")),
            None => return Err("This is not a SAM layout file: it names no format.".into()),
        }
        match object.get("version").and_then(Value::as_u64) {
            Some(v) if v == u64::from(PLF_VERSION) => {}
            Some(v) => return Err(format!("This layout file is version {v}; this SAM Scheduler reads version {PLF_VERSION}.")),
            None => return Err("This layout file names no version.".into()),
        }
        if let Some(Value::Array(entries)) = object.get("layouts") {
            for entry in entries {
                if let Some(view) = entry.get("view").and_then(Value::as_str) {
                    if LayoutView::parse(view).is_none() {
                        return Err(format!("This layout file holds a layout for the \"{view}\" view; SAM saves layouts only for the Activities view."));
                    }
                }
            }
        }
        let file: PlfFile = serde_json::from_value(value).map_err(|e| format!("This layout file cannot be read: {e}."))?;
        file.validate()?;
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> ActivityLayout {
        serde_json::from_value(serde_json::json!({
            "version": 2, "columns": ["id", "name"], "grouping": "none", "filter": ""
        }))
.expect("a plain layout")
    }
    fn entry(name: &str) -> PlfLayout {
        PlfLayout { view: LayoutView::Activities, name: name.into(), layout: layout() }
    }

    #[test]
    fn a_file_round_trips_and_is_ordered() {
        let file = PlfFile::new(vec![entry("b"), entry("a")]).expect("valid");
        assert_eq!(file.layouts[0].name, "a");
        let bytes = file.to_bytes().expect("written");
        assert_eq!(PlfFile::from_bytes(&bytes).expect("read back"), file);
        assert_eq!(PlfFile::new(vec![entry("a"), entry("b")]).unwrap().to_bytes().unwrap(), bytes);
    }

    #[test]
    fn plain_refusals_for_what_is_not_a_plf() {
        for (text, needle) in [
            ("[]", "not a JSON object"),
            ("{\"version\":1,\"layouts\":[]}", "names no format"),
            ("{\"format\":\"compat\",\"version\":1,\"layouts\":[]}", "not a SAM layout file"),
            ("{\"format\":\"sam-plf\",\"version\":2,\"layouts\":[]}", "version 2"),
            ("{\"format\":\"sam-plf\",\"version\":1,\"layouts\":[]}", "no layouts"),
            ("{\"format\":\"sam-plf\",\"version\":1,\"layouts\":[{\"view\":\"resource_usage\",\"name\":\"x\",\"layout\":{}}]}", "resource_usage"),
        ] {
            let error = PlfFile::from_bytes(text.as_bytes()).expect_err(text);
            assert!(error.contains(needle), "{text}: {error}");
        }
        assert!(PlfFile::from_bytes(&[0xff, 0xfe]).is_err());
    }

    #[test]
    fn names_duplicates_and_limits_are_refused() {
        assert!(PlfFile::new(vec![entry("a"), entry("a")]).unwrap_err().contains("twice"));
        assert!(PlfFile::new(vec![entry("")]).is_err());
        assert!(PlfFile::new(vec![entry(" a")]).is_err());
        assert!(PlfFile::new(vec![entry(&"x".repeat(MAX_NAME_BYTES + 1))]).is_err());
        let many: Vec<PlfLayout> = (0..=MAX_LAYOUTS).map(|i| entry(&format!("n{i}"))).collect();
        assert!(PlfFile::new(many).is_err());
    }

    #[test]
    fn an_invalid_layout_inside_is_refused_and_unknown_keys_too() {
        let text = "{\"format\":\"sam-plf\",\"version\":1,\"layouts\":[{\"view\":\"activities\",\"name\":\"x\",\"layout\":{\"version\":2,\"columns\":[\"nope\"],\"grouping\":\"none\",\"filter\":\"\"}}]}";
        assert!(PlfFile::from_bytes(text.as_bytes()).is_err());
        let text = "{\"format\":\"sam-plf\",\"version\":1,\"extra\":1,\"layouts\":[]}";
        assert!(PlfFile::from_bytes(text.as_bytes()).is_err());
    }
}
