//! The scheduled summarize job (CONTROLS-011 part 1, SAM-only; this is not the standard licensed Job Services mode).
//!
//! A `summarize-<period>` job summarizes every shared project that the administrator who last set the job up
//! can edit, using exactly the reviewed Summarize command (`sam_commands::summaries::stage`) and the ordinary
//! revision-checked save. A project that cannot be summarized (no current saved calculation, retained
//! source, a summary record this build does not recognize, a period the usage spreadsheet refuses, a
//! revision that moved) is skipped with its reason in the run log; nothing is written for it. The standard
//! Summarize Projects service refresh is not established for standalone Professional, so no parity is claimed.
use crate::{authz::{Need, Privilege}, error::Failure, store::{Account, Store}};
use sam_commands::summaries;

/// Job kinds this module runs. The kind names the period, so no job parameter column is needed.
pub(crate) const KINDS: [&str; 5] = ["summarize-totals", "summarize-week", "summarize-month", "summarize-quarter", "summarize-year"];

pub(crate) fn is_summarize_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// The period a `summarize-` job stores.
pub(crate) fn period_of(kind: &str) -> Option<&'static str> {
    KINDS.iter().find(|k| **k == kind).map(|k| &k["summarize-".len()..])
}

/// Longest run-log text kept for the first skipped project.
const SKIP_NOTE_CHARS: usize = 400;

pub(crate) enum Result {
    Done(String),
    Cancelled,
    Failed(String),
}

fn job_account(id: String, token_digest: [u8; 32]) -> Account {
    Account {
        id,
        token_digest,
        need: Need::Project(Privilege::EditActivities),
        global: Some("edit_job_services"),
        also: vec![(Privilege::EditActivities, "a scheduled summarization stores a summary in the project".into())],
        also_items: Vec::new(),
        resources: Vec::new(),
        guest: None,
    }
}

fn clip(text: &str) -> String {
    let mut out: String = text.chars().take(SKIP_NOTE_CHARS).collect();
    if text.chars().count() > SKIP_NOTE_CHARS {
        out.push_str("...");
    }
    out
}

pub(crate) async fn run(store: &Store, run_id: i64, kind: &str) -> Result {
    let Some(period) = period_of(kind) else { return Result::Failed(format!("This server does not run {kind} jobs.")) };
    match run_inner(store, run_id, period).await {
        Ok(result) => result,
        Err(error) => Result::Failed(error.to_string()),
    }
}

async fn run_inner(store: &Store, run_id: i64, period: &str) -> std::result::Result<Result, Failure> {
    let runner = crate::jobs::job_owner(store, run_id).await?;
    let projects = store.pool().get().await?.query(crate::jobs::SCOPED_PROJECTS, &[&run_id]).await?;
    let Some((id, digest)) = runner else {
        return Ok(Result::Failed("The administrator who last set this job up is no longer an enabled account. Edit the job so an enabled administrator owns it.".into()));
    };
    let account = job_account(id, digest);
    let (mut done, mut skipped, mut first_skip) = (0usize, 0usize, None::<String>);
    for row in projects {
        let id: String = row.get(0);
        let cancelled: bool = store.pool().get().await?
.query_one("SELECT cancel_requested FROM sam_job_runs WHERE run_id = $1", &[&run_id]).await?.get(0);
        if cancelled {
            return Ok(Result::Cancelled);
        }
        match summarize_one(store, run_id, &account, &id, period).await {
            Ok(()) => done += 1,
            Err(reason) => {
                skipped += 1;
                first_skip.get_or_insert_with(|| format!("{id}: {reason}"));
            }
        }
    }
    let mut note = format!("Summarized {done} project(s) by {period}; skipped {skipped}.");
    if let Some(first) = first_skip {
        note.push_str(&format!(" First skipped: {}", clip(&first)));
    }
    Ok(Result::Done(note))
}

async fn summarize_one(store: &Store, run_id: i64, account: &Account, id: &str, period: &str) -> std::result::Result<(), String> {
    let period = period.to_owned();
    crate::jobs::commit_project_result(store, run_id, account, id, move |current| {
        let request = summaries::Request {
            expected_revision: current.revision,
            changes: vec![summaries::Change::Summarize { period: Some(period.clone()), financial_calendar: None }],
        };
        let session = summaries::stage(current, &request)?;
        Ok((session.state().clone(), session.dirty()))
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_name_their_period() {
        assert_eq!(period_of("summarize-week"), Some("week"));
        assert_eq!(period_of("summarize-totals"), Some("totals"));
        assert_eq!(period_of("summarize-financial_period"), None);
        assert_eq!(period_of("shared-backup"), None);
        assert!(KINDS.iter().all(|k| is_summarize_kind(k) && sam_domain::summaries::is_supported_period(period_of(k).unwrap())));
    }
}
