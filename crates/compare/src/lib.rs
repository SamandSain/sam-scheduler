//! Exact comparison and evidence checks. A match is not a parity attestation.
pub mod project_changes;
use sam_domain::{ActivityKey, Calculation, CaseKind, ComparisonCase, Producer, RunOutput, sha256};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::{Component, Path},
};

pub const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
pub fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
.read_to_end(&mut bytes)
.map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("{} exceeds 128 MiB", path.display()));
    }
    Ok(bytes)
}
/// The bytes of a JSON or text file the user named, as plain UTF-8: a UTF-8 byte-order mark is removed and UTF-16 with a
/// byte-order mark (what Windows PowerShell 5.1 `>` writes) is converted, through the one shared reader
/// (`sam_domain::text_input`). Use it for every JSON or text input; `read_bounded` stays for binary files.
pub fn read_json_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = read_bounded(path)?;
    sam_domain::text_input::utf8_bytes(&bytes).map(std::borrow::Cow::into_owned).map_err(|e| format!("The file {}: {e}", path.display()))
}
/// `read_json_bytes` as text.
pub fn read_text(path: &Path) -> Result<String, String> {
    String::from_utf8(read_json_bytes(path)?).map_err(|_| format!("The file {} is not UTF-8 text. Save it as UTF-8 (a byte-order mark is fine).", path.display()))
}
/// Reads a JSON file the user named and decodes it (unique keys, bounded). A missing file, a file that is not JSON and a
/// file of the wrong shape each say which file and what is wrong.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    sam_domain::strict_json::parse_named(&read_bounded(path)?, &path.display().to_string())
}
fn read_relative(root: &Path, name: &str) -> Result<Vec<u8>, String> {
    let path = Path::new(name);
    if path
.components()
.any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        || name.trim().is_empty()
    {
        return Err(format!("Case path must be relative and contained: {name}"));
    }
    let full = root
.join(path)
.canonicalize()
.map_err(|e| format!("{name}: {e}"))?;
    if !full.starts_with(root) {
        return Err(format!("Case path leaves its directory: {name}"));
    }
    read_bounded(&full)
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Match,
    Mismatch,
    Blocked,
}
#[derive(Debug, Serialize)]
pub struct Difference {
    pub key: ActivityKey,
    pub field: String,
    pub reference: Option<String>,
    pub candidate: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct ComparisonReport {
    pub case_id: String,
    pub kind: CaseKind,
    pub verdict: Verdict,
    pub compared_values: usize,
    pub empty_pairs: usize,
    pub difference_count: usize,
    pub differences: Vec<Difference>,
    pub blockers: Vec<String>,
    #[serde(rename = "source_parity_verified")]
    pub compat_parity_verified: bool,
    pub note: String,
}
impl ComparisonReport {
    fn block(&mut self, message: impl Into<String>) {
        self.blockers.push(message.into());
        self.verdict = Verdict::Blocked;
    }
    fn difference(
        &mut self,
        key: &ActivityKey,
        field: &str,
        reference: Option<&String>,
        candidate: Option<&String>,
) {
        self.difference_count += 1;
        if self.differences.len() < 1000 {
            self.differences.push(Difference {
                key: key.clone(),
                field: field.into(),
                reference: reference.cloned(),
                candidate: candidate.cloned(),
            });
        }
    }
}

fn index<'a>(
    run: &'a RunOutput,
    fields: &[String],
) -> Result<BTreeMap<ActivityKey, &'a BTreeMap<String, String>>, String> {
    if run.schema_version != 1 || run.version.trim().is_empty() {
        return Err("Unsupported schema or empty producer version".into());
    }
    if run.activities.is_empty() {
        return Err("No activity results; empty comparisons cannot pass".into());
    }
    let expected: BTreeSet<_> = fields.iter().collect();
    let mut out = BTreeMap::new();
    for row in &run.activities {
        if row.key.project.trim().is_empty() || row.key.activity.trim().is_empty() {
            return Err("Empty project/activity key".into());
        }
        if row.values.keys().collect::<BTreeSet<_>>() != expected {
            return Err(format!(
                "{} / {} has missing or undeclared fields",
                row.key.project, row.key.activity
));
        }
        if out.insert(row.key.clone(), &row.values).is_some() {
            return Err(format!(
                "Duplicate activity key: {} / {}",
                row.key.project, row.key.activity
));
        }
    }
    Ok(out)
}

/// Pure exact comparison: no filesystem, clock, tolerance, generated-ID deletion or hidden normalization.
pub fn compare(
    case: &ComparisonCase,
    reference: &RunOutput,
    candidate: &RunOutput,
) -> ComparisonReport {
    let mut report = ComparisonReport {case_id:case.id.clone(),kind:case.kind.clone(),verdict:Verdict::Match,compared_values:0,empty_pairs:0,difference_count:0,differences:vec![],blockers:vec![],compat_parity_verified:false,
        note:"Exact values at supplied precision. Empty pairs are reported separately and do not count as compared values. At most 1000 differences shown; difference_count includes all. Hashes establish file identity, not authentic execution. A match requires human evidence review before any feature is marked verified.".into()};
    if case.schema_version != 1 || case.id.trim().is_empty() {
        report.block("Unsupported case schema or empty case ID");
    }
    if case.required_fields.is_empty()
        || case.required_fields.iter().any(|f| f.trim().is_empty())
        || case.required_fields.iter().collect::<BTreeSet<_>>().len() != case.required_fields.len()
    {
        report.block("Required fields must be nonempty and unique");
    }
    for (label, run) in [("reference", reference), ("candidate", candidate)] {
        for (field, hash) in [
            ("input_sha256", &run.input_sha256),
            ("settings_sha256", &run.settings_sha256),
        ] {
            if hash.len() != 64
                || !hash
.bytes()
.all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                report.block(format!("{label}: invalid {field}"));
            }
        }
    }
    if reference.input_sha256 != candidate.input_sha256
        || reference.settings_sha256 != candidate.settings_sha256
    {
        report.block("Input or settings hashes differ between runs");
    }
    match case.kind {
        CaseKind::Synthetic => {
            if reference.producer != Producer::Synthetic
                || candidate.producer != Producer::Synthetic
                || reference.calculation != Calculation::Synthetic
                || candidate.calculation != Calculation::Synthetic
            {
                report.block("Synthetic cases must explicitly label both runs synthetic");
            }
        }
        CaseKind::CompatReference => {
            if reference.producer != Producer::CompatExport
                || reference.calculation != Calculation::ExternalExport
                || reference.version != case.compat_build
                || case.compat_build.trim().is_empty()
            {
                report.block("Reference must be a source export from the declared exact build");
            }
            if candidate.producer != Producer::SamEngine
                || candidate.calculation != Calculation::Independent
            {
                report.block("Candidate must be independently calculated by SAM; imported dates are not proof");
            }
        }
        CaseKind::CompatImportRead => {
            if reference.producer != Producer::CompatExport
                || reference.calculation != Calculation::ExternalExport
                || reference.version != case.compat_build
                || case.compat_build.trim().is_empty()
            {
                report.block("Reference must be a source export from the declared exact build");
            }
            if candidate.producer != Producer::SamEngine
                || candidate.calculation != Calculation::ImportedDates
            {
                report.block("An import-read candidate must be SAM's read of the imported values, labelled imported_dates");
            }
        }
    }
    let left = index(reference, &case.required_fields);
    let right = index(candidate, &case.required_fields);
    if let Err(e) = &left {
        report.block(format!("reference: {e}"));
    }
    if let Err(e) = &right {
        report.block(format!("candidate: {e}"));
    }
    if !report.blockers.is_empty() {
        return report;
    }
    let (left, right) = (left.unwrap(), right.unwrap());
    for key in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
        match (left.get(key), right.get(key)) {
            (Some(l), Some(r)) => {
                for field in &case.required_fields {
                    if l[field].is_empty() && r[field].is_empty() {
                        report.empty_pairs += 1;
                        continue;
                    }
                    report.compared_values += 1;
                    if l[field] != r[field] {
                        report.difference(key, field, Some(&l[field]), Some(&r[field]));
                    }
                }
            }
            (Some(_), None) => report.difference(key, "$activity", Some(&"present".into()), None),
            (None, Some(_)) => report.difference(key, "$activity", None, Some(&"present".into())),
            _ => unreachable!(),
        }
    }
    for field in &case.required_fields {
        if left
.values()
.chain(right.values())
.all(|row| row[field].is_empty())
        {
            report.block(format!(
                "Required field is empty in both runs for every activity: {field}"
));
        }
    }
    for (label, rows) in [("reference", &left), ("candidate", &right)] {
        if rows.values().all(|row| row.values().all(String::is_empty)) {
            report.block(format!("{label}: all result values are empty"));
        }
    }
    if report.difference_count != 0 && report.blockers.is_empty() {
        report.verdict = Verdict::Mismatch;
    }
    report
}

pub fn run_case(manifest: &Path) -> Result<ComparisonReport, String> {
    let manifest = manifest.canonicalize().map_err(|e| e.to_string())?;
    let root = manifest.parent().ok_or("Case has no directory")?;
    let case: ComparisonCase =
        serde_json::from_slice(&read_bounded(&manifest)?).map_err(|e| format!("Case JSON: {e}"))?;
    let reference: RunOutput = serde_json::from_slice(&read_relative(root, &case.reference)?)
.map_err(|e| format!("Reference JSON: {e}"))?;
    let candidate: RunOutput = serde_json::from_slice(&read_relative(root, &case.candidate)?)
.map_err(|e| format!("Candidate JSON: {e}"))?;
    let mut report = compare(&case, &reference, &candidate);
    let input = read_relative(root, &case.input)?;
    let settings = read_relative(root, &case.settings)?;
    if sha256(&input) != reference.input_sha256 || sha256(&settings) != reference.settings_sha256 {
        report.block("Actual input/settings files do not match the run hashes");
    }
    let mut roles = BTreeMap::new();
    for evidence in &case.evidence {
        if evidence.role.trim().is_empty()
            || roles.insert(evidence.role.clone(), evidence).is_some()
        {
            report.block("Evidence roles must be nonempty and unique");
        }
        match read_relative(root, &evidence.path) {
            Ok(bytes) => {
                if bytes.is_empty() || sha256(&bytes) != evidence.sha256 {
                    report.block(format!("Evidence empty or hash changed: {}", evidence.role));
                }
            }
            Err(e) => report.block(format!("Missing evidence {}: {e}", evidence.role)),
        }
    }
    if case.kind == CaseKind::CompatReference {
        for required in [
            "reference_export",
            "reference_display",
            "schedule_log",
            "reproduction_steps",
            "environment",
            "changed_from_input",
            "candidate_log",
        ] {
            if !roles.contains_key(required) {
                report.block(format!("Missing evidence role: {required}"));
            }
        }
        if let Some(export) = roles.get("reference_export")
            && reference.source_sha256.as_deref() != Some(export.sha256.as_str())
        {
            report.block("Source snapshot is not bound to the recorded reference export");
        }
        if let Some(original) = roles.get("changed_from_input")
            && original.sha256 == reference.input_sha256
        {
            report.block("The recalculation input must differ from the original imported input");
        }
    }
    if case.kind == CaseKind::CompatImportRead {
        for required in ["reference_export", "environment", "candidate_log"] {
            if !roles.contains_key(required) {
                report.block(format!("Missing evidence role: {required}"));
            }
        }
        if let Some(export) = roles.get("reference_export")
            && reference.source_sha256.as_deref() != Some(export.sha256.as_str())
        {
            report.block("Source snapshot is not bound to the recorded reference export");
        }
    }
    Ok(report)
}
