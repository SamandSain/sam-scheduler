//! Public clients use authorization code with S256. The browser holds only a short
//! sign-in session. The callback carries a one-use code, never an access token.
use super::*;
use axum::{Form, response::Html};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use sha2::{Digest, Sha256};

const READ: &str = "read";
const EDIT: &str = "read preview";
const SCOPES: [&str; 2] = ["read", "preview"];

pub(super) async fn resource(headers: HeaderMap) -> Result<Json<Value>, Failure> {
    let base = origin(&headers)?;
    Ok(Json(
        json!({"resource":format!("{base}/mcp"),"authorization_servers":[base],
        "scopes_supported":SCOPES,"bearer_methods_supported":["header"],"resource_name":"SAM Scheduler"}),
))
}

pub(super) async fn metadata(headers: HeaderMap) -> Result<Json<Value>, Failure> {
    let base = origin(&headers)?;
    Ok(Json(
        json!({"issuer":base,"authorization_endpoint":format!("{base}/oauth/authorize"),
        "registration_endpoint":format!("{base}/oauth/register"),"token_endpoint":format!("{base}/oauth/token"),
        "revocation_endpoint":format!("{base}/oauth/revoke"),"response_types_supported":["code"],
        "grant_types_supported":["authorization_code","refresh_token"],"code_challenge_methods_supported":["S256"],
        "token_endpoint_auth_methods_supported":["none"],"revocation_endpoint_auth_methods_supported":["none"],
        "client_id_metadata_document_supported":true,"scopes_supported":SCOPES}),
))
}

#[derive(Deserialize)]
pub(super) struct Registration {
    client_id: Option<String>,
    client_name: Option<String>,
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: Option<String>,
}

fn redirect_allowed(text: &str) -> bool {
    if text.len() > 2048 || text.contains(['\\', '#']) || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let Ok(url) = Url::parse(text) else { return false };
    if !url.username().is_empty()
        || url.password().is_some()
        || url
.query_pairs()
.any(|(key, _)| matches!(key.as_ref(), "code" | "state" | "error" | "iss"))
    {
        return false;
    }
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost")),
        "vscode" | "vscode-insiders" | "cursor" => url.host_str().is_some(),
        _ => false,
    }
}

fn validate(reg: &Registration) -> bool {
    (1..=16).contains(&reg.redirect_uris.len())
        && reg.redirect_uris.iter().all(|r| redirect_allowed(r))
        && reg.client_name.as_deref().is_none_or(valid_name)
        && reg.token_endpoint_auth_method.as_deref().is_none_or(|v| v == "none")
}

fn oauth_error(reason: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error":reason}))).into_response()
}

pub(super) async fn register(
    State(service): State<Service>,
    Json(reg): Json<Registration>,
) -> Result<Response, Failure> {
    if !validate(&reg) {
        return Ok(oauth_error("invalid_client_metadata"));
    }
    let id = opaque_id()?;
    let name = reg.client_name.as_deref().unwrap_or("Unnamed app");
    let client = service.store.pool().get().await?;
    client
.execute(
            "DELETE FROM sam_agent_clients c WHERE registered_at < now()-interval '90 days'
        AND NOT EXISTS (SELECT 1 FROM sam_agent_grants g WHERE g.client_id=c.client_id)",
            &[],
)
.await?;
    client
.execute(
            "INSERT INTO sam_agent_clients(client_id,name,redirects) VALUES ($1,$2,$3)",
            &[&id, &name, &reg.redirect_uris],
)
.await?;
    Ok((StatusCode::CREATED,Json(json!({"client_id":id,"client_name":name,"redirect_uris":reg.redirect_uris,
        "token_endpoint_auth_method":"none","grant_types":["authorization_code","refresh_token"],"response_types":["code"]}))).into_response())
}

// Metadata is public, fetched without cookies, redirects or proxies. Resolve once and pin a
// public address to the original TLS hostname. No access to internal services or the cell.
fn public_ip(ip: IpAddr) -> bool {
    let IpAddr::V4(v) = ip else { return false };
    let [a, b, c, _] = v.octets();
    !v.is_private()
        && !v.is_loopback()
        && !v.is_link_local()
        && !v.is_documentation()
        && a != 0
        && a < 224
        && !(a == 100 && (64..=127).contains(&b))
        && !(a == 192 && (b == 0 || (b == 88 && c == 99)))
        && !(a == 198 && matches!(b, 18 | 19))
}

const MAX_DOCUMENT_BYTES: usize = 32 * 1024;

fn metadata_url(id: &str) -> Option<Url> {
    if id.len() > 2048 || id.contains('\\') || id.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let url = Url::parse(id).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || url.path() == "/"
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    // A literal address would bypass the pinned DNS result.
    let domain = url.domain()?.trim_end_matches('.');
    if !domain.contains('.') || domain.ends_with(".local") || domain.ends_with(".localhost") {
        return None;
    }
    Some(url)
}

fn read_document(id: &str, body: impl std::io::Read) -> Option<Registration> {
    use std::io::Read;
    let mut data = Vec::new();
    body.take(MAX_DOCUMENT_BYTES as u64 + 1).read_to_end(&mut data).ok()?;
    if data.len() > MAX_DOCUMENT_BYTES {
        return None;
    }
    let reg: Registration = serde_json::from_slice(&data).ok()?;
    (validate(&reg) && reg.client_name.is_some() && reg.client_id.as_deref() == Some(id)).then_some(reg)
}

async fn document(id: &str) -> Option<Registration> {
    let url = metadata_url(id)?;
    let domain = url.domain()?;
    let addr = tokio::net::lookup_host((domain, 443))
.await
.ok()?
.find(|a| public_ip(a.ip()))?;
    // Use a blocking client on its own worker so the document is bounded even with no content length.
    let id = id.to_owned();
    let host = domain.to_owned();
    tokio::task::spawn_blocking(move || {
        let http = reqwest::blocking::Client::builder()
.no_proxy()
.redirect(reqwest::redirect::Policy::none())
.timeout(Duration::from_secs(5))
.resolve(&host, addr)
.build()
.ok()?;
        let reply = http.get(url).header(header::ACCEPT, "application/json").send().ok()?;
        if reply.status() != StatusCode::OK {
            return None;
        }
        read_document(&id, reply)
    })
.await
.ok()?
}

#[derive(Deserialize)]
pub(super) struct Ask {
    client_id: String,
    redirect_uri: String,
    response_type: String,
    code_challenge_method: String,
    code_challenge: String,
    state: Option<String>,
    resource: Option<String>,
    scope: Option<String>,
}

fn invalid() -> Failure {
    Failure::Invalid("SAM could not verify this app or its return address. Start again from the app.".into())
}

fn matches_redirect(registered: &[String], uri: &str) -> bool {
    registered.iter().any(|s| s == uri)
}

async fn verify(store: &Store, base: &str, ask: &Ask) -> Result<String, Failure> {
    if ask.response_type != "code"
        || ask.code_challenge_method != "S256"
        || !B64.decode(&ask.code_challenge).is_ok_and(|v| v.len() == 32)
        || ask.resource.as_deref().is_some_and(|r| r != format!("{base}/mcp"))
        || ask
.scope
.as_deref()
.is_some_and(|s| s.split_whitespace().any(|s| !SCOPES.contains(&s)))
        || ask.state.as_ref().is_some_and(|s| s.len() > 4096)
        || !redirect_allowed(&ask.redirect_uri)
    {
        return Err(invalid());
    }
    let (name, redirects): (String, Vec<String>) = if ask.client_id.starts_with("https://") {
        let doc = tokio::time::timeout(Duration::from_secs(8), document(&ask.client_id))
.await
.ok()
.flatten()
.ok_or_else(invalid)?;
        (doc.client_name.ok_or_else(invalid)?, doc.redirect_uris)
    } else {
        let row = store
.pool()
.get()
.await?
.query_opt(
                "SELECT name,redirects FROM sam_agent_clients WHERE client_id=$1",
                &[&ask.client_id],
)
.await?
.ok_or_else(invalid)?;
        (row.get(0), row.get(1))
    };
    if !matches_redirect(&redirects, &ask.redirect_uri) {
        return Err(invalid());
    }
    Ok(name)
}

pub(super) async fn describe(
    State(service): State<Service>,
    headers: HeaderMap,
    Json(ask): Json<Ask>,
) -> Result<Json<Value>, Failure> {
    let name = verify(&service.store, &origin(&headers)?, &ask).await?;
    Ok(Json(json!({"name":name})))
}

pub(super) async fn page() -> Result<Response, Failure> {
    let nonce = opaque_id()?;
    let mut response = Html(include_str!("consent.html").replace("SAM_NONCE", &nonce)).into_response();
    let site = crate::cloud_sign_in::config()?.map(|c| c.site).unwrap_or_default();
    let policy = format!(
        "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; connect-src 'self' {site}"
);
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_str(&policy).map_err(|_| invalid())?,
);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    Ok(response)
}

#[derive(Deserialize)]
pub(super) struct Decision {
    request: Ask,
    name: String,
    read_only: bool,
    allow: bool,
}

pub(super) async fn consent(
    State(service): State<Service>,
    headers: HeaderMap,
    Json(decision): Json<Decision>,
) -> Result<Json<Value>, Failure> {
    let base = origin(&headers)?;
    let ask = decision.request;
    let name = verify(&service.store, &base, &ask).await?;
    if name != decision.name {
        return Err(invalid());
    }
    let mut redirect = Url::parse(&ask.redirect_uri).map_err(|_| invalid())?;
    if let Some(state) = &ask.state {
        redirect.query_pairs_mut().append_pair("state", state);
    }
    if !decision.allow {
        redirect.query_pairs_mut().append_pair("error", "access_denied");
    } else {
        let account = person(&service.store, &headers).await?;
        let read_only = decision.read_only
            || ask
.scope
.as_ref()
.is_some_and(|s| !s.split_whitespace().any(|w| w == "preview"));
        let code = B64.encode(crate::passwords::random_bytes()?);
        let digest = Sha256::digest(code.as_bytes()).to_vec();
        let mut client = service.store.pool().get().await?;
        let tx = client.transaction().await?;
        authz::authorize_active_for_write(&tx, &account).await?;
        // Only a fresh interactive session may authorize another app.
        if tx
.query_opt(
                "SELECT 1 FROM sam_password_sessions WHERE token_digest=$1 AND account_id=$2
            AND expires_at > now() + interval '11 hours 45 minutes'",
                &[&account.token_digest.as_slice(), &account.id],
)
.await?
.is_none()
        {
            return Err(Failure::Unauthorized);
        }
        tx.execute("DELETE FROM sam_agent_codes WHERE expires_at<=now()", &[])
.await?;
        tx.execute(
            "INSERT INTO sam_agent_codes(digest,account_id,client_id,name,redirect_uri,resource,challenge,read_only)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
            &[
                &digest,
                &account.id,
                &ask.client_id,
                &name,
                &ask.redirect_uri,
                &format!("{base}/mcp"),
                &ask.code_challenge,
                &read_only,
            ],
)
.await?;
        tx.commit().await?;
        redirect.query_pairs_mut().append_pair("code", &code);
    }
    Ok(Json(json!({"redirect":redirect.as_str()})))
}

#[derive(Deserialize)]
pub(super) struct Exchange {
    grant_type: String,
    client_id: String,
    code: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
    resource: Option<String>,
    scope: Option<String>,
}

fn challenge(verifier: &str) -> Option<String> {
    if !(43..=128).contains(&verifier.len())
        || !verifier
.bytes()
.all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    {
        return None;
    }
    Some(B64.encode(Sha256::digest(verifier.as_bytes())))
}

pub(super) async fn exchange(
    State(service): State<Service>,
    headers: HeaderMap,
    Form(form): Form<Exchange>,
) -> Result<Response, Failure> {
    let resource = format!("{}/mcp", origin(&headers)?);
    if form.resource.as_ref().is_some_and(|r| *r != resource) {
        return Ok(oauth_error("invalid_target"));
    }
    let access = opaque_id()?;
    let refresh = opaque_id()?;
    let access_hash = Sha256::digest(access.as_bytes()).to_vec();
    let refresh_hash = Sha256::digest(refresh.as_bytes()).to_vec();
    let mut client = service.store.pool().get().await?;
    let tx = client.transaction().await?;
    tx.execute("DELETE FROM sam_agent_grants WHERE expires_at<=now()", &[])
.await?;
    let read_only: bool = match form.grant_type.as_str() {
        "authorization_code" => {
            let (Some(code), Some(redirect), Some(proof)) = (
                form.code,
                form.redirect_uri,
                form.code_verifier.as_deref().and_then(challenge),
) else {
                return Ok(oauth_error("invalid_grant"));
            };
            let hash = Sha256::digest(code.as_bytes()).to_vec();
            // Use the same lock order as password resets and account deactivation.
            if tx
.query_opt(
                    "SELECT 1 FROM sam_accounts a JOIN sam_agent_codes c USING(account_id)
                WHERE c.digest=$1 AND NOT a.disabled FOR SHARE OF a",
                    &[&hash],
)
.await?
.is_none()
            {
                return Ok(oauth_error("invalid_grant"));
            }
            let Some(row) = tx
.query_opt(
                    "DELETE FROM sam_agent_codes c USING sam_accounts a
                WHERE c.digest=$1 AND c.client_id=$2 AND c.redirect_uri=$3 AND c.resource=$4 AND c.challenge=$5
                AND c.expires_at>now() AND a.account_id=c.account_id AND NOT a.disabled
                RETURNING c.account_id,c.name,c.read_only",
                    &[&hash, &form.client_id, &redirect, &resource, &proof],
)
.await?
            else {
                return Ok(oauth_error("invalid_grant"));
            };
            let owner: String = row.get(0);
            let name: String = row.get(1);
            let restricted: bool = row.get(2);
            tx.execute("INSERT INTO sam_agent_grants(id,account_id,client_id,resource,name,read_only,prefix,token_digest,
                access_until,refresh_digest,expires_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,now()+interval '10 minutes',$9,now()+interval '30 days')",
                &[&opaque_id()?,&owner,&form.client_id,&resource,&name,&restricted,&&access[..8],&access_hash,&refresh_hash]).await?;
            restricted
        }
        "refresh_token" => {
            let Some(old) = form.refresh_token else {
                return Ok(oauth_error("invalid_grant"));
            };
            let hash = Sha256::digest(old.as_bytes()).to_vec();
            let Some(row) = tx
.query_opt(
                    "UPDATE sam_agent_grants g SET token_digest=$1,prefix=$2,
                access_until=least(now()+interval '10 minutes',g.expires_at),refresh_digest=$3 FROM sam_accounts a
                WHERE g.refresh_digest=$4 AND g.client_id=$5 AND g.resource=$6 AND g.expires_at>now()
                AND a.account_id=g.account_id AND NOT a.disabled RETURNING g.id,g.read_only",
                    &[
                        &access_hash,
                        &&access[..8],
                        &refresh_hash,
                        &hash,
                        &form.client_id,
                        &resource,
                    ],
)
.await?
            else {
                // A spent refresh value has surfaced again. Invalidate the whole connection.
                tx.execute(
                    "DELETE FROM sam_agent_grants g USING sam_spent_refresh s
                    WHERE s.grant_id=g.id AND s.digest=$1 AND g.client_id=$2 AND g.resource=$3",
                    &[&hash, &form.client_id, &resource],
)
.await?;
                tx.commit().await?;
                return Ok(oauth_error("invalid_grant"));
            };
            let grant: String = row.get(0);
            tx.execute(
                "INSERT INTO sam_spent_refresh(digest,grant_id) VALUES ($1,$2)",
                &[&hash, &grant],
)
.await?;
            row.get(1)
        }
        _ => return Ok(oauth_error("unsupported_grant_type")),
    };
    let scope = if read_only { READ } else { EDIT };
    if form.scope.as_ref().is_some_and(|s| s != scope) {
        return Ok(oauth_error("invalid_scope"));
    }
    tx.commit().await?;
    Ok(Json(
        json!({"access_token":access,"token_type":"Bearer","expires_in":600,"scope":scope,"refresh_token":refresh}),
)
.into_response())
}

#[derive(Deserialize)]
pub(super) struct Revocation {
    token: String,
    client_id: Option<String>,
}

pub(super) async fn revoke(
    State(service): State<Service>,
    Form(form): Form<Revocation>,
) -> Result<StatusCode, Failure> {
    let hash = Sha256::digest(form.token.as_bytes()).to_vec();
    service
.store
.pool()
.get()
.await?
.execute(
            "DELETE FROM sam_agent_grants WHERE (token_digest=$1 OR refresh_digest=$1)
        AND client_id IS NOT NULL AND ($2::text IS NULL OR client_id=$2)",
            &[&hash, &form.client_id],
)
.await?;
    Ok(StatusCode::OK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_match_the_complete_string_and_web_callbacks_need_https() {
        let registered = vec!["https://client.example/callback".to_owned()];
        assert!(matches_redirect(&registered, &registered[0]));
        assert!(!matches_redirect(&registered, "https://client.example/callback/"));
        assert!(!matches_redirect(&registered, "https://client.example/callback?next=1"));
        assert!(!redirect_allowed("http://client.example/callback"));
        assert!(!redirect_allowed("https://client.example/callback#fragment"));
        assert!(redirect_allowed("http://127.0.0.1:31337/signed-in"));
    }

    #[test]
    fn metadata_cannot_follow_a_private_or_loopback_address() {
        for address in [
            "127.0.0.1",
            "10.3.4.5",
            "192.168.0.1",
            "172.16.3.4",
            "169.254.169.254",
            "::1",
            "::ffff:127.0.0.1",
            "fe80::1",
            "fd00::1",
            "100.64.1.1",
        ] {
            assert!(!public_ip(address.parse().unwrap()));
        }
        for url in [
            "http://client.example/id",
            "https://127.0.0.1/id",
            "https://[::1]/id",
            "https://169.254.169.254/id",
            "https://app.local./id",
            "https://app.localhost/id",
            "https://client.example:8443/id",
        ] {
            assert!(metadata_url(url).is_none(), "{url}");
        }
    }

    #[test]
    fn metadata_must_match_the_client_and_fit_even_without_a_content_length() {
        let id = "https://client.example/id";
        assert!(metadata_url(id).is_some());
        let mut data = serde_json::to_vec(&json!({
            "client_id": id, "client_name": "Planner app",
            "redirect_uris": ["https://client.example/callback"]
        })).unwrap();
        data.resize(MAX_DOCUMENT_BYTES, b' ');
        assert!(read_document(id, data.as_slice()).is_some());
        assert!(read_document("https://other.example/id", data.as_slice()).is_none());
        data.push(b' ');
        assert!(read_document(id, data.as_slice()).is_none());
    }

    #[test]
    fn verifier_has_the_required_length_and_url_safe_alphabet() {
        assert!(challenge(&"a".repeat(42)).is_none());
        assert!(challenge(&".".repeat(129)).is_none());
        assert!(challenge(&"+".repeat(64)).is_none());
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").as_deref(),
            Some("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
);
    }
}
