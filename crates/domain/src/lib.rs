//! Scheduling inputs and evidence contracts. No UI, storage or clock state.
pub mod clock;
pub mod problem_report;
pub mod discussions;
pub mod file_messages;
pub mod safe_files;
pub mod text_input;
pub mod compat_version;
pub mod persian;
pub mod activity_details;
pub mod admin_preferences;
pub mod user_preferences;
pub mod mail_settings;
pub mod issue_notify;
pub mod categories;
pub mod capacity;
pub mod assignment_codes;
pub mod assignments;
pub mod duration_types;
pub mod primary_resource;
pub mod material_resources;
pub mod resource_details;
pub mod activity_steps;
pub mod activity_codes;
pub mod structure_codes;
pub mod subject_udf;
pub mod activity_udf;
pub mod udf;
pub mod activity_notebook;
pub mod rich_text;
pub mod baselines;
pub mod calendars;
pub mod check_schedule;
pub mod conflicts;
pub mod cost_accounts;
pub mod costs;
pub mod cpp;
pub mod currencies;
pub mod dated_costs;
pub mod mspdi;
pub mod cost_recalc;
pub mod earned_value;
pub mod eps;
/// Project portfolios (STRUCTURE-002).
pub mod portfolios;
/// Enterprise > Stored Images.
pub mod stored_images;
pub mod global_layouts;
pub mod global_dictionaries;
/// Enterprise > External Applications.
pub mod external_applications;
/// Organizational Breakdown Structure (STRUCTURE-004).
pub mod obs;
/// Global security profiles and user OBS assignments (ADMINISTRATION-001, -002).
pub mod global_security;
pub mod timesheets;
/// The standard layout text and its built-in Activities layouts (INTERFACE-013).
pub mod compat_layout;
/// layout text for the Projects, WBS and Assignments windows and their built-in layouts.
pub mod compat_table_layout;
/// The standard print and page settings inside its layout text.
pub mod compat_page_setup;
pub mod expense_categories;
pub mod expenses;
pub mod leveling;
pub mod live;
pub mod sharing;
pub mod planned_value;
pub mod project_issues;
pub mod risk;
pub mod resource_deadline;
pub mod resource_preview;
pub mod resource_usage;
pub mod shifts;
pub mod resource_distribution;
pub mod usage_grid;
pub mod usage_profile;
pub mod wbs;
pub mod wbs_category;
pub mod wbs_details;
pub mod schedule;
pub mod relationship_dates;
pub mod schedule_indicators;
pub use conflicts::RelationshipConflict;
pub mod layout_scopes;
pub mod layouts;
pub mod layout_fields;
pub mod plf;
pub mod legacy_names;
pub mod strict_json;
pub mod workspace;
pub mod workspace_sources;
pub mod work_time;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// `sha256(&serde_json::to_vec(value)?)` without holding the serialized bytes: the serializer feeds the hasher in
/// 64 KiB pieces (r30-speed). The digest is the one of the whole serialization, byte for byte.
pub fn sha256_of_json(value: &impl Serialize) -> Result<String, serde_json::Error> {
    struct Feed { hasher: Sha256, piece: Vec<u8> }
    impl std::io::Write for Feed {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.piece.extend_from_slice(bytes);
            if self.piece.len() >= 1 << 16 {
                self.hasher.update(&self.piece);
                self.piece.clear();
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let mut feed = Feed { hasher: Sha256::new(), piece: Vec::with_capacity(1 << 16) };
    serde_json::to_writer(&mut feed, value)?;
    feed.hasher.update(&feed.piece);
    Ok(format!("{:x}", feed.hasher.finalize()))
}

/// Whether `to_vec(a)` and `to_vec(b)` are the same bytes, with only `a` held: `b` is checked as the serializer writes it
/// and stops at the first difference (r30-speed). The answer is the one of comparing the two serializations.
pub fn json_equal(a: &impl Serialize, b: &impl Serialize) -> Result<bool, serde_json::Error> {
    struct Same<'a> { held: &'a [u8], at: usize }
    #[derive(Debug)]
    struct Differs;
    impl std::fmt::Display for Differs {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("differs") }
    }
    impl std::error::Error for Differs {}
    impl std::io::Write for Same<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let end = self.at + bytes.len();
            if end > self.held.len() || self.held[self.at..end] != *bytes {
                return Err(std::io::Error::other(Differs));
            }
            self.at = end;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let held = serde_json::to_vec(a)?;
    let mut same = Same { held: &held, at: 0 };
    match serde_json::to_writer(&mut same, b) {
        Ok(()) => Ok(same.at == held.len()),
        Err(error) if error.is_io() && error.to_string().contains("differs") => Ok(false),
        Err(error) => Err(error),
    }
}

/// `serde_json::to_vec(value)?.len` without holding the bytes (r30-speed).
pub fn json_len(value: &impl Serialize) -> Result<usize, serde_json::Error> {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> { self.0 += bytes.len(); Ok(bytes.len()) }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value)?;
    Ok(count.0)
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Producer {
    CompatExport,
    SamEngine,
    Synthetic,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Calculation {
    ExternalExport,
    Independent,
    ImportedDates,
    Synthetic,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct ActivityKey {
    pub project: String,
    pub activity: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActivityResult {
    pub key: ActivityKey,
    /// Exact text at the exported precision. No implicit date, decimal or null normalization.
    #[serde(deserialize_with = "unique_values")]
    pub values: BTreeMap<String, String>,
}

fn unique_values<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct Unique;
    impl<'de> serde::de::Visitor<'de> for Unique {
        type Value = BTreeMap<String, String>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("unique result field names with exact string values")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut access: A,
) -> Result<Self::Value, A::Error> {
            let mut values = BTreeMap::new();
            while let Some((key, value)) = access.next_entry::<String, String>()? {
                if values.insert(key.clone(), value).is_some() {
                    return Err(serde::de::Error::custom(format!(
                        "Duplicate result field: {key}"
)));
                }
            }
            Ok(values)
        }
    }
    deserializer.deserialize_map(Unique)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunOutput {
    pub schema_version: u32,
    pub producer: Producer,
    pub version: String,
    pub calculation: Calculation,
    pub input_sha256: String,
    pub settings_sha256: String,
    pub source_sha256: Option<String>,
    pub activities: Vec<ActivityResult>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CaseKind {
    Synthetic,
    CompatReference,
    /// Pre-Schedule read: SAM imports a standard-scheduled export and its
    /// read values are compared with the standard stored values. Tests import fidelity only;
    /// it never establishes calculation parity.
    CompatImportRead,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceFile {
    pub role: String,
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonCase {
    pub schema_version: u32,
    pub id: String,
    pub kind: CaseKind,
    pub input: String,
    pub settings: String,
    pub reference: String,
    pub candidate: String,
    pub required_fields: Vec<String>,
    pub compat_build: String,
    pub evidence: Vec<EvidenceFile>,
}

pub mod resource_cost_accounts;

pub mod finance;
pub mod finance_budget;
pub mod finance_dictionary;
pub mod finance_funding;
pub mod finance_periods;

pub mod request_policy;

pub mod global_change;
pub mod global_change_delivered;
pub mod global_change_expr;

pub mod thresholds;

pub mod summaries;
pub mod task_sheet;
pub mod tracking_layout;

pub mod recent;
pub mod reflections;

pub mod privileges;

pub mod percent_complete;
pub mod project_options;
pub mod project_record;
pub mod new_project;
pub mod page_setup;
pub mod planner_profiles;
pub mod projects_chart;
pub mod enterprise_codes;
pub mod reports;
pub mod report_batches;
pub mod deferred_text;
pub mod top_down;
