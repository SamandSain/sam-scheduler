//! H5, the write-safety matrix on the shared PostgreSQL store. For every
//! durable reviewed family with a server Preview/Commit route pair, through the real router (`api::router`) on a
//! disposable schema:
//!   preview-commit-reopen  Preview writes nothing and is repeatable; Commit saves exactly the Preview; a fresh
//!                          GET equals the Preview's and the Commit's state (the project, or the fixture's read).
//!   result-mismatch        Commit with another approval: refused, zero writes.
//!   stale-revision         another writer moves the head after Preview (or the same approved Commit lands first
//!                          and is sent again): Commit refused, zero writes.
//!   lost-permission        after Preview the writer's project profile becomes Viewer, or it leaves the SAM
//!                          administrators, or its account is deleted: Commit refused, zero writes.
//! Zero writes is every table: `backup::table_digests` plus the operational tables a backup leaves out
//! (`backup::EXCLUDED`: job definitions and runs, locks, captured mail, sessions), before and after the refusal.
//! One test per family and case, named write_safety_tests::<family>::<case>; tools/testing_round/h5_write_safety.py
//! maps them to the matrix cells. Needs SAM_TEST_DATABASE_URL (a loopback PostgreSQL); without it the tests return
//! early like the other database tests, unless SAM_H5_REQUIRE_DATABASE is set, when they fail instead (the round sets
//! it so a skipped database cannot pass as a covered cell).
use crate::store::{token_digest, Store};
use axum::{body::{to_bytes, Body}, http::{header, Method, Request, StatusCode}, Router};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU32, Ordering};
use tower::ServiceExt;

// Also seeds the other database tests' resource fixtures (api::tests), through the reviewed stages.
#[allow(dead_code)]
pub(crate) mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
#[allow(dead_code)]
pub(crate) mod write_safety { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/write_safety.rs")); }
use write_safety::{Bindings, Case};

const WRITER: &str = "h5-writer";

/// A disposable schema, dropped at the end of a passing test.
struct Lab { root: Store, config: tokio_postgres::Config, schema: String }

impl Lab {
    async fn new() -> Option<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let Ok(url) = std::env::var("SAM_TEST_DATABASE_URL") else {
            assert!(std::env::var_os("SAM_H5_REQUIRE_DATABASE").is_none(),
                "SAM_H5_REQUIRE_DATABASE is set but SAM_TEST_DATABASE_URL is not: the PostgreSQL cells did not run");
            return None;
        };
        let root = Store::connect(&url).unwrap();
        let schema = format!("h5_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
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

async fn call(app: &Router, method: Method, path: &str, token: &str, body: Option<&Value>) -> (StatusCode, Value) {
    let request = Request::builder().method(method).uri(path)
.header(header::CONTENT_TYPE, "application/json")
.header(header::AUTHORIZATION, format!("Bearer {token}"));
    let body = body.map(|value| Body::from(serde_json::to_vec(value).unwrap())).unwrap_or_else(Body::empty);
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 << 20).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!(String::from_utf8_lossy(&bytes)));
    (status, value)
}

async fn fingerprint(store: &Store) -> Vec<crate::backup::TableDigest> {
    let mut all = crate::backup::table_digests(store).await.unwrap();
    // A backup leaves the operational tables out, but a Commit (a job definition, a lock) may write only there.
    let client = store.pool().get().await.unwrap();
    for table in crate::backup::EXCLUDED {
        let row = client.query_one(&format!(
            "SELECT count(*), coalesce(md5(string_agg(to_jsonb(t)::text, E'\\n' ORDER BY to_jsonb(t)::text)), '') FROM {table} t"
), &[]).await.unwrap();
        let rows: i64 = row.get(0);
        all.push(crate::backup::TableDigest { table: (*table).into(), rows: rows as u64, bytes: 0, sha256: row.get(1) });
    }
    all
}

/// Each project's head and full state, read through the open-project route.
async fn heads(app: &Router, token: &str, ids: &[String]) -> Vec<(i64, Value)> {
    let mut out = Vec::new();
    for id in ids {
        let (status, read) = call(app, Method::GET, &format!("/api/v1/projects/{id}"), token, None).await;
        assert_eq!(status, StatusCode::OK, "open {id}: {read}");
        out.push((read["revision"].as_i64().unwrap_or_else(|| panic!("open {id}: no revision: {read}")), read["state"].clone()));
    }
    out
}

/// The value a fixture read (`revision` or `reopen`: GET path, expected status, pointer) returns.
async fn read_value(app: &Router, token: &str, family: &str, spec: &Value, bindings: &Bindings) -> Value {
    let path = write_safety::bind(&spec["path"], bindings);
    let path = path.as_str().unwrap_or_else(|| panic!("{family}: the read has no path"));
    let (status, read) = call(app, Method::GET, path, token, None).await;
    let expected = spec.get("status").and_then(Value::as_u64).unwrap_or(200);
    assert_eq!(u64::from(status.as_u16()), expected, "{family}: GET {path}: {read}");
    let pointer = spec.get("pointer").and_then(Value::as_str).unwrap_or("");
    read.pointer(pointer).cloned().unwrap_or_else(|| panic!("{family}: GET {path} has nothing at {pointer}: {read}"))
}

async fn run(fixture_text: &str, case: Case) {
    let Some(lab) = Lab::new().await else { return };
    let fx = write_safety::fixture(fixture_text);
    let family = fx.family.clone();
    let section = fx.store("postgresql").clone();
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    // A service token is 64 lowercase hex digits (store::token_digest); anything else is refused before it is digested.
    let token = "a5".repeat(32);
    let digest = token_digest(&token).unwrap();
    store.provision_account(WRITER, digest).await.unwrap();
    if fx.admin {
        store.pool().get().await.unwrap().execute("INSERT INTO sam_admins (account_id) VALUES ($1)", &[&WRITER]).await.unwrap();
    }
    for state in fx.seeded_states() {
        let id = store.seed(state).await.unwrap_or_else(|e| panic!("{family}: seed: {e:?}"));
        store.set_profile(&id, WRITER, &fx.profile).await.unwrap_or_else(|e| panic!("{family}: profile on {id}: {e:?}"));
    }
    let before = heads(&app, &token, &fx.projects).await;
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let mut bindings = Bindings {
        ids: fx.projects.clone(),
        revisions: before.iter().map(|(revision, _)| *revision).collect(),
        repo: Some(repo.display().to_string()),
..Bindings::default()
    };
    if let Some(spec) = &fx.revision {
        let value = read_value(&app, &token, &family, spec, &bindings).await;
        bindings.revision = Some(value.as_i64().unwrap_or_else(|| panic!("{family}: the revision read is not a number: {value}")));
    }
    let request = write_safety::bind(&fx.request, &bindings);
    bindings.request = Some(request);
    let path = |key: &str, bindings: &Bindings| -> String {
        write_safety::bind(&section[key], bindings).as_str().unwrap_or_else(|| panic!("{family}: {key} is not a path")).to_string()
    };
    let body = |key: &str, default: Value, bindings: &Bindings| -> Value {
        write_safety::bind(section.get(key).unwrap_or(&default), bindings)
    };

    // Preview: succeeds, writes nothing, and gives the same approval twice.
    let untouched = fingerprint(&store).await;
    let preview_body = body("preview_body", json!("$REQUEST"), &bindings);
    let (status, preview) = call(&app, Method::POST, &path("preview", &bindings), &token, Some(&preview_body)).await;
    assert_eq!(status, StatusCode::OK, "{family}: Preview refused: {preview}");
    assert!(fingerprint(&store).await == untouched, "{family}: a Preview wrote to the database");
    let sha = write_safety::approval(&section, &preview);
    let (status, again) = call(&app, Method::POST, &path("preview", &bindings), &token, Some(&preview_body)).await;
    assert_eq!(status, StatusCode::OK, "{family}: the second Preview refused: {again}");
    assert!(fingerprint(&store).await == untouched, "{family}: the second Preview wrote to the database");
    if fx.preview_repeatable {
        assert_eq!(write_safety::approval(&section, &again), sha, "{family}: the same Preview gave another approval");
    }
    bindings.preview = Some(preview.clone());

    let commit_default = json!({"request": "$REQUEST", "preview_sha256": "$SHA"});
    let commit = |sha: &str| {
        let bound = Bindings { sha: Some(sha.to_string()), ..bindings.clone() };
        (path("commit", &bound), body("commit_body", commit_default.clone(), &bound))
    };
    let head_numbers = |heads: &[(i64, Value)]| heads.iter().map(|h| h.0).collect::<Vec<_>>();

    match case {
        Case::PreviewCommitReopen => {
            let read_before = match fx.reopen.as_ref().filter(|spec| spec.get("preview").is_none() && spec.get("status").and_then(Value::as_u64).unwrap_or(200) == 200) {
                Some(spec) => Some(read_value(&app, &token, &family, spec, &bindings).await),
                None => None,
            };
            let (route, approved) = commit(&sha);
            let (status, saved) = call(&app, Method::POST, &route, &token, Some(&approved)).await;
            assert!(status.is_success(), "{family}: Commit of the approved Preview refused ({status}): {saved}");
            assert!(fingerprint(&store).await != untouched, "{family}: Commit wrote nothing");
            // A project the Commit retires by design (a converted baseline source) no longer opens.
            for id in &fx.retired_by_commit {
                let (status, read) = call(&app, Method::GET, &format!("/api/v1/projects/{id}"), &token, None).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{family}: {id} still opens after the Commit retired it: {read}");
            }
            let kept: Vec<String> = fx.projects.iter().filter(|id| !fx.retired_by_commit.contains(id)).cloned().collect();
            let kept_before: Vec<(i64, Value)> = fx.projects.iter().zip(&before)
.filter(|(id, _)| !fx.retired_by_commit.contains(id)).map(|(_, head)| head.clone()).collect();
            if !fx.project_unchanged && !kept.is_empty() {
                let after = heads(&app, &token, &kept).await;
                assert_eq!(after[0].0, kept_before[0].0 + 1, "{family}: Commit did not save exactly one new revision");
                for ((revision, _), (old, _)) in after.iter().zip(&kept_before) {
                    assert!(*revision == *old || *revision == old + 1, "{family}: a project moved by more than one revision");
                }
                if let Some(state) = write_safety::at(&section, "state", &preview) {
                    write_safety::assert_same_state(&family, "the Preview's state", state, &after[0].1);
                }
                if let Some(state) = saved.pointer("/state").or_else(|| saved.pointer("/project/state")) {
                    write_safety::assert_same_state(&family, "the Commit's state", state, &after[0].1);
                }
            }
            if let Some(spec) = &fx.reopen {
                let read = read_value(&app, &token, &family, spec, &bindings).await;
                match (spec.get("preview").and_then(Value::as_str), read_before) {
                    (Some(pointer), _) => {
                        let previewed = preview.pointer(pointer).unwrap_or_else(|| panic!("{family}: the Preview has nothing at {pointer}"));
                        write_safety::assert_same_state(&family, "the Preview's value", previewed, &read);
                    }
                    (None, Some(old)) => assert_ne!(read, old, "{family}: the read after Commit shows no change"),
                    (None, None) => {}
                }
            }
        }
        Case::ResultMismatch => {
            let (route, wrong) = commit(&write_safety::wrong_approval(&sha));
            let (status, answer) = call(&app, Method::POST, &route, &token, Some(&wrong)).await;
            assert!(status.is_client_error(), "{family}: Commit with a different approval was not refused ({status}): {answer}");
            assert!(fingerprint(&store).await == untouched, "{family}: Commit with a different approval wrote ({answer})");
            assert_eq!(head_numbers(&heads(&app, &token, &fx.projects).await), head_numbers(&before));
        }
        Case::StaleRevision => {
            if fx.stale == "commit-twice" {
                let (route, approved) = commit(&sha);
                let (status, saved) = call(&app, Method::POST, &route, &token, Some(&approved)).await;
                assert!(status.is_success(), "{family}: the first Commit of the approved Preview refused ({status}): {saved}");
            } else {
                let account = store.account(digest).await.unwrap()
.needing(crate::authz::Need::Project(crate::authz::Privilege::EditActivities));
                let loaded = store.load(&fx.projects[0], &account, crate::store::ProjectAccess::FullRead).await.unwrap().project;
                let moved = write_safety::moved_state(loaded.state, loaded.revision);
                store.save_checked(&fx.projects[0], &account, loaded.revision, moved, true).await
.unwrap_or_else(|e| panic!("{family}: move the head: {e:?}"));
            }
            let moved_fingerprint = fingerprint(&store).await;
            assert!(moved_fingerprint != untouched, "{family}: nothing moved before the stale Commit");
            let (route, approved) = commit(&sha);
            let (status, answer) = call(&app, Method::POST, &route, &token, Some(&approved)).await;
            assert!(status.is_client_error(), "{family}: Commit after a stale revision was not refused ({status}): {answer}");
            assert!(fingerprint(&store).await == moved_fingerprint, "{family}: Commit after a stale revision wrote ({answer})");
        }
        Case::LostPermission => {
            {
                let client = store.pool().get().await.unwrap();
                match fx.lost_permission.as_str() {
                    "admin" => { client.execute("DELETE FROM sam_admins WHERE account_id = $1", &[&WRITER]).await.unwrap(); }
                    // A deleted account is disabled and keeps no credential (migration 068's check), as
                    // accounts/deletion.rs leaves it.
                    "disable" => { client.execute("UPDATE sam_accounts SET disabled = true, deleted_at = statement_timestamp(),
                        token_digest = NULL, password_algorithm = NULL, password_iterations = NULL, password_salt = NULL,
                        password_hash = NULL, revision = revision + 1 WHERE account_id = $1", &[&WRITER]).await.unwrap(); }
                    _ => for id in &fx.projects { store.set_profile(id, WRITER, "Viewer").await.unwrap(); },
                }
            }
            // The whole database is the zero-write check: a deleted account could not read the heads back anyway.
            let demoted = fingerprint(&store).await;
            let (route, approved) = commit(&sha);
            let (status, answer) = call(&app, Method::POST, &route, &token, Some(&approved)).await;
            assert!(status.is_client_error(), "{family}: Commit after the write right was lost was not refused ({status}): {answer}");
            assert!(fingerprint(&store).await == demoted, "{family}: Commit after the write right was lost wrote ({answer})");
        }
    }
    lab.finish().await;
}

/// One test per family and listed case; the families are the fixtures with a `postgresql` section. A case left out
/// of a family's list is reported missing by h5_write_safety.py with the fixture's `not_applicable` reason.
macro_rules! h5_postgresql {
    ($($family:ident => $file:literal [$($case:ident),* $(,)?]),* $(,)?) => { $(
        mod $family {
            const FIXTURE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/write_safety/", $file));
            $( #[tokio::test] async fn $case() { super::run(FIXTURE, super::Case::from_test_name(stringify!($case))).await } )*
        }
)* };
}

h5_postgresql! {
    activity_codes => "activity-codes.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    activity_network => "activity-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    activity_udfs => "activity-udfs.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_accounts => "admin-accounts.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_accounts_password => "admin-accounts-password.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_admin_categories => "admin-admin-categories.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_company_activity_codes => "admin-company-activity-codes.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_company_calendars => "admin-company-calendars.json" [preview_commit_reopen, result_mismatch, lost_permission],
    admin_consent => "admin-consent.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_cpp_templates => "admin-cpp-templates.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_currencies => "admin-currencies.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_funding_dictionary => "admin-funding-dictionary.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_jobs => "admin-jobs.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_layout_scopes => "admin-layout-scopes.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_ldif => "admin-ldif.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_obs_import => "admin-obs-import.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_preferences => "admin-preferences.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    admin_profiles => "admin-profiles.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    baseline_conversion => "baseline-conversion.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    baseline_maintenance => "baseline-maintenance.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    calendars => "calendars.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    codes => "codes.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    controls_network => "controls-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    cost_network => "cost-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    edit_schedule => "edit-schedule.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    enterprise_codes => "enterprise-codes.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    exchange_templates => "exchange-templates.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    finance_network => "finance-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    global_change => "global-change.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    group_conversion => "group-conversion.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    group_options => "group-options.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    group_schedule => "group-schedule.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    layouts => "layouts.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    new_project => "new-project.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    planner_profiles => "planner-profiles.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    project_copy => "project-copy.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    project_delete => "project-delete.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    project_record => "project-record.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    reflection => "reflection.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    reports => "reports.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    resource_availability => "resource-availability.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    resource_distribution => "resource-distribution.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    resource_network => "resource-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    risks => "risks.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    schedule => "schedule.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    summary => "summary.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    thresholds => "thresholds.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    top_down => "top-down.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    udfs => "udfs.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    user_preferences => "user-preferences.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    wbs => "wbs.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
}
