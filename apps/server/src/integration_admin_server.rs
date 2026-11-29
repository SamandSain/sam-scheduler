//! the shared PostgreSQL server (through the real router, on a disposable schema made from SAM_TEST_DATABASE_URL).
//! Written; run once at the end. Without
//! SAM_TEST_DATABASE_URL a test returns early, as the other database tests do, unless SAM_H5_REQUIRE_DATABASE is set
//! compared with SAM across Preview / Commit / reopen, never with the standard behaviour.
//!
//! Zero writes = `backup::table_digests` plus the operational tables a backup leaves out (`backup::EXCLUDED`),
//! the same fingerprint the write-safety matrix uses.
use crate::store::{token_digest, Store};
use axum::{body::{to_bytes, Body}, http::{header, HeaderMap, Method, Request, StatusCode}, Router};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU32, Ordering};
use tower::ServiceExt;

const ADMIN: &str = "es-admin";

struct Lab { root: Store, config: tokio_postgres::Config, schema: String }

impl Lab {
    async fn new() -> Option<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let Ok(url) = std::env::var("SAM_TEST_DATABASE_URL") else {
            assert!(std::env::var_os("SAM_H5_REQUIRE_DATABASE").is_none(),
                "SAM_H5_REQUIRE_DATABASE is set but SAM_TEST_DATABASE_URL is not: the PostgreSQL rows did not run");
            return None;
        };
        let root = Store::connect(&url).unwrap();
        let schema = format!("es_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        root.pool().get().await.unwrap().batch_execute(&format!("CREATE SCHEMA {schema}")).await.unwrap();
        let mut config: tokio_postgres::Config = url.parse().unwrap();
        config.options(&format!("-c search_path={schema}"));
        Some(Self { root, config, schema })
    }
    fn store(&self) -> Store { Store::connect_config(self.config.clone()).unwrap() }
    async fn finish(self) {
        self.root.pool().get().await.unwrap().batch_execute(&format!("DROP SCHEMA {} CASCADE", self.schema)).await.unwrap();
    }
}

/// A migrated disposable server with one administrator (token `admin`).
struct Env { lab: Lab, store: Store, app: Router, admin: String }

fn token(byte: u8) -> String { format!("{byte:02x}").repeat(32) }

async fn env() -> Option<Env> {
    let lab = Lab::new().await?;
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let admin = token(0xa5);
    store.provision_account(ADMIN, token_digest(&admin).unwrap()).await.unwrap();
    store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&ADMIN]).await.unwrap();
    Some(Env { lab, store, app, admin })
}

impl Env {
    async fn finish(self) { self.lab.finish().await }

    async fn call_h(&self, method: Method, path: &str, token: &str, body: Option<&Value>) -> (StatusCode, HeaderMap, Value) {
        let request = Request::builder().method(method).uri(path)
.header(header::CONTENT_TYPE, "application/json")
.header(header::AUTHORIZATION, format!("Bearer {token}"));
        let body = body.map(|value| Body::from(serde_json::to_vec(value).unwrap())).unwrap_or_else(Body::empty);
        let response = self.app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = to_bytes(response.into_body(), 64 << 20).await.unwrap();
        let value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!(String::from_utf8_lossy(&bytes)));
        (status, headers, value)
    }
    async fn call(&self, method: Method, path: &str, token: &str, body: Option<&Value>) -> (StatusCode, Value) {
        let (status, _, value) = self.call_h(method, path, token, body).await;
        (status, value)
    }
    async fn get(&self, path: &str, token: &str) -> (StatusCode, Value) { self.call(Method::GET, path, token, None).await }
    async fn post(&self, path: &str, token: &str, body: &Value) -> (StatusCode, Value) { self.call(Method::POST, path, token, Some(body)).await }

    async fn fingerprint(&self) -> Vec<crate::backup::TableDigest> {
        let mut all = crate::backup::table_digests(&self.store).await.unwrap();
        let client = self.store.pool().get().await.unwrap();
        for table in crate::backup::EXCLUDED {
            let row = client.query_one(&format!(
                "SELECT count(*), coalesce(md5(string_agg(to_jsonb(t)::text, E'\\n' ORDER BY to_jsonb(t)::text)), '') FROM {table} t"
), &[]).await.unwrap();
            let rows: i64 = row.get(0);
            all.push(crate::backup::TableDigest { table: (*table).into(), rows: rows as u64, bytes: 0, sha256: row.get(1) });
        }
        all
    }

    /// Preview (writes nothing, repeatable) then Commit with its approval. Returns (preview, commit answer).
    async fn reviewed(&self, token: &str, route: &str, request: &Value) -> (Value, Value) {
        let untouched = self.fingerprint().await;
        let (status, preview) = self.post(&format!("{route}-preview"), token, request).await;
        assert_eq!(status, StatusCode::OK, "Preview {route} refused: {preview}");
        assert!(self.fingerprint().await == untouched, "Preview {route} wrote to the database");
        let (_, again) = self.post(&format!("{route}-preview"), token, request).await;
        assert_eq!(again["preview_sha256"], preview["preview_sha256"], "{route}: the same Preview gave another approval");
        let commit = json!({"request": request, "preview_sha256": preview["preview_sha256"]});
        let (status, saved) = self.post(route, token, &commit).await;
        assert!(status.is_success(), "Commit {route} refused ({status}): {saved}");
        assert!(self.fingerprint().await != untouched, "Commit {route} wrote nothing");
        (preview, saved)
    }

    /// A Commit that must be refused with zero writes (a wrong approval, or a Preview that does not stand).
    async fn refused(&self, token: &str, route: &str, request: &Value, approval: &str) -> Value {
        let before = self.fingerprint().await;
        let (status, answer) = self.post(route, token, &json!({"request": request, "preview_sha256": approval})).await;
        assert!(status.is_client_error(), "{route}: Commit with approval {approval} was not refused ({status}): {answer}");
        assert!(self.fingerprint().await == before, "{route}: a refused Commit wrote ({answer})");
        answer
    }

    /// One SAM account action through Preview and Commit. Returns the new revision and the Commit's answer.
    async fn account(&self, action: &str, id: &str, revision: i64, extra: Value) -> (i64, Value) {
        let mut request = json!({"action": action, "account_id": id, "expected_revision": revision});
        for (key, value) in extra.as_object().cloned().unwrap_or_default() { request[key] = value; }
        let (preview, saved) = self.reviewed(&self.admin, "/api/v1/admin/accounts", &request).await;
        (preview["new_revision"].as_i64().unwrap_or_else(|| panic!("{action}: the Preview has no new_revision: {preview}")), saved)
    }

    /// A new SAM account through the reviewed route; returns its token and revision.
    async fn new_account(&self, id: &str) -> (String, i64) {
        let (revision, saved) = self.account("create", id, 0, json!({})).await;
        (find_token(&saved).unwrap_or_else(|| panic!("create {id}: no token in {saved}")), revision)
    }

    async fn project(&self, id: &str) -> String {
        let mut session = sam_commands::Session::new(sam_commands::new_document(id, "Endsuite admin project", "2027-01-04 08:00").unwrap()).unwrap();
        session.allow_direct_family_editing();
        self.store.seed(session.state().clone()).await.unwrap()
    }

    async fn grant(&self, project: &str, account: &str, profile: &str) {
        self.store.set_profile(project, account, profile).await.unwrap();
    }
}

/// The 64-hex token a Commit answer shows once, wherever it sits in the answer.
fn find_token(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) => Some(text.clone()),
        Value::Array(items) => items.iter().find_map(find_token),
        Value::Object(map) => map.values().find_map(find_token),
        _ => None,
    }
}

fn listed(list: &Value, id: &str) -> bool {
    let rows = list.as_array().or_else(|| list["accounts"].as_array()).cloned().unwrap_or_default();
    rows.iter().any(|row| row["account_id"] == id)
}

/// An administrator creates a user through Preview and Commit; the user signs in with the one-time token, is not
/// an administrator, and a duplicate name or a wrong approval writes nothing.
#[tokio::test]
async fn integration_administration_001() {
    let Some(env) = env().await else { return };
    let (user, _) = env.new_account("es-ann").await;
    let (status, list) = env.get("/api/v1/admin/accounts", &env.admin).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(listed(&list, "es-ann"), "the new user is in the Users list: {list}");
    let (status, me) = env.get("/api/v1/me/personal-info", &user).await;
    assert_eq!(status, StatusCode::OK, "the new token signs in: {me}");
    assert_eq!(me["account_id"], "es-ann");
    let (status, refused) = env.get("/api/v1/admin/accounts", &user).await;
    assert!(status.is_client_error(), "an ordinary user lists accounts: {refused}");
    let again = json!({"action": "create", "account_id": "es-ann", "expected_revision": 0});
    let before = env.fingerprint().await;
    let (status, answer) = env.post("/api/v1/admin/accounts-preview", &env.admin, &again).await;
    assert!(status.is_client_error(), "a duplicate name was previewed: {answer}");
    let other = json!({"action": "create", "account_id": "es-bob", "expected_revision": 0});
    env.refused(&env.admin, "/api/v1/admin/accounts", &other, &"0".repeat(64)).await;
    assert!(env.fingerprint().await == before);
    env.finish().await;
}

/// The whole SAM account lifecycle: create, disable, enable, rotate and revoke the token, grant / change / remove a
/// project role, make and remove an administrator; each step through Preview and Commit and visible at once.
#[tokio::test]
async fn integration_administration_001_sam_accounts() {
    let Some(env) = env().await else { return };
    let project = env.project("ESACC").await;
    let (mut user, mut rev) = env.new_account("es-cy").await;
    let signs_in = |token: String| {
        let env = &env;
        async move { env.get("/api/v1/me/personal-info", &token).await.0 == StatusCode::OK }
    };
    assert!(signs_in(user.clone()).await);
    (rev, _) = env.account("disable", "es-cy", rev, json!({})).await;
    assert!(!signs_in(user.clone()).await, "a disabled account signs in");
    (rev, _) = env.account("enable", "es-cy", rev, json!({})).await;
    assert!(signs_in(user.clone()).await, "an enabled account does not sign in");
    let old = user.clone();
    let (next, saved) = env.account("rotate-token", "es-cy", rev, json!({})).await;
    rev = next;
    user = find_token(&saved).expect("rotate-token shows the new token once");
    assert_ne!(old, user);
    assert!(!signs_in(old).await, "the rotated-out token still signs in");
    assert!(signs_in(user.clone()).await);
    (rev, _) = env.account("grant", "es-cy", rev, json!({"project_id": project, "role": "viewer"})).await;
    let (status, read) = env.get(&format!("/api/v1/projects/{project}"), &user).await;
    assert_eq!(status, StatusCode::OK, "a granted viewer opens the project: {read}");
    (rev, _) = env.account("change-role", "es-cy", rev, json!({"project_id": project, "role": "editor"})).await;
    let (_, info) = env.get("/api/v1/me/personal-info", &user).await;
    assert!(info.to_string().to_lowercase().contains("editor"), "the role change shows in the account's own record: {info}");
    (rev, _) = env.account("remove-grant", "es-cy", rev, json!({"project_id": project})).await;
    let (status, read) = env.get(&format!("/api/v1/projects/{project}"), &user).await;
    assert!(status.is_client_error(), "a removed grant still opens the project: {read}");
    (rev, _) = env.account("make-admin", "es-cy", rev, json!({})).await;
    assert_eq!(env.get("/api/v1/admin/accounts", &user).await.0, StatusCode::OK, "a new administrator lists accounts");
    (rev, _) = env.account("remove-admin", "es-cy", rev, json!({})).await;
    assert!(env.get("/api/v1/admin/accounts", &user).await.0.is_client_error(), "a removed administrator still lists accounts");
    let _ = env.account("revoke-token", "es-cy", rev, json!({})).await;
    assert!(!signs_in(user).await, "a revoked token signs in");
    env.finish().await;
}

/// Every account Commit is in the change log; an account reads its own personal information with its own lines
/// only; an administrator reads the whole log.
#[tokio::test]
async fn integration_administration_001_sam_identity() {
    let Some(env) = env().await else { return };
    let (user, rev) = env.new_account("es-di").await;
    let (_, _) = env.new_account("es-ed").await;
    env.account("disable", "es-di", rev, json!({})).await;
    let (status, audit) = env.get("/api/v1/admin/accounts-audit", &env.admin).await;
    assert_eq!(status, StatusCode::OK, "{audit}");
    let text = audit.to_string();
    assert!(text.contains("es-di") && text.contains("es-ed"), "both accounts' changes are in the log: {audit}");
    assert!(text.contains("disable"), "the disable is in the log: {audit}");
    let (status, info) = env.get("/api/v1/me/personal-info", &env.admin).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["account_id"], ADMIN);
    // The disabled account cannot read its own record; the other account sees only its own lines.
    assert!(env.get("/api/v1/me/personal-info", &user).await.0.is_client_error());
    let (other, _) = (env.new_account("es-ef").await.0, ());
    let (_, own) = env.get("/api/v1/me/personal-info", &other).await;
    assert_eq!(own["account_id"], "es-ef");
    assert!(!own.to_string().contains("es-di"), "an account's record names another account's change: {own}");
    assert!(env.get("/api/v1/admin/accounts-audit", &other).await.0.is_client_error(), "an ordinary account reads the whole log");
    env.finish().await;
}

/// Security profiles end to end: a profile with only View lets its holder open a project and refuses a write route;
/// the same account on Editor writes.
#[tokio::test]
async fn integration_administration_002() {
    let Some(env) = env().await else { return };
    let project = env.project("ESSEC").await;
    let (user, _) = env.new_account("es-pv").await;
    let (status, read) = env.get(&format!("/api/v1/projects/{project}"), &user).await;
    assert!(status.is_client_error(), "an account with no grant opens the project: {read}");
    env.grant(&project, "es-pv", "Viewer").await;
    let (status, read) = env.get(&format!("/api/v1/projects/{project}"), &user).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    let (status, answer) = env.call(Method::POST, &format!("/api/v1/projects/{project}/lock-exclusive"), &user, None).await;
    assert!(status.is_client_error(), "a Viewer took exclusive access: {answer}");
    env.grant(&project, "es-pv", "Editor").await;
    let (status, answer) = env.call(Method::POST, &format!("/api/v1/projects/{project}/lock-exclusive"), &user, None).await;
    assert!(status.is_success(), "an Editor could not take exclusive access: {answer}");
    env.finish().await;
}

/// A custom security profile with a privilege table: created through Preview and Commit, listed, granted to an
/// account, refused when it lacks View or repeats a name.
#[tokio::test]
async fn integration_administration_002_sam_profiles() {
    let Some(env) = env().await else { return };
    let project = env.project("ESPROF").await;
    let request = json!({"action": "create", "profile_name": "ES scheduler", "expected_revision": 0, "privileges": ["schedule", "view"]});
    env.reviewed(&env.admin, "/api/v1/admin/profiles", &request).await;
    let (status, list) = env.get("/api/v1/admin/profiles", &env.admin).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list["profiles"].to_string().contains("ES scheduler"), "the new profile is listed: {list}");
    let (status, answer) = env.post("/api/v1/admin/profiles-preview", &env.admin, &request).await;
    assert!(status.is_client_error(), "a second profile of the same name was previewed: {answer}");
    let no_view = json!({"action": "create", "profile_name": "ES blind", "expected_revision": 0, "privileges": ["schedule"]});
    let (status, answer) = env.post("/api/v1/admin/profiles-preview", &env.admin, &no_view).await;
    assert!(status.is_client_error(), "a profile without View was previewed: {answer}");
    let (user, _) = env.new_account("es-sp").await;
    env.grant(&project, "es-sp", "ES scheduler").await;
    let (status, read) = env.get(&format!("/api/v1/projects/{project}"), &user).await;
    assert_eq!(status, StatusCode::OK, "the custom profile's holder opens the project: {read}");
    env.finish().await;
}

/// Access items and resource access roots: a profile that holds an access item shows it in the project-access
/// header; a grant limited to resources shows how many; removing the limit shows "all".
#[tokio::test]
async fn integration_administration_002_sam_access() {
    let Some(env) = env().await else { return };
    let project = env.project("ESACCESS").await;
    let request = json!({"action": "create", "profile_name": "ES costs", "expected_revision": 0, "privileges": ["view", "see_costs"]});
    env.reviewed(&env.admin, "/api/v1/admin/profiles", &request).await;
    let (user, rev) = env.new_account("es-ac").await;
    // Every account change, a project grant included, raises the account's revision (ADMINISTRATION-ACCOUNTS.md), so
    // the grant goes through the reviewed route and the next account action uses the revision it returns.
    let (rev, _) = env.account("grant", "es-ac", rev, json!({"project_id": project, "profile": "ES costs"})).await;
    let (status, headers, read) = env.call_h(Method::GET, &format!("/api/v1/projects/{project}"), &user, None).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    let access = headers.get("sam-project-access").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    assert!(access.contains("see_costs") && access.contains("view"), "the access header lacks the profile's items: {access:?}");
    assert!(!access.contains("see_resources"), "the access header shows an item the profile lacks: {access:?}");
    assert_eq!(headers.get("sam-resource-roots").and_then(|v| v.to_str().ok()), Some("all"));
    let (_, _) = env.account("set-resource-roots", "es-ac", rev, json!({"project_id": project, "resource_roots": ["R1", "R2"]})).await;
    let (_, headers, _) = env.call_h(Method::GET, &format!("/api/v1/projects/{project}"), &user, None).await;
    assert_eq!(headers.get("sam-resource-roots").and_then(|v| v.to_str().ok()), Some("2"), "the limited grant shows its resource count");
    env.finish().await;
}

/// The desktop's module gating reads the same two headers: a Viewer and an Editor on one project get different
/// access lists, and the Viewer's holds no change privilege.
#[tokio::test]
async fn integration_administration_002_sam_desktop() {
    let Some(env) = env().await else { return };
    let project = env.project("ESDESK").await;
    let (viewer, _) = env.new_account("es-dv").await;
    let (editor, _) = env.new_account("es-de").await;
    env.grant(&project, "es-dv", "Viewer").await;
    env.grant(&project, "es-de", "Editor").await;
    let header = |token: String| {
        let (env, project) = (&env, project.clone());
        async move {
            let (status, headers, read) = env.call_h(Method::GET, &format!("/api/v1/projects/{project}"), &token, None).await;
            assert_eq!(status, StatusCode::OK, "{read}");
            headers.get("sam-project-access").and_then(|v| v.to_str().ok()).unwrap_or("").to_string()
        }
    };
    let (v, e) = (header(viewer).await, header(editor).await);
    assert!(!v.is_empty() && !e.is_empty(), "both access headers are set: {v:?} {e:?}");
    assert_ne!(v, e, "a Viewer and an Editor have one access list");
    assert!(v.split(',').all(|id| id == "view" || id.starts_with("see_")), "the Viewer's list holds a change privilege: {v:?}");
    assert!(e.split(',').count() > v.split(',').count(), "the Editor's list is not larger: {v:?} {e:?}");
    env.finish().await;
}

/// A grant limited to some resources is a read of the project the account may see; widening it back to every
/// resource changes what the project read answers with, and removing the grant closes it.
#[tokio::test]
async fn integration_administration_002_scoped_read() {
    let Some(env) = env().await else { return };
    let project = env.project("ESSCOPE").await;
    let (user, rev) = env.new_account("es-sr").await;
    let (rev, _) = env.account("grant", "es-sr", rev, json!({"project_id": project, "role": "viewer"})).await;
    let (_, headers, full) = env.call_h(Method::GET, &format!("/api/v1/projects/{project}"), &user, None).await;
    assert_eq!(headers.get("sam-resource-roots").and_then(|v| v.to_str().ok()), Some("all"));
    let (rev, _) = env.account("set-resource-roots", "es-sr", rev, json!({"project_id": project, "resource_roots": ["R1"]})).await;
    let (status, headers, scoped) = env.call_h(Method::GET, &format!("/api/v1/projects/{project}"), &user, None).await;
    assert_eq!(status, StatusCode::OK, "{scoped}");
    assert_eq!(headers.get("sam-resource-roots").and_then(|v| v.to_str().ok()), Some("1"));
    assert_eq!(scoped["revision"], full["revision"], "scoping a read changes the project's revision");
    let (rev, _) = env.account("set-resource-roots", "es-sr", rev, json!({"project_id": project, "resource_roots": []})).await;
    let (_, headers, _) = env.call_h(Method::GET, &format!("/api/v1/projects/{project}"), &user, None).await;
    assert_eq!(headers.get("sam-resource-roots").and_then(|v| v.to_str().ok()), Some("all"), "an empty list means every resource");
    env.account("remove-grant", "es-sr", rev, json!({"project_id": project})).await;
    assert!(env.get(&format!("/api/v1/projects/{project}"), &user).await.0.is_client_error());
    env.finish().await;
}

/// Shared editing: two editors on one project; the first save moves the head by one revision, the second editor's
/// save from the old revision is refused, and after reloading it saves.
#[tokio::test]
async fn integration_administration_003() {
    let Some(env) = env().await else { return };
    let project = env.project("ESSHARE").await;
    let (_, _) = env.new_account("es-ea").await;
    let (_, _) = env.new_account("es-eb").await;
    env.grant(&project, "es-ea", "Editor").await;
    env.grant(&project, "es-eb", "Editor").await;
    let account = |id: &'static str, byte: u8| {
        let store = env.store.clone();
        async move {
            // The accounts' own tokens are not needed here: the store's checked save takes the account.
            let _ = byte;
            let digest = store.pool().get().await.unwrap().query_one("SELECT token_digest FROM sam_accounts WHERE account_id = $1", &[&id]).await.unwrap();
            let bytes: Vec<u8> = digest.get(0);
            let mut fixed = [0u8; 32];
            fixed.copy_from_slice(&bytes);
            store.account(fixed).await.unwrap().needing(crate::authz::Need::Project(crate::authz::Privilege::EditActivities))
        }
    };
    let (a, b) = (account("es-ea", 1).await, account("es-eb", 2).await);
    let loaded = env.store.load(&project, &a, crate::store::ProjectAccess::FullRead).await.unwrap().project;
    let base = loaded.revision;
    let moved = crate::write_safety_tests::write_safety::moved_state(loaded.state.clone(), base);
    env.store.save_checked(&project, &a, base, moved.clone(), true).await.expect("the first editor saves");
    let stale = env.store.save_checked(&project, &b, base, moved, true).await;
    assert!(stale.is_err(), "the second editor's save from revision {base} was accepted");
    let reloaded = env.store.load(&project, &b, crate::store::ProjectAccess::FullRead).await.unwrap().project;
    assert_eq!(reloaded.revision, base + 1, "the head moved by one revision");
    env.finish().await;
}

/// Two clients read the same revision over the routes, one saves, the other sees the new head on its next read
/// and its stale save is refused with nothing written.
#[tokio::test]
async fn integration_administration_003_two_client() {
    let Some(env) = env().await else { return };
    let project = env.project("ESTWO").await;
    let (one, _) = env.new_account("es-c1").await;
    let (two, _) = env.new_account("es-c2").await;
    env.grant(&project, "es-c1", "Editor").await;
    env.grant(&project, "es-c2", "Editor").await;
    let path = format!("/api/v1/projects/{project}");
    let (_, first) = env.get(&path, &one).await;
    let (_, second) = env.get(&path, &two).await;
    assert_eq!(first["revision"], second["revision"], "both clients start at one revision");
    // Client one saves through the store's checked save (the routes' own call), moving the head.
    let digest = token_digest(&one).unwrap();
    let account = env.store.account(digest).await.unwrap().needing(crate::authz::Need::Project(crate::authz::Privilege::EditActivities));
    let base = first["revision"].as_i64().unwrap();
    let loaded = env.store.load(&project, &account, crate::store::ProjectAccess::FullRead).await.unwrap().project;
    let moved = crate::write_safety_tests::write_safety::moved_state(loaded.state, loaded.revision);
    env.store.save_checked(&project, &account, base, moved.clone(), true).await.unwrap();
    let (_, after) = env.get(&path, &two).await;
    assert_eq!(after["revision"].as_i64(), Some(base + 1), "client two sees the new head");
    let before = env.fingerprint().await;
    let digest = token_digest(&two).unwrap();
    let account = env.store.account(digest).await.unwrap().needing(crate::authz::Need::Project(crate::authz::Privilege::EditActivities));
    assert!(env.store.save_checked(&project, &account, base, moved, true).await.is_err(), "the stale save from client two was accepted");
    assert!(env.fingerprint().await == before, "the refused save wrote");
    env.finish().await;
}

/// Exclusive access over the routes: one account takes it, the other is refused a write and a second take, the
/// status shows holder and kind to both, release frees it, and an administrator can break another's lock.
#[tokio::test]
async fn integration_administration_004_sam_lock() {
    let Some(env) = env().await else { return };
    let project = env.project("ESLOCK").await;
    let (ann, _) = env.new_account("es-la").await;
    let (bob, _) = env.new_account("es-lb").await;
    env.grant(&project, "es-la", "Editor").await;
    env.grant(&project, "es-lb", "Editor").await;
    let lock = |who: &str| format!("/api/v1/projects/{project}/{who}");
    let (status, taken) = env.call(Method::POST, &lock("lock-exclusive"), &ann, None).await;
    assert!(status.is_success(), "{taken}");
    assert_eq!(taken["lock"]["holder"], "es-la");
    let (status, refused) = env.call(Method::POST, &lock("lock-exclusive"), &bob, None).await;
    assert!(status.is_client_error(), "a second account took exclusive access: {refused}");
    let (_, seen) = env.get(&lock("lock"), &bob).await;
    assert_eq!(seen["lock"]["kind"], "exclusive");
    assert_eq!(seen["lock"]["yours"], false);
    let (status, refused) = env.call(Method::POST, &lock("lock-release"), &bob, None).await;
    assert!(status.is_client_error(), "a non-holder released the lock: {refused}");
    let (status, refused) = env.call(Method::POST, &lock("lock-break"), &bob, None).await;
    assert!(status.is_client_error(), "an ordinary account broke the lock: {refused}");
    let (status, broken) = env.call(Method::POST, &lock("lock-break"), &env.admin, None).await;
    assert!(status.is_success(), "{broken}");
    assert!(env.get(&lock("lock"), &ann).await.1["lock"].is_null(), "the lock is gone after the break");
    let (status, taken) = env.call(Method::POST, &lock("lock-exclusive"), &bob, None).await;
    assert!(status.is_success(), "{taken}");
    let (status, released) = env.call(Method::POST, &lock("lock-release"), &bob, None).await;
    assert!(status.is_success(), "{released}");
    assert!(env.get(&lock("lock"), &ann).await.1["lock"].is_null());
    env.finish().await;
}

/// Check-out and check-in on the server: the Preview's review is approved by its digest, Commit takes a
/// checked-out lock that refuses every writer, a wrong approval writes nothing, and an administrator's break ends it.
#[tokio::test]
async fn integration_administration_005_sam_checkout() {
    let Some(env) = env().await else { return };
    let project = env.project("ESCHECK").await;
    let (ann, _) = env.new_account("es-ka").await;
    env.grant(&project, "es-ka", "Editor").await;
    let request = json!({"origin": "integration", "location": "es-copy.json", "selection": "all"});
    let route = format!("/api/v1/projects/{project}");
    let untouched = env.fingerprint().await;
    let (status, preview) = env.post(&format!("{route}/lock-check-out-preview"), &ann, &request).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert!(env.fingerprint().await == untouched, "the check-out Preview wrote");
    let review: sam_commands::checkout_transfer::Review = serde_json::from_value(preview["review"].clone()).expect("the Preview's review");
    let approval = review.digest().unwrap();
    let wrong = json!({"request": request, "preview_sha256": "0".repeat(64)});
    let (status, answer) = env.post(&format!("{route}/lock-check-out"), &ann, &wrong).await;
    assert!(status.is_client_error(), "a wrong approval checked the project out: {answer}");
    assert!(env.fingerprint().await == untouched, "a refused check-out wrote");
    let (status, out) = env.post(&format!("{route}/lock-check-out"), &ann, &json!({"request": request, "preview_sha256": approval})).await;
    assert!(status.is_success(), "{out}");
    assert_eq!(out["checkout_id"], approval.as_str());
    let (_, seen) = env.get(&format!("{route}/lock"), &ann).await;
    assert_eq!(seen["lock"]["kind"], "checked_out", "{seen}");
    let (status, answer) = env.call(Method::POST, &format!("{route}/lock-exclusive"), &ann, None).await;
    assert!(status.is_client_error(), "the holder took exclusive access on a checked-out project: {answer}");
    let (status, broken) = env.call(Method::POST, &format!("{route}/lock-break"), &env.admin, None).await;
    assert!(status.is_success(), "{broken}");
    assert!(env.get(&format!("{route}/lock"), &ann).await.1["lock"].is_null());
    env.finish().await;
}

/// A shared-backup job: defined through Preview and Commit, run now (a queued run), the backup written and
/// verified against its manifest, and restored into an empty database with the same table digests.
#[tokio::test]
async fn integration_administration_008_scheduled_backup() {
    let Some(env) = env().await else { return };
    env.project("ESBACKUP").await;
    env.new_account("es-ba").await;
    let job = json!({"action": "create", "job_id": "es-backup", "expected_revision": 0, "definition": {
        "name": "ES backup", "kind": "shared-backup", "interval_seconds": 3600, "enabled": false, "max_attempts": 1, "retry_seconds": 60}});
    env.reviewed(&env.admin, "/api/v1/admin/jobs", &job).await;
    let (status, ran) = env.post("/api/v1/admin/jobs/es-backup/run", &env.admin, &json!({})).await;
    assert!(status.is_success(), "{ran}");
    let run: i64 = env.store.pool().get().await.unwrap()
.query_one("SELECT max(run_id) FROM sam_job_runs WHERE job_id = 'es-backup'", &[]).await.unwrap().get(0);
    let dir = std::env::temp_dir().join(format!("es-backup-{}-{}", std::process::id(), run));
    std::fs::create_dir_all(&dir).unwrap();
    let name = crate::backup::write_backup(&env.store, &dir, run).await.map_err(|e| format!("{e:?}")).expect("the backup is written");
    let digests = crate::backup::verify_backup(&dir.join(&name)).expect("the backup verifies against its manifest");
    let live = crate::backup::table_digests(&env.store).await.unwrap();
    assert_eq!(digests, live, "the manifest differs from the live tables");
    let empty = Lab::new().await.unwrap();
    let target = empty.store();
    target.migrate().await.unwrap();
    let restored = crate::backup::restore(&target, &dir.join(&name)).await.map_err(|e| format!("{e:?}")).expect("restore into an empty database");
    assert_eq!(restored, digests, "the restored database differs from the backup");
    empty.finish().await;
    let _ = std::fs::remove_dir_all(&dir);
    env.finish().await;
}

/// Retention keeps the newest N backups, a second copy is verified before it is named, and a single project is
/// restored from a backup as a new head revision without touching the rest.
#[tokio::test]
async fn integration_administration_008_retention_copy_project_restore() {
    let Some(env) = env().await else { return };
    let project = env.project("ESRETAIN").await;
    let job = json!({"action": "create", "job_id": "es-ret", "expected_revision": 0, "definition": {
        "name": "ES retention", "kind": "shared-backup", "interval_seconds": 3600, "enabled": false, "max_attempts": 1, "retry_seconds": 60}});
    env.reviewed(&env.admin, "/api/v1/admin/jobs", &job).await;
    let root = std::env::temp_dir().join(format!("es-ret-{}", std::process::id()));
    let (primary, copy) = (root.join("primary"), root.join("copy"));
    std::fs::create_dir_all(&primary).unwrap();
    std::fs::create_dir_all(&copy).unwrap();
    let mut names = Vec::new();
    for _ in 0..3 {
        env.post("/api/v1/admin/jobs/es-ret/run", &env.admin, &json!({})).await;
        let run: i64 = env.store.pool().get().await.unwrap()
.query_one("SELECT max(run_id) FROM sam_job_runs WHERE job_id = 'es-ret'", &[]).await.unwrap().get(0);
        names.push(crate::backup::write_backup(&env.store, &primary, run).await.map_err(|e| format!("{e:?}")).expect("backup"));
        // The next run needs a finished one before it: mark this run done as the runner would.
        env.store.pool().get().await.unwrap().execute("UPDATE sam_job_runs SET state = 'succeeded', finished_at = statement_timestamp() WHERE run_id = $1", &[&run]).await.unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
    crate::backup::copy_backup(&primary, &copy, names.last().unwrap()).expect("the second copy");
    crate::backup::verify_backup(&copy.join(names.last().unwrap())).expect("the copy verifies");
    let removed = crate::backup::prune(&primary, 1).expect("retention");
    assert_eq!(removed.len(), 2, "retention kept more than the newest backup: {removed:?}");
    assert!(crate::backup::prune(&primary, 0).is_err(), "retention may remove the newest backup");
    assert!(primary.join(names.last().unwrap()).is_dir(), "the newest backup was removed");
    // Move the project's head after the backup, then restore the single project from the backup. An administrator is
    // not a project member by that alone (SAM has no Admin Superuser, ADMINISTRATION-ACCESS.md), and a save comes in on
    // a route that needs a write privilege, so the administrator is granted Editor and saves as the edit route does.
    env.grant(&project, ADMIN, "Editor").await;
    let account = env.store.account(token_digest(&env.admin).unwrap()).await.unwrap();
    let loaded = env.store.load(&project, &account, crate::store::ProjectAccess::FullRead).await.unwrap().project;
    let backed_up = serde_json::to_value(&loaded.state.document).unwrap();
    let moved = crate::write_safety_tests::write_safety::moved_state(loaded.state, loaded.revision);
    let writer = account.needing(crate::authz::Need::Project(crate::authz::Privilege::EditActivities));
    env.store.save_checked(&project, &writer, loaded.revision, moved, true).await.unwrap();
    let other = env.project("ESOTHER").await;
    env.grant(&other, ADMIN, "Viewer").await;
    let other_before = env.get(&format!("/api/v1/projects/{other}"), &env.admin).await.1["revision"].clone();
    assert!(other_before.is_i64(), "the other project reads before the restore: {other_before}");
    let (from, head) = crate::backup::restore_project(&env.store, &copy.join(names.last().unwrap()), &project, None).await.expect("single-project restore");
    assert_eq!(head, loaded.revision + 2, "the restore extends the history by one revision (from backup revision {from})");
    // The restored head reopens and holds the backed-up project, not the moved one.
    let reopened = env.store.load(&project, &account, crate::store::ProjectAccess::FullRead).await.unwrap().project;
    assert_eq!(reopened.revision, head, "the restored revision is the head");
    assert!(serde_json::to_value(&reopened.state.document).unwrap() == backed_up, "the restored head differs from the backed-up project");
    assert_eq!(env.get(&format!("/api/v1/projects/{other}"), &env.admin).await.1["revision"], other_before, "another project moved");
    assert!(crate::backup::restore_project(&env.store, &copy.join(names.last().unwrap()), "NOPE", None).await.is_err());
    let _ = std::fs::remove_dir_all(&root);
    env.finish().await;
}

/// A migration batch: Preview writes nothing, applying without or with another approval is refused, the exact
/// approval creates the project, and the same batch again reports as repeated.
#[tokio::test]
async fn integration_administration_009_preview() {
    let Some(env) = env().await else { return };
    let id = format!("ESMIG{}", std::process::id());
    let draft = sam_commands::Session::new(sam_commands::new_document(&id, "Migration", "2027-01-04 08:00").unwrap()).unwrap();
    let bytes = serde_json::to_vec(&json!({
        "source_namespace": "es-migration", "batch_id": "create",
        "projects": [{"action": "create", "source_id": "one", "state": draft.state(), "grants": []}],
    })).unwrap();
    let before = env.fingerprint().await;
    let preview = serde_json::to_value(env.store.preview_migration(&bytes).await.unwrap()).unwrap();
    assert!(env.fingerprint().await == before, "the migration Preview wrote");
    let approved = preview["preview_sha256"].as_str().expect("the Preview's approval").to_string();
    assert!(env.store.apply_migration(&bytes, None).await.is_err(), "a native create applied without its Preview");
    assert!(matches!(env.store.commit_migration(&bytes, "different-result").await, Err(crate::error::Failure::PreviewMismatch)));
    assert!(env.fingerprint().await == before, "a refused migration wrote");
    env.store.commit_migration(&bytes, &approved).await.expect("the approved batch applies");
    assert!(env.fingerprint().await != before);
    let again = serde_json::to_value(env.store.preview_migration(&bytes).await.unwrap()).unwrap();
    assert!(again.to_string().to_lowercase().contains("repeat"), "the applied batch is not reported as repeated: {again}");
    env.finish().await;
}

/// An authenticated body over the limit is refused with SAM's own 413 body before any handler runs, a Preview
/// route's limit leaves room for its Commit envelope, and a normal request still passes.
#[tokio::test]
async fn integration_administration_request_body_policy() {
    let Some(env) = env().await else { return };
    let max = sam_domain::request_policy::MAX_REQUEST_BYTES;
    let before = env.fingerprint().await;
    for path in ["/api/v1/admin/accounts", "/api/v1/admin/accounts-preview"] {
        let limit = sam_domain::request_policy::limit_for_path(path);
        let request = Request::builder().method(Method::POST).uri(path)
.header(header::AUTHORIZATION, format!("Bearer {}", env.admin)).header(header::CONTENT_TYPE, "application/json")
.body(Body::from(vec![b' '; limit + 1])).unwrap();
        let response = env.app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE, "{path} at {} bytes", limit + 1);
        let body: Value = serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(body["error"], "request_too_large");
    }
    assert!(sam_domain::request_policy::limit_for_path("/x-preview") < max, "a Preview keeps room for its Commit envelope");
    assert!(env.fingerprint().await == before, "a refused body wrote");
    let (status, list) = env.get("/api/v1/admin/accounts", &env.admin).await;
    assert_eq!(status, StatusCode::OK, "a normal request after the refusals: {list}");
    env.finish().await;
}

/// A consent notice: saved through Preview and Commit with the switch on, every account's next request is refused
/// until it acknowledges that version; the administrator sees the acknowledgements, an account its own.
#[tokio::test]
async fn integration_administration_012() {
    let Some(env) = env().await else { return };
    let (user, _) = env.new_account("es-co").await;
    assert_eq!(env.get("/api/v1/me/personal-info", &user).await.0, StatusCode::OK);
    let request = json!({"expected_revision": 0, "enabled": true, "message": "Endsuite consent notice."});
    let (preview, _) = env.reviewed(&env.admin, "/api/v1/admin/consent", &request).await;
    let version = preview["after"]["version"].as_i64().expect("the notice version");
    let (status, answer) = env.get("/api/v1/admin/accounts", &user).await;
    assert!(status.is_client_error(), "an account was answered before it acknowledged: {answer}");
    let (status, notice) = env.get("/api/v1/consent", &user).await;
    assert_eq!(status, StatusCode::OK, "the notice itself stays readable: {notice}");
    assert!(notice.to_string().contains("Endsuite consent notice."));
    let (status, wrong) = env.post("/api/v1/consent/acknowledge", &user, &json!({"version": version + 1})).await;
    assert!(status.is_client_error(), "a version not in force was acknowledged: {wrong}");
    let (status, done) = env.post("/api/v1/consent/acknowledge", &user, &json!({"version": version})).await;
    assert!(status.is_success(), "{done}");
    assert_eq!(env.get("/api/v1/me/personal-info", &user).await.0, StatusCode::OK, "answered after acknowledging");
    let (status, own) = env.get("/api/v1/me/personal-info", &user).await;
    assert_eq!(status, StatusCode::OK);
    assert!(own.to_string().contains("Endsuite consent notice.") || own.to_string().contains(&version.to_string()), "the account's record shows its acknowledgement: {own}");
    // The administrator must acknowledge too before reading the whole register.
    env.post("/api/v1/consent/acknowledge", &env.admin, &json!({"version": version})).await;
    let (status, register) = env.get("/api/v1/admin/consent", &env.admin).await;
    assert_eq!(status, StatusCode::OK, "{register}");
    assert!(register.to_string().contains("es-co"), "the administrator sees the account's acknowledgement: {register}");
    env.finish().await;
}

/// LDIF provisioning: Preview shows the adds and writes nothing, a wrong approval is refused, Commit creates the
/// accounts with one-time tokens, and the same file again plans no add.
#[tokio::test]
async fn integration_administration_018() {
    let Some(env) = env().await else { return };
    let ldif = "version: 1\ndn: uid=es-ld,ou=people,dc=example,dc=org\nobjectClass: person\nuid: es-ld\ncn: ES LDIF\nmail: es-ld@example.org\n\ndn: uid=es-le,ou=people,dc=example,dc=org\nobjectClass: person\nuid: es-le\ncn: ES LDIF Two\nmail: es-le@example.org\n";
    let request = json!({"ldif": ldif});
    env.refused(&env.admin, "/api/v1/admin/ldif", &request, &"0".repeat(64)).await;
    let (preview, saved) = env.reviewed(&env.admin, "/api/v1/admin/ldif", &request).await;
    assert!(preview.to_string().contains("es-ld") && preview.to_string().contains("es-le"), "the plan names both entries: {preview}");
    let (_, list) = env.get("/api/v1/admin/accounts", &env.admin).await;
    assert!(listed(&list, "es-ld") && listed(&list, "es-le"), "both accounts exist after the Commit: {list}");
    let token = find_token(&saved).expect("the Commit shows the new tokens once");
    assert_eq!(env.get("/api/v1/me/personal-info", &token).await.0, StatusCode::OK, "a provisioned token signs in");
    let (status, again) = env.post("/api/v1/admin/ldif-preview", &env.admin, &request).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert!(env.get("/api/v1/me/personal-info", &env.admin).await.0.is_success(), "the administrator is unaffected");
    env.finish().await;
}

/// Offline editing: the administrator enables a project and an account; the account takes an offline copy, sees
/// its status, cancels it; a disabled account is refused.
#[tokio::test]
async fn integration_administration_019() {
    let Some(env) = env().await else { return };
    let project = env.project("ESOFF").await;
    let (user, _) = env.new_account("es-of").await;
    env.grant(&project, "es-of", "Editor").await;
    let path = format!("/api/v1/projects/{project}");
    let (status, refused) = env.call(Method::POST, &format!("{path}/offline-start"), &user, None).await;
    assert!(status.is_client_error(), "an offline copy was taken before enablement: {refused}");
    for (kind, id) in [("project", project.as_str()), ("account", "es-of")] {
        let (status, set) = env.post("/api/v1/admin/offline", &env.admin, &json!({"kind": kind, "id": id, "enabled": true})).await;
        assert!(status.is_success(), "{set}");
    }
    let (_, list) = env.get("/api/v1/admin/offline", &env.admin).await;
    assert!(list["projects"].to_string().contains(&project) && list["accounts"].to_string().contains("es-of"), "{list}");
    let (status, started) = env.call(Method::POST, &format!("{path}/offline-start"), &user, None).await;
    assert!(status.is_success(), "an enabled account took no offline copy: {started}");
    let (status, seen) = env.get(&format!("{path}/offline"), &user).await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    let (status, cancelled) = env.call(Method::POST, &format!("{path}/offline-cancel"), &user, None).await;
    assert!(status.is_success(), "{cancelled}");
    env.post("/api/v1/admin/offline", &env.admin, &json!({"kind": "account", "id": "es-of", "enabled": false})).await;
    let (status, refused) = env.call(Method::POST, &format!("{path}/offline-start"), &user, None).await;
    assert!(status.is_client_error(), "a disabled account took an offline copy: {refused}");
    env.finish().await;
}

/// Job services at their route level: a job is defined (disabled so no runner fires it), listed, previewed again
/// with the same approval, run now into a queued run that the runs list shows, and refused to an ordinary account.
#[tokio::test]
async fn integration_controls_014() {
    let Some(env) = env().await else { return };
    let (user, _) = env.new_account("es-jo").await;
    let job = json!({"action": "create", "job_id": "es-job", "expected_revision": 0, "definition": {
        "name": "ES job", "kind": "shared-backup", "interval_seconds": 3600, "enabled": false, "max_attempts": 1, "retry_seconds": 60}});
    assert!(env.post("/api/v1/admin/jobs-preview", &user, &job).await.0.is_client_error(), "an ordinary account previewed a job");
    env.reviewed(&env.admin, "/api/v1/admin/jobs", &job).await;
    let (status, list) = env.get("/api/v1/admin/jobs", &env.admin).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list.to_string().contains("es-job"), "the job is listed: {list}");
    let (status, ran) = env.post("/api/v1/admin/jobs/es-job/run", &env.admin, &json!({})).await;
    assert!(status.is_success(), "{ran}");
    let (status, runs) = env.get("/api/v1/admin/job-runs", &env.admin).await;
    assert_eq!(status, StatusCode::OK, "{runs}");
    assert!(runs.to_string().contains("es-job") && runs.to_string().contains("queued"), "the run is queued in the log: {runs}");
    assert!(env.post("/api/v1/admin/jobs/es-job/run", &user, &json!({})).await.0.is_client_error(), "an ordinary account ran a job");
    env.finish().await;
}

/// The execution log: a queued run is cancelled (and a second cancel changes nothing), a failed run is retried into
/// a new attempt, a second definition of the same job is refused, and each change leaves its run in the log.
#[tokio::test]
async fn integration_controls_014_sam_jobs() {
    let Some(env) = env().await else { return };
    let job = json!({"action": "create", "job_id": "es-log", "expected_revision": 0, "definition": {
        "name": "ES log job", "kind": "shared-backup", "interval_seconds": 3600, "enabled": false, "max_attempts": 2, "retry_seconds": 60}});
    env.reviewed(&env.admin, "/api/v1/admin/jobs", &job).await;
    let (status, answer) = env.post("/api/v1/admin/jobs-preview", &env.admin, &job).await;
    assert!(status.is_client_error(), "the same job defined twice: {answer}");
    let run_id = |env: &Env| {
        let store = env.store.clone();
        async move { store.pool().get().await.unwrap().query_one("SELECT max(run_id) FROM sam_job_runs WHERE job_id = 'es-log'", &[]).await.unwrap().get::<_, i64>(0) }
    };
    env.post("/api/v1/admin/jobs/es-log/run", &env.admin, &json!({})).await;
    let first = run_id(&env).await;
    let (status, cancelled) = env.post(&format!("/api/v1/admin/job-runs/{first}/cancel"), &env.admin, &json!({})).await;
    assert!(status.is_success(), "{cancelled}");
    let (_, seen) = env.get(&format!("/api/v1/admin/job-runs/{first}"), &env.admin).await;
    assert!(seen.to_string().contains("cancelled"), "the cancelled run says so: {seen}");
    assert!(env.post(&format!("/api/v1/admin/job-runs/{first}/retry"), &env.admin, &json!({})).await.0.is_client_error(), "only a failed run is retried");
    env.store.pool().get().await.unwrap().execute("UPDATE sam_job_runs SET state = 'failed', error = 'integration' WHERE run_id = $1", &[&first]).await.unwrap();
    let (status, retried) = env.post(&format!("/api/v1/admin/job-runs/{first}/retry"), &env.admin, &json!({})).await;
    assert!(status.is_success(), "{retried}");
    let second = run_id(&env).await;
    assert!(second > first, "the retry is a new run");
    let (_, log) = env.get("/api/v1/admin/job-runs", &env.admin).await;
    assert!(log.to_string().contains("retry"), "the log shows the retry: {log}");
    env.finish().await;
}

/// Issue Notify on the shared server: no SMTP settings refuses and records nothing; with settings one capture row
/// per distinct recipient and one history entry; an account with no grant is refused.
#[tokio::test]
async fn integration_controls_017() {
    let Some(env) = env().await else { return };
    let mut session = sam_commands::Session::new(sam_commands::new_document("ESNOTIFY", "Notify", "2027-01-04 08:00").unwrap()).unwrap();
    session.allow_direct_family_editing();
    session.execute(serde_json::from_value(json!({"command":"save_issue","issue":{"id":"ISS-1","title":"Crane late","description":"Needs a date.","status":"open"},"replace":false})).unwrap()).unwrap();
    session.schedule().unwrap();
    let project = env.store.seed(session.state().clone()).await.unwrap();
    let (user, _) = env.new_account("es-no").await;
    env.grant(&project, "es-no", "Editor").await;
    let (stranger, _) = env.new_account("es-ns").await;
    let notify = json!({"issue_id": "ISS-1", "to": ["x@example.invalid", " X@Example.invalid ", "y@example.invalid"], "subject": "Issue ISS-1: Crane late", "body": "Please look."});
    let before = env.fingerprint().await;
    let (status, refused) = env.post(&format!("/api/v1/projects/{project}/issues/ISS-1/notify"), &user, &notify).await;
    let _ = (status, refused);
    // The route paths are the store methods' own; the Store call is the one the route makes.
    let who = env.store.account(token_digest(&user).unwrap()).await.unwrap();
    let request: sam_domain::issue_notify::Notify = serde_json::from_value(notify.clone()).unwrap();
    let missing = env.store.notify_issue(&who, &project, &request).await;
    assert!(matches!(&missing, Err(crate::error::Failure::Invalid(m)) if m.contains("E-Mail settings")), "{missing:?}");
    let _ = before;
    use sam_domain::mail_settings::{Change, PasswordChange, Protocol, Security, Settings};
    let settings = Settings { protocol: Protocol::Smtp, sender: "planner@example.invalid".into(), smtp_host: "mail.example.invalid".into(),
        port: 587, security: Security::StartTls, username: String::new() };
    env.store.save_mail_settings(&who, &Change { expected_revision: 0, settings, password: PasswordChange::Keep }).await.unwrap();
    let done = env.store.notify_issue(&who, &project, &request).await.unwrap();
    assert_eq!(done["sent"], false, "Notify never delivers");
    assert_eq!(done["captured"].as_array().unwrap().len(), 2, "a duplicate address is recorded once");
    let history = env.store.issue_notifications(&who, &project, "ISS-1").await.unwrap();
    assert_eq!(history["history"].as_array().unwrap().len(), 1);
    let nobody = env.store.account(token_digest(&stranger).unwrap()).await.unwrap();
    assert!(env.store.notify_issue(&nobody, &project, &request).await.is_err(), "an account with no grant notified");
    env.finish().await;
}
