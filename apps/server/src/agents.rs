//! Remote tools, interactive authorization and personal access on this server.
mod oauth;
#[cfg(test)]
mod tests;
mod transport;

use crate::{
    api::credential,
    authz,
    client_address::ClientAddress,
    error::Failure,
    passwords::opaque_id,
    store::{Account, Store, token_digest},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, MatchedPath, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio_postgres::Transaction;

/// Requests of the last minute by address, for what asks for no sign-in.
pub(crate) type Limits = Arc<Mutex<HashMap<Option<IpAddr>, (Instant, u32)>>>;

#[derive(Clone)]
struct Service {
    store: Store,
    api: Router,
    previews: Arc<Mutex<HashMap<String, (Instant, sam_agent::PreviewCache)>>>,
    limits: Limits,
}

pub(crate) fn router(store: Store, api: Router) -> Router {
    let service = Service {
        store,
        api,
        previews: Default::default(),
        limits: Default::default(),
    };
    Router::new()
.route("/.well-known/oauth-protected-resource", get(oauth::resource))
.route("/.well-known/oauth-protected-resource/mcp", get(oauth::resource))
.route("/.well-known/oauth-authorization-server", get(oauth::metadata))
.route("/oauth/register", post(oauth::register))
.route("/oauth/authorize", get(oauth::page).post(oauth::consent))
.route("/oauth/client", post(oauth::describe))
.route("/oauth/token", post(oauth::exchange))
.route("/oauth/revoke", post(oauth::revoke))
.route("/api/v1/agents", get(list).post(create))
.route("/api/v1/agents/revoke", post(disconnect))
.layer(DefaultBodyLimit::max(32 * 1024))
.route(
            "/mcp",
            post(transport::handle)
.get(transport::no_stream)
.layer(DefaultBodyLimit::max(12 * 1024 * 1024)),
)
.layer(middleware::from_fn_with_state(service.clone(), protect))
.with_state(service)
}

// Pin cloud sign-in and token audiences to the configured address. On a shared server
// construct the public HTTPS origin from the authority, never from forwarded headers.
fn origin(headers: &HeaderMap) -> Result<String, Failure> {
    let bad = || Failure::Invalid("Use this server's own address.".into());
    let host = headers
.get(header::HOST)
.and_then(|s| s.to_str().ok())
.ok_or_else(bad)?;
    let authority = host.parse::<axum::http::uri::Authority>().map_err(|_| bad())?;
    if host.contains('@') {
        return Err(bad());
    }
    let scheme = if matches!(authority.host(), "localhost" | "127.0.0.1" | "[::1]") {
        "http"
    } else {
        "https"
    };
    let url = Url::parse(&format!("{scheme}://{host}")).map_err(|_| bad())?;
    let value = url.origin().ascii_serialization();
    if let Some(config) = crate::cloud_sign_in::config()? {
        if config.address.trim_end_matches('/') != value {
            return Err(bad());
        }
    }
    Ok(value)
}

pub(crate) fn within_limit(limits: &Limits, ip: Option<IpAddr>, most: u32) -> bool {
    let Ok(mut limits) = limits.lock() else {
        return false;
    };
    limits.retain(|_, (time, _)| time.elapsed() < Duration::from_secs(60));
    if limits.len() >= 8192 && !limits.contains_key(&ip) {
        return false;
    }
    let (_, count) = limits.entry(ip).or_insert_with(|| (Instant::now(), 0));
    *count = count.saturating_add(1);
    *count <= most
}

async fn protect(
    State(service): State<Service>,
    ClientAddress(ip): ClientAddress,
    mut request: Request,
    next: Next,
) -> Response {
    let Ok(base) = origin(request.headers()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let path = request.uri().path();
    let mcp = path == "/mcp";
    let public =
        path.starts_with("/.well-known/") || matches!(path, "/oauth/register" | "/oauth/token" | "/oauth/revoke");
    let preflight = request.method() == Method::OPTIONS;
    if !public
        && request
.headers()
.get(header::ORIGIN)
.is_some_and(|v| v.as_bytes() != base.as_bytes())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = if public && preflight {
        StatusCode::NO_CONTENT.into_response()
    } else if mcp {
        // Authenticate before buffering the MCP body.
        match transport::authorized(&service, request.headers()).await {
            Ok(server) => {
                request.extensions_mut().insert(Arc::new(server));
                next.run(request).await
            }
            Err(e) => e.into_response(),
        }
    } else if !within_limit(&service.limits, ip, 60) {
        StatusCode::TOO_MANY_REQUESTS.into_response()
    } else {
        next.run(request).await
    };
    let status = response.status();
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    if public {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, OPTIONS"),
);
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Content-Type, MCP-Protocol-Version"),
);
    }
    if status == StatusCode::UNAUTHORIZED {
        advertise_resource(headers, &base);
    }
    response
}

fn advertise_resource(headers: &mut HeaderMap, base: &str) {
    if let Ok(value) = HeaderValue::from_str(&format!(
        "Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource\""
)) {
        headers.insert(header::WWW_AUTHENTICATE, value);
    }
}

/// Only project operations. No account, mail, admin, direct edits or token management.
/// A preview never writes a project. Commit handlers still verify their own approval.
fn permitted(path: &str, method: &Method, read_only: bool) -> bool {
    let Some(route) = path.strip_prefix("/api/v1/") else {
        return false;
    };
    if *method == Method::GET {
        return matches!(
            route,
            "projects"
                | "preferences"
                | "eps"
                | "eps/directory"
                | "enterprise-codes"
                | "currencies"
                | "obs"
                | "cpp-templates"
                | "funding-dictionary"
                | "admin-categories"
                | "planner-profiles"
                | "layout-scopes"
                | "portfolios"
                | "exchange-templates"
                | "projects/{id}"
                | "projects/{id}/lock"
                | "projects/{id}/export-base"
                | "projects/{id}/layouts"
                | "projects/{id}/reports"
                | "projects/{id}/shared-records"
                | "projects/{id}/shared-record"
                | "projects/{id}/performance-fields"
);
    }
    if *method != Method::POST {
        return false;
    }
    if matches!(
        route,
        "project-groups/open"
            | "project-checker"
            | "projects/{id}/role-limits"
            | "projects/{id}/project-detail"
            | "projects/{id}/check-schedule"
            | "projects/{id}/reports-run"
            | "projects/{id}/cpp-export"
            | "projects/{id}/cpp-export-preview"
) {
        return true;
    }
    let preview = route.strip_suffix("-preview");
    if read_only && preview.is_none() {
        return false;
    }
    let action = preview.unwrap_or(route);
    if matches!(
        action,
        "new-project"
            | "project-groups/schedule"
            | "project-groups/options"
            | "project-groups/conversion"
            | "project-groups/leveling"
) {
        return true;
    }
    matches!(
        action.strip_prefix("projects/{id}/"),
        Some(
            "schedule"
                | "summary"
                | "edit-schedule"
                | "wbs"
                | "calendars"
                | "activity-network"
                | "resource-network"
                | "resource-availability"
                | "resource-distribution"
                | "finance-network"
                | "cost-network"
                | "risks"
                | "top-down"
                | "thresholds"
                | "controls-network"
                | "global-change"
                | "reflection"
                | "project-record"
                | "udfs"
                | "codes"
                | "activity-codes"
                | "activity-udfs"
                | "baseline-maintenance"
                | "baseline-conversion"
                | "layouts"
                | "copy"
                | "reflection-project"
                | "rename"
)
)
}

pub(crate) async fn check_api(
    store: &Store,
    digest: [u8; 32],
    path: Option<&MatchedPath>,
    method: &Method,
    headers: &HeaderMap,
) -> Result<(), Failure> {
    let client = store.pool().get().await?;
    let row = client
.query_opt(
            "SELECT g.read_only, g.resource FROM sam_active_credentials a
        LEFT JOIN sam_agent_grants g ON a.token_digest=g.token_digest WHERE a.token_digest=$1",
            &[&digest.as_slice()],
)
.await?
.ok_or(Failure::Unauthorized)?;
    let Some(read_only) = row.get::<_, Option<bool>>(0) else {
        return Ok(());
    };
    let path = path.ok_or(Failure::Forbidden)?.as_str();
    if !permitted(path, method, read_only) {
        return Err(Failure::Forbidden);
    }
    if let Some(resource) = row.get::<_, Option<String>>(1) {
        if resource != format!("{}/mcp", origin(headers)?) {
            return Err(Failure::Unauthorized);
        }
    }
    touch(&client, &digest).await
}

async fn touch(client: &deadpool_postgres::Client, digest: &[u8; 32]) -> Result<(), Failure> {
    client
.execute(
            "UPDATE sam_agent_grants SET last_used=now() WHERE token_digest=$1
        AND (last_used IS NULL OR last_used < now() - interval '1 minute')",
            &[&digest.as_slice()],
)
.await?;
    Ok(())
}

pub(crate) async fn attribute(
    tx: &Transaction<'_>,
    actor: &Account,
    project: &str,
    revision: i64,
) -> Result<(), Failure> {
    tx.execute(
        "UPDATE sam_project_revisions SET via_app=g.name FROM sam_agent_grants g
        WHERE project_id=$1 AND revision=$2 AND g.token_digest=$3 AND g.account_id=$4",
        &[&project, &revision, &actor.token_digest.as_slice(), &actor.id],
)
.await?;
    Ok(())
}

async fn person(store: &Store, headers: &HeaderMap) -> Result<Account, Failure> {
    let digest = credential(headers).ok_or(Failure::Unauthorized)?;
    let account = store.account(digest).await?;
    // Everybody who opened one link shares its account, so nobody connects an app or makes a token with it.
    if account.guest == Some(crate::sharing::Guest::Link) {
        return Err(Failure::Forbidden);
    }
    if store
.pool()
.get()
.await?
.query_opt(
            "SELECT 1 FROM sam_agent_grants WHERE token_digest=$1",
            &[&digest.as_slice()],
)
.await?
.is_some()
    {
        return Err(Failure::Forbidden);
    }
    store.require_consent(&account).await?;
    Ok(account)
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 100
        && !name
.chars()
.any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

#[derive(Deserialize)]
struct NewToken {
    name: String,
    read_only: bool,
    days: i32,
}

async fn create(
    State(service): State<Service>,
    headers: HeaderMap,
    Json(new): Json<NewToken>,
) -> Result<Json<Value>, Failure> {
    let actor = person(&service.store, &headers).await?;
    if !valid_name(&new.name) || !(1..=365).contains(&new.days) {
        return Err(Failure::Invalid(
            "Give the token a short name and an expiry of 1 to 365 days.".into(),
));
    }
    let mut client = service.store.pool().get().await?;
    let tx = client.transaction().await?;
    authz::authorize_active_for_write(&tx, &actor).await?;
    let token = opaque_id()?;
    let digest = token_digest(&token).ok_or(Failure::Unauthorized)?;
    let id = opaque_id()?;
    tx.execute(
        "INSERT INTO sam_agent_grants(id,account_id,name,read_only,prefix,token_digest,access_until,expires_at)
        VALUES ($1,$2,$3,$4,$5,$6,now()+make_interval(days=>$7),now()+make_interval(days=>$7))",
        &[
            &id,
            &actor.id,
            &new.name.trim(),
            &new.read_only,
            &&token[..8],
            &digest.as_slice(),
            &new.days,
        ],
)
.await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"token":token})))
}

#[derive(Deserialize)]
struct Owner {
    account: Option<String>,
}

async fn list(
    State(service): State<Service>,
    headers: HeaderMap,
    axum::extract::Query(owner): axum::extract::Query<Owner>,
) -> Result<Json<Value>, Failure> {
    let actor = person(&service.store, &headers).await?;
    let account = owner.account.as_ref().unwrap_or(&actor.id);
    let mut client = service.store.pool().get().await?;
    let tx = client.transaction().await?;
    if account != &actor.id {
        authz::authorize_admin(&tx, &actor, false).await?;
    }
    let rows = tx
.query(
            "SELECT id,name,read_only,prefix,last_used::text,expires_at::text,client_id IS NOT NULL
        FROM sam_agent_grants WHERE account_id=$1 AND expires_at>now() ORDER BY name,id",
            &[account],
)
.await?;
    let result: Vec<_> = rows
.iter()
.map(|row| {
            json!({
                "id":row.get::<_,String>(0),"name":row.get::<_,String>(1),"read_only":row.get::<_,bool>(2),
                "prefix":row.get::<_,String>(3),"last_used":row.get::<_,Option<String>>(4),
                "expires":row.get::<_,String>(5),"oauth":row.get::<_,bool>(6)
            })
        })
.collect();
    Ok(Json(json!(result)))
}

#[derive(Deserialize)]
struct Revoke {
    id: String,
}

async fn disconnect(
    State(service): State<Service>,
    headers: HeaderMap,
    Json(request): Json<Revoke>,
) -> Result<Json<Value>, Failure> {
    let actor = person(&service.store, &headers).await?;
    let mut client = service.store.pool().get().await?;
    let tx = client.transaction().await?;
    let owner: String = tx
.query_opt("SELECT account_id FROM sam_agent_grants WHERE id=$1", &[&request.id])
.await?
.ok_or(Failure::NotFound)?
.get(0);
    if actor.id != owner {
        authz::authorize_admin(&tx, &actor, true).await?;
    } else {
        authz::authorize_active_for_write(&tx, &actor).await?;
    }
    tx.execute(
        "DELETE FROM sam_agent_grants WHERE id=$1 AND account_id=$2",
        &[&request.id, &owner],
)
.await?;
    tx.commit().await?;
    Ok(Json(json!({"revoked":true})))
}

// The cloud portal returns to "/" with a fragment. Only a pending sign-in sets
// this short-lived marker. Tab-local state and the verifier stay in the browser.
pub(crate) async fn cloud_return(mut request: Request, next: Next) -> Response {
    // HTTP/2 can send only:authority. Preserve the same host check on every route.
    if !request.headers().contains_key(header::HOST) {
        if let Some(authority) = request
.uri()
.authority()
.and_then(|a| HeaderValue::from_str(a.as_str()).ok())
        {
            request.headers_mut().insert(header::HOST, authority);
        }
    }
    let pending = request.uri().path() == "/"
        && request.method() == Method::GET
        && request
.headers()
.get(header::COOKIE)
.and_then(|v| v.to_str().ok())
.is_some_and(|v| v.split(';').any(|p| p.trim() == "__Host-sam-connect=1"));
    if !pending {
        let authority = request.headers().get(header::HOST).cloned();
        let mut response = next.run(request).await;
        if response.status() == StatusCode::UNAUTHORIZED
            && let Some(host) = authority
        {
            let mut headers = HeaderMap::new();
            headers.insert(header::HOST, host);
            if let Ok(base) = origin(&headers) {
                advertise_resource(response.headers_mut(), &base);
            }
        }
        return response;
    }
    let mut reply = oauth::page().await.into_response();
    reply.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static("__Host-sam-connect=; Path=/; Secure; SameSite=Lax; Max-Age=0"),
);
    reply
}
