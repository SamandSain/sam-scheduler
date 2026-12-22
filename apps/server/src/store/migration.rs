//! Apply an owner-reviewed migration request using the shared project store.
use super::{Store, baseline::{ImportedCapture, admit_capture_history}, eps, insert_initial_project, origins_match};
use crate::error::Failure;
use sam_commands::{Command, Session, activity_network, calendars, resource_network, lan::{ProjectRevision, project_read_scope}};
use sam_domain::{sha256, workspace::ProjectState};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::Transaction;

pub(super) const BATCH_LOCK: i64 = 0x5341_4d50_3642_4154;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    source_namespace: String,
    batch_id: String,
    #[serde(default)]
    projects: Vec<ProjectChange>,
    eps: Option<eps::Change>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum ProjectChange {
    Create {
        source_id: String,
        state: Box<ProjectState>,
        grants: Vec<Grant>,
        #[serde(default)]
        baseline_history: Vec<ImportedCapture>,
    },
    Edit {
        source_id: String,
        project_id: String,
        expected_revision: i64,
        #[serde(default)]
        edits: Vec<Command>,
        reviewed: Option<ReviewedEdit>,
    },
    AdmitBaselineHistory {
        source_id: String,
        project_id: String,
        expected_revision: i64,
        baseline_history: Vec<ImportedCapture>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "family", content = "request", rename_all = "snake_case", deny_unknown_fields)]
enum ReviewedEdit {
    ActivityDetails(activity_network::Request),
    MicrosoftProjectRates(resource_network::Request),
    MicrosoftProjectCalendars(calendars::Request),
}

impl ReviewedEdit {
    fn stage(self, current: ProjectRevision) -> Result<Session, String> {
        match self {
            Self::ActivityDetails(request) if request.changes.iter().all(|change|
                matches!(change, activity_network::Change::EditActivityDetails { .. })) =>
                activity_network::stage(current, &request),
            Self::MicrosoftProjectRates(request) if request.changes.iter().all(|change| {
                matches!(change, resource_network::Change::SetMspdiResourceRates { .. }
                    | resource_network::Change::SetAssignmentPricing { .. })
            }) => resource_network::stage(current, &request),
            Self::MicrosoftProjectCalendars(request) if request.changes.iter().all(|change|
                matches!(change, calendars::Change::CalendarUpdate { .. })) =>
                calendars::stage(current, &request),
            _ => Err("Use commands from the selected reviewed migration family".into()),
        }
    }
}

impl ProjectChange {
    fn ids(&self) -> (&str, &str) {
        match self {
            Self::Create { source_id, state, .. } => (source_id, &state.document.input.project.id),
            Self::Edit { source_id, project_id, .. }
            | Self::AdmitBaselineHistory { source_id, project_id, .. } => (source_id, project_id),
        }
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Grant {
    account_id: String,
    role: String,
}

#[derive(Deserialize, Serialize)]
pub(super) struct ProjectReceipt {
    source_id: String,
    project_id: String,
    revision: i64,
    state_sha256: String,
    grants: Vec<Grant>,
}

#[derive(Deserialize, Serialize)]
struct Receipt {
    source_namespace: String,
    batch_id: String,
    projects: Vec<ProjectReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    eps: Option<eps::Snapshot>,
}

#[derive(Serialize)]
pub(crate) struct MigrationResult {
    repeated: bool,
    receipt: Receipt,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_sha256: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    xer_previews: BTreeMap<String, serde_json::Value>,
}

impl Store {
    /// Everything `apply_migration` would do, in its own transaction, then rolled back: the receipt it would write,
    /// or the refusal it would give, with nothing saved. A batch already applied reports as repeated.
    pub(crate) async fn preview_migration(&self, reviewed: &[u8]) -> Result<MigrationResult, Failure> {
        self.run_migration(reviewed, false, None).await
    }

    pub(crate) async fn apply_migration(&self, reviewed: &[u8], approval: Option<&str>) -> Result<MigrationResult, Failure> {
        self.run_migration(reviewed, true, approval).await
    }

    #[cfg(test)]
    pub(crate) async fn commit_migration(&self, reviewed: &[u8], approved: &str) -> Result<MigrationResult, Failure> {
        self.run_migration(reviewed, true, Some(approved)).await
    }

    async fn run_migration(&self, reviewed: &[u8], commit: bool, approval: Option<&str>) -> Result<MigrationResult, Failure> {
        let mut request: Request = serde_json::from_slice(reviewed)?;
        request.validate()?;
        // E1: a new native project is created only from its reviewed Preview.
        let native_create = request.projects.iter().any(|change| matches!(change,
            ProjectChange::Create { state, .. }
            if state.document.native_compat.is_some()
));
        if commit && approval.is_none() && native_create {
            return Err(invalid("New native projects require preview-migration followed by apply-migration with its Preview SHA-256."));
        }
        request.projects.sort_by(|left, right| left.ids().1.cmp(right.ids().1));
        let digest = Sha256::digest(reviewed);
        let namespace = &request.source_namespace;

        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        if let Some(receipt) = reviewed_receipt::<Receipt>(&tx, namespace, &request.batch_id, &digest).await? {
            check_project_receipts(&tx, &receipt.projects).await?;
            if let Some(expected) = &receipt.eps
                && eps::read(&tx, namespace).await? != *expected
            {
                return Err(invalid("The saved EPS directory changed. Review the migration again."));
            }
            tx.commit().await?;
            return Ok(MigrationResult { repeated: true, receipt, preview_sha256: None, xer_previews: BTreeMap::new() });
        }

        let mut projects = Vec::with_capacity(request.projects.len());
        let mut required_projects: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut xer_previews = BTreeMap::new();
        let mut bases = BTreeMap::new();
        let mut requires_review = false;
        for change in request.projects {
            let id = change.ids().1.to_owned();
            let (source_id, revision, bytes) = match change {
                ProjectChange::Create { source_id, state, grants, baseline_history } => {
                    let historical = sam_commands::compat_conversion::is_legacy(&state.document)
.then(|| serde_json::to_vec(&state)).transpose()?;
                    let session = Session::from_persisted_state(*state, 1)
.map_err(|error| project_error(&id, error))?;
                    sam_commands::require_shared_activity_state(session.state())
.map_err(|error| project_error(&id, error))?;
                    sam_domain::baselines::require_readable_admission(session.state())
.map_err(|error| project_error(&id, error))?;
                    sam_domain::structure_codes::require_reviewed_admission(session.document())
.map_err(|error| project_error(&id, error))?;
                    sam_domain::thresholds::require_reviewed_admission(session.document())
.map_err(|error| project_error(&id, error))?;
                    sam_domain::summaries::require_reviewed_admission(&session.state().summaries)
.map_err(|error| project_error(&id, error))?;
                    sam_domain::subject_udf::require_reviewed_admission(session.document())
.map_err(|error| project_error(&id, error))?;
                    sam_commands::compat_conversion::require_conversion_record(session.document(), "Nothing was created.")
.map_err(|error| project_error(&id, error))?;
                    sam_domain::reflections::require_reviewed_admission(&session.state().reflections)
.map_err(|error| project_error(&id, error))?;
                    let scope = project_read_scope(session.state())
.map_err(|error| project_error(&id, error))?;
                    for (peer, origins) in scope {
                        required_projects.entry(peer).or_default().extend(origins);
                    }
                    // E2: a legacy project keeps its historical bytes; it moves to the rules only through review.
                    let bytes = if let Some(historical) = historical { historical } else { serde_json::to_vec(session.state())? };
                    // X8: work products and document links are admitted only from a reviewed Preview.
                    requires_review |= session.document().activity_details.iter().any(|row|
                        matches!(row["kind"].as_str(), Some("sam_work_product_v1" | "sam_work_product_link_v1")));
                    include_xer_preview(&mut xer_previews, &id, session.document())?;
                    create_project(&tx, namespace, &source_id, &id, &bytes, grants).await?;
                    admit_capture_history(&tx, &id, session.state(), baseline_history).await?;
                    (source_id, 1, bytes)
                }
                ProjectChange::Edit { source_id, expected_revision, edits, reviewed, .. } => {
                    let typed = reviewed.is_some();
                    let (revision, bytes, base, report) = edit_project(
                        &tx, namespace, &source_id, &id, expected_revision, edits, reviewed,
).await?;
                    requires_review |= typed;
                    if typed || report.is_some() {
                        bases.insert(id.clone(), base);
                    }
                    if let Some(report) = report {
                        xer_previews.insert(id.clone(), report);
                    }
                    (source_id, revision, bytes)
                }
                ProjectChange::AdmitBaselineHistory { source_id, expected_revision, baseline_history, .. } => {
                    require_mapping(&tx, namespace, &source_id, &id).await?;
                    let (revision, bytes) = lock_head(&tx, &id).await?;
                    require_expected_revision(&id, expected_revision, revision)?;
                    let current = serde_json::from_slice(&bytes)?;
                    admit_capture_history(&tx, &id, &current, baseline_history).await?;
                    (source_id, revision, bytes)
                }
            };
            projects.push(project_receipt(&tx, source_id, id, revision, &bytes).await?);
        }

        require_matching_peers(&tx, &required_projects).await?;
        let eps = match request.eps {
            Some(change) => Some(eps::apply(&tx, namespace, change).await?),
            None => None,
        };

        let receipt = Receipt {
            source_namespace: request.source_namespace,
            batch_id: request.batch_id,
            projects,
            eps,
        };
        let preview_sha256 = if requires_review || !xer_previews.is_empty() || native_create || approval.is_some() {
            let row = tx.query_one(
                "SELECT current_database()::text, current_schema()::text, inet_server_addr()::text, inet_server_port()",
                &[],
).await?;
            let destination = (row.get::<_, String>(0), row.get::<_, String>(1), row.get::<_, Option<String>>(2), row.get::<_, Option<i32>>(3));
            let preview = sha256(&serde_json::to_vec(&(destination, sha256(reviewed), &receipt, &bases, &xer_previews))?);
            if commit && Some(preview.as_str()) != approval {
                return Err(Failure::PreviewMismatch);
            }
            Some(preview)
        } else {
            None
        };
        record_reviewed_receipt(&tx, &receipt.source_namespace, &receipt.batch_id, &digest, &receipt).await?;
        if commit {
            // ADMINISTRATION-010: failure points on the publishing commit.
            fault_point!("pg:before-commit")?;
            tx.commit().await?;
            fault_point!("pg:after-commit")?;
        } else {
            tx.rollback().await?;
        }
        Ok(MigrationResult { repeated: false, receipt, preview_sha256, xer_previews })
    }
}

fn xer_preview(document: &sam_domain::workspace::ProjectDocument) -> Result<Option<serde_json::Value>, Failure> {
    document.source_xer.as_ref().map(|_| {
        let report = sam_commands::source_report(document).map_err(Failure::Invalid)?;
        Ok(serde_json::to_value(report)?)
    }).transpose()
}

fn include_xer_preview(
    previews: &mut BTreeMap<String, serde_json::Value>,
    id: &str,
    document: &sam_domain::workspace::ProjectDocument,
) -> Result<(), Failure> {
    if let Some(report) = xer_preview(document)? {
        previews.insert(id.to_owned(), report);
    }
    Ok(())
}

pub(super) async fn reviewed_receipt<T: DeserializeOwned>(
    tx: &Transaction<'_>, namespace: &str, batch_id: &str, digest: &[u8],
) -> Result<Option<T>, Failure> {
    let row = tx.query_opt(
        "SELECT request_sha256, receipt FROM sam_migration_batches
         WHERE source_namespace = $1 AND batch_id = $2",
        &[&namespace, &batch_id],
).await?;
    let Some(row) = row else { return Ok(None) };
    if row.get::<_, &[u8]>(0) != digest {
        return Err(invalid("This import was already saved earlier with that approval code, or the code belongs to a different file or choice. Nothing was saved this time. Run the import again without the code for a new Preview."));
    }
    Ok(Some(serde_json::from_value(row.get(1))?))
}

pub(crate) async fn record_reviewed_receipt<T: Serialize>(
    tx: &Transaction<'_>, namespace: &str, batch_id: &str, digest: &[u8], receipt: &T,
) -> Result<(), Failure> {
    let saved = serde_json::to_value(receipt)?;
    tx.execute(
        "INSERT INTO sam_migration_batches (source_namespace, batch_id, request_sha256, receipt)
         VALUES ($1, $2, $3, $4)",
        &[&namespace, &batch_id, &digest, &saved],
).await?;
    Ok(())
}

async fn require_matching_peers(
    tx: &Transaction<'_>,
    required: &BTreeMap<String, BTreeSet<String>>,
) -> Result<(), Failure> {
    if required.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = required.keys().collect();
    let rows = tx.query(
        "SELECT p.project_id,
                convert_from(r.state_payload, 'UTF8')::jsonb #>> '{document,original_source_xer,sha256}',
                convert_from(r.state_payload, 'UTF8')::jsonb #>> '{document,source_xer,sha256}'
         FROM sam_projects p JOIN sam_project_revisions r
           ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
         WHERE p.project_id = ANY($1)",
        &[&ids],
).await?;
    let present: BTreeSet<_> = rows.iter().filter_map(|row| {
        let id: &str = row.get(0);
        origins_match(row, &required[id]).then_some(id)
    }).collect();
    let missing: Vec<_> = ids.into_iter().filter(|id| !present.contains(id.as_str())).collect();
    if !missing.is_empty() {
        let missing: Vec<_> = missing.into_iter().map(String::as_str).collect();
        return Err(invalid(format!("Migration needs matching retained projects: {}.", missing.join(", "))));
    }
    Ok(())
}

impl Request {
    fn validate(&self) -> Result<(), Failure> {
        if !identity(&self.source_namespace) || !identity(&self.batch_id)
            || (self.projects.is_empty() && self.eps.is_none())
        {
            return Err(invalid("Supply a source namespace, batch ID and at least one project or EPS update."));
        }
        if let Some(change) = &self.eps {
            change.validate()?;
        }
        let mut sources = BTreeSet::new();
        let mut targets = BTreeSet::new();
        for change in &self.projects {
            let (source, target) = change.ids();
            if !identity(source) || !identity(target) || !sources.insert(source) || !targets.insert(target) {
                return Err(invalid("Source and destination project IDs must be present and unique in the batch."));
            }
            match change {
                ProjectChange::Create { grants, .. } => {
                    let mut accounts = BTreeSet::new();
                    for grant in grants {
                        if !identity(&grant.account_id) || !accounts.insert(&grant.account_id) {
                            return Err(project_error(target, "Grant accounts must be present and unique."));
                        }
                        if super::builtin_profile_for_role(&grant.role).is_none() {
                            return Err(Failure::Invalid("The project role must be viewer or editor.".into()));
                        }
                    }
                }
                ProjectChange::Edit { expected_revision, edits, reviewed, .. } => {
                    if *expected_revision < 1 || edits.is_empty() == reviewed.is_none() {
                        return Err(project_error(target, "An edit needs a positive expected revision and one source of commands: edits or reviewed."));
                    }
                }
                ProjectChange::AdmitBaselineHistory { expected_revision, baseline_history, .. } => {
                    if *expected_revision < 1 || baseline_history.is_empty() {
                        return Err(project_error(target, "Baseline history admission needs a positive expected revision and at least one capture."));
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn identity(value: &str) -> bool {
    !value.is_empty() && value.trim() == value && !value.chars().any(char::is_control)
}

pub(super) fn invalid(message: impl Into<String>) -> Failure {
    Failure::Invalid(message.into())
}

pub(super) fn project_error(id: &str, error: impl std::fmt::Display) -> Failure {
    invalid(format!("Project {id}: {error}"))
}

async fn create_project(
    tx: &Transaction<'_>,
    namespace: &str,
    source: &str,
    id: &str,
    bytes: &[u8],
    grants: Vec<Grant>,
) -> Result<(), Failure> {
    if !insert_initial_project(tx, id, bytes).await? {
        return Err(project_error(id, "A destination with this ID is already provisioned."));
    }
    let mapped = tx.execute(
        "INSERT INTO sam_migration_projects (source_namespace, source_id, project_id) VALUES ($1, $2, $3)
         ON CONFLICT (source_namespace, source_id) DO NOTHING",
        &[&namespace, &source, &id],
).await?;
    if mapped == 0 {
        return Err(project_error(id, "This source identity is already mapped."));
    }
    for grant in grants {
        let inserted = tx.execute(
            "INSERT INTO sam_project_memberships (project_id, account_id, profile)
             SELECT $1, account_id, $3 FROM sam_accounts WHERE account_id = $2",
            &[&id, &grant.account_id, &super::builtin_profile_for_role(&grant.role).ok_or(Failure::Invariant("A reviewed grant names a role other than viewer or editor."))?],
).await?;
        if inserted == 0 {
            return Err(project_error(id, format!("Grant account {} is missing.", grant.account_id)));
        }
    }
    crate::team_access::project(tx, Some(id)).await
}

async fn edit_project(
    tx: &Transaction<'_>,
    namespace: &str,
    source: &str,
    id: &str,
    expected: i64,
    edits: Vec<Command>,
    reviewed: Option<ReviewedEdit>,
) -> Result<(i64, Vec<u8>, String, Option<serde_json::Value>), Failure> {
    require_mapping(tx, namespace, source, id).await?;
    let (current, bytes) = lock_head(tx, id).await?;
    require_expected_revision(id, expected, current)?;
    let state = serde_json::from_slice(&bytes)?;
    let session = if let Some(reviewed) = reviewed {
        reviewed.stage(ProjectRevision { state, revision: current }).map_err(|error| project_error(id, error))?
    } else {
        let mut session = Session::from_persisted_state(state, current).map_err(|error| project_error(id, error))?;
        for edit in edits {
            session.execute(edit).map_err(|error| project_error(id, error))?;
        }
        session
    };
    sam_commands::require_shared_activity_state(session.state()).map_err(|error| project_error(id, error))?;
    let report = xer_preview(session.document())?;
    let base = sha256(&bytes);
    let (revision, bytes) = save_admin_edit(tx, id, session, bytes).await?;
    Ok((revision, bytes, base, report))
}

async fn require_mapping(tx: &Transaction<'_>, namespace: &str, source: &str, id: &str) -> Result<(), Failure> {
    let mapping = tx.query_opt(
        "SELECT project_id FROM sam_migration_projects WHERE source_namespace = $1 AND source_id = $2",
        &[&namespace, &source],
).await?;
    if mapping.is_none_or(|row| row.get::<_, &str>(0) != id) {
        return Err(project_error(id, "The source identity is not mapped to this destination."));
    }
    Ok(())
}

fn require_expected_revision(id: &str, expected: i64, current: i64) -> Result<(), Failure> {
    if current != expected {
        return Err(project_error(id, format!("Expected revision {expected}, current revision {current}.")));
    }
    Ok(())
}

pub(super) async fn save_admin_edit(
    tx: &Transaction<'_>, id: &str, session: Session, original: Vec<u8>,
) -> Result<(i64, Vec<u8>), Failure> {
    let current = session.revision();
    if !session.dirty() {
        return Ok((current, original));
    }
    // A locked project is not changed by a migration edit either (ADMINISTRATION-004).
    crate::checkout::require_no_lock(tx, id).await?;
    let next = current.checked_add(1).ok_or(Failure::Invariant("Project revisions exhausted."))?;
    let bytes = serde_json::to_vec(session.state())?;
    tx.execute(
        "UPDATE sam_projects SET head_revision = $2 WHERE project_id = $1",
        &[&id, &next],
).await?;
    super::xer_sources::insert_revision(tx, id, next, &bytes, session.state(), None).await?;
    // OBS-derived grants follow the project's responsible manager here as in save_in (ADMINISTRATION-002).
    crate::global_security::sync(tx, Some((id, session.state()))).await?;
    Ok((next, bytes))
}

pub(super) async fn lock_head(tx: &Transaction<'_>, id: &str) -> Result<(i64, Vec<u8>), Failure> {
    let head = tx.query_one(
        "SELECT head_revision FROM sam_projects WHERE project_id = $1 FOR UPDATE", &[&id],
).await?;
    let revision = head.get(0);
    let saved = tx.query_one(
        "SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2",
        &[&id, &revision],
).await?;
    let payload = super::xer_sources::materialize(tx, saved.get(0)).await?;
    Ok((revision, payload.into_owned()))
}

async fn read_grants(tx: &Transaction<'_>, id: &str) -> Result<Vec<Grant>, Failure> {
    let rows = tx.query(
        "SELECT account_id, CASE profile WHEN 'Editor' THEN 'editor' WHEN 'Viewer' THEN 'viewer' ELSE profile END FROM sam_project_memberships WHERE project_id = $1
         ORDER BY account_id FOR SHARE",
        &[&id],
).await?;
    Ok(rows.iter().map(|row| Grant { account_id: row.get(0), role: row.get(1) }).collect())
}

pub(super) async fn project_receipt(
    tx: &Transaction<'_>, source_id: String, project_id: String, revision: i64, bytes: &[u8],
) -> Result<ProjectReceipt, Failure> {
    Ok(ProjectReceipt {
        grants: read_grants(tx, &project_id).await?,
        state_sha256: sha256(bytes),
        source_id,
        project_id,
        revision,
    })
}

pub(super) async fn check_project_receipts(tx: &Transaction<'_>, projects: &[ProjectReceipt]) -> Result<(), Failure> {
    for project in projects {
        let id = &project.project_id;
        let (revision, bytes) = lock_head(tx, id).await?;
        if revision != project.revision || sha256(&bytes) != project.state_sha256
            || read_grants(tx, id).await? != project.grants
        {
            return Err(project_error(id, "The destination changed since this batch was applied. Review its current state."));
        }
    }
    Ok(())
}
