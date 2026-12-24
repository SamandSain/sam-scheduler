//! Stable raw snapshot capsules. Historical bytes never depend on today's serializer.
use crate::{
    sha256,
    workspace::{CalculatedSchedule, ProjectDocument, ProjectState},
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaselineSlot {
    Project,
    Primary,
    Secondary,
    Tertiary,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    #[default]
    ActivityId,
    Guid,
}

impl MatchMode {
    pub fn is_default(&self) -> bool { *self == Self::ActivityId }

    pub fn label(self) -> &'static str {
        match self { Self::ActivityId => "Activity ID", Self::Guid => "GUID" }
    }

    /// Read only this setting for a reviewed preference import.
    pub fn from_pm_ini(text: &str) -> Result<Option<Self>, String> {
        let mut setting = None;
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            if !key.trim().eq_ignore_ascii_case("MATCHBASETASKBYGUID") { continue; }
            let value = value.split([';', '#']).next().unwrap_or_default().trim().to_ascii_lowercase();
            let mode = match value.as_str() {
                "1" | "y" | "yes" | "true" => Self::Guid,
                "0" | "n" | "no" | "false" => Self::ActivityId,
                _ => return Err("Unrecognized MATCHBASETASKBYGUID setting.".into()),
            };
            if setting.replace(mode).is_some_and(|old| old != mode) {
                return Err("Conflicting MATCHBASETASKBYGUID settings.".into());
            }
        }
        Ok(setting)
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum BaselineKind {
    #[serde(rename = "sam_local_baseline_v1")]
    Snapshot,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaselineContent {
    pub kind: BaselineKind,
    pub name: String,
    pub source_revision: i64,
    pub document: ProjectDocument,
    pub calculation: Option<CalculatedSchedule>,
    /// Marks a snapshot taken of a project whose accepted leveling was run on the standard rules: the dates baselines are
    /// the leveled ones. `calculation` stays the Schedule's, which re-verifies as before;
    /// these dates are re-verified by running the same leveling again on the frozen document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leveled: Option<LeveledDates>,
}

/// The leveled dates a baseline holds (`BaselineContent::leveled`) and the request that produced them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeveledDates {
    /// The exact leveling request (the accepted scenario's), used to reproduce the dates from the frozen document.
    pub request_json: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_finish: Option<String>,
    pub activities: Vec<crate::ActivityResult>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Baseline {
    /// Exact UTF-8 JSON captured once. Hash/export these bytes, never typed reserialization.
    pub snapshot_json: String,
    /// Owner of the original capsule when a restored project inherits it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherited_from: Option<String>,
    /// Exchange provenance follows replacements of the same baseline. Capsule IDs still hash only the snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xml_source: Option<XmlSource>,
    /// Preserves the displayed SAM identifier when a capsule is replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_id: Option<String>,
    /// Project code of a retired source whose exact history backs this baseline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converted_from: Option<String>,
    /// The Project ID the snapshot was captured under, when the project the capsule belongs to (its owner, or
    /// Project ID). The snapshot's bytes keep the ID they were captured with, so the capsule ID never changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_as: Option<String>,
    /// The standard Baseline Type (Maintain Baselines; Admin > Admin Categories > Baseline Types; the standard PROJECT.base_type_id
    /// naming a BASETYPE row, XML BaselineProject BaselineTypeName), by its name. None is the standard <None>.
    /// Kept beside the capsule, so the capsule ID still hashes only the snapshot. Older files omit it; a SAM build
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_type: Option<String>,
    /// The standard Date Added (PROJECT.add_date of the baseline project, XML DateAdded): when the baseline was added,
    /// "YYYY-MM-DD HH:MM". None when not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_added: Option<String>,
    /// The standard Last Update Date (PROJECT.last_baseline_update_date, XML LastBaselineUpdateDate): when Update Baseline
    /// last changed it, "YYYY-MM-DD HH:MM". None until it is updated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_update: Option<String>,
    /// Set by a server on the copy it gives to somebody who does not see everything in the baseline: the snapshot had something
    /// taken out of it, so it no longer has the checksum the baseline is known by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<ShownBaseline>,
}

/// Which baseline a server's cut copy stands for, and the checksum of what the copy holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShownBaseline {
    pub id: String,
    pub sha256: String,
}

/// The standard Maintain Baselines details a baseline keeps beside its frozen snapshot: Baseline Type, Date Added and
/// Last Update Date.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaselineMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_added: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_update: Option<String>,
}

impl BaselineMeta {
    /// A Baseline Type is a non-empty Admin Categories name (at most 100 characters, no control characters); a date
    /// is "YYYY-MM-DD HH:MM".
    pub fn validate(&self) -> Result<(), String> {
        if let Some(name) = &self.baseline_type
            && (name.trim().is_empty() || name.trim() != name || name.chars().count() > 100 || name.chars().any(crate::safe_files::is_disguising))
        {
            return Err(format!("Baseline type {name:?} is not a valid Baseline Types name."));
        }
        for (label, date) in [("Date Added", &self.date_added), ("Last Update Date", &self.last_update)] {
            if let Some(date) = date
                && chrono::NaiveDateTime::parse_from_str(date, "%Y-%m-%d %H:%M").is_err()
            {
                return Err(format!("The baseline's {label} {date:?} is not a date and time (YYYY-MM-DD HH:MM)."));
            }
        }
        Ok(())
    }
}

/// A date or date-time ("2026-11-19 08:00", "2026-11-19T08:00:00", "2026-11-19") as SAM keeps it,
/// "YYYY-MM-DD HH:MM"; None for a blank or unreadable one.
pub fn compat_minute(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text.replace('T', " ");
    for format in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(at) = chrono::NaiveDateTime::parse_from_str(&text, format) {
            return Some(at.format("%Y-%m-%d %H:%M").to_string());
        }
    }
    chrono::NaiveDate::parse_from_str(&text, "%Y-%m-%d").ok().map(|day| format!("{} 00:00", day.format("%Y-%m-%d")))
}

/// The Baseline Types the project's baselines use (Admin Categories keeps a type in use from being removed).
pub fn types_in_use(state: &ProjectState) -> std::collections::BTreeSet<String> {
    state.baselines.values().filter_map(|b| b.baseline_type.clone()).collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct XmlSource {
    pub project_code: String,
    pub baseline_code: String,
    pub project_object_id: String,
    pub baseline_object_id: String,
}
#[derive(Deserialize)]
struct RawSnapshot {
    document: Box<RawValue>,
    calculation: Option<RawCalculationPins>,
}
#[derive(Deserialize)]
struct RawCalculationPins {
    input_sha256: String,
    settings_sha256: String,
}
#[derive(Deserialize)]
struct RawDocument {
    input: Box<RawValue>,
    settings: Box<RawValue>,
    resource_directory: Option<Box<RawValue>>,
}
impl Baseline {
    /// A label can remain readable even when newer snapshot contents cannot be decoded.
    pub fn raw_name(&self) -> Option<String> {
        let v: serde_json::Value = crate::strict_json::parse(self.snapshot_json.as_bytes()).ok()?;
        v["name"].as_str().map(str::to_owned)
    }
    pub fn capture(content: &BaselineContent) -> Result<Self, String> {
        Ok(Self {
            snapshot_json: serde_json::to_string(content).map_err(|e| e.to_string())?,
            inherited_from: None,
            xml_source: None,
            display_id: None,
            converted_from: None,
            captured_as: None,
            baseline_type: None,
            date_added: None,
            last_update: None,
            shown: None,
        })
    }
    /// The details kept beside the snapshot.
    pub fn meta(&self) -> BaselineMeta {
        BaselineMeta { baseline_type: self.baseline_type.clone(), date_added: self.date_added.clone(), last_update: self.last_update.clone() }
    }
    /// This capsule with `meta`'s details.
    pub fn with_meta(mut self, meta: BaselineMeta) -> Self {
        self.baseline_type = meta.baseline_type;
        self.date_added = meta.date_added;
        self.last_update = meta.last_update;
        self
    }
    pub fn display_id(&self, capsule_id: &str) -> String {
        self.display_id.clone().or_else(|| {
            self.xml_source.as_ref().map(|source| source.baseline_code.clone())
        }).unwrap_or_else(|| format!("SAM-{capsule_id}"))
    }
    pub fn id(&self) -> String {
        self.shown.as_ref().map_or_else(|| sha256(self.snapshot_json.as_bytes()), |shown| shown.id.clone())
    }
    /// Check v1 provenance using frozen input/settings text, never today's document types.
    pub fn verify(&self, id: &str, owner: &str) -> Result<(), String> {
        if self.id() != id || self.shown.as_ref().is_some_and(|shown| shown.sha256 != sha256(self.snapshot_json.as_bytes())) {
            return Err(format!("Baseline {id}: stored-byte checksum mismatch"));
        }
        let v: serde_json::Value = crate::strict_json::parse(self.snapshot_json.as_bytes())?;
        if v["kind"] != "sam_local_baseline_v1" {
            return Err(format!("Baseline {id}: unsupported snapshot version"));
        }
        let name = v["name"]
.as_str()
.ok_or_else(|| format!("Baseline {id}: missing name"))?;
        if name.trim().is_empty() || name.len() > 256 || name.chars().any(crate::safe_files::is_disguising) {
            return Err(format!("Baseline {id}: invalid name"));
        }
        if v["source_revision"].as_i64().is_none_or(|n| n < 1) {
            return Err(format!("Baseline {id}: invalid source revision"));
        }
        // The project the capsule belongs to (its own owner, or the project it was restored from), and the ID that
        // project had when the snapshot was captured: `captured_as` when its Project ID changed since.
        let attributed = self.inherited_from.as_deref().unwrap_or(owner);
        let source_owner = self.captured_as.as_deref().unwrap_or(attributed);
        let document_owner = v["document"]["input"]["project"]["id"].as_str();
        if attributed.is_empty() || source_owner.is_empty() || (document_owner != Some(source_owner)
            && !self.converted_from.as_deref().is_some_and(|source| document_owner == Some(source))) {
            return Err(format!("Baseline {id}: project owner mismatch"));
        }
        let raw: RawSnapshot =
            serde_json::from_str(&self.snapshot_json).map_err(|e| format!("Baseline {id}: {e}"))?;
        if let Some(calc) = raw.calculation {
            let doc: RawDocument =
                serde_json::from_str(raw.document.get()).map_err(|e| e.to_string())?;
            let input = format!(
                "[{},{}]",
                doc.input.get(),
                doc.resource_directory.as_ref().map_or("[]", |v| v.get())
);
            if calc.input_sha256 != sha256(input.as_bytes())
                || calc.settings_sha256 != sha256(doc.settings.get().as_bytes())
            {
                return Err(format!(
                    "Baseline {id}: frozen calculation provenance mismatch"
));
            }
        }
        Ok(())
    }
    /// Failure affects this snapshot only; raw export remains available.
    pub fn read(&self, id: &str, owner: &str) -> Result<BaselineContent, String> {
        self.verify(id, owner)?;
        crate::strict_json::parse(self.snapshot_json.as_bytes())
.map_err(|e| format!("Baseline {id}: unreadable by this build: {e}"))
    }
}
/// Whole-project references only. Bad/older capsules are retained as export-only.
pub fn validate(state: &ProjectState) -> Result<(), String> {
    for id in state.baseline_assignments.values() {
        if !state.baselines.contains_key(id) {
            return Err("Baseline assignment references a missing snapshot".into());
        }
    }
    for baseline in state.baselines.values() {
        baseline.meta().validate()?;
    }
    Ok(())
}

/// Admission is stricter than opening retained history. Unknown capsules may be
/// kept/exported in an existing project, but must not enter a new project whose
/// baseline read scope this build cannot determine.
pub fn require_readable_admission(state: &ProjectState) -> Result<(), String> {
    for (id, capsule) in &state.baselines {
        capsule.read(id, &state.document.input.project.id)
.map_err(|e| format!("New project admission requires readable baseline capsules: {e}"))?;
    }
    Ok(())
}
