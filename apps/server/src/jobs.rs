//! SAM job services (SAM-only; this is not the standard licensed Job Services mode).
//!
//! Administrators create, edit, disable and delete job definitions through a Preview and a Commit that
//! carries the expected revision. A server-side runner fires each enabled definition on its schedule,
//! on a run-now request and for bounded retries, and keeps an execution log in the database that
//! survives a listener restart. The one job type so far is the shared backup (see backup.rs).
use crate::{backup::{self, BackupError}, error::Failure, store::{Account, Store}};
use sam_commands::lan::PreviewCommit;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use tokio_postgres::Transaction;

const KINDS: &[&str] = &["shared-backup", "summarize-totals", "summarize-week", "summarize-month", "summarize-quarter", "summarize-year", "xer-export", "report-export", "schedule", "apply-actuals"];

/// The projects a run's job reaches (CONTROLS-014): its named projects, the projects placed in its EPS nodes or
/// below them, or every project when it names neither. `$1` is the run ID.
pub(crate) const SCOPED_PROJECTS: &str = "WITH RECURSIVE job AS (
         SELECT d.projects, d.eps_nodes FROM sam_job_runs r JOIN sam_job_definitions d USING (job_id) WHERE r.run_id = $1),
     eps_tree AS (
         SELECT n.source_namespace, n.source_id FROM sam_migration_eps_nodes n, job
         WHERE (n.source_namespace || '/' || n.source_id) = ANY (job.eps_nodes)
         UNION
         SELECT c.source_namespace, c.source_id FROM sam_migration_eps_nodes c
         JOIN eps_tree t ON c.source_namespace = t.source_namespace AND c.parent_source_id = t.source_id)
     SELECT p.project_id FROM sam_projects p, job
     WHERE (job.projects IS NULL AND job.eps_nodes IS NULL)
        OR p.project_id = ANY (job.projects)
        OR EXISTS (SELECT 1 FROM sam_migration_projects mp
                   JOIN sam_migration_eps_placements e ON (e.source_namespace, e.project_source_id) = (mp.source_namespace, mp.source_id)
                   JOIN eps_tree t ON (t.source_namespace, t.source_id) = (e.source_namespace, e.eps_source_id)
                   WHERE mp.project_id = p.project_id)
     ORDER BY p.project_id";

/// A wall-clock recurrence in the job definition?s stored zone.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recurrence {
    /// daily, weekly or monthly
    pub(crate) every: String,
    /// HH:MM in the stored zone
    pub(crate) at: String,
    /// Weekly: ISO weekdays, Monday 1 to Sunday 7.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) days: Vec<u32>,
    /// Monthly: the day of the month, 1 to 31 (the month's last day when it is shorter).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) day: Option<u32>,
}
impl Recurrence {
    fn check(&self) -> Result<(), String> {
        chrono::NaiveTime::parse_from_str(&self.at, "%H:%M").map_err(|_| "A recurrence runs at a time written HH:MM.".to_string())?;
        match self.every.as_str() {
            "daily" => Ok(()),
            "weekly" if !self.days.is_empty() && self.days.iter().all(|d| (1..=7).contains(d)) => Ok(()),
            "weekly" => Err("A weekly recurrence names its weekdays, Monday 1 to Sunday 7.".into()),
            "monthly" if self.day.is_some_and(|d| (1..=31).contains(&d)) => Ok(()),
            "monthly" => Err("A monthly recurrence names its day of the month, 1 to 31.".into()),
            _ => Err("A recurrence is daily, weekly or monthly.".into()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Definition {
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) interval_seconds: i32,
    pub(crate) enabled: bool,
    pub(crate) max_attempts: i32,
    pub(crate) retry_seconds: i32,
    /// The projects the job runs on (CONTROLS-014); absent: every project its administrator can reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) projects: Option<Vec<String>>,
    /// EPS nodes (namespace/source ID) whose projects, and those of the nodes below, the job runs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) eps: Option<Vec<String>>,
    /// A standard-style recurrence in place of the interval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) recurrence: Option<Recurrence>,
    #[serde(default = "legacy_schedule_version")]
    schedule_version: i16,
    #[serde(default = "utc_zone")]
    time_zone: String,
}

fn legacy_schedule_version() -> i16 { 1 }
fn utc_zone() -> String { "UTC".into() }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JobRequest {
    /// create, edit, disable or delete
    pub(crate) action: String,
    pub(crate) job_id: String,
    pub(crate) expected_revision: i64,
    #[serde(default)]
    pub(crate) definition: Option<Definition>,
    /// On edit, explicitly reinterpret the wall time in the server's configured zone.
    #[serde(default)]
    use_server_time_zone: bool,
}

#[derive(Serialize)]
pub(crate) struct JobPreview {
    request: JobRequest,
    current_revision: i64,
    new_revision: Option<i64>,
    before: Option<Definition>,
    after: Option<Definition>,
    effects: Vec<String>,
    next_due: Option<String>,
}

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

fn validate(request: &JobRequest) -> Result<(), Failure> {
    if request.use_server_time_zone && request.action != "edit" {
        return Err(invalid("Choose the server time zone when editing an existing job."));
    }
    let id = &request.job_id;
    let ok = !id.is_empty() && id.len() <= 64
        && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    if !ok { return Err(invalid("A job ID uses 1 to 64 letters, digits, dot, dash or underscore and starts with a letter or digit.")); }
    match (request.action.as_str(), &request.definition) {
        ("create" | "edit", Some(definition)) => {
            let name = definition.name.trim();
            if name.is_empty() || name != definition.name || definition.name.chars().count() > 120 {
                return Err(invalid("A job name is 1 to 120 characters with no surrounding spaces."));
            }
            if !KINDS.contains(&definition.kind.as_str()) { return Err(invalid("The job types are shared-backup, summarize-totals, summarize-week, summarize-month, summarize-quarter, summarize-year, xer-export, report-export, schedule and apply-actuals.")); }
            if let Some(projects) = &definition.projects {
                if projects.is_empty() || projects.len() > 1000 { return Err(invalid("A job names 1 to 1000 projects, or none for every project.")); }
                if definition.kind == "shared-backup" { return Err(invalid("A shared backup always copies the whole server; it names no projects.")); }
            }
            if let Some(eps) = &definition.eps {
                if eps.is_empty() || eps.len() > 200 || eps.iter().any(|e| !e.contains('/')) { return Err(invalid("A job names 1 to 200 EPS nodes as namespace/source ID, or none.")); }
                if definition.kind == "shared-backup" { return Err(invalid("A shared backup always copies the whole server; it names no EPS nodes.")); }
            }
            if let Some(r) = &definition.recurrence { r.check().map_err(invalid)?; }
            if !(5..=31_536_000).contains(&definition.interval_seconds) { return Err(invalid("The interval is 5 to 31536000 seconds.")); }
            if !(1..=5).contains(&definition.max_attempts) { return Err(invalid("Attempts per run are 1 to 5.")); }
            if !(1..=86_400).contains(&definition.retry_seconds) { return Err(invalid("The wait before a retry is 1 to 86400 seconds.")); }
        }
        ("create" | "edit", None) => return Err(invalid("Give the job definition to create or edit.")),
        ("disable" | "delete", None) => {}
        ("disable" | "delete", Some(_)) => return Err(invalid("Disable and delete take no definition.")),
        _ => return Err(invalid("The action is create, edit, disable or delete.")),
    }
    Ok(())
}

fn definition_from(row: &tokio_postgres::Row) -> Result<Definition, Failure> {
    let recurrence: Option<serde_json::Value> = row.get(9);
    Ok(Definition { name: row.get(0), kind: row.get(1), interval_seconds: row.get(2), enabled: row.get(3), max_attempts: row.get(4), retry_seconds: row.get(5), projects: row.get(7),
        eps: row.get(8), recurrence: recurrence.map(serde_json::from_value).transpose()?,
        schedule_version: row.get(10), time_zone: row.get(11) })
}

const DEFINITION_COLUMNS: &str = "name, kind, interval_seconds, enabled, max_attempts, retry_seconds, revision, projects, eps_nodes, recurrence, schedule_version, time_zone";
const TS: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

use crate::authz::authorize_admin as require_admin;

pub(crate) async fn configured_zone(client: &impl tokio_postgres::GenericClient) -> Result<String, Failure> {
    let configured = match crate::settings::var_os("SAM_JOB_TIME_ZONE") {
        Some(zone) => Some(zone.into_string().map_err(|_| invalid("SAM_JOB_TIME_ZONE must be an IANA time zone name."))?),
        None => None,
    };
    client.query_opt(
        "SELECT name FROM pg_timezone_names WHERE name = COALESCE($1, current_setting('TimeZone'))",
        &[&configured],
).await?.map(|row| row.get(0)).ok_or_else(|| invalid(match &configured {
        Some(zone) => format!("SAM_JOB_TIME_ZONE is {zone:?}, which the database does not know as a time zone. Use an IANA name, such as America/Toronto."),
        None => "Configure SAM_JOB_TIME_ZONE (or the database TimeZone) with an IANA name, such as America/Toronto.".to_string(),
    }))
}

pub(crate) async fn check_server_zone(store: &Store) -> Result<String, Failure> {
    let client = store.pool().get().await?;
    configured_zone(&**client).await
}

async fn stage(tx: &Transaction<'_>, account: &Account, request: &JobRequest, lock: bool) -> Result<JobPreview, Failure> {
    require_job_admin(tx, account, lock).await?;
    validate(request)?;
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let row = tx.query_opt(&format!("SELECT {DEFINITION_COLUMNS}, to_char(next_due AT TIME ZONE 'UTC', {TS}) FROM sam_job_definitions WHERE job_id = $1{suffix}"), &[&request.job_id]).await?;
    let current: i64 = row.as_ref().map_or(0, |row| row.get(6));
    let before = row.as_ref().map(definition_from).transpose()?;
    if request.action == "create" {
        if before.is_some() { return Err(Failure::JobConflict(current)); }
        if request.expected_revision != 0 { return Err(invalid("A new job expects revision 0.")); }
        if tx.query_opt("SELECT 1 FROM sam_job_runs WHERE job_id = $1 LIMIT 1", &[&request.job_id]).await?.is_some() {
            return Err(invalid(format!("A job named {} already has a run log, which is kept after a delete, so its ID cannot be used again. Choose a new job ID.", request.job_id)));
        }
    } else {
        if before.is_none() { return Err(invalid(format!("There is no job {}.", request.job_id))); }
        if request.expected_revision != current { return Err(Failure::JobConflict(current)); }
    }
    if let Some(eps) = request.definition.as_ref().and_then(|d| d.eps.as_ref()) {
        for e in eps {
            let found = tx.query_opt("SELECT 1 FROM sam_migration_eps_nodes WHERE source_namespace || '/' || source_id = $1", &[e]).await?;
            if found.is_none() {
                return Err(invalid(format!("EPS node {e} does not exist on this server.")));
            }
        }
    }
    if let Some(projects) = request.definition.as_ref().and_then(|d| d.projects.as_ref()) {
        for p in projects {
            if tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1", &[p]).await?.is_none() {
                return Err(invalid(format!("Project {p} does not exist on this server.")));
            }
        }
    }
    if request.action == "edit" {
        refuse_if_active(tx, &request.job_id).await?;
    }
    let (mut after, mut effects) = match request.action.as_str() {
        "create" => {
            let after = request.definition.clone();
            (after, vec![format!("Creates job {} at revision 1.", request.job_id)])
        }
        "edit" => (request.definition.clone(), vec![format!("Changes job {} to revision {}.", request.job_id, current + 1)]),
        "disable" => {
            let mut after = before.clone();
            if let Some(after) = after.as_mut() { after.enabled = false; }
            (after, vec![format!("Stops job {} from firing. Runs already queued are cancelled and a running one is asked to stop.", request.job_id)])
        }
        _ => (None, vec![format!("Deletes job {}. Queued runs are cancelled, a running one is asked to stop and the log is kept.", request.job_id)]),
    };
    let mut next_due = None;
    if let Some(definition) = after.as_mut() {
        if request.definition.is_some() {
            (definition.schedule_version, definition.time_zone) =
                if before.is_none() || request.use_server_time_zone {
                    (2, configured_zone(tx).await?)
                } else {
                    let old = before.as_ref().ok_or(Failure::Invariant("Missing previous job definition."))?;
                    (old.schedule_version, old.time_zone.clone())
                };
            if request.use_server_time_zone {
                effects.push(format!("Uses server time zone {} for the reviewed schedule.", definition.time_zone));
            }
            if let Some(recurrence) = &definition.recurrence {
                let keep_due = before.as_ref().is_some_and(|old| {
                    old.recurrence == definition.recurrence && old.time_zone == definition.time_zone
                        && old.schedule_version == definition.schedule_version
                        && (old.enabled || !definition.enabled)
                });
                next_due = if keep_due {
                    row.as_ref().map(|row| row.get(12))
                } else {
                    let value = serde_json::to_value(recurrence)?;
                    let due: Option<String> = tx.query_one(&format!(
                        "SELECT to_char(sam_job_next_due($1, $2, transaction_timestamp()) AT TIME ZONE 'UTC', {TS})"
), &[&value, &definition.time_zone]).await?.get(0);
                    Some(due.ok_or(Failure::Invariant("A valid recurrence has no next occurrence."))?)
                };
            }
        }
    }
    let new_revision = after.as_ref().map(|_| current + 1);
    Ok(JobPreview { request: request.clone(), current_revision: current, new_revision, before, after, effects, next_due })
}

fn preview_digest(preview: &JobPreview) -> Result<String, Failure> {
    Ok(sam_domain::sha256(&serde_json::to_vec(preview)?))
}

impl Store {
    pub(crate) async fn preview_job(&self, account: &Account, request: &JobRequest) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        let preview = stage(&tx, account, request, false).await?;
        tx.commit().await?;
        let digest = preview_digest(&preview)?;
        let mut value = serde_json::to_value(&preview)?;
        value["preview_sha256"] = Value::String(digest);
        Ok(value)
    }

    pub(crate) async fn commit_job(&self, account: &Account, commit: &PreviewCommit<JobRequest>) -> Result<Value, Failure> {
        let request = &commit.request;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let preview = stage(&tx, account, request, true).await?;
        if preview_digest(&preview)? != commit.preview_sha256 { return Err(Failure::PreviewMismatch); }
        let id = request.job_id.as_str();
        match request.action.as_str() {
            "create" | "edit" => {
                let d = preview.after.as_ref().ok_or(Failure::Invariant("A validated job request lost its definition."))?;
                if request.action == "create" {
                    tx.execute(
                        "INSERT INTO sam_job_definitions (job_id, name, kind, interval_seconds, enabled, max_attempts, retry_seconds, revision, next_due, updated_by, projects)
                         VALUES ($1, $2, $3, $4, $5, $6, $7, 1, statement_timestamp() + make_interval(secs => $4::int), $8, $9)",
                        &[&id, &d.name, &d.kind, &d.interval_seconds, &d.enabled, &d.max_attempts, &d.retry_seconds, &account.id, &d.projects],
).await?;
                } else {
                    tx.execute(
                        "UPDATE sam_job_definitions SET name = $2, kind = $3, enabled = $5, max_attempts = $6, retry_seconds = $7,
                             next_due = CASE WHEN interval_seconds <> $4 OR (enabled = false AND $5) OR ($10 AND recurrence IS NOT NULL) THEN statement_timestamp() + make_interval(secs => $4::int) ELSE next_due END,
                             interval_seconds = $4, revision = revision + 1, updated_by = $8, updated_at = statement_timestamp(), projects = $9
                         WHERE job_id = $1",
                        &[&id, &d.name, &d.kind, &d.interval_seconds, &d.enabled, &d.max_attempts, &d.retry_seconds, &account.id, &d.projects, &d.recurrence.is_none()],
).await?;
                }
                let recurrence = d.recurrence.as_ref().map(serde_json::to_value).transpose()?;
                tx.execute(
                    "UPDATE sam_job_definitions SET eps_nodes = $2, recurrence = $3,
                         schedule_version = $4, time_zone = $5,
                         next_due = COALESCE($6::text::timestamptz, next_due) WHERE job_id = $1",
                    &[&id, &d.eps, &recurrence, &d.schedule_version, &d.time_zone, &preview.next_due],
).await?;
                if !d.enabled { stop_runs(&tx, id).await?; }
            }
            "disable" => {
                tx.execute("UPDATE sam_job_definitions SET enabled = false, revision = revision + 1, updated_by = $2, updated_at = statement_timestamp() WHERE job_id = $1", &[&id, &account.id]).await?;
                stop_runs(&tx, id).await?;
            }
            _ => {
                stop_runs(&tx, id).await?;
                tx.execute("DELETE FROM sam_job_definitions WHERE job_id = $1", &[&id]).await?;
            }
        }
        tx.commit().await?;
        let mut value = serde_json::to_value(&preview)?;
        value["saved"] = Value::Bool(true);
        Ok(value)
    }

    pub(crate) async fn list_jobs(&self, account: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        require_admin(&tx, account, false).await?;
        let row = tx.query_one(&format!(
            "SELECT COALESCE(jsonb_agg(to_jsonb(d) ORDER BY d.job_id), '[]'::jsonb) FROM (
               SELECT job_id, name, kind, interval_seconds, enabled, max_attempts, retry_seconds, revision, projects, eps_nodes AS eps, recurrence, schedule_version, time_zone,
                      to_char(next_due AT TIME ZONE time_zone, 'YYYY-MM-DD HH24:MI') AS next_due_local,
                      to_char(next_due AT TIME ZONE 'UTC', {TS}) AS next_due, updated_by,
                      (SELECT max(run_id) FROM sam_job_runs r WHERE r.job_id = j.job_id) AS last_run_id,
                      (SELECT to_char(max(r.started_at) AT TIME ZONE 'UTC', {TS}) FROM sam_job_runs r WHERE r.job_id = j.job_id) AS last_run
               FROM sam_job_definitions j) d"), &[]).await?;
        tx.commit().await?;
        let mut jobs: Value = row.get(0);
        for job in jobs.as_array_mut().ok_or(Failure::Invariant("Expected a list of job definitions."))? {
            let (Some(id), Some(kind)) = (job["job_id"].as_str(), job["kind"].as_str()) else {
                return Err(Failure::Invariant("A job definition is missing its ID or kind."));
            };
            job["detail_fields"] = serde_json::to_value(sam_commands::baseline_fields::service_definition_row(
                id, kind, job["last_run"].as_str(),
))?;
        }
        Ok(jobs)
    }

    pub(crate) async fn list_runs(&self, account: &Account, job: Option<&str>, limit: i64) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        require_admin(&tx, account, false).await?;
        let row = tx.query_one(&format!(
            "SELECT COALESCE(jsonb_agg(to_jsonb(r) ORDER BY r.run_id), '[]'::jsonb) FROM (
               SELECT {RUN_COLUMNS} FROM sam_job_runs WHERE ($1::text IS NULL OR job_id = $1)
               ORDER BY run_id DESC LIMIT $2) r"), &[&job, &limit.clamp(1, 500)]).await?;
        tx.commit().await?;
        let mut runs: Value = row.get(0);
        for run in runs.as_array_mut().ok_or(Failure::Invariant("Expected a list of job runs."))? {
            add_run_fields(run)?;
        }
        Ok(runs)
    }

    pub(crate) async fn inspect_run(&self, account: &Account, run_id: i64) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        require_admin(&tx, account, false).await?;
        let row = tx.query_opt(&format!("SELECT to_jsonb(r) FROM (SELECT {RUN_COLUMNS} FROM sam_job_runs WHERE run_id = $1) r"), &[&run_id]).await?;
        tx.commit().await?;
        let mut run = row.map(|row| row.get(0)).ok_or_else(|| invalid(format!("There is no run {run_id}.")))?;
        add_run_fields(&mut run)?;
        Ok(run)
    }

    pub(crate) async fn run_job_now(&self, account: &Account, job_id: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        require_admin(&tx, account, true).await?;
        tx.query_opt("SELECT 1 FROM sam_job_definitions WHERE job_id = $1 FOR UPDATE", &[&job_id]).await?
.ok_or_else(|| invalid(format!("There is no job {job_id}.")))?;
        refuse_if_active(&tx, job_id).await?;
        let run: i64 = tx.query_one(
            "INSERT INTO sam_job_runs (job_id, attempt, trigger, state, requested_by, schedule_version, time_zone)
             SELECT $1, 1, 'run-now', 'queued', $2, schedule_version, time_zone FROM sam_job_definitions
             WHERE job_id = $1 RETURNING run_id",
            &[&job_id, &account.id]).await?.get(0);
        tx.commit().await?;
        self.inspect_run_unchecked(run).await
    }

    pub(crate) async fn retry_run(&self, account: &Account, run_id: i64) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        require_admin(&tx, account, true).await?;
        let run = tx.query_opt("SELECT job_id, attempt, state FROM sam_job_runs WHERE run_id = $1 FOR UPDATE", &[&run_id]).await?
.ok_or_else(|| invalid(format!("There is no run {run_id}.")))?;
        let (job, attempt, state): (String, i32, String) = (run.get(0), run.get(1), run.get(2));
        if state != "failed" { return Err(invalid(format!("Run {run_id} is {state}. Only a failed run can be retried."))); }
        tx.query_opt("SELECT 1 FROM sam_job_definitions WHERE job_id = $1 FOR UPDATE", &[&job]).await?
.ok_or_else(|| invalid(format!("Job {job} was deleted, so its run cannot be retried.")))?;
        refuse_if_active(&tx, &job).await?;
        let new: i64 = tx.query_one(
            "INSERT INTO sam_job_runs (job_id, attempt, trigger, state, requested_by, retry_of, schedule_version, time_zone, scheduled_for)
             SELECT $1, $2, 'retry', 'queued', $3, $4, schedule_version, time_zone, scheduled_for
             FROM sam_job_runs WHERE run_id = $4 RETURNING run_id",
            &[&job, &(attempt + 1), &account.id, &run_id]).await?.get(0);
        tx.commit().await?;
        self.inspect_run_unchecked(new).await
    }

    pub(crate) async fn cancel_run(&self, account: &Account, run_id: i64) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        require_admin(&tx, account, true).await?;
        let state: String = tx.query_opt("SELECT state FROM sam_job_runs WHERE run_id = $1 FOR UPDATE", &[&run_id]).await?
.ok_or_else(|| invalid(format!("There is no run {run_id}.")))?.get(0);
        match state.as_str() {
            "queued" => { tx.execute("UPDATE sam_job_runs SET state = 'cancelled', finished_at = statement_timestamp(), cancel_requested = true, error = 'Cancelled before it started.' WHERE run_id = $1", &[&run_id]).await?; }
            "running" => { tx.execute("UPDATE sam_job_runs SET cancel_requested = true WHERE run_id = $1", &[&run_id]).await?; }
            other => return Err(invalid(format!("Run {run_id} already finished ({other}).")))
        }
        tx.commit().await?;
        self.inspect_run_unchecked(run_id).await
    }

    async fn inspect_run_unchecked(&self, run_id: i64) -> Result<Value, Failure> {
        let client = self.pool().get().await?;
        let row = client.query_one(&format!("SELECT to_jsonb(r) FROM (SELECT {RUN_COLUMNS} FROM sam_job_runs WHERE run_id = $1) r"), &[&run_id]).await?;
        let mut run = row.get(0);
        add_run_fields(&mut run)?;
        Ok(run)
    }

    pub(crate) async fn set_admin(&self, account: &str, grant: bool) -> Result<(), Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
        let deleted = tx.query_opt("SELECT deleted_at IS NOT NULL FROM sam_accounts WHERE account_id = $1", &[&account]).await?
.map(|row| row.get::<_, bool>(0));
        if deleted == Some(true) || (grant && deleted.is_none()) {
            return Err(invalid(format!("There is no current SAM account {account}.")));
        }
        if grant {
            crate::seats::require_admin_allowed(&tx, account).await?;
            tx.execute("INSERT INTO sam_admins (account_id) VALUES ($1) ON CONFLICT DO NOTHING", &[&account]).await?;
        } else {
            tx.execute("DELETE FROM sam_admins WHERE account_id = $1", &[&account]).await?;
        }
        tx.execute("UPDATE sam_accounts SET revision = revision + 1 WHERE account_id = $1", &[&account]).await?;
        tx.commit().await?;
        Ok(())
    }
}

fn add_run_fields(run: &mut Value) -> Result<(), Failure> {
    let (Some(id), Some(submitted)) = (run["run_id"].as_i64(), run["queued_at"].as_str()) else {
        return Err(Failure::Invariant("A job run is missing its ID or submission time."));
    };
    run["detail_fields"] = serde_json::to_value(sam_commands::baseline_fields::service_run_row(
        &id.to_string(), submitted, run["requested_by"].as_str(),
))?;
    Ok(())
}

const RUN_COLUMNS: &str = "run_id, job_id, attempt, trigger, state,
    to_char(queued_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS queued_at,
    to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS started_at,
    to_char(finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS finished_at,
    schedule_version, time_zone,
    to_char(scheduled_for AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS scheduled_for,
    to_char(scheduled_for AT TIME ZONE time_zone, 'YYYY-MM-DD HH24:MI') AS scheduled_for_local,
    error, artifact, cancel_requested, requested_by, retry_of";

/// Load the identity that owns a job. Commit still checks the live account and job rights.
pub(crate) async fn job_owner(store: &Store, run_id: i64) -> Result<Option<(String, [u8; 32])>, Failure> {
    let client = store.pool().get().await?;
    let row = client.query_opt(
        "SELECT a.account_id, a.token_digest FROM sam_job_runs r
         JOIN sam_job_definitions d USING (job_id)
         JOIN sam_accounts a ON a.account_id = d.updated_by
         WHERE r.run_id = $1 AND NOT a.disabled AND a.token_digest IS NOT NULL", &[&run_id],
).await?;
    row.map(|row| {
        let digest = row.get::<_, Vec<u8>>(1).try_into()
.map_err(|_| Failure::Invariant("The job owner's account digest has an invalid length."))?;
        Ok((row.get(0), digest))
    }).transpose()
}

/// A run previews the same calculation it commits. Hold the definition and
/// run through the final save so edits or cancellation cannot slip past the check.
pub(crate) async fn commit_project_result<F>(
    store: &Store,
    run_id: i64,
    account: &Account,
    project: &str,
    stage: F,
) -> Result<(), String>
where
    F: Fn(sam_commands::lan::ProjectRevision) -> Result<(sam_domain::workspace::ProjectState, bool), String>
        + Clone + Send + 'static,
{
    use crate::store::ProjectAccess;
    let current = store.load(project, account, ProjectAccess::Write).await.map_err(|e| e.to_string())?.project;
    let expected = current.revision;
    let preview_stage = stage.clone();
    let preview = tokio::task::spawn_blocking(move || preview_stage(current))
.await.map_err(|e| e.to_string())??;
    let approved = serde_json::to_vec(&preview).map_err(|e| e.to_string())?;

    async {
        let mut client = store.pool().get().await?;
        let tx = client.transaction().await?;
        require_job_admin(&tx, account, true).await?;
        let owner = tx.query_opt(
            "SELECT d.updated_by FROM sam_job_definitions d JOIN sam_job_runs r USING (job_id)
             WHERE r.run_id = $1 FOR SHARE OF d", &[&run_id],
).await?.ok_or_else(|| invalid("The job definition is gone."))?;
        if owner.get::<_, String>(0) != account.id {
            return Err(Failure::PreviewMismatch);
        }
        let running = tx.query_opt(
            "SELECT 1 FROM sam_job_runs WHERE run_id = $1 AND state = 'running' AND NOT cancel_requested FOR UPDATE",
            &[&run_id],
).await?.is_some();
        if !running {
            return Err(invalid("The run is no longer active."));
        }
        let current = Store::load_in(&tx, project, account, ProjectAccess::Write).await?.project;
        if current.revision != expected {
            return Err(Failure::Conflict(current.revision));
        }
        let result = tokio::task::spawn_blocking(move || stage(current)).await
.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        if serde_json::to_vec(&result)? != approved {
            return Err(Failure::PreviewMismatch);
        }
        Store::save_in(&tx, project, account, expected, result.0, result.1).await?;
        tx.commit().await?;
        Ok(())
    }.await.map_err(|e: Failure| e.to_string())
}

async fn require_job_admin(tx: &Transaction<'_>, account: &Account, lock: bool) -> Result<(), Failure> {
    if lock {
        // The fallback global privilege check reads this revision.
        tx.query_opt("SELECT 1 FROM sam_global_security WHERE only_row FOR SHARE", &[]).await?;
    }
    require_admin(tx, account, lock).await
}

async fn refuse_if_active(tx: &Transaction<'_>, job_id: &str) -> Result<(), Failure> {
    if let Some(row) = tx.query_opt("SELECT run_id, state FROM sam_job_runs WHERE job_id = $1 AND state IN ('queued', 'running') ORDER BY run_id LIMIT 1", &[&job_id]).await? {
        let (run, state): (i64, String) = (row.get(0), row.get(1));
        return Err(invalid(format!("Run {run} of {job_id} is already {state}. Wait for it or cancel it first.")));
    }
    Ok(())
}

/// A disabled or deleted job stops: queued runs are cancelled and a running one is asked to stop.
async fn stop_runs(tx: &Transaction<'_>, job_id: &str) -> Result<(), Failure> {
    tx.execute("UPDATE sam_job_runs SET state = 'cancelled', finished_at = statement_timestamp(), cancel_requested = true, error = 'The job was disabled or deleted before this run started.' WHERE job_id = $1 AND state = 'queued'", &[&job_id]).await?;
    tx.execute("UPDATE sam_job_runs SET cancel_requested = true WHERE job_id = $1 AND state = 'running'", &[&job_id]).await?;
    Ok(())
}

/// A run that was in progress when the listener stopped cannot continue. Mark it failed in plain words and
/// queue the usual bounded retry. Partial backup folders it left are removed by the caller.
pub(crate) async fn recover_interrupted(store: &Store) -> Result<u64, Failure> {
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    let rows = tx.query(
        "UPDATE sam_job_runs SET state = 'failed', finished_at = statement_timestamp(),
             error = 'The server stopped while this run was in progress. No backup from this run was kept.'
         WHERE state = 'running' RETURNING run_id, job_id, attempt", &[]).await?;
    let mut count = 0;
    for row in &rows {
        count += 1;
        enqueue_retry(&tx, row.get(0), row.get(1), row.get(2)).await?;
    }
    tx.commit().await?;
    Ok(count)
}

async fn enqueue_retry(tx: &Transaction<'_>, run_id: i64, job_id: &str, attempt: i32) -> Result<(), Failure> {
    tx.execute(
        "INSERT INTO sam_job_runs (job_id, attempt, trigger, state, not_before, retry_of, schedule_version, time_zone, scheduled_for)
         SELECT $1, $2 + 1, 'retry', 'queued', statement_timestamp() + make_interval(secs => d.retry_seconds), $3,
                r.schedule_version, r.time_zone, r.scheduled_for
         FROM sam_job_definitions d JOIN sam_job_runs r USING (job_id)
         WHERE d.job_id = $1 AND r.run_id = $3 AND d.enabled AND d.max_attempts > $2",
        &[&job_id, &attempt, &run_id]).await?;
    Ok(())
}

pub(crate) struct Runner {
    pub(crate) store: Store,
    pub(crate) backup_dir: Option<PathBuf>,
    pub(crate) xer_export_dir: Option<PathBuf>,
    pub(crate) report_export_dir: Option<PathBuf>,
    pub(crate) tick: Duration,
}

impl Runner {
    pub(crate) async fn run(self) {
        loop {
            if let Err(error) = self.tick_once().await { crate::logging::problem(&format!("SAM job runner: {error}")); }
            tokio::time::sleep(self.tick).await;
        }
    }

    async fn tick_once(&self) -> Result<(), Failure> {
        self.fire_due().await?;
        while let Some(next) = self.claim().await? {
            let Some((run_id, job_id, attempt)) = next else { continue };
            let store = self.store.clone();
            let dir = self.backup_dir.clone();
            let export_dir = self.xer_export_dir.clone();
            let report_dir = self.report_export_dir.clone();
            tokio::spawn(async move {
                let work = tokio::spawn({ let store = store.clone(); async move { execute(&store, dir, export_dir, report_dir, run_id).await } });
                let outcome = match work.await {
                    Ok(outcome) => outcome,
                    Err(_) => Outcome::Failed("The job stopped unexpectedly. No backup from this run was kept.".into()),
                };
                if let Err(error) = finish(&store, run_id, &job_id, attempt, outcome).await { crate::logging::problem(&format!("SAM job runner: {error}")); }
            });
        }
        Ok(())
    }

    async fn fire_due(&self) -> Result<(), Failure> {
        let client = self.store.pool().get().await?;
        client.execute(
            "WITH due AS (
                 SELECT job_id, next_due, schedule_version, time_zone FROM sam_job_definitions d
                 WHERE enabled AND next_due <= statement_timestamp()
                   AND NOT EXISTS (SELECT 1 FROM sam_job_runs r WHERE r.job_id = d.job_id AND r.state IN ('queued', 'running'))
                 FOR UPDATE SKIP LOCKED),
             fired AS (
                 INSERT INTO sam_job_runs (job_id, attempt, trigger, state, scheduled_for, schedule_version, time_zone)
                 SELECT job_id, 1, 'schedule', 'queued', next_due, schedule_version, time_zone FROM due RETURNING job_id
)
             UPDATE sam_job_definitions d SET next_due =
                 CASE WHEN d.recurrence IS NULL THEN statement_timestamp() + make_interval(secs => d.interval_seconds)
                      ELSE sam_job_next_due(d.recurrence, d.time_zone, statement_timestamp()) END
             FROM fired WHERE d.job_id = fired.job_id", &[]).await?;
        Ok(())
    }

    /// `Some(None)` is a queued run that was dropped because its job is gone or disabled.
    async fn claim(&self) -> Result<Option<Option<(i64, String, i32)>>, Failure> {
        let mut client = self.store.pool().get().await?;
        let tx = client.transaction().await?;
        let Some(row) = tx.query_opt(
            "SELECT run_id, job_id, attempt, trigger FROM sam_job_runs WHERE state = 'queued' AND not_before <= statement_timestamp()
             ORDER BY run_id LIMIT 1 FOR UPDATE SKIP LOCKED", &[]).await? else { return Ok(None) };
        let (run_id, job_id, attempt, trigger): (i64, String, i32, String) = (row.get(0), row.get(1), row.get(2), row.get(3));
        let usable: Option<bool> = tx.query_opt("SELECT enabled FROM sam_job_definitions WHERE job_id = $1", &[&job_id]).await?.map(|r| r.get(0));
        if usable.is_none() || (usable == Some(false) && trigger != "run-now") {
            tx.execute("UPDATE sam_job_runs SET state = 'cancelled', finished_at = statement_timestamp(), cancel_requested = true, error = 'The job was disabled or deleted before this run started.' WHERE run_id = $1", &[&run_id]).await?;
            tx.commit().await?;
            return Ok(Some(None));
        }
        tx.execute("UPDATE sam_job_runs SET state = 'running', started_at = statement_timestamp() WHERE run_id = $1", &[&run_id]).await?;
        tx.commit().await?;
        Ok(Some(Some((run_id, job_id, attempt))))
    }
}

enum Outcome {
    Done(String),
    Cancelled,
    Failed(String),
}

async fn execute(store: &Store, dir: Option<PathBuf>, export_dir: Option<PathBuf>, report_dir: Option<PathBuf>, run_id: i64) -> Outcome {
    let kind: Result<String, Failure> = async {
        let client = store.pool().get().await?;
        let row = client.query_one("SELECT d.kind FROM sam_job_runs r JOIN sam_job_definitions d USING (job_id) WHERE r.run_id = $1", &[&run_id]).await?;
        Ok(row.get(0))
    }.await;
    match kind {
        Ok(kind) if kind == "shared-backup" => {
            let Some(dir) = dir else {
                return Outcome::Failed("This server has no backup folder. Set SAM_BACKUP_DIR for the server and retry.".into());
            };
            match backup::write_backup(store, &dir, run_id).await {
                Ok(name) => match backup::after_backup(&dir, &name) {
                    Ok(note) => Outcome::Done(note),
                    Err(message) => Outcome::Failed(message),
                },
                Err(BackupError::Cancelled) => Outcome::Cancelled,
                Err(BackupError::Failed(message)) => Outcome::Failed(message),
            }
        }
        Ok(kind) if crate::summarize_job::is_summarize_kind(&kind) => match crate::summarize_job::run(store, run_id, &kind).await {
            crate::summarize_job::Result::Done(note) => Outcome::Done(note),
            crate::summarize_job::Result::Cancelled => Outcome::Cancelled,
            crate::summarize_job::Result::Failed(message) => Outcome::Failed(message),
        },
        Ok(kind) if kind == "xer-export" => match crate::xer_export_job::run(store, export_dir, run_id).await {
            crate::xer_export_job::Result::Done(note) => Outcome::Done(note),
            crate::xer_export_job::Result::Cancelled => Outcome::Cancelled,
            crate::xer_export_job::Result::Failed(message) => Outcome::Failed(message),
        },
        Ok(kind) if crate::project_jobs::is_kind(&kind) => match crate::project_jobs::run(store, run_id, &kind).await {
            crate::project_jobs::Result::Done(note) => Outcome::Done(note),
            crate::project_jobs::Result::Cancelled => Outcome::Cancelled,
            crate::project_jobs::Result::Failed(error) => Outcome::Failed(error),
        },
        Ok(kind) if kind == "report-export" => match crate::report_export_job::run(store, report_dir, run_id).await {
            crate::report_export_job::Result::Done(note) => Outcome::Done(note),
            crate::report_export_job::Result::Cancelled => Outcome::Cancelled,
            crate::report_export_job::Result::Failed(message) => Outcome::Failed(message),
        },
        Ok(kind) => Outcome::Failed(format!("This server does not run {kind} jobs.")),
        Err(_) => Outcome::Failed("The job definition was deleted while its run started.".into()),
    }
}

async fn finish(store: &Store, run_id: i64, job_id: &str, attempt: i32, outcome: Outcome) -> Result<(), Failure> {
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    match outcome {
        Outcome::Done(name) => {
            tx.execute("UPDATE sam_job_runs SET state = 'succeeded', finished_at = statement_timestamp(), artifact = $2 WHERE run_id = $1", &[&run_id, &name]).await?;
        }
        Outcome::Cancelled => {
            tx.execute("UPDATE sam_job_runs SET state = 'cancelled', finished_at = statement_timestamp(), error = 'Cancelled while running. No backup from this run was kept.' WHERE run_id = $1", &[&run_id]).await?;
        }
        Outcome::Failed(message) => {
            tx.execute("UPDATE sam_job_runs SET state = 'failed', finished_at = statement_timestamp(), error = $2 WHERE run_id = $1", &[&run_id, &message]).await?;
            enqueue_retry(&tx, run_id, job_id, attempt).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(action: &str, definition: Option<Definition>) -> JobRequest {
        JobRequest { action: action.into(), job_id: "nightly".into(), expected_revision: 0, definition, use_server_time_zone: false }
    }
    fn good() -> Definition {
        Definition { name: "Nightly".into(), kind: "shared-backup".into(), interval_seconds: 3600, enabled: true, max_attempts: 3, retry_seconds: 30, projects: None, eps: None, recurrence: None, schedule_version: 1, time_zone: utc_zone() }
    }

    #[test]
    fn limits_accept_the_largest_valid_value_and_refuse_the_next() {
        let with = |f: &dyn Fn(&mut Definition)| { let mut d = good(); f(&mut d); validate(&request("create", Some(d))) };
        assert!(with(&|d| d.interval_seconds = 5).is_ok());
        assert!(with(&|d| d.interval_seconds = 4).is_err());
        assert!(with(&|d| d.interval_seconds = 31_536_000).is_ok());
        assert!(with(&|d| d.interval_seconds = 31_536_001).is_err());
        assert!(with(&|d| d.max_attempts = 5).is_ok());
        assert!(with(&|d| d.max_attempts = 6).is_err());
        assert!(with(&|d| d.max_attempts = 0).is_err());
        assert!(with(&|d| d.retry_seconds = 86_400).is_ok());
        assert!(with(&|d| d.retry_seconds = 86_401).is_err());
        assert!(with(&|d| d.name = "x".repeat(120)).is_ok());
        assert!(with(&|d| d.name = "x".repeat(121)).is_err());
        assert!(with(&|d| d.name = " padded".into()).is_err());
        assert!(with(&|d| d.kind = "xer-export".into()).is_ok());
        assert!(with(&|d| d.kind = "xer_export".into()).is_err());
        assert!(with(&|d| d.kind = "report-export".into()).is_ok());
        assert!(with(&|d| d.kind = "report_export".into()).is_err());
    }

    #[test]
    fn action_and_definition_must_agree_and_ids_are_plain() {
        assert!(validate(&request("create", None)).is_err());
        assert!(validate(&request("disable", Some(good()))).is_err());
        assert!(validate(&request("delete", None)).is_ok());
        assert!(validate(&request("rename", None)).is_err());
        let mut bad = request("delete", None);
        for id in ["", "-x", "a b", &"a".repeat(65)] { bad.job_id = id.into(); assert!(validate(&bad).is_err(), "{id}"); }
        bad.job_id = "a".repeat(64);
        assert!(validate(&bad).is_ok());
    }

    #[test]
    fn preview_identity_changes_with_any_field() {
        let make = |name: &str| JobPreview { request: request("create", Some(good())), current_revision: 0, new_revision: Some(1), before: None,
            after: Some(Definition { name: name.into(), ..good() }), effects: vec![], next_due: None };
        assert_eq!(preview_digest(&make("A")).unwrap(), preview_digest(&make("A")).unwrap());
        assert_ne!(preview_digest(&make("A")).unwrap(), preview_digest(&make("B")).unwrap());
    }

    #[test]
    fn service_run_metadata_keeps_queue_time_and_unset_initiator() {
        let mut run = serde_json::json!({
            "run_id": 7, "queued_at": "2026-11-21T11:00:00.000Z",
            "started_at": "2026-11-21T11:30:00.000Z", "requested_by": null
        });
        add_run_fields(&mut run).unwrap();
        let fields = &run["detail_fields"]["fields"];
        assert_eq!(fields["dd12.service_submitted"]["value"], "2026-11-21T11:00:00.000Z");
        assert!(fields["dd12.detail_initiator"].is_null());
        run["requested_by"] = serde_json::json!("operator");
        add_run_fields(&mut run).unwrap();
        assert_eq!(run["detail_fields"]["fields"]["dd12.detail_initiator"]["value"], "operator");
    }

    #[tokio::test]
    async fn recurrence_reopens_with_one_instant_in_a_gap_or_fold() {
        let mut definition = good();
        definition.recurrence = Some(Recurrence { every: "daily".into(), at: "02:30".into(), days: vec![], day: None });
        let spring = serde_json::to_value(definition.recurrence.as_ref().unwrap()).unwrap();
        definition.recurrence.as_mut().unwrap().at = "01:30".into();
        let fall = serde_json::to_value(definition.recurrence.as_ref().unwrap()).unwrap();
        for (recurrence, start, due, following) in [
            (&spring, "2026-03-08T05:00:00Z", "2026-03-08T07:30:00Z", "2026-03-09T06:30:00Z"),
            (&fall, "2026-11-01T04:00:00Z", "2026-11-01T06:30:00Z", "2026-11-02T06:30:00Z"),
        ] {
            for (after, expected) in [(start, due), (due, following)] {
                let Some(store) = Store::connect_test_database().await else { return };
                let client = store.pool().get().await.unwrap();
                let matched: bool = client.query_one(
                    "SELECT sam_job_next_due($1, 'America/Toronto', $2::text::timestamptz) = $3::text::timestamptz",
                    &[recurrence, &after, &expected],
).await.unwrap().get(0);
                assert!(matched, "After {after}, expected {expected}");
            }
        }
    }

    #[tokio::test]
    async fn legacy_job_due_is_preserved_and_conversion_checks_review_revision_and_permission() {
        let Some(store) = Store::connect_test_database().await else { return };
        let id = format!("zone-test-{}", std::process::id());
        store.provision_account(&id, [0x57; 32]).await.unwrap();
        store.set_admin(&id, true).await.unwrap();
        let account = store.account([0x57; 32]).await.unwrap();
        let client = store.pool().get().await.unwrap();
        let mut definition = good();
        definition.enabled = false;
        definition.recurrence = Some(Recurrence { every: "weekly".into(), at: "01:30".into(), days: vec![1], day: None });
        let recurrence = serde_json::to_value(&definition.recurrence).unwrap();
        client.execute(
            "INSERT INTO sam_job_definitions
                (job_id, name, kind, interval_seconds, enabled, max_attempts, retry_seconds, revision, next_due, updated_by, recurrence)
             VALUES ($1, 'Legacy', 'shared-backup', 3600, false, 3, 30, 1, '2026-11-02T01:30:00Z', $1, $2)",
            &[&id, &recurrence],
).await.unwrap();

        let mut edit = JobRequest {
            action: "edit".into(), job_id: id.clone(), expected_revision: 1,
            definition: Some(definition), use_server_time_zone: false,
        };
        let preview = store.preview_job(&account, &edit).await.unwrap();
        assert_eq!(preview["after"]["schedule_version"], 1);
        assert_eq!(preview["next_due"], "2026-11-02T01:30:00.000Z");
        let original = PreviewCommit { request: edit.clone(), preview_sha256: preview["preview_sha256"].as_str().unwrap().to_owned() };

        edit.use_server_time_zone = true;
        let preview = store.preview_job(&account, &edit).await.unwrap();
        assert_eq!(preview["after"]["schedule_version"], 2);
        let approved = PreviewCommit { request: edit.clone(), preview_sha256: preview["preview_sha256"].as_str().unwrap().to_owned() };
        let mismatch = PreviewCommit { request: edit, preview_sha256: original.preview_sha256 };
        assert!(matches!(store.commit_job(&account, &mismatch).await, Err(Failure::PreviewMismatch)));
        store.set_admin(&id, false).await.unwrap();
        assert!(matches!(store.commit_job(&account, &approved).await, Err(Failure::AdminRequired)));
        store.set_admin(&id, true).await.unwrap();
        let saved = store.commit_job(&account, &approved).await.unwrap();
        assert_eq!(saved["after"], preview["after"]);
        assert_eq!(saved["next_due"], preview["next_due"]);
        assert!(matches!(store.commit_job(&account, &approved).await, Err(Failure::JobConflict(2))));

        let reopened = Store::connect_test_database().await.unwrap().list_jobs(&account).await.unwrap();
        let saved_row = reopened.as_array().unwrap().iter().find(|row| row["job_id"] == id).unwrap();
        assert_eq!(saved_row["time_zone"], saved["after"]["time_zone"]);
        assert_eq!(saved_row["next_due"], saved["next_due"]);
        let fields = &saved_row["detail_fields"]["fields"];
        assert_eq!(fields["dd12.service_type"]["value"], "shared-backup");
        assert!(fields["dd12.last_run"].is_null());
        client.execute("DELETE FROM sam_job_definitions WHERE job_id = $1", &[&id]).await.unwrap();
        client.execute("DELETE FROM sam_admins WHERE account_id = $1", &[&id]).await.unwrap();
        client.execute("DELETE FROM sam_accounts WHERE account_id = $1", &[&id]).await.unwrap();
    }

}
