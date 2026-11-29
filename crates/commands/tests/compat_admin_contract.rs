//! D3, D4 and D6 contract tests against a small standard-shaped SQLite fixture.
use rusqlite::Connection;
use sam_commands::compat_security::{Action, identity};
use sam_commands::compat_settings::{Effect, project};
use sam_commands::compat_database::{Sqlite, admin_tables};
use sam_storage::{connection_settings::Settings, compat_admin::{D3_TABLES, D4_TABLES, TableSet, refuse_internal_write}};
use std::path::Path;
use std::path::PathBuf;

/// Read through the merged SQLite provider, as the SQL Server and the database providers are read.
fn read_sqlite(path: &Path, wanted: &[&str]) -> Result<TableSet, String> {
    admin_tables(&Sqlite { path, settings: Settings::default() }, wanted)
}

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-compat-admin-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("compat.db");
    let _ = std::fs::remove_file(&path);
    let db = Connection::open(&path).unwrap();
    db.execute_batch(&sam_storage::compat_sqlite::minimal_core_schema_sql()).unwrap();
    db.execute_batch(
        "CREATE TABLE NEXTKEY(key_name TEXT, key_seq_num INTEGER);
         CREATE TABLE USERS(user_id INTEGER, user_name TEXT, prof_id INTEGER, all_rsrc_access_flag TEXT, passwd TEXT, delete_date TEXT);
         INSERT INTO USERS VALUES (1,'admin',10,'Y','secret-hash',NULL),(2,'planner',11,'N','other-hash',NULL),(3,'gone',11,'Y','x','2026-01-01');
         CREATE TABLE PROFPRIV(prof_id INTEGER, priv_num INTEGER, allow_flag TEXT, delete_date TEXT);
         INSERT INTO PROFPRIV VALUES (10,5,'Y',NULL),(11,5,'N',NULL),(11,6,'Y',NULL);
         CREATE TABLE UACCESS(user_id INTEGER, proj_id INTEGER, access_flag TEXT, wbs_id INTEGER, parent_wbs_id INTEGER);
         INSERT INTO UACCESS VALUES (2,100,'Y',NULL,NULL),(2,100,'N',7,NULL),(2,200,'N',NULL,NULL);
         CREATE TABLE RSRCSEC(user_id INTEGER, rsrc_id INTEGER, delete_date TEXT);
         INSERT INTO RSRCSEC VALUES (2,50,NULL);
         CREATE TABLE OBSPROJ(obs_id INTEGER, proj_id INTEGER, wbs_id INTEGER);
         INSERT INTO OBSPROJ VALUES (3,100,NULL);
         CREATE TABLE PREFER(prefer_id INTEGER, day_hr_cnt REAL, hr_decimal_cnt INTEGER, license_data TEXT, mystery_col TEXT, update_date TEXT);
         INSERT INTO PREFER VALUES (1,8.0,2,'LICENSE','kept','2026-01-01');
         CREATE TABLE SETTINGS(namespace TEXT, setting_name TEXT, setting_value TEXT, user_id INTEGER, delete_date TEXT);
         INSERT INTO SETTINGS VALUES ('ns','a','global',NULL,NULL),('ns','a','mine',2,NULL);
         CREATE TABLE USERCOL(user_col_id INTEGER, table_name TEXT, user_col_name TEXT, user_col_label TEXT, delete_date TEXT);
         INSERT INTO USERCOL VALUES (1,'TASK','task_name','Work Item',NULL);
         CREATE TABLE ADMIN_CONFIG(config_name TEXT, config_type TEXT, config_value TEXT, delete_date TEXT);
         INSERT INTO ADMIN_CONFIG VALUES ('Industry','x','Construction',NULL),('other','x','v',NULL);",
)
.unwrap();
    path
}

/// The desktop's Security and Settings Diagnostics and the CLI's `compat-db security|settings` share
/// these reads, so their payloads are the same for one database and one user.
#[test]
fn diagnostics_read_security_and_settings_together_and_list_visible_projects() {
    let path = fixture("diag");
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "INSERT INTO PROJECT (proj_id,proj_short_name,project_flag) VALUES (100,'P100','Y'),(200,'P200','Y');
             INSERT INTO PROJWBS (proj_id,wbs_id,wbs_short_name,wbs_name,proj_node_flag) VALUES (100,1,'P100','One','Y'),(200,2,'P200','Two','Y');",
)
.unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    let provider = Sqlite { path: &path, settings: Settings::default() };
    let tables = sam_commands::compat_database::diagnostic_tables(&provider).unwrap();
    for name in D3_TABLES.iter().chain(D4_TABLES) {
        assert!(tables.grid(name).is_some() || tables.missing.iter().any(|m| m == name), "{name}");
    }
    assert!(tables.grid("USERS").unwrap().column("passwd").is_none());
    let security = sam_commands::compat_database::security_diagnostics(&provider, "planner").unwrap();
    assert_eq!(security.visible_projects, vec![(100, "P100".to_owned())]);
    let json = serde_json::to_string(&security).unwrap();
    assert!(!json.contains("secret-hash") && !json.contains("other-hash"));
    assert!(sam_commands::compat_database::security_diagnostics(&provider, "nobody").is_err());
    let settings = sam_commands::compat_database::settings_diagnostics(&provider).unwrap();
    assert_eq!(settings.revision, project(&tables).revision);
    assert_eq!(settings.label("TASK", "task_name"), Some("Work Item"));
    // Reads only: the database file is unchanged.
    assert_eq!(before, std::fs::read(&path).unwrap());
}

#[test]
fn reader_skips_passwords_and_reports_missing_tables() {
    let set = read_sqlite(&fixture("read"), D3_TABLES).unwrap();
    let users = set.grid("USERS").unwrap();
    assert!(users.column("passwd").is_none());
    assert!(set.missing.contains(&"PUBUSER".to_owned()));
}

#[test]
fn planner_sees_only_granted_projects_and_wbs() {
    let set = read_sqlite(&fixture("sec"), D3_TABLES).unwrap();
    let who = identity(&set, "PLANNER").unwrap();
    assert!(who.may_see_project(100));
    assert!(!who.may_see_project(200));
    assert!(!who.may_see_project(300));
    assert!(!who.may_see_wbs(100, 7));
    assert!(who.may_see_wbs(100, 8));
    assert!(who.may_see_resource(50, &[]) && who.may_see_resource(51, &[50]) && !who.may_see_resource(52, &[]));
    assert_eq!(who.visible_projects(&[100, 200, 300]), vec![100]);
}

#[test]
fn unknown_deleted_or_missing_security_refuses() {
    let set = read_sqlite(&fixture("refuse"), D3_TABLES).unwrap();
    assert!(identity(&set, "nobody").is_err());
    assert!(identity(&set, "gone").is_err());
    let who = identity(&set, "planner").unwrap();
    // Tables the fixture lacks (PUBUSER and others) mean permission is not established.
    assert!(who.allow(Action::Read, 100, None).is_err());
}

#[test]
fn write_needs_a_captured_privilege_number_the_profile_allows() {
    let mut set = read_sqlite(&fixture("write"), D3_TABLES).unwrap();
    set.missing.clear();
    let who = identity(&set, "planner").unwrap();
    assert!(who.allow(Action::Read, 100, None).is_ok());
    assert!(who.allow(Action::Write, 100, None).is_err());
    assert!(who.allow(Action::Write, 100, Some(5)).is_err());
    assert!(who.allow(Action::Write, 100, Some(6)).is_ok());
    assert!(who.allow(Action::Write, 200, Some(6)).is_err());
    let admin = identity(&set, "admin").unwrap();
    assert!(admin.global_privileges[&5]);
}

#[test]
fn settings_split_data_display_and_unsupported_and_keep_everything() {
    let set = read_sqlite(&fixture("set"), D4_TABLES).unwrap();
    let settings = project(&set);
    let effect = |name: &str| settings.admin.iter().find(|p| p.name == name).unwrap().effect;
    assert_eq!(effect("day_hr_cnt"), Effect::Data);
    assert_eq!(effect("hr_decimal_cnt"), Effect::Display);
    assert_eq!(effect("mystery_col"), Effect::Unsupported);
    assert_eq!(settings.admin_value("mystery_col"), Some("kept"));
    assert!(settings.admin.iter().all(|p| p.name != "license_data" && p.name != "update_date"));
    assert_eq!(settings.label("task", "TASK_NAME"), Some("Work Item"));
    assert_eq!(settings.industry_terms[0].value.as_deref(), Some("Construction"));
}

#[test]
fn user_setting_overrides_global_and_revision_follows_data_values() {
    let path = fixture("rev");
    let settings = project(&read_sqlite(&path, D4_TABLES).unwrap());
    assert_eq!(settings.effective("ns", "a", 2).unwrap().value.as_deref(), Some("mine"));
    assert_eq!(settings.effective("ns", "a", 9).unwrap().value.as_deref(), Some("global"));
    assert!(settings.effective("ns", "b", 2).is_none());
    Connection::open(&path).unwrap().execute("UPDATE PREFER SET hr_decimal_cnt=3", []).unwrap();
    let display_only = project(&read_sqlite(&path, D4_TABLES).unwrap());
    assert_eq!(display_only.revision, settings.revision);
    Connection::open(&path).unwrap().execute("UPDATE PREFER SET day_hr_cnt=7.5", []).unwrap();
    let changed = project(&read_sqlite(&path, D4_TABLES).unwrap());
    assert_ne!(changed.revision, settings.revision);
}

#[test]
fn internal_tables_and_stamp_columns_are_refused_as_one_unit() {
    assert!(refuse_internal_write(["TASK", "PRMAUDIT"], ["task_name"]).is_err());
    assert!(refuse_internal_write(["TASK"], ["create_user"]).is_err());
    assert!(refuse_internal_write(["TASK"], ["task_name"]).is_ok());
}
