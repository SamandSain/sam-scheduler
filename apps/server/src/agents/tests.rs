use super::*;
use axum::body::{Body, to_bytes};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

#[test]
fn scoped_api_never_inherits_administration_or_an_unreviewed_write() {
    for read_only in [true, false] {
        assert!(!permitted("/api/v1/admin/accounts", &Method::GET, read_only));
        assert!(!permitted("/api/v1/admin/accounts-preview", &Method::POST, read_only));
        assert!(!permitted("/api/v1/agents", &Method::POST, read_only));
        assert!(!permitted(
            "/api/v1/projects/{id}/lock-exclusive",
            &Method::POST,
            read_only
));
        assert!(permitted(
            "/api/v1/projects/{id}/schedule-preview",
            &Method::POST,
            read_only
));
        assert_eq!(
            permitted("/api/v1/projects/{id}/schedule", &Method::POST, read_only),
            !read_only
);
    }
}

#[test]
fn remote_context_cannot_reach_local_files_or_another_origin() {
    let context = sam_agent::Context::remote("https://team.example".into(), false, Default::default(), || panic!());
    assert!(context.resolve_target(Some("plan.db"), None).is_err());
    assert!(context.resolve_target(None, Some("https://elsewhere.example")).is_err());
    assert!(context.input_path("plan.db").is_err());
    assert!(context.output_path("plan.db").is_err());
    assert!(context.check_host("localhost").is_err());
}

async fn send(api: &Router, method: Method, path: &str, token: &str, data: Value) -> (StatusCode, HeaderMap, Value) {
    let form = matches!(path, "/oauth/token" | "/oauth/revoke");
    let bytes = if form {
        let mut body = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in data.as_object().unwrap() {
            body.append_pair(k, v.as_str().unwrap());
        }
        body.finish().into_bytes()
    } else {
        serde_json::to_vec(&data).unwrap()
    };
    let mut request = axum::http::Request::builder()
.method(method)
.uri(path)
.header(header::HOST, "team.example")
.header(
            header::CONTENT_TYPE,
            if form {
                "application/x-www-form-urlencoded"
            } else {
                "application/json"
            },
);
    if !token.is_empty() {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = api
.clone()
.oneshot(request.body(Body::from(bytes)).unwrap())
.await
.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 16 << 20).await.unwrap();
    (
        parts.status,
        parts.headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
)
}

async fn post(api: &Router, path: &str, token: &str, data: Value) -> Value {
    let (status, _, body) = send(api, Method::POST, path, token, data).await;
    assert!(status.is_success(), "{path} returned {status}");
    body
}

struct Lab {
    root: Store,
    schema: String,
    store: Store,
    api: Router,
    session: String,
}

impl Lab {
    async fn start() -> Option<Self> {
        let url = std::env::var("SAM_TEST_DATABASE_URL").ok()?;
        let root = Store::connect(&url).unwrap();
        let schema = format!("agents_{}", &opaque_id().unwrap()[..16]);
        root.pool()
.get()
.await
.unwrap()
.batch_execute(&format!("CREATE SCHEMA {schema}"))
.await
.unwrap();
        let mut config: tokio_postgres::Config = url.parse().unwrap();
        config.options(&format!("-c search_path={schema}"));
        let store = Store::connect_config(config).unwrap();
        store.migrate().await.unwrap();
        let session = opaque_id().unwrap();
        store
.provision_account("planner", token_digest(&opaque_id().unwrap()).unwrap())
.await
.unwrap();
        store
.pool()
.get()
.await
.unwrap()
.execute(
                "INSERT INTO sam_password_sessions(account_id,token_digest,expires_at)
            VALUES ('planner',$1,now()+interval '12 hours')",
                &[&token_digest(&session).unwrap().as_slice()],
)
.await
.unwrap();
        let api = crate::api::router(store.clone());
        Some(Self {
            root,
            schema,
            store,
            api,
            session,
        })
    }
    async fn finish(self) {
        self.root
.pool()
.get()
.await
.unwrap()
.batch_execute(&format!("DROP SCHEMA {} CASCADE", self.schema))
.await
.unwrap();
    }
}

#[tokio::test]
async fn a_current_version_cannot_hide_missing_agent_schema_objects() {
    let Some(lab) = Lab::start().await else { return };
    lab.store.check_schema().await.unwrap();
    let client = lab.store.pool().get().await.unwrap();
    client.batch_execute("ALTER TABLE sam_project_revisions RENAME COLUMN via_app TO missing_app")
.await.unwrap();
    assert!(lab.store.check_schema().await.is_err());
    assert!(lab.store.migrate().await.is_err());
    client.batch_execute(
        "ALTER TABLE sam_project_revisions RENAME COLUMN missing_app TO via_app;
         ALTER TABLE sam_agent_grants RENAME TO missing_grants"
).await.unwrap();
    assert!(lab.store.check_schema().await.is_err());
    drop(client);
    lab.finish().await;
}

#[tokio::test]
async fn personal_tokens_are_scoped_hashed_expiring_and_revocable() {
    let Some(lab) = Lab::start().await else { return };
    let api = &lab.api;
    let make = json!({"name":"Reports","days":7,"read_only":true});
    let result = post(api, "/api/v1/agents", &lab.session, make.clone()).await;
    let token = result["token"].as_str().unwrap();
    let digest = token_digest(token).unwrap();
    assert_eq!(lab.store.account(digest).await.unwrap().id, "planner");
    assert_eq!(
        send(api, Method::POST, "/api/v1/agents", token, make.clone()).await.0,
        StatusCode::FORBIDDEN
);
    assert_eq!(
        send(api, Method::GET, "/api/v1/admin/accounts", token, Value::Null)
.await
.0,
        StatusCode::FORBIDDEN
);
    assert_eq!(
        send(api, Method::GET, "/api/v1/projects", token, Value::Null).await.0,
        StatusCode::OK
);
    let (_, _, list) = send(api, Method::GET, "/api/v1/agents", &lab.session, Value::Null).await;
    assert!(!list.to_string().contains(token));
    assert_eq!(list[0]["prefix"], &token[..8]);
    assert!(list[0]["last_used"].is_string());
    let client = lab.store.pool().get().await.unwrap();
    let row: String = client
.query_one(
            "SELECT to_jsonb(g)::text FROM sam_agent_grants g WHERE token_digest=$1",
            &[&digest.as_slice()],
)
.await
.unwrap()
.get(0);
    assert!(!row.contains(token));
    post(api, "/api/v1/agents/revoke", &lab.session, json!({"id":result["id"]})).await;
    assert!(lab.store.account(digest).await.is_err());
    let issued = post(api, "/api/v1/agents", &lab.session, make).await;
    client
.execute("UPDATE sam_agent_grants SET expires_at=now()-interval '1 second'", &[])
.await
.unwrap();
    assert!(
        lab.store
.account(token_digest(issued["token"].as_str().unwrap()).unwrap())
.await
.is_err()
);
    lab.finish().await;
}

#[tokio::test]
async fn mcp_challenges_unauthorized_calls_and_lists_the_stdio_catalog() {
    let Some(lab) = Lab::start().await else { return };
    let api = &lab.api;
    let list = json!({"jsonrpc":"2.0","method":"tools/list","id":1});
    for invalid in ["", lab.session.as_str()] {
        let (status, headers, _) = send(api, Method::POST, "/mcp", invalid, list.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(
            headers[header::WWW_AUTHENTICATE]
.to_str()
.unwrap()
.contains("/.well-known/oauth-protected-resource")
);
    }
    for read_only in [true, false] {
        let issued = post(
            api,
            "/api/v1/agents",
            &lab.session,
            json!({"name":"Tools","days":1,"read_only":read_only}),
)
.await;
        let token = issued["token"].as_str().unwrap();
        let result = post(api, "/mcp", token, list.clone()).await;
        assert_eq!(
            result["result"]["tools"],
            json!(sam_agent::mcp::tools(read_only, false))
);
        let projects = post(
            api,
            "/mcp",
            token,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"sam_projects_list","arguments":{}}}),
)
.await;
        assert_eq!(projects["result"]["structuredContent"]["ok"], true);
        assert_eq!(
            send(
                api,
                Method::POST,
                "/mcp",
                token,
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
)
.await
.0,
            StatusCode::ACCEPTED
);
    }
    lab.finish().await;
}

#[tokio::test]
async fn authorization_code_requires_s256_exact_redirect_and_an_unexpired_single_use_code() {
    let Some(lab) = Lab::start().await else { return };
    let api = &lab.api;
    let redirect = "http://127.0.0.1:38991/signed-in";
    let reg = post(
        api,
        "/oauth/register",
        "",
        json!({"client_name":"Test app","redirect_uris":[redirect]}),
)
.await;
    let verifier = "t".repeat(48);
    let ask = json!({"client_id":reg["client_id"],"redirect_uri":redirect,"response_type":"code",
        "state":"abc","resource":"https://team.example/mcp","code_challenge_method":"S256",
        "code_challenge":URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))});
    for (key, bad) in [
        ("redirect_uri", "http://127.0.0.1:38991/signed-in/"),
        ("code_challenge_method", "plain"),
        ("resource", "https://another.example/mcp"),
    ] {
        let mut wrong = ask.clone();
        wrong[key] = json!(bad);
        assert!(
            send(api, Method::POST, "/oauth/client", "", wrong)
.await
.0
.is_client_error()
);
    }
    let decision = json!({"name":"Test app","allow":true,"read_only":false,"request":ask});
    for scenario in ["expired", "revoke", "rotate"] {
        let consent = post(api, "/oauth/authorize", &lab.session, decision.clone()).await;
        let url = Url::parse(consent["redirect"].as_str().unwrap()).unwrap();
        let code = url.query_pairs().find(|(key, _)| key == "code").unwrap().1.into_owned();
        assert!(url.query_pairs().any(|(key, value)| key == "state" && value == "abc"));
        let exchange = json!({"grant_type":"authorization_code","client_id":reg["client_id"],"code":code,
            "redirect_uri":redirect,"code_verifier":verifier});
        if scenario == "expired" {
            lab.store
.pool()
.get()
.await
.unwrap()
.execute("UPDATE sam_agent_codes SET expires_at=now()-interval '1 second'", &[])
.await
.unwrap();
            assert_eq!(
                send(api, Method::POST, "/oauth/token", "", exchange).await.2["error"],
                "invalid_grant"
);
            continue;
        }
        for key in ["redirect_uri", "code_verifier", "client_id"] {
            let mut wrong = exchange.clone();
            wrong[key] = json!("x".repeat(48));
            assert_eq!(
                send(api, Method::POST, "/oauth/token", "", wrong).await.2["error"],
                "invalid_grant"
);
        }
        let tokens = post(api, "/oauth/token", "", exchange.clone()).await;
        assert_eq!(
            send(api, Method::POST, "/oauth/token", "", exchange).await.2["error"],
            "invalid_grant"
);
        let access = token_digest(tokens["access_token"].as_str().unwrap()).unwrap();
        assert!(lab.store.account(access).await.is_ok());
        let refresh =
            json!({"grant_type":"refresh_token","client_id":reg["client_id"],"refresh_token":tokens["refresh_token"]});
        if scenario == "revoke" {
            post(
                api,
                "/oauth/revoke",
                "",
                json!({"client_id":reg["client_id"],"token":tokens["refresh_token"]}),
)
.await;
            assert!(lab.store.account(access).await.is_err());
            assert_eq!(
                send(api, Method::POST, "/oauth/token", "", refresh).await.2["error"],
                "invalid_grant"
);
            continue;
        }
        let rotated = post(api, "/oauth/token", "", refresh.clone()).await;
        assert!(rotated["refresh_token"] != tokens["refresh_token"]);
        assert!(lab.store.account(access).await.is_err());
        let next = token_digest(rotated["access_token"].as_str().unwrap()).unwrap();
        assert!(lab.store.account(next).await.is_ok());
        assert_eq!(
            send(api, Method::POST, "/oauth/token", "", refresh).await.2["error"],
            "invalid_grant"
);
        assert!(lab.store.account(next).await.is_err());
    }
    lab.finish().await;
}

#[tokio::test]
async fn shared_preview_is_bound_to_the_grant_and_saves_a_named_revision() {
    let Some(lab) = Lab::start().await else { return };
    let api = &lab.api;
    let mut session =
        sam_commands::Session::new(sam_commands::new_document("AG", "Agent project", "2027-01-04 08:00").unwrap())
.unwrap();
    session.allow_direct_family_editing();
    session
.execute(sam_commands::Command::UpsertActivity {
            previous_id: None,
            id: "A".into(),
            name: "First".into(),
            wbs: "ROOT".into(),
            duration_hours: 8,
        })
.unwrap();
    lab.store.seed(session.state().clone()).await.unwrap();
    lab.store.set_profile("AG", "planner", "Editor").await.unwrap();
    let make = json!({"name":"Planner app","days":1,"read_only":false});
    let a = post(api, "/api/v1/agents", &lab.session, make.clone()).await;
    let b = post(api, "/api/v1/agents", &lab.session, make).await;
    let first = a["token"].as_str().unwrap();
    let other = b["token"].as_str().unwrap();
    let call = |name: &str, arguments: Value| json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":name,"arguments":arguments}});
    let response = post(
        api,
        "/mcp",
        first,
        call(
            "sam_activities_update_preview",
            json!({"project":"AG","activity_id":"A","duration_hours":16,"expected_revision":1}),
),
)
.await;
    let preview = &response["result"]["structuredContent"]["data"];
    assert!(preview["fingerprint"].is_string());
    let commit = call(
        "sam_commit",
        json!({"fingerprint":preview["fingerprint"],"lines":preview["lines"]}),
);
    let refused = post(api, "/mcp", other, commit.clone()).await;
    assert_eq!(refused["result"]["isError"], true);
    let saved = post(api, "/mcp", first, commit).await;
    assert_eq!(saved["result"]["structuredContent"]["ok"], true);
    let row = lab
.store
.pool()
.get()
.await
.unwrap()
.query_one(
            "SELECT editor_account_id,via_app
        FROM sam_project_revisions WHERE project_id='AG' AND revision=2",
            &[],
)
.await
.unwrap();
    assert_eq!(row.get::<_, &str>(0), "planner");
    assert_eq!(row.get::<_, &str>(1), "Planner app");
    lab.finish().await;
}

#[tokio::test]
async fn only_the_owner_or_an_administrator_can_list_and_revoke() {
    let Some(lab) = Lab::start().await else { return };
    let api = &lab.api;
    let other = opaque_id().unwrap();
    lab.store
.provision_account("other", token_digest(&other).unwrap())
.await
.unwrap();
    let issued = post(
        api,
        "/api/v1/agents",
        &lab.session,
        json!({"name":"Tools","days":1,"read_only":true}),
)
.await;
    let target = "/api/v1/agents?account=planner";
    let revoke = json!({"id":issued["id"]});
    assert_eq!(
        send(api, Method::GET, target, &other, Value::Null).await.0,
        StatusCode::FORBIDDEN
);
    assert_eq!(
        send(api, Method::POST, "/api/v1/agents/revoke", &other, revoke.clone())
.await
.0,
        StatusCode::FORBIDDEN
);
    lab.store
.pool()
.get()
.await
.unwrap()
.execute("INSERT INTO sam_admins(account_id) VALUES ('other')", &[])
.await
.unwrap();
    let (_, _, rows) = send(api, Method::GET, target, &other, Value::Null).await;
    assert_eq!(rows[0]["id"], issued["id"]);
    post(api, "/api/v1/agents/revoke", &other, revoke).await;
    assert!(
        lab.store
.account(token_digest(issued["token"].as_str().unwrap()).unwrap())
.await
.is_err()
);
    lab.finish().await;
}

#[tokio::test]
async fn discovery_is_public_consent_cannot_be_framed_and_foreign_origins_are_refused() {
    let Some(lab) = Lab::start().await else { return };
    let (_, headers, metadata) = send(
        &lab.api,
        Method::GET,
        "/.well-known/oauth-protected-resource",
        "",
        Value::Null,
)
.await;
    assert_eq!(metadata["resource"], "https://team.example/mcp");
    assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let (_, headers, _) = send(&lab.api, Method::GET, "/oauth/authorize", "", Value::Null).await;
    assert!(
        headers[header::CONTENT_SECURITY_POLICY]
.to_str()
.unwrap()
.contains("frame-ancestors 'none'")
);
    assert!(headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
    let request = axum::http::Request::builder()
.method(Method::POST)
.uri("/mcp")
.header(header::HOST, "team.example")
.header(header::ORIGIN, "https://unknown.example")
.body(Body::empty())
.unwrap();
    assert_eq!(
        lab.api.clone().oneshot(request).await.unwrap().status(),
        StatusCode::FORBIDDEN
);
    lab.finish().await;
}
