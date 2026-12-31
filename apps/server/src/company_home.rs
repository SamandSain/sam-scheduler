//! The home of a company in Sam&Sain Cloud: every project somebody may open, when it finishes, how that moved in half a year, which
//! checks fail, and who has it open now. The page itself is the cloud site's; it asks here with the person's own sign-in, so what it
//! shows is what this server lets that person see, and the site never holds a schedule. Of each project one version a week is
//! looked at. What a version says never changes, so it is worked out once (sam_project_facts) and a first look at a large company
//! comes in parts: `more` says to ask again.
use crate::{authz, error::Failure, store::{Account, Store, xer_sources}};
use axum::{extract::Request, http::{HeaderValue, Method, StatusCode, header}, middleware::Next, response::{IntoResponse, Response}};
use sam_commands::project_facts::{self, Facts, Found};
use sam_domain::workspace::{CalculatedSchedule, ProjectState};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::{Duration, Instant}};
use tokio::sync::Semaphore;
use tokio_postgres::Client;

/// The weeks looked back over.
const WEEKS: i32 = 26;
/// A project's finish is compared with the one about a month ago.
const MONTH: i64 = 28;
/// How long one answer goes on working things out.
pub(crate) const LONG_ENOUGH: Duration = Duration::from_secs(3);
/// How far back the last calculated dates are looked for when a version has none.
const LOOK_BACK: i64 = 50;
/// The versions of one project in its own chart.
const MOST_VERSIONS: i64 = 400;
/// A whole project is read for this, so one at a time.
pub(crate) static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);
/// Such an answer keeps one of the server's connections to the database while it waits for its turn. So only a few are begun at a
/// time, before they take a connection: the others stay free for everybody's work.
pub(crate) static BEGUN: Semaphore = Semaphore::const_new(4);

#[derive(Debug, Serialize)]
pub(crate) struct Home {
    /// The person who asks.
    pub(crate) you: String,
    pub(crate) projects: Vec<Project>,
    /// Not everything is worked out yet: ask again.
    pub(crate) more: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct Project {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Where the company keeps it, from the top down.
    pub(crate) group: Vec<String>,
    pub(crate) status: String,
    pub(crate) edit: bool,
    pub(crate) revision: i64,
    /// When the version shown was saved (UTC) and by whom.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) saved: Option<(String, String)>,
    pub(crate) here: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) facts: Option<Facts>,
    /// Calendar days the finish moved since about a month ago; none when there was no finish then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) moved: Option<i64>,
    /// Checks that fail now and did not a month ago.
    pub(crate) new_failing: Vec<String>,
    /// What newly fails one of the checks since then, or since the first week of a younger project (night.rs).
    pub(crate) found: Vec<Found>,
    /// The finish at the end of each week that has a version, the oldest first.
    pub(crate) weeks: Vec<Point>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Point { pub(crate) at: String, pub(crate) finish: String }

/// How one project's finish moved, version by version: only the versions where it became another day.
#[derive(Debug, Serialize)]
pub(crate) struct Trend { pub(crate) id: String, pub(crate) name: String, pub(crate) versions: usize, pub(crate) steps: Vec<Step>, pub(crate) more: bool }

#[derive(Debug, Serialize)]
pub(crate) struct Step { pub(crate) revision: i64, pub(crate) at: String, pub(crate) by: String, pub(crate) finish: String }

#[derive(Deserialize)]
struct Calculated { calculation: Option<CalculatedSchedule> }

fn days_between(from: &str, to: &str) -> Option<i64> { Some((to.parse::<chrono::NaiveDate>().ok()? - from.parse::<chrono::NaiveDate>().ok()?).num_days()) }

/// What is kept about one version.
#[derive(Clone)]
struct Kept { whole: bool, facts: Facts }

async fn kept(client: &Client, projects: &[&str], revisions: &[i64]) -> Result<BTreeMap<(String, i64), Kept>, Failure> {
    let rows = client.query(
        "SELECT f.project_id, f.revision, f.whole, f.facts FROM sam_project_facts f JOIN unnest($1::text[], $2::bigint[]) AS w(project_id, revision) USING (project_id, revision) WHERE f.format = $3",
        &[&projects, &revisions, &project_facts::FORMAT]).await?;
    Ok(rows.iter().filter_map(|row| Some(((row.get(0), row.get(1)), Kept { whole: row.get(2), facts: serde_json::from_value(row.get(3)).ok()? }))).collect())
}

/// Reads one version and keeps what it says. Of an older one only the finish is wanted, which is far less to read.
async fn work_out(client: &Client, project: &str, revision: i64, whole: bool) -> Result<Kept, Failure> {
    let _turn = ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
    let Some(row) = client.query_opt("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project, &revision]).await? else { return Ok(Kept { whole, facts: Facts::default() }) };
    let mut facts = if whole {
        let bytes = xer_sources::materialize(client, row.get(0)).await?.into_owned();
        tokio::task::spawn_blocking(move || serde_json::from_slice::<ProjectState>(&bytes).map(|state| project_facts::of(&state))).await.map_err(Failure::internal)??
    } else {
        let bytes: Vec<u8> = row.get(0);
        let finish = tokio::task::spawn_blocking(move || serde_json::from_slice::<Calculated>(&bytes).map(|found| found.calculation.as_ref().and_then(project_facts::finish))).await.map_err(Failure::internal)??;
        Facts { finish, ..Facts::default() }
    };
    if facts.finish.is_none() {
        // Saved between an edit and the next Schedule: the finish everybody knew then is the last one calculated before it.
        let earlier = client.query_opt(
            "SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision < $2 AND revision >= $2 - $3
             AND position(convert_to('\"calculation\":null', 'UTF8') IN state_payload) = 0 ORDER BY revision DESC LIMIT 1", &[&project, &revision, &LOOK_BACK]).await?;
        facts.finish = earlier.map(|row| serde_json::from_slice::<Calculated>(row.get(0))).transpose()?.and_then(|found| found.calculation.as_ref().and_then(project_facts::finish));
    }
    client.execute(
        "INSERT INTO sam_project_facts (project_id, revision, format, whole, facts) SELECT project_id, revision, $3, $4, $5 FROM sam_project_revisions WHERE project_id = $1 AND revision = $2
         ON CONFLICT (project_id, revision) DO UPDATE SET format = excluded.format, whole = excluded.whole, facts = excluded.facts",
        &[&project, &revision, &project_facts::FORMAT, &whole, &serde_json::to_value(&facts)?]).await?;
    Ok(Kept { whole, facts })
}

pub(crate) async fn finish_of(client: &Client, project: &str, revision: i64) -> Result<Option<String>, Failure> {
    match kept(client, &[project], &[revision]).await?.remove(&(project.to_owned(), revision)) {
        Some(found) => Ok(found.facts.finish),
        None => Ok(work_out(client, project, revision, false).await?.facts.finish),
    }
}

/// The day and the finish of the last version of each week of the last half year, the oldest first.
pub(crate) async fn finishes(client: &Client, project: &str) -> Result<Vec<(String, String)>, Failure> {
    let rows = client.query(
        "SELECT DISTINCT ON (date_trunc('week', saved_at)) revision, to_char(saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD') FROM sam_project_revisions WHERE project_id = $1 AND saved_at >= statement_timestamp() - make_interval(weeks => $2)
         ORDER BY date_trunc('week', saved_at), revision DESC", &[&project, &WEEKS]).await?;
    let mut out = Vec::new();
    for row in &rows { if let Some(finish) = finish_of(client, project, row.get(0)).await? { out.push((row.get(1), finish)); } }
    Ok(out)
}

/// All that is kept about one version, worked out when it is not.
pub(crate) async fn whole(client: &Client, project: &str, revision: i64) -> Result<Facts, Failure> {
    match kept(client, &[project], &[revision]).await?.remove(&(project.to_owned(), revision)).filter(|k| k.whole) {
        Some(found) => Ok(found.facts),
        None => Ok(work_out(client, project, revision, true).await?.facts),
    }
}

impl Store {
    pub(crate) async fn company_home(&self, account: &Account) -> Result<Home, Failure> {
        let _begun = BEGUN.acquire().await.map_err(Failure::internal)?;
        let catalog = self.project_catalog(account).await?;
        let began = Instant::now();
        let client = self.pool().get().await?;
        let ids: Vec<&str> = catalog.projects.iter().map(|p| p.id.as_str()).collect();
        // The last version of each week. The version of today is always among them.
        let rows = client.query(
            "SELECT DISTINCT ON (r.project_id, date_trunc('week', r.saved_at)) r.project_id, r.revision, to_char(r.saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD'), r.saved_at <= statement_timestamp() - make_interval(days => $3)
             FROM sam_project_revisions r WHERE r.project_id = ANY($1) AND r.saved_at >= statement_timestamp() - make_interval(weeks => $2)
             ORDER BY r.project_id, date_trunc('week', r.saved_at), r.revision DESC", &[&ids, &WEEKS, &(MONTH as i32)]).await?;
        let mut weeks: BTreeMap<String, Vec<(i64, String, bool)>> = BTreeMap::new();
        for row in &rows { weeks.entry(row.get(0)).or_default().push((row.get(1), row.get(2), row.get(3))); }
        // What is wanted: all of the version of today and of the one a month ago, and the finish of the others.
        let mut wanted: Vec<(&str, i64, bool)> = Vec::new();
        for p in &catalog.projects {
            wanted.push((&p.id, p.revision, true));
            if let Some((revision, ..)) = weeks.get(&p.id).and_then(|w| w.iter().rev().find(|(.., old)| *old)) { wanted.push((&p.id, *revision, true)); }
        }
        for p in &catalog.projects { for (revision, ..) in weeks.get(&p.id).into_iter().flatten().rev() { wanted.push((&p.id, *revision, false)); } }
        let mut found = kept(&client, &wanted.iter().map(|w| w.0).collect::<Vec<_>>(), &wanted.iter().map(|w| w.1).collect::<Vec<_>>()).await?;
        let mut more = false;
        for (project, revision, whole) in &wanted {
            let key = ((*project).to_owned(), *revision);
            if found.get(&key).is_some_and(|k| k.whole || !whole) { continue; }
            if began.elapsed() > LONG_ENOUGH { more = true; break; }
            let one = work_out(&client, project, *revision, *whole).await?;
            found.insert(key, one);
        }
        let mut broken: BTreeMap<&str, Vec<Found>> = BTreeMap::new();
        for p in &catalog.projects {
            let Some(since) = weeks.get(&p.id).and_then(|w| w.iter().rev().find(|(.., old)| *old).or(w.first())).map(|(revision, ..)| *revision) else { continue };
            match crate::night::found(&client, &p.id, since, p.revision, began.elapsed() <= LONG_ENOUGH).await? { Some(found) => { broken.insert(&p.id, found); } None => more = true }
        }
        let groups = self.groups().await?;
        let nodes: BTreeMap<_, _> = catalog.eps_nodes.iter().map(|n| ((n.id.source_namespace.as_str(), n.id.source_id.as_str()), n)).collect();
        let projects = catalog.projects.iter().map(|p| {
            let at = |revision: i64| found.get(&(p.id.clone(), revision));
            let facts = at(p.revision).filter(|k| k.whole).map(|k| k.facts.clone());
            let seen = weeks.get(&p.id).map_or(&[][..], Vec::as_slice);
            let before = seen.iter().rev().find(|(.., old)| *old).and_then(|(revision, ..)| at(*revision));
            let mut group = Vec::new();
            let mut next = p.eps.as_ref().map(|e| (e.source_namespace.as_str(), e.source_id.as_str()));
            while let Some(node) = next.and_then(|key| nodes.get(&key)) {
                group.push(node.name.clone());
                next = node.parent_source_id.as_deref().map(|parent| (node.id.source_namespace.as_str(), parent));
                if group.len() > 40 { break; }
            }
            // The top of the tree is the company itself.
            group.pop();
            group.reverse();
            // The organization says it better, where a project is in it (organization.rs).
            let place = p.manager.as_deref().map(|id| sam_domain::global_security::ancestors(&groups, id)).unwrap_or_default();
            if !place.is_empty() { group = place.iter().rev().filter_map(|id| groups.nodes.get(id)).map(|n| n.name.clone()).collect(); }
            Project {
                id: p.id.clone(), name: p.name.clone(), group, status: p.status.clone().unwrap_or_default(), edit: p.editor_grant, revision: p.revision, saved: p.saved.clone(), here: self.live.names(&p.id),
                moved: before.and_then(|b| b.facts.finish.as_deref()).zip(facts.as_ref().and_then(|f| f.finish.as_deref())).and_then(|(was, is)| days_between(was, is)),
                new_failing: match (facts.as_ref().and_then(|f| f.checks.as_ref()), before.filter(|b| b.whole).and_then(|b| b.facts.checks.as_ref())) {
                    (Some(now), Some(then)) => now.failing.iter().filter(|name| !then.failing.contains(name)).cloned().collect(), _ => Vec::new() },
                weeks: seen.iter().filter_map(|(revision, day, _)| Some(Point { at: day.clone(), finish: at(*revision)?.facts.finish.clone()? })).collect(),
                found: broken.get(p.id.as_str()).cloned().unwrap_or_default(),
                facts,
            }
        }).collect();
        Ok(Home { you: account.id.clone(), projects, more })
    }

    pub(crate) async fn project_trend(&self, account: &Account, project: &str) -> Result<Trend, Failure> {
        let _begun = BEGUN.acquire().await.map_err(Failure::internal)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authz::authorize_project(&tx, account, project, authz::Privilege::View, false).await?;
        tx.commit().await?;
        let began = Instant::now();
        let rows = client.query(
            "SELECT r.revision, to_char(r.saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), coalesce(r.via_app, nullif(btrim(i.display_name), ''), r.editor_account_id, '')
             FROM sam_project_revisions r LEFT JOIN sam_account_info i ON i.account_id = r.editor_account_id WHERE r.project_id = $1 ORDER BY r.revision DESC LIMIT $2", &[&project, &MOST_VERSIONS]).await?;
        let revisions: Vec<i64> = rows.iter().map(|row| row.get(0)).collect();
        let mut found = kept(&client, &vec![project; revisions.len()], &revisions).await?;
        let mut more = false;
        for revision in &revisions {
            if found.contains_key(&(project.to_owned(), *revision)) { continue; }
            if began.elapsed() > LONG_ENOUGH { more = true; break; }
            found.insert((project.to_owned(), *revision), work_out(&client, project, *revision, false).await?);
        }
        let mut steps: Vec<Step> = Vec::new();
        for row in rows.iter().rev() {
            let Some(finish) = found.get(&(project.to_owned(), row.get(0))).and_then(|k| k.facts.finish.clone()) else { continue };
            if steps.last().is_some_and(|last| last.finish == finish) { continue; }
            steps.push(Step { revision: row.get(0), at: row.get::<_, Option<String>>(1).unwrap_or_default(), by: row.get(2), finish });
        }
        let name = self.project_catalog(account).await?.projects.into_iter().find(|p| p.id == project).map_or_else(|| project.to_owned(), |p| p.name);
        Ok(Trend { id: project.to_owned(), name, versions: rows.len(), steps, more })
    }
}

/// The cloud site's page asks from another address than this server's own. It may, for these answers and for the sign-in with a
/// pass, and no other site may. The sign-in goes in a header the page has to set itself, never in a cookie.
pub(crate) async fn from_the_site(site: Option<String>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    // Of one project only how its finish moved, and what one of its versions changed.
    let of_a_project = |rest: &str| matches!(rest.split('/').collect::<Vec<_>>()[..], [_, "trend" | "owner-link" | "calendar-from"] | [_, "revisions", _]);
    let ours = matches!(path, "/api/v1/home" | "/api/v1/now" | "/api/v1/pool" | "/api/v1/standards" | "/api/v1/table-link" | "/api/v1/updates" | "/api/v1/organization" | "/api/v1/session/cloud-login" | "/api/v1/session/logout" | "/api/v1/bring") || path.starts_with("/api/v1/bring/") || path.strip_prefix("/api/v1/projects/").is_some_and(of_a_project);
    let from_it = ours && site.as_deref().is_some_and(|site| request.headers().get(header::ORIGIN).is_some_and(|origin| origin.as_bytes() == site.as_bytes()));
    if !from_it { return next.run(request).await; }
    let mut response = if request.method() == Method::OPTIONS { StatusCode::NO_CONTENT.into_response() } else { next.run(request).await };
    let headers = response.headers_mut();
    if let Some(site) = site.and_then(|site| HeaderValue::from_str(&site).ok()) { headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, site); }
    headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST"));
    headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("authorization, content-type"));
    headers.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
    headers.append(header::VARY, HeaderValue::from_static("origin"));
    response
}
