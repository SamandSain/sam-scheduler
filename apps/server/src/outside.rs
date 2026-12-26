//! Two links that need no account. The page for an owner: dates, milestones and how far the work is, always current or only what was
//! approved. And tables for a spreadsheet or a dashboard, which it reads again by itself. Both hold names, dates and progress, never
//! costs, resources or logic (sam_commands::outside), and stop when somebody takes the link back. The tables follow their maker: a
//! project that person may not open any more is not in them, and an account that is switched off has none.
use crate::{agents::{Limits, within_limit}, authz::{self, Privilege, authorize_project}, client_address::ClientAddress, company_home, error::Failure, passwords, progress_links::{private, token_of}, store::{Account, Store, xer_sources}};
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use sam_commands::outside::{self, Shown, line};
use sam_domain::workspace::ProjectState;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio_postgres::Client;

/// Requests a minute from one address.
const A_MINUTE: u32 = 120;
/// The projects of one table, the last changed first, and how large one may be to be read for it.
const MOST_PROJECTS: i64 = 200;
const LARGEST: i64 = 60 << 20;
/// How far back a version with dates is looked for.
const LOOK_BACK: i64 = 50;
/// How many of these answers are begun at a time, so that a link in many hands leaves the connections to those who work here
/// (company_home::BEGUN has its own for them).
static BEGUN: Semaphore = Semaphore::const_new(2);
const PAGE: &str = include_str!("owner_page.html");
/// Its words in SAM's languages.
const WORDS: &str = include_str!("owner_page.json");

#[derive(Debug, Serialize)]
pub(crate) struct OwnerLink {
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    approved_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    made: Option<(String, String)>,
    /// The number of the last approved update; without one a page of only what was approved has nothing to show.
    #[serde(skip_serializing_if = "Option::is_none")]
    approved: Option<i32>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum OwnerChange { Make { approved_only: bool }, Stop {} }

#[derive(Debug, Serialize)]
pub(crate) struct TableLink { #[serde(skip_serializing_if = "Option::is_none")] token: Option<String> }

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum TableChange { Make {}, Stop {} }

#[derive(Serialize)]
struct OwnerSees { #[serde(flatten)] shown: Shown, #[serde(skip_serializing_if = "Option::is_none")] update: Option<i32>, as_of: String }

async fn owner_link(tx: &tokio_postgres::Transaction<'_>, project: &str) -> Result<OwnerLink, Failure> {
    let row = tx.query_opt("SELECT l.token, l.approved_only, coalesce(nullif(btrim(i.display_name), ''), l.made_by), to_char(l.made_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI') FROM sam_owner_links l LEFT JOIN sam_account_info i ON i.account_id = l.made_by WHERE l.project_id = $1", &[&project]).await?;
    let approved = tx.query_one("SELECT max(number) FROM sam_updates WHERE project_id = $1 AND state = 'approved'", &[&project]).await?.get(0);
    Ok(match row {
        Some(row) => OwnerLink { token: Some(row.get(0)), approved_only: row.get(1), made: Some((row.get(2), row.get(3))), approved },
        None => OwnerLink { token: None, approved_only: false, made: None, approved },
    })
}

async fn state(client: &Client, project: &str, revision: i64) -> Result<Option<ProjectState>, Failure> {
    let Some(row) = client.query_opt("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2 AND octet_length(state_payload)::bigint <= $3", &[&project, &revision, &LARGEST]).await? else { return Ok(None) };
    let bytes = xer_sources::materialize(client, row.get(0)).await?.into_owned();
    Ok(Some(tokio::task::spawn_blocking(move || serde_json::from_slice::<ProjectState>(&bytes)).await.map_err(Failure::internal)??))
}

/// The version to show: this one, or the last one before it that was scheduled.
async fn with_dates(client: &Client, project: &str, revision: i64) -> Result<Option<i64>, Failure> {
    Ok(client.query_opt("SELECT revision FROM sam_project_revisions WHERE project_id = $1 AND revision <= $2 AND revision > $2 - $3 AND position(convert_to('\"calculation\":null', 'UTF8') IN state_payload) = 0 ORDER BY revision DESC LIMIT 1", &[&project, &revision, &LOOK_BACK]).await?.map(|row| row.get(0)))
}

impl Store {
    pub(crate) async fn owner_link(&self, account: &Account, project: &str) -> Result<OwnerLink, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        authorize_project(&tx, account, project, Privilege::EditActivities, false).await?;
        let link = owner_link(&tx, project).await?;
        tx.commit().await?;
        Ok(link)
    }

    pub(crate) async fn change_owner_link(&self, account: &Account, project: &str, change: &OwnerChange) -> Result<OwnerLink, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, account, project, Privilege::EditActivities, true).await?;
        match change {
            // The same link goes on when only what it shows is changed, so nobody has to be sent another one.
            OwnerChange::Make { approved_only } => { tx.execute(
                "INSERT INTO sam_owner_links (project_id, token, approved_only, made_by) VALUES ($1, $2, $3, $4) ON CONFLICT (project_id) DO UPDATE SET approved_only = excluded.approved_only",
                &[&project, &passwords::opaque_id()?, approved_only, &account.id]).await?; }
            OwnerChange::Stop {} => { tx.execute("DELETE FROM sam_owner_links WHERE project_id = $1", &[&project]).await?; }
        }
        let link = owner_link(&tx, project).await?;
        tx.commit().await?;
        Ok(link)
    }

    pub(crate) async fn table_link(&self, account: &Account, change: Option<&TableChange>) -> Result<TableLink, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        if change.is_some() { authz::authorize_active_for_write(&tx, account).await?; } else { authz::authorize_active(&tx, account).await?; }
        match change {
            Some(TableChange::Make {}) => { tx.execute("INSERT INTO sam_table_links (account_id, token) VALUES ($1, $2) ON CONFLICT (account_id) DO NOTHING", &[&account.id, &passwords::opaque_id()?]).await?; }
            Some(TableChange::Stop {}) => { tx.execute("DELETE FROM sam_table_links WHERE account_id = $1", &[&account.id]).await?; }
            None => {}
        }
        let token = tx.query_opt("SELECT token FROM sam_table_links WHERE account_id = $1", &[&account.id]).await?.map(|row| row.get(0));
        tx.commit().await?;
        Ok(TableLink { token })
    }

    async fn owner_sees(&self, token: &str) -> Result<OwnerSees, Failure> {
        let _begun = BEGUN.acquire().await.map_err(Failure::internal)?;
        let client = self.pool().get().await?;
        let row = client.query_opt(
            "SELECT l.project_id, l.approved_only, p.head_revision, u.number, u.revision, to_char(u.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD') FROM sam_owner_links l JOIN sam_projects p USING (project_id)
             LEFT JOIN LATERAL (SELECT number, revision, decided_at FROM sam_updates WHERE project_id = l.project_id AND state = 'approved' ORDER BY number DESC LIMIT 1) u ON l.approved_only
             WHERE l.token = $1 AND p.converted_into IS NULL", &[&token]).await?.ok_or(Failure::LinkClosed)?;
        let (project, approved_only): (String, bool) = (row.get(0), row.get(1));
        let nothing = || Failure::Invalid("There is nothing to show yet. It comes with the next approved update.".into());
        let revision: i64 = if approved_only { row.get::<_, Option<i64>>(4).ok_or_else(nothing)? } else { row.get(2) };
        let _turn = company_home::ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
        let nothing = || Failure::Invalid("There is nothing to show yet. The schedule has no dates.".into());
        let revision = with_dates(&client, &project, revision).await?.ok_or_else(nothing)?;
        let state = state(&client, &project, revision).await?.ok_or_else(nothing)?;
        let as_of = match row.get::<_, Option<String>>(5) {
            Some(day) => day,
            None => client.query_one("SELECT coalesce(to_char(saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD'), '') FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project, &revision]).await?.get(0),
        };
        let shown = tokio::task::spawn_blocking(move || outside::shown(&state)).await.map_err(Failure::internal)?.ok_or_else(nothing)?;
        Ok(OwnerSees { shown, update: row.get(3), as_of })
    }

    /// One table as text, for the projects the link's maker may open now.
    async fn table(&self, token: &str, table: &str) -> Result<String, Failure> {
        let _begun = BEGUN.acquire().await.map_err(Failure::internal)?;
        let client = self.pool().get().await?;
        let rows = client.query(
            "SELECT p.project_id, p.head_revision, coalesce(s.line->>'name', p.project_id), to_char(r.saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), coalesce(nullif(btrim(i.display_name), ''), r.editor_account_id, '')
             FROM sam_table_links l JOIN sam_accounts a ON a.account_id = l.account_id AND NOT a.disabled AND a.deleted_at IS NULL
             LEFT JOIN sam_project_memberships m ON m.account_id = a.account_id LEFT JOIN sam_projects p ON p.project_id = m.project_id AND p.converted_into IS NULL
             LEFT JOIN sam_project_revisions r ON r.project_id = p.project_id AND r.revision = p.head_revision LEFT JOIN sam_project_listing s ON s.project_id = p.project_id LEFT JOIN sam_account_info i ON i.account_id = r.editor_account_id
             WHERE l.token = $1 ORDER BY r.saved_at DESC NULLS LAST, p.project_id LIMIT $2", &[&token, &MOST_PROJECTS]).await?;
        if rows.is_empty() { return Err(Failure::LinkClosed); }
        // Somebody without any project has a link and an empty table.
        let projects = rows.iter().filter_map(|row| Some((row.get::<_, Option<String>>(0)?, row.get::<_, i64>(1), row)));
        let mut out = String::from("\u{feff}");
        match table {
            "projects.csv" => {
                line(&mut out, &["Project ID", "Project", "Data date", "Finish", "Must finish by", "Activities", "Started", "Finished", "Critical", "Checks counted", "Checks failing", "Last saved (UTC)", "Saved by"]);
                for (id, revision, row) in projects {
                    let f = company_home::whole(&client, &id, revision).await?;
                    let (counted, failing) = f.checks.as_ref().map_or((String::new(), String::new()), |c| (c.counted.to_string(), c.failing.len().to_string()));
                    line(&mut out, &[&id, row.get(2), &f.data_date, f.finish.as_deref().unwrap_or(""), f.must_finish.as_deref().unwrap_or(""), &f.activities.to_string(), &f.started.to_string(), &f.finished.to_string(), &f.critical.to_string(), &counted, &failing, row.get::<_, Option<&str>>(3).unwrap_or(""), row.get(4)]);
                }
            }
            "finish.csv" => {
                line(&mut out, &["Project ID", "Project", "Day", "Finish"]);
                for (id, _, row) in projects {
                    for (day, finish) in company_home::finishes(&client, &id).await? { line(&mut out, &[&id, row.get(2), &day, &finish]); }
                }
            }
            "activities.csv" | "milestones.csv" => {
                let (mut activities, mut milestones) = (String::new(), String::new());
                for (id, revision, _) in projects {
                    let Some(revision) = with_dates(&client, &id, revision).await? else { continue };
                    let _turn = company_home::ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
                    let Some(state) = state(&client, &id, revision).await? else { continue };
                    (activities, milestones) = tokio::task::spawn_blocking(move || { outside::tables(&state, &mut activities, &mut milestones); (activities, milestones) }).await.map_err(Failure::internal)?;
                }
                if table == "activities.csv" { line(&mut out, outside::ACTIVITIES); out.push_str(&activities); } else { line(&mut out, outside::MILESTONES); out.push_str(&milestones); }
            }
            _ => return Err(Failure::NotFound),
        }
        Ok(out)
    }
}

pub(crate) fn router(store: Store) -> Router {
    Router::new().route("/o/{token}", get(page)).route("/o/{token}/show", get(show)).route("/n/{token}/{table}", get(table))
.layer(middleware::from_fn_with_state(Limits::default(), slow_down)).with_state(store)
}

async fn slow_down(State(limits): State<Limits>, ClientAddress(ip): ClientAddress, request: Request, next: Next) -> Response {
    if within_limit(&limits, ip, A_MINUTE) { next.run(request).await } else { private(StatusCode::TOO_MANY_REQUESTS.into_response()) }
}

/// The same page for every link, also for one that was taken back.
async fn page() -> Result<Response, Failure> { crate::progress_links::one_page(&PAGE.replace("\"SAM_WORDS\"", WORDS)) }

async fn show(State(store): State<Store>, Path(token): Path<String>) -> Result<Response, Failure> {
    Ok(private(Json(store.owner_sees(token_of(&token)?).await?).into_response()))
}

async fn table(State(store): State<Store>, Path((token, table)): Path<(String, String)>) -> Result<Response, Failure> {
    let mut response = private(store.table(token_of(&token)?, &table).await?.into_response());
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8"));
    Ok(response)
}
