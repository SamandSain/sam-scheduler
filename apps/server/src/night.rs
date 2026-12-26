//! The nightly check of Sam&Sain Cloud: what a day of work broke in each project, for the email that tells the planner before the
//! meeting. The check itself is not only of the night. `found` compares any two versions, once, and the company's home shows the same
//! as soon as somebody saves.
use crate::{authz::authorize_admin, company_home, error::Failure, global_security, seats, store::{Account, Store, xer_sources}};
use sam_commands::{project_facts::{self, Found}, schedule_health::report::{Mark, MarkSubject}};
use sam_domain::{global_security::ancestors, workspace::ProjectState};
use serde::Serialize;
use std::collections::BTreeSet;
use tokio_postgres::Client;

/// The projects told of in one answer.
const MOST_PROJECTS: i64 = 200;
/// Two versions of a project larger than this are too much for a small server at once.
const LARGEST_COMPARED: i64 = 40 << 20;

#[derive(Serialize)]
pub(crate) struct Told {
    project: String,
    name: String,
    /// Who saved something that day, by name; an app is the person it worked for.
    by: Vec<String>,
    found: Vec<Found>,
    /// The finish the evening before and the one now, when it became later than the date the project must finish by.
    #[serde(skip_serializing_if = "Option::is_none")]
    late: Option<Late>,
    /// Whoever saved something that day, and who leads the group the project is in.
    people: Vec<crate::week::Reader>,
}

#[derive(Serialize)]
struct Late { must_finish: String, finish: String }

/// What is marked as deliberate in Schedule Health is no fault.
fn unmarked(found: Vec<Found>, marks: &[Mark]) -> Vec<Found> {
    let meant = |number: u32, id: &str, to: Option<&str>| marks.iter().any(|m| m.check == number && match (&m.subject, to) {
        (MarkSubject::Activity { activity }, None) => activity == id,
        (MarkSubject::Relationship { predecessor, successor, .. }, Some(to)) => predecessor == id && successor == to,
        _ => false,
    });
    found.into_iter().filter_map(|mut f| {
        let before = f.items.len();
        f.items.retain(|i| !meant(f.number, &i.id, i.to.as_deref()));
        f.total -= before - f.items.len();
        (f.total > 0).then_some(f)
    }).collect()
}

/// What newly fails in `revision` against `since`; None when it is not worked out yet and `may_work` is false.
pub(crate) async fn found(client: &Client, project: &str, since: i64, revision: i64, may_work: bool) -> Result<Option<Vec<Found>>, Failure> {
    if since >= revision { return Ok(Some(Vec::new())); }
    let kept = client.query_opt("SELECT found FROM sam_project_found WHERE project_id = $1 AND revision = $2 AND since = $3 AND format = $4", &[&project, &revision, &since, &project_facts::FORMAT]).await?
.and_then(|row| serde_json::from_value::<Vec<Found>>(row.get(0)).ok());
    let all = match kept {
        Some(all) => all,
        None if !may_work => return Ok(None),
        None => {
            let _turn = company_home::ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
            let rows = client.query("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision IN ($2, $3) AND octet_length(state_payload)::bigint <= $4 ORDER BY revision", &[&project, &since, &revision, &LARGEST_COMPARED]).await?;
            let all = if let [before, now] = &rows[..] {
                let before = xer_sources::materialize(client, before.get(0)).await?.into_owned();
                let now = xer_sources::materialize(client, now.get(0)).await?.into_owned();
                let found = tokio::task::spawn_blocking(move || -> Result<_, serde_json::Error> { Ok(project_facts::broken(&serde_json::from_slice::<ProjectState>(&before)?, &serde_json::from_slice::<ProjectState>(&now)?)) }).await.map_err(Failure::internal)??;
                // One schedule that cannot be checked keeps nobody from the others.
                found.unwrap_or_else(|error| { crate::logging::problem(&format!("project {project} could not be checked: {error}")); Vec::new() })
            } else { Vec::new() };
            client.execute(
                "INSERT INTO sam_project_found (project_id, revision, since, format, found) SELECT project_id, revision, $3, $4, $5 FROM sam_project_revisions WHERE project_id = $1 AND revision = $2
                 ON CONFLICT (project_id, revision, since) DO UPDATE SET format = excluded.format, found = excluded.found", &[&project, &revision, &since, &project_facts::FORMAT, &serde_json::to_value(&all)?]).await?;
            all
        }
    };
    if all.is_empty() { return Ok(Some(all)); }
    let marks = client.query_opt("SELECT body->'marks' FROM sam_shared_records WHERE project_id = $1 AND kind = 'health-marks' LIMIT 1", &[&project]).await?
.and_then(|row| row.get::<_, Option<serde_json::Value>>(0)).and_then(|marks| serde_json::from_value::<Vec<Mark>>(marks).ok()).unwrap_or_default();
    Ok(Some(unmarked(all, &marks)))
}

impl Store {
    /// The `days` before `today`, a day of the company's own calendar in `zone`: one, or more after a weekend. Only the service account that runs the server asks.
    pub(crate) async fn night(&self, actor: &Account, today: chrono::NaiveDate, zone: &str, days: i32) -> Result<Vec<Told>, Failure> {
        if !(1..=7).contains(&days) { return Err(Failure::Invalid("Ask for one to seven days.".into())); }
        let _begun = company_home::BEGUN.acquire().await.map_err(Failure::internal)?;
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        if tx.query_opt("SELECT 1 FROM pg_timezone_names WHERE name = $1", &[&zone]).await?.is_none() { return Err(Failure::Invalid("This time zone is not known.".into())); }
        let (settings, groups, managers) = (global_security::load(&tx, false).await?, crate::obs::load_directory(&tx).await?, global_security::managers(&tx).await?);
        tx.commit().await?;
        let rows = client.query(
            "WITH day AS (SELECT (($1::text::date - $4::integer)::timestamp AT TIME ZONE $2) AS began, ($1::text::date::timestamp AT TIME ZONE $2) AS ended)
             SELECT w.project_id, max(w.revision), (SELECT max(b.revision) FROM sam_project_revisions b, day WHERE b.project_id = w.project_id AND b.saved_at < day.began),
                    array_agg(DISTINCT w.editor_account_id) FILTER (WHERE w.editor_account_id IS NOT NULL)
             FROM sam_project_revisions w JOIN sam_projects p USING (project_id), day
             WHERE p.converted_into IS NULL AND w.saved_at >= day.began AND w.saved_at < day.ended GROUP BY w.project_id ORDER BY max(w.saved_at) DESC LIMIT $3", &[&today.to_string(), &zone, &MOST_PROJECTS, &days]).await?;
        let mut told = Vec::new();
        for row in &rows {
            let (project, revision, since, editors): (String, i64, Option<i64>, Option<Vec<String>>) = (row.get(0), row.get(1), row.get(2), row.get(3));
            // A project made or brought in on these days was in nobody's hands before them.
            let Some(since) = since else { continue };
            let found = found(&client, &project, since, revision, true).await?.unwrap_or_default();
            let (was, is) = (company_home::whole(&client, &project, since).await?, company_home::whole(&client, &project, revision).await?);
            let past = |f: &project_facts::Facts| f.finish.as_ref().zip(f.must_finish.as_ref()).is_some_and(|(finish, must)| finish > must);
            let late = (past(&is) && !past(&was)).then(|| Late { must_finish: is.must_finish.clone().unwrap_or_default(), finish: is.finish.clone().unwrap_or_default() });
            if found.is_empty() && late.is_none() { continue; }
            let editors = editors.unwrap_or_default();
            let chain = managers.get(&project).map(|group| ancestors(&groups, group)).unwrap_or_default();
            // Whoever leads the group, or the nearest one it is inside of that has somebody.
            let leads = chain.iter().map(|group| settings.user_obs.iter().filter(|u| u.profile == crate::organization::LEAD && &u.obs == group).map(|u| u.account.clone()).collect::<Vec<_>>()).find(|leads| !leads.is_empty()).unwrap_or_default();
            let wanted: Vec<String> = editors.iter().cloned().chain(leads).collect::<BTreeSet<_>>().into_iter().collect();
            let people = client.query(
                "SELECT a.account_id, i.email, g.kind IS NOT NULL FROM sam_accounts a JOIN sam_project_memberships m ON m.account_id = a.account_id AND m.project_id = $1
                 LEFT JOIN sam_account_info i ON i.account_id = a.account_id LEFT JOIN sam_guests g ON g.account_id = a.account_id
                 WHERE a.account_id = ANY($2) AND NOT a.disabled AND a.deleted_at IS NULL AND g.kind IS DISTINCT FROM 'link' AND NOT (lower(a.account_id) = ANY($3)) ORDER BY a.account_id", &[&project, &wanted, &seats::exempt()]).await?
.iter().map(|row| crate::week::Reader { account: row.get(0), email: row.get(1), guest: row.get(2) }).collect::<Vec<_>>();
            if people.is_empty() { continue; }
            let by = client.query("SELECT coalesce(nullif(btrim(i.display_name), ''), a.account_id) FROM sam_accounts a LEFT JOIN sam_account_info i USING (account_id) WHERE a.account_id = ANY($1) ORDER BY 1", &[&editors]).await?.iter().map(|row| row.get(0)).collect();
            // The list of projects keeps the name; only without it the whole version is read for it.
            let name = client.query_one(
                "SELECT coalesce((SELECT line->>'name' FROM sam_project_listing WHERE project_id = $1), (SELECT convert_from(state_payload, 'UTF8')::jsonb #>> '{document,name}' FROM sam_project_revisions WHERE project_id = $1 AND revision = $2))",
                &[&project, &revision]).await?.get::<_, Option<String>>(0).unwrap_or_else(|| project.clone());
            told.push(Told { project, name, by, found, late, people });
        }
        Ok(told)
    }
}
