//! Progress by phone (migration 084; the reading of the answers is sam_commands::progress_sheet::phone). A planner asks somebody on
//! the site with a link. The page behind it needs no account: whoever has the link sees the names and days it asks about and
//! nothing else of the project, and can answer until the planner stops it or it ends. Answers change nothing: they wait until
//! somebody who may edit the project looks them over in SAM.
use crate::{agents::{Limits, within_limit}, authz::{Privilege, authorize_project}, client_address::ClientAddress, error::Failure, passwords, store::{Account, ProjectAccess, Store}};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use sam_commands::{lan::{ProgressLink, ProgressLinkChange, ProgressLinks}, progress_sheet::phone::{self, Answer, Sent, Task}};
use serde::{Deserialize, Serialize};
use tokio_postgres::{IsolationLevel, Transaction};

/// How long a link works.
const DAYS: i32 = 14;
/// The most links that work at once in one project, and the most that are kept to look back at.
const MOST_LINKS: i64 = 200;
const MOST_PERSON: usize = 60;
/// Requests a minute from one address. A whole site office can share one.
const A_MINUTE: u32 = 240;
const TIME: &str = "'YYYY-MM-DD HH24:MI'";
/// The page for everybody on the site, and its words in SAM's languages.
const PAGE: &str = include_str!("progress_page.html");
const WORDS: &str = include_str!("progress_page.json");

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

async fn list(tx: &Transaction<'_>, project: &str) -> Result<ProgressLinks, Failure> {
    let rows = tx.query(&format!(
        "SELECT link_id, person, to_char(made_at AT TIME ZONE 'UTC', {TIME}), to_char(ends_at AT TIME ZONE 'UTC', {TIME}), jsonb_array_length(tasks),
                CASE WHEN ends_at > statement_timestamp() THEN token END, to_char(answered_at AT TIME ZONE 'UTC', {TIME}), coalesce(jsonb_array_length(answers), 0), coalesce(taken_at >= answered_at, false)
         FROM sam_progress_links WHERE project_id = $1 ORDER BY link_id DESC"), &[&project]).await?;
    Ok(ProgressLinks { links: rows.iter().map(|row| ProgressLink {
        id: row.get(0), person: row.get(1), asked: row.get(2), ends: row.get(3), activities: row.get::<_, i32>(4) as usize, token: row.get(5), answered: row.get(6), answers: row.get::<_, i32>(7) as usize, taken: row.get(8),
    }).collect(), message: None, made: None })
}

impl Store {
    pub(crate) async fn progress_links(&self, account: &Account, project: &str) -> Result<ProgressLinks, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_project(&tx, account, project, Privilege::EditActivities, false).await?;
        let links = list(&tx, project).await?;
        tx.commit().await?;
        Ok(links)
    }

    pub(crate) async fn change_progress_links(&self, account: &Account, project: &str, change: ProgressLinkChange) -> Result<ProgressLinks, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, account, project, Privilege::EditActivities, true).await?;
        // The numbers are given one after the other.
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
        let gone = || invalid("This question is no longer there.");
        let (message, made) = match change {
            ProgressLinkChange::Ask { person, activities } => {
                if crate::class::on() && !crate::class::sends_links(&tx, &account.id).await? {
                    match crate::authz::authorize_admin(&tx, account, true).await {
                        Err(Failure::AdminRequired) => return Err(invalid("Your teacher decides who may send links. Ask for it if you need one.")),
                        other => other?,
                    }
                }
                let person = person.trim().to_owned();
                if person.is_empty() || person.chars().count() > MOST_PERSON || person.chars().any(char::is_control) { return Err(invalid(format!("Write who it is for, in at most {MOST_PERSON} letters."))); }
                let count = tx.query_one("SELECT count(*) FILTER (WHERE project_id = $1 AND token IS NOT NULL AND ends_at > statement_timestamp()), coalesce(max(link_id), 0) + 1 FROM sam_progress_links", &[&project]).await?;
                if count.get::<_, i64>(0) >= MOST_LINKS { return Err(invalid(format!("This project has {MOST_LINKS} links that work already. Stop the old ones first."))); }
                let id: i64 = count.get(1);
                let loaded = Store::load_in(&tx, project, account, ProjectAccess::FullRead).await?;
                let (tasks, _) = phone::tasks(&loaded.project.state, &activities).map_err(Failure::Invalid)?;
                let data_date = loaded.project.state.document.input.project.data_date.clone();
                tx.execute(
                    "INSERT INTO sam_progress_links (link_id, project_id, token, person, made_by, ends_at, data_date, revision, tasks, project_name) VALUES ($1, $2, $3, $4, $5, statement_timestamp() + make_interval(days => $6), $7, $8, $9, $10)",
                    &[&id, &project, &passwords::opaque_id()?, &person, &account.id, &DAYS, &data_date, &loaded.project.revision, &serde_json::to_value(&tasks)?, &loaded.project.state.document.name]).await?;
                tx.execute(
                    "DELETE FROM sam_progress_links WHERE project_id = $1 AND (token IS NULL OR ends_at <= statement_timestamp())
                       AND link_id NOT IN (SELECT link_id FROM sam_progress_links WHERE project_id = $1 ORDER BY link_id DESC LIMIT $2)", &[&project, &MOST_LINKS]).await?;
                (format!("The link for {person} is ready. Send it to them; it works for {DAYS} days."), Some(id))
            }
            ProgressLinkChange::Stop { id } => {
                // One that was never answered has nothing left to look at.
                let row = tx.query_opt("UPDATE sam_progress_links SET token = NULL WHERE link_id = $1 AND project_id = $2 RETURNING person, answers IS NULL", &[&id, &project]).await?.ok_or_else(gone)?;
                if row.get(1) { tx.execute("DELETE FROM sam_progress_links WHERE link_id = $1", &[&id]).await?; }
                (format!("The link for {} no longer works.", row.get::<_, String>(0)), None)
            }
            ProgressLinkChange::Taken { id } => {
                let row = tx.query_opt("UPDATE sam_progress_links SET taken_at = statement_timestamp() WHERE link_id = $1 AND project_id = $2 AND answers IS NOT NULL RETURNING person", &[&id, &project]).await?.ok_or_else(gone)?;
                (format!("The answers of {} are looked over.", row.get::<_, String>(0)), None)
            }
        };
        let mut links = list(&tx, project).await?;
        (links.message, links.made) = (Some(message), made);
        tx.commit().await?;
        Ok(links)
    }

    /// What was asked and answered, for the planner's window to compare with the project.
    pub(crate) async fn progress_link_answers(&self, account: &Account, project: &str, link: i64) -> Result<Sent, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_project(&tx, account, project, Privilege::EditActivities, false).await?;
        let row = tx.query_opt("SELECT person, data_date, revision, tasks, answers FROM sam_progress_links WHERE link_id = $1 AND project_id = $2 AND answers IS NOT NULL", &[&link, &project]).await?
.ok_or_else(|| invalid("There is no answer to this question yet."))?;
        tx.commit().await?;
        Ok(Sent { from: row.get(0), data_date: row.get(1), revision: row.get(2), tasks: serde_json::from_value(row.get(3))?, answers: serde_json::from_value(row.get(4))? })
    }

    /// The page's list, for whoever has the link.
    async fn asked(&self, token: &str) -> Result<Asked, Failure> {
        let client = self.pool().get().await?;
        let row = client.query_opt(
            "SELECT l.project_name, l.person, coalesce(nullif(btrim(i.display_name), ''), l.made_by), l.tasks, l.answers, coalesce(l.taken_at >= l.answered_at, false)
             FROM sam_progress_links l LEFT JOIN sam_account_info i ON i.account_id = l.made_by
             WHERE l.token = $1 AND l.ends_at > statement_timestamp()", &[&token]).await?.ok_or(Failure::LinkClosed)?;
        let (mut tasks, mut answers) = asked_so_far(row.get(3), row.get(4), row.get(5))?;
        tasks.retain(|task| task.finished.is_none());
        answers.retain(|a| tasks.iter().any(|task| task.activity == a.activity));
        Ok(Asked { project: row.get(0), person: row.get(1), planner: row.get(2), tasks, answers })
    }

    async fn answer(&self, token: &str, answers: &[Answer]) -> Result<(), Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let row = tx.query_opt("SELECT link_id, tasks, answers, coalesce(taken_at >= answered_at, false) FROM sam_progress_links WHERE token = $1 AND ends_at > statement_timestamp() FOR UPDATE", &[&token]).await?.ok_or(Failure::LinkClosed)?;
        let (tasks, _) = asked_so_far(row.get(1), row.get(2), row.get(3))?;
        if answers.is_empty() { return Err(invalid("Tap Started or Finished first.")); }
        phone::check(&tasks, answers).map_err(Failure::Invalid)?;
        tx.execute("UPDATE sam_progress_links SET answers = $2, tasks = $3, answered_at = statement_timestamp() WHERE link_id = $1", &[&row.get::<_, i64>(0), &serde_json::to_value(answers)?, &serde_json::to_value(&tasks)?]).await?;
        tx.commit().await?;
        Ok(())
    }
}

/// What a link asks about now, and the answers that wait. Once a planner has looked them over they are part of the list, and the
/// next answers begin with nothing.
fn asked_so_far(tasks: serde_json::Value, answers: Option<serde_json::Value>, taken: bool) -> Result<(Vec<Task>, Vec<Answer>), Failure> {
    let (tasks, answers): (Vec<Task>, Vec<Answer>) = (serde_json::from_value(tasks)?, answers.map(serde_json::from_value).transpose()?.unwrap_or_default());
    Ok(if taken { (phone::carried(tasks, &answers), Vec::new()) } else { (tasks, answers) })
}

#[derive(Serialize)]
struct Asked { project: String, person: String, planner: String, tasks: Vec<Task>, answers: Vec<Answer> }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answers { answers: Vec<Answer> }

/// The page and its two calls, beside the API: they ask for no sign-in, only for the link.
pub(crate) fn router(store: Store) -> Router {
    Router::new().route("/p/{token}", get(page).post(take)).route("/p/{token}/list", get(give)).layer(DefaultBodyLimit::max(512 * 1024))
.layer(middleware::from_fn_with_state(Limits::default(), slow_down)).with_state(store)
}

async fn slow_down(State(limits): State<Limits>, ClientAddress(ip): ClientAddress, request: Request, next: Next) -> Response {
    if within_limit(&limits, ip, A_MINUTE) { next.run(request).await } else { private(StatusCode::TOO_MANY_REQUESTS.into_response()) }
}

/// A token as `passwords::opaque_id` makes them; anything else is no link and asks the database nothing.
pub(crate) fn token_of(text: &str) -> Result<&str, Failure> {
    if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) { Ok(text) } else { Err(Failure::LinkClosed) }
}

pub(crate) fn private(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    response
}

/// The same page for every link, also for one that has ended: the list says which it is.
async fn page() -> Result<Response, Failure> { one_page(&PAGE.replace("\"SAM_WORDS\"", WORDS)) }

/// A page that loads nothing else and talks only to this server.
pub(crate) fn one_page(html: &str) -> Result<Response, Failure> {
    let nonce = passwords::opaque_id()?;
    let mut response = private(Html(html.replace("SAM_NONCE", &nonce)).into_response());
    let policy = format!("default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; connect-src 'self'");
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_str(&policy).map_err(|_| Failure::Invariant("The page's rules could not be written."))?);
    response.headers_mut().insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    Ok(response)
}

async fn give(State(store): State<Store>, Path(token): Path<String>) -> Result<Response, Failure> {
    Ok(private(Json(store.asked(token_of(&token)?).await?).into_response()))
}

async fn take(State(store): State<Store>, Path(token): Path<String>, body: Bytes) -> Result<Response, Failure> {
    let answers: Answers = sam_domain::strict_json::parse(&body).map_err(Failure::Invalid)?;
    store.answer(token_of(&token)?, &answers.answers).await?;
    Ok(private(StatusCode::NO_CONTENT.into_response()))
}
