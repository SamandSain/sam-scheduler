//! Shared saved reports (INTERFACE-020, part 2 of 2; SAM-only): the report definitions of a shared
//! project, kept in the server's own report store beside the project's saved state, so a report
//! never changes project data or its revision. The pure planner serves the server's PostgreSQL
//! store; `run_shared` projects a loaded project through a saved definition into the same
//! `ReportSheet` the desktop PDF, the CSV and the command line draw, and `export_csv` is what the
//! server's `report-export` job writes. The standard report definitions are project-file objects and its
//! batch reports need the standard report server; no parity is claimed.
use crate::lan::ProjectRevision;
use crate::reports::ReportSheet;
use crate::Session;
use sam_domain::reports::{validate_name, ReportDefinition, MAX_REPORTS};
use sam_domain::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub name: String,
    /// 1 when created, +1 at each replacement.
    pub revision: i64,
    pub updated_by: String,
    pub definition: ReportDefinition,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub name: String,
    /// 0 to create (the name must be free); otherwise the revision this request was written against.
    pub expected_revision: i64,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Save { definition: ReportDefinition },
    Delete,
}

/// A refusal in plain words. Nothing was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotAllowed(String),
    /// The report changed (or does not exist). `current` is its revision now, 0 when absent.
    Stale { current: i64, message: String },
    Invalid(String),
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "write", rename_all = "snake_case")]
pub enum Write {
    Put { record: Record },
    Delete { name: String, revision: i64 },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub name: String,
    /// The revision the request leaves behind; None when the report is deleted.
    pub revision: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Review {
    pub receipt: Receipt,
    pub definition: Option<ReportDefinition>,
    pub project_revision: i64,
    pub baseline_header: Option<String>,
    pub baseline_footer: Option<String>,
    pub preview_sha256: String,
}

pub fn review(
    current: ProjectRevision, actor: &str, request: &Request, write: &Write,
    mode: sam_domain::baselines::MatchMode,
) -> Result<Review, String> {
    let receipt = receipt(write);
    let definition = match write {
        Write::Put { record } => Some(record.definition.clone()),
        Write::Delete { .. } => None,
    };
    let project_revision = current.revision;
    let project_id = current.state.document.input.project.id.clone();
    let sheet = definition.as_ref().filter(|d| d.uses_baseline_variables())
.map(|definition| run_shared_with_mode(current, &request.name, definition, mode)).transpose()?;
    let baseline_header = sheet.as_ref().map(|sheet| sheet.baseline_page_text(&sheet.header));
    let baseline_footer = sheet.as_ref().map(|sheet| sheet.baseline_page_text(&sheet.footer));
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(
        "sam_report_definition_review_v1", project_id, project_revision, actor, request, write, &sheet,
)).map_err(|e| e.to_string())?);
    Ok(Review { receipt, definition, project_revision, baseline_header, baseline_footer, preview_sha256 })
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Listing {
    pub project_id: String,
    /// "viewer" or "editor".
    pub role: String,
    pub records: Vec<Record>,
}

/// The body of the run route: which saved report to run.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RunRequest {
    pub name: String,
}

fn find<'a>(book: &'a [Record], name: &str) -> Option<&'a Record> {
    book.iter().find(|r| r.name == name)
}

fn stale(existing: Option<&Record>, expected: i64, name: &str) -> Refusal {
    match existing {
        Some(r) => Refusal::Stale {
            current: r.revision,
            message: if expected == 0 {
                format!("A report named \"{name}\" already exists on this project (revision {}). Open it, or choose another name.", r.revision)
            } else {
                format!("The report \"{name}\" is now at revision {}, not {expected}. Reopen it before saving again. Nothing was written.", r.revision)
            },
        },
        None => Refusal::Stale { current: 0, message: format!("The report \"{name}\" no longer exists. Reload the reports. Nothing was written.") },
    }
}

/// Decide the one write a request makes against the project's saved reports. The caller has already
/// checked that the account may share reports with the project (the layout-sharing privilege).
pub fn plan(book: &[Record], actor: &str, doc: &ProjectDocument, request: &Request) -> Result<Write, Refusal> {
    validate_name(&request.name).map_err(Refusal::Invalid)?;
    let existing = find(book, &request.name);
    match &request.action {
        Action::Save { definition } => {
            if request.expected_revision < 0 {
                return Err(Refusal::Invalid("The expected revision is 0 to create or the revision being replaced.".into()));
            }
            let current = existing.map_or(0, |r| r.revision);
            if current != request.expected_revision {
                return Err(stale(existing, request.expected_revision, &request.name));
            }
            if existing.is_none() && book.len() >= MAX_REPORTS {
                return Err(Refusal::Invalid(format!("A project holds at most {MAX_REPORTS} saved reports.")));
            }
            definition.validate().map_err(Refusal::Invalid)?;
            let mut definition = definition.clone();
            definition.layout = definition.layout.migrated();
            crate::layouts::check_references(&definition.layout, doc).map_err(Refusal::Invalid)?;
            Ok(Write::Put { record: Record { name: request.name.clone(), revision: current + 1, updated_by: actor.into(), definition } })
        }
        Action::Delete => {
            let Some(record) = existing else { return Err(stale(None, request.expected_revision, &request.name)) };
            if record.revision != request.expected_revision {
                return Err(stale(existing, request.expected_revision, &request.name));
            }
            Ok(Write::Delete { name: record.name.clone(), revision: record.revision })
        }
    }
}

pub fn receipt(write: &Write) -> Receipt {
    match write {
        Write::Put { record } => Receipt { name: record.name.clone(), revision: Some(record.revision) },
        Write::Delete { name, .. } => Receipt { name: name.clone(), revision: None },
    }
}

/// Run a saved definition against a loaded shared project. Read-only.
pub fn run_shared(current: ProjectRevision, name: &str, definition: &ReportDefinition) -> Result<ReportSheet, String> {
    run_shared_with_mode(current, name, definition, Default::default())
}

pub fn run_shared_with_mode(
    current: ProjectRevision, name: &str, definition: &ReportDefinition,
    mode: sam_domain::baselines::MatchMode,
) -> Result<ReportSheet, String> {
    let mut session = Session::from_persisted_state(current.state, current.revision)?;
    session.set_baseline_match_mode(mode);
    session.run_report_definition(name, definition)
}

/// What the `report-export` job wrote for one report: its sheet's row and activity counts and the CSV's identity.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct JobExport {
    pub sha256: String,
    pub bytes: usize,
    pub rows: usize,
    pub activities: usize,
    pub baseline_context: Option<crate::reports::BaselineContext>,
    pub baseline_header: Option<String>,
    pub baseline_footer: Option<String>,
}

/// Run one report and write its CSV to a new file at `path` (create-only). A value a spreadsheet could read as
/// a formula refuses the CSV with the reason, as every CSV export does; the job records that report as skipped.
pub fn export_csv(current: ProjectRevision, name: &str, definition: &ReportDefinition, path: &std::path::Path) -> Result<JobExport, String> {
    export_csv_with_mode(current, name, definition, path, Default::default())
}

pub fn export_csv_with_mode(
    current: ProjectRevision, name: &str, definition: &ReportDefinition, path: &std::path::Path,
    mode: sam_domain::baselines::MatchMode,
) -> Result<JobExport, String> {
    let (csv, export) = export_csv_bytes_with_mode(current, name, definition, mode)?;
    crate::write_new(path, &csv)?;
    Ok(export)
}

/// `export_csv`, as the CSV bytes with what the job records of them; nothing is written (the browser downloads the bytes).
pub fn export_csv_bytes(current: ProjectRevision, name: &str, definition: &ReportDefinition) -> Result<(Vec<u8>, JobExport), String> {
    export_csv_bytes_with_mode(current, name, definition, Default::default())
}

/// `export_csv_with_mode`, as the CSV bytes with what the job records of them; nothing is written.
pub fn export_csv_bytes_with_mode(
    current: ProjectRevision, name: &str, definition: &ReportDefinition,
    mode: sam_domain::baselines::MatchMode,
) -> Result<(Vec<u8>, JobExport), String> {
    let sheet = run_shared_with_mode(current, name, definition, mode)?;
    let csv = sheet.csv()?;
    let export = JobExport {
        sha256: sam_domain::sha256(csv.as_bytes()), bytes: csv.len(), rows: sheet.rows.len(), activities: sheet.activity_count,
        baseline_header: sheet.baseline_context.as_ref().map(|_| sheet.baseline_page_text(&sheet.header)),
        baseline_footer: sheet.baseline_context.as_ref().map(|_| sheet.baseline_page_text(&sheet.footer)),
        baseline_context: sheet.baseline_context,
    };
    Ok((csv.into_bytes(), export))
}
