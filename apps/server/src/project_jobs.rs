//! Schedule and Apply Actuals jobs (CONTROLS-014): two of the standard Job Services types on SAM's
//! server. A `schedule` job schedules each project in its scope with the reviewed Schedule (the same staging
//! the schedule route runs); an `apply-actuals` job applies actuals up to the run's local start time (to the
//! hour in the stored job zone) with the reviewed Apply Actuals change, then schedules when the project schedules automatically.
//! Each project is saved with the ordinary revision-checked save as the administrator who last set the job
//! up, so a project that administrator cannot edit, that moved meanwhile or that the command refuses is
//! skipped with its reason in the run log and nothing is written for it.
use crate::{authz::{Need, Privilege}, error::Failure, store::{Account, Store}};

pub(crate) const KINDS: [&str; 2] = ["schedule", "apply-actuals"];

pub(crate) fn is_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

pub(crate) enum Result {
    Done(String),
    Cancelled,
    Failed(String),
}

fn job_account(id: String, token_digest: [u8; 32], kind: &str) -> Account {
    let (privilege, because) = if kind == "schedule" {
        (Privilege::Schedule, "a scheduled Schedule job saves new dates in the project")
    } else {
        (Privilege::EditActivities, "a scheduled Apply Actuals job saves progress in the project")
    };
    let mut also = vec![(privilege, because.into())];
    if kind == "apply-actuals" {
        also.push((Privilege::Schedule, "Apply Actuals can change the scheduling data date".into()));
    }
    Account {
        id,
        token_digest,
        need: Need::Project(privilege),
        global: Some("edit_job_services"),
        also,
        also_items: Vec::new(),
        resources: Vec::new(),
    }
}

pub(crate) async fn run(store: &Store, run_id: i64, kind: &str) -> Result {
    match run_inner(store, run_id, kind).await {
        Ok(result) => result,
        Err(error) => Result::Failed(error.to_string()),
    }
}

async fn run_inner(store: &Store, run_id: i64, kind: &str) -> std::result::Result<Result, Failure> {
    let runner = crate::jobs::job_owner(store, run_id).await?;
    let (projects, started, zone) = {
        let client = store.pool().get().await?;
        let projects = client
.query(
                crate::jobs::SCOPED_PROJECTS,
                &[&run_id],
)
.await?;
        let start = client.query_one(
            "SELECT to_char(date_trunc('hour', started_at AT TIME ZONE time_zone), 'YYYY-MM-DD HH24:MI'),
                    time_zone FROM sam_job_runs WHERE run_id = $1",
            &[&run_id],
).await?;
        let started: String = start.get(0);
        let zone: String = start.get(1);
        (projects, started, zone)
    };
    let Some((id, digest)) = runner else {
        return Ok(Result::Failed("The administrator who last set this job up is no longer an enabled account. Edit the job so an enabled administrator owns it.".into()));
    };
    let account = job_account(id, digest, kind);
    let (mut done, mut skipped, mut first_skip) = (0usize, 0usize, None::<String>);
    for row in projects {
        let id: String = row.get(0);
        let cancelled: bool = store.pool().get().await?.query_one("SELECT cancel_requested FROM sam_job_runs WHERE run_id = $1", &[&run_id]).await?.get(0);
        if cancelled {
            return Ok(Result::Cancelled);
        }
        match one(store, run_id, &account, &id, kind, &started).await {
            Ok(()) => done += 1,
            Err(reason) => {
                skipped += 1;
                first_skip.get_or_insert_with(|| format!("{id}: {}", reason.chars().take(400).collect::<String>()));
            }
        }
    }
    let what = if kind == "schedule" { "Scheduled".to_string() } else { format!("Applied actuals up to {started} {zone} on") };
    let mut note = format!("{what} {done} project(s); skipped {skipped}.");
    if let Some(first) = first_skip {
        note.push_str(&format!(" First skipped: {first}"));
    }
    Ok(Result::Done(note))
}

async fn one(store: &Store, run_id: i64, account: &Account, id: &str, kind: &str, data_date: &str) -> std::result::Result<(), String> {
    let kind = kind.to_owned();
    let data_date = data_date.to_owned();
    crate::jobs::commit_project_result(store, run_id, account, id, move |current| {
        let state = if kind == "schedule" {
            let request = sam_commands::lan::ScheduleRequest { expected_revision: current.revision, edit: None, data_date: None, options: None };
            sam_commands::lan::schedule_project(current, request, Default::default())?
        } else {
            let request = sam_commands::activity_network::Request {
                expected_revision: current.revision,
                changes: vec![sam_commands::activity_network::Change::ApplyActuals { data_date: data_date.clone() }],
                schedule: false,
            };
            let mut session = sam_commands::activity_network::stage(current, &request)?;
            if session.document().settings.automatic_scheduling {
                session.schedule().map_err(|e| e.to_string())?;
            }
            session.state().clone()
        };
        Ok((state, true))
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::ProjectAccess;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    #[tokio::test]
    async fn job_schedule_uses_compat_and_checks_result_and_schedule_access_before_saving() {
        let Ok(url) = std::env::var("SAM_TEST_DATABASE_URL") else { return };
        let store = Store::connect(&url).unwrap();
        let pid = std::process::id();
        let project = format!("E3JOB{pid}");
        let owner = format!("e3-job-owner-{pid}");
        let job = format!("e3-job-{pid}");
        let mut digest = [0xe3; 32];
        digest[..4].copy_from_slice(&pid.to_le_bytes());
        store.provision_account(&owner, digest).await.unwrap();
        store.set_admin(&owner, true).await.unwrap();
        let account = job_account(owner.clone(), digest, "schedule");
        let mut doc = sam_commands::new_document(&project, &project, "2027-01-04 08:00").unwrap();
        doc.input.project.must_finish_by = Some("2027-01-04 12:00".into());
        let mut draft = sam_commands::Session::new(doc).unwrap();
        draft.execute(sam_commands::Command::UpsertActivity {
            previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 8,
        }).unwrap();
        store.seed(draft.state().clone()).await.unwrap();
        store.set_profile(&project, &owner, "Editor").await.unwrap();
        let client = store.pool().get().await.unwrap();
        client.execute(
            "INSERT INTO sam_job_definitions
                (job_id, name, kind, interval_seconds, enabled, max_attempts, retry_seconds, revision, next_due, updated_by)
             VALUES ($1, 'E3 Schedule', 'schedule', 3600, true, 1, 30, 1, statement_timestamp(), $2)",
            &[&job, &owner],
).await.unwrap();
        let run_id: i64 = client.query_one(
            "INSERT INTO sam_job_runs (job_id, attempt, trigger, state, started_at, scheduled_for)
             VALUES ($1, 1, 'run-now', 'running', statement_timestamp(), statement_timestamp()) RETURNING run_id",
            &[&job],
).await.unwrap().get(0);

        let attempts = Arc::new(AtomicUsize::new(0));
        let different = move |current: sam_commands::lan::ProjectRevision| {
            let request = sam_commands::lan::ScheduleRequest {
                expected_revision: current.revision, edit: None, data_date: None, options: None,
            };
            let mut result = sam_commands::lan::schedule_project(current, request, Default::default())?;
            if attempts.fetch_add(1, Ordering::SeqCst) != 0 {
                result.document.name.push_str(" changed after preview");
            }
            Ok((result, true))
        };
        assert!(crate::jobs::commit_project_result(&store, run_id, &account, &project, different).await.is_err());
        store.set_profile(&project, &owner, "Viewer").await.unwrap();
        assert!(one(&store, run_id, &account, &project, "schedule", "").await.is_err());
        let original = store.load(&project, &account, ProjectAccess::VisibleRead).await.unwrap().project;
        assert_eq!(original.revision, 1);
        assert!(original.state.calculation.is_none());
        store.set_profile(&project, &owner, "Editor").await.unwrap();
        one(&store, run_id, &account, &project, "schedule", "").await.unwrap();
        let saved = store.load(&project, &account, ProjectAccess::VisibleRead).await.unwrap().project;
        assert_eq!(saved.revision, 2);
        let calculation = saved.state.calculation.unwrap();
        assert_eq!(calculation.activities[0].values["total_float_hr_cnt"], "-4");
    }
}
