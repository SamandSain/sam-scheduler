//! What happened in each project of this server in the last seven days and what is due in the next seven, with the people who
//! have it, for the Monday email of Sam&Sain Cloud (sam_commands::week says what is in it). Only the service account that runs
//! the server asks (an administrator), once a week. Nothing is kept here and nothing is sent from here.
use crate::{authz::authorize_admin, error::Failure, seats, store::{Account, Store, xer_sources}};
use chrono::NaiveDate;
use sam_commands::week::{self, Week};
use sam_domain::workspace::{CalculatedSchedule, ProjectState};
use serde::Serialize;
use std::collections::HashMap;
use tokio_postgres::IsolationLevel;

/// The projects told of in one answer; the ones changed last come first.
const MOST_PROJECTS: i64 = 200;
/// A project larger than this is told of without what changed, because two versions of it at once are too much for a small server.
const LARGEST_COMPARED: i64 = 40 << 20;
/// How far back the last calculated dates are looked for.
const LOOK_BACK: i64 = 50;

#[derive(Serialize)]
pub(crate) struct Told {
    project: String,
    name: String,
    /// Who saved something in these seven days, by name; an app is the person it worked for.
    by: Vec<String>,
    #[serde(flatten)]
    week: Week,
    /// Who gave the activity that moved the finish the duration it has now.
    #[serde(skip_serializing_if = "Option::is_none")]
    driver_by: Option<String>,
    /// The account names and addresses of everybody who can open it and is no visitor with a link.
    people: Vec<Reader>,
}

#[derive(Serialize)]
pub(crate) struct Reader { pub(crate) account: String, #[serde(skip_serializing_if = "Option::is_none")] pub(crate) email: Option<String>, pub(crate) guest: bool }

#[derive(serde::Deserialize)]
struct Calculated { calculation: Option<CalculatedSchedule> }

/// Each activity's original and remaining duration.
fn durations(state: &ProjectState) -> HashMap<String, (i64, Option<i64>)> {
    state.document.input.activities.iter().map(|a| (a.id.clone(), (a.duration_hours.minutes() as i64, a.remaining_duration_hours.as_ref().map(|h| h.minutes() as i64)))).collect()
}

async fn version(tx: &tokio_postgres::Transaction<'_>, project: &str, revision: i64) -> Result<ProjectState, Failure> {
    let row = tx.query_opt("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project, &revision]).await?.ok_or(Failure::NotFound)?;
    Ok(serde_json::from_slice(&xer_sources::materialize(tx, row.get(0)).await?)?)
}

impl Store {
    /// The week before `today`, a day of the company's own calendar in `zone`.
    pub(crate) async fn week(&self, actor: &Account, today: NaiveDate, zone: &str) -> Result<Vec<Told>, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        if tx.query_opt("SELECT 1 FROM pg_timezone_names WHERE name = $1", &[&zone]).await?.is_none() { return Err(Failure::Invalid("This time zone is not known.".into())); }
        let rows = tx.query(
            "SELECT p.project_id, p.head_revision, octet_length(r.state_payload)::bigint,
                    (SELECT max(b.revision) FROM sam_project_revisions b WHERE b.project_id = p.project_id AND b.saved_at < (($1::text::date - 7)::timestamp AT TIME ZONE $2)),
                    ARRAY(SELECT DISTINCT coalesce(nullif(btrim(i.display_name), ''), w.editor_account_id) FROM sam_project_revisions w LEFT JOIN sam_account_info i ON i.account_id = w.editor_account_id
                          WHERE w.project_id = p.project_id AND w.editor_account_id IS NOT NULL AND w.saved_at >= (($1::text::date - 7)::timestamp AT TIME ZONE $2) ORDER BY 1)
             FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
             WHERE p.converted_into IS NULL AND r.saved_at >= (($1::text::date - 90)::timestamp AT TIME ZONE $2)
             ORDER BY r.saved_at DESC, p.project_id LIMIT $3", &[&today.to_string(), &zone, &MOST_PROJECTS]).await?;
        let mut told = Vec::new();
        for row in &rows {
            let (project, head, size, before): (String, i64, i64, Option<i64>) = (row.get(0), row.get(1), row.get(2), row.get(3));
            let people: Vec<Reader> = tx.query(
                "SELECT m.account_id, i.email, g.kind IS NOT NULL FROM sam_project_memberships m JOIN sam_accounts a ON a.account_id = m.account_id AND NOT a.disabled AND a.deleted_at IS NULL
                 LEFT JOIN sam_account_info i ON i.account_id = m.account_id LEFT JOIN sam_guests g ON g.account_id = m.account_id
                 WHERE m.project_id = $1 AND g.kind IS DISTINCT FROM 'link' AND NOT (lower(m.account_id) = ANY($2)) ORDER BY m.account_id", &[&project, &seats::exempt()]).await?
.iter().map(|row| Reader { account: row.get(0), email: row.get(1), guest: row.get(2) }).collect();
            if people.is_empty() { continue; }
            let now = version(&tx, &project, head).await?;
            let name = now.document.name.clone();
            let lasting = durations(&now);
            // Nothing saved this week: only what is due is said, so one version is enough.
            let compared = before.filter(|before| *before != head && size <= LARGEST_COMPARED);
            let old = match compared { Some(before) => Some(version(&tx, &project, before).await?), None => None };
            let earlier = match (&old, before) {
                (Some(state), Some(before)) if state.calculation.is_none() => tx.query_opt(
                    "SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision < $2 AND revision >= $2 - $3
                     AND position(convert_to('\"calculation\":null', 'UTF8') IN state_payload) = 0 ORDER BY revision DESC LIMIT 1", &[&project, &before, &LOOK_BACK]).await?
.map(|row| serde_json::from_slice::<Calculated>(row.get(0))).transpose()?.and_then(|found| found.calculation),
                _ => None,
            };
            let week = tokio::task::spawn_blocking(move || week::week(old, now, earlier.as_ref(), today)).await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
            if week.is_quiet() { continue; }
            let driver_by = match (&week.driver, compared) {
                (Some(driver), Some(before)) => {
                    // The version where the activity became as long as it is now is looked for by halves.
                    let (mut old, mut new) = (before, head);
                    while new - old > 1 {
                        let half = old + (new - old) / 2;
                        if durations(&version(&tx, &project, half).await?).get(&driver.activity) == lasting.get(&driver.activity) { new = half } else { old = half }
                    }
                    tx.query_opt("SELECT coalesce(nullif(btrim(i.display_name), ''), r.editor_account_id) FROM sam_project_revisions r LEFT JOIN sam_account_info i ON i.account_id = r.editor_account_id
                                  WHERE r.project_id = $1 AND r.revision = $2", &[&project, &new]).await?.and_then(|row| row.get(0))
                }
                _ => None,
            };
            told.push(Told { project, name, by: row.get(4), week, driver_by, people });
        }
        tx.commit().await?;
        Ok(told)
    }
}
