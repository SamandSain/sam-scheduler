//! INTERFACE-034 with ADMINISTRATION-008 ("match the expected result"): the E-Mail SMTP password is encrypted at rest, a plain-text value
//! an earlier build stored is encrypted by the upgrade and by restoring an older backup, and no route returns it. The
//! database tests use isolated disposable schemas under SAM_TEST_DATABASE_URL (loopback only); without it they pass
//! sends mail.
use super::*;
use crate::store::{MIGRATIONS, SCHEMA_VERSION, schema_before_migration, token_digest};
use axum::{Router, body::{Body, to_bytes}, http::{Method, Request, StatusCode, header}};
use sam_domain::mail_settings::{Protocol, Security};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, Ordering};
use tower::ServiceExt;

const KEY: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";
const OTHER_KEY: &str = "f0e1d2c3b4a5968778695a4b3c2d1e0ff0e1d2c3b4a5968778695a4b3c2d1e0f";
const PLAIN: &str = "fixture smtp password one";
const NEWER: &str = "fixture smtp password two";
const MAIL: &str = "/api/v1/me/mail";
const SEALED_MIGRATION: &str = "070-mail-password-sealed.sql";

fn key() -> SecretKey { SecretKey::from_hex(KEY).unwrap() }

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
        let schema = format!("mail_sealed_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        root.pool().get().await.unwrap().batch_execute(&format!("CREATE SCHEMA {schema}")).await.unwrap();
        let mut config: tokio_postgres::Config = url.parse().unwrap();
        config.options(&format!("-c search_path={schema}"));
        Some(Self { root, config, schema })
    }

    fn store(&self, key: Option<SecretKey>) -> Store {
        Store::connect_config(self.config.clone()).unwrap().with_secret_key(key)
    }

    async fn finish(self) {
        self.root.pool().get().await.unwrap().batch_execute(&format!("DROP SCHEMA {} CASCADE", self.schema)).await.unwrap();
    }
}

/// One request through the real router; the body comes back as raw text so it can be searched for the password.
async fn call(app: &Router, method: Method, path: &str, token: &str, body: Option<Value>) -> (StatusCode, String) {
    let request = Request::builder().method(method).uri(path).header(header::CONTENT_TYPE, "application/json")
.header(header::AUTHORIZATION, format!("Bearer {token}"));
    let body = body.map(|value| Body::from(serde_json::to_vec(&value).unwrap())).unwrap_or_else(Body::empty);
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

fn change(revision: i64, port: u32, username: &str, password: Value) -> Value {
    json!({"expected_revision": revision, "settings": {"protocol": "smtp", "sender": "planner@example.invalid",
        "smtp_host": "mail.example.invalid", "port": port, "security": "start_tls", "username": username}, "password": password})
}

fn set(value: &str) -> Value { json!({"action": "set", "value": value}) }

/// The plain-text and sealed columns of one account's row.
async fn stored(store: &Store, account: &str) -> (Option<String>, Option<String>) {
    let row = store.pool().get().await.unwrap()
.query_one("SELECT password, password_sealed FROM sam_mail_settings WHERE account_id = $1", &[&account]).await.unwrap();
    (row.get(0), row.get(1))
}

/// Neither password, nor the stored form, nor the column name appears in what a route returned.
fn assert_hidden(body: &str, sealed: &str) {
    for password in [PLAIN, NEWER] {
        assert!(!body.contains(password), "a route returned an E-Mail password: {body}");
    }
    let cipher = sealed.rsplit(':').next().unwrap();
    assert!(!body.contains(cipher) && !body.contains("password_sealed"), "a route returned the stored form: {body}");
}

#[tokio::test]
async fn a_saved_password_is_sealed_at_rest_and_no_route_returns_it() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store(Some(key()));
    store.migrate().await.unwrap();
    let token = "5e".repeat(32);
    store.provision_account("planner", token_digest(&token).unwrap()).await.unwrap();
    let app = crate::api::router(store.clone());

    let (status, body) = call(&app, Method::POST, MAIL, &token, Some(change(0, 587, "planner", set(PLAIN)))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let saved: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(saved["mail"]["password_set"], true);
    let (plain, sealed) = stored(&store, "planner").await;
    assert_eq!(plain, None, "the plain-text column is never written");
    let sealed = sealed.expect("the password is stored sealed");
    assert!(sealed.starts_with(&format!("v1:{}:", key().id())), "{sealed}");
    assert!(!sealed.contains(PLAIN));
    assert_eq!(key().open(MAIL_PASSWORD, "planner", &sealed).unwrap(), PLAIN);
    assert!(key().open(MAIL_PASSWORD, "someone-else", &sealed).is_err(), "bound to its account");
    assert_hidden(&body, &sealed);

    // Every route the account can read, and the test-message capture, return neither the password nor its stored form.
    let (status, body) = call(&app, Method::GET, MAIL, &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_hidden(&body, &sealed);
    let read: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((read["revision"].as_i64(), read["password_set"].as_bool()), (Some(1), Some(true)));
    let (status, body) = call(&app, Method::POST, "/api/v1/me/mail/test", &token, Some(json!({"to": "x@example.invalid"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_hidden(&body, &sealed);
    let (status, body) = call(&app, Method::GET, "/api/v1/me/mail/test", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_hidden(&body, &sealed);

    // Keep leaves the sealed value exactly as stored.
    let (status, body) = call(&app, Method::POST, MAIL, &token, Some(change(1, 465, "planner", json!({"action": "keep"})))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored(&store, "planner").await.1.as_deref(), Some(sealed.as_str()));

    // A stale save, and a save on a server that has no key, write nothing and do not echo the new password.
    let (status, body) = call(&app, Method::POST, MAIL, &token, Some(change(1, 25, "planner", set(NEWER)))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_hidden(&body, &sealed);
    let keyless = crate::api::router(lab.store(None));
    let (status, body) = call(&keyless, Method::POST, MAIL, &token, Some(change(2, 25, "planner", set(NEWER)))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("SAM_SECRET_KEY_FILE"), "{body}");
    assert_hidden(&body, &sealed);
    let revision: i64 = store.pool().get().await.unwrap()
.query_one("SELECT revision FROM sam_mail_settings WHERE account_id = 'planner'", &[]).await.unwrap().get(0);
    assert_eq!(revision, 2);
    assert_eq!(stored(&store, "planner").await, (None, Some(sealed.clone())));

    // Clearing needs no key.
    let (status, body) = call(&keyless, Method::POST, MAIL, &token, Some(change(2, 25, "", json!({"action": "clear"})))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored(&store, "planner").await, (None, None));

    // A new password is sealed afresh.
    let (status, body) = call(&app, Method::POST, MAIL, &token, Some(change(3, 25, "planner", set(NEWER)))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let replaced = stored(&store, "planner").await.1.unwrap();
    assert_eq!(key().open(MAIL_PASSWORD, "planner", &replaced).unwrap(), NEWER);
    assert_hidden(&body, &replaced);
    lab.finish().await;
}

#[tokio::test]
async fn the_upgrade_encrypts_a_plain_text_password_and_without_the_key_changes_nothing() {
    let Some(lab) = Lab::new().await else { return };
    let before = schema_before_migration(SEALED_MIGRATION);
    let keyless = lab.store(None);
    let token = "6e".repeat(32);
    {
        // The database as the build before encryption at rest left it: every earlier migration, the password in plain text.
        let mut client = keyless.pool().get().await.unwrap();
        let tx = client.transaction().await.unwrap();
        tx.batch_execute("CREATE TABLE sam_schema_version (only_row boolean PRIMARY KEY CHECK (only_row), version integer NOT NULL)").await.unwrap();
        for (_, migration) in &MIGRATIONS[..before as usize] {
            tx.batch_execute(migration).await.unwrap();
        }
        tx.execute("INSERT INTO sam_schema_version (only_row, version) VALUES (true, $1)", &[&before]).await.unwrap();
        let digest = token_digest(&token).unwrap();
        tx.execute("INSERT INTO sam_accounts (account_id, token_digest) VALUES ('planner', $1)", &[&digest.as_slice()]).await.unwrap();
        let settings = Settings { protocol: Protocol::Smtp, sender: "planner@example.invalid".into(), smtp_host: "mail.example.invalid".into(),
            port: 587, security: Security::StartTls, username: "planner".into() };
        let payload = serde_json::to_value(&settings).unwrap();
        let sha = sam_domain::sha256(&serde_json::to_vec(&settings).unwrap());
        tx.execute("INSERT INTO sam_mail_settings (account_id, revision, payload, sha256, password) VALUES ('planner', 1, $1, $2, $3)",
            &[&payload, &sha, &PLAIN]).await.unwrap();
        tx.commit().await.unwrap();
    }

    // Without the key the upgrade refuses and nothing changes: not the schema version, not the column, not the row.
    let refused = keyless.migrate().await.unwrap_err().to_string();
    assert!(refused.contains("SAM_SECRET_KEY_FILE") && !refused.contains(PLAIN), "{refused}");
    {
        let client = keyless.pool().get().await.unwrap();
        let version: i32 = client.query_one("SELECT version FROM sam_schema_version", &[]).await.unwrap().get(0);
        assert_eq!(version, before);
        let column: bool = client.query_one(
            "SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_schema = current_schema()
             AND table_name = 'sam_mail_settings' AND column_name = 'password_sealed')", &[]).await.unwrap().get(0);
        assert!(!column);
        let left: Option<String> = client.query_one("SELECT password FROM sam_mail_settings WHERE account_id = 'planner'", &[]).await.unwrap().get(0);
        assert_eq!(left.as_deref(), Some(PLAIN));
    }

    // With the key the same upgrade encrypts it in the migration's own transaction.
    let store = lab.store(Some(key()));
    assert_eq!(store.migrate().await.unwrap(), 1);
    let version: i32 = store.pool().get().await.unwrap().query_one("SELECT version FROM sam_schema_version", &[]).await.unwrap().get(0);
    assert_eq!(version, SCHEMA_VERSION);
    let (plain, sealed) = stored(&store, "planner").await;
    assert_eq!(plain, None);
    let sealed = sealed.unwrap();
    assert!(sealed.starts_with(&format!("v1:{}:", key().id())) && !sealed.contains(PLAIN));
    assert_eq!(key().open(MAIL_PASSWORD, "planner", &sealed).unwrap(), PLAIN);

    // The settings, their revision and digest are untouched, and a read says only that a password is stored.
    let app = crate::api::router(store.clone());
    let (status, body) = call(&app, Method::GET, MAIL, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_hidden(&body, &sealed);
    let read: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((read["revision"].as_i64(), read["password_set"].as_bool()), (Some(1), Some(true)));

    // Nothing is left to encrypt, and the server starts with nothing to report.
    assert_eq!(store.migrate().await.unwrap(), 0);
    assert_eq!(check_stored_passwords(&store).await.unwrap(), None);
    // A server without the key, or with another key, starts and reports that the stored password cannot be opened there.
    let note = check_stored_passwords(&lab.store(None)).await.unwrap().unwrap();
    assert!(note.contains("no secret key") && !note.contains(PLAIN), "{note}");
    let other = SecretKey::from_hex(OTHER_KEY).unwrap();
    let other_id = other.id().to_string();
    let note = check_stored_passwords(&lab.store(Some(other))).await.unwrap().unwrap();
    assert!(note.contains(&other_id), "{note}");

    // A plain-text value written around SAM stops the server from starting, and a read refuses rather than reporting it.
    store.pool().get().await.unwrap().execute(
        "UPDATE sam_mail_settings SET password = $1, password_sealed = NULL WHERE account_id = 'planner'", &[&PLAIN]).await.unwrap();
    assert!(check_stored_passwords(&store).await.unwrap_err().to_string().contains("not encrypted"));
    let (status, body) = call(&app, Method::GET, MAIL, &token, None).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!body.contains(PLAIN), "{body}");
    lab.finish().await;
}

#[tokio::test]
async fn a_backup_from_before_encryption_restores_and_its_password_is_encrypted() {
    let Some(source) = Lab::new().await else { return };
    let store = source.store(Some(key()));
    store.migrate().await.unwrap();
    let token = "7e".repeat(32);
    store.provision_account("planner", token_digest(&token).unwrap()).await.unwrap();
    let app = crate::api::router(store.clone());
    let (status, body) = call(&app, Method::POST, MAIL, &token, Some(change(0, 587, "planner", set(PLAIN)))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sealed = stored(&store, "planner").await.1.unwrap();
    let run: i64 = store.pool().get().await.unwrap().query_one(
        "INSERT INTO sam_job_runs (job_id, attempt, trigger, state) VALUES ('mail-backup', 1, 'run-now', 'running') RETURNING run_id",
        &[]).await.unwrap().get(0);
    let root = std::env::temp_dir().join(format!("sam-{}", source.schema));
    std::fs::create_dir(&root).unwrap();
    let path = root.join(crate::backup::write_backup(&store, &root, run).await.unwrap());

    // A backup taken now holds only the sealed form, and restores as it is under the same key.
    let current = std::fs::read_to_string(path.join("sam_mail_settings.jsonl")).unwrap();
    assert!(current.contains(&sealed) && !current.contains(PLAIN));
    let same = Lab::new().await.unwrap();
    let same_store = same.store(Some(key()));
    assert_eq!(crate::backup::restore(&same_store, &path).await.unwrap(), crate::backup::table_digests(&store).await.unwrap());
    assert_eq!(stored(&same_store, "planner").await, (None, Some(sealed.clone())));
    same.finish().await;

    // Rewrite it as the build before encryption at rest wrote it: the password in plain text and no sealed column, in
    // PostgreSQL's own JSON text (from the backup's UTC lines) so the restore's digest check holds.
    let mut legacy_rows = Vec::new();
    {
        let client = store.pool().get().await.unwrap();
        for line in current.lines() {
            legacy_rows.push(client.query_one(
                "SELECT jsonb_set($1::text::jsonb - 'password_sealed', '{password}', to_jsonb($2::text))::text",
                &[&line, &PLAIN]).await.unwrap().get::<_, String>(0));
        }
    }
    let contents = format!("{}\n", legacy_rows.join("\n"));
    let manifest_path = path.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    manifest["schema_version"] = json!(schema_before_migration(SEALED_MIGRATION));
    // The pre-070 schema predates LDAP, timesheet approvals, shared records, account seats and sharing.
    for table in [
        "sam_ldap_settings", "sam_ldap_accounts", "sam_timesheet_approvals",
        "sam_shared_records", "sam_shared_record_log", "sam_account_seats",
        "sam_guests", "sam_project_sharing", "sam_project_shares", "sam_exercises", "sam_exercise_copies", "sam_progress_links", "sam_updates", "sam_owner_links", "sam_table_links", "sam_exercise_ways", "sam_exercise_members", "sam_group_copies", "sam_class_links", "sam_class_rules", "sam_projects_apart", "sam_sheet_columns",
    ] {
        std::fs::remove_file(path.join(format!("{table}.jsonl"))).unwrap();
        manifest["tables"].as_array_mut().unwrap().retain(|entry| entry["table"] != table);
    }
    let entry = manifest["tables"].as_array_mut().unwrap().iter_mut().find(|table| table["table"] == "sam_mail_settings").unwrap();
    entry["rows"] = json!(legacy_rows.len());
    entry["bytes"] = json!(contents.len());
    entry["sha256"] = json!(sam_domain::sha256(contents.as_bytes()));
    std::fs::write(path.join("sam_mail_settings.jsonl"), &contents).unwrap();
    std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    crate::backup::verify_backup(&path).unwrap();

    // Without the key the older backup is refused and the new database keeps no restored rows.
    let keyless = Lab::new().await.unwrap();
    let keyless_store = keyless.store(None);
    let refused = crate::backup::restore(&keyless_store, &path).await.unwrap_err().to_string();
    assert!(refused.contains("SAM_SECRET_KEY_FILE") && !refused.contains(PLAIN), "{refused}");
    let accounts: i64 = keyless_store.pool().get().await.unwrap().query_one("SELECT count(*) FROM sam_accounts", &[]).await.unwrap().get(0);
    assert_eq!(accounts, 0);
    keyless.finish().await;

    // With the key it restores, checks the rows as the backup holds them, then encrypts the password.
    let restored = Lab::new().await.unwrap();
    let restored_store = restored.store(Some(key()));
    crate::backup::restore(&restored_store, &path).await.unwrap();
    let (plain, resealed) = stored(&restored_store, "planner").await;
    assert_eq!(plain, None);
    let resealed = resealed.unwrap();
    assert_ne!(resealed, sealed, "sealed afresh under a new nonce");
    assert_eq!(key().open(MAIL_PASSWORD, "planner", &resealed).unwrap(), PLAIN);
    let (status, body) = call(&crate::api::router(restored_store.clone()), Method::GET, MAIL, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_hidden(&body, &resealed);
    assert_eq!(check_stored_passwords(&restored_store).await.unwrap(), None);
    restored.finish().await;

    std::fs::remove_dir_all(root).unwrap();
    source.finish().await;
}

/// information): the reviewed deletion names and removes the account's E-Mail settings, its sealed SMTP password, its
/// captured test messages, its User Preferences and its account information; a change between the Preview and the
/// Commit makes the Commit a mismatch that writes nothing. Not run yet.
#[tokio::test]
async fn deleting_an_account_removes_its_mail_settings_password_messages_preferences_and_account_information() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store(Some(key()));
    store.migrate().await.unwrap();
    let (admin, planner) = ("6a".repeat(32), "6b".repeat(32));
    store.provision_account("operator", token_digest(&admin).unwrap()).await.unwrap();
    store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ('operator')", &[]).await.unwrap();
    store.provision_account("planner", token_digest(&planner).unwrap()).await.unwrap();
    let app = crate::api::router(store.clone());
    let (status, body) = call(&app, Method::POST, MAIL, &planner, Some(change(0, 587, "planner", set(PLAIN)))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(&app, Method::POST, "/api/v1/me/mail/test", &planner, Some(json!({"to": "x@example.invalid"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sealed = stored(&store, "planner").await.1.expect("the password is stored sealed");
    store.pool().get().await.unwrap().batch_execute(&format!(
        "INSERT INTO sam_account_info (account_id, display_name, email) VALUES ('planner', 'Pat Planner', 'pat@example.invalid');
         INSERT INTO sam_user_preferences (account_id, revision, payload, sha256) VALUES ('planner', 1, '{{}}', '{}');",
        "0".repeat(64))).await.unwrap();
    let rows = |table: &'static str| {
        let store = store.clone();
        async move {
            store.pool().get().await.unwrap()
.query_one(&format!("SELECT count(*) FROM {table} WHERE account_id = 'planner'"), &[]).await.unwrap().get::<_, i64>(0)
        }
    };
    let preview_of = |revision: i64| {
        let app = app.clone();
        let admin = admin.clone();
        async move {
            let request = json!({"action": "delete", "account_id": "planner", "expected_revision": revision});
            let (status, body) = call(&app, Method::POST, "/api/v1/admin/accounts-preview", &admin, Some(request)).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            (serde_json::from_str::<Value>(&body).unwrap(), body)
        }
    };
    let revision: i64 = store.pool().get().await.unwrap()
.query_one("SELECT revision FROM sam_accounts WHERE account_id = 'planner'", &[]).await.unwrap().get(0);
    let (preview, body) = preview_of(revision).await;
    assert_eq!(preview["removed_access"]["mail_settings"], true);
    assert_eq!(preview["removed_access"]["mail_password"], true);
    assert_eq!(preview["removed_access"]["captured_messages"], 1);
    assert_eq!(preview["removed_access"]["user_preferences"], true);
    assert_eq!(preview["removed_access"]["account_info"], true);
    let effects: Vec<&str> = preview["effects"].as_array().unwrap().iter().map(|e| e.as_str().unwrap()).collect();
    assert!(effects.iter().any(|e| e.contains("E-Mail settings and its stored SMTP password")), "{effects:?}");
    assert!(effects.iter().any(|e| e.contains("User Preferences")) && effects.iter().any(|e| e.contains("display name")), "{effects:?}");
    assert_hidden(&body, &sealed);
    let approval = json!({"request": preview["request"], "preview_sha256": preview["preview_sha256"]});

    // Another captured message after the Preview: the Commit no longer matches and nothing is written.
    let (status, body) = call(&app, Method::POST, "/api/v1/me/mail/test", &planner, Some(json!({"to": "y@example.invalid"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = call(&app, Method::POST, "/api/v1/admin/accounts", &admin, Some(approval)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!((rows("sam_mail_settings").await, rows("sam_mail_capture").await), (1, 2));
    assert_eq!((rows("sam_user_preferences").await, rows("sam_account_info").await), (1, 1));
    assert_eq!(stored(&store, "planner").await.1.as_deref(), Some(sealed.as_str()));

    // A fresh Preview names both messages; its Commit removes the settings, the password and the capture.
    let (preview, _) = preview_of(revision).await;
    assert_eq!(preview["removed_access"]["captured_messages"], 2);
    let approval = json!({"request": preview["request"], "preview_sha256": preview["preview_sha256"]});
    let (status, body) = call(&app, Method::POST, "/api/v1/admin/accounts", &admin, Some(approval)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!((rows("sam_mail_settings").await, rows("sam_mail_capture").await), (0, 0));
    assert_eq!((rows("sam_user_preferences").await, rows("sam_account_info").await), (0, 0));
    let deleted: bool = store.pool().get().await.unwrap()
.query_one("SELECT deleted_at IS NOT NULL FROM sam_accounts WHERE account_id = 'planner'", &[]).await.unwrap().get(0);
    assert!(deleted, "the account row stays for history");
    lab.finish().await;
}
