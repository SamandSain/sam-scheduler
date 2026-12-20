use super::*;
use axum::body::{Body, Bytes, to_bytes};
use sam_agent::{
    Context,
    mcp::{INSTRUCTIONS, SamMcp},
};
use sam_lan_client::{Client, RequestError};
use tower::ServiceExt;

const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];

/// A request always gets one response. There are no unsolicited server messages.
pub(super) async fn no_stream() -> Result<Response, Failure> {
    Ok((StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST")]).into_response())
}

pub(super) async fn authorized(service: &Service, headers: &HeaderMap) -> Result<SamMcp, Failure> {
    let digest = credential(headers).ok_or(Failure::Unauthorized)?;
    let base = origin(headers)?;
    let account = service.store.account(digest).await?;
    service.store.require_consent(&account).await?;
    let client = service.store.pool().get().await?;
    let row = client
.query_opt(
            "SELECT id,read_only FROM sam_agent_grants WHERE token_digest=$1
        AND (resource IS NULL OR resource=$2) AND least(access_until,expires_at)>now()",
            &[&digest.as_slice(), &format!("{base}/mcp")],
)
.await?
.ok_or(Failure::Unauthorized)?;
    touch(&client, &digest).await?;
    let key: String = row.get(0);
    let previews = {
        let mut caches = service.previews.lock().map_err(|_| Failure::PasswordBusy)?;
        caches.retain(|_, (time, _)| time.elapsed() < Duration::from_secs(1800));
        if caches.len() >= 256 && !caches.contains_key(&key) {
            if let Some(old) = caches
.iter()
.min_by_key(|(_, (time, _))| *time)
.map(|(id, _)| id.clone())
            {
                caches.remove(&old);
            }
        }
        let entry = caches
.entry(key)
.or_insert_with(|| (Instant::now(), Default::default()));
        entry.0 = Instant::now();
        entry.1.clone()
    };
    let token = headers[header::AUTHORIZATION]
.to_str()
.map_err(|_| Failure::Unauthorized)?
.split_once(' ')
.ok_or(Failure::Unauthorized)?
.1
.to_owned();
    let api = service.api.clone();
    let runtime = tokio::runtime::Handle::current();
    // The factory runs on the blocking command stack. Re-enter the original router, with
    // all normal authentication, resource visibility, body limits and transactional checks.
    let context = Context::remote(base.clone(), row.get(1), previews, move || {
        let api = api.clone();
        let runtime = runtime.clone();
        Client::in_process(
            &base,
            &token,
            Arc::new(move |request| {
                let invalid = || RequestError::new(None, None, "SAM could not read the project request.");
                let url = request.url();
                let target = &url[url::Position::BeforePath..];
                if !target.starts_with("/api/v1/") {
                    return Err(invalid());
                }
                let body = match request.body() {
                    None => Body::empty(),
                    Some(body) => Body::from(body.as_bytes().ok_or_else(invalid)?.to_vec()),
                };
                let mut inner = axum::http::Request::builder()
.method(request.method().clone())
.uri(target)
.body(body)
.map_err(|_| invalid())?;
                *inner.headers_mut() = request.headers().clone();
                inner.headers_mut().insert(
                    header::HOST,
                    HeaderValue::from_str(&url[url::Position::BeforeHost..url::Position::BeforePath])
.map_err(|_| invalid())?,
);
                runtime.block_on(async {
                    let response = api.clone().oneshot(inner).await.map_err(|_| invalid())?;
                    let (parts, body) = response.into_parts();
                    let bytes = to_bytes(body, usize::MAX).await.map_err(|_| invalid())?;
                    Ok(axum::http::Response::from_parts(parts, bytes).into())
                })
            }),
)
    });
    Ok(SamMcp::with_context(context))
}

fn error(code: i32, message: &str) -> Value {
    json!({"code":code,"message":message})
}

async fn dispatch(server: &SamMcp, method: &str, params: Value) -> Result<Value, Value> {
    let bad = || error(-32602, "Check the request parameters. Nothing was done.");
    macro_rules! result {
        ($call:expr) => {
            $call.await.map(|data| json!(data)).map_err(|e| json!(e))
        };
    }
    match method {
        "initialize" => {
            let requested = params["protocolVersion"].as_str().ok_or_else(bad)?;
            let version = if VERSIONS.contains(&requested) {
                requested
            } else {
                VERSIONS[0]
            };
            Ok(
                json!({"protocolVersion":version,"capabilities":{"tools":{},"resources":{}},
                "serverInfo":{"name":"sam-scheduler","title":"SAM Scheduler","version":env!("CARGO_PKG_VERSION")},
                "instructions":INSTRUCTIONS}),
)
        }
        "ping" => Ok(json!({})),
        "tools/list" => result!(server.list_tools_result()),
        "tools/call" => result!(server.call_tool_result(serde_json::from_value(params).map_err(|_| bad())?)),
        "resources/list" => result!(server.list_resources_result()),
        "resources/templates/list" => result!(server.list_resource_templates_result()),
        "resources/read" => result!(server.read_resource_result(serde_json::from_value(params).map_err(|_| bad())?)),
        _ => Err(error(-32601, "Unknown method.")),
    }
}

pub(super) async fn handle(
    axum::Extension(server): axum::Extension<Arc<SamMcp>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Failure> {
    if !headers
.get(header::CONTENT_TYPE)
.and_then(|v| v.to_str().ok())
.is_some_and(|v| {
            v.split(';')
.next()
.is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"))
        })
    {
        return Ok(StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response());
    }
    if headers
.get("mcp-protocol-version")
.is_some_and(|v| !v.to_str().is_ok_and(|s| VERSIONS.contains(&s)))
    {
        return Ok(StatusCode::BAD_REQUEST.into_response());
    }
    let fail = |code, message| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"jsonrpc":"2.0","id":null,
        "error":error(code,message)})),
)
.into_response()
    };
    let Ok(input) = serde_json::from_slice::<Value>(&body) else {
        return Ok(fail(-32700, "Invalid JSON."));
    };
    if input["jsonrpc"] != "2.0" {
        return Ok(fail(-32600, "Invalid request."));
    }
    let Some(method) = input["method"].as_str() else {
        if input.get("result").is_some() || input.get("error").is_some() {
            return Ok(StatusCode::ACCEPTED.into_response());
        }
        return Ok(fail(-32600, "Invalid request."));
    };
    let Some(id) = input.get("id") else {
        return Ok(StatusCode::ACCEPTED.into_response());
    };
    if !id.is_string() && !id.is_i64() && !id.is_u64() {
        return Ok(fail(-32600, "Invalid request ID."));
    }
    let reply = match dispatch(&server, method, input["params"].clone()).await {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(error) => json!({"jsonrpc":"2.0","id":id,"error":error}),
    };
    let accept = headers
.get(header::ACCEPT)
.and_then(|v| v.to_str().ok())
.unwrap_or("*/*");
    if accept.contains("text/event-stream") && !accept.contains("application/json") {
        Ok((
            [(header::CONTENT_TYPE, "text/event-stream")],
            format!("event: message\ndata: {reply}\n\n"),
)
.into_response())
    } else {
        Ok(Json(reply).into_response())
    }
}
