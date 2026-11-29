//! The EPPM direct-write flag of `compat-db write-preview` / `write-commit`: a plan that names a direct-write table
//! (here a DISCUSSION comment, the P4 route) is refused without the company's agreement, written with it on a database an
//! administrator marked as a test database, and refused with it on a database that is not marked.
use rusqlite::Connection;
use sam_commands::compat_database::{self, Plan, Sqlite};
use sam_domain::admin_preferences::{CompatCoreWrites, TestDatabase};
use sam_storage::connection_settings::Settings;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sam-direct-{name}-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let db = Connection::open(&path).unwrap();
    // The reader's required core tables, the admin tables its inspection reads, and what the P4 comment route touches.
    db.execute_batch(&sam_storage::compat_sqlite::minimal_core_schema_sql()).unwrap();
    db.execute_batch(
        "ALTER TABLE PROJECT ADD COLUMN checkout_flag TEXT;
         CREATE TABLE NEXTKEY(key_name TEXT, key_seq_num INTEGER);
         INSERT INTO NEXTKEY VALUES ('discussion_discussion_id', 1);
         CREATE TABLE USERS(user_id INTEGER, user_name TEXT, prof_id INTEGER, all_rsrc_access_flag TEXT, delete_date TEXT);
         INSERT INTO USERS VALUES (7, 'admin', 1, 'Y', NULL);
         CREATE TABLE PROFILE(prof_id INTEGER, superuser_flag TEXT, delete_date TEXT);
         INSERT INTO PROFILE VALUES (1, 'Y', NULL);
         CREATE TABLE PROFPRIV(prof_id INTEGER, priv_num INTEGER, allow_flag TEXT, delete_date TEXT);
         CREATE TABLE RSRCSEC(user_id INTEGER, rsrc_id INTEGER, delete_date TEXT);
         CREATE TABLE PREFER(prefer_id INTEGER, day_hr_cnt REAL, update_date TEXT);
         CREATE TABLE SETTINGS(namespace TEXT, setting_name TEXT, setting_value TEXT, user_id INTEGER, delete_date TEXT);
         CREATE TABLE USERCOL(user_col_id INTEGER, table_name TEXT, user_col_name TEXT, user_col_label TEXT, delete_date TEXT);
         CREATE TABLE ADMIN_CONFIG(config_name TEXT, config_type TEXT, config_value TEXT, delete_date TEXT);
         CREATE TABLE USEROBS(user_id INTEGER, obs_id INTEGER, prof_id INTEGER, delete_date TEXT);
         CREATE TABLE PROJSHAR(proj_id INTEGER, session_id INTEGER);
         INSERT INTO PROJECT (proj_id, proj_short_name, project_flag, checkout_flag) VALUES (10, 'P10', 'Y', 'N');
         INSERT INTO TASK (proj_id, task_id, wbs_id) VALUES (10, 100, 5);
         CREATE TABLE DISCUSSION(discussion_id INTEGER PRIMARY KEY, task_id INTEGER, user_id INTEGER, discussion_value TEXT,
             discussion_date TEXT, create_date TEXT, create_user TEXT, update_date TEXT, update_user TEXT, delete_date TEXT, delete_session_id INTEGER);",
)
.unwrap();
    path
}

fn comments(path: &PathBuf) -> i64 {
    Connection::open(path).unwrap().query_row("SELECT count(*) FROM DISCUSSION", [], |r| r.get(0)).unwrap()
}

fn plan() -> Plan {
    serde_json::from_value(serde_json::json!({
        "actor": "admin", "stamp": "2026-11-23 06:00:00",
        "changes": [ { "table": "DISCUSSION", "operation": "insert", "key": {},
            "values": { "task_id": "100", "user_id": "7", "discussion_value": "a comment", "discussion_date": "2026-11-23 06:00:00" }, "base": null } ]
    }))
.unwrap()
}

fn marked(provider: &Sqlite<'_>) -> CompatCoreWrites {
    let fingerprint = compat_database::database_fingerprint(provider).unwrap();
    CompatCoreWrites { enabled: true, test_databases: vec![TestDatabase { name: "fixture".into(), fingerprint }] }
}

/// r19: writing into an enterprise database is switched off in this release ( MVP decision) unless SAM_ENABLE_DATABASE_WRITES is 1,
/// the scripted-proof switch; these contract tests are such proofs, so each sets it.
fn enable_database_writes() {
    sam_storage::compat_write::enable_for_scripted_proofs();
}

#[test]
fn a_direct_write_plan_is_refused_without_the_agreement_flag_and_nothing_is_written() {
    enable_database_writes();
    let path = fixture("noflag");
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let core = marked(&provider);
    let error = compat_database::write_preview_gated(&provider, &plan(), &core).unwrap_err();
    assert!(error.contains("--company-agreed-direct-writes") && error.contains("DISCUSSION") && error.contains("Nothing was written"), "{error}");
    let error = compat_database::write_commit_gated(&provider, &plan(), &"0".repeat(64), &core).unwrap_err();
    assert!(error.contains("--company-agreed-direct-writes"), "{error}");
    assert_eq!(comments(&path), 0);
}

#[test]
fn with_the_flag_on_a_marked_test_database_the_comment_is_previewed_and_committed_once() {
    enable_database_writes();
    let path = fixture("marked");
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let core = marked(&provider);
    let reviewed = compat_database::write_preview_direct(&provider, &plan(), &core).unwrap();
    assert_eq!(comments(&path), 0, "a Preview writes nothing");
    compat_database::write_commit_direct(&provider, &plan(), &reviewed.sha256, &core).unwrap();
    assert_eq!(comments(&path), 1);
    assert!(compat_database::write_commit_direct(&provider, &plan(), &reviewed.sha256, &core).is_err(), "a repeat is another Preview");
    assert_eq!(comments(&path), 1);
}

#[test]
fn with_the_flag_on_a_database_that_is_not_marked_nothing_is_written() {
    enable_database_writes();
    let path = fixture("unmarked");
    let provider = Sqlite { path: &path, settings: Settings::default() };
    // Core writes on, but another database marked: this one is not a test database. And the default setting (off).
    let other = CompatCoreWrites { enabled: true, test_databases: vec![TestDatabase { name: "elsewhere".into(), fingerprint: "e".repeat(64) }] };
    for core in [other, CompatCoreWrites::default()] {
        let error = compat_database::write_preview_direct(&provider, &plan(), &core).unwrap_err();
        assert!(error.contains("test database") && error.contains("Nothing was written"), "{error}");
        let error = compat_database::write_commit_direct(&provider, &plan(), &"0".repeat(64), &core).unwrap_err();
        assert!(error.contains("test database"), "{error}");
    }
    assert_eq!(comments(&path), 0);
}

#[test]
fn mark_test_writes_a_new_workspace_that_marks_exactly_this_database_and_never_overwrites() {
    enable_database_writes();
    let path = fixture("markwork");
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let out = std::env::temp_dir().join(format!("sam-marktest-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let fingerprint = compat_database::write_test_workspace(&provider, &out, "PPM_SAMTEST").unwrap();
    assert_eq!(fingerprint, compat_database::database_fingerprint(&provider).unwrap());
    let setting = sam_storage::Workspace::open_read_only(&out).unwrap().admin_preferences().unwrap().settings.compat_core_writes;
    assert!(setting.enabled && setting.allows(&fingerprint) && setting.test_databases.len() == 1 && setting.test_databases[0].name == "PPM_SAMTEST");
    assert!(!setting.allows(&"0".repeat(64)), "only this database is marked");
    // The workspace it wrote opens the direct-write gate for the database it names.
    let reviewed = compat_database::write_preview_direct(&provider, &plan(), &setting).unwrap();
    assert!(!reviewed.sha256.is_empty());
    // A second run does not overwrite; a bad name writes nothing.
    let error = compat_database::write_test_workspace(&provider, &out, "PPM_SAMTEST").unwrap_err();
    assert!(error.contains("already exists"), "{error}");
    let other = std::env::temp_dir().join(format!("sam-marktest-bad-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&other);
    assert!(compat_database::write_test_workspace(&provider, &other, "  ").is_err() && !other.exists());
    assert_eq!(comments(&path), 0);
}
