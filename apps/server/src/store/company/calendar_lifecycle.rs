//! Reviewed release and retirement of a company calendar. A release removes only the
//! binding. Retirement keeps the original definition under its non-reusable ID.
use super::*;
use serde_json::json;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LifecycleRequest {
    source_namespace: String,
    batch_id: String,
    calendar_id: String,
    expected_revision: i64,
    operation: Operation,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    Release { project_id: String, local_id: String, expected_revision: i64 },
    Retire,
}

#[derive(Deserialize, Serialize)]
struct LifecycleReceipt {
    calendar_id: String,
    previous_revision: i64,
    company_revision: i64,
    calendar: Value,
    retired: bool,
    bindings_before: BTreeMap<String, String>,
    bindings_after: BTreeMap<String, String>,
    projects: Vec<ProjectReceipt>,
    local_uses: Option<Value>,
}

async fn read_calendar(tx: &Transaction<'_>, namespace: &str, id: &str) -> Result<(i64, Value, bool), Failure> {
    let row = tx.query_opt(
        "SELECT revision, definition, retired FROM sam_company_objects
         WHERE source_namespace = $1 AND kind = 'calendar' AND source_id = $2 FOR UPDATE",
        &[&namespace, &id],
).await?.ok_or_else(|| invalid("This company calendar no longer exists."))?;
    Ok((row.get(0), row.get(1), row.get(2)))
}

async fn require_no_company_resource(
    tx: &Transaction<'_>, namespace: &str, id: &str, project: Option<&str>,
) -> Result<(), Failure> {
    let row = tx.query_opt(
        "SELECT o.source_id FROM sam_company_objects o
         WHERE o.source_namespace = $1 AND o.kind = 'resource' AND o.definition->>'calendar_id' = $2
             AND ($3::text IS NULL OR EXISTS (
                 SELECT 1 FROM sam_company_projections b
                 WHERE (b.source_namespace, b.kind, b.source_id) = (o.source_namespace, o.kind, o.source_id)
                     AND b.project_id = $3))
         ORDER BY o.source_id LIMIT 1",
        &[&namespace, &id, &project],
).await?;
    if let Some(row) = row {
        let resource: &str = row.get(0);
        return Err(invalid(format!("Company resource {resource} requires this calendar binding. Resolve the resource binding first.")));
    }
    Ok(())
}

async fn stage_lifecycle(
    tx: &Transaction<'_>, request: &LifecycleRequest, current: i64, calendar: Value, bindings: BTreeMap<String, String>,
) -> Result<LifecycleReceipt, Failure> {
    let namespace = &request.source_namespace;
    let id = &request.calendar_id;
    check_object_revision(id, request.expected_revision, current)?;
    let next = current.checked_add(1).ok_or(Failure::Invariant("Company calendar revisions exhausted."))?;
    let mut receipt = LifecycleReceipt {
        calendar_id: id.clone(), previous_revision: current, company_revision: next, calendar,
        retired: false, bindings_after: bindings.clone(), bindings_before: bindings, projects: vec![], local_uses: None,
    };
    match &request.operation {
        Operation::Release { project_id, local_id, expected_revision } => {
            if receipt.bindings_before.get(project_id) != Some(local_id) {
                return Err(invalid("The project no longer has this calendar binding. Read the company calendars again."));
            }
            let (revision, bytes) = lock_head(tx, project_id).await?;
            if revision != *expected_revision {
                return Err(project_error(project_id, format!("Expected revision {expected_revision}, current revision {revision}.")));
            }
            crate::checkout::require_no_lock(tx, project_id).await?;
            require_no_company_resource(tx, namespace, id, Some(project_id)).await?;
            let row = tx.query_one(
                "SELECT source_id FROM sam_migration_projects WHERE source_namespace = $1 AND project_id = $2",
                &[namespace, project_id],
).await?;
            let state: sam_domain::workspace::ProjectState = serde_json::from_slice(&bytes)?;
            let document = &state.document;
            let local = document.input.calendar_by_id(local_id)
.ok_or(Failure::Invariant("The saved project is missing its bound calendar."))?;
            let mut expected: Calendar = serde_json::from_value(receipt.calendar.clone())?;
            expected.id.clone_from(local_id);
            if serde_json::to_value(local)? != serde_json::to_value(expected)? {
                return Err(Failure::Invariant("The saved calendar differs from its company binding."));
            }
            let uses = sam_domain::calendars::uses(&document.input, &document.resource_directory, local_id);
            receipt.local_uses = Some(serde_json::to_value(uses)?);
            receipt.projects.push(project_receipt(tx, row.get(0), project_id.clone(), revision, &bytes).await?);
            receipt.bindings_after.remove(project_id);
        }
        Operation::Retire => {
            if !receipt.bindings_before.is_empty() {
                return Err(invalid("Release every project binding before retiring this company calendar."));
            }
            require_no_company_resource(tx, namespace, id, None).await?;
            receipt.retired = true;
        }
    }
    Ok(receipt)
}

impl Store {
    pub(super) async fn review_calendar_lifecycle(
        &self, actor: Option<&Account>, request: &LifecycleRequest, approval: Option<&str>,
) -> Result<Value, Failure> {
        let namespace = &request.source_namespace;
        let id = &request.calendar_id;
        let batch = &request.batch_id;
        if !identity(namespace) || !identity(batch) || !identity(id) || request.expected_revision < 1 {
            return Err(invalid("Supply a namespace, batch ID, calendar ID and positive calendar revision."));
        }
        let bytes = serde_json::to_vec(request)?;
        let digest = Sha256::digest(&bytes);
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        authorize_company_actor(&tx, actor, approval.is_some()).await?;
        let (current, definition, retired) = read_calendar(&tx, namespace, id).await?;
        let bindings = bound_projects(&tx, namespace, "calendar", id).await?;
        let saved: Option<LifecycleReceipt> = reviewed_receipt(&tx, namespace, batch, &digest).await?;
        let repeated = saved.is_some();
        let receipt = if let Some(saved) = saved {
            if (current, &definition, retired, &bindings) != (saved.company_revision, &saved.calendar, saved.retired, &saved.bindings_after) {
                return Err(invalid("The company calendar changed since this batch was committed. Read it again."));
            }
            check_project_receipts(&tx, &saved.projects).await?;
            saved
        } else {
            if retired {
                return Err(invalid("This company calendar is already retired."));
            }
            stage_lifecycle(&tx, request, current, definition, bindings).await?
        };
        let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&("sam-company-calendar-lifecycle-v1", &request, &receipt))?);
        if let Some(approval) = approval {
            if approval != preview_sha256 {
                return Err(Failure::PreviewMismatch);
            }
            if !repeated {
                if let Operation::Release { project_id, local_id, .. } = &request.operation {
                    let deleted = tx.execute(
                        "DELETE FROM sam_company_projections
                         WHERE source_namespace = $1 AND kind = 'calendar' AND source_id = $2 AND project_id = $3 AND local_id = $4",
                        &[namespace, id, project_id, local_id],
).await?;
                    if deleted != 1 {
                        return Err(Failure::Invariant("Calendar binding changed inside the review transaction."));
                    }
                }
                tx.execute(
                    "UPDATE sam_company_objects SET revision = $3, retired = $4
                     WHERE source_namespace = $1 AND kind = 'calendar' AND source_id = $2",
                    &[namespace, id, &receipt.company_revision, &receipt.retired],
).await?;
                record_reviewed_receipt(&tx, namespace, batch, &digest, &receipt).await?;
            }
        }
        // ADMINISTRATION-010: failure points on the publishing commit only (not on a
        // Preview or a repeated batch, which write nothing).
        let writes = approval.is_some() && !repeated;
        if writes {
            fault_point!("pg:before-commit")?;
        }
        tx.commit().await?;
        if writes {
            fault_point!("pg:after-commit")?;
        }
        Ok(json!({"result": {"repeated": repeated, "receipt": receipt}, "preview_sha256": preview_sha256}))
    }
}
