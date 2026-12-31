use super::*;
use axum::{Router, body::{Body, to_bytes}, http::{Method, Request, StatusCode, header}};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::atomic::{AtomicU32, Ordering}};
use tower::ServiceExt;

const OPERATOR_SECRET: &str = "operator fixture password";
const PLANNER_SECRET: &str = "planner fixture password";
const RESET_SECRET: &str = "reset fixture password";
const NEW_SECRET: &str = "changed fixture password";
const ACCOUNTS: &str = "/api/v1/admin/accounts";

#[test]
fn salts_are_independent_and_verification_uses_the_stored_parameters() {
    let first = PasswordHash::derive(PLANNER_SECRET).unwrap();
    let second = PasswordHash::derive(PLANNER_SECRET).unwrap();
    assert_ne!(first.salt, second.salt);
    assert_ne!(first.hash, second.hash);
    assert_eq!(first.iterations, 600_000);
    assert!(first.verify(PLANNER_SECRET));
    assert!(!first.verify(RESET_SECRET));
    let upgraded_iterations = first.iterations + 25;
    let mut upgraded = first.clone();
    upgraded.iterations = upgraded_iterations;
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(upgraded_iterations as u32).unwrap(),
        &upgraded.salt, PLANNER_SECRET.as_bytes(), &mut upgraded.hash);
    assert!(upgraded.verify(PLANNER_SECRET));
}

struct Lab {
    root: Store,
    config: tokio_postgres::Config,
    schema: String,
}

impl Lab {
    async fn new() -> Option<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let url = std::env::var("SAM_TEST_DATABASE_URL").ok()?;
        let root = Store::connect(&url).unwrap();
        let schema = format!("a3_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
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

async fn call(app: &Router, method: Method, path: &str, token: Option<&str>, body: Option<Value>) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(path).header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token { request = request.header(header::AUTHORIZATION, format!("Bearer {token}")); }
    let body = body.map(|value| Body::from(serde_json::to_vec(&value).unwrap())).unwrap_or_else(Body::empty);
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
    let bytes = to_bytes(response.into_body(), 8 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn post(app: &Router, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, path, Some(token), Some(body)).await
}

async fn login(lab: &Lab, username: &str, password: &str) -> (StatusCode, Value) {
    // Use a fresh listener state for each synthetic attempt so the test has no rate-limit sleeps.
    call(&crate::api::router(lab.store()), Method::POST, "/api/v1/session/login", None,
        Some(json!({"username": username, "password": password}))).await
}

fn action(action: &str, id: &str, revision: i64) -> Value {
    json!({"action": action, "account_id": id, "expected_revision": revision})
}

fn approval(preview: &Value) -> Value {
    json!({"request": preview["request"], "preview_sha256": preview["preview_sha256"]})
}

async fn preview_password(app: &Router, token: &str, request: Value, password: &str) -> Value {
    let (status, preview) = post(app, "/api/v1/admin/accounts/password-preview", token,
        json!({"request": request, "password": password})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!preview.to_string().contains(password));
    assert!(preview["request"]["credential_ref"].is_string());
    preview
}

async fn change(app: &Router, token: &str, request: Value) -> Value {
    let (status, preview) = post(app, "/api/v1/admin/accounts-preview", token, request).await;
    assert_eq!(status, StatusCode::OK);
    let (status, receipt) = post(app, ACCOUNTS, token, approval(&preview)).await;
    assert_eq!(status, StatusCode::OK);
    receipt
}

async fn state(store: &Store) -> (Vec<crate::backup::TableDigest>, Vec<String>) {
    let client = store.pool().get().await.unwrap();
    let sessions = client.query("SELECT to_jsonb(s)::text FROM sam_password_sessions s ORDER BY token_digest", &[])
.await.unwrap().iter().map(|row| row.get(0)).collect();
    (crate::backup::table_digests(store).await.unwrap(), sessions)
}

async fn bootstrap(store: &Store, account: &str, token: &str, admin: bool) {
    store.provision_account(account, token_digest(token).unwrap()).await.unwrap();
    if admin {
        store.pool().get().await.unwrap()
.execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&account]).await.unwrap();
    }
}

#[tokio::test]
async fn credential_reviews_fail_closed_and_sessions_use_live_scopes() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let operator_token = "a3".repeat(32);
    let service_token = "b3".repeat(32);
    bootstrap(&store, "operator", &operator_token, true).await;
    bootstrap(&store, "service", &service_token, false).await;
    let session = sam_commands::Session::new(sam_commands::new_document("A3", "A3 contract", "2027-01-04 08:00").unwrap()).unwrap();
    store.seed(session.state().clone()).await.unwrap();
    store.set_profile("A3", "service", "Viewer").await.unwrap();

    let before = state(&store).await;
    let initialize = preview_password(&app, &operator_token, action("set-password", "operator", 1), OPERATOR_SECRET).await;
    assert!(state(&store).await == before);
    let mut tampered = approval(&initialize);
    tampered["preview_sha256"] = json!("0".repeat(64));
    assert_eq!(post(&app, ACCOUNTS, &operator_token, tampered).await.0, StatusCode::CONFLICT);
    assert!(state(&store).await == before);
    let (status, saved) = post(&app, ACCOUNTS, &operator_token, approval(&initialize)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["after"], initialize["after"]);
    assert!(!saved.to_string().contains(OPERATOR_SECRET));
    let (status, operator_login) = login(&lab, "OPERATOR", OPERATOR_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let operator_session = operator_login["token"].as_str().unwrap();

    let create = preview_password(&app, operator_session, action("create", "planner", 0), PLANNER_SECRET).await;
    let (status, saved) = post(&app, ACCOUNTS, operator_session, approval(&create)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["after"], create["after"]);
    assert!(saved.get("token").is_none());
    let mut grant = action("grant", "planner", 1);
    grant["project_id"] = json!("A3");
    grant["profile"] = json!("Editor");
    change(&app, operator_session, grant).await;
    change(&app, operator_session, action("make-admin", "planner", 2)).await;

    let before = state(&store).await;
    let (wrong, response) = login(&lab, "planner", RESET_SECRET).await;
    let (unknown, response_unknown) = login(&lab, "absent", RESET_SECRET).await;
    assert_eq!((wrong, unknown), (StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED));
    assert_eq!(response, response_unknown);
    assert!(state(&store).await == before);
    let (status, planner_login) = login(&lab, "planner", PLANNER_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let planner = planner_login["token"].as_str().unwrap();
    assert_eq!(call(&app, Method::GET, "/api/v1/projects/A3", Some(planner), None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, "/api/v1/projects/A3", Some(&service_token), None).await.0, StatusCode::OK);

    let losing_admin = preview_password(&app, planner, action("set-password", "service", 2), RESET_SECRET).await;
    let before = state(&store).await;
    assert_eq!(post(&app, ACCOUNTS, operator_session, approval(&losing_admin)).await.0, StatusCode::CONFLICT);
    assert!(state(&store).await == before);
    let stale = preview_password(&app, operator_session, action("set-password", "planner", 3), RESET_SECRET).await;
    change(&app, operator_session, action("remove-admin", "planner", 3)).await;
    let before = state(&store).await;
    assert_eq!(post(&app, ACCOUNTS, planner, approval(&losing_admin)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(post(&app, ACCOUNTS, operator_session, approval(&stale)).await.0, StatusCode::CONFLICT);
    assert!(state(&store).await == before);

    let mut remove = action("remove-grant", "planner", 4);
    remove["project_id"] = json!("A3");
    change(&app, operator_session, remove).await;
    assert_eq!(call(&app, Method::GET, "/api/v1/projects/A3", Some(planner), None).await.0, StatusCode::NOT_FOUND);
    let reset = preview_password(&app, operator_session, action("set-password", "planner", 5), RESET_SECRET).await;
    assert_eq!(post(&app, ACCOUNTS, operator_session, approval(&reset)).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(planner), None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(login(&lab, "planner", PLANNER_SECRET).await.0, StatusCode::UNAUTHORIZED);
    let (status, reset_login) = login(&lab, "planner", RESET_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let reset_token = reset_login["token"].as_str().unwrap();
    let (status, elsewhere_login) = login(&lab, "planner", RESET_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let elsewhere = elsewhere_login["token"].as_str().unwrap();
    let before = state(&store).await;
    let own_body = |current: &str| json!({"current_password": current, "password": NEW_SECRET});
    let separate_app = crate::api::router(lab.store());
    assert_eq!(post(&separate_app, "/api/v1/me/password-preview", reset_token, own_body(PLANNER_SECRET)).await.0, StatusCode::UNAUTHORIZED);
    assert!(state(&store).await == before);
    let (status, own) = post(&app, "/api/v1/me/password-preview", reset_token, own_body(RESET_SECRET)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(state(&store).await == before);
    assert_eq!(post(&app, "/api/v1/me/password", reset_token, approval(&own)).await.0, StatusCode::OK);
    let (status, new_login) = login(&lab, "planner", NEW_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let fresh = new_login["token"].as_str().unwrap();
    let (status, second_login) = login(&lab, "planner", NEW_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let parallel = second_login["token"].as_str().unwrap();
    assert_eq!(call(&app, Method::POST, "/api/v1/session/logout", Some(fresh), None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(fresh), None).await.0, StatusCode::UNAUTHORIZED);
    // Round 3 H-D: the sign-in that changed the password stays open; every other password session ends.
    assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(elsewhere), None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(reset_token), None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(parallel), None).await.0, StatusCode::OK);
    change(&app, operator_session, action("revoke-sessions", "planner", 7)).await;
    assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(parallel), None).await.0, StatusCode::UNAUTHORIZED);

    let (status, on_disable) = login(&lab, "planner", NEW_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let on_disable = on_disable["token"].as_str().unwrap();
    change(&app, operator_session, action("disable", "planner", 8)).await;
    assert_eq!(login(&lab, "planner", NEW_SECRET).await.0, StatusCode::UNAUTHORIZED);
    change(&app, operator_session, action("enable", "planner", 9)).await;
    assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(on_disable), None).await.0, StatusCode::UNAUTHORIZED);
    let (status, expiring) = login(&lab, "planner", NEW_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    store.pool().get().await.unwrap().execute(
        "UPDATE sam_password_sessions SET expires_at = statement_timestamp() WHERE account_id = 'planner'", &[],
).await.unwrap();
    assert_eq!(call(&app, Method::GET, "/api/v1/projects", expiring["token"].as_str(), None).await.0, StatusCode::UNAUTHORIZED);

    // Removing a legacy token leaves a usable password administrator. Removing its only
    // remaining credential or disabling it would strand the server.
    change(&app, operator_session, action("revoke-token", "operator", 2)).await;
    let before = state(&store).await;
    for operation in ["disable", "revoke-password", "remove-admin"] {
        assert_eq!(post(&app, "/api/v1/admin/accounts-preview", operator_session, action(operation, "operator", 3)).await.0,
            StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert!(state(&store).await == before);
    assert_eq!(call(&app, Method::GET, "/api/v1/projects/A3", Some(&service_token), None).await.0, StatusCode::OK);
    lab.finish().await;
}

#[tokio::test]
async fn restore_keeps_passwords_audit_and_revision_authors_and_excludes_sessions() {
    let Some(source) = Lab::new().await else { return };
    let destination = Lab::new().await.unwrap();
    let store = source.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "c3".repeat(32);
    bootstrap(&store, "operator", &token, true).await;
    let preview = preview_password(&app, &token, action("set-password", "operator", 1), OPERATOR_SECRET).await;
    assert_eq!(post(&app, ACCOUNTS, &token, approval(&preview)).await.0, StatusCode::OK);
    let (status, signed_in) = login(&source, "operator", OPERATOR_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let session_token = signed_in["token"].as_str().unwrap();

    let session = sam_commands::Session::new(sam_commands::new_document("A3B", "Authored", "2027-01-04 08:00").unwrap()).unwrap();
    store.seed(session.state().clone()).await.unwrap();
    store.set_profile("A3B", "operator", "Editor").await.unwrap();
    let actor = store.account(token_digest(session_token).unwrap()).await.unwrap()
.needing(crate::authz::Need::Project(crate::authz::Privilege::EditActivities));
    let mut edit = session;
    edit.execute(sam_commands::Command::UpsertActivity {
        previous_id: None, id: "A".into(), name: "Authored activity".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    let saved = store.save_checked("A3B", &actor, 1, edit.state().clone(), true).await.unwrap();
    assert_eq!(saved.revision, 2);
    let archived = sam_commands::Session::new(sam_commands::new_document("A3C", "Archived", "2027-01-04 08:00").unwrap()).unwrap();
    store.seed(archived.state().clone()).await.unwrap();
    let client = store.pool().get().await.unwrap();
    client.execute(
        "UPDATE sam_projects SET converted_into = 'A3B', converted_baseline = 'fixture-baseline',
         converted_placement = 'fixture-placement' WHERE project_id = 'A3C'",
        &[],
).await.unwrap();
    client.execute(
        "UPDATE sam_project_revisions SET via_app = 'Planner app' WHERE project_id = 'A3B' AND revision = 2",
        &[],
).await.unwrap();
    let checkout = serde_json::to_value(sam_commands::checkout_transfer::Generation {
        id: "c4".repeat(32),
        selection: sam_commands::checkout_transfer::Baselines::All,
    }).unwrap();
    client.execute(
        "INSERT INTO sam_checkout_generations (project_id, checkout) VALUES ('A3B', $1)",
        &[&checkout],
).await.unwrap();
    let run: i64 = client.query_one(
        "INSERT INTO sam_job_runs (job_id, attempt, trigger, state) VALUES ('a3-backup', 1, 'run-now', 'running') RETURNING run_id",
        &[],
).await.unwrap().get(0);
    drop(client);
    let root: PathBuf = std::env::temp_dir().join(format!("sam-{}", source.schema));
    std::fs::create_dir(&root).unwrap();
    let backup_name = crate::backup::write_backup(&store, &root, run).await.unwrap();
    let path = root.join(backup_name);
    let accounts = std::fs::read_to_string(path.join("sam_accounts.jsonl")).unwrap();
    assert!(!accounts.contains(OPERATOR_SECRET));
    assert!(!accounts.contains(session_token));
    assert!(!path.join("sam_password_sessions.jsonl").exists());
    let restored = destination.store();
    // A new server that was set up first (it then has the built-in profiles and the starter EPS) is still empty...
    restored.migrate().await.unwrap();
    let digests = crate::backup::restore(&restored, &path).await.unwrap();
    assert_eq!(digests, crate::backup::table_digests(&store).await.unwrap());
    //...and one that holds data is refused, untouched.
    assert!(crate::backup::restore(&restored, &path).await.is_err());
    assert_eq!(digests, crate::backup::table_digests(&restored).await.unwrap());
    let restored_app = crate::api::router(restored.clone());
    assert_eq!(call(&restored_app, Method::GET, "/api/v1/projects", Some(session_token), None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(login(&destination, "operator", OPERATOR_SECRET).await.0, StatusCode::OK);
    let client = restored.pool().get().await.unwrap();
    let restored_checkout: Value = client.query_one(
        "SELECT checkout FROM sam_checkout_generations WHERE project_id = 'A3B'", &[],
).await.unwrap().get(0);
    assert_eq!(restored_checkout, checkout);
    let authors: String = client.query_one("SELECT editor_account_id FROM sam_project_revisions WHERE project_id = 'A3B' AND revision = 2", &[])
.await.unwrap().get(0);
    assert_eq!(authors, "operator");
    let via_app: Option<String> = client.query_one(
        "SELECT via_app FROM sam_project_revisions WHERE project_id = 'A3B' AND revision = 2", &[],
).await.unwrap().get(0);
    assert_eq!(via_app.as_deref(), Some("Planner app"));
    let audit: i64 = client.query_one("SELECT count(*) FROM sam_account_audit WHERE action = 'set-password' AND actor = 'operator'", &[])
.await.unwrap().get(0);
    assert_eq!(audit, 1);
    drop(client);

    // Recreate historical rows with the writer's UTC snapshot. A session's local
    // offset would spell saved_at differently and change the manifest digest.
    let mut client = store.pool().get().await.unwrap();
    let snapshot = crate::backup::snapshot(&mut client).await.unwrap();
    let legacy_profiles: Vec<String> = snapshot.query(
        "SELECT to_jsonb(p)::text FROM sam_security_profiles p WHERE profile_name <> 'Project Superuser'
         ORDER BY profile_name COLLATE \"C\"", &[],
).await.unwrap().iter().map(|row| row.get(0)).collect();
    let manifest_path = path.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    let replace_rows = |manifest: &mut Value, table: &str, rows: &[String]| {
        let contents = format!("{}\n", rows.join("\n"));
        let entry = manifest["tables"].as_array_mut().unwrap().iter_mut().find(|row| row["table"] == table).unwrap();
        entry["rows"] = json!(rows.len());
        entry["bytes"] = json!(contents.len());
        entry["sha256"] = json!(sam_domain::sha256(contents.as_bytes()));
        std::fs::write(path.join(format!("{table}.jsonl")), contents).unwrap();
    };
    let legacy_revisions: Vec<String> = snapshot.query(
        "SELECT (to_jsonb(r) - ARRAY['via_app', 'restored_from', 'file_sha256'])::text FROM sam_project_revisions r ORDER BY project_id COLLATE \"C\", revision", &[],
).await.unwrap().iter().map(|row| row.get(0)).collect();
    // Before 083 there are no exercises, no progress links, no updates and no other links. The backups of 0.5.0 are like this, and restore whole.
    for table in ["sam_exercises", "sam_exercise_copies", "sam_progress_links", "sam_updates", "sam_owner_links", "sam_table_links", "sam_exercise_ways", "sam_exercise_members", "sam_group_copies", "sam_class_links", "sam_class_rules", "sam_projects_apart", "sam_sheet_columns"] {
        std::fs::remove_file(path.join(format!("{table}.jsonl"))).unwrap();
        manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != table);
    }
    // Before 088 a version does not name the file it came from.
    let without_files: Vec<String> = snapshot.query(
        "SELECT (to_jsonb(r) - 'file_sha256')::text FROM sam_project_revisions r ORDER BY project_id COLLATE \"C\", revision", &[],
).await.unwrap().iter().map(|row| row.get(0)).collect();
    replace_rows(&mut manifest, "sam_project_revisions", &without_files);
    manifest["schema_version"] = json!(crate::store::schema_before_migration("083-exercises.sql"));
    std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    crate::backup::verify_backup(&path).unwrap();
    let before_exercises = Lab::new().await.unwrap();
    crate::backup::restore(&before_exercises.store(), &path).await.unwrap();
    before_exercises.finish().await;
    // Before 082 a version does not say which one it brought back; everything else of 0.5.0 is there. The backups of the servers
    // from 0.4.9 to 0.4.12 are like this.
    let without_restores: Vec<String> = snapshot.query(
        "SELECT (to_jsonb(r) - ARRAY['restored_from', 'file_sha256'])::text FROM sam_project_revisions r ORDER BY project_id COLLATE \"C\", revision", &[],
).await.unwrap().iter().map(|row| row.get(0)).collect();
    replace_rows(&mut manifest, "sam_project_revisions", &without_restores);
    for migration in ["082-history-lines.sql", "081-revision-changes.sql"] {
        manifest["schema_version"] = json!(crate::store::schema_before_migration(migration));
        std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        crate::backup::verify_backup(&path).unwrap();
        let destination = Lab::new().await.unwrap();
        crate::backup::restore(&destination.store(), &path).await.unwrap_or_else(|e| panic!("before {migration}: {e}"));
        let kept: i64 = destination.store().pool().get().await.unwrap().query_one("SELECT count(*) FROM sam_project_revisions WHERE restored_from IS NULL", &[]).await.unwrap().get(0);
        assert_eq!(kept as usize, without_restores.len(), "before {migration}");
        destination.finish().await;
    }
    replace_rows(&mut manifest, "sam_project_revisions", &legacy_revisions);
    let legacy_projects: Vec<String> = snapshot.query(
        "SELECT (to_jsonb(p) - ARRAY['converted_into', 'converted_baseline', 'converted_placement'])::text
         FROM sam_projects p ORDER BY project_id COLLATE \"C\"", &[],
).await.unwrap().iter().map(|row| row.get(0)).collect();
    // Before 065 company objects have no retired column.
    let legacy_objects: Vec<String> = snapshot.query(
        "SELECT (to_jsonb(o) - 'retired')::text FROM sam_company_objects o
         ORDER BY source_namespace COLLATE \"C\", kind COLLATE \"C\", source_id COLLATE \"C\"", &[],
).await.unwrap().iter().map(|row| row.get(0)).collect();

    // Before 068 accounts have no deleted_at column (A3 account deletion).
    let pre_deletion_accounts: Vec<String> = snapshot.query(
        "SELECT (to_jsonb(a) - 'deleted_at')::text FROM sam_accounts a ORDER BY account_id COLLATE \"C\"", &[],
).await.unwrap().iter().map(|row| row.get(0)).collect();
    // The two oldest supported schemas use pre-password account JSON. Use PostgreSQL's JSON
    // encoding so restore can check the original digest.
    let old_rows: Vec<String> = snapshot.query(
        "SELECT (to_jsonb(a) - ARRAY['password_algorithm', 'password_iterations', 'password_salt', 'password_hash', 'deleted_at'])::text
         FROM sam_accounts a ORDER BY account_id COLLATE \"C\"", &[],
).await.unwrap().iter().map(|row| row.get(0)).collect();
    snapshot.commit().await.unwrap();
    drop(client);
    // Nothing older has the tables of project sharing (080).
    for table in ["sam_guests", "sam_project_sharing", "sam_project_shares"] {
        std::fs::remove_file(path.join(format!("{table}.jsonl"))).unwrap();
        manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != table);
    }
    for migration in [
        "078-agent-access.sql", "077-cloud-sign-in.sql", "076-account-seats.sql",
        "075-shared-records.sql", "072-timesheet-approvals.sql", "071-ldap-sign-in.sql",
        "068-account-deletion.sql", "067-cpp-templates.sql", "066-exchange-templates.sql",
        "065-company-calendar-retirement.sql", "064-checkout-generations.sql", "063-baseline-conversion.sql",
        "062-project-checker-profile.sql", "061-account-passwords.sql", "060-xer-sources.sql",
    ] {
        let version = crate::store::schema_before_migration(migration);
        manifest["schema_version"] = json!(version);
        // A backup written before the seats has no seat table; every account is then an editor.
        if migration == "076-account-seats.sql" {
            std::fs::remove_file(path.join("sam_account_seats.jsonl")).unwrap();
            manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != "sam_account_seats");
        }
        // r25 (end test pass, 4 Dec 2026): a backup written before the shared records has neither of their tables.
        if migration == "075-shared-records.sql" {
            for table in ["sam_shared_records", "sam_shared_record_log"] {
                std::fs::remove_file(path.join(format!("{table}.jsonl"))).unwrap();
                manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != table);
            }
        }
        if migration == "072-timesheet-approvals.sql" {
            std::fs::remove_file(path.join("sam_timesheet_approvals.jsonl")).unwrap();
            manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != "sam_timesheet_approvals");
        }
        if migration == "071-ldap-sign-in.sql" {
            for table in ["sam_ldap_settings", "sam_ldap_accounts"] {
                std::fs::remove_file(path.join(format!("{table}.jsonl"))).unwrap();
                manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != table);
            }
        }
        if migration == "068-account-deletion.sql" {
            replace_rows(&mut manifest, "sam_accounts", &pre_deletion_accounts);
        }
        if migration == "067-cpp-templates.sql" {
            std::fs::remove_file(path.join("sam_cpp_templates.jsonl")).unwrap();
            manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != "sam_cpp_templates");
        }
        if migration == "066-exchange-templates.sql" {
            std::fs::remove_file(path.join("sam_exchange_template_catalog.jsonl")).unwrap();
            manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != "sam_exchange_template_catalog");
        }
        if migration == "065-company-calendar-retirement.sql" && !legacy_objects.is_empty() {
            replace_rows(&mut manifest, "sam_company_objects", &legacy_objects);
        }
        if migration == "064-checkout-generations.sql" {
            std::fs::remove_file(path.join("sam_checkout_generations.jsonl")).unwrap();
            manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != "sam_checkout_generations");
        }
        if migration == "063-baseline-conversion.sql" {
            replace_rows(&mut manifest, "sam_projects", &legacy_projects);
        }
        if migration == "062-project-checker-profile.sql" {
            replace_rows(&mut manifest, "sam_security_profiles", &legacy_profiles);
        }
        if migration == "061-account-passwords.sql" {
            replace_rows(&mut manifest, "sam_accounts", &old_rows);
        }
        if migration == "060-xer-sources.sql" {
            for table in ["sam_xer_sources", "sam_revision_xer_sources"] {
                std::fs::remove_file(path.join(format!("{table}.jsonl"))).unwrap();
                manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != table);
            }
        }
        std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let legacy_destination = Lab::new().await.unwrap();
        let legacy = legacy_destination.store();
        crate::backup::verify_backup(&path).unwrap();
        crate::backup::restore(&legacy, &path).await.unwrap_or_else(|e| panic!("before {migration}: {e}"));
        assert!(legacy.account(token_digest(&token).unwrap()).await.is_ok());
        let expected = if matches!(migration, "061-account-passwords.sql" | "060-xer-sources.sql") {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::OK
        };
        assert_eq!(login(&legacy_destination, "operator", OPERATOR_SECRET).await.0, expected);
        let client = legacy.pool().get().await.unwrap();
        let via_app: Option<String> = client.query_one(
            "SELECT via_app FROM sam_project_revisions WHERE project_id = 'A3B' AND revision = 2", &[],
).await.unwrap().get(0);
        assert_eq!(via_app, None, "before {migration}");
        let generations: i64 = client.query_one("SELECT count(*) FROM sam_checkout_generations", &[]).await.unwrap().get(0);
        if version <= crate::store::schema_before_migration("064-checkout-generations.sql") {
            assert_eq!(generations, 0);
        }
        let templates: i64 = client.query_one("SELECT count(*) FROM sam_exchange_template_catalog", &[]).await.unwrap().get(0);
        if version <= crate::store::schema_before_migration("066-exchange-templates.sql") {
            assert_eq!(templates, 0);
        }
        let cpp_templates: i64 = client.query_one("SELECT count(*) FROM sam_cpp_templates", &[]).await.unwrap().get(0);
        // Backups from before 071 and 072 already hold the CPP templates, as one from before 068 does.
        if version <= crate::store::schema_before_migration("067-cpp-templates.sql") {
            assert_eq!(cpp_templates, 0);
        }
        let deleted: i64 = client.query_one("SELECT count(*) FROM sam_accounts WHERE deleted_at IS NOT NULL", &[]).await.unwrap().get(0);
        assert_eq!(deleted, 0);
        let retired: i64 = client.query_one("SELECT count(*) FROM sam_company_objects WHERE retired", &[]).await.unwrap().get(0);
        assert_eq!(retired, 0);
        let seeded: bool = client.query_one(
            "SELECT builtin FROM sam_security_profiles WHERE profile_name = 'Project Superuser'", &[],
).await.unwrap().get(0);
        assert!(seeded);
        let conversion_absent: bool = client.query_one(
            "SELECT converted_into IS NULL AND converted_baseline IS NULL AND converted_placement IS NULL
             FROM sam_projects WHERE project_id = 'A3C'", &[],
).await.unwrap().get(0);
        assert_eq!(conversion_absent, version <= crate::store::schema_before_migration("063-baseline-conversion.sql"));
        drop(client);
        legacy_destination.finish().await;
    }

    std::fs::remove_dir_all(root).unwrap();
    destination.finish().await;
    source.finish().await;
}

#[tokio::test]
async fn deletion_removes_live_access_and_keeps_authored_records_through_restore() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let admin = "d3".repeat(32);
    let service = "e3".repeat(32);
    bootstrap(&store, "operator", &admin, true).await;
    bootstrap(&store, "planner", &service, false).await;
    let password = preview_password(&app, &admin, action("set-password", "planner", 1), PLANNER_SECRET).await;
    assert_eq!(post(&app, ACCOUNTS, &admin, approval(&password)).await.0, StatusCode::OK);
    let (status, login_record) = login(&lab, "planner", PLANNER_SECRET).await;
    assert_eq!(status, StatusCode::OK);
    let token = login_record["token"].as_str().unwrap();

    let mut edit = sam_commands::Session::new(sam_commands::new_document("DEL", "Planner's project", "2027-01-04 08:00").unwrap()).unwrap();
    store.seed(edit.state().clone()).await.unwrap();
    store.set_profile("DEL", "planner", "Editor").await.unwrap();
    let actor = store.account(token_digest(token).unwrap()).await.unwrap()
.needing(crate::authz::Need::Project(crate::authz::Privilege::EditActivities));
    edit.execute(sam_commands::Command::UpsertActivity {
        previous_id: None, id: "A".into(), name: "Keep this edit".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    store.save_checked("DEL", &actor, 1, edit.state().clone(), true).await.unwrap();

    let mut client = store.pool().get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    let mut settings = crate::global_security::load(&tx, false).await.unwrap();
    settings.revision = 1;
    settings.accounts.insert("planner".into(), "Resource Manager".into());
    settings.user_obs.insert(sam_domain::global_security::UserObs {
        account: "planner".into(), obs: "team".into(), profile: "Viewer".into(),
    });
    crate::global_security::save(&tx, &settings, "operator").await.unwrap();
    tx.commit().await.unwrap();
    client.batch_execute(
        "INSERT INTO sam_activity_posts (project_id, activity_id, author, body) VALUES ('DEL', 'A', 'planner', 'Keep this comment');
         INSERT INTO sam_migration_eps_directories (source_namespace, revision) VALUES ('office', 1);
         INSERT INTO sam_eps_managers VALUES ('office', 'planner');
         INSERT INTO sam_offline_accounts VALUES ('planner', 'operator');
         INSERT INTO sam_offline_sessions (project_id, account_id, base_revision) VALUES ('DEL', 'planner', 2);
         INSERT INTO sam_project_locks (project_id, kind, holder_account_id, base_revision) VALUES ('DEL', 'checked_out', 'planner', 2);",
).await.unwrap();
    drop(client);
    let baseline = state(&store).await;
    let (status, preview) = post(&app, "/api/v1/admin/accounts-preview", &admin, action("delete", "planner", 3)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["before"]["grants"][0]["project_id"], "DEL");
    assert_eq!(preview["before"]["has_token"], true);
    assert_eq!(preview["before"]["has_password"], true);
    assert_eq!(preview["removed_access"]["password_sessions"], 1);
    assert_eq!(preview["removed_access"]["global_profile"], "Resource Manager");
    assert_eq!(preview["removed_access"]["obs_assignments"][0]["obs"], "team");
    assert_eq!(preview["removed_access"]["eps_namespaces"], json!(["office"]));
    assert_eq!(preview["removed_access"]["offline_sessions"][0]["project_id"], "DEL");
    assert_eq!(preview["removed_access"]["project_locks"][0]["kind"], "checked_out");
    assert!(state(&store).await == baseline);
    let (status, receipt) = post(&app, ACCOUNTS, &admin, approval(&preview)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(receipt["after"], preview["after"]);
    assert_eq!(receipt["removed_access"], preview["removed_access"]);
    assert_eq!(receipt["after"]["deleted"], true);
    assert!(receipt.get("token").is_none());
    for credential in [&service[..], token] {
        assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(credential), None).await.0, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(login(&lab, "planner", PLANNER_SECRET).await.0, StatusCode::UNAUTHORIZED);
    let (status, listed) = call(&app, Method::GET, ACCOUNTS, Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().unwrap().len(), 1);
    for request in [action("create", "Planner", 0), action("enable", "planner", 4)] {
        assert_eq!(post(&app, "/api/v1/admin/accounts-preview", &admin, request).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert!(store.provision_account("planner", token_digest(&service).unwrap()).await.is_err());
    let client = store.pool().get().await.unwrap();
    let access_left: i64 = client.query_one(
        "SELECT (SELECT count(*) FROM sam_project_memberships WHERE account_id = 'planner')
              + (SELECT count(*) FROM sam_password_sessions WHERE account_id = 'planner')
              + (SELECT count(*) FROM sam_eps_managers WHERE account_id = 'planner')
              + (SELECT count(*) FROM sam_offline_accounts WHERE account_id = 'planner')
              + (SELECT count(*) FROM sam_offline_sessions WHERE account_id = 'planner')
              + (SELECT count(*) FROM sam_project_locks WHERE holder_account_id = 'planner')",
        &[],
).await.unwrap().get(0);
    assert_eq!(access_left, 0);
    let settings: Value = client.query_one("SELECT payload FROM sam_global_security WHERE only_row", &[]).await.unwrap().get(0);
    assert!(settings["accounts"].get("planner").is_none());
    assert_eq!(settings["user_obs"], json!([]));
    let run: i64 = client.query_one(
        "INSERT INTO sam_job_runs (job_id, attempt, trigger, state) VALUES ('deletion-backup', 1, 'run-now', 'running') RETURNING run_id",
        &[],
).await.unwrap().get(0);
    drop(client);
    let root = std::env::temp_dir().join(format!("sam-{}-delete", lab.schema));
    std::fs::create_dir(&root).unwrap();
    let backup = crate::backup::write_backup(&store, &root, run).await.unwrap();
    let destination = Lab::new().await.unwrap();
    let restored = destination.store();
    crate::backup::restore(&restored, &root.join(backup)).await.unwrap();
    assert!(restored.account(token_digest(&service).unwrap()).await.is_err());
    assert!(restored.provision_account("planner", token_digest(&service).unwrap()).await.is_err());
    for saved in [&store, &restored] {
        let client = saved.pool().get().await.unwrap();
        let row = client.query_one(
            "SELECT (SELECT editor_account_id FROM sam_project_revisions WHERE project_id = 'DEL' AND revision = 2),
                    (SELECT author FROM sam_activity_posts WHERE project_id = 'DEL'),
                    (SELECT actor FROM sam_account_audit WHERE action = 'session-login' AND account_id = 'planner'),
                    (SELECT actor FROM sam_account_audit WHERE action = 'delete' AND account_id = 'planner')",
            &[],
).await.unwrap();
        assert_eq!((0..4).map(|i| row.get::<_, &str>(i)).collect::<Vec<_>>(), ["planner", "planner", "planner", "operator"]);
    }
    std::fs::remove_dir_all(root).unwrap();
    destination.finish().await;
    lab.finish().await;
}

#[tokio::test]
async fn deletion_refuses_changed_access_stale_revision_lost_permission_and_last_admin() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let admin = "1d".repeat(32);
    let other = "2d".repeat(32);
    let target = "3d".repeat(32);
    bootstrap(&store, "operator", &admin, true).await;
    bootstrap(&store, "other", &other, true).await;
    bootstrap(&store, "planner", &target, false).await;
    let password = preview_password(&app, &admin, action("set-password", "planner", 1), PLANNER_SECRET).await;
    assert_eq!(post(&app, ACCOUNTS, &admin, approval(&password)).await.0, StatusCode::OK);
    let request = action("delete", "planner", 2);
    let (status, first) = post(&app, "/api/v1/admin/accounts-preview", &admin, request.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(login(&lab, "planner", PLANNER_SECRET).await.0, StatusCode::OK);
    let before = state(&store).await;
    assert_eq!(post(&app, ACCOUNTS, &admin, approval(&first)).await.0, StatusCode::CONFLICT);
    assert!(state(&store).await == before);
    let (status, revised) = post(&app, "/api/v1/admin/accounts-preview", &other, request).await;
    assert_eq!(status, StatusCode::OK);
    let actor = store.account(token_digest(&other).unwrap()).await.unwrap().needing(crate::authz::Need::Administrator);
    let commit = serde_json::from_value(approval(&revised)).unwrap();
    change(&app, &admin, action("remove-admin", "other", 1)).await;
    let before = state(&store).await;
    assert!(matches!(store.commit_account(&actor, &commit).await, Err(Failure::AdminRequired)));
    assert_eq!(post(&app, "/api/v1/admin/accounts-preview", &admin, action("delete", "operator", 1)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(state(&store).await == before);
    let (_, approval_before_disable) = post(&app, "/api/v1/admin/accounts-preview", &admin, action("delete", "planner", 2)).await;
    change(&app, &admin, action("disable", "planner", 2)).await;
    let before = state(&store).await;
    assert_eq!(post(&app, ACCOUNTS, &admin, approval(&approval_before_disable)).await.0, StatusCode::CONFLICT);
    assert!(state(&store).await == before);

    change(&app, &admin, action("make-admin", "other", 2)).await;
    let (left, right) = tokio::join!(
        post(&app, "/api/v1/admin/accounts-preview", &admin, action("delete", "other", 3)),
        post(&app, "/api/v1/admin/accounts-preview", &other, action("delete", "operator", 1)),
);
    assert_eq!(left.0, StatusCode::OK);
    assert_eq!(right.0, StatusCode::OK);
    let (left, right) = tokio::join!(
        post(&app, ACCOUNTS, &admin, approval(&left.1)),
        post(&app, ACCOUNTS, &other, approval(&right.1)),
);
    assert_ne!(left.0 == StatusCode::OK, right.0 == StatusCode::OK);
    let client = store.pool().get().await.unwrap();
    let (admins, deletions) = client.query_one(
        "SELECT (SELECT count(*) FROM sam_admins), (SELECT count(*) FROM sam_account_audit WHERE action = 'delete')",
        &[],
).await.map(|row| (row.get::<_, i64>(0), row.get::<_, i64>(1))).unwrap();
    assert_eq!((admins, deletions), (1, 1));
    drop(client);
    lab.finish().await;
}

// ---- Seats, the editor limit and the sign-in limit per address (cloud round r32) ----

async fn seat_admin(store: &Store, token: &str, project: &str) {
    bootstrap(store, "operator", token, true).await;
    let session = sam_commands::Session::new(sam_commands::new_document(project, "Seat contract", "2027-01-04 08:00").unwrap()).unwrap();
    store.seed(session.state().clone()).await.unwrap();
}

async fn seat_of(app: &Router, token: &str, name: &str) -> Value {
    let (status, list) = call(app, Method::GET, ACCOUNTS, Some(token), None).await;
    assert_eq!(status, StatusCode::OK);
    list.as_array().unwrap().iter().find(|account| account["account_id"] == name).unwrap()["seat"].clone()
}

async fn preview_error(app: &Router, token: &str, request: Value) -> (StatusCode, Value) {
    let (status, body) = post(app, "/api/v1/admin/accounts-preview", token, request).await;
    (status, body["error"].clone())
}

fn account_with(action_name: &str, id: &str, revision: i64, seat: Option<&str>) -> Value {
    let mut request = action(action_name, id, revision);
    if let Some(seat) = seat { request["seat"] = json!(seat); }
    request
}

#[tokio::test]
async fn seat_viewer_seat_is_refused_an_editor_grant_a_writing_profile_and_the_administrator_role() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "d3".repeat(32);
    seat_admin(&store, &token, "S1").await;

    change(&app, &token, account_with("create", "vera", 0, Some("viewer"))).await;
    assert_eq!(seat_of(&app, &token, "vera").await, "viewer");
    assert_eq!(seat_of(&app, &token, "operator").await, "editor", "an account made before seats existed is an editor");

    // The built-in Editor profile.
    let mut grant = action("grant", "vera", 1);
    grant["project_id"] = json!("S1");
    grant["profile"] = json!("Editor");
    assert_eq!(preview_error(&app, &token, grant.clone()).await, (StatusCode::UNPROCESSABLE_ENTITY, json!("viewer_seat")));
    // The Commit enforces it too, whatever the Preview said.
    let actor = store.account(token_digest(&token).unwrap()).await.unwrap().needing(crate::authz::Need::Administrator);
    let forced = sam_commands::lan::PreviewCommit { request: serde_json::from_value(grant.clone()).unwrap(), preview_sha256: "0".repeat(64) };
    assert!(matches!(store.commit_account(&actor, &forced).await, Err(Failure::ViewerSeat(_))));
    // A custom profile with a write privilege.
    let profile = |action_name: &str, revision: i64, privileges: &[&str]| json!({"action": action_name, "profile_name": "Layout sharer", "expected_revision": revision, "privileges": privileges});
    let (status, preview) = post(&app, "/api/v1/admin/profiles-preview", &token, profile("create", 0, &["view", "edit_layouts"])).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(post(&app, "/api/v1/admin/profiles", &token, approval(&preview)).await.0, StatusCode::OK);
    grant["profile"] = json!("Layout sharer");
    assert_eq!(preview_error(&app, &token, grant.clone()).await.1, json!("viewer_seat"));
    // The administrator role.
    assert_eq!(preview_error(&app, &token, action("make-admin", "vera", 1)).await.1, json!("viewer_seat"));
    assert_eq!(post(&app, "/api/v1/admin/accounts-preview", &token, action("make-admin", "vera", 1)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // A read-only profile is fine, and editing that profile to write is refused while the viewer holds it.
    let (status, preview) = post(&app, "/api/v1/admin/profiles-preview", &token,
        json!({"action": "create", "profile_name": "Read only plus", "expected_revision": 0, "privileges": ["view", "see_costs"]})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(post(&app, "/api/v1/admin/profiles", &token, approval(&preview)).await.0, StatusCode::OK);
    grant["profile"] = json!("Read only plus");
    change(&app, &token, grant).await;
    let (status, edit) = post(&app, "/api/v1/admin/profiles-preview", &token,
        json!({"action": "edit", "profile_name": "Read only plus", "expected_revision": 1, "privileges": ["view", "edit_costs"]})).await;
    assert_eq!((status, edit["error"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("viewer_seat")));
    // Moving to an editor seat lifts every one of these; moving back needs the write rights gone first.
    change(&app, &token, account_with("set-seat", "vera", 2, Some("editor"))).await;
    let mut change_role = action("change-role", "vera", 3);
    change_role["project_id"] = json!("S1");
    change_role["role"] = json!("editor");
    change(&app, &token, change_role).await;
    assert_eq!(preview_error(&app, &token, account_with("set-seat", "vera", 4, Some("viewer"))).await.1, json!("viewer_seat"));
    let mut back = action("change-role", "vera", 4);
    back["project_id"] = json!("S1");
    back["role"] = json!("viewer");
    change(&app, &token, back).await;
    change(&app, &token, account_with("set-seat", "vera", 5, Some("viewer"))).await;
    assert_eq!(seat_of(&app, &token, "vera").await, "viewer");
    // An administrator cannot be moved to a viewer seat.
    assert_eq!(preview_error(&app, &token, account_with("set-seat", "operator", 1, Some("viewer"))).await.1, json!("viewer_seat"));
    lab.finish().await;
}

#[tokio::test]
async fn seat_editor_limit_refuses_the_next_editor_and_allows_a_viewer() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "e3".repeat(32);
    seat_admin(&store, &token, "S2").await;
    // One editor is allowed and the administrator account already is one.
    crate::seats::TEST_SEATS.scope((Some(1), Vec::new()), async {
        assert_eq!(preview_error(&app, &token, account_with("create", "ann", 0, None)).await, (StatusCode::CONFLICT, json!("seat_limit")));
        assert_eq!(preview_error(&app, &token, account_with("create", "ann", 0, Some("editor"))).await.1, json!("seat_limit"));
        change(&app, &token, account_with("create", "vera", 0, Some("viewer"))).await;
        assert_eq!(preview_error(&app, &token, account_with("set-seat", "vera", 1, Some("editor"))).await.1, json!("seat_limit"));
        let (status, seats) = call(&app, Method::GET, "/api/v1/admin/seats", Some(&token), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!((seats["editors_used"].clone(), seats["editor_limit"].clone(), seats["editors_free"].clone(), seats["viewers"].clone()), (json!(1), json!(1), json!(0), json!(1)));
        // The Commit enforces it too.
        let actor = store.account(token_digest(&token).unwrap()).await.unwrap().needing(crate::authz::Need::Administrator);
        let forced = sam_commands::lan::PreviewCommit { request: serde_json::from_value(account_with("set-seat", "vera", 1, Some("editor"))).unwrap(), preview_sha256: "0".repeat(64) };
        assert!(matches!(store.commit_account(&actor, &forced).await, Err(Failure::SeatLimit(_))));
    }).await;
    // Lowering the limit below the count removes nobody and only stops new editors.
    crate::seats::TEST_SEATS.scope((Some(0), Vec::new()), async {
        let (status, list) = call(&app, Method::GET, ACCOUNTS, Some(&token), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(list.as_array().unwrap().len(), 2);
        assert_eq!(call(&app, Method::GET, "/api/v1/projects", Some(&token), None).await.0, StatusCode::OK);
        assert_eq!(preview_error(&app, &token, account_with("create", "bob", 0, None)).await.1, json!("seat_limit"));
    }).await;
    // No setting, no limit.
    crate::seats::TEST_SEATS.scope((None, Vec::new()), async {
        change(&app, &token, account_with("create", "bob", 0, None)).await;
        assert_eq!(seat_of(&app, &token, "bob").await, "editor");
    }).await;
    // A disabled editor does not count; enabling it is refused when the limit is full.
    crate::seats::TEST_SEATS.scope((Some(1), Vec::new()), async {
        change(&app, &token, account_with("disable", "bob", 1, None)).await;
        assert_eq!(preview_error(&app, &token, account_with("enable", "bob", 2, None)).await.1, json!("seat_limit"));
    }).await;
    lab.finish().await;
}

#[tokio::test]
async fn seat_exempt_accounts_are_not_counted() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "f3".repeat(32);
    seat_admin(&store, &token, "S3").await;
    // The administrator is exempt (the name is compared ignoring case), so one editor fits under a limit of one.
    crate::seats::TEST_SEATS.scope((Some(1), vec!["operator".to_string()]), async {
        change(&app, &token, account_with("create", "ann", 0, None)).await;
        assert_eq!(preview_error(&app, &token, account_with("create", "bob", 0, None)).await.1, json!("seat_limit"));
        change(&app, &token, account_with("create", "svc", 0, Some("viewer"))).await;
        let (_, seats) = call(&app, Method::GET, "/api/v1/admin/seats", Some(&token), None).await;
        assert_eq!((seats["editors_used"].clone(), seats["exempt"].clone()), (json!(1), json!(["operator"])));
    }).await;
    crate::seats::TEST_SEATS.scope((Some(1), vec!["operator".to_string(), "svc".to_string()]), async {
        // An exempt account can be made an editor although the limit is full.
        change(&app, &token, account_with("set-seat", "svc", 1, Some("editor"))).await;
        assert_eq!(seat_of(&app, &token, "svc").await, "editor");
    }).await;
    lab.finish().await;
}

async fn login_from(app: &Router, peer: &str, forwarded: Option<&str>, username: &str, password: &str) -> StatusCode {
    let mut request = Request::builder().method(Method::POST).uri("/api/v1/session/login").header(header::CONTENT_TYPE, "application/json");
    if let Some(forwarded) = forwarded { request = request.header("x-forwarded-for", forwarded); }
    let mut request = request.body(Body::from(serde_json::to_vec(&json!({"username": username, "password": password})).unwrap())).unwrap();
    request.extensions_mut().insert(axum::extract::ConnectInfo(peer.parse::<std::net::SocketAddr>().unwrap()));
    app.clone().oneshot(request).await.unwrap().status()
}

#[tokio::test]
async fn sign_in_limit_per_address_ignores_forwarded_for_from_a_peer_that_is_not_this_computer() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "a4".repeat(32);
    bootstrap(&store, "operator", &token, true).await;
    let preview = preview_password(&app, &token, action("set-password", "operator", 1), OPERATOR_SECRET).await;
    assert_eq!(post(&app, ACCOUNTS, &token, approval(&preview)).await.0, StatusCode::OK);
    // Ten wrong passwords from one address, each under a different name (the per-name pacing is separate) and each with a
    // different made-up forwarded address that must not matter.
    for attempt in 0..ADDRESS_FAILURES {
        let forwarded = format!("198.51.100.{attempt}");
        assert_eq!(login_from(&app, "203.0.113.9:50000", Some(&forwarded), &format!("nobody{attempt}"), RESET_SECRET).await, StatusCode::UNAUTHORIZED);
    }
    // The address is now refused, even with the right password and a fresh made-up forwarded address.
    assert_eq!(login_from(&app, "203.0.113.9:50001", Some("198.51.100.99"), "operator", OPERATOR_SECRET).await, StatusCode::TOO_MANY_REQUESTS);
    // A different address is not affected. An IPv6 address stands for its whole /64.
    assert_eq!(login_from(&app, "203.0.113.10:50000", None, "operator", OPERATOR_SECRET).await, StatusCode::OK);
    for attempt in 0..ADDRESS_FAILURES {
        let peer = format!("[2001:db8:1:2::{}]:50000", attempt + 1);
        assert_eq!(login_from(&app, &peer, None, &format!("nobody6{attempt}"), RESET_SECRET).await, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(login_from(&app, "[2001:db8:1:2:ffff::7]:50000", None, "operator", OPERATOR_SECRET).await, StatusCode::TOO_MANY_REQUESTS);
    // The per-name pacing of the account that signed in a moment ago is one second; wait it out.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(login_from(&app, "[2001:db8:1:3::7]:50000", None, "operator", OPERATOR_SECRET).await, StatusCode::OK);
    lab.finish().await;
}

#[tokio::test]
async fn sign_in_limit_per_address_uses_the_forwarded_address_from_a_trusted_proxy_on_this_computer() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "b4".repeat(32);
    bootstrap(&store, "operator", &token, true).await;
    let preview = preview_password(&app, &token, action("set-password", "operator", 1), OPERATOR_SECRET).await;
    assert_eq!(post(&app, ACCOUNTS, &token, approval(&preview)).await.0, StatusCode::OK);
    crate::client_address::TEST_TRUSTED_PROXY.scope(true, async {
        // The proxy (loopback) reports the client; the left-most entries are the client's own claims and do not count.
        for attempt in 0..ADDRESS_FAILURES {
            let forwarded = format!("10.0.0.{attempt}, 198.51.100.20");
            assert_eq!(login_from(&app, "127.0.0.1:41000", Some(&forwarded), &format!("nobody{attempt}"), RESET_SECRET).await, StatusCode::UNAUTHORIZED);
        }
        assert_eq!(login_from(&app, "127.0.0.1:41001", Some("10.0.0.77, 198.51.100.20"), "operator", OPERATOR_SECRET).await, StatusCode::TOO_MANY_REQUESTS);
        // Other clients behind the same proxy are not affected.
        assert_eq!(login_from(&app, "127.0.0.1:41002", Some("198.51.100.21"), "operator", OPERATOR_SECRET).await, StatusCode::OK);
    }).await;
    lab.finish().await;
}

#[test]
fn seat_address_throttle_counts_failures_in_a_window_and_forgets_them() {
    let mut throttle = AddressThrottle::default();
    let (address, other): (IpAddr, IpAddr) = ("203.0.113.9".parse().unwrap(), "203.0.113.10".parse().unwrap());
    let start = Instant::now();
    for attempt in 1..=ADDRESS_FAILURES {
        assert!(!throttle.blocked(address, start));
        assert_eq!(throttle.failed(address, start), attempt == ADDRESS_FAILURES);
    }
    assert!(throttle.blocked(address, start));
    assert!(!throttle.blocked(other, start));
    assert!(throttle.blocked(address, start + ADDRESS_WINDOW - Duration::from_secs(1)));
    assert!(!throttle.blocked(address, start + ADDRESS_WINDOW), "the window has ended");
    // An IPv6 address stands for its /64.
    let (one, same, different): (IpAddr, IpAddr, IpAddr) = ("2001:db8:1:2::1".parse().unwrap(), "2001:db8:1:2:aaaa::9".parse().unwrap(), "2001:db8:1:3::1".parse().unwrap());
    for _ in 0..ADDRESS_FAILURES { throttle.failed(one, start); }
    assert!(throttle.blocked(same, start) && !throttle.blocked(different, start));
}

#[test]
fn seat_a_flood_of_names_cannot_block_a_real_user() {
    let state = State::default();
    for index in 0..3000 {
        state.throttle_verification(&format!("flood{index}")).unwrap_or_else(|_| panic!("name {index} was refused"));
    }
    assert!(state.next_attempt.lock().unwrap().len() <= MAX_TRACKED_NAMES);
    state.throttle_verification("a real user").expect("a real user is not refused because of other names");
    // The same name twice in a row is still paced.
    assert!(matches!(state.throttle_verification("a real user"), Err(Failure::PasswordBusy)));
}

/// The account's role on a project as an administrator reads it: the profile, and whether it is the whole team's.
async fn role_on(app: &Router, token: &str, name: &str, project: &str) -> Option<(String, bool)> {
    let (_, list) = call(app, Method::GET, ACCOUNTS, Some(token), None).await;
    let account = list.as_array().unwrap().iter().find(|account| account["account_id"] == name).unwrap().clone();
    account["grants"].as_array().unwrap().iter().find(|grant| grant["project_id"] == project)
.map(|grant| (grant["profile"].as_str().unwrap().to_string(), grant["team"] == true))
}

/// The whole team's role, and one that was given on purpose.
fn team(profile: &str) -> Option<(String, bool)> { Some((profile.to_string(), true)) }
fn given(profile: &str) -> Option<(String, bool)> { Some((profile.to_string(), false)) }

fn role(action_name: &str, id: &str, revision: i64, project: &str, role: Option<&str>) -> Value {
    let mut request = action(action_name, id, revision);
    request["project_id"] = json!(project);
    if let Some(role) = role { request["role"] = json!(role); }
    request
}

#[tokio::test]
async fn team_access_opens_every_project_by_seat_and_turning_it_off_takes_it_back() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "e4".repeat(32);
    let seed = |project: &'static str| {
        let store = store.clone();
        async move {
            let session = sam_commands::Session::new(sam_commands::new_document(project, "Team contract", "2027-01-04 08:00").unwrap()).unwrap();
            store.seed(session.state().clone()).await.unwrap();
        }
    };
    seat_admin(&store, &token, "T1").await;
    change(&app, &token, account_with("create", "ann", 0, None)).await;
    assert_eq!(role_on(&app, &token, "ann", "T1").await, None, "off: a new account has no role");
    let exempt = (None, vec!["svc".to_string()]);
    crate::seats::TEST_SEATS.scope(exempt.clone(), crate::team_access::TEST_ON.scope(true, async {
        // The server starts with the setting on: the project and accounts that were there already.
        assert!(crate::team_access::apply(&store).await.unwrap());
        assert_eq!(role_on(&app, &token, "ann", "T1").await, team("Editor"));
        // A person who joins, and a project that is made, later.
        change(&app, &token, account_with("create", "vera", 0, Some("viewer"))).await;
        change(&app, &token, account_with("create", "svc", 0, None)).await;
        seed("T2").await;
        for project in ["T1", "T2"] {
            assert_eq!(role_on(&app, &token, "vera", project).await, team("Viewer"));
            assert_eq!(role_on(&app, &token, "ann", project).await, team("Editor"));
            assert_eq!(role_on(&app, &token, "svc", project).await, None, "a service account is not on the team");
        }
        // The seat decides, both ways, and the team's own role never blocks the change.
        change(&app, &token, account_with("set-seat", "ann", 1, Some("viewer"))).await;
        assert_eq!(role_on(&app, &token, "ann", "T1").await, team("Viewer"));
        change(&app, &token, account_with("set-seat", "ann", 2, Some("editor"))).await;
        assert_eq!(role_on(&app, &token, "ann", "T1").await, team("Editor"));
        // The team's role cannot be taken from one person, but another role can be given and then wins.
        let (status, refused) = post(&app, "/api/v1/admin/accounts-preview", &token, role("remove-grant", "ann", 3, "T1", None)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        change(&app, &token, role("change-role", "ann", 3, "T1", Some("viewer"))).await;
        assert_eq!(role_on(&app, &token, "ann", "T1").await, given("Viewer"));
        crate::team_access::apply(&store).await.unwrap();
        assert_eq!(role_on(&app, &token, "ann", "T1").await, given("Viewer"));
        // Taking a given role away brings the team's back.
        change(&app, &token, role("remove-grant", "ann", 4, "T1", None)).await;
        assert_eq!(role_on(&app, &token, "ann", "T1").await, team("Editor"));
        change(&app, &token, role("change-role", "ann", 5, "T2", Some("viewer"))).await;
        // The person really gets in: ann's own list, read with her own token.
        let (_, made) = post(&app, "/api/v1/admin/accounts-preview", &token, action("rotate-token", "ann", 6)).await;
        let (_, made) = post(&app, ACCOUNTS, &token, approval(&made)).await;
        let own = made["token"].as_str().unwrap().to_string();
        let (status, list) = call(&app, Method::GET, "/api/v1/projects", Some(&own), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(list.to_string().contains("T1") && list.to_string().contains("T2"), "{list}");
    })).await;
    // Off again at the next start: only the role that was given on purpose stays.
    crate::seats::TEST_SEATS.scope(exempt, crate::team_access::TEST_ON.scope(false, async {
        assert!(!crate::team_access::apply(&store).await.unwrap());
        assert_eq!(role_on(&app, &token, "ann", "T1").await, None);
        assert_eq!(role_on(&app, &token, "ann", "T2").await, given("Viewer"));
        assert_eq!(role_on(&app, &token, "vera", "T1").await, None);
    })).await;
    lab.finish().await;
}

#[tokio::test]
async fn with_team_access_off_administrators_can_still_open_every_project_and_nobody_else_does() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "f6".repeat(32);
    let seed = |project: &'static str| {
        let store = store.clone();
        async move {
            let session = sam_commands::Session::new(sam_commands::new_document(project, "A student's course work", "2027-01-04 08:00").unwrap()).unwrap();
            store.seed(session.state().clone()).await.unwrap();
        }
    };
    seat_admin(&store, &token, "S1").await;
    crate::team_access::TEST_ON.scope(false, crate::team_access::TEST_ADMINISTRATORS.scope(true, async {
        assert!(crate::team_access::apply(&store).await.unwrap());
        for name in ["teacher", "student"] { change(&app, &token, account_with("create", name, 0, None)).await; }
        assert_eq!(role_on(&app, &token, "teacher", "S1").await, None, "an editor who is no administrator opens nothing by itself");
        change(&app, &token, action("make-admin", "teacher", 1)).await;
        seed("S2").await;
        for project in ["S1", "S2"] {
            assert_eq!(role_on(&app, &token, "teacher", project).await, team("Editor"), "made before or after");
            assert_eq!(role_on(&app, &token, "student", project).await, None, "a student does not see another's work");
        }
        // The teacher's role on one project cannot be taken away alone, in words that name the reason.
        let (status, refused) = post(&app, "/api/v1/admin/accounts-preview", &token, role("remove-grant", "teacher", 2, "S1", None)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert!(refused.to_string().contains("Administrators can open every project"), "{refused}");
        change(&app, &token, action("remove-admin", "teacher", 2)).await;
        assert_eq!(role_on(&app, &token, "teacher", "S2").await, None, "no longer an administrator: no longer every project");
    })).await;
    lab.finish().await;
}

#[tokio::test]
async fn editors_add_projects_only_where_the_setting_says_so_and_change_nothing_else_of_the_company() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let token = "f5".repeat(32);
    seat_admin(&store, &token, "E1").await;
    let mut own = std::collections::BTreeMap::new();
    for (name, seat) in [("ann", "editor"), ("vera", "viewer")] {
        let (_, preview) = post(&app, "/api/v1/admin/accounts-preview", &token, account_with("create", name, 0, Some(seat))).await;
        let (_, made) = post(&app, ACCOUNTS, &token, approval(&preview)).await;
        own.insert(name, made["token"].as_str().unwrap().to_string());
    }
    let request = |id: &str, placement: Value| json!({"id": id, "name": id, "planned_start": "2027-01-04 08:00", "confirmed_start": "2027-01-04 08:00",
        "must_finish_by": null, "placement": placement, "manager": null, "rate_type": 1});
    let folder = json!({"namespace": crate::store::DEFAULT_EPS_NAMESPACE, "node": "Projects"});
    // The setting off, as on every server until now.
    crate::team_access::TEST_ADD.scope(false, async {
        for who in ["ann", "vera"] {
            assert_eq!(post(&app, "/api/v1/new-project-preview", &own[who], request("N0", Value::Null)).await.0, StatusCode::FORBIDDEN);
            assert_eq!(post(&app, "/api/v1/admin/source-import-preview", &own[who], json!({})).await.0, StatusCode::FORBIDDEN);
            assert_eq!(call(&app, Method::GET, "/api/v1/eps", Some(&own[who]), None).await.1, json!([]));
        }
    }).await;
    crate::team_access::TEST_ADD.scope(true, async {
        // An editor sees the tree, puts a project in it, and only that person and the administrators' rules know of it.
        let (_, namespaces) = call(&app, Method::GET, "/api/v1/eps", Some(&own["ann"]), None).await;
        assert_eq!(namespaces, json!([crate::store::DEFAULT_EPS_NAMESPACE]));
        for (id, placement) in [("N1", Value::Null), ("N2", folder.clone())] {
            let (status, preview) = post(&app, "/api/v1/new-project-preview", &own["ann"], request(id, placement.clone())).await;
            assert_eq!(status, StatusCode::OK, "{preview}");
            let (status, saved) = post(&app, "/api/v1/new-project", &own["ann"], json!({"request": request(id, placement), "preview_sha256": preview["preview_sha256"]})).await;
            assert_eq!(status, StatusCode::OK, "{saved}");
            assert_eq!(role_on(&app, &token, "ann", id).await, Some(("Editor".into(), false)));
            assert_eq!(role_on(&app, &token, "vera", id).await, None);
        }
        // The import door is open to the editor (an empty request is a bad request, not a refusal), and shut to the viewer.
        assert_ne!(post(&app, "/api/v1/admin/source-import-preview", &own["ann"], json!({})).await.0, StatusCode::FORBIDDEN);
        assert_eq!(post(&app, "/api/v1/admin/source-import-preview", &own["vera"], json!({})).await.0, StatusCode::FORBIDDEN);
        assert_eq!(post(&app, "/api/v1/new-project-preview", &own["vera"], request("N3", Value::Null)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(&app, Method::GET, "/api/v1/eps", Some(&own["vera"]), None).await.1, json!([]));
        // Nothing else of an administrator's opens: accounts, the tree itself, deleting a project.
        for path in [ACCOUNTS, "/api/v1/admin/seats", "/api/v1/admin/global-security"] {
            assert_eq!(call(&app, Method::GET, path, Some(&own["ann"]), None).await.0, StatusCode::FORBIDDEN, "{path}");
        }
        let actor = store.account(token_digest(&own["ann"]).unwrap()).await.unwrap();
        let tree = store.managed_eps(crate::store::DEFAULT_EPS_NAMESPACE, &actor).await.unwrap();
        assert_eq!(tree.projects, ["N2"], "the tree names only the projects the person can open");
        let change = sam_domain::eps::Change { expected_revision: tree.directory.revision,
            nodes: std::collections::BTreeMap::from([("NEW".to_string(), sam_domain::eps::Node { name: "New".into(), parent_source_id: None })]),
            placements: Default::default(), remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None };
        let edit = sam_commands::lan::EpsRequest { change, new_nodes: vec!["NEW".into()] };
        assert!(matches!(store.preview_managed_eps(crate::store::DEFAULT_EPS_NAMESPACE, &actor, edit).await, Err(Failure::EpsForbidden)));
        assert_eq!(post(&app, "/api/v1/projects/N1/delete-preview", &own["ann"], json!({})).await.0, StatusCode::FORBIDDEN);
    }).await;
    lab.finish().await;
}

#[path = "../live_http_tests.rs"]
mod live_http;
#[path = "../sharing_http_tests.rs"]
mod sharing_http;
#[path = "../bring_http_tests.rs"]
mod bring_http;
#[path = "../standards_http_tests.rs"]
mod standards_http_tests;
#[path = "../outside_http_tests.rs"]
mod outside_http_tests;
#[path = "../pool_http_tests.rs"]
mod pool_http_tests;
#[path = "../updates_http_tests.rs"]
mod updates_http_tests;
#[path = "../organization_http_tests.rs"]
mod organization_http_tests;
#[path = "../company_home_http_tests.rs"]
mod company_home_http_tests;
#[path = "../progress_http_tests.rs"]
mod progress_http_tests;
#[path = "../exercises_http_tests.rs"]
mod exercises_http_tests;
